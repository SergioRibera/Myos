//! Message ids of what the use cases report, in the app's catalogs
//! (`locales/<language>/myos.ftl`).
//!
//! The use cases return data, never text: errors carry an [`ErrorId`],
//! screens an [`Empty`] state or a notice. Each of those maps to one
//! message here; the matches are exhaustive, so a new variant does not
//! build until it has a message, and the tests check that every message
//! exists in every language.

use myos_app::health::HealthAvailability;
use myos_app::platform::{NotificationPermission, SignInMethod};
use myos_app::training::HomeNotice;
use myos_app::{AuthState, Empty, ErrorId, SignInStep, SyncPhase};
use myos_core::cycle::{DayState, FertileExplanation, NoFertileWindow, NoForecast};
use myos_core::reminder::ReminderKind;

/// A value the UI shows as one message.
pub trait MessageId {
    /// The catalog id of its message.
    fn message_id(&self) -> &'static str;
}

/// The text of `id` in the interface language.
#[must_use]
pub fn text(id: &str) -> String {
    crate::CATALOG.text(id)
}

/// The text of a failure, with its parameters.
#[must_use]
pub fn error_text(error: &myos_app::UserError) -> String {
    use myos_app::error::Param;
    let args: Vec<(&str, istmo_i18n::Arg)> = error
        .params
        .iter()
        .map(|(name, param)| {
            let arg = match param {
                Param::Count(count) => istmo_i18n::Arg::from(*count),
                Param::Day(day) => istmo_i18n::Arg::from(crate::format::day_overline(*day)),
                Param::Instant(millis) => istmo_i18n::Arg::from(
                    jiff::Timestamp::from_millisecond(*millis)
                        .map(|at| {
                            crate::format::day_overline(
                                jiff::tz::Offset::UTC.to_datetime(at).date(),
                            )
                        })
                        .unwrap_or_default(),
                ),
                Param::Key(key) => istmo_i18n::Arg::from(*key),
            };
            (*name, arg)
        })
        .collect();
    crate::CATALOG.text_with(error.id.message_id(), &args)
}

impl MessageId for ErrorId {
    fn message_id(&self) -> &'static str {
        Self::message_id(*self)
    }
}

impl MessageId for Empty {
    fn message_id(&self) -> &'static str {
        match self {
            Self::NothingYet => "empty-nothing-yet",
            Self::NothingInPeriod => "empty-nothing-in-period",
            Self::NoCatalog => "empty-no-catalog",
            Self::NoGoal => "empty-no-goal",
            Self::NotEnabled => "empty-not-enabled",
            Self::SignedOut => "empty-signed-out",
            Self::NoClients => "empty-no-clients",
            Self::NotShared => "empty-not-shared",
        }
    }
}

impl MessageId for HomeNotice {
    fn message_id(&self) -> &'static str {
        match self {
            Self::NoCatalog => "home-notice-no-catalog",
            Self::NoGoal => "home-notice-no-goal",
            Self::NothingRecent => "home-notice-nothing-recent",
        }
    }
}

impl MessageId for SyncPhase {
    fn message_id(&self) -> &'static str {
        match self {
            Self::NotSignedIn => "sync-not-signed-in",
            Self::Idle => "sync-idle",
            Self::Syncing => "sync-syncing",
            Self::Offline => "sync-offline",
            Self::Failing { .. } => "sync-failing",
            Self::UpdateRequired => "sync-update-required",
            Self::SignInRequired => "sync-sign-in-required",
        }
    }
}

impl MessageId for AuthState {
    fn message_id(&self) -> &'static str {
        match self {
            Self::SignedOut => "auth-signed-out",
            Self::SigningIn(step) => step.message_id(),
            Self::CodeSent { .. } => "auth-code-sent",
            Self::SignedIn(_) => "auth-signed-in",
            Self::AccountMismatch { .. } => "auth-account-mismatch",
            Self::SignInRequired { .. } => "auth-sign-in-required",
            Self::AccountDeleted => "auth-account-deleted",
        }
    }
}

