//! Where this app keeps tokens, and what it tells the user about that.
//!
//! [`open_token_store`] is the one way the app opens its token store: on
//! Windows it offers [`plex_core::tokens`] the Credential Manager vault
//! implemented here over `windows-sys` (`CredReadW`/`CredWriteW`/
//! `CredDeleteW`), elsewhere no vault, so Linux uses the Secret Service and
//! macOS (and any machine where neither keystore answers) the owner-only
//! plaintext file.
//!
//! The file fallback is opened with [`Consent::implied_by_sign_in`]: the app
//! does not stop sign-in with a separate question, because the only
//! alternative to the file is not being able to stay signed in at all. What it
//! does instead is say so — [`location_note`] is shown on the Sources screen
//! and names the plaintext file whenever that is where tokens actually are,
//! and the recorded choice (`token-store-choice.json`) says the consent was
//! implied, not that the consent text was shown. docs/ARCHITECTURE.md
//! ("Tokens and secrets") states the same rule.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use plex_core::error::CoreError;
use plex_core::tokens::{
    open_store_with, recorded_backend, Backend, Consent, CredentialVault, StorePaths, TokenStore,
};

/// Open the token store for this machine (see the module doc), recording
/// which backend it is.
///
/// # Errors
///
/// What [`open_store_with`] returns: a storage error when nothing could be
/// opened.
pub fn open_token_store(
    paths: &StorePaths,
    now_unix: i64,
) -> Result<Box<dyn TokenStore>, CoreError> {
    open_store_with(
        paths,
        Consent::implied_by_sign_in(),
        now_unix,
        credential_vault(),
    )
}

/// The OS credential vault this build can offer the token store.
#[must_use]
pub fn credential_vault() -> Option<Box<dyn CredentialVault>> {
    #[cfg(windows)]
    {
        Some(Box::new(windows::CredentialManager))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The operating systems whose wording differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// Linux and the other Unix desktops.
    Linux,
}

impl Platform {
    /// The platform this build is for.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// One sentence saying where tokens are kept, for the Sources screen.
///
/// `backend` is what the last opened store recorded; `None` before any store
/// was opened, when the sentence says what this platform will use. The file
/// sentences always say the token is not encrypted.
#[must_use]
pub fn note_for(backend: Option<Backend>, platform: Platform) -> &'static str {
    match (backend, platform) {
        (Some(Backend::CredentialManager), _) => "Tokens are kept in Windows Credential Manager.",
        (Some(Backend::SecretService), _) => {
            "Tokens are kept in the system keyring (Secret Service)."
        }
        (Some(Backend::File), Platform::Windows) => {
            "Windows Credential Manager could not be used, so tokens are kept in a file in \
             your %APPDATA%\\chewvy folder that only your Windows account can open. The file \
             is not encrypted."
        }
        (Some(Backend::File) | None, Platform::MacOs) => {
            "Tokens are kept in a file in ~/Library/Application Support/chewvy that only \
             your user account can read. The file is not encrypted: the macOS Keychain is \
             not used yet."
        }
        (Some(Backend::File), Platform::Linux) => {
            "No system keyring answered, so tokens are kept in a file in ~/.config/chewvy \
             that only your user account can read. The file is not encrypted."
        }
        (None, Platform::Windows) => "Tokens are kept in Windows Credential Manager.",
        (None, Platform::Linux) => {
            "Tokens are kept in the system keyring (Secret Service), or, when none is \
             running, in a file only your user account can read, which is not encrypted."
        }
    }
}

/// How long [`location_note`] trusts its last read of the recorded choice.
const NOTE_REFRESH: Duration = Duration::from_secs(2);

/// The last recorded backend and when it was read.
static RECORDED: Mutex<Option<(Instant, Option<Backend>)>> = Mutex::new(None);

/// [`note_for`] the backend actually in use on this machine. Called while
/// drawing, so the recorded choice (one small file) is read at most every
/// [`NOTE_REFRESH`], not every frame.
#[must_use]
pub fn location_note() -> &'static str {
    let now = Instant::now();
    let backend = match RECORDED.lock() {
        Ok(mut cached) => match *cached {
            Some((read_at, backend)) if now.duration_since(read_at) < NOTE_REFRESH => backend,
            _ => {
                let backend = read_recorded_backend();
                *cached = Some((now, backend));
                backend
            }
        },
        Err(_) => read_recorded_backend(),
    };
    note_for(backend, Platform::current())
}

