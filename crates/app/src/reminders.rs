//! Reminders: train, check in, log meals, weigh in, period soon.
//!
//! They stay
//! on the device; the shell's notifier fires them. Every change schedules
//! the next two weeks of occurrences again (platform schedulers cap how
//! many pending notifications an app may hold, and a two-week window stays
//! well inside every cap).

use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use jiff::civil::{Date, Time, Weekday};
use myos_core::code::Code as _;
use myos_core::cycle::Outlook;
use myos_core::profile::Preferences;
use myos_core::reminder::{NotificationKind, Reminder, ReminderKind, Schedule};
use myos_core::session::SessionId;
use myos_core::volume::DaySpan;
use myos_core::wellbeing::CheckInSource;
use myos_store::{LiveSession, ReminderId};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::platform::{Notification, NotificationPermission, Topic};
use crate::state::{Empty, Screen};

/// Days of occurrences scheduled ahead.
const HORIZON_DAYS: i64 = 14;
/// Prefix of every reminder notification id.
const PREFIX: &str = "reminder:";
/// Prefix of the weekly notifications' ids.
const WEEKLY: &str = "weekly:";
/// Prefix of the ids asking how a finished session felt.
const FEELING: &str = "feeling:";
/// How long after a session ends an unanswered "how did it feel" asks.
const FEELING_DELAY: jiff::SignedDuration = jiff::SignedDuration::from_hours(1);
/// Local hours without that question: a session that ends late asks the
/// morning after, at [`FEELING_MORNING`].
const NIGHT_FROM: i8 = 22;
const NIGHT_UNTIL: i8 = 8;
const FEELING_MORNING: Time = Time::constant(9, 0, 0, 0);
/// When the morning check-in reminds, until the user picks another time.
pub const MORNING_CHECK_IN: Time = Time::constant(8, 0, 0, 0);
/// Device setting: the offer to be reminded of the check-in was declined.
const OFFER_KEY: &str = "check-in-offer";
/// One reschedule at a time: two interleaved would leave the notifications
/// of the older read behind.
static SCHEDULING: Mutex<()> = Mutex::new(());
/// Hour the week's suggestions are announced, on the first day of the
/// user's week: the first morning after the analysed week ended (A3's
/// "Lunes a la mañana" for weeks from Monday).
pub const SUGGESTIONS_HOUR: i8 = 8;
/// Hour the week's summary is announced, on the last day of the user's
/// week (A3's "Domingo 20:00" for weeks from Monday).
pub const SUMMARY_HOUR: i8 = 20;

/// Cancel every notification the app schedules (the data they name is
/// being erased).
pub(crate) fn cancel_all(notifier: &dyn crate::platform::Notifier) -> Result<(), AppError> {
    notifier.cancel_prefixed(PREFIX)?;
    notifier.cancel_prefixed(WEEKLY)?;
    notifier.cancel_prefixed(FEELING)?;
    Ok(())
}

/// When a session that ended at `ended` asks how it felt, on a clock
/// `offset_min` minutes from UTC.
fn feeling_at(ended: Timestamp, offset_min: i16) -> Option<Timestamp> {
    let offset =
        jiff::tz::Offset::from_seconds(i32::from(offset_min) * 60).unwrap_or(jiff::tz::Offset::UTC);
    let at = ended.checked_add(FEELING_DELAY).ok()?;
    let local = offset.to_datetime(at);
    let morning = if local.hour() >= NIGHT_FROM {
        local.date().tomorrow().ok()?
    } else if local.hour() < NIGHT_UNTIL {
        local.date()
    } else {
        return Some(at);
    };
    offset
        .to_timestamp(morning.to_datetime(FEELING_MORNING))
        .ok()
}

/// When the weekly notices go out for weeks starting on `start`: the
/// suggestions the first morning of the week, the summary the last
/// evening.
#[must_use]
pub fn weekly_notices(start: jiff::civil::Weekday) -> [(jiff::civil::Weekday, i8); 2] {
    [(start, SUGGESTIONS_HOUR), (start.previous(), SUMMARY_HOUR)]
}
/// How long after a session started gym mode keeps everything but the rest
/// timer quiet (a session ends earlier as a rule; ending it schedules what
/// is left again at once).
pub const GYM_QUIET_HOURS: i64 = 3;

/// The reminders screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemindersView {
    /// Reminders.
    pub reminders: Vec<(ReminderId, Reminder)>,
    /// Whether the app may notify (ask when not determined).
    pub permission: NotificationPermission,
}

/// Reminder use cases.
#[derive(Debug)]
pub struct Reminders<B> {
    core: Arc<Core<B>>,
}

