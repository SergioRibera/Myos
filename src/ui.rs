//! The window: the screens (`myos-ui`) fed from istmo.
//!
//! - [`ShellPlatform`] is what the screens ask of the device: haptics
//!   (`istmo-haptics`), the system back (`istmo-back`), the rest timer's
//!   notification (`istmo-notifications`) and the saved navigation (the
//!   device settings). Plugin calls run on one worker thread, so the UI
//!   thread never waits for the platform.
//! - [`feeds`] follow the system appearance, text scale, motion,
//!   contrast, insets and keyboard (`ThemePreference`, `SafeArea`), the
//!   links the app is opened with (`DeepLinks`) and the system back.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};

use istmo::Runtime;
use istmo::plugins::{
    ColorScheme, DeviceInfoClient, SafeArea, ThemePreference, ThemePreferenceClient,
};
use myos_app::links::Route;
use myos_app::platform::KeyValue;
use myos_ui::platform::{
    Haptic, OPEN_LIMIT, OpenKind, OpenOutcome, RestAlarm, SaveOutcome, ScanKind, ScanOutcome,
    UiPlatform,
};
use myos_ui::{Feeds, ShellInit};
use myos_uikit::{Appearance, Environment, Insets, Pointer, ShortcutKeys, ThemeMode};

use crate::shell::block_on;
use crate::shell::notifier::IstmoNotifier;
use crate::shell::settings::DataStoreSettings;

/// Device setting holding the navigation of the last run.
const NAVIGATION_KEY: &str = "ui-navigation";
/// Device setting holding the appearance the user chose, for the loading
/// screen of the next start.
const THEME_KEY: &str = "ui-theme";

/// The appearance the user chose last time (`System` when none was kept).
#[must_use]
pub fn remembered_theme(settings: &DataStoreSettings) -> ThemeMode {
    match settings.get(THEME_KEY).ok().flatten().as_deref() {
        Some("light") => ThemeMode::Light,
        Some("dark") => ThemeMode::Dark,
        _ => ThemeMode::System,
    }
}

/// The input model of this build's platform.
const fn pointer() -> Pointer {
    if cfg!(target_os = "android") {
        Pointer::TouchAndroid
    } else if cfg!(target_os = "ios") {
        Pointer::TouchIos
    } else {
        Pointer::Fine
    }
}

/// The keyboard conventions of the operating system istmo reports (⌘ on
/// Apple systems, Ctrl elsewhere).
fn shortcut_keys(runtime: &Arc<Runtime>) -> ShortcutKeys {
    DeviceInfoClient::from_runtime(runtime)
        .and_then(|client| client.current_or_fallback())
        .inspect_err(|err| log::warn!("device information unavailable: {err}"))
        .map_or_else(
            |_| ShortcutKeys::default(),
            |info| ShortcutKeys::of_os(&info.os_name),
        )
}

/// What the screens asked the device to do.
#[derive(Debug)]
enum Command {
    Haptic(Haptic),
    BackEnabled(bool),
    DefaultBack,
    Rest(RestAlarm),
    CancelRest,
    SaveNavigation(String),
    RememberTheme(ThemeMode),
    Share {
        subject: String,
        url: String,
    },
    ShareText {
        subject: String,
        text: String,
    },
    Copy(String),
    OpenUrl(String),
    Scan {
        kind: ScanKind,
        prompt: String,
        reply: flume::Sender<ScanOutcome>,
    },
    Save {
        source: PathBuf,
        name: String,
        mime: String,
        reply: flume::Sender<SaveOutcome>,
    },
    Open {
        kind: OpenKind,
        reply: flume::Sender<OpenOutcome>,
    },
}

/// The screens' device services over istmo.
#[derive(Debug)]
pub struct ShellPlatform {
    commands: mpsc::Sender<Command>,
    saved: Option<String>,
}

