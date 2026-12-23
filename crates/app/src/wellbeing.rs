//! The daily check-in and cycle tracking (women's profiles that turned it
//! on): periods, day logs, the outlook, and the day status shared with a
//! professional who holds a cycle grant.

use std::sync::Arc;

use jiff::civil::Date;
use myos_core::cycle::{
    CycleContext, CycleDayLog, CycleSettings, DayInCycle, FertileOutlook, Outlook, Period,
};
use myos_core::volume::DaySpan;
use myos_core::wellbeing::{DailyCheckIn, DayAvailability};
use myos_store::CycleUnavailable;

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// Days of cycle status published ahead for professionals.
const STATUS_DAYS: u16 = 7;

/// The check-in screen of a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckInView {
    /// The day.
    pub day: Date,
    /// What was entered, if anything.
    pub check_in: Option<DailyCheckIn>,
    /// Training availability derived from it (and the cycle).
    pub availability: Option<DayAvailability>,
}

/// The cycle screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleView {
    /// Settings (tracking, training adjustments, notes).
    pub settings: CycleSettings,
    /// Where today falls.
    pub today: DayInCycle,
    /// Next period forecast and its spread.
    pub outlook: Outlook,
    /// Estimated ovulation day and fertile window, or why there is none.
    /// The UI shows it as an estimate with its explanation
    /// (`FertileWindow::explanation`), never as a contraception method.
    pub fertile: FertileOutlook,
    /// Recorded periods, newest first.
    pub periods: Vec<Period>,
    /// Day logs of the last [`CYCLE_LOG_DAYS`] days.
    pub days: Vec<CycleDayLog>,
    /// Contraception, regularity and life stage in force today.
    pub context: Option<CycleContext>,
}

/// Days of day logs the cycle screen reads (the calendar's months).
pub const CYCLE_LOG_DAYS: i64 = 120;

