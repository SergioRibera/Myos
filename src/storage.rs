//! Opening the user's encrypted database.
//!
//! The key lives in the platform's secret store
//! ([`crate::shell::secrets`], moved there from the credential store of
//! earlier builds on first use); the
//! files live in a private app directory: on Android `noBackupFilesDir`
//! (the key is never in a backup, so the database must not be either), on
//! the other platforms the local data directory, flagged as excluded from
//! backups on iOS / macOS ([`myos_backup`]).

use std::path::{Path, PathBuf};

use myos_store::{DatabaseKey, Store};
use myos_vault::VaultError;

use crate::shell::secrets::{Secrets, SecretsError, StoredKey};

/// App identity, as in `istmo.toml` (`[app] id`): the service name of the
/// credential store of earlier builds.
pub const APP_ID: &str = "rs.sergioribera.myos";

/// File name of the user database inside the data directory.
const DATABASE_FILE: &str = "user.db";

/// Fingerprint of the key the database was made with
/// ([`DatabaseKey::fingerprint`]).
const FINGERPRINT_FILE: &str = "user.db.key-id";

/// Lock file serializing opens across processes.
const LOCK_FILE: &str = ".open.lock";

/// Files that belong to one database.
const DATABASE_FILES: [&str; 6] = [
    "user.db",
    "user.db-wal",
    "user.db-shm",
    "user.derived.db",
    "user.derived.db-wal",
    "user.derived.db-shm",
];

/// Why the database could not be opened.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StorageError {
    /// The data directory could not be created.
    #[error("cannot create the data directory {path}")]
    Directory {
        /// Directory that failed.
        path: PathBuf,
        /// Underlying failure.
        #[source]
        source: std::io::Error,
    },
    /// An unreadable database could not be moved aside.
    #[error("cannot move the unreadable database file {path} aside")]
    SetAside {
        /// File that failed.
        path: PathBuf,
        /// Underlying failure.
        #[source]
        source: std::io::Error,
    },
    /// The lock that serializes opening across processes failed.
    #[error("cannot lock the database directory {path}")]
    Lock {
        /// Lock file.
        path: PathBuf,
        /// Underlying failure.
        #[source]
        source: std::io::Error,
    },
    /// The database exists but the store that may hold its key cannot be
    /// reached: nothing was discarded, the open can be retried.
    #[error("the database key cannot be reached")]
    KeyUnreachable,
    /// The secret store failed or is missing: nothing was discarded, the
    /// open can be retried.
    #[error(transparent)]
    Secrets(#[from] SecretsError),
    /// The database failed to open.
    #[error(transparent)]
    Store(#[from] myos_store::Error),
}

/// Why the database started over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reset {
    /// The key was gone or unreadable (restored backup, reset credential
    /// store), or the stored key is not the one this file was made with:
    /// the old files were moved aside ([`Opened::set_aside`]), never
    /// deleted. The UI offers a server restore or an export import.
    KeyLost,
    /// The stored key is this file's key but the file does not open
    /// (damage): it was moved aside and a new database started.
    Unreadable,
}

/// An opened database.
#[derive(Debug)]
pub struct Opened {
    /// The database.
    pub store: Store,
    /// Set when the previous database had to be replaced.
    pub reset: Option<Reset>,
    /// Where the previous files were moved, when they were.
    pub set_aside: Option<PathBuf>,
}

/// Private app directory: database, reference files.
#[must_use]
pub fn app_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    let base = istmo::path::state_dir();
    #[cfg(not(target_os = "android"))]
    let base = istmo::path::data_local_dir();
    base.to_path_buf()
}

/// Directory holding the database files.
fn database_dir() -> PathBuf {
    app_dir().join("database")
}

/// Create the database directory and keep it out of OS backups (the key
/// never leaves the device, so a restored copy could not be opened). Run on
/// every open: recreating the directory drops the flag.
fn prepare_dir() -> Result<PathBuf, StorageError> {
    let dir = database_dir();
    std::fs::create_dir_all(&dir).map_err(|source| StorageError::Directory {
        path: dir.clone(),
        source,
    })?;
    if let Err(err) = myos_backup::exclude_from_backup(&dir) {
        log::warn!("{err}");
    }
    Ok(dir)
}

/// Where the database key comes from ([`Secrets`] in the app).
pub(crate) trait DatabaseKeys {
    /// The stored key.
    fn database_key(&self) -> Result<StoredKey, SecretsError>;
    /// Store a new key and return what the store holds.
    fn create_database_key(&self) -> Result<DatabaseKey, SecretsError>;
}

