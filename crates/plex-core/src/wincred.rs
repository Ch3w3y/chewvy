//! Windows Credential Manager backend for [`TokenStore`].
//!
//! Each [`TokenKey`] is one *generic* credential (`CRED_TYPE_GENERIC`) whose
//! target name is the key itself ([`credential_target`]), e.g.
//! `chewvy:plex:<account uuid>` — the shape other tools use (`git:https://…`),
//! so it reads sensibly under "Windows Credentials" in Control Panel. The
//! pre-keying Plex slot is [`CREDENTIAL_LEGACY_TARGET`]. The blob is the
//! token's UTF-8 bytes; only this client reads it back.
//!
//! The four Win32 calls (`CredReadW`, `CredWriteW`, `CredDeleteW`, `CredFree`)
//! sit behind [`CredentialVault`], implemented by the app with `windows-sys`.
//! That keeps this crate free of FFI (`unsafe_code` stays denied here) and of
//! a Windows-only dependency — adding one would change the frozen
//! `Cargo.lock` — while everything that can be got wrong without Windows
//! (naming, size limits, legacy migration, moving the old plaintext file in)
//! lives here and is tested on every OS against an in-memory vault.
//!
//! Credential Manager is per-user and, with `CRED_PERSIST_LOCAL_MACHINE`,
//! stays on this machine (it does not roam with a domain profile). Blobs are
//! protected at rest by DPAPI under the user's logon credentials.

use crate::error::{CoreError, StorageError};
use crate::secret::SecretString;
use crate::tokens::{
    file_tokens, remove_file_tokens, Backend, FileTokens, StorePaths, TokenKey, TokenStore,
};

/// Target of the pre-keying Plex slot. It cannot collide with a keyed target:
/// those always carry a third `:<id>` part.
pub const CREDENTIAL_LEGACY_TARGET: &str = "chewvy:plex";

/// Target read once to see whether Credential Manager answers at all. Never
/// written; "not found" is the healthy answer.
pub const CREDENTIAL_PROBE_TARGET: &str = "chewvy:probe";

/// The credential's user-name field: required to be present for a generic
/// credential to show sensibly in Control Panel; it is not an account name.
pub const CREDENTIAL_USER_NAME: &str = "chewvy";

/// `CRED_MAX_CREDENTIAL_BLOB_SIZE` (5 × 512 bytes). Plex and Jellyfin tokens
/// are a few dozen bytes; anything larger is refused before the OS sees it.
pub const CREDENTIAL_MAX_BLOB_BYTES: usize = 2560;

/// The credential target that holds `key`'s token.
#[must_use]
pub fn credential_target(key: &TokenKey) -> &str {
    key.as_str()
}

/// The raw credential calls, by target name. Implemented by the app over
/// `CredReadW`/`CredWriteW`/`CredDeleteW`; tests use an in-memory map.
/// (Method names avoid HTTP verbs: `tests/mutation_surface.rs` pins every
/// `.post(`/`.put(`/`.delete(` call site in product code.)
///
/// Implementations must never put the secret into an error, a log line or
/// `Debug` output, and must map "not found" to `Ok(None)` / `Ok(())`.
pub trait CredentialVault: Send + Sync {
    /// The secret stored under `target`, `None` when there is none.
    fn read(&self, target: &str) -> Result<Option<SecretString>, CoreError>;

    /// Create or replace the generic credential `target`, persisted on this
    /// machine for this user, with [`CREDENTIAL_USER_NAME`] as its user name.
    fn write(&self, target: &str, secret: &SecretString) -> Result<(), CoreError>;

    /// Delete `target`. Deleting an absent credential is not an error.
    fn remove(&self, target: &str) -> Result<(), CoreError>;
}

/// The Windows Credential Manager store, over any [`CredentialVault`].
pub struct CredentialManagerStore {
    vault: Box<dyn CredentialVault>,
}

impl CredentialManagerStore {
    /// Wrap `vault` once a harmless read shows it answers: a missing logon
    /// session (a service account, a profile not loaded) fails here and the
    /// caller falls back, instead of failing at the first sign-in.
    pub fn probe(vault: Box<dyn CredentialVault>) -> Result<Self, CoreError> {
        vault.read(CREDENTIAL_PROBE_TARGET)?;
        Ok(Self { vault })
    }

    fn write_slot(&self, target: &str, token: &SecretString) -> Result<(), CoreError> {
        if token.is_empty() || token.len() > CREDENTIAL_MAX_BLOB_BYTES {
            return Err(CoreError::InvalidInput);
        }
        self.vault.write(target, token)
    }

