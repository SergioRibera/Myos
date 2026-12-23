//! What the screens ask of the device beyond the use cases.
//!
//! The shell implements it over istmo (haptics, system back, the rest-timer
//! notification, the saved navigation, the share sheet, the clipboard); a
//! recorder stands in for it in tests.

use std::cell::RefCell;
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
    /// Offer `url` to the system share sheet, titled `subject`.
    fn share_link(&self, subject: &str, url: &str);
    /// Put `text` on the clipboard.
    fn copy_text(&self, text: &str);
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
    /// [`UiPlatform::copy_text`].
    Copied(String),
}

/// A platform that records every call: previews, tests, the desktop until
/// a call has a desktop backend.
#[derive(Debug, Default, Clone)]
pub struct Recorder {
    calls: Rc<RefCell<Vec<Recorded>>>,
    navigation: Rc<RefCell<Option<String>>>,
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

    fn copy_text(&self, text: &str) {
        self.push(Recorded::Copied(text.to_owned()));
    }
}
