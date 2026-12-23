//! What the screens ask of the device beyond the use cases.
//!
//! The shell implements it over istmo (haptics, system back, the rest-timer
//! notification, the saved navigation, the share sheet, the clipboard, the
//! camera scanner); a recorder stands in for it in tests.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Tactile feedback, sparingly: confirmations and boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Haptic {
    /// A value moved one step (stepper, picker).
    Selection,
    /// A step hit its minimum or maximum.
    Boundary,
    /// Something was done (a set logged, a session finished).
    Success,
    /// Something was refused.
    Warning,
}

/// The rest timer's alarm: a notification when the rest ends, so it is
/// heard with the screen off or the app in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestAlarm {
    /// When the rest ends.
    pub at: jiff::Timestamp,
    /// Notification title, localized.
    pub title: String,
    /// Notification text, localized.
    pub body: String,
}

/// What a camera scan looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScanKind {
    /// A product barcode (EAN / UPC) to look up a food.
    Product,
    /// A QR code (a shared routine's link).
    Qr,
}

/// How a camera scan ended.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ScanOutcome {
    /// The code read, as text.
    Code(String),
    /// The user closed the scanner.
    Cancelled,
    /// The device has no camera scanner.
    Unavailable,
    /// The user refused camera access.
    PermissionDenied,
    /// The scanner failed (the platform's message went to the log).
    Failed,
}

/// How saving a file where the user chose ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveOutcome {
    /// Written where the user chose.
    Saved,
    /// The user closed the dialog.
    Cancelled,
    /// The device has no save dialog.
    Unavailable,
    /// Writing failed (the platform's message went to the log).
    Failed,
}

/// How picking a file to read ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenOutcome {
    /// The file's bytes.
    Opened(Vec<u8>),
    /// The user closed the picker.
    Cancelled,
    /// The device has no file picker.
    Unavailable,
    /// The file is larger than [`OPEN_LIMIT`].
    TooLarge,
    /// Reading failed (the platform's message went to the log).
    Failed,
}

/// Largest file read for an import (the CSV reader's own limit).
pub const OPEN_LIMIT: u64 = myos_core::import::MAX_BYTES as u64;

/// What a file the user picks may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpenKind {
    /// A CSV export of another app (or a spreadsheet saved as CSV).
    Csv,
}

/// Device services the screens use.
pub trait UiPlatform {
    /// Play `feedback` (no-op where the device has no haptics).
    fn haptic(&self, feedback: Haptic);
    /// Whether the app takes the system back now (Android): true while a
    /// sheet is open or a screen can be popped.
    fn set_back_enabled(&self, enabled: bool);
    /// Leave the app on a back with nowhere to go (Android).
    fn default_back(&self);
    /// Schedule the rest alarm, replacing the previous one.
    fn schedule_rest_alarm(&self, alarm: RestAlarm);
    /// Cancel the rest alarm.
    fn cancel_rest_alarm(&self);
    /// Keep the navigation for the next start (the process may be killed in
    /// the background).
    fn save_navigation(&self, state: &str);
    /// The navigation kept by the last run.
    fn saved_navigation(&self) -> Option<String>;
    /// Keep the appearance the user chose (it lives in the database) for
    /// the next start's loading screen, drawn before the database opens.
    fn remember_theme(&self, _theme: myos_uikit::ThemeMode) {}
    /// Offer `url` to the system share sheet, titled `subject`.
    fn share_link(&self, subject: &str, url: &str);
    /// Open the share sheet with `text` (a report).
    fn share_text(&self, subject: &str, text: &str);
    /// Put `text` on the clipboard.
    fn copy_text(&self, text: &str);
    /// Open `url` (an `https` page: a store listing) with the system.
    fn open_url(&self, url: &str);
    /// Whether this device has a camera scanner (phones); desktops offer
    /// typing the code instead.
    fn can_scan(&self) -> bool;
    /// Whether this device vibrates (phones): the vibration setting is
    /// offered only then.
    fn can_vibrate(&self) -> bool {
        true
    }
    /// Open the camera scanner for `kind` with `prompt` over it; the
    /// outcome arrives on the receiver.
    fn scan(&self, kind: ScanKind, prompt: &str) -> flume::Receiver<ScanOutcome>;
    /// A private directory for files being prepared (an export before it
    /// is saved); created when missing.
    fn scratch_dir(&self) -> PathBuf;
    /// Let the user choose where to keep the file at `source` (the system
    /// save dialog), offered as `name` of type `mime`, and write it there;
    /// `source` is removed afterwards whatever the outcome, which arrives
    /// on the receiver.
    fn save_file(&self, source: &Path, name: &str, mime: &str) -> flume::Receiver<SaveOutcome>;
    /// Let the user pick a file of `kind` (the system file picker) and read
    /// it, up to [`OPEN_LIMIT`]; the outcome arrives on the receiver.
    fn open_file(&self, kind: OpenKind) -> flume::Receiver<OpenOutcome>;
}