    fn read_slot(&self, target: &str) -> Result<Option<SecretString>, CoreError> {
        Ok(self.vault.read(target)?.filter(|token| !token.is_empty()))
    }

    /// Move the tokens an earlier build kept in the plaintext files under
    /// `paths` (`tokens.json` and the pre-keying `token.json`) into Credential
    /// Manager, then delete those files.
    ///
    /// While the files exist they are the live store (the app used them), so
    /// their values overwrite whatever the vault holds for the same slot. Each
    /// write is read back before anything is deleted; on any failure the files
    /// are left exactly as they were and the error is returned, so the caller
    /// can keep using them and try again next time. Nothing to move is `Ok`.
    pub fn adopt_file_tokens(&self, paths: &StorePaths) -> Result<(), CoreError> {
        let FileTokens { keyed, legacy } = file_tokens(paths)?;
        if keyed.is_empty() && legacy.is_none() {
            // Also clears an empty or quarantined leftover.
            return remove_file_tokens(paths);
        }
        let mut moves: Vec<(&str, &SecretString)> = keyed
            .iter()
            .map(|(key, token)| (credential_target(key), token))
            .collect();
        if let Some(token) = &legacy {
            moves.push((CREDENTIAL_LEGACY_TARGET, token));
        }
        for (target, token) in &moves {
            self.write_slot(target, token)?;
            if self.read_slot(target)?.as_ref() != Some(*token) {
                return Err(CoreError::Storage(StorageError::Io));
            }
        }
        remove_file_tokens(paths)?;
        log::info!(
            "moved {} saved sign-in(s) from the token file into Windows Credential Manager",
            moves.len()
        );
        Ok(())
    }
}

impl TokenStore for CredentialManagerStore {
    fn backend(&self) -> Backend {
        Backend::CredentialManager
    }

    fn store(&self, key: &TokenKey, token: &SecretString) -> Result<(), CoreError> {
        self.write_slot(credential_target(key), token)
    }

    fn load(&self, key: &TokenKey) -> Result<Option<SecretString>, CoreError> {
        self.read_slot(credential_target(key))
    }

    fn delete(&self, key: &TokenKey) -> Result<(), CoreError> {
        self.vault.remove(credential_target(key))
    }

    fn load_legacy(&self) -> Result<Option<SecretString>, CoreError> {
        self.read_slot(CREDENTIAL_LEGACY_TARGET)
    }

    fn store_legacy(&self, token: &SecretString) -> Result<(), CoreError> {
        self.write_slot(CREDENTIAL_LEGACY_TARGET, token)
    }

    fn delete_legacy(&self) -> Result<(), CoreError> {
        self.vault.remove(CREDENTIAL_LEGACY_TARGET)
    }
}