/// Run one command on the worker.
fn run(
    command: Command,
    runtime: &Arc<Runtime>,
    notifier: &IstmoNotifier,
    settings: &DataStoreSettings,
) {
    match command {
        Command::Haptic(feedback) => play(runtime, feedback),
        Command::Share { subject, url } => share(
            runtime,
            istmo_share::ShareRequest::url(url).with_subject(subject),
        ),
        Command::ShareText { subject, text } => share(
            runtime,
            istmo_share::ShareRequest::text(text).with_subject(subject),
        ),
        Command::Copy(text) => match istmo_clipboard::ClipboardClient::from_runtime(runtime) {
            Ok(client) => {
                if let Err(err) = block_on(client.copy_plain(text)) {
                    log::warn!("nothing copied: {err}");
                }
            }
            Err(err) => log::warn!("no clipboard: {err}"),
        },
        Command::OpenUrl(url) => match istmo_opener::OpenerClient::from_runtime(runtime) {
            Ok(client) => {
                // Only web pages: nothing else is ever offered to open.
                let policy = istmo_opener::SchemePolicy::only(["https"]);
                if let Err(err) = block_on(client.open_checked(url, &policy)) {
                    log::warn!("the page did not open: {err}");
                }
            }
            Err(err) => log::warn!("no opener: {err}"),
        },
        Command::Scan {
            kind,
            prompt,
            reply,
        } => {
            if reply.send(scan(runtime, kind, prompt)).is_err() {
                log::debug!("the screen that asked for a scan is gone");
            }
        }
        Command::Save {
            source,
            name,
            mime,
            reply,
        } => {
            let outcome = save(runtime, &source, name, mime);
            if let Err(err) = std::fs::remove_file(&source) {
                log::debug!("the prepared file stays: {err}");
            }
            if reply.send(outcome).is_err() {
                log::debug!("the screen that asked to save is gone");
            }
        }
        Command::Open { kind, reply } => {
            if reply.send(open(runtime, kind)).is_err() {
                log::debug!("the screen that asked for a file is gone");
            }
        }
        Command::BackEnabled(enabled) => {
            if let Ok(client) = istmo_back::BackNavigationClient::from_runtime(runtime)
                && let Err(err) = block_on(client.set_enabled(enabled))
            {
                log::debug!("system back not taken: {err}");
            }
        }
        Command::DefaultBack => {
            if let Ok(client) = istmo_back::BackNavigationClient::from_runtime(runtime)
                && let Err(err) = block_on(client.default_back())
            {
                log::debug!("system back not passed on: {err}");
            }
        }
        Command::Rest(alarm) => {
            if let Err(err) = notifier.schedule_rest(alarm.at, alarm.title, alarm.body) {
                log::info!("rest timer without a notification: {err}");
            }
        }
        Command::CancelRest => {
            if let Err(err) = notifier.cancel_rest() {
                log::debug!("rest notification not cancelled: {err}");
            }
        }
        Command::SaveNavigation(state) => keep(settings, NAVIGATION_KEY, &state),
        Command::RememberTheme(theme) => keep(
            settings,
            THEME_KEY,
            match theme {
                ThemeMode::System => "system",
                ThemeMode::Light => "light",
                ThemeMode::Dark => "dark",
            },
        ),
    }
}

/// Play `feedback` (istmo-haptics).
fn play(runtime: &Arc<Runtime>, feedback: Haptic) {
    use istmo_haptics::{Feedback, HapticsClient, ImpactStyle, NotificationType};
    let feedback = match feedback {
        Haptic::Selection => Feedback::Selection,
        Haptic::Boundary => Feedback::Impact(ImpactStyle::Light),
        Haptic::Success => Feedback::Notification(NotificationType::Success),
        Haptic::Warning => Feedback::Notification(NotificationType::Warning),
    };
    if let Ok(client) = HapticsClient::from_runtime(runtime)
        && let Err(err) = block_on(client.play(feedback))
    {
        log::debug!("no haptic feedback: {err}");
    }
}

/// Keep `value` under `key` in the device settings for the next start.
fn keep(settings: &DataStoreSettings, key: &str, value: &str) {
    if let Err(err) = settings.set(key, value) {
        log::debug!("{key} not kept: {err}");
    }
}

