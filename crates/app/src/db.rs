//! The user's database as the use cases share it.
//!
//! One connection serves the UI's reads and writes; the sync thread opens
//! its own ([`StoreOpener::open_secondary`]). Every local write and every
//! sync that applied rows bumps [`Database::changes`], so screens re-read.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use myos_store::Store;

use crate::error::AppError;
use crate::observe::Observable;
use crate::platform::StoreOpener;

type Hook = Box<dyn Fn() + Send + Sync>;

/// The user database, or the reason it is unavailable.
pub struct Database {
    store: Mutex<Option<Store>>,
    opener: Arc<dyn StoreOpener>,
    changes: Observable<u64>,
    after_write: OnceLock<Hook>,
    region_week_start: Mutex<jiff::civil::Weekday>,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database")
            .field("open", &self.is_open())
            .field("changes", &self.changes.get())
            .finish_non_exhaustive()
    }
}

impl Database {
    /// Wrap the opened database (`None` when it could not be opened: every
    /// screen then shows [`crate::ErrorId::DatabaseUnavailable`]).
    #[must_use]
    pub fn new(store: Option<Store>, opener: Arc<dyn StoreOpener>) -> Self {
        Self {
            store: Mutex::new(store),
            opener,
            changes: Observable::new(0),
            after_write: OnceLock::new(),
            region_week_start: Mutex::new(jiff::civil::Weekday::Monday),
        }
    }

    /// The region's first day of the week (the system's formats): weeks
    /// start on it while the user has chosen none. Every connection
    /// follows it, and screens re-read.
    pub fn set_region_week_start(&self, start: jiff::civil::Weekday) {
        *self
            .region_week_start
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = start;
        if let Some(store) = self.lock().as_mut() {
            store.set_region_week_start(start);
        }
        self.touched();
    }

    pub(crate) fn region_week_start(&self) -> jiff::civil::Weekday {
        *self
            .region_week_start
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the database is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.lock().is_some()
    }

    /// Bumped after every change of local data (writes, sync, erase):
    /// subscribe and re-read.
    #[must_use]
    pub fn changes(&self) -> Observable<u64> {
        self.changes.clone()
    }

    /// Read through the database.
    pub fn read<T>(
        &self,
        operation: &'static str,
        read: impl FnOnce(&Store) -> Result<T, myos_store::Error>,
    ) -> Result<T, AppError> {
        let guard = self.lock();
        let store = guard.as_ref().ok_or(AppError::DatabaseUnavailable)?;
        let result = read(store);
        drop(guard);
        result.map_err(|source| AppError::store(operation, source))
    }

    /// Write through the database; screens re-read and sync is asked to
    /// run afterwards.
    pub fn write<T>(
        &self,
        operation: &'static str,
        write: impl FnOnce(&mut Store) -> Result<T, myos_store::Error>,
    ) -> Result<T, AppError> {
        let mut guard = self.lock();
        let store = guard.as_mut().ok_or(AppError::DatabaseUnavailable)?;
        let result = write(store);
        drop(guard);
        let result = result.map_err(|source| AppError::store(operation, source));
        if result.is_ok() {
            self.touched();
            if let Some(hook) = self.after_write.get() {
                hook();
            }
        }
        result
    }

    /// Update derived caches (volume, records): not a change of the user's
    /// data, so screens are not told and sync is not asked to run.
    pub(crate) fn refresh<T>(
        &self,
        operation: &'static str,
        refresh: impl FnOnce(&mut Store) -> Result<T, myos_store::Error>,
    ) -> Result<T, AppError> {
        let mut guard = self.lock();
        let store = guard.as_mut().ok_or(AppError::DatabaseUnavailable)?;
        let result = refresh(store);
        drop(guard);
        result.map_err(|source| AppError::store(operation, source))
    }

