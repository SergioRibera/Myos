//! Local reminders and notification preferences.
//!
//! Reminders stay on the device (never synced). Their schedule is stored as
//! a small subset of the iCalendar recurrence rule (RFC 5545 `RRULE`), so
//! the platform scheduler or a later calendar export can read it as is:
//! `FREQ=DAILY` or `FREQ=WEEKLY;BYDAY=MO,WE`, with `BYHOUR` and
//! `BYMINUTE`. Reminders relative to the expected period are a custom
//! `X-MYOS-BEFORE-PERIOD=<days>` part (`X-` names are RFC 5545's extension
//! space).

use jiff::civil::{Time, Weekday};

use crate::code::CodeSet;

/// What a reminder is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReminderKind {
    /// Time to train.
    Workout,
    /// Fill in the daily check-in.
    CheckIn,
    /// Log meals.
    Meals,
    /// Weigh in.
    WeighIn,
    /// The period is expected soon (neutral text on the lock screen).
    PeriodSoon,
}

crate::codes!(ReminderKind {
    Workout = 1,
    CheckIn = 2,
    Meals = 3,
    WeighIn = 4,
    PeriodSoon = 5,
});

/// When a reminder fires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schedule {
    /// Every day at a time.
    Daily(Time),
    /// On some weekdays at a time.
    Weekly {
        /// Days, Monday first, no duplicates.
        days: Vec<Weekday>,
        /// Time of day.
        at: Time,
    },
    /// A number of days before the expected period starts, at a time.
    BeforePeriod {
        /// Days before (0 ..= 14).
        days: u8,
        /// Time of day.
        at: Time,
    },
}

/// A reminder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    /// What for.
    pub kind: ReminderKind,
    /// When.
    pub schedule: Schedule,
    /// Whether it fires.
    pub enabled: bool,
}

/// Why a schedule is refused or unreadable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScheduleError {
    /// No weekday, or more than 14 days before the period.
    Empty,
    /// The rule is not one this build writes.
    Unsupported,
}

impl std::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "the schedule never fires",
            Self::Unsupported => "the recurrence rule is not supported",
        })
    }
}

impl std::error::Error for ScheduleError {}

const DAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "MO"),
    (Weekday::Tuesday, "TU"),
    (Weekday::Wednesday, "WE"),
    (Weekday::Thursday, "TH"),
    (Weekday::Friday, "FR"),
    (Weekday::Saturday, "SA"),
    (Weekday::Sunday, "SU"),
];

impl Schedule {
    /// The rule text (`RRULE` value).
    pub fn to_rule(&self) -> Result<String, ScheduleError> {
        let time = |at: &Time| format!("BYHOUR={};BYMINUTE={}", at.hour(), at.minute());
        match self {
            Self::Daily(at) => Ok(format!("FREQ=DAILY;{}", time(at))),
            Self::Weekly { days, at } => {
                if days.is_empty() {
                    return Err(ScheduleError::Empty);
                }
                let names: Vec<&str> = DAYS
                    .iter()
                    .filter(|(day, _)| days.contains(day))
                    .map(|(_, name)| *name)
                    .collect();
                Ok(format!(
                    "FREQ=WEEKLY;BYDAY={};{}",
                    names.join(","),
                    time(at)
                ))
            }
            Self::BeforePeriod { days, at } => {
                if *days > 14 {
                    return Err(ScheduleError::Empty);
                }
                Ok(format!("X-MYOS-BEFORE-PERIOD={days};{}", time(at)))
            }
        }
    }

    /// Parse a rule this build writes.
    pub fn from_rule(rule: &str) -> Result<Self, ScheduleError> {
        let mut freq = None;
        let mut days = Vec::new();
        let mut hour = None;
        let mut minute = None;
        let mut before = None;
        for part in rule.split(';') {
            let (key, value) = part.split_once('=').ok_or(ScheduleError::Unsupported)?;
            match key {
                "FREQ" => freq = Some(value),
                "BYDAY" => {
                    for name in value.split(',') {
                        let day = DAYS
                            .iter()
                            .find(|(_, short)| *short == name)
                            .ok_or(ScheduleError::Unsupported)?
                            .0;
                        if !days.contains(&day) {
                            days.push(day);
                        }
                    }
                }
                "BYHOUR" => hour = value.parse::<i8>().ok(),
                "BYMINUTE" => minute = value.parse::<i8>().ok(),
                "X-MYOS-BEFORE-PERIOD" => before = value.parse::<u8>().ok(),
                _ => return Err(ScheduleError::Unsupported),
            }
        }
        let at = Time::new(
            hour.ok_or(ScheduleError::Unsupported)?,
            minute.ok_or(ScheduleError::Unsupported)?,
            0,
            0,
        )
        .map_err(|_| ScheduleError::Unsupported)?;
        match (freq, before) {
            (Some("DAILY"), None) if days.is_empty() => Ok(Self::Daily(at)),
            (Some("WEEKLY"), None) if !days.is_empty() => Ok(Self::Weekly { days, at }),
            (None, Some(days)) if days <= 14 => Ok(Self::BeforePeriod { days, at }),
            _ => Err(ScheduleError::Unsupported),
        }
    }
}

/// A kind of notification the user can turn off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    /// Reminders the user set.
    Reminders,
    /// Weekly findings that may notify (deficits, imbalances).
    Suggestions,
    /// Sync errors that need attention.
    SyncProblems,
    /// Messages and plans from professionals.
    Professionals,
    /// New personal records.
    Records,
    /// The week's summary, Sunday evening.
    WeeklySummary,
    /// New alerts on a client's card (professionals).
    ClientAlerts,
}

crate::codes!(NotificationKind {
    Reminders = 1,
    Suggestions = 2,
    SyncProblems = 3,
    Professionals = 4,
    Records = 5,
    WeeklySummary = 6,
    ClientAlerts = 7,
});

/// Notifications the user allows.
pub type NotificationSet = CodeSet<NotificationKind>;

/// Every notification kind this build knows (the default).
#[must_use]
pub fn all_notifications() -> NotificationSet {
    [
        NotificationKind::Reminders,
        NotificationKind::Suggestions,
        NotificationKind::SyncProblems,
        NotificationKind::Professionals,
        NotificationKind::Records,
        NotificationKind::WeeklySummary,
        NotificationKind::ClientAlerts,
    ]
    .into_iter()
    .collect()
}
