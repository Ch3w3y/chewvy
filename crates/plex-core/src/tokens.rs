//! Token storage abstraction.
//!
//! Three backends, one abstraction ([`TokenStore`]):
//!
//! 1. [`SecretServiceStore`] — the **primary** choice on Linux: the XDG Secret
//!    Service (`org.freedesktop.secrets`) spoken over D-Bus with `zbus` 5.19.0.
//!    No plaintext token at rest in our own files; storage is the desktop's
//!    secrets daemon (KDE Wallet / gnome-keyring).
//! 2. [`CredentialManagerStore`] — the choice on Windows: one generic
//!    credential per [`TokenKey`] in the user's Windows Credential Manager. The
//!    Win32 calls live behind [`CredentialVault`], which the app implements with
//!    `windows-sys` (this crate stays free of FFI and of a Windows-only
//!    dependency); everything else — naming, limits, migration — is here and is
//!    unit-tested on every OS. See `wincred.rs`.
//! 3. [`FileTokenStore`] — a `0600` file in the app config dir, plaintext at
//!    rest. Used only when neither of the above is available (always on macOS
//!    for now) and only with a [`Consent`]: either [`CONSENT_TEXT`] shown and
//!    accepted ([`Consent::granted`]), or the desktop app's sign-in standing for
//!    agreement ([`Consent::implied_by_sign_in`]) — in which case the recorded
//!    [`StoreChoice`] says so instead of claiming the text was shown, and the app
//!    tells the user where the token is kept. Where the OS has no Unix mode bits
//!    the file is still owner-only, but via the private per-user profile folder
//!    rather than a literal `0600` mode.
//!
//! Every file this module writes is replaced atomically (temp file in the same
//! directory, flushed, then renamed over the target), so a crash mid-write
//! leaves the previous file intact. A file that no longer parses anyway (a
//! crash on a filesystem without atomic rename, a manual edit) is moved aside
//! to `<name>.corrupt-<unix seconds>` and treated as empty, so one bad file
//! signs the user out once instead of making every later sign-in fail.
//!
//! # Verification status (honest limits)
//!
//! * `FileTokenStore` behaviour is covered by unit/integration tests in this
//!   crate (`tests/token_storage.rs`).
//! * `CredentialManagerStore` logic is tested against an in-memory
//!   [`CredentialVault`]; the Win32 vault itself is type-checked for Windows
//!   but has not been run here.
//! * `SecretServiceStore` has **no automated test**: the tests run without a
//!   session D-Bus or secrets daemon, so its D-Bus call shapes follow the XDG
//!   Secret Service API and only the availability probe is exercised (it
//!   answers [`CoreError::SecretServiceUnavailable`] there).
//! * No token value ever appears in a log, in `Debug`/`Display` output, in an
//!   error variant or in argv. That is asserted, not asserted-about:
//!   `tests/redaction.rs` captures the log buffer during the real
//!   claim/store/load/account/logout and failure flows and asserts the token
//!   literal never appears in it, and its
//!   `no_product_source_builds_an_argv_and_exposes_secrets_only_at_audited_sites`
//!   test enumerates every plain-text re-exposure site in this crate (and
//!   proves `plex-core` spawns no process, so there is no argv to leak into).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, StorageError};
use crate::secret::SecretString;

// The secret-service backend lives in its own module; these re-exports keep
// `plex_core::tokens::…` the single import site for storage.
pub use crate::wincred::{
    credential_target, CredentialManagerStore, CredentialVault, CREDENTIAL_LEGACY_TARGET,
    CREDENTIAL_MAX_BLOB_BYTES, CREDENTIAL_PROBE_TARGET, CREDENTIAL_USER_NAME,
};

pub use crate::secret_service::{
    attribute_safe, SecretServiceStore, SECRET_ACCOUNT_ATTRIBUTE, SECRET_ATTRIBUTES_KEY,
    SECRET_ATTRIBUTES_VALUE, SECRET_COLLECTION_ALIAS, SECRET_IFACE_COLLECTION, SECRET_IFACE_ITEM,
    SECRET_IFACE_SERVICE, SECRET_ITEM_LABEL, SECRET_SERVICE_DEST, SECRET_SERVICE_PATH,
};

/// Which backend holds the account token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// XDG Secret Service over D-Bus (primary on Linux, no plaintext at rest).
    SecretService,
    /// Windows Credential Manager, one generic credential per [`TokenKey`].
    CredentialManager,
    /// `0600` file in the app config dir. Plaintext at rest; consent-gated.
    File,
}

impl Backend {
    /// Stable machine-readable name used in the recorded choice and UI text.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SecretService => "secret-service",
            Self::CredentialManager => "windows-credential-manager",
            Self::File => "file-0600",
        }
    }

    /// The backend a recorded [`Backend::as_str`] names, if it is one.
    #[must_use]
    pub fn from_recorded(name: &str) -> Option<Self> {
        [Self::SecretService, Self::CredentialManager, Self::File]
            .into_iter()
            .find(|backend| backend.as_str() == name)
    }

    /// True when the token sits in a plain file rather than an OS keystore.
    #[must_use]
    pub fn is_plaintext_at_rest(self) -> bool {
        matches!(self, Self::File)
    }
}

/// The exact consent text that must be shown to the user before the file
/// fallback may be used. Persisted verbatim with the choice so the decision is
/// auditable (docs/PLEX_AUTH.md §3 "Storage (OPEN DECISION)").
pub const CONSENT_TEXT: &str = "No compatible secret service (XDG Secret Service / KDE Wallet / \
gnome-keyring) is available in this session. The alternative is to store your Plex account token \
in a plain file at ~/.config/chewvy/tokens.json with file mode 0600 (your user only). \
That file is PLAINTEXT AT REST: anyone who can read your files (same-user processes, backups, \
file-sync, a stolen disk) can read your Plex token, which is a full bearer credential for your \
Plex account. Plex can revoke it from your account's Devices page. Choose this only if you \
accept that risk; otherwise fix/start your secret service and retry.";

/// Short UI headline shown next to [`CONSENT_TEXT`].
pub const CONSENT_HEADLINE: &str = "Store the Plex token in a plaintext file?";

