//! Shared UI shell — the same code drives desktop and mobile.
//!
//! [`App`] owns the runtime handle, the use cases ([`myos_app::App`]: every
//! screen's reads, intents and observable state, the account session and
//! the sync thread), the reference-file updater and the platform state the
//! UI follows (theme, interface language, links the app was opened with).
//! The UI renders what the use cases return and calls [`App::poll`] on
//! each frame or tick.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use istmo::Runtime;
use istmo::plugins::{
    AppLifecycle, DeepLinks, DeviceInfoClient, LifecycleState, NetworkStateClient,
    SystemInfoClient, ThemePreference, ThemePreferenceClient,
};
use istmo_i18n::{I18n, SystemFollower};
use myos_api::auth::{DeviceInfo, Platform as Os};
use myos_api::push::PushDestination;
use myos_app::links::{PublicLinks, Route};
use myos_app::platform::{KeyValue, LocalDestination, SystemClock, ThreadExecutor};
use myos_app::{HttpBackend, Platform};
use myos_store::catalog::ReferenceInfo;
use uuid::Uuid;

use crate::config::{Config, DEFAULT_PUBLIC_URL};
use crate::reference::{self, Checked, Installed, Ready};
use crate::shell::DatabaseFiles;
use crate::shell::health::IstmoHealth;
use crate::shell::notifier::IstmoNotifier;
use crate::shell::push::IstmoPush;
use crate::shell::secrets::PlatformSecrets;
use crate::shell::settings::DataStoreSettings;
use crate::shell::sign_in::IstmoSignIn;
use crate::storage::{self, Opened, Reset, StorageError};

/// How often a long-running app looks for newer reference files.
const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// Retry delay after a failed check or an interrupted download.
const RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// How often finished background work is applied while the window runs.
const POLL_INTERVAL: Duration = Duration::from_secs(30);
/// Device setting holding this installation's id (sessions list it).
const DEVICE_KEY: &str = "device-id";

/// The interface language follows the system's (istmo system info);
/// `None` when it cannot be followed (the reference language stays).
fn follow_language(system: Option<&SystemInfoClient>) -> Option<SystemFollower> {
    let i18n = I18n::global();
    i18n.set_supported(myos_ui::catalog().languages());
    let system = system?;
    i18n.follow_system(system)
        .inspect_err(|err| log::warn!("the interface language does not follow the system: {err}"))
        .ok()
}

/// The language catalog names are shown in (BCP 47 primary tag).
fn catalog_language() -> String {
    I18n::global().language().primary().to_owned()
}

/// The first day of the week of the formats in force: the region's, or
/// the user's choice the screens put over it.
fn region_week_start() -> jiff::civil::Weekday {
    let day = I18n::global().formatter().first_day_of_week();
    jiff::civil::Weekday::from_monday_one_offset(i8::try_from(day.iso()).unwrap_or(1))
        .unwrap_or(jiff::civil::Weekday::Monday)
}