/// What a [`Recorder`] saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// [`UiPlatform::haptic`].
    Haptic(Haptic),
    /// [`UiPlatform::set_back_enabled`].
    BackEnabled(bool),
    /// [`UiPlatform::default_back`].
    DefaultBack,
    /// [`UiPlatform::schedule_rest_alarm`].
    RestAlarm(RestAlarm),
    /// [`UiPlatform::cancel_rest_alarm`].
    RestAlarmCancelled,
    /// [`UiPlatform::share_link`]: subject and link.
    SharedLink(String, String),
    /// [`UiPlatform::share_text`]: subject and text.
    SharedText(String, String),
    /// [`UiPlatform::copy_text`].
    Copied(String),
    /// [`UiPlatform::open_url`].
    OpenedUrl(String),
    /// [`UiPlatform::scan`]: what it looked for and the prompt.
    Scanned(ScanKind, String),
    /// [`UiPlatform::save_file`]: the name offered and the type.
    Saved(String, String),
    /// [`UiPlatform::open_file`].
    Opened(OpenKind),
}

/// A platform that records every call: previews, tests, the desktop until
/// a call has a desktop backend.
#[derive(Debug, Default, Clone)]
pub struct Recorder {
    calls: Rc<RefCell<Vec<Recorded>>>,
    navigation: Rc<RefCell<Option<String>>>,
    no_scanner: Rc<Cell<bool>>,
    no_vibration: Rc<Cell<bool>>,
    scans: Rc<RefCell<VecDeque<ScanOutcome>>>,
    saves: Rc<RefCell<VecDeque<SaveOutcome>>>,
    opens: Rc<RefCell<VecDeque<OpenOutcome>>>,
    scratch: Rc<RefCell<Option<PathBuf>>>,
}

impl Recorder {
    /// Everything recorded so far, oldest first.
    #[must_use]
    pub fn calls(&self) -> Vec<Recorded> {
        self.calls.borrow().clone()
    }

    fn push(&self, call: Recorded) {
        self.calls.borrow_mut().push(call);
    }

    /// Act as a device without a camera scanner (a desktop).
    pub fn without_scanner(&self) {
        self.no_scanner.set(true);
    }

    /// Play a device that does not vibrate (a desktop).
    pub fn without_vibration(&self) {
        self.no_vibration.set(true);
    }

    /// The next scan ends with `outcome` (scans with nothing queued are
    /// cancelled).
    pub fn queue_scan(&self, outcome: ScanOutcome) {
        self.scans.borrow_mut().push_back(outcome);
    }

    /// The next file picked ends with `outcome` (picks with nothing queued
    /// are cancelled).
    pub fn queue_open(&self, outcome: OpenOutcome) {
        self.opens.borrow_mut().push_back(outcome);
    }

    /// The next save ends with `outcome` (saves with nothing queued are
    /// saved).
    pub fn queue_save(&self, outcome: SaveOutcome) {
        self.saves.borrow_mut().push_back(outcome);
    }