impl DatabaseKeys for Secrets {
    fn database_key(&self) -> Result<StoredKey, SecretsError> {
        Self::database_key(self)
    }

    fn create_database_key(&self) -> Result<DatabaseKey, SecretsError> {
        Self::create_database_key(self)
    }
}

/// Open (creating on first run) the user's database.
pub fn open() -> Result<Opened, StorageError> {
    let dir = prepare_dir()?;
    open_in(&dir, &Secrets::global()?)
}

/// Exclusive lock on the database directory, held while the key and the
/// files are decided: two processes starting at once (app and a
/// background task) must not both create a key, the second overwriting the
/// key the first database was made with.
struct DirLock(std::fs::File);

impl DirLock {
    fn acquire(dir: &Path) -> Result<Self, StorageError> {
        let path = dir.join(LOCK_FILE);
        let lock = || -> std::io::Result<std::fs::File> {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)?;
            file.lock()?;
            Ok(file)
        };
        lock()
            .map(Self)
            .map_err(|source| StorageError::Lock { path, source })
    }
}

impl Drop for DirLock {
    fn drop(&mut self) {
        if let Err(err) = self.0.unlock() {
            log::warn!("cannot unlock the database directory: {err}");
        }
    }
}

/// The fingerprint of the key the database in `dir` was made with, when
/// it was recorded.
fn recorded_fingerprint(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(FINGERPRINT_FILE))
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn record_fingerprint(dir: &Path, key: &DatabaseKey) {
    let fingerprint = key.fingerprint();
    if recorded_fingerprint(dir).as_deref() == Some(fingerprint.as_str()) {
        return;
    }
    let path = dir.join(FINGERPRINT_FILE);
    let next = dir.join(format!("{FINGERPRINT_FILE}.next"));
    let written = std::fs::write(&next, &fingerprint).and_then(|()| std::fs::rename(&next, &path));
    if let Err(err) = written {
        log::warn!("cannot record the database key fingerprint: {err}");
    }
}

/// Open the database in `dir` with the key from `keys`. Nothing is ever
/// deleted: files that cannot be opened with the stored key are moved
/// aside, and a secret store that fails or is unavailable is an error the
/// caller can retry.
pub(crate) fn open_in(dir: &Path, keys: &impl DatabaseKeys) -> Result<Opened, StorageError> {
    let _lock = DirLock::acquire(dir)?;
    let path = dir.join(DATABASE_FILE);
    let mut set_aside = None;
    let (key, mut reset) = match keys.database_key()? {
        StoredKey::Key(key) => (key, None),
        StoredKey::Missing | StoredKey::Unconfirmed if !path.exists() => {
            (keys.create_database_key()?, None)
        }
        // The key may still be in a store that could not be reached: try
        // again later rather than start over.
        StoredKey::Unconfirmed => return Err(StorageError::KeyUnreachable),
        StoredKey::Missing | StoredKey::Lost => {
            set_aside = set_aside_files(dir)?;
            (keys.create_database_key()?, Some(Reset::KeyLost))
        }
    };
    let store = match Store::open(&path, &key) {
        Err(myos_store::Error::WrongKey) => {
            // The key is this file's when the recorded fingerprint says so:
            // the file is damaged. Otherwise the stored key is another one.
            reset = Some(
                if recorded_fingerprint(dir).as_deref() == Some(key.fingerprint().as_str()) {
                    Reset::Unreadable
                } else {
                    Reset::KeyLost
                },
            );
            set_aside = set_aside_files(dir)?;
            Store::open(&path, &key)?
        }
        opened => opened?,
    };
    record_fingerprint(dir, &key);
    Ok(Opened {
        store,
        reset,
        set_aside,
    })
}

/// A second connection to an existing database, for background work (sync).
/// Never creates or discards anything: a missing key is an error here.
pub fn open_secondary() -> Result<Store, StorageError> {
    let path = database_dir().join(DATABASE_FILE);
    match Secrets::global()?.database_key()? {
        StoredKey::Key(key) => Ok(Store::open(&path, &key)?),
        StoredKey::Missing | StoredKey::Unconfirmed | StoredKey::Lost => Err(StorageError::Store(
            myos_store::Error::NotFound("database key"),
        )),
    }
}