/// The recorded storage decision, persisted as `token-store-choice.json` in the
/// app config dir. Deliberately contains **no token**, only the backend name,
/// how the plaintext fallback was agreed to, the consent text that was shown
/// (if any) and a timestamp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreChoice {
    /// [`Backend::as_str()`] of the chosen backend.
    pub backend: String,
    /// The consent text the user was shown ([`CONSENT_TEXT`]) — empty for a
    /// keystore choice, which needs no consent, and for a file choice whose
    /// consent was implied rather than shown (see [`StoreChoice::consent`]).
    pub consent_text: String,
    /// How the choice was agreed to: one of [`CONSENT_NOT_NEEDED`],
    /// [`CONSENT_SHOWN_AND_ACCEPTED`] or [`CONSENT_IMPLIED_BY_SIGN_IN`]. Empty
    /// in a choice recorded before this field existed.
    #[serde(default)]
    pub consent: String,
    /// Unix seconds of the recorded decision.
    pub decided_at_unix: i64,
}

/// [`StoreChoice::consent`] for a keystore backend: nothing to agree to.
pub const CONSENT_NOT_NEEDED: &str = "not-needed";
/// [`StoreChoice::consent`] when [`CONSENT_TEXT`] was displayed and accepted.
pub const CONSENT_SHOWN_AND_ACCEPTED: &str = "shown-and-accepted";
/// [`StoreChoice::consent`] when signing in stood for agreement and the app
/// discloses the plaintext file instead of asking first.
pub const CONSENT_IMPLIED_BY_SIGN_IN: &str = "implied-by-sign-in";

/// A user consent to store the token in a plaintext `0600` file.
///
/// The core refuses to build a [`FileTokenStore`] without one. There are two
/// honest ways to hold it, and the recorded [`StoreChoice`] keeps them apart:
///
/// * [`Consent::granted`] — a UI displayed [`CONSENT_TEXT`] and the user
///   accepted it;
/// * [`Consent::implied_by_sign_in`] — the desktop app's position: a user who
///   signs in on a machine with no OS keystore wants to stay signed in, and the
///   only alternative is not being able to sign in at all. The app does not ask
///   a separate question; it says on the Sources screen that the token is in a
///   plaintext file only this user can read, and removing the source deletes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent {
    /// True only when the file fallback may be used.
    pub granted: bool,
    /// True when [`CONSENT_TEXT`] was actually displayed and accepted; false
    /// when the consent is implied (or declined).
    pub shown: bool,
}

impl Consent {
    /// Consent was not given: the file fallback must not be used.
    pub const DECLINED: Consent = Consent {
        granted: false,
        shown: false,
    };

    /// Consent given after showing [`CONSENT_TEXT`].
    #[must_use]
    pub fn granted() -> Consent {
        Consent {
            granted: true,
            shown: true,
        }
    }

    /// Consent implied by signing in, with the plaintext location disclosed by
    /// the app afterwards rather than asked about first. Recorded as
    /// [`CONSENT_IMPLIED_BY_SIGN_IN`], never as the consent text having been
    /// shown.
    #[must_use]
    pub fn implied_by_sign_in() -> Consent {
        Consent {
            granted: true,
            shown: false,
        }
    }

    /// The [`StoreChoice::consent`] value this consent records for the file
    /// backend.
    #[must_use]
    pub fn recorded_as(self) -> &'static str {
        match (self.granted, self.shown) {
            (true, true) => CONSENT_SHOWN_AND_ACCEPTED,
            (true, false) => CONSENT_IMPLIED_BY_SIGN_IN,
            (false, _) => "",
        }
    }
}

/// One storage slot: a source kind plus the server's stable account/server id.
///
/// Both backends key on the [`TokenKey::as_str`] string, so one machine can
/// hold a Plex account token and several Jellyfin server tokens side by side.
/// Only identifiers validated by the constructors ever reach a file name or a
/// D-Bus attribute value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TokenKey {
    value: String,
}

impl TokenKey {
    /// Source kinds this crate distinguishes.
    const PLEX: &'static str = "plex";
    const JELLYFIN: &'static str = "jellyfin";
    /// Longer ids fail [`sanitize`]-style sanity without needing an error type
    /// of their own; uuids and system uuids are far shorter.
    const MAX_ID_BYTES: usize = 96;

    /// The slot for a Plex account, keyed by the plex.tv account `uuid`.
    ///
    /// # Errors
    ///
    /// [`CoreError::InvalidInput`] if the id is empty, oversized or carries
    /// characters outside the stable-identifier set.
    pub fn plex(account_id: &str) -> Result<Self, CoreError> {
        Self::new(Self::PLEX, account_id)
    }

    /// The slot for a Jellyfin server, keyed by the system-uuid `Id` from
    /// `/System/Info/Public`.
    ///
    /// # Errors
    ///
    /// Same as [`TokenKey::plex`].
    pub fn jellyfin(server_id: &str) -> Result<Self, CoreError> {
        Self::new(Self::JELLYFIN, server_id)
    }

    fn new(source: &str, id: &str) -> Result<Self, CoreError> {
        let stable = !id.is_empty()
            && id.len() <= Self::MAX_ID_BYTES
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~'));
        if !stable {
            return Err(CoreError::InvalidInput);
        }
        Ok(Self {
            value: format!("chewvy:{source}:{id}"),
        })
    }

    /// The exact string every backend keys on.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    /// Rebuild a key from its [`TokenKey::as_str`] form (a key read back from
    /// the token file), validated exactly as the constructors validate it.
    pub(crate) fn from_stored(value: &str) -> Option<Self> {
        let rest = value.strip_prefix("chewvy:")?;
        let (source, id) = rest.split_once(':')?;
        match source {
            Self::PLEX | Self::JELLYFIN => Self::new(source, id).ok(),
            _ => None,
        }
    }
}

/// A token backend. Implementations must never leak the token into errors,
/// logs or `Debug`.
pub trait TokenStore: Send + Sync {
    /// Which backend this is.
    fn backend(&self) -> Backend;

    /// Replace the token stored for `key`.
    fn store(&self, key: &TokenKey, token: &SecretString) -> Result<(), CoreError>;

    /// Read the token stored for `key`, or `None` when the slot is empty.
    fn load(&self, key: &TokenKey) -> Result<Option<SecretString>, CoreError>;

    /// Delete the token stored for `key`. Deleting an absent token is not an
    /// error.
    fn delete(&self, key: &TokenKey) -> Result<(), CoreError>;

    /// The pre-keying slot: this client's single Plex token, no key.
    fn load_legacy(&self) -> Result<Option<SecretString>, CoreError>;

