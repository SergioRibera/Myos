//! The platform services the use cases need, as this shell provides them.
//!
//! - Secrets live in the platform credential store ([`myos_vault`]), next to
//!   the database key: istmo has no general secure-storage plugin.
//! - Device settings live in the platform key-value store
//!   (`istmo-data-store`, [`settings`]).
//! - Sign-in goes through `istmo-google-sign-in` and `istmo-web-auth`
//!   ([`sign_in`]), reminders through `istmo-notifications`
//!   ([`notifier`]), health data through `istmo-health` ([`health`]).
//! - Database files and reference files come from [`crate::storage`] and
//!   [`crate::reference`].

pub mod health;
pub mod notifier;
pub mod settings;
pub mod sign_in;

use myos_app::PlatformError;
use myos_app::platform::{SecretStore, StoreOpener};
use myos_store::Store;
use myos_store::catalog::Reference;
use myos_vault::Vault;
use zeroize::Zeroizing;

use crate::storage;

/// Secrets in the platform credential store.
#[derive(Debug, Default)]
pub struct VaultSecrets;

fn vault() -> Result<Vault, PlatformError> {
    Vault::open(storage::APP_ID).map_err(|err| PlatformError::Failed {
        service: "credential store",
        message: err.to_string(),
    })
}

/// A plugin call made from the blocking platform traits.
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    pollster::block_on(future)
}

fn failed(err: &impl std::fmt::Display) -> PlatformError {
    PlatformError::Failed {
        service: "credential store",
        message: err.to_string(),
    }
}

impl SecretStore for VaultSecrets {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, PlatformError> {
        vault()?.secret(key).map_err(|err| failed(&err))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        vault()?.set_secret(key, value).map_err(|err| failed(&err))
    }

    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        vault()?.forget_secret(key).map_err(|err| failed(&err))
    }
}

/// The user database files of this shell.
#[derive(Debug, Default)]
pub struct DatabaseFiles;

impl StoreOpener for DatabaseFiles {
    fn open_secondary(&self) -> Result<Store, myos_store::Error> {
        storage::open_secondary().map_err(into_store)
    }

    fn reset(&self, store: Store) -> Result<Store, myos_store::Error> {
        storage::logout(store).map_err(into_store)?;
        let mut opened = storage::open().map_err(into_store)?;
        if let Err(err) = crate::reference::install_catalog(&mut opened.store) {
            log::warn!("catalog unavailable after reset: {err}");
        }
        Ok(opened.store)
    }

    fn attach_references(&self, store: &mut Store) -> Result<(), myos_store::Error> {
        let catalog = crate::reference::reference_dir().join("catalog.db");
        if catalog.is_file() {
            store.attach_reference(Reference::Catalog, &catalog)?;
        }
        Ok(())
    }
}

/// Every storage failure seen by the use cases as a database error.
fn into_store(error: storage::StorageError) -> myos_store::Error {
    match error {
        storage::StorageError::Store(error) => error,
        other => myos_store::Error::Io(std::io::Error::other(other)),
    }
}