/// Instants `schedule` fires between `today` and the horizon, on a clock
/// `offset_min` minutes from UTC, after `now`. `period` is the earliest day
/// the next period is expected, for reminders relative to it.
pub(crate) fn occurrences(
    schedule: &Schedule,
    today: Date,
    offset_min: i16,
    now: Timestamp,
    period: Option<Date>,
) -> Vec<Timestamp> {
    let offset =
        jiff::tz::Offset::from_seconds(i32::from(offset_min) * 60).unwrap_or(jiff::tz::Offset::UTC);
    let at = |day: Date, time: Time| offset.to_timestamp(day.to_datetime(time)).ok();
    let days = (0..=HORIZON_DAYS).filter_map(|n| today.checked_add(jiff::Span::new().days(n)).ok());
    let mut found: Vec<Timestamp> = match schedule {
        Schedule::Daily(time) => days.filter_map(|day| at(day, *time)).collect(),
        Schedule::Weekly {
            days: weekdays,
            at: time,
        } => days
            .filter(|day| weekdays.contains(&day.weekday()))
            .filter_map(|day| at(day, *time))
            .collect(),
        Schedule::BeforePeriod {
            days: before,
            at: time,
        } => period
            .and_then(|start| {
                start
                    .checked_sub(jiff::Span::new().days(i64::from(*before)))
                    .ok()
            })
            .and_then(|day| at(day, *time))
            .into_iter()
            .collect(),
    };
    found.retain(|instant| *instant > now);
    found
}