    /// Store into the pre-keying slot (used when a token was obtained before
    /// its account id was known).
    fn store_legacy(&self, token: &SecretString) -> Result<(), CoreError>;

    /// Clear the pre-keying slot. Deleting an absent token is not an error.
    fn delete_legacy(&self) -> Result<(), CoreError>;

    /// The one-time move from the pre-keying layout into `key`: an existing
    /// single-token install keeps working without a re-login.
    ///
    /// Returns the migrated token, or `None` when there was nothing to
    /// migrate (the slot already holds a token, or the legacy slot is empty).
    fn migrate_legacy(&self, key: &TokenKey) -> Result<Option<SecretString>, CoreError> {
        if self.load(key)?.is_some() {
            return Ok(None);
        }
        let Some(token) = self.load_legacy()? else {
            return Ok(None);
        };
        self.store(key, &token)?;
        self.delete_legacy()?;
        Ok(Some(token))
    }
}

/// Read the Plex token, preferring the keyed slot and transparently adopting
/// the pre-keying single-token layout once the account id is known.
///
/// Without an account id there is nothing to key by, so the legacy slot is
/// read as-is and left in place.
pub fn load_plex_token(
    store: &dyn TokenStore,
    key: Option<&TokenKey>,
) -> Result<Option<SecretString>, CoreError> {
    match key {
        None => store.load_legacy(),
        Some(key) => match store.load(key)? {
            Some(token) => Ok(Some(token)),
            None => store.migrate_legacy(key),
        },
    }
}

/// Store a freshly obtained Plex token: keyed when the account id is known,
/// legacy when it is not yet.
pub fn save_plex_token(
    store: &dyn TokenStore,
    key: Option<&TokenKey>,
    token: &SecretString,
) -> Result<(), CoreError> {
    match key {
        Some(key) => store.store(key, token),
        None => store.store_legacy(token),
    }
}

/// Clear every Plex slot: the keyed one (when known) and the pre-keying one.
pub fn delete_plex_token(store: &dyn TokenStore, key: Option<&TokenKey>) -> Result<(), CoreError> {
    if let Some(key) = key {
        store.delete(key)?;
    }
    store.delete_legacy()
}

/// Name of this client's per-user app folder inside the platform config and
/// cache dirs.
pub const APP_DIR: &str = "chewvy";

/// The folder name installs used before the app was named Chewvy.
const FORMER_APP_DIR: &str = "plex-rust-client";

/// Rename a pre-Chewvy app folder under `parent` to [`APP_DIR`], so an existing
/// install keeps its sign-in, settings and cache. It happens once: only while
/// the old folder exists and the new one does not. A failed rename leaves both
/// names as they were and the app starts as a fresh install.
pub fn adopt_former_app_dir(parent: &Path) {
    let legacy = parent.join(FORMER_APP_DIR);
    let current = parent.join(APP_DIR);
    if legacy.is_dir() && !current.exists() && std::fs::rename(&legacy, &current).is_err() {
        log::warn!("could not move the pre-Chewvy app folder to its new name");
    }
}

/// This client's per-user config directory, created when missing; `None` when
/// the OS gives us no per-user home (no `HOME`, no `%APPDATA%`).
///
/// Linux: `$XDG_CONFIG_HOME/chewvy` (fallback `~/.config/...`) via `xdg`,
/// which is a Unix-only crate. Windows: `%APPDATA%\chewvy`.
/// macOS: `~/Library/Application Support/chewvy`.
#[cfg(all(unix, not(target_os = "macos")))]
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    let dir = xdg::BaseDirectories::with_prefix(APP_DIR).get_config_home()?;
    if let Some(parent) = dir.parent() {
        adopt_former_app_dir(parent);
    }
    Some(dir)
}

/// Windows/macOS [`config_dir`]: this client's folder under the OS app-data
/// directory, created on demand (`xdg` is a Unix-only crate).
#[cfg(not(all(unix, not(target_os = "macos"))))]
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    let root = platform_config_root()?;
    adopt_former_app_dir(&root);
    let dir = root.join(APP_DIR);
    std::fs::create_dir_all(&dir).ok().map(|()| dir)
}

/// The OS per-user app-data folder that holds our own directory.
#[cfg(windows)]
fn platform_config_root() -> Option<PathBuf> {
    // Roaming app data: already private to this user by its ACL.
    dirs_sys::known_folder_roaming_app_data()
}

#[cfg(target_os = "macos")]
fn platform_config_root() -> Option<PathBuf> {
    dirs_sys::home_dir().map(|home| home.join("Library").join("Application Support"))
}

/// Replace `path` with `bytes`, atomically and owner-only.
///
/// The bytes go to a fresh temp file in the same directory (mode `0600` on
/// Unix; elsewhere the per-user profile folder is private by ACL), are flushed
/// to disk, and only then is the temp file renamed over `path`. A crash at any
/// point leaves either the old file or the new one, never a truncated mix — an
/// earlier non-Unix version truncated in place, so a crash mid-write left a
/// half-written `tokens.json`. `std::fs::rename` replaces an existing target on
/// every platform (`MoveFileExW(MOVEFILE_REPLACE_EXISTING)`-style on Windows).
pub fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    remove_stale_temps(path);
    let temp = temp_sibling(path)?;
    let written = write_new_private(&temp, bytes).and_then(|()| replace_with(&temp, path));
    if written.is_err() {
        // The temp file may hold a token: never leave it behind.
        let _ = std::fs::remove_file(&temp);
    }
    written?;
    sync_parent_dir(path);
    Ok(())
}

/// Marker in a temp file's name: `.<name>.<random>.tmp` beside `<name>`.
const TEMP_SUFFIX: &str = ".tmp";

/// Temp files older than this are leftovers of a crashed write, not a write in
/// flight in another instance, and are removed before the next write.
const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(60);

/// A temp path beside `path` that no other writer can be using: a random part
/// from the OS generator (a counter alone could collide across processes).
fn temp_sibling(path: &Path) -> std::io::Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|_| std::io::Error::other("no randomness"))?;
    let tag: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(path.with_file_name(format!(".{name}.{tag}{TEMP_SUFFIX}")))
}

