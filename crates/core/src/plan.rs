//! Periodization, calibration and suggestions.

use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;

use crate::analysis::{Analysis, Finding, Subject};
use crate::code::Code as _;
use crate::exercise::ExerciseId;
use crate::id::Id;
use crate::load::LoadModel;
use crate::muscle::{Muscle, Share};
use crate::profile::{Goal, Level};
use crate::ranges::RangeModel;
use crate::session::{Rir, SetId};
use crate::units::{Distance, Mass};

/// A training phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhaseKind {
    /// Guided tests to find real working loads.
    Calibration,
    /// Volume build-up.
    Accumulation,
    /// Reduced volume to recover.
    Deload,
    /// Heavier, lower volume.
    Intensification,
    /// Taper before an event.
    Taper,
    /// Keeping what was gained with the least volume (travel, busy weeks).
    Maintenance,
}

crate::codes!(PhaseKind {
    Calibration = 1,
    Accumulation = 2,
    Deload = 3,
    Intensification = 4,
    Taper = 5,
    Maintenance = 6,
});

/// Multiplier in basis points, `0 ..= 30_000` (0 × to 3 ×).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Multiplier(u16);

impl Multiplier {
    /// No change.
    pub const NEUTRAL: Self = Self(10_000);

    /// `None` above 3 ×.
    #[must_use]
    pub const fn from_basis_points(basis_points: u16) -> Option<Self> {
        if basis_points <= 30_000 {
            Some(Self(basis_points))
        } else {
            None
        }
    }

    /// Basis points.
    #[must_use]
    pub const fn basis_points(self) -> u16 {
        self.0
    }
}

impl Default for Multiplier {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

/// Identifier of a [`Phase`].
pub type PhaseId = Id<Phase>;

/// A phase of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Phase {
    /// First day.
    pub starts_on: Date,
    /// Last day (inclusive).
    pub ends_on: Date,
    /// Kind.
    pub kind: PhaseKind,
    /// Volume multiplier on reference ranges.
    pub volume: Multiplier,
    /// Intensity multiplier.
    pub intensity: Multiplier,
}

/// What an event is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// Combat sports bout.
    Fight,
    /// Race.
    Race,
    /// Strength or physique competition.
    Competition,
    /// Test or tryout.
    Test,
    /// Anything else.
    Other,
    /// A match (team or racket sports).
    Match,
    /// A trip or holidays: training is kept to a minimum while away, never
    /// tapered for.
    Travel,
}

crate::codes!(EventKind {
    Fight = 1,
    Race = 2,
    Competition = 3,
    Test = 4,
    Other = 5,
    Match = 6,
    Travel = 7,
});

impl EventKind {
    /// Every kind, in the order forms offer them.
    pub const ALL: [Self; 7] = [
        Self::Fight,
        Self::Race,
        Self::Competition,
        Self::Match,
        Self::Test,
        Self::Travel,
        Self::Other,
    ];

    /// Whether the plan builds toward it (a taper before it); a trip is
    /// trained through at a maintenance minimum instead.
    #[must_use]
    pub const fn peaks(self) -> bool {
        !matches!(self, Self::Travel)
    }
}

/// How much an event matters for the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventPriority {
    /// Train through it.
    Low,
    /// Short taper.
    Medium,
    /// Peak for it.
    High,
}

crate::codes!(EventPriority {
    Low = 1,
    Medium = 2,
    High = 3,
});

/// Identifier of an [`Event`].
pub type EventId = Id<Event>;

/// A dated event the plan prepares for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Day of the event (its first day when it lasts several).
    pub on: Date,
    /// Last day of an event that lasts several days (a trip); `None` for
    /// one day.
    pub ends_on: Option<Date>,
    /// Kind.
    pub kind: EventKind,
    /// Priority.
    pub priority: EventPriority,
    /// Name.
    pub name: String,
}

impl Event {
    /// Last day of the event.
    #[must_use]
    pub fn last_day(&self) -> Date {
        self.ends_on.filter(|end| *end > self.on).unwrap_or(self.on)
    }

    /// Whether `day` falls on the event.
    #[must_use]
    pub fn covers(&self, day: Date) -> bool {
        self.on <= day && day <= self.last_day()
    }
}

/// Test protocol of a calibration result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalibrationProtocol {
    /// Working load found by reps at a declared RIR.
    WorkingLoad,
    /// Maximal reps at a fixed load or bodyweight.
    RepsTest,
    /// Timed endurance test.
    Endurance,
    /// Mobility test.
    Mobility,
}

crate::codes!(CalibrationProtocol {
    WorkingLoad = 1,
    RepsTest = 2,
    Endurance = 3,
    Mobility = 4,
});

/// What a calibration test measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalibrationMeasure {
    /// A load.
    Load(Mass),
    /// A rep count.
    Reps(u16),
    /// A time.
    Time(Duration),
    /// A distance.
    Distance(Distance),
}

/// Identifier of a [`CalibrationResult`].
pub type CalibrationId = Id<CalibrationResult>;