/// Ask where to keep `source` (istmo-file-picker's save dialog) and copy
/// it there.
fn save(runtime: &Arc<Runtime>, source: &Path, name: String, mime: String) -> SaveOutcome {
    use istmo_file_picker::{FilePickerClient, SaveConfig};
    let client = match FilePickerClient::from_runtime(runtime) {
        Ok(client) => client,
        Err(err) => {
            log::warn!("no save dialog: {err}");
            return SaveOutcome::Unavailable;
        }
    };
    let config = SaveConfig {
        suggested_name: Some(name),
        mime_type: Some(mime),
        overwrite_prompt: true,
        ..SaveConfig::default()
    };
    let picked = match block_on(client.save_file_owned(config)) {
        Ok(Some(picked)) => Arc::new(picked),
        Ok(None) => return SaveOutcome::Cancelled,
        Err(err) => {
            log::warn!("the save dialog failed: {err}");
            return SaveOutcome::Failed;
        }
    };
    let copied = block_on(picked.open_writer(&client))
        .map_err(|err| err.to_string())
        .and_then(|mut writer| {
            let mut file = std::fs::File::open(source).map_err(|err| err.to_string())?;
            std::io::copy(&mut file, &mut writer).map_err(|err| err.to_string())?;
            std::io::Write::flush(&mut writer).map_err(|err| err.to_string())
        });
    match copied {
        Ok(()) => SaveOutcome::Saved,
        Err(err) => {
            log::warn!("the file was not written: {err}");
            SaveOutcome::Failed
        }
    }
}

/// Let the user pick a file of `kind` (istmo-file-picker) and read it, up
/// to [`OPEN_LIMIT`].
fn open(runtime: &Arc<Runtime>, kind: OpenKind) -> OpenOutcome {
    use istmo_file_picker::{FileFilter, FilePickerClient, PickConfig};
    use std::io::Read as _;
    let client = match FilePickerClient::from_runtime(runtime) {
        Ok(client) => client,
        Err(err) => {
            log::warn!("no file picker: {err}");
            return OpenOutcome::Unavailable;
        }
    };
    let filter = match kind {
        OpenKind::Csv => FileFilter {
            mime_types: vec![
                "text/csv".into(),
                "text/comma-separated-values".into(),
                "application/csv".into(),
                "text/plain".into(),
            ],
            extensions: vec!["csv".into(), "txt".into()],
            uti_types: vec![
                "public.comma-separated-values-text".into(),
                "public.plain-text".into(),
            ],
        },
    };
    let config = PickConfig {
        filter,
        ..PickConfig::default()
    };
    let picked = match block_on(client.pick_file_owned(config)) {
        Ok(Some(picked)) => Arc::new(picked),
        Ok(None) => return OpenOutcome::Cancelled,
        Err(err) => {
            log::warn!("the file picker failed: {err}");
            return OpenOutcome::Failed;
        }
    };
    let mut bytes = Vec::new();
    let read = block_on(picked.open_reader(&client))
        .map_err(|err| err.to_string())
        .and_then(|reader| {
            // One byte past the limit tells a file that is too large.
            reader
                .take(OPEN_LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|err| err.to_string())
        });
    match read {
        Ok(_) if bytes.len() as u64 > OPEN_LIMIT => OpenOutcome::TooLarge,
        Ok(_) => OpenOutcome::Opened(bytes),
        Err(err) => {
            log::warn!("the file was not read: {err}");
            OpenOutcome::Failed
        }
    }
}

/// Run the camera scanner (istmo-barcode-scanner) and say how it ended.
fn scan(runtime: &Arc<Runtime>, kind: ScanKind, prompt: String) -> ScanOutcome {
    use istmo_barcode_scanner::{BarcodeFormat, BarcodeScannerClient, ScanConfig, ScanError};
    let formats = match kind {
        ScanKind::Product => vec![
            BarcodeFormat::Ean13,
            BarcodeFormat::Ean8,
            BarcodeFormat::UpcA,
            BarcodeFormat::UpcE,
        ],
        ScanKind::Qr => vec![BarcodeFormat::Qr],
    };
    let client = match BarcodeScannerClient::from_runtime(runtime) {
        Ok(client) => client,
        Err(err) => {
            log::warn!("no barcode scanner: {err}");
            return ScanOutcome::Unavailable;
        }
    };
    let config = ScanConfig {
        prompt: Some(prompt),
        formats,
    };
    match block_on(client.scan(config)).map_err(ScanError::from) {
        Ok(Some(code)) if !code.text.is_empty() => ScanOutcome::Code(code.text),
        Ok(Some(_)) => {
            log::info!("a scanned code carried no text");
            ScanOutcome::Failed
        }
        Ok(None) => ScanOutcome::Cancelled,
        Err(ScanError::Unavailable) => ScanOutcome::Unavailable,
        Err(ScanError::PermissionDenied) => ScanOutcome::PermissionDenied,
        Err(err) => {
            log::warn!("the scanner failed: {err}");
            ScanOutcome::Failed
        }
    }
}