impl MessageId for SignInStep {
    fn message_id(&self) -> &'static str {
        match self {
            Self::Starting => "sign-in-step-starting",
            Self::WaitingForProvider(_) => "sign-in-step-waiting",
            Self::Verifying => "sign-in-step-verifying",
        }
    }
}

impl MessageId for SignInMethod {
    fn message_id(&self) -> &'static str {
        match self {
            Self::Google => "sign-in-method-google",
            Self::Apple => "sign-in-method-apple",
            Self::GoogleBrowser => "sign-in-method-google-browser",
            Self::AppleBrowser => "sign-in-method-apple-browser",
        }
    }
}

impl MessageId for DayState {
    fn message_id(&self) -> &'static str {
        match self {
            Self::Usual => "cycle-day-usual",
            Self::Period => "cycle-day-period",
            Self::PeriodExpected => "cycle-day-period-expected",
        }
    }
}

impl MessageId for NoForecast {
    fn message_id(&self) -> &'static str {
        match self {
            Self::NotTracking => "cycle-no-forecast-not-tracking",
            Self::NotEnoughData => "cycle-no-forecast-not-enough-data",
            Self::HormonalContraception => "cycle-no-forecast-hormonal-contraception",
            Self::LifeStage => "cycle-no-forecast-life-stage",
            Self::NoCycles => "cycle-no-forecast-no-cycles",
        }
    }
}

impl MessageId for NoFertileWindow {
    fn message_id(&self) -> &'static str {
        match self {
            Self::RulesVersion => "cycle-no-fertile-rules-version",
            Self::NotTracking => "cycle-no-fertile-not-tracking",
            Self::NotEnoughData => "cycle-no-fertile-not-enough-data",
            Self::HormonalContraception => "cycle-no-fertile-hormonal-contraception",
            Self::PregnancyOrPostpartum => "cycle-no-fertile-pregnancy-or-postpartum",
            Self::NoCycles => "cycle-no-fertile-no-cycles",
            Self::IrregularCycles => "cycle-no-fertile-irregular-cycles",
            Self::TooFewCycles => "cycle-no-fertile-too-few-cycles",
        }
    }
}

impl MessageId for FertileExplanation {
    fn message_id(&self) -> &'static str {
        self.template_id()
    }
}

impl MessageId for HealthAvailability {
    fn message_id(&self) -> &'static str {
        match self {
            Self::Available => "health-available",
            Self::NotInstalled => "health-not-installed",
            Self::UpdateRequired => "health-update-required",
            Self::Unsupported => "health-unsupported",
            Self::Restricted => "health-restricted",
        }
    }
}

impl MessageId for NotificationPermission {
    fn message_id(&self) -> &'static str {
        match self {
            Self::Granted => "notifications-granted",
            Self::NotDetermined => "notifications-not-determined",
            Self::Denied => "notifications-denied",
            Self::Unsupported => "notifications-unsupported",
        }
    }
}

/// Title and body ids of a reminder's notification. The period reminder
/// says nothing about the cycle: its text shows on the lock screen.
#[must_use]
pub const fn reminder(kind: ReminderKind) -> (&'static str, &'static str) {
    match kind {
        ReminderKind::Workout => ("reminder-workout-title", "reminder-workout-body"),
        ReminderKind::CheckIn => ("reminder-check-in-title", "reminder-check-in-body"),
        ReminderKind::Meals => ("reminder-meals-title", "reminder-meals-body"),
        ReminderKind::WeighIn => ("reminder-weigh-in-title", "reminder-weigh-in-body"),
        ReminderKind::PeriodSoon => ("reminder-period-soon-title", "reminder-period-soon-body"),
    }
}