/// A calibration result, always marked as an estimate in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalibrationResult {
    /// Exercise tested.
    pub exercise: ExerciseId,
    /// Day of the test.
    pub day: Date,
    /// Protocol.
    pub protocol: CalibrationProtocol,
    /// Value measured.
    pub measure: CalibrationMeasure,
    /// Reps in reserve the user declared.
    pub rir: Option<Rir>,
    /// Set the test came from, if logged.
    pub set: Option<SetId>,
}

/// What a suggestion is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuggestionKind {
    /// Too little weekly load.
    Deficit,
    /// Too much weekly load.
    Excess,
    /// Opposing groups out of balance.
    Imbalance,
    /// Time to deload.
    Deload,
    /// An exercise to try.
    Exercise,
    /// A big jump compared with recent weeks.
    Spike,
    /// How often or how much per session a muscle or lift is trained.
    Frequency,
    /// Training intensity (loads) moved against the plan.
    Intensity,
}

crate::codes!(SuggestionKind {
    Deficit = 1,
    Excess = 2,
    Imbalance = 3,
    Deload = 4,
    Exercise = 5,
    Spike = 6,
    Frequency = 7,
    Intensity = 8,
});

/// Identifier of a [`Suggestion`].
pub type SuggestionId = Id<Suggestion>;

/// A suggestion with what produced it (the base of the future dataset).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// When it was produced.
    pub created_at: Timestamp,
    /// Rule code.
    pub rule: u16,
    /// Rule version.
    pub rule_version: u16,
    /// Load model the numbers came from.
    pub model: LoadModel,
    /// Muscle concerned, if any.
    pub muscle: Option<Muscle>,
    /// Kind.
    pub kind: SuggestionKind,
    /// Confidence.
    pub confidence: Share,
    /// Encoded inputs (TLV) used to produce it.
    pub inputs: Vec<u8>,
    /// What the analysis knew when it fired; `None` for suggestions not
    /// produced by the weekly analysis.
    pub context: Option<FindingContext>,
}

impl Suggestion {
    /// The suggestion `finding` of `analysis` becomes, created at
    /// `created_at`, with `inputs` already encoded by the storage layer;
    /// `None` when the analysis ran without a goal.
    #[must_use]
    pub fn from_finding(
        analysis: &Analysis,
        finding: &Finding,
        created_at: Timestamp,
        inputs: Vec<u8>,
    ) -> Option<Self> {
        let (goal, level) = analysis.goal?;
        Some(Self {
            created_at,
            rule: finding.rule.code(),
            rule_version: finding.rule_version,
            model: analysis.model,
            muscle: match finding.subject {
                Subject::Muscle(muscle) => Some(muscle),
                Subject::Pair(_) | Subject::Exercise(_) | Subject::Week => None,
            },
            kind: finding.kind,
            confidence: finding.confidence.share(),
            inputs,
            context: Some(FindingContext {
                week: analysis.week.first(),
                subject: finding.subject,
                goal,
                level,
                phase: analysis.phase.kind,
                band: finding.band,
                ranges: analysis.ranges_model,
                notify: finding.notify,
                estimated: finding.estimated,
            }),
        })
    }
}

/// The analysis context of a suggestion: what keeps the same finding from
/// being suggested twice, and what the dataset needs to read it later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FindingContext {
    /// First day of the evaluated week (the user's week then).
    pub week: Date,
    /// What the finding is about.
    pub subject: Subject,
    /// Goal in force.
    pub goal: Goal,
    /// Level in force.
    pub level: Level,
    /// Phase in force.
    pub phase: PhaseKind,
    /// Severity band (0 = mildest).
    pub band: u8,
    /// Range model.
    pub ranges: RangeModel,
    /// Whether it may notify.
    pub notify: bool,
    /// Whether estimated volume drives it.
    pub estimated: bool,
}

/// How the user answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Response {
    /// Followed it.
    Accepted,
    /// Dismissed it.
    Ignored,
    /// Said it does not apply.
    NotApplicable,
    /// Asked to be reminded later.
    Snoozed,
}

crate::codes!(Response {
    Accepted = 1,
    Ignored = 2,
    NotApplicable = 3,
    Snoozed = 4,
});

/// Why a suggestion does not apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResponseReason {
    /// Injury or condition.
    Injury,
    /// Trained outside the app.
    TrainedElsewhere,
    /// Not the user's goal.
    NotMyGoal,
    /// Something else.
    Other,
}

crate::codes!(ResponseReason {
    Injury = 1,
    TrainedElsewhere = 2,
    NotMyGoal = 3,
    Other = 4,
});

/// The user's answer to a suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// Response.
    pub response: Response,
    /// Reason for `NotApplicable`.
    pub reason: Option<ResponseReason>,
    /// When it was given.
    pub at: Timestamp,
    /// Until when a snoozed suggestion stays hidden.
    pub snooze_until: Option<Timestamp>,
}