/// True when `candidate` is a temp file [`temp_sibling`] made for `name`.
fn is_temp_of(name: &str, candidate: &str) -> bool {
    candidate
        .strip_prefix('.')
        .and_then(|rest| rest.strip_prefix(name))
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| rest.strip_suffix(TEMP_SUFFIX))
        .is_some_and(|tag| !tag.is_empty() && tag.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Best-effort removal of temp files a crashed write left beside `path`, which
/// may hold a token. Recent ones are left alone in case another instance is
/// mid-write.
fn remove_stale_temps(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(candidate) = file_name.to_str() else {
            continue;
        };
        if !is_temp_of(name, candidate) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= STALE_TEMP_AGE);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Create `path` (which must not exist), write `bytes` and flush them to disk.
fn write_new_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    // A umask can only clear bits from 0600; this restores owner read/write if
    // an unusual umask cleared those too.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}

/// Rename `temp` over `path`. On Windows a virus scanner or indexer that has
/// the old file open briefly makes the rename fail with a sharing violation
/// or access denied, so it is retried a few times before giving up.
fn replace_with(temp: &Path, path: &Path) -> std::io::Result<()> {
    const ATTEMPTS: u32 = if cfg!(windows) { 5 } else { 1 };
    let mut attempt = 1;
    loop {
        match std::fs::rename(temp, path) {
            Ok(()) => return Ok(()),
            Err(err) if attempt < ATTEMPTS && is_transient_rename_error(&err) => {
                std::thread::sleep(std::time::Duration::from_millis(20 * u64::from(attempt)));
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

/// `ERROR_ACCESS_DENIED` (5) and `ERROR_SHARING_VIOLATION` (32): the target is
/// held open by someone else for a moment.
fn is_transient_rename_error(err: &std::io::Error) -> bool {
    cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32))
}

/// Make the rename itself durable: on Unix the directory entry lives in the
/// directory, which has to be synced separately. Best effort; Windows has no
/// equivalent for a directory handle opened this way.
fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Create `path` and its missing parents, private to the owner: mode `0700` on
/// Unix, plain create elsewhere (the per-user profile folder is private by ACL).
#[cfg(unix)]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::create_dir_all(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

/// Non-Unix [`create_private_dir`]: a plain create — the per-user profile
/// folder holding it is private to the user by ACL.
#[cfg(not(unix))]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// On-disk layout used by both backends' bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePaths {
    /// App config dir ([`config_dir`]: `~/.config/chewvy` on Linux).
    pub config_dir: PathBuf,
}

impl StorePaths {
    /// Resolve the app config dir for this OS ([`config_dir`]).
    ///
    /// There is deliberately **no current-working-directory fallback**: an
    /// earlier version defaulted to `PathBuf::from(".")` when
    /// `get_config_home()` returned `None`, which would have written a
    /// plaintext bearer token into whatever directory the process happened to
    /// run in and chmod-ed that directory. A missing `HOME`/`$XDG_CONFIG_HOME`
    /// is a storage error instead, so nothing is written and the UI can say so.
    ///
    /// This is *our* rule, not Plex behaviour.
    pub fn resolve() -> Result<Self, CoreError> {
        let config_dir = config_dir().ok_or(CoreError::Storage(StorageError::NoConfigHome))?;
        Ok(Self { config_dir })
    }

    /// An explicit config dir (tests, and a UI that resolved the path itself).
    #[must_use]
    pub fn in_dir(config_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
        }
    }

    /// `0600` keyed token file (one JSON map, one entry per [`TokenKey`]).
    #[must_use]
    pub fn token_file(&self) -> PathBuf {
        self.config_dir.join("tokens.json")
    }

    /// The pre-keying `0600` single-token file, kept at its historical path
    /// so an existing install's token is found (and migrated) on first use.
    #[must_use]
    pub fn legacy_token_file(&self) -> PathBuf {
        self.config_dir.join("token.json")
    }

    /// Recorded storage choice (`0600`, contains no token).
    #[must_use]
    pub fn choice_file(&self) -> PathBuf {
        self.config_dir.join("token-store-choice.json")
    }
}

/// Load the recorded storage choice, if any. A choice file that no longer
/// parses is moved aside (see [`read_json_or_quarantine`]) and reads as no
/// choice, so the next [`open_store`] simply records a fresh one.
pub fn load_choice(paths: &StorePaths) -> Result<Option<StoreChoice>, CoreError> {
    read_json_or_quarantine(&paths.choice_file())
}

/// The backend the last [`open_store`] recorded, for a UI that says where
/// tokens are kept. `None` before any store was opened, or when the record is
/// unreadable. Cheap: one small file read.
#[must_use]
pub fn recorded_backend(paths: &StorePaths) -> Option<Backend> {
    load_choice(paths)
        .ok()
        .flatten()
        .and_then(|choice| Backend::from_recorded(&choice.backend))
}

/// Persist the storage choice (backend + consent text + timestamp). Writes the
/// file `0600` because it records a security decision, not because it is a
/// secret.
pub fn record_choice(paths: &StorePaths, choice: &StoreChoice) -> Result<(), CoreError> {
    write_private_json(&paths.choice_file(), choice)
}

/// Which backend [`open_store_with`] picks, given what is available. Pure, so
/// the rule is tested on every OS:
///
/// 1. an available Windows Credential Manager;
/// 2. an available Secret Service;
/// 3. the plaintext file, only with a granted [`Consent`];
/// 4. otherwise [`CoreError::ConsentRequired`] (nothing is written).
pub fn select_backend(
    credential_manager: bool,
    secret_service: bool,
    consent: Consent,
) -> Result<Backend, CoreError> {
    if credential_manager {
        Ok(Backend::CredentialManager)
    } else if secret_service {
        Ok(Backend::SecretService)
    } else if consent.granted {
        Ok(Backend::File)
    } else {
        Err(CoreError::ConsentRequired)
    }
}

/// [`open_store_with`] without an OS credential vault: Secret Service first,
/// then the consent-gated file.
pub fn open_store(
    paths: &StorePaths,
    consent: Consent,
    now_unix: i64,
) -> Result<Box<dyn TokenStore>, CoreError> {
    open_store_with(paths, consent, now_unix, None)
}

/// Open the token store for this machine and record the choice.
///
/// Selection follows [`select_backend`]. `vault` is the OS credential vault the
/// caller can offer (the app passes its Windows Credential Manager vault on
/// Windows and `None` elsewhere); it counts as available when a probe read
/// answers. When it is chosen, tokens an earlier build left in the plaintext
/// file are moved into it ([`CredentialManagerStore::adopt_file_tokens`]); if
/// that move fails, the file store is used for this call (with `consent`) so
/// the user stays signed in, and the move is retried on the next open.
///
/// The file backend is used **only** when `consent` is granted, otherwise
/// [`CoreError::ConsentRequired`] and nothing is written.
pub fn open_store_with(
    paths: &StorePaths,
    consent: Consent,
    now_unix: i64,
    vault: Option<Box<dyn CredentialVault>>,
) -> Result<Box<dyn TokenStore>, CoreError> {
    let manager = vault.and_then(|vault| CredentialManagerStore::probe(vault).ok());
    if let Some(store) = manager {
        match store.adopt_file_tokens(paths) {
            Ok(()) => {
                record_if_changed(
                    paths,
                    &keystore_choice(Backend::CredentialManager, now_unix),
                )?;
                return Ok(Box::new(store));
            }
            Err(_) => {
                log::warn!(
                    "could not move saved sign-ins into Windows Credential Manager; \
                     keeping them in the file for now"
                );
                return open_file_store(paths, consent, now_unix);
            }
        }
    }
    match SecretServiceStore::probe() {
        Ok(store) => {
            record_if_changed(paths, &keystore_choice(Backend::SecretService, now_unix))?;
            Ok(Box::new(store))
        }
        // Why the secret service is unavailable is not a hard error once the
        // user has consented; without consent nothing is stored anywhere.
        Err(_) => open_file_store(paths, consent, now_unix),
    }
}

/// [`record_choice`], unless the same decision is already on file: the store
/// is opened for every background command, and rewriting (and flushing) the
/// same record each time would only churn the disk. The kept record's
/// `decided_at_unix` is then when the decision was first made.
fn record_if_changed(paths: &StorePaths, choice: &StoreChoice) -> Result<(), CoreError> {
    let same = load_choice(paths).ok().flatten().is_some_and(|recorded| {
        recorded.backend == choice.backend
            && recorded.consent == choice.consent
            && recorded.consent_text == choice.consent_text
    });
    if same {
        return Ok(());
    }
    record_choice(paths, choice)
}

/// The recorded choice of a keystore backend, which needs no consent.
fn keystore_choice(backend: Backend, now_unix: i64) -> StoreChoice {
    StoreChoice {
        backend: backend.as_str().to_owned(),
        consent_text: String::new(),
        consent: CONSENT_NOT_NEEDED.to_owned(),
        decided_at_unix: now_unix,
    }
}

/// The consent-gated plaintext file, with the choice recorded honestly: the
/// consent text only when it was shown.
fn open_file_store(
    paths: &StorePaths,
    consent: Consent,
    now_unix: i64,
) -> Result<Box<dyn TokenStore>, CoreError> {
    // Without consent this is `ConsentRequired` and nothing is written.
    select_backend(false, false, consent)?;
    record_if_changed(
        paths,
        &StoreChoice {
            backend: Backend::File.as_str().to_owned(),
            consent_text: if consent.shown {
                CONSENT_TEXT.to_owned()
            } else {
                String::new()
            },
            consent: consent.recorded_as().to_owned(),
            decided_at_unix: now_unix,
        },
    )?;
    let store =
        FileTokenStore::with_consent(&paths.token_file(), &paths.legacy_token_file(), consent)?;
    Ok(Box::new(store))
}

// ---------------------------------------------------------------------------
// File fallback
// ---------------------------------------------------------------------------

/// Wire/on-disk shape of the keyed fallback token file.
///
/// Deliberately **no `Debug` derive**: printing this struct would print the
/// tokens, and nothing in this crate is allowed to do that.
#[derive(Serialize, Deserialize)]
struct FileKeyedRecord {
    /// File format version.
    schema_version: u8,
    /// One entry per [`TokenKey::as_str`].
    tokens: std::collections::BTreeMap<String, StoredToken>,
}

/// One keyed entry, with its storage time.
#[derive(Clone, Serialize, Deserialize)]
struct StoredToken {
    /// Unix seconds of the write.
    stored_at_unix: i64,
    /// The bearer token, plaintext at rest (disclosed in [`CONSENT_TEXT`]).
    token: String,
}

/// Wire/on-disk shape of the pre-keying single-token file.
#[derive(Serialize, Deserialize)]
struct FileRecord {
    /// File format version.
    schema_version: u8,
    /// Unix seconds of the write.
    stored_at_unix: i64,
    /// The bearer token, plaintext at rest (disclosed in [`CONSENT_TEXT`]).
    token: String,
}

/// The `0600` plaintext fallback store.
pub struct FileTokenStore {
    keyed: PathBuf,
    legacy: PathBuf,
}

impl FileTokenStore {
    /// Build the fallback store. Refuses without explicit consent
    /// ([`CoreError::ConsentRequired`]) — there is no constructor that skips
    /// the consent check.
    pub fn with_consent(keyed: &Path, legacy: &Path, consent: Consent) -> Result<Self, CoreError> {
        if !consent.granted {
            return Err(CoreError::ConsentRequired);
        }
        // Both files share one parent directory; checking the keyed path is
        // enough to cover the directory that holds either of them.
        ensure_private_dir(keyed)?;
        Ok(Self {
            keyed: keyed.to_path_buf(),
            legacy: legacy.to_path_buf(),
        })
    }

    /// Path of the plaintext keyed token file (UI/CLI display; not a secret).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.keyed
    }

    /// Path of the pre-keying single-token file (not a secret).
    #[must_use]
    pub fn legacy_path(&self) -> &Path {
        &self.legacy
    }

    /// Unix seconds stored for `key`, for the UI "stored on ..." line.
    pub fn stored_at(&self, key: &TokenKey) -> Result<Option<i64>, CoreError> {
        match read_keyed(&self.keyed)? {
            Some(record) => Ok(record
                .tokens
                .get(key.as_str())
                .map(|entry| entry.stored_at_unix)),
            None => Ok(None),
        }
    }
}

