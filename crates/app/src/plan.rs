//! Plans and periodization.
//!
//! Phases (calibration, accumulation, deload, intensification, taper,
//! maintenance), events the plan builds toward with the phases proposed
//! for them, the calibration week and its tests, and what Hoy leads with
//! ([`TodayFocus`]).

use std::collections::HashMap;
use std::sync::Arc;

use jiff::ToSpan as _;
use jiff::civil::Date;
use myos_core::calibration::{self, Attempt, Estimate, TESTS_PER_DAY};
use myos_core::exercise::{ExerciseId, ExerciseLookup as _};
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::plan::{
    CalibrationId, CalibrationMeasure, CalibrationProtocol, CalibrationResult, Event, EventId,
    EventPriority, Multiplier, Phase, PhaseId, PhaseKind, propose_phases_with, proposed_taper_days,
    reduced_sets,
};
use myos_core::ranges::{ActivePhase, PhaseSource, phase_volume};
use myos_core::routine::{RoutineContent, RoutineDayId, RoutineId, RoutineVersionId};
use myos_core::session::SetId;
use myos_core::volume::DaySpan;
use myos_store::Store;

use crate::Core;
use crate::backend::Backend;
use crate::day_load::{Choices, DayLoadView, day_load};
use crate::error::AppError;
use crate::state::{Empty, Screen};
use crate::training::{NamedExercise, RoutineOrigin, Training};

/// The plan screen over a span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanView {
    /// Span shown.
    pub span: DaySpan,
    /// Phases overlapping it, by start.
    pub phases: Vec<(PhaseId, Phase)>,
    /// Events in it, by day.
    pub events: Vec<(EventId, Event)>,
    /// The phase in force today, if any.
    pub current: Option<PhaseId>,
    /// Rows a newer app wrote, not shown.
    pub hidden: u32,
}

/// Weeks before today the plan screen still shows.
const PAST_WEEKS: i64 = 12;
/// Weeks after today the plan screen shows.
const AHEAD_WEEKS: i64 = 104;
/// Longest trip an event may cover.
pub const MAX_TRIP_DAYS: i64 = 60;
/// Longest event name.
pub const MAX_EVENT_NAME: usize = 120;

/// Where a phase stands against today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhaseTime {
    /// Ended.
    Past,
    /// In force today.
    Current,
    /// Starts later.
    Upcoming,
}

/// A phase of the plan as the timeline shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhaseRow {
    /// The phase.
    pub id: PhaseId,
    /// Its days, kind and multipliers.
    pub phase: Phase,
    /// Volume it aims at as a share of ordinary training (`None` for
    /// maintenance, which keeps a floor).
    pub volume: Option<Multiplier>,
    /// Calendar weeks it lasts, rounded up.
    pub weeks: u32,
    /// Where it stands.
    pub time: PhaseTime,
}

/// An event as lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRow {
    /// The event.
    pub id: EventId,
    /// Its days, kind, priority and name.
    pub event: Event,
    /// Days from today to its first day (negative once it started).
    pub days_until: i32,
    /// Its last day is before today.
    pub past: bool,
}

/// The phase in force today, wherever it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentPhase {
    /// Kind.
    pub kind: PhaseKind,
    /// Where it comes from: the plan, an event close enough to taper for
    /// (or a trip), or ordinary training.
    pub source: PhaseSource,
    /// The plan phase, when it is one.
    pub id: Option<PhaseId>,
    /// Its days, when it has them.
    pub days: Option<DaySpan>,
    /// Week of the phase today, from 1.
    pub week: u32,
    /// Weeks it lasts, when it has an end.
    pub weeks: Option<u32>,
    /// Volume it aims at as a share of ordinary training (`None` for
    /// maintenance).
    pub volume: Option<Multiplier>,
}

/// Phases proposed for an event, not saved yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// The event, `None` while it is being created.
    pub event: Option<EventId>,
    /// What it is for.
    pub for_event: Event,
    /// Days of taper asked for.
    pub taper_days: i64,
    /// The phases, contiguous, the last one ending on the event (a trip:
    /// its days).
    pub phases: Vec<Phase>,
}

impl Proposal {
    /// The phase the proposal is about: the taper, or the maintenance of a
    /// trip.
    #[must_use]
    pub fn key_phase(&self) -> Option<&Phase> {
        self.phases
            .iter()
            .rev()
            .find(|phase| matches!(phase.kind, PhaseKind::Taper | PhaseKind::Maintenance))
    }
}

/// The plan screen (P1, DB6): the timeline from a few weeks back, the
/// events, today's phase and what comes next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanOverview {
    /// Today.
    pub today: Date,
    /// Phases from [`PAST_WEEKS`] back, by start.
    pub phases: Vec<PhaseRow>,
    /// Events from [`PAST_WEEKS`] back, by day.
    pub events: Vec<EventRow>,
    /// The phase in force today.
    pub current: CurrentPhase,
    /// The next plan phase to start.
    pub next: Option<PhaseRow>,
    /// The event the plan builds toward: the next high-priority one, else
    /// the next one that is trained toward.
    pub target: Option<EventRow>,
    /// Upcoming events whose taper (or trip) the plan does not cover yet,
    /// with what is proposed for them.
    pub proposals: Vec<Proposal>,
    /// Rows a newer app wrote, not shown.
    pub hidden: u32,
}

