//! `myos` — Workout manager app
//!
//! One crate, three shells:
//!
//! - Desktop binary — `src/main.rs`, on an in-process runtime (`src/desktop.rs`).
//! - Android `cdylib`, loaded by `IstmoGameActivity` — `mobile_main` below.
//! - iOS `staticlib`, linked into the Xcode app — same `mobile_main`.

pub mod app;
pub mod config;
pub mod messages;
pub mod reference;
pub mod shell;
pub mod storage;

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
pub mod desktop;

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
use istmo::plugins::Documents;
use istmo::plugins::{
    AppLifecycle, DeepLinks, DeviceInfoClient, NetworkStateClient, SafeArea, SystemInfoClient,
    ThemePreferenceClient,
};

// The app's messages (`locales/<language>/*.ftl`, checked by build.rs).
istmo_i18n::catalog!();

// Plugin crates (`istmo-data-store`, `istmo-notifications`, …) are wired
// automatically from their manifests; built-in `istmo::plugins` clients
// are listed here. `DeepLinks`: `myos://` and public links;
// `SystemInfoClient`: languages, locale and time zone; `DeviceInfoClient`:
// the device name sessions list; `ThemePreferenceClient`: the system's
// light or dark mode; `AppLifecycle` and `NetworkStateClient`: sync runs
// in the foreground and online;
// `SafeArea`: insets around notches and system bars; `Documents` (desktop):
// launch arguments and the single-instance forwarding links arrive
// through.
#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
istmo::runtime!(
    plugins: [
        AppLifecycle,
        DeepLinks,
        Documents,
        DeviceInfoClient,
        NetworkStateClient,
        SystemInfoClient,
        ThemePreferenceClient,
        SafeArea,
    ],
);

#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
))]
istmo::runtime!(
    plugins: [
        AppLifecycle,
        DeepLinks,
        DeviceInfoClient,
        NetworkStateClient,
        SystemInfoClient,
        ThemePreferenceClient,
        SafeArea,
    ],
);

#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
))]
#[istmo::mobile_app]
fn mobile_main() {
    #[cfg(target_os = "android")]
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );

    let runtime = match istmo::Runtime::global() {
        Ok(runtime) => runtime,
        Err(err) => {
            log::error!("istmo runtime is not running: {err}");
            return;
        }
    };

    app::App::new(runtime).run_mobile();
}