impl TokenStore for FileTokenStore {
    fn backend(&self) -> Backend {
        Backend::File
    }

    fn store(&self, key: &TokenKey, token: &SecretString) -> Result<(), CoreError> {
        if token.is_empty() {
            return Err(CoreError::InvalidInput);
        }
        let mut record = read_keyed(&self.keyed)?.unwrap_or(FileKeyedRecord {
            schema_version: 1,
            tokens: std::collections::BTreeMap::new(),
        });
        record.tokens.insert(
            key.as_str().to_owned(),
            StoredToken {
                stored_at_unix: unix_now(),
                token: token.expose().to_owned(),
            },
        );
        write_private_json(&self.keyed, &record)
    }

    fn load(&self, key: &TokenKey) -> Result<Option<SecretString>, CoreError> {
        Ok(read_keyed(&self.keyed)?
            .and_then(|record| record.tokens.get(key.as_str()).map(|e| e.token.clone()))
            .filter(|token| !token.is_empty())
            .map(SecretString::new))
    }

    fn delete(&self, key: &TokenKey) -> Result<(), CoreError> {
        let Some(mut record) = read_keyed(&self.keyed)? else {
            return Ok(());
        };
        if record.tokens.remove(key.as_str()).is_some() {
            // An empty map is stored as "no file", matching the pre-keying
            // single-token file: after signing out of everything, nothing
            // this client wrote is left behind in the config dir.
            if record.tokens.is_empty() {
                return match std::fs::remove_file(&self.keyed) {
                    Ok(()) => Ok(()),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(_) => Err(CoreError::Storage(StorageError::Io)),
                };
            }
            write_private_json(&self.keyed, &record)?;
        }
        Ok(())
    }

