//! Device settings in the platform key-value store (`istmo-data-store`:
//! `SharedPreferences`, `UserDefaults`, a file on desktop).
//!
//! Earlier builds kept them in `settings.tsv` in the private app
//! directory; its entries are copied in once and the file is removed.

use std::path::PathBuf;
use std::sync::Arc;

use istmo::Runtime;
use istmo_data_store::{DataStoreClient, DataStoreConfig};
use myos_app::PlatformError;
use myos_app::platform::KeyValue;

use super::block_on;
use crate::storage;

/// Namespace of the app's settings in the store.
const NAMESPACE: &str = "myos";
/// File earlier builds kept the settings in.
const LEGACY_FILE: &str = "settings.tsv";
const SERVICE: &str = "settings";

/// Settings in the platform key-value store.
pub struct DataStoreSettings {
    /// `None` when the store could not be opened: every call reports it.
    client: Option<DataStoreClient>,
}

impl std::fmt::Debug for DataStoreSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataStoreSettings")
            .field("open", &self.client.is_some())
            .finish()
    }
}

fn failed(err: &impl std::fmt::Display) -> PlatformError {
    PlatformError::Failed {
        service: SERVICE,
        message: err.to_string(),
    }
}

/// The settings file of earlier builds: `key<TAB>value` lines.
#[derive(Debug)]
struct LegacySettings {
    path: PathBuf,
}

impl LegacySettings {
    fn entries(&self) -> std::io::Result<Vec<(String, String)>> {
        let text = std::fs::read_to_string(&self.path)?;
        Ok(text
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect())
    }

    /// Copy the entries `store` does not hold yet, then remove the file.
    /// It stays when anything failed, for the next start.
    fn move_into(&self, store: &impl KeyValue) {
        let entries = match self.entries() {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(err) => {
                log::warn!("cannot read the old settings file: {err}");
                return;
            }
        };
        let mut complete = true;
        for (key, value) in entries {
            let result = match store.get(&key) {
                Ok(Some(_)) => Ok(()),
                Ok(None) => store.set(&key, &value),
                Err(err) => Err(err),
            };
            if let Err(err) = result {
                log::warn!("cannot move setting {key}: {err}");
                complete = false;
            }
        }
        if complete && let Err(err) = std::fs::remove_file(&self.path) {
            log::warn!("cannot remove the old settings file: {err}");
        }
    }
}

impl DataStoreSettings {
    /// Open the app's namespace and bring in the legacy file's entries.
    #[must_use]
    pub fn open(runtime: &Arc<Runtime>) -> Self {
        let client = block_on(DataStoreClient::from_runtime_with(
            runtime,
            DataStoreConfig::new(NAMESPACE),
        ))
        .inspect_err(|err| log::error!("device settings unavailable: {err}"))
        .ok();
        let settings = Self { client };
        LegacySettings {
            path: storage::app_dir().join(LEGACY_FILE),
        }
        .move_into(&settings);
        settings
    }

    fn client(&self) -> Result<&DataStoreClient, PlatformError> {
        self.client
            .as_ref()
            .ok_or(PlatformError::Unavailable { service: SERVICE })
    }
}

impl KeyValue for DataStoreSettings {
    fn get(&self, key: &str) -> Result<Option<String>, PlatformError> {
        block_on(self.client()?.get_string(key.to_owned())).map_err(|err| failed(&err))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        block_on(self.client()?.set_string(key.to_owned(), value.to_owned()))
            .map_err(|err| failed(&err))
    }

    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        block_on(self.client()?.remove(key.to_owned()))
            .map(drop)
            .map_err(|err| failed(&err))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<BTreeMap<String, String>>);

    impl KeyValue for Memory {
        fn get(&self, key: &str) -> Result<Option<String>, PlatformError> {
            Ok(self.0.lock().expect("lock").get(key).cloned())
        }
        fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
            self.0
                .lock()
                .expect("lock")
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }
        fn remove(&self, key: &str) -> Result<(), PlatformError> {
            self.0.lock().expect("lock").remove(key);
            Ok(())
        }
    }

    #[test]
    fn the_legacy_file_moves_into_the_store_once() {
        let dir = std::env::temp_dir().join(format!("myos-settings-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("dir");
        let legacy = LegacySettings {
            path: dir.join(LEGACY_FILE),
        };
        std::fs::write(&legacy.path, "device-id\tabc\nonboarding\twelcome\n").expect("write");
        let store = Memory::default();
        store.set("onboarding", "profile").expect("set");
        legacy.move_into(&store);
        assert_eq!(store.get("device-id").expect("get").as_deref(), Some("abc"));
        assert_eq!(
            store.get("onboarding").expect("get").as_deref(),
            Some("profile"),
            "the store wins"
        );
        assert!(!legacy.path.exists());
        // Nothing left: a second start does nothing.
        legacy.move_into(&store);
        let _removed = std::fs::remove_dir_all(dir);
    }
}