impl ShellPlatform {
    /// Services of `runtime`, with the navigation the last run kept.
    #[must_use]
    pub fn start(runtime: &Arc<Runtime>, settings: Arc<DataStoreSettings>) -> Self {
        let saved = settings.get(NAVIGATION_KEY).ok().flatten();
        let (commands, received) = mpsc::channel::<Command>();
        let runtime = Arc::clone(runtime);
        let spawned = std::thread::Builder::new()
            .name("myos-ui-platform".into())
            .spawn(move || {
                let notifier = IstmoNotifier::new(&runtime);
                while let Ok(command) = received.recv() {
                    run(command, &runtime, &notifier, &settings);
                }
            });
        if let Err(err) = spawned {
            log::error!("device services unavailable to the screens: {err}");
        }
        Self { commands, saved }
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            log::debug!("device services stopped");
        }
    }
}

impl UiPlatform for ShellPlatform {
    fn haptic(&self, feedback: Haptic) {
        self.send(Command::Haptic(feedback));
    }

    fn set_back_enabled(&self, enabled: bool) {
        self.send(Command::BackEnabled(enabled));
    }

    fn default_back(&self) {
        self.send(Command::DefaultBack);
    }

    fn schedule_rest_alarm(&self, alarm: RestAlarm) {
        self.send(Command::Rest(alarm));
    }

    fn cancel_rest_alarm(&self) {
        self.send(Command::CancelRest);
    }

    fn save_navigation(&self, state: &str) {
        self.send(Command::SaveNavigation(state.to_owned()));
    }

    fn saved_navigation(&self) -> Option<String> {
        self.saved.clone()
    }

    fn remember_theme(&self, theme: ThemeMode) {
        self.send(Command::RememberTheme(theme));
    }

    fn share_link(&self, subject: &str, url: &str) {
        self.send(Command::Share {
            subject: subject.to_owned(),
            url: url.to_owned(),
        });
    }

    fn share_text(&self, subject: &str, text: &str) {
        self.send(Command::ShareText {
            subject: subject.to_owned(),
            text: text.to_owned(),
        });
    }

    fn copy_text(&self, text: &str) {
        self.send(Command::Copy(text.to_owned()));
    }

    fn open_url(&self, url: &str) {
        self.send(Command::OpenUrl(url.to_owned()));
    }

    fn can_scan(&self) -> bool {
        // The platform scanners are Android's and iOS's; desktops type the
        // code (istmo's desktop scanner reports itself unavailable).
        cfg!(any(target_os = "android", target_os = "ios"))
    }

    fn can_vibrate(&self) -> bool {
        // istmo's desktop haptics host plays nothing.
        cfg!(any(target_os = "android", target_os = "ios"))
    }

    fn scan(&self, kind: ScanKind, prompt: &str) -> flume::Receiver<ScanOutcome> {
        let (reply, outcome) = flume::bounded(1);
        self.send(Command::Scan {
            kind,
            prompt: prompt.to_owned(),
            reply,
        });
        outcome
    }

    fn scratch_dir(&self) -> PathBuf {
        let dir = istmo::path::cache_dir().join("exports");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            log::warn!("no directory for exports: {err}");
        }
        dir
    }

    fn save_file(&self, source: &Path, name: &str, mime: &str) -> flume::Receiver<SaveOutcome> {
        let (reply, outcome) = flume::bounded(1);
        self.send(Command::Save {
            source: source.to_owned(),
            name: name.to_owned(),
            mime: mime.to_owned(),
            reply,
        });
        outcome
    }

    fn open_file(&self, kind: OpenKind) -> flume::Receiver<OpenOutcome> {
        let (reply, outcome) = flume::bounded(1);
        self.send(Command::Open { kind, reply });
        outcome
    }
}

