//! Shared UI shell — the same code drives desktop and mobile.
//!
//! [`App`] owns the runtime handle, the use cases ([`myos_app::App`]: every
//! screen's reads, intents and observable state, the account session and
//! the sync thread) and the reference-file updater. The UI renders what the
//! use cases return and calls [`App::poll`] on each frame or tick.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use istmo::Runtime;
use myos_api::auth::{DeviceInfo, Platform as Os};
use myos_app::health::NoHealth;
use myos_app::platform::{SystemClock, ThreadExecutor};
use myos_app::{HttpBackend, Platform};
use myos_store::catalog::ReferenceInfo;
use uuid::Uuid;

use crate::reference::{self, Checked, Installed, Ready};
use crate::shell::{DatabaseFiles, FileSettings, NoNotifications, NoProviders, VaultSecrets};
use crate::storage::{self, Opened, Reset, StorageError};

/// How often a long-running app looks for newer reference files.
const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// Retry delay after a failed check or an interrupted download.
const RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// Server used when the build names none (a local development server).
const DEVELOPMENT_SERVER: &str = "http://127.0.0.1:8080";
/// Device setting holding this installation's id (sessions list it).
const DEVICE_KEY: &str = "device-id";

/// Application state shared by every shell.
#[derive(Debug)]
pub struct App {
    runtime: Arc<Runtime>,
    core: myos_app::App<HttpBackend>,
    /// Why the database could not be opened (every screen reports it).
    storage_error: Option<StorageError>,
    reset: Option<Reset>,
    catalog: Option<ReferenceInfo>,
    food_facts: Option<(String, Option<ReferenceInfo>)>,
    updates: Option<Receiver<Checked>>,
    /// Inputs changed while a check ran: check again when it ends.
    recheck: bool,
    next_check: Option<Instant>,
}

fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The server this build talks to: `MYOS_SERVER_URL` at build time; debug
/// builds also read it at run time.
fn server_url() -> String {
    if cfg!(debug_assertions)
        && let Ok(url) = std::env::var("MYOS_SERVER_URL")
    {
        return url;
    }
    option_env!("MYOS_SERVER_URL").map_or_else(
        || {
            log::warn!("no MYOS_SERVER_URL in this build: using {DEVELOPMENT_SERVER}");
            DEVELOPMENT_SERVER.to_owned()
        },
        str::to_owned,
    )
}

const fn platform() -> Os {
    if cfg!(target_os = "android") {
        Os::Android
    } else if cfg!(target_os = "ios") {
        Os::Ios
    } else if cfg!(target_os = "macos") {
        Os::Macos
    } else if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        Os::Other
    }
}

/// This installation's id, created once.
fn device_id(settings: &FileSettings) -> Uuid {
    use myos_app::platform::KeyValue as _;
    if let Ok(Some(text)) = settings.get(DEVICE_KEY)
        && let Ok(id) = text.parse()
    {
        return id;
    }
    let id = Uuid::now_v7();
    if let Err(err) = settings.set(DEVICE_KEY, &id.to_string()) {
        log::warn!("cannot keep the device id: {err}");
    }
    id
}

impl App {
    /// Build the app state: open the user's database, install and attach
    /// the catalog, start the use cases (a signed-in account resumes
    /// syncing) and look for catalog updates. A database that cannot be
    /// opened (no credential store, disk failure) is kept as the error so
    /// the UI can explain it instead of crashing.
    #[must_use]
    pub fn new(runtime: Arc<Runtime>) -> Self {
        let (store, reset, storage_error) = match storage::open() {
            Ok(Opened { store, reset }) => (Some(store), reset, None),
            Err(err) => {
                log::error!("cannot open the database: {}", chain(&err));
                (None, None, Some(err))
            }
        };
        let mut catalog = None;
        let store = store.map(|mut store| {
            match reference::install_catalog(&mut store) {
                Ok(info) => catalog = info,
                Err(err) => log::warn!("catalog unavailable: {}", chain(&err)),
            }
            store
        });
        let settings = Arc::new(FileSettings::default());
        let platform = Platform {
            secrets: Arc::new(VaultSecrets),
            device: DeviceInfo {
                device_id: device_id(&settings),
                name: None,
                platform: platform(),
            },
            settings,
            sign_in: Arc::new(NoProviders),
            notifier: Arc::new(NoNotifications),
            health: Arc::new(NoHealth),
            stores: Arc::new(DatabaseFiles),
            clock: Arc::new(SystemClock::default()),
            executor: Arc::new(ThreadExecutor),
        };
        let url = server_url();
        let backend = match HttpBackend::new(&url) {
            Ok(backend) => backend,
            Err(err) => {
                log::error!("server {url} refused ({err}); using {DEVELOPMENT_SERVER}");
                HttpBackend::new(DEVELOPMENT_SERVER)
                    .expect("invariant: the loopback development URL is valid")
            }
        };
        let core = myos_app::App::start(backend, store, platform, "en");
        let mut app = Self {
            runtime,
            core,
            storage_error,
            reset,
            catalog,
            food_facts: None,
            updates: None,
            recheck: false,
            next_check: None,
        };
        app.check_for_updates();
        app
    }