/// Check-in and cycle use cases.
#[derive(Debug)]
pub struct Wellbeing<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Wellbeing<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// The check-in of `day`.
    #[must_use]
    pub fn check_in(&self, day: Date) -> Screen<CheckInView> {
        Screen::from_result(self.core.db.read("read check-in", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            Ok(CheckInView {
                day,
                check_in: store.check_in(day)?,
                availability: store.availability(span)?.into_iter().next(),
            })
        }))
    }

    /// Check-ins of the last `days` days before today (today excluded),
    /// newest first, each with its availability; [`Empty::NothingYet`]
    /// when there are none.
    #[must_use]
    pub fn check_in_history(&self, days: u16) -> Screen<Vec<CheckInView>> {
        let today = self.core.clock().today();
        let result = self.core.db.read("read check-ins", |store| {
            let (Some(last), Some(first)) = (
                today.yesterday().ok(),
                today
                    .checked_sub(jiff::Span::new().days(i64::from(days)))
                    .ok(),
            ) else {
                return Ok(Vec::new());
            };
            let Some(span) = DaySpan::new(first, last) else {
                return Ok(Vec::new());
            };
            let availability = store.availability(span)?;
            let mut views: Vec<CheckInView> = store
                .check_ins(span)?
                .rows
                .into_iter()
                .map(|check_in| CheckInView {
                    day: check_in.day,
                    availability: availability
                        .iter()
                        .find(|day| day.day == check_in.day)
                        .cloned(),
                    check_in: Some(check_in),
                })
                .collect();
            views.sort_by_key(|view| std::cmp::Reverse(view.day));
            Ok(views)
        });
        Screen::from_result_or_empty(result, |views: &Vec<CheckInView>| {
            views.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Save the check-in of its day.
    pub fn save_check_in(&self, check_in: &DailyCheckIn) -> Result<(), AppError> {
        self.core
            .db
            .write("save check-in", |store| store.set_check_in(check_in))?;
        self.publish_status();
        self.reminder_follows(check_in.day);
        Ok(())
    }

    /// The reminder of today's check-in follows whether it is answered.
    fn reminder_follows(&self, day: Date) {
        if day == self.core.clock().today() {
            crate::reminders::Reminders::new(Arc::clone(&self.core)).check_in_changed();
        }
    }

    /// Delete the check-in of `day`.
    pub fn delete_check_in(&self, day: Date) -> Result<(), AppError> {
        self.core
            .db
            .write("delete check-in", |store| store.delete_check_in(day))?;
        self.reminder_follows(day);
        Ok(())
    }

    /// The cycle screen; [`Empty::NotEnabled`] when the profile does not
    /// track it.
    #[must_use]
    pub fn cycle(&self) -> Screen<CycleView> {
        let today = self.core.clock().today();
        let result = self.core.db.read("read cycle", |store| {
            if store.cycle_unavailable()?.is_some() {
                return Ok(None);
            }
            let first = today
                .checked_sub(jiff::Span::new().days(CYCLE_LOG_DAYS))
                .unwrap_or(today);
            let span = DaySpan::new(first, today).ok_or(myos_store::Error::OutOfRange("span"))?;
            let mut periods = store.periods()?.rows;
            periods.sort_by_key(|period| std::cmp::Reverse(period.start));
            let outlook = store.cycle_outlook(today)?;
            Ok(Some(CycleView {
                settings: store.cycle_settings()?,
                today: store.day_in_cycle(today, today)?,
                fertile: outlook.fertile(),
                outlook,
                periods,
                days: store.cycle_days(span)?.rows,
                context: myos_core::cycle::context_on(&store.cycle_contexts()?.rows, today)
                    .copied(),
            }))
        });
        match result {
            Ok(Some(view)) => Screen::Ready(view),
            Ok(None) => Screen::Empty(Empty::NotEnabled),
            Err(error) => Screen::Failed(error.user_error()),
        }
    }

    /// The cycle settings, whether tracking is on or not (the settings
    /// screen reads them to turn it on).
    pub fn cycle_settings(&self) -> Result<CycleSettings, AppError> {
        self.core
            .db
            .read("read cycle settings", myos_store::Store::cycle_settings)
    }

    /// Why cycle tracking is unavailable, if it is.
    pub fn cycle_unavailable(&self) -> Result<Option<CycleUnavailable>, AppError> {
        self.core.db.read(
            "read cycle availability",
            myos_store::Store::cycle_unavailable,
        )
    }

    /// Change the cycle settings (turning tracking off withdraws the status
    /// shared with professionals).
    pub fn set_cycle_settings(&self, settings: &CycleSettings) -> Result<(), AppError> {
        self.core.db.write("save cycle settings", |store| {
            store.set_cycle_settings(settings)
        })?;
        self.publish_status();
        Ok(())
    }

    /// Record contraception, regularity, life stage.
    pub fn set_cycle_context(&self, context: &CycleContext) -> Result<(), AppError> {
        self.core.db.write("save cycle context", |store| {
            store.set_cycle_context(context)
        })
    }

    /// Record a period.
    pub fn record_period(&self, period: &Period) -> Result<(), AppError> {
        self.core
            .db
            .write("record period", |store| store.record_period(period))?;
        self.publish_status();
        Ok(())
    }

    /// Delete the period starting on `start`.
    pub fn delete_period(&self, start: Date) -> Result<(), AppError> {
        self.core
            .db
            .write("delete period", |store| store.delete_period(start))?;
        self.publish_status();
        Ok(())
    }

    /// Move the period that started on `start` to `period` (another start
    /// day replaces it), in one write.
    pub fn change_period(&self, start: Date, period: &Period) -> Result<(), AppError> {
        self.core.db.write("change period", |store| {
            if period.start != start {
                store.delete_period(start)?;
            }
            store.record_period(period)
        })?;
        self.publish_status();
        Ok(())
    }

    /// The log of `day`, if any.
    pub fn cycle_day(&self, day: Date) -> Result<Option<CycleDayLog>, AppError> {
        self.core.db.read("read cycle day", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            Ok(store.cycle_days(span)?.rows.pop())
        })
    }

    /// Delete the log of `day`.
    pub fn delete_cycle_day(&self, day: Date) -> Result<(), AppError> {
        self.core
            .db
            .write("delete cycle day", |store| store.delete_cycle_day(day))?;
        self.publish_status();
        Ok(())
    }

    /// Save a day log (flow, pain, symptoms).
    pub fn log_day(&self, log: &CycleDayLog) -> Result<(), AppError> {
        self.core
            .db
            .write("log cycle day", |store| store.set_cycle_day(log))?;
        self.publish_status();
        Ok(())
    }

    /// Erase every cycle row (here and, through sync, everywhere).
    pub fn delete_cycle_data(&self) -> Result<u32, AppError> {
        self.core
            .db
            .write("delete cycle data", myos_store::Store::delete_cycle_data)
    }

    /// Refresh the day status a professional with a cycle grant reads
    /// (only the status, never the logs); withdrawn when tracking is off.
    fn publish_status(&self) {
        let today = self.core.clock().today();
        let result = self.core.db.write("publish cycle status", |store| {
            if store.cycle_unavailable()?.is_some() {
                store.withdraw_cycle_status()
            } else {
                store.publish_cycle_status(today, STATUS_DAYS)
            }
        });
        if let Err(error) = result {
            log::warn!("{error}");
        }
    }
}
