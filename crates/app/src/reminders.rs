//! Reminders: train, check in, log meals, weigh in, period soon.
//!
//! They stay
//! on the device; the shell's notifier fires them. Every change schedules
//! the next two weeks of occurrences again (platform schedulers cap how
//! many pending notifications an app may hold, and a two-week window stays
//! well inside every cap).

use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use myos_core::code::Code as _;
use myos_core::cycle::Outlook;
use myos_core::reminder::{NotificationKind, Reminder, Schedule};
use myos_store::ReminderId;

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
    Ok(())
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

    /// Schedule the next two weeks again (on start, daily, after a period
    /// is logged, after every change, and when a session starts or ends):
    /// the reminders that are on, and the weekly suggestions and summary
    /// the preferences allow. In gym mode nothing fires in the first
    /// [`GYM_QUIET_HOURS`] of a session being logged (the rest timer is
    /// its own notification).
    pub fn reschedule(&self) -> Result<(), AppError> {
        let notifier = &self.core.platform.notifier;
        notifier.cancel_prefixed(PREFIX)?;
        notifier.cancel_prefixed(WEEKLY)?;
        if notifier.permission() != NotificationPermission::Granted {
            return Ok(());
        }
        let clock = self.core.clock();
        let (today, now, offset) = (clock.today(), clock.now(), clock.offset_min());
        let live_since = now
            .checked_sub(jiff::SignedDuration::from_hours(12))
            .unwrap_or(now);
        let (reminders, period, preferences, live, week_start) =
            self.core.db.read("read reminders", |store| {
                let period = if store.cycle_unavailable()?.is_none() {
                    match store.cycle_outlook(today)? {
                        Outlook::Forecast(forecast) => Some(forecast.next_from),
                        Outlook::None(_) => None,
                    }
                } else {
                    None
                };
                Ok((
                    store.reminders()?,
                    period,
                    store.preferences()?,
                    store.live_session(live_since)?,
                    store.week_start()?,
                ))
            })?;
        // Gym mode: quiet until this instant.
        let quiet_until = live.filter(|_| preferences.gym_mode).and_then(|live| {
            live.started_at
                .checked_add(jiff::SignedDuration::from_hours(GYM_QUIET_HOURS))
                .ok()
        });
        let audible = |at: &Timestamp| quiet_until.is_none_or(|until| *at >= until);
        let allowed = |kind| preferences.notifications.contains(kind);
        if allowed(NotificationKind::Reminders) {
            for (id, reminder) in reminders.iter().filter(|(_, reminder)| reminder.enabled) {
                for at in occurrences(&reminder.schedule, today, offset, now, period)
                    .into_iter()
                    .filter(audible)
                {
                    notifier.schedule(&Notification {
                        id: format!("{PREFIX}{}:{}", id.uuid(), at.as_second()),
                        topic: Topic::Reminder(reminder.kind),
                        at,
                    })?;
                }
            }
        }
        let [suggestions_at, summary_at] = weekly_notices(week_start);
        for (kind, topic, (weekday, hour)) in [
            (
                NotificationKind::Suggestions,
                Topic::WeeklySuggestions,
                suggestions_at,
            ),
            (
                NotificationKind::WeeklySummary,
                Topic::WeeklySummary,
                summary_at,
            ),
        ] {
            if !allowed(kind) {
                continue;
            }
            let schedule = Schedule::Weekly {
                days: vec![weekday],
                at: Time::constant(hour, 0, 0, 0),
            };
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

#[cfg(test)]
mod tests {
    use super::*;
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