    fn load_legacy(&self) -> Result<Option<SecretString>, CoreError> {
        Ok(match read_record(&self.legacy)? {
            Some(record) if !record.token.is_empty() => Some(SecretString::new(record.token)),
            Some(_) | None => None,
        })
    }

    fn store_legacy(&self, token: &SecretString) -> Result<(), CoreError> {
        if token.is_empty() {
            return Err(CoreError::InvalidInput);
        }
        let record = FileRecord {
            schema_version: 1,
            stored_at_unix: unix_now(),
            token: token.expose().to_owned(),
        };
        write_private_json(&self.legacy, &record)
    }

    fn delete_legacy(&self) -> Result<(), CoreError> {
        match std::fs::remove_file(&self.legacy) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(CoreError::Storage(StorageError::Io)),
        }
    }
}

/// Every token the plaintext files under `paths` hold: the keyed entries whose
/// keys still validate, and the pre-keying token. For moving them into an OS
/// keystore ([`CredentialManagerStore::adopt_file_tokens`]); consent is not
/// needed to *read* what an earlier run already wrote.
pub(crate) fn file_tokens(paths: &StorePaths) -> Result<FileTokens, CoreError> {
    let keyed = read_keyed(&paths.token_file())?
        .map(|record| {
            record
                .tokens
                .into_iter()
                .filter(|(_, entry)| !entry.token.is_empty())
                .filter_map(|(key, entry)| {
                    TokenKey::from_stored(&key).map(|key| (key, SecretString::new(entry.token)))
                })
                .collect()
        })
        .unwrap_or_default();
    let legacy = read_record(&paths.legacy_token_file())?
        .filter(|record| !record.token.is_empty())
        .map(|record| SecretString::new(record.token));
    Ok(FileTokens { keyed, legacy })
}

/// What [`file_tokens`] found in the plaintext files.
pub(crate) struct FileTokens {
    /// The keyed entries of `tokens.json`.
    pub(crate) keyed: Vec<(TokenKey, SecretString)>,
    /// The pre-keying token of `token.json`.
    pub(crate) legacy: Option<SecretString>,
}

/// Delete both plaintext token files under `paths`; absent files are fine.
pub(crate) fn remove_file_tokens(paths: &StorePaths) -> Result<(), CoreError> {
    for path in [paths.token_file(), paths.legacy_token_file()] {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(CoreError::Storage(StorageError::Io)),
        }
    }
    Ok(())
}

impl std::fmt::Debug for FileTokenStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileTokenStore")
            .field("keyed", &self.keyed)
            .field("legacy", &self.legacy)
            .finish_non_exhaustive()
    }
}

fn read_keyed(path: &Path) -> Result<Option<FileKeyedRecord>, CoreError> {
    read_json_or_quarantine(path)
}

fn read_record(path: &Path) -> Result<Option<FileRecord>, CoreError> {
    read_json_or_quarantine(path)
}

/// Read one of this module's JSON files. Missing reads as `None`. A file that
/// is there but does not parse (bad JSON, bad UTF-8, wrong shape) is moved
/// aside by [`quarantine_corrupt`] and also reads as `None`: an earlier version
/// returned a payload error here, which made every later `store` fail on the
/// same file forever. Only a real I/O failure is an error.
fn read_json_or_quarantine<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, CoreError> {
    match std::fs::read(path) {
        Ok(bytes) => {
            tighten_file_mode(path);
            match serde_json::from_slice(&bytes) {
                Ok(value) => Ok(Some(value)),
                Err(_) => {
                    quarantine_corrupt(path, unix_now());
                    Ok(None)
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(CoreError::Storage(StorageError::Io)),
    }
}

/// Where [`quarantine_corrupt`] moves an unparsable `path`.
#[must_use]
pub fn corrupt_path(path: &Path, now_unix: i64) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(format!(".corrupt-{now_unix}"));
    path.with_file_name(name)
}

/// Move an unparsable file aside so the next write starts clean. It is kept
/// (owner-only, like the original) rather than deleted, for anyone who wants
/// to look at what went wrong; only its path is logged, never its contents.
/// If it cannot even be moved, it is removed: the next write replaces it
/// anyway, and an unreadable token is no use to anyone.
fn quarantine_corrupt(path: &Path, now_unix: i64) {
    let aside = corrupt_path(path, now_unix);
    if std::fs::rename(path, &aside).is_ok() {
        log::warn!(
            "{} did not parse; moved it to {} and continued without it",
            path.display(),
            aside.display()
        );
    } else {
        let _ = std::fs::remove_file(path);
        log::warn!(
            "{} did not parse and could not be moved aside; removed it",
            path.display()
        );
    }
}

/// Self-heal the `0600` mode if something (umask, a manual copy) made the
/// token file group/other readable. Never logs the token.
#[cfg(unix)]
fn tighten_file_mode(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    if let Ok(meta) = std::fs::metadata(path) {
        let mode = meta.permissions().mode() & 0o777;
        if mode != 0o600 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            log::warn!(
                "token file mode was {:o}, tightened to 600 (path {})",
                mode,
                path.display()
            );
        }
    }
}

#[cfg(not(unix))]
fn tighten_file_mode(_path: &Path) {}

/// Write `value` as JSON private to the user (see [`write_private_file`]).
fn write_private_json<T: Serialize>(path: &Path, value: &T) -> Result<(), CoreError> {
    let json =
        serde_json::to_vec_pretty(value).map_err(|_| CoreError::Storage(StorageError::Payload))?;
    ensure_private_dir(path)?;
    write_private_file(path, &json).map_err(|_| CoreError::Storage(StorageError::Io))
}

/// Make sure `path`'s parent directory exists and is private, **without
/// changing the mode of a directory this client did not create**.
///
/// Rule: create the directory `0700` when it is missing; when it already
/// exists, refuse to store a plaintext bearer token in a directory group or
/// other can write to ([`CoreError::Storage(StorageError::UnsafeDirectory)`])
/// instead of silently chmod-ing someone else's directory (an earlier version
/// chmod-ed *any* parent, including the process CWD).
fn ensure_private_dir(path: &Path) -> Result<(), CoreError> {
    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Err(CoreError::Storage(StorageError::Io));
    };
    match std::fs::metadata(parent) {
        Ok(meta) => {
            if dir_is_group_or_other_writable(&meta) {
                return Err(CoreError::Storage(StorageError::UnsafeDirectory));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            create_private_dir(parent).map_err(|_| CoreError::Storage(StorageError::Io))
        }
        Err(_) => Err(CoreError::Storage(StorageError::Io)),
    }
}

/// Without Unix mode bits there is nothing to check: the per-user profile
/// folders a non-Unix host gives us are private by ACL.
#[cfg(unix)]
fn dir_is_group_or_other_writable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    meta.permissions().mode() & 0o022 != 0
}