    /// Every use case: screens read and act through it.
    #[must_use]
    pub const fn core(&self) -> &myos_app::App<HttpBackend> {
        &self.core
    }

    /// Use Open Food Facts products of `country` (ISO 3166-1 alpha-2,
    /// lowercase) for barcode lookups: attach them when already downloaded
    /// and fetch updates for them from now on.
    pub fn set_food_facts_country(&mut self, country: &str) {
        if !myos_catalog_update::valid_country(country) {
            log::warn!("not a country code: {country:?}");
            return;
        }
        let info = self
            .core
            .catalog()
            .update(|store| reference::attach_food_facts(store, country))
            .ok()
            .and_then(|attached| {
                attached.unwrap_or_else(|err| {
                    log::warn!("food facts of {country} unavailable: {}", chain(&err));
                    None
                })
            });
        self.food_facts = Some((country.to_owned(), info));
        self.check_for_updates();
    }

    /// Look for newer reference files in the background.
    pub fn check_for_updates(&mut self) {
        if self.storage_error.is_some() {
            return;
        }
        if self.updates.is_some() {
            self.recheck = true;
            return;
        }
        self.next_check = Some(Instant::now() + UPDATE_INTERVAL);
        let installed = Installed {
            catalog: self.catalog.map(|info| info.version),
            food_facts: self
                .food_facts
                .as_ref()
                .map(|(country, info)| (country.clone(), info.map(|info| info.version))),
        };
        let (done, updates) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("myos-catalog-update".into())
            .spawn(move || {
                if let Some(ready) = reference::check_for_updates(&installed) {
                    let _gone = done.send(ready);
                }
            });
        match spawned {
            Ok(_) => self.updates = Some(updates),
            Err(err) => log::warn!("cannot start the catalog update check: {err}"),
        }
    }

    /// Apply finished background work (downloaded reference files). Call it
    /// from the UI loop; cheap when nothing is pending.
    pub fn poll(&mut self) {
        let Some(updates) = &self.updates else {
            if self.next_check.is_some_and(|at| Instant::now() >= at) {
                self.check_for_updates();
            }
            return;
        };
        let Checked { ready, retry } = match updates.try_recv() {
            Ok(checked) => checked,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Checked {
                ready: Vec::new(),
                retry: false,
            },
        };
        if retry {
            self.next_check = Some(Instant::now() + RETRY_INTERVAL);
        }
        self.updates = None;
        self.apply_ready(ready);
        if std::mem::take(&mut self.recheck) {
            self.check_for_updates();
        }
    }

    fn apply_ready(&mut self, ready: Vec<Ready>) {
        for file in ready {
            // The country changed while it downloaded: drop it.
            if file.country.is_some()
                && file.country.as_deref()
                    != self
                        .food_facts
                        .as_ref()
                        .map(|(country, _)| country.as_str())
            {
                let _removed = std::fs::remove_file(&file.next);
                continue;
            }
            let reference = file.reference;
            match self.core.catalog().update(|store| file.apply(store)) {
                Ok(Ok(info)) => match reference {
                    myos_store::catalog::Reference::Catalog => self.catalog = Some(info),
                    myos_store::catalog::Reference::FoodFacts => {
                        if let Some((_, slot)) = &mut self.food_facts {
                            *slot = Some(info);
                        }
                    }
                },
                Ok(Err(err)) => log::warn!("reference update failed: {}", chain(&err)),
                Err(err) => log::warn!("reference update failed: {err}"),
            }
        }
    }

    /// Runtime the plugin clients are acquired from.
    #[must_use]
    pub const fn runtime(&self) -> &Arc<Runtime> {
        &self.runtime
    }

    /// Why the database could not be opened, if it could not.
    #[must_use]
    pub const fn storage_error(&self) -> Option<&StorageError> {
        self.storage_error.as_ref()
    }

    /// Set when the previous database had to be discarded (lost key): the UI
    /// offers to restore from the account or an export.
    #[must_use]
    pub const fn reset(&self) -> Option<Reset> {
        self.reset
    }

    /// Desktop entry point of the `freya` shell.
    pub fn run_desktop(self) {
        // TODO: launch the freya UI here.
        log::info!("myos desktop shell started: {self:?}");
    }

    /// Mobile entry point of the `freya` shell.
    pub fn run_mobile(self) {
        // TODO: launch the freya UI here.
        log::info!("myos mobile shell started: {self:?}");
    }
}