/// Why an event cannot be saved as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventProblem {
    /// No name, and none to fall back on.
    NoName,
    /// Longer than [`MAX_EVENT_NAME`].
    NameTooLong,
    /// A new event before today.
    InThePast,
    /// The last day is before the first.
    EndsBeforeStart,
    /// A trip longer than [`MAX_TRIP_DAYS`].
    TripTooLong,
}

/// What is wrong with `event` (a new one when `new`) as of `today`.
#[must_use]
pub fn event_problems(event: &Event, today: Date, new: bool) -> Vec<EventProblem> {
    let mut problems = Vec::new();
    let name = event.name.trim();
    if name.is_empty() {
        problems.push(EventProblem::NoName);
    } else if name.chars().count() > MAX_EVENT_NAME {
        problems.push(EventProblem::NameTooLong);
    }
    if new && event.on < today {
        problems.push(EventProblem::InThePast);
    }
    match event.ends_on {
        Some(end) if end < event.on => problems.push(EventProblem::EndsBeforeStart),
        Some(end) if (end - event.on).get_days() >= i32::try_from(MAX_TRIP_DAYS).unwrap_or(60) => {
            problems.push(EventProblem::TripTooLong);
        }
        Some(_) | None => {}
    }
    problems
}

/// A routine day as Hoy shows it before it starts (P5, P6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayPlan {
    /// The routine.
    pub routine: RoutineId,
    /// Its name.
    pub routine_name: String,
    /// Where it came from.
    pub origin: RoutineOrigin,
    /// The professional's name when they sent it, if known.
    pub owner_name: Option<String>,
    /// Version a started day follows.
    pub version: RoutineVersionId,
    /// The day.
    pub day: RoutineDayId,
    /// Its index (A = 0).
    pub index: usize,
    /// Its name.
    pub name: String,
    /// Its items in order.
    pub items: Vec<DayItem>,
    /// Weekdays the routine plans (any of its days).
    pub planned: myos_core::routine::Weekdays,
}

/// One exercise of a [`DayPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayItem {
    /// The exercise.
    pub exercise: NamedExercise,
    /// Its prime movers, for the thumbnail.
    pub muscles: Vec<Muscle>,
    /// Sets to do today.
    pub sets: u16,
    /// Sets the routine asks for, when today asks for fewer.
    pub full_sets: Option<u16>,
    /// Reps from and up to.
    pub reps: Option<(u16, u16)>,
}

/// A week of reduced volume (P5): a deload or a taper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReducedWeek {
    /// Deload or taper.
    pub kind: PhaseKind,
    /// Where it comes from (a plan phase, or an event close enough).
    pub source: PhaseSource,
    /// Its days, when it is a plan phase.
    pub days: Option<DaySpan>,
    /// Volume as a share of ordinary training.
    pub volume: Multiplier,
    /// The routine day that comes next, with today's sets.
    pub day: Option<DayPlan>,
}

/// A calibration test of the week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationTest {
    /// The exercise.
    pub exercise: NamedExercise,
    /// What is measured.
    pub protocol: CalibrationProtocol,
    /// Day it was done in this phase, if it was.
    pub done_on: Option<Date>,
}

/// The calibration phase in force (P3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationWeek {
    /// The phase.
    pub phase: PhaseId,
    /// Its days.
    pub days: DaySpan,
    /// Week today, from 1.
    pub week: u32,
    /// Weeks it lasts.
    pub weeks: u32,
    /// Every test of the phase, in the routine's order.
    pub tests: Vec<CalibrationTest>,
    /// Today's tests in order: the ones done today, then the next ones not
    /// done, [`TESTS_PER_DAY`] at most.
    pub today: Vec<CalibrationTest>,
}

impl CalibrationWeek {
    /// Tests done.
    #[must_use]
    pub fn done(&self) -> usize {
        self.tests
            .iter()
            .filter(|test| test.done_on.is_some())
            .count()
    }
}

/// What Hoy leads with, in this order: a calibration phase, a week of
/// reduced volume, the day of a professional's routine, the day of the
/// routine the user follows, else the ordinary screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TodayFocus {
    /// P3: the calibration phase and today's tests.
    Calibration(CalibrationWeek),
    /// P5: a deload or taper week.
    Reduced(ReducedWeek),
    /// P6: the next day of the routine a professional sent.
    Professional(DayPlan),
    /// The next day of the user's own routine being followed (P6's card
    /// without the professional).
    Own(DayPlan),
    /// M1: nothing special.
    Normal,
}

/// A test of one exercise on the calibration screen (P4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationTestView {
    /// The exercise.
    pub exercise: NamedExercise,
    /// What is measured.
    pub protocol: CalibrationProtocol,
    /// Today's attempts, in order.
    pub attempts: Vec<(SetId, Attempt)>,
    /// Today's tests (to show "1 of 4" and go to the next one).
    pub sequence: Vec<ExerciseId>,
}

impl CalibrationTestView {
    /// The latest attempt.
    #[must_use]
    pub fn last(&self) -> Option<Attempt> {
        self.attempts.last().map(|(_, attempt)| *attempt)
    }