#[cfg(not(unix))]
fn dir_is_group_or_other_writable(_meta: &std::fs::Metadata) -> bool {
    false
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        // Deliberately no pid in the name: this crate's sources are scanned for
        // process/argv sites and a test helper would count as one.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("plex-core-tokens-{tag}-{nanos}"));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> Option<u32> {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path)
            .ok()
            .map(|meta| meta.permissions().mode() & 0o777)
    }

    #[test]
    fn the_config_dir_is_this_client_s_own_directory() {
        // `config_dir` is None only where the OS gives us no per-user home.
        if let Some(dir) = config_dir() {
            assert!(dir.is_absolute(), "the config dir is absolute: {dir:?}");
            let name = dir.file_name().and_then(|name| name.to_str());
            assert_eq!(name, Some(APP_DIR), "the config dir belongs to this client");
        }
    }

    #[test]
    fn a_pre_rename_app_folder_is_adopted_once_with_its_files() {
        let parent = temp_dir("adopt");
        let former = parent.join(FORMER_APP_DIR);
        assert!(std::fs::create_dir_all(&former).is_ok());
        assert!(std::fs::write(former.join("settings.json"), b"kept").is_ok());

        adopt_former_app_dir(&parent);
        let current = parent.join(APP_DIR);
        assert!(!former.exists(), "the old folder name is gone");
        assert_eq!(
            std::fs::read(current.join("settings.json")).ok().as_deref(),
            Some(&b"kept"[..]),
            "its files arrive under the new name"
        );

        // A later run that finds both names must not overwrite the live folder.
        assert!(std::fs::create_dir_all(&former).is_ok());
        assert!(std::fs::write(former.join("settings.json"), b"stale").is_ok());
        adopt_former_app_dir(&parent);
        assert_eq!(
            std::fs::read(current.join("settings.json")).ok().as_deref(),
            Some(&b"kept"[..])
        );
        assert!(former.exists(), "a second old folder is left alone");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_fresh_install_has_nothing_to_adopt() {
        let parent = temp_dir("adopt-fresh");
        assert!(std::fs::create_dir_all(&parent).is_ok());
        adopt_former_app_dir(&parent);
        assert!(!parent.join(APP_DIR).exists(), "no folder is invented");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_private_file_stays_private_when_rewritten() {
        let dir = temp_dir("file");
        let path = dir.join("private.json");
        assert!(
            create_private_dir(&dir).is_ok(),
            "the test dir must be creatable"
        );
        assert!(write_private_file(&path, b"first").is_ok());
        assert_eq!(
            std::fs::read(&path).ok().as_deref(),
            Some("first".as_bytes())
        );
        // A rewrite of an existing file must not widen its permissions.
        assert!(write_private_file(&path, b"second").is_ok());
        assert_eq!(
            std::fs::read(&path).ok().as_deref(),
            Some("second".as_bytes())
        );
        #[cfg(unix)]
        {
            assert_eq!(mode_of(&path), Some(0o600), "the file is owner-only");
            assert_eq!(mode_of(&dir), Some(0o700), "the app dir is owner-only");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn a_group_writable_existing_dir_is_refused_not_chmod_ed() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = temp_dir("unsafe");
        assert!(
            std::fs::create_dir_all(&dir).is_ok(),
            "the test dir must be creatable"
        );
        let loose = std::fs::Permissions::from_mode(0o777);
        assert!(
            std::fs::set_permissions(&dir, loose).is_ok(),
            "must be chmod-able"
        );
        assert_eq!(
            ensure_private_dir(&dir.join("token.json")).err(),
            Some(CoreError::Storage(StorageError::UnsafeDirectory)),
            "a group/other-writable parent is refused, not chmod-ed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn an_atomic_write_replaces_the_file_and_leaves_no_temp_behind() {
        let dir = temp_dir("atomic");
        assert!(create_private_dir(&dir).is_ok());
        let path = dir.join("tokens.json");
        assert!(write_private_file(&path, b"one").is_ok());
        assert!(write_private_file(&path, b"two").is_ok());
        assert_eq!(std::fs::read(&path).ok().as_deref(), Some(&b"two"[..]));
        assert_eq!(names_in(&dir), vec!["tokens.json".to_owned()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_whole() {
        let dir = temp_dir("atomic-fail");
        assert!(create_private_dir(&dir).is_ok());
        let path = dir.join("tokens.json");
        assert!(write_private_file(&path, b"intact").is_ok());
        // Make the final rename impossible: the target name becomes a
        // non-empty directory, so the write fails after the temp file is full.
        let blocked = dir.join("blocked");
        assert!(std::fs::create_dir_all(blocked.join("inner")).is_ok());
        assert!(write_private_file(&blocked, b"new").is_err());
        assert_eq!(std::fs::read(&path).ok().as_deref(), Some(&b"intact"[..]));
        assert_eq!(
            names_in(&dir),
            vec!["blocked".to_owned(), "tokens.json".to_owned()],
            "the temp file of a failed write is removed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_names_are_recognised_only_for_their_own_file() {
        assert!(is_temp_of(
            "tokens.json",
            ".tokens.json.0a1b2c3d4e5f6789.tmp"
        ));
        assert!(!is_temp_of(
            "tokens.json",
            ".token.json.0a1b2c3d4e5f6789.tmp"
        ));
        assert!(!is_temp_of("tokens.json", "tokens.json"));
        assert!(!is_temp_of("tokens.json", ".tokens.json..tmp"));
        assert!(!is_temp_of("tokens.json", ".tokens.json.notahexpart.tmp"));
        assert!(!is_temp_of("tokens.json", "tokens.json.corrupt-12"));
        let made = temp_sibling(Path::new("/x/tokens.json")).ok();
        let name = made
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        assert!(name.is_some_and(|name| is_temp_of("tokens.json", &name)));
    }

    #[test]
    fn a_stale_temp_file_is_cleaned_up_by_the_next_write() {
        let dir = temp_dir("stale");
        assert!(create_private_dir(&dir).is_ok());
        let path = dir.join("tokens.json");
        let leftover = dir.join(".tokens.json.00ff00ff00ff00ff.tmp");
        assert!(std::fs::write(&leftover, b"half a token").is_ok());
        let old = std::time::SystemTime::now() - STALE_TEMP_AGE * 2;
        let aged = std::fs::File::options()
            .write(true)
            .open(&leftover)
            .and_then(|file| file.set_modified(old));
        assert!(aged.is_ok());
        let fresh = dir.join(".tokens.json.11ee11ee11ee11ee.tmp");
        assert!(std::fs::write(&fresh, b"in flight").is_ok());
        assert!(write_private_file(&path, b"ok").is_ok());
        assert!(!leftover.exists(), "a crashed write's temp file is removed");
        assert!(fresh.exists(), "a recent temp file may be another writer's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_token_file_is_moved_aside_and_storing_works_again() {
        let dir = temp_dir("corrupt");
        let paths = StorePaths::in_dir(&dir);
        assert!(create_private_dir(&dir).is_ok());
        assert!(std::fs::write(paths.token_file(), b"{\"schema_version\": 1, \"tok").is_ok());
        let Ok(store) = FileTokenStore::with_consent(
            &paths.token_file(),
            &paths.legacy_token_file(),
            Consent::granted(),
        ) else {
            panic!("file store");
        };
        let Ok(key) = TokenKey::plex("abc") else {
            panic!("key");
        };
        assert!(store.store(&key, &SecretString::new("fresh")).is_ok());
        assert_eq!(store.load(&key), Ok(Some(SecretString::new("fresh"))));
        let names = names_in(&dir);
        assert!(
            names
                .iter()
                .any(|name| name.starts_with("tokens.json.corrupt-")),
            "the unparsable file is kept aside: {names:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_choice_file_reads_as_no_choice() {
        let dir = temp_dir("corrupt-choice");
        let paths = StorePaths::in_dir(&dir);
        assert!(create_private_dir(&dir).is_ok());
        assert!(std::fs::write(paths.choice_file(), [0xff, 0xfe, 0x00]).is_ok());
        assert_eq!(load_choice(&paths), Ok(None));
        assert_eq!(recorded_backend(&paths), None);
        assert!(!paths.choice_file().exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_corrupt_path_sits_beside_the_original() {
        assert_eq!(
            corrupt_path(Path::new("/cfg/tokens.json"), 42),
            PathBuf::from("/cfg/tokens.json.corrupt-42")
        );
    }

    #[test]
    fn backend_selection_prefers_os_keystores_and_gates_the_file() {
        let implied = Consent::implied_by_sign_in();
        assert_eq!(
            select_backend(true, true, Consent::DECLINED),
            Ok(Backend::CredentialManager)
        );
        assert_eq!(
            select_backend(false, true, Consent::DECLINED),
            Ok(Backend::SecretService)
        );
        assert_eq!(select_backend(false, false, implied), Ok(Backend::File));
        assert_eq!(
            select_backend(false, false, Consent::granted()),
            Ok(Backend::File)
        );
        assert_eq!(
            select_backend(false, false, Consent::DECLINED),
            Err(CoreError::ConsentRequired)
        );
    }

    #[test]
    fn consent_records_say_how_it_was_given() {
        assert_eq!(Consent::granted().recorded_as(), CONSENT_SHOWN_AND_ACCEPTED);
        assert_eq!(
            Consent::implied_by_sign_in().recorded_as(),
            CONSENT_IMPLIED_BY_SIGN_IN
        );
        assert_eq!(Consent::DECLINED.recorded_as(), "");
        for backend in [
            Backend::SecretService,
            Backend::CredentialManager,
            Backend::File,
        ] {
            assert_eq!(Backend::from_recorded(backend.as_str()), Some(backend));
        }
        assert_eq!(Backend::from_recorded("keychain"), None);
        assert!(Backend::File.is_plaintext_at_rest());
        assert!(!Backend::CredentialManager.is_plaintext_at_rest());
    }

    #[test]
    fn a_choice_recorded_before_the_consent_field_still_loads() {
        let dir = temp_dir("old-choice");
        let paths = StorePaths::in_dir(&dir);
        assert!(create_private_dir(&dir).is_ok());
        let old = br#"{"backend":"file-0600","consent_text":"x","decided_at_unix":1}"#;
        assert!(std::fs::write(paths.choice_file(), old).is_ok());
        assert_eq!(recorded_backend(&paths), Some(Backend::File));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stored_keys_round_trip_and_foreign_keys_do_not() {
        let Ok(key) = TokenKey::jellyfin("0123abcd") else {
            panic!("key");
        };
        assert_eq!(TokenKey::from_stored(key.as_str()), Some(key));
        assert_eq!(TokenKey::from_stored("chewvy:other:abc"), None);
        assert_eq!(TokenKey::from_stored("chewvy:plex:"), None);
        assert_eq!(TokenKey::from_stored("plex:abc"), None);
    }
}