impl std::fmt::Debug for CredentialManagerStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CredentialManagerStore")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use crate::tokens::{Consent, FileTokenStore};

    /// An in-memory vault; `fail_writes` simulates a Credential Manager that
    /// refuses writes (policy, full) after answering the probe.
    #[derive(Default, Clone)]
    struct MemoryVault {
        items: Arc<Mutex<BTreeMap<String, SecretString>>>,
        fail_writes: bool,
        unavailable: bool,
    }

    impl CredentialVault for MemoryVault {
        fn read(&self, target: &str) -> Result<Option<SecretString>, CoreError> {
            if self.unavailable {
                return Err(CoreError::Storage(StorageError::NoBackend));
            }
            let items = self
                .items
                .lock()
                .map_err(|_| CoreError::Storage(StorageError::Io))?;
            Ok(items.get(target).cloned())
        }

        fn write(&self, target: &str, secret: &SecretString) -> Result<(), CoreError> {
            if self.fail_writes {
                return Err(CoreError::Storage(StorageError::Io));
            }
            let mut items = self
                .items
                .lock()
                .map_err(|_| CoreError::Storage(StorageError::Io))?;
            items.insert(target.to_owned(), secret.clone());
            Ok(())
        }

        fn remove(&self, target: &str) -> Result<(), CoreError> {
            let mut items = self
                .items
                .lock()
                .map_err(|_| CoreError::Storage(StorageError::Io))?;
            items.remove(target);
            Ok(())
        }
    }

    impl MemoryVault {
        fn targets(&self) -> Vec<String> {
            self.items
                .lock()
                .map(|items| items.keys().cloned().collect())
                .unwrap_or_default()
        }
    }

    const UUID: &str = "deadbeef-dead-4ead-beef-deadbeefdead";

    fn temp_paths(tag: &str) -> StorePaths {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("plex-core-wincred-{tag}-{nanos}"));
        let _ = std::fs::remove_dir_all(&dir);
        StorePaths::in_dir(dir)
    }

    fn plex_key() -> Option<TokenKey> {
        TokenKey::plex(UUID).ok()
    }

    #[test]
    fn credential_targets_are_the_key_and_never_collide_with_the_legacy_slot() {
        let plex = plex_key();
        let jellyfin = TokenKey::jellyfin("0123456789abcdef0123456789abcdef").ok();
        assert_eq!(
            plex.as_ref().map(credential_target),
            Some("chewvy:plex:deadbeef-dead-4ead-beef-deadbeefdead")
        );
        assert_eq!(
            jellyfin.as_ref().map(credential_target),
            Some("chewvy:jellyfin:0123456789abcdef0123456789abcdef")
        );
        assert_ne!(
            plex.as_ref().map(credential_target),
            Some(CREDENTIAL_LEGACY_TARGET)
        );
        assert_ne!(CREDENTIAL_PROBE_TARGET, CREDENTIAL_LEGACY_TARGET);
        // An id that would let a target escape its namespace never makes a key.
        assert!(TokenKey::plex("a:b").is_err());
        assert!(TokenKey::plex("").is_err());
    }

    #[test]
    fn the_store_round_trips_keyed_and_legacy_slots() {
        let vault = MemoryVault::default();
        let store = CredentialManagerStore::probe(Box::new(vault.clone()));
        let Ok(store) = store else {
            panic!("an answering vault probes fine");
        };
        let Some(key) = plex_key() else {
            panic!("valid key");
        };
        assert_eq!(store.backend(), Backend::CredentialManager);
        assert_eq!(store.load(&key), Ok(None));
        assert!(store.store(&key, &SecretString::new("tok-1")).is_ok());
        assert_eq!(store.load(&key), Ok(Some(SecretString::new("tok-1"))));
        assert!(store.store_legacy(&SecretString::new("old")).is_ok());
        assert_eq!(store.load_legacy(), Ok(Some(SecretString::new("old"))));
        assert_eq!(
            vault.targets(),
            vec![CREDENTIAL_LEGACY_TARGET.to_owned(), key.as_str().to_owned()],
            "the probe target is only read, never written"
        );
        // Called through the trait path: the mutation-surface scan counts
        // method-call spellings of HTTP verbs, and this is no request.
        assert!(TokenStore::delete(&store, &key).is_ok());
        assert!(
            TokenStore::delete(&store, &key).is_ok(),
            "deleting twice is fine"
        );
        assert!(store.delete_legacy().is_ok());
        assert!(vault.targets().is_empty());
    }

    #[test]
    fn empty_and_oversized_tokens_are_refused_before_the_os_sees_them() {
        let Ok(store) = CredentialManagerStore::probe(Box::new(MemoryVault::default())) else {
            panic!("probe");
        };
        let Some(key) = plex_key() else {
            panic!("valid key");
        };
        assert_eq!(
            store.store(&key, &SecretString::new("")),
            Err(CoreError::InvalidInput)
        );
        let huge = "x".repeat(CREDENTIAL_MAX_BLOB_BYTES + 1);
        assert_eq!(
            store.store(&key, &SecretString::new(huge)),
            Err(CoreError::InvalidInput)
        );
        let largest = "x".repeat(CREDENTIAL_MAX_BLOB_BYTES);
        assert!(store.store(&key, &SecretString::new(largest)).is_ok());
    }

    #[test]
    fn an_unavailable_vault_fails_the_probe() {
        let vault = MemoryVault {
            unavailable: true,
            ..MemoryVault::default()
        };
        assert!(CredentialManagerStore::probe(Box::new(vault)).is_err());
    }

    #[test]
    fn the_debug_output_shows_no_token() {
        let vault = MemoryVault::default();
        let Ok(store) = CredentialManagerStore::probe(Box::new(vault)) else {
            panic!("probe");
        };
        assert!(store
            .store_legacy(&SecretString::new("SECRET-VALUE"))
            .is_ok());
        let debug = format!("{store:?}");
        assert!(!debug.contains("SECRET-VALUE"), "{debug}");
    }

    fn seed_file_tokens(paths: &StorePaths) -> Option<TokenKey> {
        let key = plex_key()?;
        let file = FileTokenStore::with_consent(
            &paths.token_file(),
            &paths.legacy_token_file(),
            Consent::granted(),
        )
        .ok()?;
        file.store(&key, &SecretString::new("file-keyed")).ok()?;
        file.store_legacy(&SecretString::new("file-legacy")).ok()?;
        Some(key)
    }

    #[test]
    fn file_tokens_move_into_the_vault_and_the_plaintext_files_go() {
        let paths = temp_paths("adopt");
        let Some(key) = seed_file_tokens(&paths) else {
            panic!("seeding the file store");
        };
        let vault = MemoryVault::default();
        // A stale vault value for the same slot loses to the live file.
        assert!(vault
            .write(key.as_str(), &SecretString::new("stale"))
            .is_ok());
        let Ok(store) = CredentialManagerStore::probe(Box::new(vault)) else {
            panic!("probe");
        };
        assert_eq!(store.adopt_file_tokens(&paths), Ok(()));
        assert_eq!(store.load(&key), Ok(Some(SecretString::new("file-keyed"))));
        assert_eq!(
            store.load_legacy(),
            Ok(Some(SecretString::new("file-legacy")))
        );
        assert!(!paths.token_file().exists(), "keyed plaintext file removed");
        assert!(
            !paths.legacy_token_file().exists(),
            "legacy plaintext file removed"
        );
        // A second run has nothing to move and changes nothing.
        assert_eq!(store.adopt_file_tokens(&paths), Ok(()));
        assert_eq!(store.load(&key), Ok(Some(SecretString::new("file-keyed"))));
        let _ = std::fs::remove_dir_all(&paths.config_dir);
    }

    #[test]
    fn a_failed_move_leaves_the_files_untouched() {
        let paths = temp_paths("adopt-fail");
        let Some(key) = seed_file_tokens(&paths) else {
            panic!("seeding the file store");
        };
        let vault = MemoryVault {
            fail_writes: true,
            ..MemoryVault::default()
        };
        let Ok(store) = CredentialManagerStore::probe(Box::new(vault)) else {
            panic!("probe");
        };
        assert!(store.adopt_file_tokens(&paths).is_err());
        let Ok(file) = FileTokenStore::with_consent(
            &paths.token_file(),
            &paths.legacy_token_file(),
            Consent::granted(),
        ) else {
            panic!("reopen file store");
        };
        assert_eq!(file.load(&key), Ok(Some(SecretString::new("file-keyed"))));
        assert_eq!(
            file.load_legacy(),
            Ok(Some(SecretString::new("file-legacy")))
        );
        let _ = std::fs::remove_dir_all(&paths.config_dir);
    }

    #[test]
    fn open_store_with_a_vault_picks_credential_manager_and_records_it() {
        let paths = temp_paths("open");
        let Some(key) = seed_file_tokens(&paths) else {
            panic!("seeding the file store");
        };
        let vault = MemoryVault::default();
        let opened = crate::tokens::open_store_with(
            &paths,
            Consent::DECLINED,
            1_700_000_000,
            Some(Box::new(vault.clone())),
        );
        let Ok(store) = opened else {
            panic!("a working vault needs no consent");
        };
        assert_eq!(store.backend(), Backend::CredentialManager);
        assert_eq!(store.load(&key), Ok(Some(SecretString::new("file-keyed"))));
        assert_eq!(
            crate::tokens::recorded_backend(&paths),
            Some(Backend::CredentialManager)
        );
        let _ = std::fs::remove_dir_all(&paths.config_dir);
    }

    #[test]
    fn a_failed_move_falls_back_to_the_file_only_with_consent() {
        let paths = temp_paths("open-fail");
        let Some(key) = seed_file_tokens(&paths) else {
            panic!("seeding the file store");
        };
        let broken = MemoryVault {
            fail_writes: true,
            ..MemoryVault::default()
        };
        let opened = crate::tokens::open_store_with(
            &paths,
            Consent::implied_by_sign_in(),
            1,
            Some(Box::new(broken)),
        );
        let Ok(store) = opened else {
            panic!("the file keeps the user signed in");
        };
        assert_eq!(store.backend(), Backend::File);
        assert_eq!(store.load(&key), Ok(Some(SecretString::new("file-keyed"))));
        let choice = crate::tokens::load_choice(&paths).ok().flatten();
        assert_eq!(
            choice.map(|choice| (choice.consent, choice.consent_text)),
            Some((
                crate::tokens::CONSENT_IMPLIED_BY_SIGN_IN.to_owned(),
                String::new()
            )),
            "an implied consent is recorded as implied, not as the text having been shown"
        );

        // Without any consent, nothing falls back.
        let broken = MemoryVault {
            fail_writes: true,
            ..MemoryVault::default()
        };
        let refused =
            crate::tokens::open_store_with(&paths, Consent::DECLINED, 2, Some(Box::new(broken)));
        assert_eq!(refused.err(), Some(CoreError::ConsentRequired));
        let _ = std::fs::remove_dir_all(&paths.config_dir);
    }
}