    /// The working load today's attempts point to: the latest one close to
    /// the target, else the latest one with an estimate.
    #[must_use]
    pub fn estimate(&self) -> Option<Estimate> {
        let id = self.exercise.id;
        self.attempts
            .iter()
            .rev()
            .find(|(_, attempt)| attempt.verdict() != calibration::Verdict::TooEasy)
            .or_else(|| self.attempts.last())
            .and_then(|(_, attempt)| attempt.estimate(id))
    }
}

/// Planning use cases.
#[derive(Debug)]
pub struct Planning<B> {
    core: Arc<Core<B>>,
}

fn span_days(first: Date, last: Date) -> i32 {
    (last - first).get_days()
}

fn weeks_of(first: Date, last: Date) -> u32 {
    u32::try_from(span_days(first, last).max(0) / 7 + 1).unwrap_or(u32::MAX)
}

fn week_of(first: Date, day: Date) -> u32 {
    weeks_of(first, day)
}

/// The volume a phase aims at: its kind's share times its own multiplier.
fn effective_volume(kind: PhaseKind, own: Multiplier) -> Option<Multiplier> {
    phase_volume(kind).and_then(|share| {
        let product = u32::from(share.basis_points()) * u32::from(own.basis_points()) / 10_000;
        Multiplier::from_basis_points(u16::try_from(product).unwrap_or(u16::MAX))
    })
}

/// The phase in force on `day` with its multiplier, from what `store`
/// knows.
pub(crate) fn phase_on(
    store: &Store,
    day: Date,
) -> Result<(ActivePhase, Option<(PhaseId, Phase)>), myos_store::Error> {
    let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
    let ahead = day
        .checked_add(i64::from(ActivePhase::HIGH_PRIORITY_TAPER_DAYS).days())
        .map_err(|_| myos_store::Error::OutOfRange("day"))?;
    let window = DaySpan::new(day, ahead).ok_or(myos_store::Error::OutOfRange("day"))?;
    let phases = store.phases_in(span)?.rows;
    let events: Vec<Event> = store
        .events_in(window)?
        .rows
        .into_iter()
        .map(|(_, event)| event)
        .collect();
    let plain: Vec<Phase> = phases.iter().map(|(_, phase)| *phase).collect();
    let active = ActivePhase::on(day, &plain, &events);
    let row = (active.source == PhaseSource::Plan)
        .then(|| {
            phases
                .iter()
                .filter(|(_, phase)| phase.starts_on <= day && day <= phase.ends_on)
                .max_by_key(|(_, phase)| phase.starts_on)
                .copied()
        })
        .flatten();
    Ok((active, row))
}

/// The share of the planned sets a session of `day` asks for: the lower of
/// a reduced week's and the day's own; `None` for all of them.
pub(crate) fn session_share(
    store: &Store,
    choices: &Choices,
    day: Date,
    today: Date,
) -> Result<Option<Multiplier>, myos_store::Error> {
    let week = reduced_volume(store, day)?.map(|(_, share)| share);
    let day = day_load(store, choices, day, today)?.and_then(DayLoadView::volume);
    Ok(match (week, day) {
        (Some(week), Some(day)) => Some(week.min(day)),
        (week, day) => week.or(day),
    })
}

/// The volume share of a week of reduced volume on `day` (deload or
/// taper), `None` on other days.
fn reduced_volume(
    store: &Store,
    day: Date,
) -> Result<Option<(PhaseKind, Multiplier)>, myos_store::Error> {
    let (active, _) = phase_on(store, day)?;
    Ok(match active.kind {
        PhaseKind::Deload | PhaseKind::Taper => {
            effective_volume(active.kind, active.volume).map(|share| (active.kind, share))
        }
        PhaseKind::Calibration
        | PhaseKind::Accumulation
        | PhaseKind::Intensification
        | PhaseKind::Maintenance => None,
    })
}

/// Today's phase: the plan phase, else the taper or trip of an event
/// (its days are the event's window), else ordinary training.
fn current_phase(
    today: Date,
    active: ActivePhase,
    plan_row: Option<(PhaseId, Phase)>,
    events: &[(EventId, Event)],
) -> CurrentPhase {
    if let Some((id, phase)) = plan_row {
        return CurrentPhase {
            kind: phase.kind,
            source: PhaseSource::Plan,
            id: Some(id),
            days: DaySpan::new(phase.starts_on, phase.ends_on),
            week: week_of(phase.starts_on, today),
            weeks: Some(weeks_of(phase.starts_on, phase.ends_on)),
            volume: effective_volume(phase.kind, phase.volume),
        };
    }
    let days = (active.source == PhaseSource::Event)
        .then(|| {
            events.iter().find_map(|(_, event)| {
                if !event.kind.peaks() {
                    return event
                        .covers(today)
                        .then(|| DaySpan::new(event.on, event.last_day()))
                        .flatten();
                }
                let window = proposed_taper_days(event.priority);
                let first = event.on.checked_sub(window.days()).ok()?;
                (window > 0 && first <= today && today <= event.on)
                    .then(|| DaySpan::new(first, event.on))
                    .flatten()
            })
        })
        .flatten();
    CurrentPhase {
        kind: active.kind,
        source: active.source,
        id: None,
        days,
        week: days.map_or(1, |days| week_of(days.first(), today)),
        weeks: days.map(|days| weeks_of(days.first(), days.last())),
        volume: effective_volume(active.kind, active.volume),
    }
}