    /// Run `change` on the store for work that is not a user write
    /// (attaching or replacing reference files), then tell screens to
    /// re-read.
    pub fn with_store<T>(&self, change: impl FnOnce(&mut Store) -> T) -> Result<T, AppError> {
        let mut guard = self.lock();
        let store = guard.as_mut().ok_or(AppError::DatabaseUnavailable)?;
        let result = change(store);
        drop(guard);
        self.touched();
        Ok(result)
    }

    /// Local data changed outside [`Database::write`] (sync applied rows).
    pub fn touched(&self) {
        self.changes
            .update(|revision| *revision = revision.wrapping_add(1));
    }

    /// A second connection for background work, with the reference files
    /// attached (derived caches built on it need the catalog) and the
    /// region's week start. Call [`Database::follow`] before each use: the
    /// region can change while it is open. A reference file that does not
    /// attach (damaged, newer) is logged and left out: sync still runs, and
    /// what needs the catalog (the derived refresh behind the summary)
    /// refuses on its own.
    pub(crate) fn open_secondary(&self) -> Result<Store, AppError> {
        let mut store = self
            .opener
            .open_secondary()
            .map_err(|source| AppError::store("open sync connection", source))?;
        if let Err(error) = self.opener.attach_references(&mut store) {
            log::warn!("reference files not attached to the sync connection: {error}");
        }
        self.follow(&mut store);
        Ok(store)
    }

    /// Bring a connection from [`Database::open_secondary`] up to the
    /// settings the main connection follows (the region's week start).
    pub(crate) fn follow(&self, store: &mut Store) {
        store.set_region_week_start(self.region_week_start());
    }

    /// Open the database when it could not be opened at start; no-op when
    /// it is open. Screens re-read on success.
    pub(crate) fn reopen(&self) -> Result<(), AppError> {
        let mut guard = self.lock();
        if guard.is_some() {
            return Ok(());
        }
        let mut store = self
            .opener
            .open_primary()
            .map_err(|source| AppError::store("open the database", source))?;
        store.set_region_week_start(self.region_week_start());
        *guard = Some(store);
        drop(guard);
        self.touched();
        Ok(())
    }

    /// Erase every local row and start a fresh database.
    pub(crate) fn reset(&self) -> Result<(), AppError> {
        let mut guard = self.lock();
        let store = guard.take().ok_or(AppError::DatabaseUnavailable)?;
        let mut fresh = self
            .opener
            .reset(store)
            .map_err(|source| AppError::store("erase local data", source))?;
        fresh.set_region_week_start(self.region_week_start());
        *guard = Some(fresh);
        drop(guard);
        self.touched();
        Ok(())
    }

    /// Run `hook` after every successful write (sync scheduling).
    pub(crate) fn on_write(&self, hook: impl Fn() + Send + Sync + 'static) {
        if self.after_write.set(Box::new(hook)).is_err() {
            log::warn!("write hook installed twice");
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Store>> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Device settings that tell screens to re-read after every change, like a
/// database write does: screens read settings (onboarding progress, panel
/// mode, density) through the same revision.
pub(crate) struct NotifyingSettings {
    inner: Arc<dyn crate::platform::KeyValue>,
    db: std::sync::Weak<Database>,
}

impl NotifyingSettings {
    pub(crate) fn new(
        inner: Arc<dyn crate::platform::KeyValue>,
        db: std::sync::Weak<Database>,
    ) -> Self {
        Self { inner, db }
    }

    fn touched(&self) {
        if let Some(db) = self.db.upgrade() {
            db.touched();
        }
    }
}

impl crate::platform::KeyValue for NotifyingSettings {
    fn get(&self, key: &str) -> Result<Option<String>, crate::error::PlatformError> {
        self.inner.get(key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), crate::error::PlatformError> {
        self.inner.set(key, value)?;
        self.touched();
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), crate::error::PlatformError> {
        self.inner.remove(key)?;
        self.touched();
        Ok(())
    }
}