/// Show catalog names in the interface language as it changes, and start
/// weeks on the region's first day while the user has chosen none.
fn follow_catalog_language(core: &myos_app::App<HttpBackend>) {
    let core = core.clone();
    let changes = I18n::global().changes();
    core.set_region_week_start(region_week_start());
    let spawned = std::thread::Builder::new()
        .name("myos-language".into())
        .spawn(move || {
            let mut current = catalog_language();
            let mut week_start = region_week_start();
            loop {
                let _generation = changes.recv();
                let language = catalog_language();
                if language != current {
                    core.set_language(&language);
                    current = language;
                }
                let start = region_week_start();
                if start != week_start {
                    core.set_region_week_start(start);
                    week_start = start;
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("catalog names do not follow the language: {err}");
    }
}

/// Sync follows the app's foreground and the network (istmo lifecycle and
/// network state); `foreground` tells pushed messages where to show.
fn follow_app_state(
    runtime: &Arc<Runtime>,
    core: &myos_app::App<HttpBackend>,
    foreground: &Arc<AtomicBool>,
) {
    if let Ok(lifecycle) = AppLifecycle::from_runtime(runtime) {
        let states = lifecycle.stream();
        let core = core.clone();
        let foreground = Arc::clone(foreground);
        let spawned = std::thread::Builder::new()
            .name("myos-lifecycle".into())
            .spawn(move || {
                while let Ok(state) = states.recv() {
                    match state {
                        LifecycleState::Started | LifecycleState::Resumed => {
                            foreground.store(true, Ordering::Relaxed);
                            core.set_foreground(true);
                        }
                        LifecycleState::Paused | LifecycleState::Stopped => {
                            foreground.store(false, Ordering::Relaxed);
                            core.set_foreground(false);
                        }
                        LifecycleState::Created
                        | LifecycleState::Destroyed
                        | LifecycleState::LowMemory
                        | LifecycleState::ConfigurationChanged => {}
                    }
                }
            });
        if let Err(err) = spawned {
            log::warn!("sync does not follow the foreground: {err}");
        }
    }
    if let Ok(network) = NetworkStateClient::from_runtime(runtime) {
        let states = network.stream();
        let core = core.clone();
        let spawned = std::thread::Builder::new()
            .name("myos-network".into())
            .spawn(move || {
                while let Ok(state) = states.recv() {
                    core.set_online(state.online);
                }
            });
        if let Err(err) = spawned {
            log::warn!("sync does not follow the network: {err}");
        }
    }
}

/// The system's region as an ISO 3166-1 alpha-2 code in lowercase; `None`
/// when unknown or a UN M.49 area.
fn region(system: Option<&SystemInfoClient>) -> Option<String> {
    system
        .and_then(|system| system.current_locale().ok().flatten())
        .and_then(|locale| locale.region)
        .filter(|region| region.len() == 2 && region.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .map(|region| region.to_ascii_lowercase())
}

/// Minutes from UTC of the system's time zone; 0 when unknown.
fn offset_min(system: Option<&SystemInfoClient>) -> i16 {
    system
        .and_then(|system| system.current_timezone().ok().flatten())
        .and_then(|zone| i16::try_from(zone.offset_seconds / 60).ok())
        .unwrap_or(0)
}

/// Keep `clock` on the system's time zone.
fn follow_time_zone(system: &SystemInfoClient, clock: &Arc<SystemClock>) {
    let zones = system.timezone_stream();
    let clock = Arc::clone(clock);
    let spawned = std::thread::Builder::new()
        .name("myos-time-zone".into())
        .spawn(move || {
            while let Ok(zone) = zones.recv() {
                if let Ok(offset) = i16::try_from(zone.offset_seconds / 60) {
                    clock.set_offset(offset);
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("the clock does not follow the time zone: {err}");
    }
}

/// The name the user knows this device by (listed with the sessions).
fn device_name(runtime: &Arc<Runtime>) -> Option<String> {
    DeviceInfoClient::from_runtime(runtime)
        .and_then(|client| client.current_or_fallback())
        .inspect_err(|err| log::warn!("device information unavailable: {err}"))
        .ok()
        .and_then(|info| info.name)
}

/// Route the links the app is opened with (istmo deep links) on a thread:
/// shared links and invitations to `routes`, tapped push notifications to
/// `destinations`, the app's own to `reminders`.
fn open_links(
    runtime: &Arc<Runtime>,
    links: PublicLinks,
    destinations: flume::Sender<PushDestination>,
    reminders: flume::Sender<LocalDestination>,
) -> Option<Receiver<Route>> {
    let stream = DeepLinks::from_runtime(runtime)
        .inspect_err(|err| log::warn!("links do not open the app: {err}"))
        .ok()?
        .stream();
    let (opened, routes) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("myos-links".into())
        .spawn(move || {
            while let Ok(link) = stream.recv() {
                if let Some(destination) = PushDestination::parse(&link.uri) {
                    if destinations.send(destination).is_err() {
                        log::debug!("the screens are gone");
                    }
                    continue;
                }
                if let Some(destination) = LocalDestination::parse(&link.uri) {
                    if reminders.send(destination).is_err() {
                        log::debug!("the screens are gone");
                    }
                    continue;
                }
                match links.route(&link.uri) {
                    Some(route) => {
                        if opened.send(route).is_err() {
                            return;
                        }
                    }
                    None => log::info!("ignored a link the app does not open"),
                }
            }
        });
    match spawned {
        Ok(_) => Some(routes),
        Err(err) => {
            log::warn!("links do not open the app: {err}");
            None
        }
    }
}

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
    /// The public base: share and invitation links.
    links: PublicLinks,
    /// Links the app was opened with, routed, oldest first.
    opened: Option<Receiver<Route>>,
    /// The system's light / dark preference.
    theme: Option<ThemePreferenceClient>,
    /// Keeps the interface language following the system.
    _language: Option<SystemFollower>,
    /// The device settings (the screens keep their navigation there).
    settings: Arc<DataStoreSettings>,
    /// Tapped push notifications, for the screens.
    destinations: Option<flume::Receiver<PushDestination>>,
    /// Where the app's own tapped notifications lead.
    reminders: Option<flume::Receiver<LocalDestination>>,
    /// Pushed messages that arrived while the app was on screen.
    notices: Option<flume::Receiver<myos_ui::PushNotice>>,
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
fn device_id(settings: &impl KeyValue) -> Uuid {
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
    /// Build the app state: open the user's database, attach the catalog
    /// already installed, wire the platform services (istmo plugins),
    /// start the use cases (a signed-in account resumes syncing) and
    /// follow the system's language, time zone and links. A database that
    /// cannot be opened (no credential store, disk failure) is kept as the
    /// error so the UI can explain it instead of crashing. A newer bundled
    /// catalog and published updates come later
    /// ([`App::install_bundled_catalog`], [`App::check_for_updates`]).
    #[must_use]
    pub fn new(runtime: Arc<Runtime>, settings: Arc<DataStoreSettings>) -> Self {
        let (config, warning) = Config::load();
        if let Some(warning) = warning {
            log::error!("{warning}");
        }
        let (store, reset, storage_error) = match storage::open() {
            Ok(Opened {
                store,
                reset,
                set_aside,
            }) => {
                if let Some(aside) = set_aside {
                    log::warn!("previous database kept at {}", aside.display());
                }
                (Some(store), reset, None)
            }
            Err(err) => {
                log::error!("cannot open the database: {}", chain(&err));
                (None, None, Some(err))
            }
        };
        let mut catalog = None;
        let store = store.map(|mut store| {
            catalog = reference::attach_installed_catalog(&mut store);
            store
        });
        let system = SystemInfoClient::from_runtime(&runtime)
            .inspect_err(|err| log::warn!("system information unavailable: {err}"))
            .ok();
        let language = follow_language(system.as_ref());
        let clock = Arc::new(SystemClock::with_offset(offset_min(system.as_ref())));
        let notifier = Arc::new(IstmoNotifier::new(&runtime));
        let platform = Platform {
            secrets: Arc::new(PlatformSecrets::new(&runtime)),
            device: DeviceInfo {
                device_id: device_id(settings.as_ref()),
                name: device_name(&runtime),
                platform: platform(),
            },
            settings: Arc::clone(&settings) as Arc<dyn KeyValue>,
            sign_in: Arc::new(IstmoSignIn::new(Arc::clone(&runtime), config.clone())),
            notifier: Arc::clone(&notifier) as Arc<dyn myos_app::platform::Notifier>,
            push: Arc::new(IstmoPush::new(&runtime, Arc::clone(&notifier))),
            health: Arc::new(IstmoHealth::new(&runtime)),
            stores: Arc::new(DatabaseFiles),
            clock: Arc::clone(&clock) as Arc<dyn myos_app::platform::Clock>,
            executor: Arc::new(ThreadExecutor),
        };
        let backend = HttpBackend::new(&config.server_url).unwrap_or_else(|err| {
            log::error!(
                "server {} refused ({err}); using {DEFAULT_PUBLIC_URL}",
                config.server_url
            );
            HttpBackend::new(DEFAULT_PUBLIC_URL)
                .expect("invariant: the default public base is a valid server URL")
        });
        let core = myos_app::App::start(backend, store, platform, &catalog_language());
        if let Some(system) = &system {
            follow_time_zone(system, &clock);
        }
        follow_catalog_language(&core);
        let foreground = Arc::new(AtomicBool::new(true));
        follow_app_state(&runtime, &core, &foreground);
        let (notice, notices) = flume::unbounded();
        crate::shell::push::follow(&runtime, &core, notifier, foreground, notice);
        let (destination, destinations) = flume::unbounded();
        let (reminder, reminders) = flume::unbounded();
        let mut app = Self {
            opened: open_links(&runtime, config.links.clone(), destination, reminder),
            destinations: Some(destinations),
            reminders: Some(reminders),
            notices: Some(notices),
            theme: ThemePreferenceClient::from_runtime(&runtime)
                .inspect_err(|err| log::warn!("system theme unavailable: {err}"))
                .ok(),
            links: config.links,
            _language: language,
            settings,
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
        // Barcodes are looked up in the products of the system's region.
        if let Some(country) = region(system.as_ref()) {
            app.attach_food_facts_country(&country);
        }
        app
    }

    /// The public base: share and invitation links are built on it
    /// ([`PublicLinks::base_for`]).
    #[must_use]
    pub const fn links(&self) -> &PublicLinks {
        &self.links
    }

    /// The next link the app was opened with (`myos://…` or a public
    /// link), oldest first; `None` when there is none waiting.
    pub fn next_link(&mut self) -> Option<Route> {
        let opened = self.opened.as_ref()?;
        match opened.try_recv() {
            Ok(route) => Some(route),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.opened = None;
                None
            }
        }
    }

    /// The system's light / dark preference, when the platform reports it.
    #[must_use]
    pub fn theme_preference(&self) -> Option<ThemePreference> {
        self.theme
            .as_ref()
            .and_then(|theme| theme.current().ok().flatten())
    }

    /// The system theme's feed, for a UI that follows it live.
    #[must_use]
    pub const fn theme(&self) -> Option<&ThemePreferenceClient> {
        self.theme.as_ref()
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
        self.attach_food_facts_country(country);
        self.check_for_updates();
    }

    /// Use the products of `country` from now on, attached when already
    /// downloaded.
    fn attach_food_facts_country(&mut self, country: &str) {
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
    }

    /// Swap in the catalog bundled with the app when it is newer than the
    /// attached one (the first run, an app update): screens re-read, and
    /// the derived caches follow the new catalog.
    pub fn install_bundled_catalog(&mut self) {
        if self.storage_error.is_some() {
            return;
        }
        match reference::bundled_catalog(self.catalog.map(|info| info.version)) {
            Ok(Some(ready)) => {
                self.apply_ready(vec![ready]);
                self.core.refresh_caches();
            }
            Ok(None) => {}
            Err(err) => log::warn!("bundled catalog not installed: {}", chain(&err)),
        }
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

    /// What the screens start with, prepared on this (the starting)
    /// thread; the links the app is opened with go to them from now on.
    fn started(
        &mut self,
        environment: (
            myos_uikit::Environment,
            flume::Receiver<myos_uikit::Environment>,
        ),
    ) -> myos_ui::Started {
        let started = crate::ui::StartedShell::new(
            &self.runtime,
            self.core.clone(),
            self.links.clone(),
            crate::ui::Opened {
                links: self.opened.take(),
                destinations: self.destinations.take(),
                reminders: self.reminders.take(),
                notices: self.notices.take(),
            },
            Arc::clone(&self.settings),
            environment,
        );
        Box::new(move || started.into_init())
    }

    /// Start the app behind the loading screen: on a thread, build the
    /// state ([`App::new`]), bring the derived caches up to date and hand
    /// the screens to the window; then swap in a newer bundled catalog,
    /// look for published updates and keep applying them.
    fn start(
        runtime: Arc<Runtime>,
        settings: Arc<DataStoreSettings>,
        environment: (
            myos_uikit::Environment,
            flume::Receiver<myos_uikit::Environment>,
        ),
        starter: myos_ui::Starter,
    ) {
        let run = move || {
            let began = Instant::now();
            let mut app = Self::new(runtime, settings);
            app.core.refresh_caches();
            starter.ready(app.started(environment));
            log::info!("ready after {} ms", began.elapsed().as_millis());
            app.install_bundled_catalog();
            app.check_for_updates();
            loop {
                std::thread::sleep(POLL_INTERVAL);
                app.poll();
            }
        };
        let spawned = std::thread::Builder::new()
            .name("myos-start".into())
            .spawn(run);
        if let Err(err) = spawned {
            // The window then says the app could not start.
            log::error!("cannot start the app: {err}");
        }
    }

    /// The window of this app, opened on the loading screen; until it
    /// draws, the window has the ground of the appearance it will draw in
    /// (the user's last choice, else the system's).
    fn window(
        launch: myos_ui::Launch,
        theme: myos_uikit::ThemeMode,
        appearance: Option<myos_uikit::Appearance>,
    ) -> freya::prelude::WindowConfig {
        use freya::prelude::WindowConfig;
        use myos_uikit::{Appearance, Palette, ThemeMode};
        let light = match theme {
            ThemeMode::Light => true,
            ThemeMode::Dark => false,
            ThemeMode::System => appearance == Some(Appearance::Light),
        };
        let ground = if light {
            Palette::LIGHT.ground
        } else {
            Palette::DARK.ground
        };
        let window = WindowConfig::new(crate::ui::root)
            .with_title("Myos")
            .with_size(1280., 820.)
            .with_min_size(360., 600.)
            .with_app_id(crate::storage::APP_ID)
            .with_background(ground)
            .with_root_context(launch);
        match istmo::app_icon!() {
            Some(icon) => window.with_icon_bytes(icon),
            None => window,
        }
    }

    /// Desktop entry point: the window on Freya's own event loop, the app
    /// starting behind it.
    pub fn run_desktop(runtime: Arc<Runtime>) {
        use freya::prelude::{LaunchConfig, launch};
        use myos_uikit::LaunchConfigExt as _;
        let settings = Arc::new(DataStoreSettings::open(&runtime));
        let theme = crate::ui::remembered_theme(&settings);
        let environment = crate::ui::environment(&runtime);
        let appearance = environment.0.system_appearance;
        let (window, starter) = myos_ui::Launch::new(environment.0, theme);
        Self::start(runtime, settings, environment, starter);
        launch(
            LaunchConfig::new()
                .with_myos_fonts()
                .with_window(Self::window(window, theme, appearance)),
        );
    }

    /// Mobile entry point: on Android the event loop is built on the
    /// activity istmo received; iOS uses Freya's default one. The app
    /// starts behind the loading screen.
    pub fn run_mobile(runtime: Arc<Runtime>) {
        use freya::prelude::{LaunchConfig, launch};
        use myos_uikit::LaunchConfigExt as _;
        let (keyboard, input) = myos_uikit::SoftKeyboardPlugin::new();
        crate::ui::follow_soft_keyboard(&runtime, input);
        let settings = Arc::new(DataStoreSettings::open(&runtime));
        let theme = crate::ui::remembered_theme(&settings);
        let environment = crate::ui::environment(&runtime);
        let appearance = environment.0.system_appearance;
        let (window, starter) = myos_ui::Launch::new(environment.0, theme);
        let config = LaunchConfig::new()
            .with_myos_fonts()
            .with_plugin(keyboard)
            .with_window(Self::window(window, theme, appearance));
        #[cfg(target_os = "android")]
        let config = {
            use winit::platform::android::EventLoopBuilderExtAndroid as _;
            let Some(android) = istmo::android::android_app() else {
                log::error!("no Android activity to draw in");
                return;
            };
            match winit::event_loop::EventLoop::builder()
                .with_android_app(android)
                .build()
            {
                Ok(event_loop) => config.with_event_loop(event_loop),
                Err(err) => {
                    log::error!("cannot create the event loop: {err}");
                    return;
                }
            }
        };
        Self::start(runtime, settings, environment, starter);
        launch(config);
    }
}