/// Upcoming events (trained toward with some priority, or trips) whose
/// taper or trip the plan does not cover yet, with what is proposed.
fn open_proposals(events: &[EventRow], phases: &[(PhaseId, Phase)], today: Date) -> Vec<Proposal> {
    events
        .iter()
        .filter(|row| {
            !row.past && (!row.event.kind.peaks() || row.event.priority > EventPriority::Low)
        })
        .filter_map(|row| {
            let start = proposal_start(phases, &row.event, today);
            let taper_days = proposed_taper_days(row.event.priority);
            let proposal = Proposal {
                event: Some(row.id),
                for_event: row.event.clone(),
                taper_days,
                phases: propose_phases_with(start, &row.event, taper_days),
            };
            proposal.key_phase().is_some().then_some(proposal)
        })
        .collect()
}

/// Start of what is proposed for `event`: today, or the day after the plan
/// phases that already run past today and start before the event.
fn proposal_start(phases: &[(PhaseId, Phase)], event: &Event, today: Date) -> Date {
    phases
        .iter()
        .filter(|(_, phase)| phase.ends_on >= today && phase.starts_on <= event.on)
        .filter_map(|(_, phase)| phase.ends_on.tomorrow().ok())
        .fold(today, Date::max)
}

impl<B: Backend> Planning<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    fn window(&self) -> Result<DaySpan, AppError> {
        let today = self.core.clock().today();
        let first = today
            .checked_sub(PAST_WEEKS.weeks())
            .map_err(|_| AppError::Invalid { field: "day" })?;
        let last = today
            .checked_add(AHEAD_WEEKS.weeks())
            .map_err(|_| AppError::Invalid { field: "day" })?;
        DaySpan::new(first, last).ok_or(AppError::Invalid { field: "day" })
    }

    /// Phases and events of `span`.
    #[must_use]
    pub fn plan(&self, span: DaySpan) -> Screen<PlanView> {
        let today = self.core.clock().today();
        let result = self.core.db.read("read plan", |store| {
            let phases = store.phases_in(span)?;
            let events = store.events_in(span)?;
            let mut phase_rows = phases.rows;
            phase_rows.sort_by_key(|(_, phase)| phase.starts_on);
            let mut event_rows = events.rows;
            event_rows.sort_by_key(|(_, event)| event.on);
            let current = phase_rows
                .iter()
                .find(|(_, phase)| phase.starts_on <= today && today <= phase.ends_on)
                .map(|(id, _)| *id);
            Ok(PlanView {
                span,
                phases: phase_rows,
                events: event_rows,
                current,
                hidden: phases.undecodable.saturating_add(events.undecodable),
            })
        });
        Screen::from_result_or_empty(result, |view: &PlanView| {
            (view.phases.is_empty() && view.events.is_empty()).then_some(Empty::NothingYet)
        })
    }

    /// The plan screen: the timeline, the events, today's phase, the next
    /// one and the proposals still open. Empty without phases or events.
    #[must_use]
    pub fn overview(&self) -> Screen<PlanOverview> {
        let today = self.core.clock().today();
        let window = match self.window() {
            Ok(window) => window,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        let result = self.core.db.read("read plan", |store| {
            let phases = store.phases_in(window)?;
            let events = store.events_in(window)?;
            let (active, plan_row) = phase_on(store, today)?;
            let mut phase_rows = phases.rows.clone();
            phase_rows.sort_by_key(|(_, phase)| phase.starts_on);
            let current_id = plan_row.map(|(id, _)| id);
            let rows: Vec<PhaseRow> = phase_rows
                .iter()
                .map(|(id, phase)| PhaseRow {
                    id: *id,
                    phase: *phase,
                    volume: effective_volume(phase.kind, phase.volume),
                    weeks: weeks_of(phase.starts_on, phase.ends_on),
                    time: if Some(*id) == current_id {
                        PhaseTime::Current
                    } else if phase.starts_on > today {
                        PhaseTime::Upcoming
                    } else {
                        PhaseTime::Past
                    },
                })
                .collect();
            let event_rows: Vec<EventRow> = events
                .rows
                .iter()
                .map(|(id, event)| EventRow {
                    id: *id,
                    event: event.clone(),
                    days_until: span_days(today, event.on),
                    past: event.last_day() < today,
                })
                .collect();
            let current = current_phase(today, active, plan_row, &events.rows);
            let next = rows
                .iter()
                .find(|row| row.time == PhaseTime::Upcoming)
                .copied();
            let upcoming = || {
                event_rows
                    .iter()
                    .filter(|row| !row.past && row.event.kind.peaks())
            };
            let target = upcoming()
                .find(|row| row.event.priority == EventPriority::High)
                .or_else(|| upcoming().next())
                .cloned();
            let proposals = open_proposals(&event_rows, &phase_rows, today);
            Ok(PlanOverview {
                today,
                phases: rows,
                events: event_rows,
                current,
                next,
                target,
                proposals,
                hidden: phases.undecodable.saturating_add(events.undecodable),
            })
        });
        Screen::from_result_or_empty(result, |view: &PlanOverview| {
            (view.phases.is_empty() && view.events.is_empty()).then_some(Empty::NothingYet)
        })
    }

    /// A live phase.
    #[must_use]
    pub fn phase(&self, id: PhaseId) -> Screen<Phase> {
        Screen::from_result(self.core.db.read("read phase", |store| {
            store.phase(id)?.ok_or(myos_store::Error::NotFound("phase"))
        }))
    }

    /// A live event.
    #[must_use]
    pub fn event(&self, id: EventId) -> Screen<Event> {
        Screen::from_result(self.core.db.read("read event", |store| {
            store.event(id)?.ok_or(myos_store::Error::NotFound("event"))
        }))
    }

    /// Add a phase.
    pub fn add_phase(&self, phase: Phase) -> Result<PhaseId, AppError> {
        if phase.ends_on < phase.starts_on {
            return Err(AppError::Invalid { field: "phase_end" });
        }
        self.core
            .db
            .write("add phase", |store| store.add_phase(phase))
    }

    /// Change a phase.
    pub fn update_phase(&self, id: PhaseId, phase: Phase) -> Result<(), AppError> {
        if phase.ends_on < phase.starts_on {
            return Err(AppError::Invalid { field: "phase_end" });
        }
        self.core
            .db
            .write("change phase", |store| store.update_phase(id, phase))
    }

    /// Delete a phase.
    pub fn delete_phase(&self, id: PhaseId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete phase", |store| store.delete_phase(id))
    }

    /// Add an event.
    pub fn add_event(&self, event: &Event) -> Result<EventId, AppError> {
        self.save_event(None, event, &[])
    }

    /// Save an event (a new one when `id` is `None`) and add `phases` (the
    /// proposal the user accepted) in one go; refused while
    /// [`event_problems`] finds something.
    pub fn save_event(
        &self,
        id: Option<EventId>,
        event: &Event,
        phases: &[Phase],
    ) -> Result<EventId, AppError> {
        let today = self.core.clock().today();
        if let Some(problem) = event_problems(event, today, id.is_none()).first() {
            return Err(AppError::Invalid {
                field: match problem {
                    EventProblem::NoName | EventProblem::NameTooLong => "event_name",
                    EventProblem::InThePast => "event_day",
                    EventProblem::EndsBeforeStart | EventProblem::TripTooLong => "event_end",
                },
            });
        }
        if phases.iter().any(|phase| phase.ends_on < phase.starts_on) {
            return Err(AppError::Invalid { field: "phase_end" });
        }
        let event = Event {
            name: event.name.trim().to_owned(),
            ..event.clone()
        };
        self.core.db.write("save event", |store| {
            let saved = match id {
                Some(id) => {
                    store.update_event(id, &event)?;
                    id
                }
                None => store.add_event(&event)?,
            };
            for phase in phases {
                store.add_phase(*phase)?;
            }
            Ok(saved)
        })
    }

    /// Delete an event.
    pub fn delete_event(&self, id: EventId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete event", |store| store.delete_event(id))
    }

    /// Phases proposed toward `event` with the taper its priority gets.
    #[must_use]
    pub fn propose_toward(&self, event: &Event) -> Vec<Phase> {
        self.propose(None, event, proposed_taper_days(event.priority))
            .phases
    }

    /// Phases proposed toward `event` (`id` when it is saved, so its own
    /// phases are not in the way) with a taper of `taper_days`: from today,
    /// or from the day after the plan phases that already run past today
    /// and start before the event.
    #[must_use]
    pub fn propose(&self, id: Option<EventId>, event: &Event, taper_days: i64) -> Proposal {
        let today = self.core.clock().today();
        let phases = DaySpan::new(today, event.last_day())
            .map(|span| {
                self.core
                    .db
                    .read("read plan", |store| Ok(store.phases_in(span)?.rows))
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let start = proposal_start(&phases, event, today);
        Proposal {
            event: id,
            for_event: event.clone(),
            taper_days,
            phases: propose_phases_with(start, event, taper_days),
        }
    }

    /// Add the phases of an accepted proposal.
    pub fn accept_proposal(&self, proposal: &Proposal) -> Result<u32, AppError> {
        if proposal
            .phases
            .iter()
            .any(|phase| phase.ends_on < phase.starts_on)
        {
            return Err(AppError::Invalid { field: "phase_end" });
        }
        self.core.db.write("add proposed phases", |store| {
            for phase in &proposal.phases {
                store.add_phase(*phase)?;
            }
            Ok(u32::try_from(proposal.phases.len()).unwrap_or(u32::MAX))
        })
    }

    /// Leave the calibration phase in force: it ends yesterday (or goes
    /// when it started today), so Hoy and the ranges go back to ordinary
    /// training.
    pub fn skip_calibration(&self) -> Result<(), AppError> {
        let today = self.core.clock().today();
        self.core.db.write("skip calibration", |store| {
            let (_, row) = phase_on(store, today)?;
            let Some((id, phase)) = row.filter(|(_, phase)| phase.kind == PhaseKind::Calibration)
            else {
                return Err(myos_store::Error::NotFound("calibration phase"));
            };
            match today.yesterday() {
                Ok(yesterday) if yesterday >= phase.starts_on => store.update_phase(
                    id,
                    Phase {
                        ends_on: yesterday,
                        ..phase
                    },
                ),
                Ok(_) | Err(_) => store.delete_phase(id),
            }
        })
    }

    /// Record a calibration test (rep test, RIR test).
    pub fn record_calibration(
        &self,
        result: &CalibrationResult,
    ) -> Result<CalibrationId, AppError> {
        self.core.db.write("record calibration", |store| {
            store.record_calibration(result)
        })
    }

    /// Calibrations of an exercise, oldest first.
    #[must_use]
    pub fn calibrations(
        &self,
        exercise: ExerciseId,
    ) -> Screen<Vec<(CalibrationId, CalibrationResult)>> {
        let result = self.core.db.read("read calibrations", |store| {
            Ok(store.calibrations_of(exercise)?.rows)
        });
        Screen::from_result_or_empty(result, |rows: &Vec<_>| {
            rows.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// The routine list, `None` when there is no routine.
    fn routines(&self) -> Result<Option<crate::training::RoutinesView>, AppError> {
        let view = Training::new(Arc::clone(&self.core)).routine_list_result()?;
        Ok((!view.cards.is_empty()).then_some(view))
    }

    /// The calibration phase in force today and its tests; `None` outside
    /// one.
    pub fn calibration_week(&self) -> Result<Option<CalibrationWeek>, AppError> {
        let today = self.core.clock().today();
        let row = self
            .core
            .db
            .read("read plan", |store| phase_on(store, today))?
            .1;
        let Some((id, phase)) = row.filter(|(_, phase)| phase.kind == PhaseKind::Calibration)
        else {
            return Ok(None);
        };
        let days = DaySpan::new(phase.starts_on, phase.ends_on)
            .ok_or(AppError::Invalid { field: "phase_end" })?;
        let content = self.routines()?.and_then(|view| {
            let routine = view
                .active
                .map(|active| active.routine)
                .or_else(|| view.cards.first().map(|card| card.id))?;
            Some(routine)
        });
        let catalog = self.core.refresh_derived()?;
        let language = self.core.language();
        let choices = Choices::read(self.core.platform.settings.as_ref())?;
        self.core.db.read("read calibration week", |store| {
            // On a lighter day one test is enough.
            let lighter = day_load(store, &choices, today, today)?
                .is_some_and(|view| view.volume().is_some());
            let per_day = if lighter { 1 } else { TESTS_PER_DAY };
            let content: Option<RoutineContent> = match content {
                Some(routine) => Some(store.routine(routine)?.content),
                None => None,
            };
            let order: Vec<(ExerciseId, myos_core::exercise::Modality)> = content
                .iter()
                .flat_map(RoutineContent::items)
                .filter_map(|item| {
                    catalog
                        .exercise(item.exercise)
                        .map(|exercise| (exercise.id, exercise.modality))
                })
                .collect();
            let battery = calibration::battery(order);
            let ids: Vec<ExerciseId> = battery.iter().map(|(id, _)| *id).collect();
            let names = store.exercise_names(&ids, &language)?;
            let mut tests = Vec::new();
            for (exercise, protocol) in battery {
                let done_on = store
                    .calibrations_of(exercise)?
                    .rows
                    .iter()
                    .map(|(_, result)| result.day)
                    .filter(|day| days.contains(*day))
                    .max();
                tests.push(CalibrationTest {
                    exercise: NamedExercise {
                        id: exercise,
                        name: names.get(&exercise).cloned(),
                    },
                    protocol,
                    done_on,
                });
            }
            let done = tests
                .iter()
                .filter(|test| test.done_on == Some(today))
                .count();
            let today_tests: Vec<CalibrationTest> = tests
                .iter()
                .filter(|test| test.done_on == Some(today))
                .chain(tests.iter().filter(|test| test.done_on.is_none()))
                .take(per_day.max(done))
                .cloned()
                .collect();
            Ok(Some(CalibrationWeek {
                phase: id,
                days,
                week: week_of(days.first(), today),
                weeks: weeks_of(days.first(), days.last()),
                tests,
                today: today_tests,
            }))
        })
    }

    /// A routine day as Hoy shows it, with today's sets when the week or
    /// the day is reduced.
    fn day_plan(
        &self,
        view: &crate::training::RoutinesView,
        routine: RoutineId,
        index: usize,
        volume: Option<Multiplier>,
    ) -> Result<Option<DayPlan>, AppError> {
        let Some(card) = view.card(routine) else {
            return Ok(None);
        };
        let catalog = self.core.refresh_derived()?;
        let language = self.core.language();
        self.core.db.read("read routine day", |store| {
            let stored = store.routine(routine)?;
            let Some(day) = stored.content.days.get(index) else {
                return Ok(None);
            };
            let ids: Vec<ExerciseId> = day
                .blocks
                .iter()
                .flat_map(|block| block.items.iter().map(|item| item.exercise))
                .collect();
            let names: HashMap<ExerciseId, String> = store.exercise_names(&ids, &language)?;
            let items = day
                .blocks
                .iter()
                .flat_map(|block| block.items.iter())
                .map(|item| {
                    let sets = volume.map_or(item.sets, |volume| reduced_sets(item.sets, volume));
                    DayItem {
                        exercise: NamedExercise {
                            id: item.exercise,
                            name: names.get(&item.exercise).cloned(),
                        },
                        muscles: catalog
                            .exercise(item.exercise)
                            .map(|exercise| {
                                exercise
                                    .targets
                                    .iter()
                                    .filter(|target| target.role == MuscleRole::Primary)
                                    .map(|target| target.muscle)
                                    .collect()
                            })
                            .unwrap_or_default(),
                        sets,
                        full_sets: (sets != item.sets).then_some(item.sets),
                        reps: item.reps,
                    }
                })
                .collect();
            Ok(Some(DayPlan {
                routine,
                routine_name: card.name.clone(),
                origin: card.origin,
                owner_name: card.owner_name.clone(),
                version: stored.version,
                day: day.id,
                index,
                name: day.name.clone(),
                items,
                planned: stored.content.planned_weekdays(),
            }))
        })
    }

    /// The lighter session today's signals call for and whether it is in
    /// force; `None` on an ordinary day.
    pub fn day_load(&self) -> Result<Option<DayLoadView>, AppError> {
        let today = self.core.clock().today();
        let choices = Choices::read(self.core.platform.settings.as_ref())?;
        self.core.db.read("read day load", |store| {
            day_load(store, &choices, today, today)
        })
    }

    /// Train today with the lighter session, or with the whole one.
    pub fn choose_day_load(&self, lighter: bool) -> Result<(), AppError> {
        let today = self.core.clock().today();
        let settings = self.core.platform.settings.as_ref();
        Choices::read(settings)?.choose(settings, today, lighter)?;
        self.core.db.touched();
        Ok(())
    }

    /// What Hoy leads with today ([`TodayFocus`]).
    #[must_use]
    pub fn today_focus(&self) -> Screen<TodayFocus> {
        Screen::from_result(self.today_focus_inner())
    }

    fn today_focus_inner(&self) -> Result<TodayFocus, AppError> {
        if let Some(week) = self.calibration_week()? {
            return Ok(TodayFocus::Calibration(week));
        }
        let today = self.core.clock().today();
        let (active, row) = self
            .core
            .db
            .read("read plan", |store| phase_on(store, today))?;
        let choices = Choices::read(self.core.platform.settings.as_ref())?;
        let share = self.core.db.read("read day load", |store| {
            session_share(store, &choices, today, today)
        })?;
        let routines = self.routines()?;
        let next_day = routines.as_ref().and_then(|view| {
            if let Some(active) = view.active {
                return Some((active.routine, active.next_day));
            }
            // A professional's routine accepted and not started yet.
            view.cards
                .iter()
                .find(|card| card.origin == RoutineOrigin::Professional && card.sessions == 0)
                .map(|card| (card.id, 0))
        });
        if matches!(active.kind, PhaseKind::Deload | PhaseKind::Taper)
            && let Some(volume) = effective_volume(active.kind, active.volume)
        {
            // A harder day inside a reduced week takes the lower share.
            let volume = share.map_or(volume, |share| share.min(volume));
            let day = match (&routines, next_day) {
                (Some(view), Some((routine, index))) => {
                    self.day_plan(view, routine, index, Some(volume))?
                }
                _ => None,
            };
            return Ok(TodayFocus::Reduced(ReducedWeek {
                kind: active.kind,
                source: active.source,
                days: row.and_then(|(_, phase)| DaySpan::new(phase.starts_on, phase.ends_on)),
                volume,
                day,
            }));
        }
        if let (Some(view), Some((routine, index))) = (&routines, next_day)
            && let Some(card) = view.card(routine)
            && let Some(day) = self.day_plan(view, routine, index, share)?
        {
            return Ok(match card.origin {
                RoutineOrigin::Professional => TodayFocus::Professional(day),
                RoutineOrigin::Own | RoutineOrigin::Saved { .. } => TodayFocus::Own(day),
            });
        }
        Ok(TodayFocus::Normal)
    }

    /// An exercise's test today (P4): its attempts so far and today's test
    /// order.
    #[must_use]
    pub fn calibration_test(&self, exercise: ExerciseId) -> Screen<CalibrationTestView> {
        Screen::from_result(self.calibration_test_inner(exercise))
    }

    fn calibration_test_inner(
        &self,
        exercise: ExerciseId,
    ) -> Result<CalibrationTestView, AppError> {
        let today = self.core.clock().today();
        let sequence: Vec<ExerciseId> = self
            .calibration_week()?
            .map(|week| week.today.iter().map(|test| test.exercise.id).collect())
            .unwrap_or_default();
        let catalog = self.core.refresh_derived()?;
        let language = self.core.language();
        let modality = catalog
            .exercise(exercise)
            .map(|definition| definition.modality);
        let protocol = modality
            .and_then(calibration::protocol_for)
            .ok_or(AppError::Invalid { field: "exercise" })?;
        self.core.db.read("read calibration test", |store| {
            let names = store.exercise_names(&[exercise], &language)?;
            let span = DaySpan::new(today, today).ok_or(myos_store::Error::OutOfRange("day"))?;
            let mut sets = HashMap::new();
            for session in store.sessions_in(span)?.sessions {
                for set in store.sets_of(session.id)?.sets {
                    sets.insert(set.id, set.record);
                }
            }
            let attempts = store
                .calibrations_of(exercise)?
                .rows
                .into_iter()
                .filter(|(_, result)| result.day == today)
                .filter_map(|(_, result)| {
                    let id = result.set?;
                    let record = sets.get(&id)?;
                    Some((
                        id,
                        Attempt {
                            load: record.load,
                            reps: record.reps?,
                            rir: result.rir?,
                        },
                    ))
                })
                .collect();
            Ok(CalibrationTestView {
                exercise: NamedExercise {
                    id: exercise,
                    name: names.get(&exercise).cloned(),
                },
                protocol,
                attempts,
                sequence,
            })
        })
    }

    /// Log an attempt of the test of `exercise`: a set in the session being
    /// logged (one starts when there is none) and the calibration result
    /// that points at it (the load, or the reps without a load, and the
    /// declared reserve).
    pub fn record_attempt(
        &self,
        exercise: ExerciseId,
        protocol: CalibrationProtocol,
        attempt: Attempt,
    ) -> Result<SetId, AppError> {
        let training = Training::new(Arc::clone(&self.core));
        let session = match training.live_session()? {
            Some(live) => live.id,
            None => training.start_session()?,
        };
        let today = self.core.clock().today();
        let set = attempt.set(exercise);
        self.core.db.write("record calibration attempt", |store| {
            let id = store.log_set(session, &set)?;
            let measure = attempt.load.map_or(
                CalibrationMeasure::Reps(attempt.reps),
                CalibrationMeasure::Load,
            );
            store.record_calibration(&CalibrationResult {
                exercise,
                day: today,
                protocol,
                measure,
                rir: Some(attempt.rir),
                set: Some(id),
            })?;
            Ok(id)
        })
    }

    /// End the session being logged when every set in it is a calibration
    /// attempt (the test started it); a session with other sets goes on.
    /// `true` when it ended.
    pub fn finish_calibration(&self) -> Result<bool, AppError> {
        let training = Training::new(Arc::clone(&self.core));
        let Some(live) = training.live_session()? else {
            return Ok(false);
        };
        let only_attempts = self.core.db.read("read calibration session", |store| {
            let sets = store.sets_of(live.id)?.sets;
            let mut attempts = Vec::new();
            for set in &sets {
                attempts.extend(
                    store
                        .calibrations_of(set.record.exercise)?
                        .rows
                        .into_iter()
                        .filter_map(|(_, result)| result.set),
                );
            }
            Ok(!sets.is_empty() && sets.iter().all(|set| attempts.contains(&set.id)))
        })?;
        if only_attempts {
            training.end_session(live.id)?;
        }
        Ok(only_attempts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use myos_core::plan::EventKind;

    fn event(on: Date) -> Event {
        Event {
            on,
            ends_on: None,
            kind: EventKind::Fight,
            priority: EventPriority::High,
            name: "Pelea".into(),
        }
    }

    #[test]
    fn events_are_checked_before_saving() {
        let today = date(2026, 11, 18);
        assert_eq!(event_problems(&event(today), today, true), []);
        assert_eq!(
            event_problems(&event(date(2026, 11, 1)), today, true),
            [EventProblem::InThePast]
        );
        assert_eq!(
            event_problems(&event(date(2026, 11, 1)), today, false),
            [],
            "an event already saved may be in the past"
        );
        let unnamed = Event {
            name: "  ".into(),
            ..event(today)
        };
        assert_eq!(
            event_problems(&unnamed, today, true),
            [EventProblem::NoName]
        );
        let long_trip = Event {
            kind: EventKind::Travel,
            ends_on: Some(date(2027, 3, 1)),
            ..event(date(2026, 12, 1))
        };
        assert_eq!(
            event_problems(&long_trip, today, true),
            [EventProblem::TripTooLong]
        );
        let backwards = Event {
            ends_on: Some(date(2026, 11, 30)),
            ..event(date(2026, 12, 1))
        };
        assert_eq!(
            event_problems(&backwards, today, true),
            [EventProblem::EndsBeforeStart]
        );
    }

    #[test]
    fn proposals_start_after_the_phases_already_planned() {
        let today = date(2026, 11, 18);
        let calibrating = Phase {
            starts_on: date(2026, 11, 16),
            ends_on: date(2026, 11, 29),
            kind: PhaseKind::Calibration,
            volume: Multiplier::NEUTRAL,
            intensity: Multiplier::NEUTRAL,
        };
        let phases = [(PhaseId::generate(), calibrating)];
        assert_eq!(
            proposal_start(&phases, &event(date(2027, 1, 20)), today),
            date(2026, 11, 30)
        );
        assert_eq!(proposal_start(&[], &event(date(2027, 1, 20)), today), today);
    }

    #[test]
    fn effective_volume_multiplies_the_kind_and_the_phase() {
        let half = Multiplier::from_basis_points(5_000);
        assert_eq!(
            effective_volume(PhaseKind::Deload, Multiplier::NEUTRAL),
            half
        );
        assert_eq!(
            effective_volume(
                PhaseKind::Accumulation,
                Multiplier::from_basis_points(8_000).expect("bp")
            ),
            Multiplier::from_basis_points(8_000)
        );
        assert_eq!(
            effective_volume(PhaseKind::Maintenance, Multiplier::NEUTRAL),
            None
        );
    }
}