    /// Where a saved file landed: `saved/<name>` in the scratch directory.
    #[must_use]
    pub fn saved_path(&self, name: &str) -> PathBuf {
        self.scratch_dir().join("saved").join(name)
    }
}

impl UiPlatform for Recorder {
    fn haptic(&self, feedback: Haptic) {
        self.push(Recorded::Haptic(feedback));
    }

    fn set_back_enabled(&self, enabled: bool) {
        self.push(Recorded::BackEnabled(enabled));
    }

    fn default_back(&self) {
        self.push(Recorded::DefaultBack);
    }

    fn schedule_rest_alarm(&self, alarm: RestAlarm) {
        self.push(Recorded::RestAlarm(alarm));
    }

    fn cancel_rest_alarm(&self) {
        self.push(Recorded::RestAlarmCancelled);
    }

    fn save_navigation(&self, state: &str) {
        *self.navigation.borrow_mut() = Some(state.to_owned());
    }

    fn saved_navigation(&self) -> Option<String> {
        self.navigation.borrow().clone()
    }

    fn share_link(&self, subject: &str, url: &str) {
        self.push(Recorded::SharedLink(subject.to_owned(), url.to_owned()));
    }

    fn share_text(&self, subject: &str, text: &str) {
        self.push(Recorded::SharedText(subject.to_owned(), text.to_owned()));
    }

    fn copy_text(&self, text: &str) {
        self.push(Recorded::Copied(text.to_owned()));
    }

    fn open_url(&self, url: &str) {
        self.push(Recorded::OpenedUrl(url.to_owned()));
    }

    fn can_scan(&self) -> bool {
        !self.no_scanner.get()
    }

    fn can_vibrate(&self) -> bool {
        !self.no_vibration.get()
    }

    fn scan(&self, kind: ScanKind, prompt: &str) -> flume::Receiver<ScanOutcome> {
        self.push(Recorded::Scanned(kind, prompt.to_owned()));
        let outcome = if self.can_scan() {
            self.scans
                .borrow_mut()
                .pop_front()
                .unwrap_or(ScanOutcome::Cancelled)
        } else {
            ScanOutcome::Unavailable
        };
        let (tell, told) = flume::bounded(1);
        if tell.send(outcome).is_err() {
            log::debug!("the scan outcome had no reader");
        }
        told
    }

    fn scratch_dir(&self) -> PathBuf {
        let mut scratch = self.scratch.borrow_mut();
        let dir = scratch
            .get_or_insert_with(|| {
                static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                std::env::temp_dir().join(format!("myos-ui-scratch-{}-{n}", std::process::id()))
            })
            .clone();
        if let Err(err) = std::fs::create_dir_all(&dir) {
            log::warn!("no scratch directory: {err}");
        }
        dir
    }

    fn save_file(&self, source: &Path, name: &str, mime: &str) -> flume::Receiver<SaveOutcome> {
        self.push(Recorded::Saved(name.to_owned(), mime.to_owned()));
        let mut outcome = self
            .saves
            .borrow_mut()
            .pop_front()
            .unwrap_or(SaveOutcome::Saved);
        if outcome == SaveOutcome::Saved {
            let dest = self.saved_path(name);
            let copied = dest
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::copy(source, &dest).map(drop));
            if let Err(err) = copied {
                log::warn!("the file was not kept: {err}");
                outcome = SaveOutcome::Failed;
            }
        }
        if let Err(err) = std::fs::remove_file(source) {
            log::debug!("the prepared file stays: {err}");
        }
        let (tell, told) = flume::bounded(1);
        if tell.send(outcome).is_err() {
            log::debug!("the save outcome had no reader");
        }
        told
    }

    fn open_file(&self, kind: OpenKind) -> flume::Receiver<OpenOutcome> {
        self.push(Recorded::Opened(kind));
        let outcome = self
            .opens
            .borrow_mut()
            .pop_front()
            .unwrap_or(OpenOutcome::Cancelled);
        let (tell, told) = flume::bounded(1);
        if tell.send(outcome).is_err() {
            log::debug!("the open outcome had no reader");
        }
        told
    }
}
