//! Plans and periodization: phases (accumulation, deload, taper), events
//! the plan builds toward, calibration tests and proposed phases.

use std::sync::Arc;

use jiff::civil::Date;
use myos_core::exercise::ExerciseId;
use myos_core::plan::{
    CalibrationId, CalibrationResult, Event, EventId, Phase, PhaseId, propose_phases,
};
use myos_core::volume::DaySpan;

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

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

/// Planning use cases.
#[derive(Debug)]
pub struct Planning<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Planning<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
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

    /// Add a phase.
    pub fn add_phase(&self, phase: Phase) -> Result<PhaseId, AppError> {
        if phase.ends_on < phase.starts_on {
            return Err(AppError::Invalid { field: "phase_end" });
        }
        self.core
            .db
            .write("add phase", |store| store.add_phase(phase))
    }

    /// Delete a phase.
    pub fn delete_phase(&self, id: PhaseId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete phase", |store| store.delete_phase(id))
    }

    /// Add an event.
    pub fn add_event(&self, event: &Event) -> Result<EventId, AppError> {
        self.core
            .db
            .write("add event", |store| store.add_event(event))
    }

    /// Delete an event.
    pub fn delete_event(&self, id: EventId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete event", |store| store.delete_event(id))
    }

    /// Phases proposed from today toward `event` (accumulation,
    /// intensification, taper), for the user to review before adding.
    #[must_use]
    pub fn propose_toward(&self, event: &Event) -> Vec<Phase> {
        let start: Date = self.core.clock().today();
        propose_phases(start, event)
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
}