/// Title and body ids of a local notification: a reminder's, or the
/// weekly suggestions' and summary's (neither says what the week held: it
/// shows on the lock screen).
#[must_use]
pub const fn notification(topic: myos_app::platform::Topic) -> (&'static str, &'static str) {
    match topic {
        myos_app::platform::Topic::Reminder(kind) => reminder(kind),
        myos_app::platform::Topic::WeeklySuggestions => {
            ("notify-suggestions-title", "notify-suggestions-body")
        }
        myos_app::platform::Topic::WeeklySummary => ("notify-summary-title", "notify-summary-body"),
        myos_app::platform::Topic::SessionFeeling { .. } => {
            ("reminder-feeling-title", "reminder-feeling-body")
        }
    }
}

/// Name and description ids of the reminders notification channel.
pub const REMINDER_CHANNEL: (&str, &str) =
    ("reminder-channel-name", "reminder-channel-description");

/// The channels the server's push messages go to: id, name and
/// description ids. The ids are the server's (`myos_server::push::channel`).
pub const PUSH_CHANNELS: [(&str, &str, &str); 3] = [
    (
        "professionals",
        "push-channel-professionals",
        "push-channel-professionals-description",
    ),
    (
        "client_alerts",
        "push-channel-client-alerts",
        "push-channel-client-alerts-description",
    ),
    (
        "account",
        "push-channel-account",
        "push-channel-account-description",
    ),
];

/// Label ids of the cycle screen's estimate (shown with the
/// [`FertileExplanation`]).
pub const FERTILE_LABELS: [&str; 2] = ["cycle-fertile-window", "cycle-ovulation-estimate"];

#[cfg(test)]
mod tests {
    use myos_app::health::HealthAvailability as H;
    use myos_app::platform::NotificationPermission as N;
    use myos_app::{ErrorId as E, UserError};
    use myos_core::cycle::{NoFertileWindow as F, NoForecast as R};

    use super::*;