/// Accumulation weeks between deloads in a proposed plan (convention close
/// to the ~5.6 weeks between deloads lifters reported, Rogerson et al. 2024;
/// `docs/science/volume-ranges.md` [27]).
pub const PROPOSED_ACCUMULATION_WEEKS: i64 = 4;
/// Intensification weeks before the taper of a high-priority event.
pub const PROPOSED_INTENSIFICATION_WEEKS: i64 = 2;

/// Days of taper a proposal gives an event of `priority`: the window the
/// ranges already apply (14 days for high priority, 7 for medium; low
/// priority is trained through).
#[must_use]
pub fn proposed_taper_days(priority: EventPriority) -> i64 {
    i64::from(match priority {
        EventPriority::High => crate::ranges::ActivePhase::HIGH_PRIORITY_TAPER_DAYS,
        EventPriority::Medium => crate::ranges::ActivePhase::MEDIUM_PRIORITY_TAPER_DAYS,
        EventPriority::Low => 0,
    })
}

/// Longest taper a proposal may be adjusted to: three weeks, a convention;
/// the evidence favours about two (Bosquet et al. 2007,
/// `docs/science/volume-ranges.md` [5]).
pub const MAX_TAPER_DAYS: i64 = 21;

/// Sets of a routine item in a week whose volume is scaled to `volume`
/// (deload, taper): rounded, at least one.
#[must_use]
pub fn reduced_sets(sets: u16, volume: Multiplier) -> u16 {
    let scaled = (u32::from(sets) * u32::from(volume.basis_points()) + 5_000) / 10_000;
    u16::try_from(scaled).unwrap_or(sets).clamp(1, sets.max(1))
}

/// A proposed periodization from `start` to `event`, with the taper its
/// priority gets ([`proposed_taper_days`]).
#[must_use]
pub fn propose_phases(start: Date, event: &Event) -> Vec<Phase> {
    propose_phases_with(start, event, proposed_taper_days(event.priority))
}

/// A proposed periodization from `start` to `event` ending in a taper of
/// `taper_days` (0 ..= [`MAX_TAPER_DAYS`]; 0 trains through).
///
/// Blocks of [`PROPOSED_ACCUMULATION_WEEKS`] accumulation weeks and one deload week,
/// intensification in the last weeks before a high-priority event, and the
/// taper. A trip ([`EventKind::Travel`]) gets a maintenance phase over its
/// days instead. The user or a professional edits it before it is saved;
/// nothing is stored by proposing.
#[must_use]
pub fn propose_phases_with(start: Date, event: &Event, taper_days: i64) -> Vec<Phase> {
    use jiff::ToSpan as _;
    let phase = |kind, starts_on: Date, ends_on: Date| Phase {
        starts_on,
        ends_on,
        kind,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    };
    if !event.kind.peaks() {
        let last = event.last_day();
        if last < start {
            return Vec::new();
        }
        return vec![phase(PhaseKind::Maintenance, event.on.max(start), last)];
    }
    let taper_days = taper_days.clamp(0, MAX_TAPER_DAYS);
    if event.on < start {
        return Vec::new();
    }
    // The same window the ranges taper over: `taper_days` days before the
    // event and the event day.
    let Ok(taper_start) = event.on.checked_sub(taper_days.days()) else {
        return Vec::new();
    };
    let mut phases = Vec::new();
    let build_end = if taper_days > 0 && taper_start > start {
        taper_start.yesterday().ok()
    } else if taper_days > 0 {
        phases.push(phase(PhaseKind::Taper, start, event.on));
        return phases;
    } else {
        Some(event.on)
    };
    let Some(build_end) = build_end else {
        return phases;
    };
    let intensification_start = (event.priority == EventPriority::High)
        .then(|| {
            build_end
                .checked_sub((PROPOSED_INTENSIFICATION_WEEKS * 7 - 1).days())
                .ok()
        })
        .flatten()
        .filter(|day| *day > start);
    let block_end = intensification_start
        .and_then(|day| day.yesterday().ok())
        .unwrap_or(build_end);
    let mut cursor = start;
    while cursor <= block_end {
        let accumulation_end = cursor
            .checked_add((PROPOSED_ACCUMULATION_WEEKS * 7 - 1).days())
            .map_or(block_end, |end| end.min(block_end));
        phases.push(phase(PhaseKind::Accumulation, cursor, accumulation_end));
        let Ok(deload_start) = accumulation_end.tomorrow() else {
            break;
        };
        // A deload only when a whole week fits before the next phase.
        let Ok(deload_end) = deload_start.checked_add(6.days()) else {
            break;
        };
        if deload_end > block_end {
            if let Some(last) = phases.last_mut() {
                last.ends_on = block_end;
            }
            break;
        }
        phases.push(phase(PhaseKind::Deload, deload_start, deload_end));
        let Ok(next) = deload_end.tomorrow() else {
            break;
        };
        cursor = next;
    }
    if let Some(day) = intensification_start {
        phases.push(phase(PhaseKind::Intensification, day, build_end));
    }
    if taper_days > 0 {
        phases.push(phase(PhaseKind::Taper, taper_start, event.on));
    }
    phases
}
