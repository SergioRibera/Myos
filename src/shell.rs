//! The platform services the use cases need, as this shell provides them.
//!
//! - Secrets live in the platform credential store ([`myos_vault`]), next to
//!   the database key.
//! - Device settings live in a small file in the private app directory.
//! - Database files and reference files come from [`crate::storage`] and
//!   [`crate::reference`].
//! - Sign-in, notifications and health data are reported unavailable until
//!   the istmo plugins that provide them are part of the shell.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use myos_app::PlatformError;
use myos_app::platform::{
    Credential, CredentialRequest, Notification, NotificationPermission, Notifier, SecretStore,
    SignInError, SignInMethod, SignInProvider, StoreOpener,
};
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

/// Device settings: one `key<TAB>value` line each, rewritten whole through
/// a temporary file so a crash never leaves half a file.
#[derive(Debug)]
pub struct FileSettings {
    path: PathBuf,
    values: Mutex<Option<BTreeMap<String, String>>>,
}

impl Default for FileSettings {
    fn default() -> Self {
        Self {
            path: storage::app_dir().join("settings.tsv"),
            values: Mutex::new(None),
        }
    }
}

fn settings_error(err: &std::io::Error) -> PlatformError {
    PlatformError::Failed {
        service: "settings",
        message: err.to_string(),
    }
}

impl FileSettings {
    fn with<T>(
        &self,
        change: impl FnOnce(&mut BTreeMap<String, String>) -> T,
        save: bool,
    ) -> Result<T, PlatformError> {
        let mut guard = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            let text = match std::fs::read_to_string(&self.path) {
                Ok(text) => text,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(err) => return Err(settings_error(&err)),
            };
            *guard = Some(
                text.lines()
                    .filter_map(|line| line.split_once('\t'))
                    .map(|(key, value)| (key.to_owned(), value.to_owned()))
                    .collect(),
            );
        }
        let values = guard.get_or_insert_with(BTreeMap::new);
        let result = change(values);
        let text = save.then(|| {
            values.iter().fold(String::new(), |mut text, (key, value)| {
                use std::fmt::Write as _;
                let _infallible = writeln!(text, "{key}\t{value}");
                text
            })
        });
        // Writes stay under the lock so two of them never interleave.
        if let Some(text) = text {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir).map_err(|err| settings_error(&err))?;
            }
            let next = self.path.with_extension("tsv.next");
            std::fs::write(&next, text).map_err(|err| settings_error(&err))?;
            std::fs::rename(&next, &self.path).map_err(|err| settings_error(&err))?;
        }
        drop(guard);
        Ok(result)
    }
}

impl myos_app::platform::KeyValue for FileSettings {
    fn get(&self, key: &str) -> Result<Option<String>, PlatformError> {
        self.with(|values| values.get(key).cloned(), false)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        if key.contains(['\t', '\n']) || value.contains(['\t', '\n']) {
            return Err(PlatformError::Failed {
                service: "settings",
                message: "tabs and line breaks are not stored".into(),
            });
        }
        self.with(
            |values| {
                values.insert(key.to_owned(), value.to_owned());
            },
            true,
        )
    }

    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        self.with(
            |values| {
                values.remove(key);
            },
            true,
        )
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

/// Sign-in until the shell carries the istmo sign-in plugins: no methods
/// offered, so the UI shows mailed-code sign-in only.
#[derive(Debug, Default)]
pub struct NoProviders;

impl SignInProvider for NoProviders {
    fn methods(&self) -> Vec<SignInMethod> {
        Vec::new()
    }

    fn credential(&self, _request: &CredentialRequest) -> Result<Credential, SignInError> {
        Err(SignInError::Unavailable)
    }
}

/// Notifications until the shell carries the istmo notifications plugin.
#[derive(Debug, Default)]
pub struct NoNotifications;

impl Notifier for NoNotifications {
    fn permission(&self) -> NotificationPermission {
        NotificationPermission::Unsupported
    }

    fn request_permission(&self) -> NotificationPermission {
        NotificationPermission::Unsupported
    }

    fn schedule(&self, _notification: &Notification) -> Result<(), PlatformError> {
        Err(PlatformError::Unavailable {
            service: "notifications",
        })
    }

    fn cancel_prefixed(&self, _prefix: &str) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use myos_app::platform::KeyValue as _;

    use super::*;

    #[test]
    fn settings_survive_a_reload_and_refuse_line_breaks() {
        let dir = std::env::temp_dir().join(format!("myos-settings-{}", uuid::Uuid::now_v7()));
        let path = dir.join("settings.tsv");
        let settings = FileSettings {
            path: path.clone(),
            values: Mutex::new(None),
        };
        settings.set("onboarding", "welcome,profile").expect("set");
        settings.set("device-id", "x").expect("set");
        settings.remove("device-id").expect("remove");
        assert!(settings.set("bad", "a\nb").is_err());
        let reloaded = FileSettings {
            path,
            values: Mutex::new(None),
        };
        assert_eq!(
            reloaded.get("onboarding").expect("get").as_deref(),
            Some("welcome,profile")
        );
        assert_eq!(reloaded.get("device-id").expect("get"), None);
        let _removed = std::fs::remove_dir_all(dir);
    }
}
