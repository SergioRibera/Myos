//! The platform services the use cases need, as this shell provides them.
//!
//! - Secrets live in the platform's secret store (`istmo-secure-storage`,
//!   [`secrets`]), next to the database key.
//! - Device settings live in the platform key-value store
//!   (`istmo-data-store`, [`settings`]).
//! - Sign-in goes through `istmo-google-sign-in` and `istmo-web-auth`
//!   ([`sign_in`]), reminders through `istmo-notifications`
//!   ([`notifier`]), remote push through its UnifiedPush feature
//!   ([`push`]), health data through `istmo-health` ([`health`]).
//! - Database files and reference files come from [`crate::storage`] and
//!   [`crate::reference`].

pub mod health;
pub mod notifier;
pub mod push;
pub mod secrets;
pub mod settings;
pub mod sign_in;

use myos_app::platform::StoreOpener;
use myos_store::Store;
use myos_store::catalog::Reference;

use crate::storage;

/// A plugin call made from the blocking platform traits.
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    pollster::block_on(future)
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

    fn open_primary(&self) -> Result<Store, myos_store::Error> {
        let mut opened = storage::open().map_err(into_store)?;
        if let Some(reset) = opened.reset {
            log::warn!("database started over on reopen: {reset:?}");
        }
        if let Err(err) = crate::reference::install_catalog(&mut opened.store) {
            log::warn!("catalog unavailable: {err}");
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