/// Open the share sheet with `request`.
fn share(runtime: &Arc<Runtime>, request: istmo_share::ShareRequest) {
    match istmo_share::ShareClient::from_runtime(runtime) {
        Ok(client) => {
            if let Err(err) = block_on(client.share(request)) {
                log::warn!("the share sheet did not open: {err}");
            }
        }
        Err(err) => log::warn!("no share sheet: {err}"),
    }
}

/// The environment fields istmo's theme preference sets.
const fn apply_theme(environment: &mut Environment, preference: &ThemePreference) {
    environment.system_appearance = match preference.color_scheme {
        ColorScheme::Light => Some(Appearance::Light),
        ColorScheme::Dark => Some(Appearance::Dark),
        // The system decides: the window's own preference stands in.
        ColorScheme::Auto => None,
    };
    environment.text_scale = preference.font_scale;
    environment.reduced_motion = preference.reduce_motion;
    environment.high_contrast = preference.high_contrast;
}

/// The environment fields istmo's safe area sets.
const fn apply_insets(environment: &mut Environment, insets: istmo::plugins::SafeAreaInsets) {
    let padding = insets.padding();
    environment.safe_area = Insets {
        top: padding.top,
        right: padding.right,
        bottom: padding.bottom,
        left: padding.left,
    };
    environment.keyboard = insets.ime.bottom;
}

/// The environment now, and a feed of its changes.
pub fn environment(runtime: &Arc<Runtime>) -> (Environment, flume::Receiver<Environment>) {
    let mut now = Environment {
        pointer: pointer(),
        shortcut_keys: shortcut_keys(runtime),
        ..Environment::default()
    };
    let theme = ThemePreferenceClient::from_runtime(runtime).ok();
    if let Some(preference) = theme
        .as_ref()
        .and_then(|theme| theme.current().ok().flatten())
    {
        apply_theme(&mut now, &preference);
    }
    let insets = SafeArea::from_runtime(runtime).ok();
    if let Some(current) = insets
        .as_ref()
        .and_then(|insets| insets.current().ok().flatten())
    {
        apply_insets(&mut now, current);
    }
    let shared = Arc::new(Mutex::new(now));
    let (tell, feed) = flume::unbounded();
    if let Some(theme) = theme {
        let stream = theme.stream();
        let shared = Arc::clone(&shared);
        let tell = tell.clone();
        let spawned = std::thread::Builder::new()
            .name("myos-ui-theme".into())
            .spawn(move || {
                while let Ok(preference) = stream.recv() {
                    let mut environment = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    apply_theme(&mut environment, &preference);
                    if tell.send(*environment).is_err() {
                        return;
                    }
                }
            });
        if let Err(err) = spawned {
            log::warn!("the screens do not follow the system theme: {err}");
        }
    }
    if let Some(insets) = insets {
        let stream = insets.stream();
        let spawned = std::thread::Builder::new()
            .name("myos-ui-insets".into())
            .spawn(move || {
                while let Ok(current) = stream.recv() {
                    let mut environment = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    apply_insets(&mut environment, current);
                    if tell.send(*environment).is_err() {
                        return;
                    }
                }
            });
        if let Err(err) = spawned {
            log::warn!("the screens do not follow the insets: {err}");
        }
    }
    (now, feed)
}

/// Forward the routed links the app is opened with.
fn links(
    opened: Option<Receiver<Route>>,
) -> Option<flume::Receiver<(myos_app::links::LinkKind, String)>> {
    let opened = opened?;
    let (tell, feed) = flume::unbounded();
    let spawned = std::thread::Builder::new()
        .name("myos-ui-links".into())
        .spawn(move || {
            while let Ok(route) = opened.recv() {
                if tell
                    .send((route.kind, route.token.expose().to_owned()))
                    .is_err()
                {
                    return;
                }
            }
        });
    spawned.ok().map(|_| feed)
}

