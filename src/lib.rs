//! `myos` — Workout manager app
//!
//! One crate, three shells:
//!
//! - Desktop binary — `src/main.rs`, on an in-process runtime (`src/desktop.rs`).
//! - Android `cdylib`, loaded by `IstmoGameActivity` — `mobile_main` below.
//! - iOS `staticlib`, linked into the Xcode app — same `mobile_main`.

pub mod app;
pub mod config;
pub mod reference;
pub mod shell;
pub mod storage;
pub mod ui;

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
    AppLifecycle, DeepLinks, DeviceInfoClient, NetworkStateClient, SafeArea, SoftKeyboard,
    SystemInfoClient, ThemePreferenceClient,
};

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
        SoftKeyboard,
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
        SoftKeyboard,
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
    // One logcat tag for the whole app (`adb logcat -s myos`), each line
    // naming the module it comes from.
    #[cfg(target_os = "android")]
    {
        let config = android_logger::Config::default()
            .with_tag("myos")
            .format(|out, record| write!(out, "{}: {}", record.target(), record.args()));
        // Debug builds also log what the movements cost to draw.
        android_logger::init_once(if cfg!(debug_assertions) {
            config.with_max_level(log::LevelFilter::Debug).with_filter(
                android_logger::FilterBuilder::new()
                    .parse("info,myos_ui::screens::movement=debug")
                    .build(),
            )
        } else {
            config.with_max_level(log::LevelFilter::Info)
        });
    }
    log_panics();

    let runtime = match istmo::Runtime::global() {
        Ok(runtime) => runtime,
        Err(err) => {
            log::error!("istmo runtime is not running: {err}");
            return;
        }
    };

    app::App::run_mobile(runtime);
}

/// Send panics to the log: on a phone standard error goes nowhere, so a
/// panic would otherwise leave no trace of what failed.
#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
))]
fn log_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::force_capture();
        log::error!(
            "panic on thread {}: {info}\n{backtrace}",
            thread.name().unwrap_or("unnamed"),
        );
        previous(info);
    }));
}