fn read_recorded_backend() -> Option<Backend> {
    StorePaths::resolve()
        .ok()
        .and_then(|paths| recorded_backend(&paths))
}

/// The Windows Credential Manager vault: generic credentials, persisted on
/// this machine for this user. Signatures are those of
/// `windows-sys-0.61.2/src/Windows/Win32/Security/Credentials/mod.rs`.
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use plex_core::error::{CoreError, StorageError};
    use plex_core::secret::SecretString;
    use plex_core::tokens::{CredentialVault, CREDENTIAL_MAX_BLOB_BYTES, CREDENTIAL_USER_NAME};
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_NOT_FOUND, ERROR_NO_SUCH_LOGON_SESSION, FILETIME,
    };
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    /// The vault handed to [`plex_core::tokens::open_store_with`].
    pub(super) struct CredentialManager;

    /// `s` as a NUL-terminated UTF-16 string for a `PCWSTR` argument.
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The error for a failed call, by `GetLastError` code; only the code is
    /// logged, never a target's secret.
    fn failure(call: &str, code: u32) -> CoreError {
        log::warn!("Windows Credential Manager: {call} failed with error {code}");
        if code == ERROR_NO_SUCH_LOGON_SESSION {
            CoreError::Storage(StorageError::NoBackend)
        } else {
            CoreError::Storage(StorageError::Io)
        }
    }

    /// Frees a credential `CredReadW` returned, whichever way the read ends.
    struct Owned(*mut CREDENTIALW);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the pointer came from a successful `CredReadW` and is
            // freed exactly once, here.
            unsafe { CredFree(self.0.cast_const().cast()) };
        }
    }

    impl CredentialVault for CredentialManager {
        fn read(&self, target: &str) -> Result<Option<SecretString>, CoreError> {
            let target = wide(target);
            let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
            // SAFETY: `target` is NUL-terminated and outlives the call;
            // `credential` is a valid out-pointer.
            let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
            if ok == 0 {
                // SAFETY: no preconditions; read right after the failed call.
                let code = unsafe { GetLastError() };
                return if code == ERROR_NOT_FOUND {
                    Ok(None)
                } else {
                    Err(failure("CredReadW", code))
                };
            }
            if credential.is_null() {
                return Err(CoreError::Storage(StorageError::Io));
            }
            let owned = Owned(credential);
            // SAFETY: on success `credential` points to a CREDENTIALW the
            // system allocated, valid until `CredFree` (when `owned` drops).
            let record = unsafe { &*owned.0 };
            let size = usize::try_from(record.CredentialBlobSize).unwrap_or(usize::MAX);
            if record.CredentialBlob.is_null() || size == 0 {
                return Ok(None);
            }
            if size > CREDENTIAL_MAX_BLOB_BYTES {
                return Err(CoreError::Storage(StorageError::Payload));
            }
            // SAFETY: the blob is `CredentialBlobSize` bytes owned by the
            // credential, which `owned` keeps alive for this copy.
            let blob = unsafe { std::slice::from_raw_parts(record.CredentialBlob, size) };
            match String::from_utf8(blob.to_vec()) {
                Ok(text) => Ok(Some(SecretString::new(text))),
                Err(err) => {
                    // Not ours, or damaged: do not leave the bytes lying around.
                    let mut bytes = err.into_bytes();
                    bytes.fill(0);
                    Err(CoreError::Storage(StorageError::Payload))
                }
            }
        }

        fn write(&self, target: &str, secret: &SecretString) -> Result<(), CoreError> {
            // The one hand-off of the token to the OS: its bytes become the
            // credential blob, which Credential Manager encrypts at rest.
            let blob = secret.expose().as_bytes();
            if blob.is_empty() || blob.len() > CREDENTIAL_MAX_BLOB_BYTES {
                return Err(CoreError::InvalidInput);
            }
            let size = u32::try_from(blob.len()).map_err(|_| CoreError::InvalidInput)?;
            let target = wide(target);
            let user = wide(CREDENTIAL_USER_NAME);
            let credential = CREDENTIALW {
                Flags: 0,
                Type: CRED_TYPE_GENERIC,
                // CredWriteW only reads these buffers; the `*mut` is the
                // struct's declared type, not a licence to write.
                TargetName: target.as_ptr().cast_mut(),
                Comment: std::ptr::null_mut(),
                LastWritten: FILETIME {
                    dwLowDateTime: 0,
                    dwHighDateTime: 0,
                },
                CredentialBlobSize: size,
                CredentialBlob: blob.as_ptr().cast_mut(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: std::ptr::null_mut(),
                TargetAlias: std::ptr::null_mut(),
                UserName: user.as_ptr().cast_mut(),
            };
            // SAFETY: every pointer in `credential` points into a buffer
            // (`target`, `user`, `blob`) that outlives the call, and the
            // strings are NUL-terminated.
            let ok = unsafe { CredWriteW(&credential, 0) };
            if ok == 0 {
                // SAFETY: no preconditions; read right after the failed call.
                let code = unsafe { GetLastError() };
                return Err(failure("CredWriteW", code));
            }
            Ok(())
        }

        fn remove(&self, target: &str) -> Result<(), CoreError> {
            let target = wide(target);
            // SAFETY: `target` is NUL-terminated and outlives the call.
            let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
            if ok == 0 {
                // SAFETY: no preconditions; read right after the failed call.
                let code = unsafe { GetLastError() };
                if code != ERROR_NOT_FOUND {
                    return Err(failure("CredDeleteW", code));
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_names_the_backend_actually_in_use() {
        for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
            assert!(note_for(Some(Backend::CredentialManager), platform)
                .contains("Windows Credential Manager"));
            assert!(note_for(Some(Backend::SecretService), platform).contains("Secret Service"));
            let file = note_for(Some(Backend::File), platform);
            assert!(file.contains("not encrypted"), "{file}");
            assert!(!file.contains("Keychain is used"), "{file}");
        }
    }

    #[test]
    fn no_platform_claims_a_keystore_it_does_not_use() {
        // macOS has no Keychain backend: nothing may say tokens are in it.
        for backend in [None, Some(Backend::File)] {
            let mac = note_for(backend, Platform::MacOs);
            assert!(
                mac.contains("not encrypted") && mac.contains("not used yet"),
                "{mac}"
            );
        }
        let windows_file = note_for(Some(Backend::File), Platform::Windows);
        assert!(windows_file.contains("could not be used"), "{windows_file}");
        assert!(note_for(None, Platform::Linux).contains("not encrypted"));
    }

    #[test]
    fn only_windows_offers_a_credential_vault() {
        assert_eq!(credential_vault().is_some(), cfg!(windows));
        assert_eq!(Platform::current() == Platform::Windows, cfg!(windows));
    }

    #[test]
    fn the_app_opens_the_file_fallback_with_an_implied_consent() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("plex-app-keystore-{nanos}"));
        let paths = StorePaths::in_dir(&dir);
        if let Ok(store) = open_token_store(&paths, 7) {
            let choice = plex_core::tokens::load_choice(&paths).ok().flatten();
            if store.backend() == Backend::File {
                assert_eq!(
                    choice.map(|choice| choice.consent),
                    Some(plex_core::tokens::CONSENT_IMPLIED_BY_SIGN_IN.to_owned())
                );
            }
            assert_eq!(recorded_backend(&paths), Some(store.backend()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
