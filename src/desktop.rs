//! Desktop runtime. There is no Kotlin / Swift side on desktop: the
//! plugins run as Rust hosts in-process, and anything without one is
//! answered by the small emulator below (a failed call, never a hang).

use std::sync::Arc;
use std::time::Duration;

use istmo::plugins::{
    DeviceInfoPublisher, DocumentsPublisher, NetworkStatePublisher, Startup, SystemInfoPublisher,
    ThemePreferencePublisher,
};
use istmo::{Envelope, Frame, IstmoError, Runtime, RuntimeConfig, RuntimeInit};

/// How often the system's settings (language, time zone, theme, network)
/// are sampled.
const SAMPLE_INTERVAL: Duration = Duration::from_secs(5);

/// The running desktop shell: its runtime and what brings later launches
/// (and their `myos://` links) to it.
#[derive(Debug)]
pub struct Desktop {
    /// The process-wide runtime.
    pub runtime: Arc<Runtime>,
    _launches: Option<DocumentsPublisher>,
}

/// Start the desktop runtime: register the Rust hosts, publish the
/// system's settings, answer every other outbound call on a background
/// thread.
///
/// `None` when another instance already runs: the links on this command
/// line went to it, and this process exits.
///
/// The runtime is installed process-wide, as on mobile, so
/// `Runtime::global()` and the clients' `acquire()` constructors work the
/// same in every shell.
pub fn start() -> Result<Option<Desktop>, IstmoError> {
    let RuntimeInit { runtime, outbound } = Runtime::init(RuntimeConfig::inline())?;

    // `myos://` links arrive as launch arguments (the desktop entry, the
    // URL protocol key, `CFBundleURLTypes`) and land on the deep-link
    // queue; a second launch hands its links to this one and exits.
    let key = istmo::single_instance!();
    let launches =
        match DocumentsPublisher::start(&runtime, std::env::args_os().skip(1), key.as_ref()) {
            Ok(Startup::Forwarded) => return Ok(None),
            Ok(Startup::Primary(publisher)) => Some(publisher),
            Err(err) => {
                log::warn!("launch arguments and later launches are not handled: {err}");
                None
            }
        };

    // Local hosts answer in-process; their calls never reach `outbound`.
    runtime.register_host(istmo_data_store::DataStoreHost::new(
        istmo_data_store::DesktopDataStoreFactory,
    ));
    runtime.register_host(istmo_notifications::NotificationsHost::new(
        istmo_notifications::DesktopNotifications::default(),
    ));
    // No OS push service on desktop: notices arrive while the app runs.
    runtime.register_host(istmo_notifications::push::PushNotificationsHost::new(
        istmo_notifications::push::UnavailablePush::default(),
    ));
    // Store pages of push distributors and other links, in the browser.
    runtime.register_host(istmo_opener::OpenerHost::new(
        istmo_opener::DesktopOpener::default(),
    ));
    // Google sign-in in the default browser with a loopback callback.
    runtime.register_host(istmo_web_auth::WebAuthHost::new(
        istmo_web_auth::desktop::DesktopWebAuth::new(&runtime),
    ));
    runtime.register_host(istmo_haptics::HapticsHost::new(
        istmo_haptics::DesktopHaptics,
    ));
    // Secrets in the Secret Service, the data-protection keychain or DPAPI.
    runtime.register_host(istmo_secure_storage::SecureStorageHost::new(
        istmo_secure_storage::DesktopSecureStorage::default(),
    ));
    // Native Sign in with Apple in a signed macOS bundle; elsewhere it
    // reports itself unavailable and is not offered.
    #[cfg(target_os = "macos")]
    runtime.register_host(istmo_apple_sign_in::AppleSignInHost::new(
        istmo_apple_sign_in::DesktopAppleSignIn,
    ));
    #[cfg(not(target_os = "macos"))]
    runtime.register_host(istmo_apple_sign_in::AppleSignInHost::new(
        istmo_apple_sign_in::UnavailableAppleSignIn,
    ));
    // No system back on desktop: Escape and the mouse back button go back.
    runtime.register_host(istmo_back::BackNavigationHost::new(
        istmo_back::NoSystemBack,
    ));
    // No health store on desktop: every call reports it.
    runtime.register_host(istmo_health::HealthHost::new(
        istmo_health::UnavailableHealth,
    ));
    // The system clipboard: Wayland data-control or X11, the macOS
    // pasteboard, the Windows clipboard.
    runtime.register_host(istmo_clipboard::ClipboardHost::new(
        istmo_clipboard::DesktopClipboard::default(),
    ));
    // No camera scanner on desktop: scans report it, and the screens offer
    // typing the code instead.
    runtime.register_host(istmo_barcode_scanner::BarcodeScannerHost::new(
        istmo_barcode_scanner::DesktopBarcodeScanner,
    ));
    // The system save dialog (exports of the user's data).
    let picker = istmo_file_picker::DesktopFilePicker::new();
    runtime.register_host(istmo_file_picker::FilePickerHost::new(picker.clone()));
    picker.install_release_hook(&runtime);
    match istmo_share::DesktopShare::with_global_registry() {
        Ok(share) => runtime.register_host(istmo_share::ShareHost::new(share)),
        Err(err) => log::warn!("no desktop share sheet: {err}"),
    }

    sample_system(&runtime);

    let emulator = Arc::clone(&runtime);
    let spawned = std::thread::Builder::new()
        .name("desktop-emulator".into())
        .spawn(move || {
            while let Ok(envelope) = outbound.recv() {
                emulate(&emulator, envelope);
            }
        });
    if let Err(err) = spawned {
        log::error!("cannot start the desktop emulator: {err}");
    }
    Ok(Some(Desktop {
        runtime,
        _launches: launches,
    }))
}

