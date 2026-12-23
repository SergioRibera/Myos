//! Secrets at rest: the database key, the account's refresh token and
//! account key, follow tokens of received routines.
//!
//! They live in the platform's secret store through `istmo-secure-storage`
//! (Android Keystore, iOS / macOS keychain, DPAPI, Secret Service),
//! namespace [`NAMESPACE`]. Earlier builds kept them in the credential
//! store of [`myos_vault`]: a secret missing from the secure store is
//! looked up there once, moved over (stored, read back, then deleted from
//! the vault) and served. Where the secure store reports itself
//! unavailable (an unsigned macOS build without a keychain access group, a
//! Linux session without a Secret Service default collection) the vault
//! keeps serving, so nothing already stored becomes unreachable.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use istmo::Runtime;
use istmo_secure_storage::{
    Namespace, SecretKey, SecureStorageClient, SecureStorageError, is_valid_name,
};
use myos_app::PlatformError;
use myos_app::platform::SecretStore;
use myos_store::DatabaseKey;
use myos_vault::{Stored, Vault, VaultError};
use zeroize::{Zeroize as _, Zeroizing};

use super::block_on;
use crate::storage::APP_ID;

/// Namespace of every Myos secret in the secure store.
pub const NAMESPACE: &str = "myos";

/// Name of the database key, as the vault named it.
const DATABASE_KEY: &str = "database-key";

/// Service name in errors.
const SERVICE: &str = "secure storage";

/// What the secure store holds for the database key.
#[derive(Debug)]
pub enum StoredKey {
    /// The key.
    Key(DatabaseKey),
    /// Nothing stored.
    Missing,
    /// Nothing in the secure store, and the credential store of earlier
    /// builds (which may still hold the key) could not be checked: not
    /// proof that the key is gone.
    Unconfirmed,
    /// Something was stored but cannot be read back as a key (restored
    /// backup, lost Keystore key). It has been deleted: the database it
    /// protected can never be opened again.
    Lost,
}

