//! D3's "Plan vs. realizado": the client's followed routine's weekday plan
//! against the sets logged for it, four of the client's weeks by weekday.
//!
//! The routine followed is the one the client trained last. A day the
//! routine plans is done when its working sets reach the planned ones,
//! partial when some were logged, missed when it passed with none, still to
//! come otherwise; a day it does not plan but was trained counts as done.
//! A routine followed in order (no weekdays) plans no day, so only the
//! days trained show.

use jiff::civil::{Date, Weekday};
use myos_core::routine::RoutineContent;
use myos_core::volume::DaySpan;
use myos_store::Store;

/// Weeks shown.
pub const GRID_WEEKS: i64 = 4;

/// One day of the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayMark {
    /// Not planned, not trained.
    Rest,
    /// Trained: every planned set, or a day the routine does not plan.
    Done,
    /// Planned, some sets logged.
    Partial,
    /// Planned, passed with no set.
    Missed,
    /// Planned, today or later, nothing logged yet.
    Planned,
}

/// The grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanGrid {
    /// The routine followed, by name; `None` when no session followed one.
    pub routine: Option<String>,
    /// The routine plans weekdays (otherwise only trained days show).
    pub plans_weekdays: bool,
    /// Weeks, oldest first; each from [`PlanGrid::week_start`] on.
    pub weeks: Vec<[DayMark; 7]>,
    /// The day the client's weeks start on (the columns' first day).
    pub week_start: jiff::civil::Weekday,
    /// Sets done over sets planned on the planned days that passed, basis
    /// points; `None` before any planned day passed.
    pub done_bp: Option<u32>,
}

/// One planned or trained day with its sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedDay {
    /// The day.
    pub day: Date,
    /// Working sets the routine plans that weekday (0: not planned).
    pub planned: u16,
    /// Working sets logged for the routine that day.
    pub done: u16,
    /// What the grid shows.
    pub mark: DayMark,
}

/// Sets the routine plans on `weekday`.
fn planned_sets(content: &RoutineContent, weekday: Weekday) -> u16 {
    content.day_on(weekday).map_or(0, |day| {
        day.blocks
            .iter()
            .flat_map(|block| &block.items)
            .map(|item| item.sets)
            .fold(0_u16, u16::saturating_add)
    })
}

/// Every day of `span` against `content`'s plan, with the sets logged for
/// `routine`; `today` decides what passed.
pub fn plan_days(
    store: &Store,
    routine: myos_core::routine::RoutineId,
    content: &RoutineContent,
    span: DaySpan,
    today: Date,
) -> Result<Vec<PlannedDay>, myos_store::Error> {
    let done = store.routine_sets_by_day(routine, span)?;
    Ok(span
        .days()
        .map(|day| {
            let planned = planned_sets(content, day.weekday());
            let logged = done.get(&day).copied().unwrap_or(0);
            let mark = match (planned, logged) {
                (0, 0) => DayMark::Rest,
                (0, _) => DayMark::Done,
                (planned, logged) if logged >= planned => DayMark::Done,
                (_, 1..) => DayMark::Partial,
                (_, 0) if day < today => DayMark::Missed,
                (_, 0) => DayMark::Planned,
            };
            PlannedDay {
                day,
                planned,
                done: logged,
                mark,
            }
        })
        .collect())
}

/// Sets done over planned on the planned days before `today` (basis
/// points, each day capped at its plan).
#[must_use]
pub fn done_bp(days: &[PlannedDay], today: Date) -> Option<u32> {
    let (planned, done) = days
        .iter()
        .filter(|day| day.planned > 0 && day.day < today)
        .fold((0_u32, 0_u32), |(planned, done), day| {
            (
                planned + u32::from(day.planned),
                done + u32::from(day.done.min(day.planned)),
            )
        });
    (planned > 0).then(|| done * 10_000 / planned)
}

/// The routine the client trained last, with its current content.
pub fn followed_routine(
    store: &Store,
) -> Result<Option<myos_store::StoredRoutine>, myos_store::Error> {
    let Some(latest) = store
        .routine_activity()?
        .into_iter()
        .max_by_key(|activity| activity.last_started_at)
    else {
        return Ok(None);
    };
    match store.routine(latest.routine) {
        Ok(stored) => Ok(Some(stored)),
        Err(myos_store::Error::NotFound(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

/// The grid of the four weeks (the client's) ending with `today`'s.
pub fn plan_grid(store: &Store, today: Date) -> Result<PlanGrid, myos_store::Error> {
    let week = store.week_of(today)?;
    let first = week
        .first()
        .checked_sub(jiff::Span::new().weeks(GRID_WEEKS - 1))
        .map_err(|_| myos_store::Error::OutOfRange("grid"))?;
    let span = DaySpan::new(first, week.last()).ok_or(myos_store::Error::OutOfRange("grid"))?;
    let Some(routine) = followed_routine(store)? else {
        return Ok(PlanGrid {
            routine: None,
            plans_weekdays: false,
            weeks: Vec::new(),
            week_start: week.first().weekday(),
            done_bp: None,
        });
    };
    let days = plan_days(store, routine.id, &routine.content, span, today)?;
    let weeks = days
        .chunks(7)
        .map(|chunk| {
            let mut week = [DayMark::Rest; 7];
            for (slot, day) in week.iter_mut().zip(chunk) {
                *slot = day.mark;
            }
            week
        })
        .collect();
    Ok(PlanGrid {
        plans_weekdays: !routine.content.planned_weekdays().is_empty(),
        done_bp: done_bp(&days, today),
        routine: Some(routine.name),
        weeks,
        week_start: week.first().weekday(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(planned: u16, done: u16, mark: DayMark, offset: i8) -> PlannedDay {
        PlannedDay {
            day: jiff::civil::date(2026, 11, 2)
                .checked_add(jiff::Span::new().days(i64::from(offset)))
                .expect("day"),
            planned,
            done,
            mark,
        }
    }

    #[test]
    fn done_counts_planned_days_that_passed_capped_at_the_plan() {
        let today = jiff::civil::date(2026, 11, 5);
        let days = [
            day(10, 12, DayMark::Done, 0),
            day(10, 5, DayMark::Partial, 1),
            day(0, 6, DayMark::Done, 2),
            day(10, 0, DayMark::Planned, 3),
        ];
        assert_eq!(done_bp(&days, today), Some(7_500));
        assert_eq!(done_bp(&days[2..], today), None);
    }
}