/// Publish the system's settings (the mobile runtimes do it natively):
/// once now, so the first window opens with them, then every
/// [`SAMPLE_INTERVAL`].
fn sample_system(runtime: &Arc<Runtime>) {
    let mut system = SystemInfoPublisher::install(runtime)
        .inspect_err(|err| log::warn!("system information not published: {err}"))
        .ok();
    let mut theme = ThemePreferencePublisher::install(runtime)
        .inspect_err(|err| log::warn!("system theme not published: {err}"))
        .ok();
    let mut network = NetworkStatePublisher::install(runtime)
        .inspect_err(|err| log::warn!("network state not published: {err}"))
        .ok();
    match DeviceInfoPublisher::install(runtime) {
        Ok(mut device) => device.publish(),
        Err(err) => log::warn!("device information not published: {err}"),
    }
    let mut tick = move || {
        if let Some(system) = &mut system {
            system.tick();
        }
        if let Some(theme) = &mut theme {
            theme.tick();
        }
        if let Some(network) = &mut network {
            network.tick();
        }
    };
    tick();
    let spawned = std::thread::Builder::new()
        .name("myos-system-sampler".into())
        .spawn(move || {
            loop {
                std::thread::sleep(SAMPLE_INTERVAL);
                tick();
            }
        });
    if let Err(err) = spawned {
        log::warn!("system settings are not followed: {err}");
    }
}

/// Answer a frame meant for a native backend that does not exist on
/// desktop (Google native sign-in): the caller gets an error instead of
/// waiting forever.
fn emulate(runtime: &Arc<Runtime>, envelope: Envelope) {
    let (call_id, what) = match envelope.frame {
        Frame::Call {
            call_id,
            plugin_id,
            method,
            ..
        } => (call_id, format!("{plugin_id}::{method}")),
        Frame::CreateInstance {
            call_id, plugin_id, ..
        } => (call_id, format!("{plugin_id} instance")),
        other => {
            log::debug!("desktop emulator ignores {other:?}");
            return;
        }
    };
    log::warn!("{what} has no desktop backend; failing the call");
    // An empty error payload reaches the caller as
    // `IstmoError::PluginError` instead of leaving it waiting forever.
    let reply = Envelope::new(Frame::Respond {
        call_id,
        result: Err(Vec::new()),
    });
    if let Err(err) = runtime.dispatch_inbound(reply) {
        log::debug!("desktop emulator reply for {what} dropped: {err}");
    }
}
