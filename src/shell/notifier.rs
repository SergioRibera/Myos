//! Reminders through `istmo-notifications`.
//!
//! Texts come from the app's catalogs in the interface language at the
//! time a reminder is scheduled; the cycle reminder's text says nothing
//! about the cycle and its content stays hidden on the lock screen.

use std::sync::{Arc, OnceLock};

use istmo::Runtime;
use istmo_notifications::{
    ChannelId, ChannelSpec, Interruption, LockScreen, Notification as Shown, NotificationError,
    NotificationsClient, PermissionRequest, PermissionState, Trigger,
};
use myos_app::PlatformError;
use myos_app::platform::{Notification, NotificationPermission, Notifier, Topic};
use myos_core::reminder::ReminderKind;

use super::block_on;
use myos_ui::messages::{self, text};

const SERVICE: &str = "notifications";
/// The channel every reminder goes to.
const CHANNEL: &str = "reminders";
/// The rest timer's notification (one at a time; a new rest replaces it).
const REST_ID: &str = "rest-timer";

fn failed(err: &impl std::fmt::Display) -> PlatformError {
    PlatformError::Failed {
        service: SERVICE,
        message: err.to_string(),
    }
}

fn platform_error(error: NotificationError) -> PlatformError {
    match error {
        NotificationError::PermissionDenied => PlatformError::Denied { service: SERVICE },
        NotificationError::Unsupported(_) => PlatformError::Unavailable { service: SERVICE },
        other => failed(&other),
    }
}

const fn permission(state: PermissionState) -> NotificationPermission {
    match state {
        PermissionState::Granted
        | PermissionState::Provisional
        | PermissionState::Ephemeral
        | PermissionState::NotRequired => NotificationPermission::Granted,
        PermissionState::NotDetermined => NotificationPermission::NotDetermined,
        PermissionState::Unavailable => NotificationPermission::Unsupported,
        // `Denied`, and any state newer than this build: not allowed.
        _ => NotificationPermission::Denied,
    }
}

/// Local notifications of the platform.
pub struct IstmoNotifier {
    /// `None` when the plugin is not available here.
    client: Option<NotificationsClient>,
    /// The reminders channel exists (created on first use, translated).
    channel: OnceLock<()>,
}

impl std::fmt::Debug for IstmoNotifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IstmoNotifier")
            .field("available", &self.client.is_some())
            .finish_non_exhaustive()
    }
}

impl IstmoNotifier {
    /// Notifications through `runtime`.
    #[must_use]
    pub fn new(runtime: &Arc<Runtime>) -> Self {
        Self {
            client: NotificationsClient::from_runtime(runtime)
                .inspect_err(|err| log::warn!("notifications unavailable: {err}"))
                .ok(),
            channel: OnceLock::new(),
        }
    }

    fn client(&self) -> Result<&NotificationsClient, PlatformError> {
        self.client
            .as_ref()
            .ok_or(PlatformError::Unavailable { service: SERVICE })
    }

    fn ensure_channel(&self, client: &NotificationsClient) -> Result<(), PlatformError> {
        if self.channel.get().is_some() {
            return Ok(());
        }
        let (name, description) = messages::REMINDER_CHANNEL;
        let channel = |id: &str, name: &str, description: &str| {
            Ok::<_, PlatformError>(ChannelSpec {
                id: ChannelId::try_from(id).map_err(|err| failed(&err))?,
                name: text(name),
                description: Some(text(description)),
                importance: Interruption::Normal,
                sound: None,
                vibration: None,
                light_color: None,
                show_badge: false,
                lock_screen: Some(LockScreen::HideContent),
                bypass_dnd: false,
                group: None,
            })
        };
        // The server's push messages are shown by the plugin in these
        // channels even while the app is closed, so they exist from the
        // first registration on.
        let mut specs = vec![channel(CHANNEL, name, description)?];
        for (id, name, description) in messages::PUSH_CHANNELS {
            specs.push(channel(id, name, description)?);
        }
        block_on(client.set_channels(specs))
            .map_err(NotificationError::from)
            .map_err(platform_error)?;
        let _set = self.channel.set(());
        Ok(())
    }

    /// The notification of a reminder.
    fn shown(notification: &Notification) -> Result<Shown, PlatformError> {
        let (title, body) = messages::notification(notification.topic);
        let shown = Shown::new(&notification.id, text(title))
            .and_then(|shown| shown.with_body(text(body)).with_channel(CHANNEL))
            .map_err(|err| failed(&err))?;
        let shown = match notification.topic.destination() {
            Some(destination) => shown.with_url(destination.url()),
            None => shown,
        };
        Ok(match notification.topic {
            Topic::Reminder(ReminderKind::PeriodSoon) => {
                shown.with_lock_screen(LockScreen::HideContent)
            }
            Topic::Reminder(
                ReminderKind::Workout
                | ReminderKind::CheckIn
                | ReminderKind::Meals
                | ReminderKind::WeighIn,
            )
            | Topic::WeeklySuggestions
            | Topic::WeeklySummary
            | Topic::SessionFeeling { .. } => shown,
        })
    }
}