/// Move the database files in `dir` to `lost-<unix ms>/` next to them,
/// with the key fingerprint they were made with. Returns that directory,
/// `None` when there was nothing to move. The files stay until the user
/// removes the app data: if the key comes back (a secret store that was
/// only unreachable), they can still be opened.
fn set_aside_files(dir: &Path) -> Result<Option<PathBuf>, StorageError> {
    set_aside_with(dir, |from, to| std::fs::rename(from, to))
}

/// [`set_aside_files`] moving each file with `rename`. Journals (`-wal`,
/// `-shm`) go before their database, and a move that fails puts the files
/// already moved back: a journal is never left next to a database it does
/// not belong to, nor a database without its journal.
fn set_aside_with(
    dir: &Path,
    mut rename: impl FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<Option<PathBuf>, StorageError> {
    let mut present: Vec<&str> = DATABASE_FILES
        .into_iter()
        .chain([FINGERPRINT_FILE])
        .filter(|name| dir.join(name).exists())
        .collect();
    present.sort_by_key(|name| !(name.ends_with("-wal") || name.ends_with("-shm")));
    if present.iter().all(|name| *name == FINGERPRINT_FILE) {
        return Ok(None);
    }
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let mut aside = dir.join(format!("lost-{millis}"));
    let mut attempt = 0_u32;
    while aside.exists() {
        attempt += 1;
        aside = dir.join(format!("lost-{millis}-{attempt}"));
    }
    std::fs::create_dir(&aside).map_err(|source| StorageError::SetAside {
        path: aside.clone(),
        source,
    })?;
    for (moved, name) in present.iter().enumerate() {
        let from = dir.join(name);
        if let Err(source) = rename(&from, &aside.join(name)) {
            for back in present.iter().take(moved) {
                if let Err(error) = rename(&aside.join(back), &dir.join(back)) {
                    log::error!("{back} not put back after a failed set-aside: {error}");
                }
            }
            return Err(StorageError::SetAside { path: from, source });
        }
    }
    log::warn!(
        "the database could not be opened with the stored key: moved to {}",
        aside.display()
    );
    Ok(Some(aside))
}

/// Open the database with a passphrase, for systems without a secret
/// store (an unavailable store from [`open`]): the UI asks for it.
pub fn open_with_passphrase(passphrase: &str) -> Result<Opened, StorageError> {
    let dir = prepare_dir()?;
    let store = Store::open(
        dir.join(DATABASE_FILE),
        myos_store::KeySource::Passphrase(passphrase),
    )?;
    Ok(Opened {
        store,
        reset: None,
        set_aside: None,
    })
}

/// Log out: delete the database files and the stored key. Data that was not
/// synced or exported is gone.
pub fn logout(store: Store) -> Result<(), StorageError> {
    // Key first: if deleting the files fails, the next start finds a
    // database without key and discards it.
    match Secrets::global()?.forget_database_key() {
        // Passphrase-unlocked database: no stored key to drop.
        Ok(()) | Err(SecretsError::Vault(VaultError::Unavailable(_))) => {}
        Err(other) => return Err(other.into()),
    }
    store.wipe()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;

    /// A secret store in memory; reads take a moment, so two opens at once
    /// overlap.
    #[derive(Default)]
    struct MemoryKeys {
        key: Mutex<Option<[u8; 32]>>,
        unconfirmed: bool,
    }

    impl MemoryKeys {
        fn holding(key: &DatabaseKey) -> Self {
            Self {
                key: Mutex::new(Some(*key.as_bytes())),
                unconfirmed: false,
            }
        }

        fn current(&self) -> DatabaseKey {
            let mut raw = self.key.lock().unwrap().unwrap();
            DatabaseKey::take(&mut raw)
        }
    }

    impl DatabaseKeys for MemoryKeys {
        fn database_key(&self) -> Result<StoredKey, SecretsError> {
            std::thread::sleep(Duration::from_millis(30));
            let stored = *self.key.lock().unwrap();
            Ok(match stored {
                Some(mut raw) => StoredKey::Key(DatabaseKey::take(&mut raw)),
                None if self.unconfirmed => StoredKey::Unconfirmed,
                None => StoredKey::Missing,
            })
        }

        fn create_database_key(&self) -> Result<DatabaseKey, SecretsError> {
            let key = DatabaseKey::generate().map_err(SecretsError::Generate)?;
            *self.key.lock().unwrap() = Some(*key.as_bytes());
            Ok(key)
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("myos-storage-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _removed = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A database in `dir` made with a key of its own; returns that key.
    fn existing_database(dir: &Path) -> DatabaseKey {
        let keys = MemoryKeys::default();
        let opened = open_in(dir, &keys).unwrap();
        assert!(opened.reset.is_none());
        drop(opened);
        keys.current()
    }

    #[test]
    fn a_set_aside_that_fails_midway_puts_the_files_back() {
        let dir = TempDir::new();
        for name in ["user.db", "user.db-wal", "user.db-shm", "user.derived.db"] {
            std::fs::write(dir.0.join(name), name).unwrap();
        }
        let mut order = Vec::new();
        let result = set_aside_with(&dir.0, |from, to| {
            let name = from.file_name().unwrap().to_string_lossy().into_owned();
            if name == "user.derived.db" && from.parent() == Some(dir.0.as_path()) {
                return Err(std::io::Error::other("disk full"));
            }
            order.push(name);
            std::fs::rename(from, to)
        });
        assert!(result.is_err());
        assert_eq!(
            &order[..3],
            ["user.db-wal", "user.db-shm", "user.db"],
            "journals before their database"
        );
        for name in ["user.db", "user.db-wal", "user.db-shm", "user.derived.db"] {
            assert_eq!(
                std::fs::read_to_string(dir.0.join(name)).unwrap(),
                name,
                "{name} back in place"
            );
        }
    }

    #[test]
    fn a_missing_key_moves_the_old_files_aside_instead_of_deleting_them() {
        let dir = TempDir::new();
        let old_key = existing_database(&dir.0);

        let opened = open_in(&dir.0, &MemoryKeys::default()).unwrap();
        assert_eq!(opened.reset, Some(Reset::KeyLost));
        let aside = opened.set_aside.clone().unwrap();
        drop(opened);
        // The old database still opens with its key where it was moved.
        Store::open(aside.join(DATABASE_FILE), &old_key).unwrap();
        assert_eq!(
            recorded_fingerprint(&aside).as_deref(),
            Some(old_key.fingerprint().as_str())
        );
    }

    #[test]
    fn an_unconfirmed_key_keeps_the_database_and_can_be_retried() {
        let dir = TempDir::new();
        let old_key = existing_database(&dir.0);
        let keys = MemoryKeys {
            unconfirmed: true,
            ..MemoryKeys::default()
        };

        assert!(matches!(
            open_in(&dir.0, &keys),
            Err(StorageError::KeyUnreachable)
        ));
        assert!(keys.key.lock().unwrap().is_none(), "no key was created");
        let retried = open_in(&dir.0, &MemoryKeys::holding(&old_key)).unwrap();
        assert!(retried.reset.is_none());
        assert!(retried.set_aside.is_none());
    }

    #[test]
    fn another_key_and_a_damaged_file_are_told_apart_and_both_kept() {
        let dir = TempDir::new();
        let old_key = existing_database(&dir.0);

        // Another key than the file's.
        let other = MemoryKeys::default();
        other.create_database_key().unwrap();
        let opened = open_in(&dir.0, &other).unwrap();
        assert_eq!(opened.reset, Some(Reset::KeyLost));
        let aside = opened.set_aside.clone().unwrap();
        drop(opened);
        Store::open(aside.join(DATABASE_FILE), &old_key).unwrap();

        // The right key, a damaged file.
        let key = other.current();
        std::fs::write(dir.0.join(DATABASE_FILE), vec![0x5a; 8192]).unwrap();
        let opened = open_in(&dir.0, &MemoryKeys::holding(&key)).unwrap();
        assert_eq!(opened.reset, Some(Reset::Unreadable));
        let damaged = opened.set_aside.unwrap();
        assert_eq!(
            std::fs::read(damaged.join(DATABASE_FILE)).unwrap(),
            vec![0x5a; 8192]
        );
    }

    #[test]
    fn two_first_opens_at_once_end_with_one_key() {
        let dir = TempDir::new();
        let keys = std::sync::Arc::new(MemoryKeys::default());
        let opens: Vec<_> = (0..2)
            .map(|_| {
                let dir = dir.0.clone();
                let keys = std::sync::Arc::clone(&keys);
                std::thread::spawn(move || {
                    let opened = open_in(&dir, keys.as_ref()).unwrap();
                    (opened.reset, opened.set_aside)
                })
            })
            .collect();
        for open in opens {
            assert_eq!(open.join().unwrap(), (None, None));
        }
        Store::open(dir.0.join(DATABASE_FILE), &keys.current()).unwrap();
    }
}