/// Why a secret could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum SecretsError {
    /// The secure store failed.
    #[error("secure storage failed")]
    Secure(#[source] SecureStorageError),
    /// The credential store of earlier builds failed.
    #[error("credential store failed")]
    Vault(#[source] VaultError),
    /// The process runtime is not running.
    #[error("istmo runtime unavailable")]
    Runtime(#[source] istmo::IstmoError),
    /// A secret name has no secure-store form.
    #[error("secret name {0:?} cannot be stored")]
    Name(String),
    /// A new database key could not be generated.
    #[error("cannot generate a database key")]
    Generate(#[source] myos_store::Error),
}

/// The secure store, with the move from the vault of earlier builds.
pub struct Secrets {
    /// `None` when the plugin is not wired: the vault serves.
    client: Option<SecureStorageClient>,
    namespace: Namespace,
    /// Set once the secure store said it cannot be used here: the vault
    /// serves from then on.
    vault_only: AtomicBool,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secrets")
            .field("vault_only", &self.vault_only.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

/// The secure-store key of a secret name: valid names stay, `:` (the
/// follow-token separator) becomes `.`.
fn key_of(name: &str) -> Result<SecretKey, SecretsError> {
    let mapped = name.replace(':', ".");
    if is_valid_name(&mapped) {
        SecretKey::new(mapped).map_err(SecretsError::Secure)
    } else {
        Err(SecretsError::Name(name.to_owned()))
    }
}

/// A vault that does not exist here reads as empty.
fn vault() -> Result<Option<Vault>, SecretsError> {
    match Vault::open(APP_ID) {
        Ok(vault) => Ok(Some(vault)),
        Err(VaultError::Unavailable(_)) => Ok(None),
        Err(other) => Err(SecretsError::Vault(other)),
    }
}

impl Secrets {
    /// The secure store of `runtime`; the vault alone when the plugin is
    /// not wired.
    #[must_use]
    pub fn new(runtime: &Arc<Runtime>) -> Self {
        let client = SecureStorageClient::from_runtime(runtime)
            .inspect_err(|err| log::error!("secure storage is not wired: {err}"))
            .ok();
        Self {
            vault_only: AtomicBool::new(client.is_none()),
            client,
            namespace: Namespace::new(NAMESPACE).expect("invariant: the namespace is a valid name"),
        }
    }

    /// The secure store of the process runtime.
    ///
    /// # Errors
    ///
    /// [`SecretsError::Runtime`] when no runtime runs.
    pub fn global() -> Result<Self, SecretsError> {
        let runtime = Runtime::global().map_err(SecretsError::Runtime)?;
        Ok(Self::new(&runtime))
    }

    fn client(&self) -> Result<&SecureStorageClient, SecureStorageError> {
        self.client
            .as_ref()
            .ok_or_else(|| SecureStorageError::Unavailable("plugin not wired".into()))
    }

    /// Whether the secure store is unusable here; remembers it.
    fn unavailable(&self, error: &SecureStorageError) -> bool {
        if matches!(error, SecureStorageError::Unavailable(_)) {
            if !self.vault_only.swap(true, Ordering::Relaxed) {
                log::warn!("{error}; secrets stay in the credential store");
            }
            true
        } else {
            false
        }
    }

    fn load(&self, key: &SecretKey) -> Result<Option<Vec<u8>>, SecureStorageError> {
        block_on(self.client()?.load(&self.namespace, key))
    }

    fn store(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecureStorageError> {
        block_on(self.client()?.store(&self.namespace, key, value.to_vec()))
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecureStorageError> {
        block_on(self.client()?.remove(&self.namespace, key))
    }

    /// Store `value` and read it back: a move from the vault deletes the
    /// old copy only after this.
    fn store_checked(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecureStorageError> {
        self.store(key, value)?;
        match self.load(key)? {
            Some(mut back) if back == value => {
                back.zeroize();
                Ok(())
            }
            Some(mut back) => {
                back.zeroize();
                Err(SecureStorageError::Backend(
                    "read back a different value".into(),
                ))
            }
            None => Err(SecureStorageError::Backend("stored value not found".into())),
        }
    }

    /// The secret `name`.
    ///
    /// # Errors
    ///
    /// The store that failed.
    pub fn secret(&self, name: &str) -> Result<Option<Zeroizing<String>>, SecretsError> {
        if self.vault_only.load(Ordering::Relaxed) {
            return Self::vault_secret(name);
        }
        let key = key_of(name)?;
        match self.load(&key) {
            Ok(Some(bytes)) => match String::from_utf8(bytes) {
                Ok(text) => Ok(Some(Zeroizing::new(text))),
                Err(err) => {
                    err.into_bytes().zeroize();
                    Err(SecretsError::Secure(SecureStorageError::Corrupted))
                }
            },
            Ok(None) => self.move_secret(name, &key),
            Err(error) if self.unavailable(&error) => Self::vault_secret(name),
            Err(error) => Err(SecretsError::Secure(error)),
        }
    }

    /// Move `name` from the vault, if it is there.
    fn move_secret(
        &self,
        name: &str,
        key: &SecretKey,
    ) -> Result<Option<Zeroizing<String>>, SecretsError> {
        let Some(vault) = vault()? else {
            return Ok(None);
        };
        let Some(value) = vault.secret(name).map_err(SecretsError::Vault)? else {
            return Ok(None);
        };
        match self.store_checked(key, value.as_bytes()) {
            Ok(()) => {
                if let Err(err) = vault.forget_secret(name) {
                    log::warn!("moved a secret but the old copy stays: {err}");
                }
            }
            Err(err) => log::warn!("a secret stays in the credential store: {err}"),
        }
        Ok(Some(value))
    }

    fn vault_secret(name: &str) -> Result<Option<Zeroizing<String>>, SecretsError> {
        vault()?.map_or(Ok(None), |vault| {
            vault.secret(name).map_err(SecretsError::Vault)
        })
    }

    /// Store `value` under `name`.
    ///
    /// # Errors
    ///
    /// The store that failed.
    pub fn set_secret(&self, name: &str, value: &str) -> Result<(), SecretsError> {
        if !self.vault_only.load(Ordering::Relaxed) {
            match self.store(&key_of(name)?, value.as_bytes()) {
                Ok(()) => return Ok(()),
                Err(error) if self.unavailable(&error) => {}
                Err(error) => return Err(SecretsError::Secure(error)),
            }
        }
        let vault = Vault::open(APP_ID).map_err(SecretsError::Vault)?;
        vault.set_secret(name, value).map_err(SecretsError::Vault)
    }

    /// Delete `name` from both stores.
    ///
    /// # Errors
    ///
    /// The store that failed.
    pub fn forget_secret(&self, name: &str) -> Result<(), SecretsError> {
        if !self.vault_only.load(Ordering::Relaxed) {
            match self.delete(&key_of(name)?) {
                Ok(()) => {}
                Err(error) if self.unavailable(&error) => {}
                Err(error) => return Err(SecretsError::Secure(error)),
            }
        }
        if let Some(vault) = vault()? {
            vault.forget_secret(name).map_err(SecretsError::Vault)?;
        }
        Ok(())
    }

    /// The database key.
    ///
    /// # Errors
    ///
    /// The store that failed.
    pub fn database_key(&self) -> Result<StoredKey, SecretsError> {
        if self.vault_only.load(Ordering::Relaxed) {
            return Self::vault_key();
        }
        let key = key_of(DATABASE_KEY)?;
        match self.load(&key) {
            Ok(Some(mut bytes)) => {
                let key = <[u8; 32]>::try_from(bytes.as_slice()).ok().map(|mut raw| {
                    let key = DatabaseKey::take(&mut raw);
                    raw.zeroize();
                    key
                });
                bytes.zeroize();
                key.map_or_else(|| self.lose_key(), |key| Ok(StoredKey::Key(key)))
            }
            Ok(None) => self.move_key(&key),
            Err(SecureStorageError::Corrupted) => self.lose_key(),
            Err(error) if self.unavailable(&error) => Self::vault_key(),
            Err(error) => Err(SecretsError::Secure(error)),
        }
    }

    fn lose_key(&self) -> Result<StoredKey, SecretsError> {
        self.delete(&key_of(DATABASE_KEY)?)
            .map_err(SecretsError::Secure)?;
        Ok(StoredKey::Lost)
    }

    /// Move the database key from the vault, if it is there.
    fn move_key(&self, key: &SecretKey) -> Result<StoredKey, SecretsError> {
        let Some(vault) = vault()? else {
            return Ok(StoredKey::Unconfirmed);
        };
        match vault.load().map_err(SecretsError::Vault)? {
            Stored::Key(stored) => {
                match self.store_checked(key, stored.as_bytes()) {
                    Ok(()) => {
                        if let Err(err) = vault.forget() {
                            log::warn!("moved the database key but the old copy stays: {err}");
                        }
                    }
                    Err(err) => log::warn!("the database key stays in the credential store: {err}"),
                }
                Ok(StoredKey::Key(stored))
            }
            Stored::Missing => Ok(StoredKey::Missing),
            Stored::Lost => Ok(StoredKey::Lost),
        }
    }

    fn vault_key() -> Result<StoredKey, SecretsError> {
        let vault = Vault::open(APP_ID).map_err(SecretsError::Vault)?;
        Ok(match vault.load().map_err(SecretsError::Vault)? {
            Stored::Key(key) => StoredKey::Key(key),
            Stored::Missing => StoredKey::Missing,
            Stored::Lost => StoredKey::Lost,
        })
    }

    /// Generate and store a new database key, then return what the store
    /// holds.
    ///
    /// # Errors
    ///
    /// The store that failed, or the key generator.
    pub fn create_database_key(&self) -> Result<DatabaseKey, SecretsError> {
        if !self.vault_only.load(Ordering::Relaxed) {
            let generated = DatabaseKey::generate().map_err(SecretsError::Generate)?;
            match self.store(&key_of(DATABASE_KEY)?, generated.as_bytes()) {
                Ok(()) => {
                    return match self.database_key()? {
                        StoredKey::Key(key) => Ok(key),
                        StoredKey::Missing | StoredKey::Unconfirmed | StoredKey::Lost => {
                            Err(SecretsError::Secure(SecureStorageError::Backend(
                                "stored key not found".into(),
                            )))
                        }
                    };
                }
                Err(error) if self.unavailable(&error) => {}
                Err(error) => return Err(SecretsError::Secure(error)),
            }
        }
        Vault::open(APP_ID)
            .and_then(|vault| vault.create())
            .map_err(SecretsError::Vault)
    }

    /// Delete the database key from both stores.
    ///
    /// # Errors
    ///
    /// The store that failed.
    pub fn forget_database_key(&self) -> Result<(), SecretsError> {
        if !self.vault_only.load(Ordering::Relaxed) {
            match self.delete(&key_of(DATABASE_KEY)?) {
                Ok(()) => {}
                Err(error) if self.unavailable(&error) => {}
                Err(error) => return Err(SecretsError::Secure(error)),
            }
        }
        if let Some(vault) = vault()? {
            vault.forget().map_err(SecretsError::Vault)?;
        }
        Ok(())
    }
}

fn platform_error(error: &SecretsError) -> PlatformError {
    match error {
        SecretsError::Secure(SecureStorageError::Unavailable(_))
        | SecretsError::Vault(VaultError::Unavailable(_))
        | SecretsError::Runtime(_) => PlatformError::Unavailable { service: SERVICE },
        SecretsError::Secure(SecureStorageError::Locked) => {
            PlatformError::Denied { service: SERVICE }
        }
        other => PlatformError::Failed {
            service: SERVICE,
            message: other.to_string(),
        },
    }
}

/// The use cases' [`SecretStore`] over [`Secrets`].
#[derive(Debug)]
pub struct PlatformSecrets(Secrets);

impl PlatformSecrets {
    /// Secrets of `runtime`'s secure store.
    #[must_use]
    pub fn new(runtime: &Arc<Runtime>) -> Self {
        Self(Secrets::new(runtime))
    }
}

impl SecretStore for PlatformSecrets {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, PlatformError> {
        self.0.secret(key).map_err(|err| platform_error(&err))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        self.0
            .set_secret(key, value)
            .map_err(|err| platform_error(&err))
    }

    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        self.0
            .forget_secret(key)
            .map_err(|err| platform_error(&err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_names_map_to_secure_store_keys() {
        assert_eq!(key_of("account").unwrap().as_str(), "account");
        assert_eq!(
            key_of("follow:0193b1b2-7c2e-7a40-8f00-1234567890ab")
                .unwrap()
                .as_str(),
            "follow.0193b1b2-7c2e-7a40-8f00-1234567890ab"
        );
        assert_eq!(key_of(DATABASE_KEY).unwrap().as_str(), "database-key");
        assert!(matches!(key_of("a b"), Err(SecretsError::Name(_))));
    }
}