impl IstmoNotifier {
    /// Create the notification channels (reminders and the server's push
    /// messages) if they are not there yet.
    ///
    /// # Errors
    /// The plugin is missing or refused the channels.
    pub fn ensure_channels(&self) -> Result<(), PlatformError> {
        self.ensure_channel(self.client()?)
    }

    /// Notify at `at` that the rest is over, replacing the previous rest.
    ///
    /// # Errors
    ///
    /// The plugin refused (no permission, unsupported).
    pub fn schedule_rest(
        &self,
        at: jiff::Timestamp,
        title: String,
        body: String,
    ) -> Result<(), PlatformError> {
        let client = self.client()?;
        self.ensure_channel(client)?;
        let shown = Shown::new(REST_ID, title)
            .and_then(|shown| shown.with_body(body).with_channel(CHANNEL))
            .map_err(|err| failed(&err))?;
        block_on(client.schedule_checked(shown, Trigger::At(at.as_millisecond())))
            .map(drop)
            .map_err(platform_error)
    }

    /// Cancel the rest notification, shown or pending.
    ///
    /// # Errors
    ///
    /// The plugin refused.
    pub fn cancel_rest(&self) -> Result<(), PlatformError> {
        self.cancel(REST_ID)
    }
}

impl Notifier for IstmoNotifier {
    fn permission(&self) -> NotificationPermission {
        self.client
            .as_ref()
            .map_or(NotificationPermission::Unsupported, |client| {
                block_on(client.permission()).map_or_else(
                    |err| {
                        log::warn!("notification permission unknown: {err}");
                        NotificationPermission::Unsupported
                    },
                    |status| permission(status.state),
                )
            })
    }

    fn request_permission(&self) -> NotificationPermission {
        self.client
            .as_ref()
            .map_or(NotificationPermission::Unsupported, |client| {
                block_on(client.ensure_permission(PermissionRequest::default())).map_or_else(
                    |err| {
                        log::warn!("notification permission not asked: {err}");
                        NotificationPermission::Unsupported
                    },
                    |status| permission(status.state),
                )
            })
    }

    fn schedule(&self, notification: &Notification) -> Result<(), PlatformError> {
        let client = self.client()?;
        self.ensure_channel(client)?;
        let shown = Self::shown(notification)?;
        block_on(client.schedule_checked(shown, Trigger::At(notification.at.as_millisecond())))
            .map(drop)
            .map_err(platform_error)
    }

    fn cancel_prefixed(&self, prefix: &str) -> Result<(), PlatformError> {
        let client = self.client()?;
        let pending = block_on(client.pending())
            .map_err(NotificationError::from)
            .map_err(platform_error)?;
        for scheduled in pending {
            let id = scheduled.notification.id;
            if id.value.starts_with(prefix) {
                block_on(client.cancel(id))
                    .map_err(NotificationError::from)
                    .map_err(platform_error)?;
            }
        }
        Ok(())
    }

    fn cancel(&self, id: &str) -> Result<(), PlatformError> {
        let client = self.client()?;
        let id = istmo_notifications::NotificationId::try_from(id).map_err(|err| failed(&err))?;
        block_on(client.cancel(id))
            .map_err(NotificationError::from)
            .map_err(platform_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminders_go_to_their_channel_and_the_cycle_one_stays_hidden() {
        let at = jiff::Timestamp::from_second(1_800_000_000).expect("timestamp");
        let reminder = |kind| Notification {
            id: format!("reminder:{}:1800000000", uuid::Uuid::nil()),
            topic: Topic::Reminder(kind),
            at,
        };
        let period = IstmoNotifier::shown(&reminder(ReminderKind::PeriodSoon)).expect("valid");
        assert_eq!(period.lock_screen, Some(LockScreen::HideContent));
        assert_eq!(
            period
                .channel
                .as_ref()
                .map(|channel| channel.value.as_str()),
            Some(CHANNEL)
        );
        let workout = IstmoNotifier::shown(&reminder(ReminderKind::Workout)).expect("valid");
        assert_eq!(workout.title, text("reminder-workout-title"));
        assert!(period.validate().is_ok() && workout.validate().is_ok());
        let summary = IstmoNotifier::shown(&Notification {
            id: "weekly:6:1800000000".to_owned(),
            topic: Topic::WeeklySummary,
            at,
        })
        .expect("valid");
        assert_eq!(summary.title, text("notify-summary-title"));
        assert_eq!(summary.url, None);
        let topic = Topic::SessionFeeling {
            session: uuid::Uuid::from_u128(7).into(),
            day: jiff::civil::date(2027, 1, 15),
        };
        let feeling = IstmoNotifier::shown(&Notification {
            id: format!("feeling:{}", uuid::Uuid::from_u128(7)),
            topic,
            at,
        })
        .expect("valid");
        assert!(feeling.validate().is_ok());
        assert_eq!(
            feeling
                .url
                .as_deref()
                .and_then(myos_app::platform::LocalDestination::parse),
            topic.destination(),
            "a tap opens that session's summary"
        );
    }

    #[test]
    fn permission_states_map_to_the_app_ones() {
        assert_eq!(
            permission(PermissionState::NotRequired),
            NotificationPermission::Granted
        );
        assert_eq!(
            permission(PermissionState::Unavailable),
            NotificationPermission::Unsupported
        );
    }
}