    /// Every message the app shows, by value.
    #[expect(clippy::too_many_lines, reason = "one list of every variant")]
    fn every_id() -> Vec<&'static str> {
        let errors = [
            E::Offline,
            E::ServerUnavailable,
            E::RateLimited,
            E::SignInRequired,
            E::SignInCancelled,
            E::SignInFailed,
            E::ProviderUnavailable,
            E::InvalidCode,
            E::InvalidLink,
            E::AccountDeleted,
            E::DeletionPending,
            E::Forbidden,
            E::NotFound,
            E::Conflict,
            E::SeatLimit,
            E::ClientLimit,
            E::LinkInactive,
            E::NoGrant,
            E::ShareUnavailable,
            E::ShareExhausted,
            E::IdentityInUse,
            E::LastIdentity,
            E::InvalidInput,
            E::UpdateRequired,
            E::DatabaseUnavailable,
            E::AccountMismatch,
            E::UnsyncedChanges,
            E::ReauthRequired,
            E::NotThisAccount,
            E::AlreadyImported,
            E::ImportUnreadable,
            E::ImportUnknownFormat,
            E::ImportTooLarge,
            E::StorageFailed,
            E::PermissionDenied,
            E::PlatformUnavailable,
            E::Unexpected,
        ];
        let empty = [
            Empty::NothingYet,
            Empty::NothingInPeriod,
            Empty::NoCatalog,
            Empty::NoGoal,
            Empty::NotEnabled,
            Empty::SignedOut,
            Empty::NoClients,
            Empty::NotShared,
        ];
        let user = uuid::Uuid::nil();
        let auth = [
            AuthState::SignedOut,
            AuthState::CodeSent {
                email: "ana@example.com".into(),
            },
            AuthState::SignedIn(myos_app::AccountView {
                user_id: user,
                created: false,
                deletion_due_at_ms: None,
            }),
            AuthState::AccountMismatch { user_id: user },
            AuthState::SignInRequired { user_id: user },
            AuthState::AccountDeleted,
        ];
        let methods = [
            SignInMethod::Google,
            SignInMethod::Apple,
            SignInMethod::GoogleBrowser,
            SignInMethod::AppleBrowser,
        ];
        let steps = [
            SignInStep::Starting,
            SignInStep::WaitingForProvider(SignInMethod::Google),
            SignInStep::Verifying,
        ];
        let phases = [
            SyncPhase::NotSignedIn,
            SyncPhase::Idle,
            SyncPhase::Syncing,
            SyncPhase::Offline,
            SyncPhase::Failing {
                error: UserError::new(E::Offline),
                retry_at_ms: 0,
            },
            SyncPhase::UpdateRequired,
            SyncPhase::SignInRequired,
        ];
        let reminders = [
            ReminderKind::Workout,
            ReminderKind::CheckIn,
            ReminderKind::Meals,
            ReminderKind::WeighIn,
            ReminderKind::PeriodSoon,
        ];
        let mut ids: Vec<&'static str> = Vec::new();
        ids.extend(errors.iter().map(MessageId::message_id));
        ids.extend(empty.iter().map(MessageId::message_id));
        ids.extend(
            [
                HomeNotice::NoCatalog,
                HomeNotice::NoGoal,
                HomeNotice::NothingRecent,
            ]
            .iter()
            .map(MessageId::message_id),
        );
        ids.extend(phases.iter().map(MessageId::message_id));
        ids.extend(auth.iter().map(MessageId::message_id));
        ids.extend(steps.iter().map(MessageId::message_id));
        ids.extend(methods.iter().map(MessageId::message_id));
        ids.extend(
            [DayState::Usual, DayState::Period, DayState::PeriodExpected]
                .iter()
                .map(MessageId::message_id),
        );
        ids.extend(
            [
                R::NotTracking,
                R::NotEnoughData,
                R::HormonalContraception,
                R::LifeStage,
                R::NoCycles,
            ]
            .iter()
            .map(MessageId::message_id),
        );
        ids.extend(
            [
                F::RulesVersion,
                F::NotTracking,
                F::NotEnoughData,
                F::HormonalContraception,
                F::PregnancyOrPostpartum,
                F::NoCycles,
                F::IrregularCycles,
                F::TooFewCycles,
            ]
            .iter()
            .map(MessageId::message_id),
        );
        ids.push(FertileExplanation::CalendarEstimate.message_id());
        ids.extend(FERTILE_LABELS);
        ids.extend(
            [
                H::Available,
                H::NotInstalled,
                H::UpdateRequired,
                H::Unsupported,
                H::Restricted,
            ]
            .iter()
            .map(MessageId::message_id),
        );
        ids.extend(
            [N::Granted, N::NotDetermined, N::Denied, N::Unsupported]
                .iter()
                .map(MessageId::message_id),
        );
        for kind in reminders {
            let (title, body) = reminder(kind);
            ids.extend(<[&str; 2]>::from((title, body)));
        }
        ids.extend([REMINDER_CHANNEL.0, REMINDER_CHANNEL.1, "app-name"]);
        for (_, name, description) in PUSH_CHANNELS {
            ids.extend([name, description]);
        }
        for topic in [
            myos_app::platform::Topic::WeeklySuggestions,
            myos_app::platform::Topic::WeeklySummary,
            myos_app::platform::Topic::SessionFeeling {
                session: uuid::Uuid::nil().into(),
                day: jiff::civil::Date::constant(2026, 11, 18),
            },
        ] {
            ids.extend(<[&str; 2]>::from(notification(topic)));
        }
        ids
    }

    #[test]
    fn every_message_exists_in_every_language() {
        let languages = crate::CATALOG.languages();
        assert!(languages.len() >= 2, "en and es");
        for id in every_id() {
            for language in &languages {
                assert!(
                    crate::CATALOG.has(language, id),
                    "{id} is missing in {language:?}"
                );
            }
        }
    }

    #[test]
    fn the_catalogs_pass_their_checks() {
        let report = crate::CATALOG.check();
        assert!(report.is_clean(), "{report:?}");
    }
}