/// Forward the system back (Android back button and gesture).
fn back(runtime: &Arc<Runtime>) -> Option<flume::Receiver<()>> {
    let client = istmo_back::BackNavigationClient::from_runtime(runtime).ok()?;
    let events = client.events().ok()?;
    let (tell, feed) = flume::unbounded();
    let spawned = std::thread::Builder::new()
        .name("myos-ui-back".into())
        .spawn(move || {
            while let Ok(item) = events.recv() {
                if item == istmo::StreamItem::Event(istmo_back::BackEvent::Invoked)
                    && tell.send(()).is_err()
                {
                    return;
                }
            }
        });
    spawned.ok().map(|_| feed)
}

/// Replay the on-screen keyboard's edits (istmo `SoftKeyboard`, published
/// by the Android activity) as key strokes in the focused field.
pub fn follow_soft_keyboard(runtime: &Arc<Runtime>, input: myos_uikit::SoftKeyboardInput) {
    use istmo::plugins::{KeyAction, SoftKeyboard};
    use myos_uikit::KeyStroke;
    let Ok(keyboard) = SoftKeyboard::from_runtime(runtime) else {
        return;
    };
    let stream = keyboard.stream();
    let spawned = std::thread::Builder::new()
        .name("myos-ui-keyboard".into())
        .spawn(move || {
            while let Ok(edit) = stream.recv() {
                input.send(edit.actions().into_iter().map(|action| match action {
                    KeyAction::Backspace => KeyStroke::Backspace,
                    KeyAction::Text(text) => KeyStroke::Text(text),
                    KeyAction::Enter => KeyStroke::Enter,
                }));
            }
        });
    if let Err(err) = spawned {
        log::warn!("the on-screen keyboard does not reach the fields: {err}");
    }
}

/// What reaches the screens from outside: links the app was opened with,
/// tapped push notifications, pushed messages shown in the app.
#[derive(Debug)]
pub struct Opened {
    /// Shared links and invitations, routed.
    pub links: Option<Receiver<Route>>,
    /// Where tapped push notifications lead.
    pub destinations: Option<flume::Receiver<myos_api::push::PushDestination>>,
    /// Where the app's own tapped notifications lead.
    pub reminders: Option<flume::Receiver<myos_app::platform::LocalDestination>>,
    /// Pushed messages that arrived while the app was on screen.
    pub notices: Option<flume::Receiver<myos_ui::PushNotice>>,
}

/// Everything the screens start with, made on the starting thread;
/// [`StartedShell::into_init`] finishes it on the UI thread.
#[derive(Debug)]
pub struct StartedShell {
    core: myos_ui::Core,
    platform: ShellPlatform,
    links: myos_app::links::PublicLinks,
    environment: Environment,
    feeds: Feeds,
}

impl StartedShell {
    /// Gather what the screens start with: the use cases, the device
    /// services, the environment and its feed (from [`environment`]), and
    /// the events from outside.
    pub fn new(
        runtime: &Arc<Runtime>,
        core: myos_ui::Core,
        links_base: myos_app::links::PublicLinks,
        opened: Opened,
        settings: Arc<DataStoreSettings>,
        (environment, environment_feed): (Environment, flume::Receiver<Environment>),
    ) -> Self {
        Self {
            core,
            platform: ShellPlatform::start(runtime, settings),
            links: links_base,
            environment,
            feeds: Feeds {
                environment: Some(environment_feed),
                links: links(opened.links),
                back: back(runtime),
                destinations: opened.destinations,
                reminders: opened.reminders,
                notices: opened.notices,
            },
        }
    }

    /// The screens' start, on the UI thread.
    #[must_use]
    pub fn into_init(self) -> ShellInit {
        ShellInit {
            core: self.core,
            platform: Rc::new(self.platform),
            links: self.links,
            environment: self.environment,
            feeds: self.feeds,
            start: None,
        }
    }
}

/// The window's root: the loading screen until the app is ready, then
/// the screens.
#[must_use]
pub fn root() -> impl freya::prelude::IntoElement {
    myos_ui::LaunchRoot
}