impl<B: Backend> Reminders<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Reminders and the notification permission.
    #[must_use]
    pub fn view(&self) -> Screen<RemindersView> {
        let permission = self.core.platform.notifier.permission();
        let result = self.core.db.read("read reminders", |store| {
            Ok(RemindersView {
                reminders: store.reminders()?,
                permission,
            })
        });
        Screen::from_result_or_empty(result, |view: &RemindersView| {
            view.reminders.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Whether the app may notify now.
    #[must_use]
    pub fn permission(&self) -> NotificationPermission {
        self.core.platform.notifier.permission()
    }

    /// Ask for permission to notify.
    pub fn request_permission(&self) -> Result<NotificationPermission, AppError> {
        let permission = self.core.platform.notifier.request_permission();
        if permission == NotificationPermission::Granted {
            self.reschedule()?;
        }
        Ok(permission)
    }

    /// Whether to offer the morning check-in reminder: this device can
    /// notify, the user has no check-in reminder (not even a paused one)
    /// and did not decline.
    pub fn offers_check_in(&self) -> Result<bool, AppError> {
        if self.core.platform.settings.get(OFFER_KEY)?.is_some()
            || self.permission() == NotificationPermission::Unsupported
        {
            return Ok(false);
        }
        Ok(self.check_in_reminder()?.is_none())
    }

    /// Whether the check-in reminder is on and can be shown.
    pub fn reminds_check_in(&self) -> Result<bool, AppError> {
        Ok(self.permission() == NotificationPermission::Granted
            && self
                .check_in_reminder()?
                .is_some_and(|(_, reminder)| reminder.enabled))
    }

    /// Do not offer the morning check-in reminder again on this device.
    pub fn decline_check_in(&self) -> Result<(), AppError> {
        self.core.platform.settings.set(OFFER_KEY, "declined")?;
        self.core.db.touched();
        Ok(())
    }

    /// Remind of the check-in every morning ([`MORNING_CHECK_IN`]), asking
    /// for the permission first. Without it nothing is added. A check-in
    /// reminder the user already has keeps its time and is turned on.
    pub fn remind_check_in(&self) -> Result<NotificationPermission, AppError> {
        let permission = self.core.platform.notifier.request_permission();
        if permission != NotificationPermission::Granted {
            return Ok(permission);
        }
        match self.check_in_reminder()? {
            Some((id, reminder)) => self.update(
                id,
                &Reminder {
                    enabled: true,
                    ..reminder
                },
            )?,
            None => {
                self.add(&Reminder {
                    kind: ReminderKind::CheckIn,
                    schedule: Schedule::Daily(MORNING_CHECK_IN),
                    enabled: true,
                })?;
            }
        }
        Ok(permission)
    }

    fn check_in_reminder(&self) -> Result<Option<(ReminderId, Reminder)>, AppError> {
        Ok(self
            .core
            .db
            .read("read reminders", myos_store::Store::reminders)?
            .into_iter()
            .find(|(_, reminder)| reminder.kind == ReminderKind::CheckIn))
    }

    /// Today's check-in was answered or cleared: its reminder of today goes
    /// or comes back. A failure leaves the previous schedule.
    pub(crate) fn check_in_changed(&self) {
        let result = self.check_in_reminder().and_then(|reminder| {
            if reminder.is_some_and(|(_, reminder)| reminder.enabled) {
                self.reschedule()
            } else {
                Ok(())
            }
        });
        if let Err(err) = result {
            log::warn!("check-in reminder not rescheduled: {err}");
        }
    }

    /// How `session` felt was answered (`true`) or cleared: its question
    /// goes, shown or not, or comes back. A failure is only logged.
    pub(crate) fn feeling_changed(&self, session: SessionId, answered: bool) {
        let result = if answered {
            self.core
                .platform
                .notifier
                .cancel(&feeling_id(session))
                .map_err(AppError::from)
        } else {
            self.reschedule()
        };
        if let Err(err) = result {
            log::warn!("the session's question was not updated: {err}");
        }
    }

    /// Add a reminder.
    pub fn add(&self, reminder: &Reminder) -> Result<ReminderId, AppError> {
        let id = self
            .core
            .db
            .write("add reminder", |store| store.add_reminder(reminder))?;
        self.reschedule()?;
        Ok(id)
    }

    /// Change a reminder.
    pub fn update(&self, id: ReminderId, reminder: &Reminder) -> Result<(), AppError> {
        self.core
            .db
            .write("edit reminder", |store| store.update_reminder(id, reminder))?;
        self.reschedule()
    }

    /// Delete a reminder.
    pub fn delete(&self, id: ReminderId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete reminder", |store| store.delete_reminder(id))?;
        self.reschedule()
    }

    /// Schedule the next two weeks again (when the app comes to the
    /// foreground, after every change, and when a session starts or ends):
    /// the reminders that are on, the question about a finished session,
    /// and the weekly suggestions and summary the preferences allow. A
    /// check-in already answered today is not asked for again today. In gym
    /// mode nothing fires in the first [`GYM_QUIET_HOURS`] of a session
    /// being logged (the rest timer is its own notification).
    pub fn reschedule(&self) -> Result<(), AppError> {
        let _one_at_a_time = SCHEDULING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let notifier = &self.core.platform.notifier;
        cancel_all(notifier.as_ref())?;
        if notifier.permission() != NotificationPermission::Granted {
            return Ok(());
        }
        let clock = self.core.clock();
        let (today, now, offset) = (clock.today(), clock.now(), clock.offset_min());
        let ask_feeling = crate::settings::Settings::new(Arc::clone(&self.core))
            .toggle(crate::settings::DeviceToggle::FeelingReminder)?;
        let Due {
            reminders,
            period,
            preferences,
            live,
            week_start,
            answered,
            unanswered,
        } = self.core.db.read("read reminders", |store| {
            Due::read(store, today, now, ask_feeling)
        })?;
        // Gym mode: quiet until this instant.
        let quiet_until = live.filter(|_| preferences.gym_mode).and_then(|live| {
            live.started_at
                .checked_add(jiff::SignedDuration::from_hours(GYM_QUIET_HOURS))
                .ok()
        });
        let audible = |at: &Timestamp| quiet_until.is_none_or(|until| *at >= until);
        let is_today = |at: &Timestamp| {
            jiff::tz::Offset::from_seconds(i32::from(offset) * 60)
                .unwrap_or(jiff::tz::Offset::UTC)
                .to_datetime(*at)
                .date()
                == today
        };
        let allowed = |kind| preferences.notifications.contains(kind);
        if allowed(NotificationKind::Reminders) {
            for (id, reminder) in reminders.iter().filter(|(_, reminder)| reminder.enabled) {
                for at in occurrences(&reminder.schedule, today, offset, now, period)
                    .into_iter()
                    .filter(audible)
                    .filter(|at| {
                        !(answered && reminder.kind == ReminderKind::CheckIn && is_today(at))
                    })
                {
                    notifier.schedule(&Notification {
                        id: format!("{PREFIX}{}:{}", id.uuid(), at.as_second()),
                        topic: Topic::Reminder(reminder.kind),
                        at,
                    })?;
                }
            }
            for (session, day, ended) in unanswered {
                if let Some(at) = feeling_at(ended, offset).filter(|at| *at > now && audible(at)) {
                    notifier.schedule(&Notification {
                        id: feeling_id(session),
                        topic: Topic::SessionFeeling { session, day },
                        at,
                    })?;
                }
            }
        }
        for (kind, topic, schedule) in weekly_schedules(week_start) {
            if !allowed(kind) {
                continue;
            }
            for at in occurrences(&schedule, today, offset, now, period)
                .into_iter()
                .filter(audible)
            {
                notifier.schedule(&Notification {
                    id: format!("{WEEKLY}{}:{}", kind.code(), at.as_second()),
                    topic,
                    at,
                })?;
            }
        }
        Ok(())
    }
}

/// What the notifications of the next two weeks depend on.
struct Due {
    reminders: Vec<(ReminderId, Reminder)>,
    /// First day of the forecast period, while the cycle is tracked.
    period: Option<Date>,
    preferences: Preferences,
    live: Option<LiveSession>,
    week_start: Weekday,
    /// Today's check-in was answered by the user.
    answered: bool,
    /// See [`unanswered_sessions`].
    unanswered: Vec<(SessionId, Date, Timestamp)>,
}

impl Due {
    fn read(
        store: &myos_store::Store,
        today: Date,
        now: Timestamp,
        ask_feeling: bool,
    ) -> Result<Self, myos_store::Error> {
        let live_since = now
            .checked_sub(jiff::SignedDuration::from_hours(12))
            .unwrap_or(now);
        let period = if store.cycle_unavailable()?.is_none() {
            match store.cycle_outlook(today)? {
                Outlook::Forecast(forecast) => Some(forecast.next_from),
                Outlook::None(_) => None,
            }
        } else {
            None
        };
        Ok(Self {
            reminders: store.reminders()?,
            period,
            preferences: store.preferences()?,
            live: store.live_session(live_since)?,
            week_start: store.week_start()?,
            answered: store.check_in(today)?.is_some_and(|check_in| {
                !check_in.is_empty() && check_in.source == CheckInSource::Manual
            }),
            unanswered: if ask_feeling {
                unanswered_sessions(store, today)?
            } else {
                Vec::new()
            },
        })
    }
}

/// The weekly suggestions and summary, with when each fires.
fn weekly_schedules(week_start: Weekday) -> [(NotificationKind, Topic, Schedule); 2] {
    let [suggestions, summary] = weekly_notices(week_start).map(|(day, hour)| Schedule::Weekly {
        days: vec![day],
        at: Time::constant(hour, 0, 0, 0),
    });
    [
        (
            NotificationKind::Suggestions,
            Topic::WeeklySuggestions,
            suggestions,
        ),
        (
            NotificationKind::WeeklySummary,
            Topic::WeeklySummary,
            summary,
        ),
    ]
}

fn feeling_id(session: SessionId) -> String {
    format!("{FEELING}{}", session.uuid())
}

/// Sessions of today and yesterday that ended with sets logged and no
/// answer to how they felt: id, training day, end.
fn unanswered_sessions(
    store: &myos_store::Store,
    today: Date,
) -> Result<Vec<(SessionId, Date, Timestamp)>, myos_store::Error> {
    let span = DaySpan::new(today.yesterday().unwrap_or(today), today)
        .ok_or(myos_store::Error::OutOfRange("span"))?;
    let read = store.sessions_in(span)?;
    let mut found = Vec::new();
    for session in &read.sessions {
        if session.sets.is_empty() || read.feelings.contains_key(&session.id) {
            continue;
        }
        if let Some(ended) = store.session_times(session.id)?.ended_at {
            found.push((session.id, session.day, ended));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_asks_an_hour_later_and_never_at_night() {
        let at = |text: &str| text.parse::<Timestamp>().expect("instant");
        // UTC-3.
        let asks = |ended: &str| feeling_at(at(ended), -180).expect("in range").to_string();
        assert_eq!(asks("2027-03-01T22:00:00Z"), "2027-03-01T23:00:00Z");
        // Ends 21:30: 9:00 the next morning.
        assert_eq!(asks("2027-03-02T00:30:00Z"), "2027-03-02T12:00:00Z");
        // Ends 0:10: 9:00 the same day.
        assert_eq!(asks("2027-03-02T03:10:00Z"), "2027-03-02T12:00:00Z");
    }
    use jiff::civil::{Weekday, date, time};

    #[test]
    fn occurrences_cover_two_weeks_on_the_user_clock() {
        let today = date(2027, 3, 1);
        let now: Timestamp = "2027-03-01T12:00:00Z".parse().expect("instant");
        let daily = occurrences(&Schedule::Daily(time(8, 0, 0, 0)), today, 60, now, None);
        // 8:00 today already passed (07:00 UTC < 12:00 UTC).
        assert_eq!(daily.len(), 14);
        assert_eq!(daily[0].to_string(), "2027-03-02T07:00:00Z");
        let weekly = occurrences(
            &Schedule::Weekly {
                days: vec![Weekday::Monday],
                at: time(18, 30, 0, 0),
            },
            today,
            0,
            now,
            None,
        );
        assert_eq!(weekly.len(), 3, "1, 8 and 15 March");
        let period = occurrences(
            &Schedule::BeforePeriod {
                days: 2,
                at: time(9, 0, 0, 0),
            },
            today,
            0,
            now,
            Some(date(2027, 3, 10)),
        );
        assert_eq!(period.len(), 1);
        assert_eq!(period[0].to_string(), "2027-03-08T09:00:00Z");
    }
}
