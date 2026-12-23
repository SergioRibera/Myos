//! Weekly reference volume ranges per muscle (versioned).
//!
//! A range has three numbers in set equivalents per week, counted the way
//! [`crate::load`] counts them (secondary movers at half): the **min**
//! below which progress for the goal is unlikely, the **target** in the
//! middle of the productive range, and the **upper** past which extra sets
//! tend to add little. The upper bound is an efficiency line, never a
//! danger line.
//!
//! Every number belongs to a version of the range model ([`RangeModel`]),
//! derived and cited in `docs/science/volume-ranges.md`. Changing one needs
//! a new version so earlier findings can be explained with the numbers that
//! produced them.
//!
//! Resolution order: the base table (goal × level, tier A), scaled by the
//! muscle's [`Tier`]; age ≥ 65 lowers the upper bound; a user or
//! professional [`RangeOverride`] replaces all of that; then the phase in
//! force scales it ([`ActivePhase`]).

use jiff::ToSpan;
use jiff::civil::Date;
use uuid::Uuid;

use crate::load::SetEquivalents;
use crate::muscle::Muscle;
use crate::plan::{Event, EventPriority, Multiplier, Phase, PhaseKind};
use crate::profile::{Goal, Level, Sex};
use crate::volume::DaySpan;

/// Version of the reference ranges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RangeModel {
    /// Goal × level table, four muscle tiers, phase multipliers, age ≥ 65
    /// upper × 0.8 (`docs/science/volume-ranges.md` §3). It predates
    /// [`Goal::Recomposition`]: no finding was produced for that goal with
    /// it, so it reads the goal the way [`Self::ReferenceV2`] does.
    ReferenceV1,
    /// Version 1 plus [`Goal::Recomposition`], which takes the Hypertrophy
    /// rows (`docs/science/volume-ranges.md` §3.6).
    #[default]
    ReferenceV2,
}

crate::codes!(RangeModel {
    ReferenceV1 = 1,
    ReferenceV2 = 2,
});

/// How directly the volume literature measured a muscle, which decides how
/// much of the base table applies to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// Prime movers measured directly in volume studies: the base table.
    A,
    /// Mostly fed by compound lifts: lower min and target.
    B,
    /// Trunk and grip, indirect work dominates: lower still.
    C,
    /// Optional (neck): never flagged as low.
    D,
}

crate::codes!(Tier {
    A = 1,
    B = 2,
    C = 3,
    D = 4,
});

/// Kind of evidence behind a number or a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Basis {
    /// Taken from meta-analyses, trials or position stands.
    Evidence,
    /// Myos's translation of evidence into a number.
    Derived,
    /// Coaching practice with no outcome trial behind it.
    Conventional,
}

crate::codes!(Basis {
    Evidence = 1,
    Derived = 2,
    Conventional = 3,
});

/// How sure the basis is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    /// Weak or indirect support.
    Low,
    /// Consistent but limited support.
    Moderate,
    /// Strong, consistent support.
    High,
}

crate::codes!(Confidence {
    Low = 1,
    Moderate = 2,
    High = 3,
});

impl Confidence {
    /// As a share, for stored suggestions: high 0.8, moderate 0.6, low 0.4.
    #[must_use]
    pub const fn share(self) -> crate::muscle::Share {
        let basis_points = match self {
            Self::High => 8_000,
            Self::Moderate => 6_000,
            Self::Low => 4_000,
        };
        match crate::muscle::Share::from_basis_points(basis_points) {
            Some(share) => share,
            None => crate::muscle::Share::HALF,
        }
    }

    /// One level lower (estimates are less certain); `Low` stays `Low`.
    #[must_use]
    pub const fn lowered(self) -> Self {
        match self {
            Self::High => Self::Moderate,
            Self::Moderate | Self::Low => Self::Low,
        }
    }
}

/// Where a muscle sits, for rules that treat the upper and lower body
/// apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Region {
    /// Arms, shoulders, chest, back above the waist, neck.
    Upper,
    /// Hips and legs.
    Lower,
    /// Abs, obliques, lower back.
    Trunk,
}

/// Region of `muscle`.
#[must_use]
pub const fn region(muscle: Muscle) -> Region {
    match muscle {
        Muscle::Neck
        | Muscle::Trapezius
        | Muscle::FrontDeltoids
        | Muscle::LateralDeltoids
        | Muscle::RearDeltoids
        | Muscle::Chest
        | Muscle::Biceps
        | Muscle::Triceps
        | Muscle::Forearms
        | Muscle::UpperBack => Region::Upper,
        Muscle::Abs | Muscle::Obliques | Muscle::LowerBack => Region::Trunk,
        Muscle::Glutes
        | Muscle::Abductors
        | Muscle::Adductors
        | Muscle::Quadriceps
        | Muscle::Hamstrings
        | Muscle::Calves
        | Muscle::Soleus => Region::Lower,
    }
}

/// Weekly volume range in thousandths of a set equivalent.
/// Invariant: `min ≤ target ≤ upper`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VolumeRange {
    min: u32,
    target: u32,
    upper: u32,
}

impl VolumeRange {
    /// From thousandths; `None` unless `min ≤ target ≤ upper`.
    #[must_use]
    pub const fn from_milli(min: u32, target: u32, upper: u32) -> Option<Self> {
        if min <= target && target <= upper {
            Some(Self { min, target, upper })
        } else {
            None
        }
    }

    /// Minimum effective volume.
    #[must_use]
    pub fn min(self) -> SetEquivalents {
        SetEquivalents::from_milli(i64::from(self.min))
    }

    /// Target volume.
    #[must_use]
    pub fn target(self) -> SetEquivalents {
        SetEquivalents::from_milli(i64::from(self.target))
    }

    /// Upper bound of the productive range.
    #[must_use]
    pub fn upper(self) -> SetEquivalents {
        SetEquivalents::from_milli(i64::from(self.upper))
    }

    /// `(min, target, upper)` in thousandths, for storage.
    #[must_use]
    pub const fn milli(self) -> (u32, u32, u32) {
        (self.min, self.target, self.upper)
    }

    /// Every bound scaled by its own factor (basis points), rounded to the
    /// nearest half set; the order is kept.
    fn scaled(self, min: u32, target: u32, upper: u32) -> Self {
        let upper = round_half(scale(self.upper, upper));
        let target = round_half(scale(self.target, target)).min(upper);
        let min = round_half(scale(self.min, min)).min(target);
        Self { min, target, upper }
    }
}

/// `value × factor / 10 000`.
fn scale(value: u32, basis_points: u32) -> u32 {
    let scaled = u64::from(value) * u64::from(basis_points) / 10_000;
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

/// Nearest half set (500 thousandths), halves rounded up.
const fn round_half(milli: u32) -> u32 {
    (milli.saturating_add(250) / 500) * 500
}

/// Who set an override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverrideAuthor {
    /// The user.
    User,
    /// A professional with access to the user's plan (their account id).
    Professional(Uuid),
}

/// A range set by hand for one muscle, goal and level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RangeOverride {
    /// Muscle.
    pub muscle: Muscle,
    /// Goal it applies to.
    pub goal: Goal,
    /// Level it applies to.
    pub level: Level,
    /// The range, before phase multipliers.
    pub range: VolumeRange,
    /// Who set it.
    pub author: OverrideAuthor,
}

/// Where a phase in force comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhaseSource {
    /// A phase of the plan.
    Plan,
    /// No phase, but an event close enough to taper for.
    Event,
    /// Nothing planned: ordinary training (accumulation).
    Default,
}

/// The phase in force over a span, with its volume multiplier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActivePhase {
    /// Kind.
    pub kind: PhaseKind,
    /// Extra volume multiplier on top of the kind's own (plan phases).
    pub volume: Multiplier,
    /// Where it comes from.
    pub source: PhaseSource,
}

impl ActivePhase {
    /// Ordinary training with nothing planned.
    pub const DEFAULT: Self = Self {
        kind: PhaseKind::Accumulation,
        volume: Multiplier::NEUTRAL,
        source: PhaseSource::Default,
    };

    /// Days before a high-priority event that taper (Bosquet et al. 2007:
    /// about two weeks).
    pub const HIGH_PRIORITY_TAPER_DAYS: i32 = 14;
    /// Days before a medium-priority event that taper.
    pub const MEDIUM_PRIORITY_TAPER_DAYS: i32 = 7;

    /// Phase in force on `day`: a plan phase covering it (the latest to
    /// start when several do), else a taper when a high-priority event is
    /// at most 14 days ahead or a medium one at most 7 (the event day
    /// included), else maintenance on the days of a trip, else ordinary
    /// training. Low-priority events and trips are never tapered for.
    #[must_use]
    pub fn on(day: Date, phases: &[Phase], events: &[Event]) -> Self {
        if let Some(phase) = phases
            .iter()
            .filter(|phase| phase.starts_on <= day && day <= phase.ends_on)
            .max_by_key(|phase| phase.starts_on)
        {
            return Self {
                kind: phase.kind,
                volume: phase.volume,
                source: PhaseSource::Plan,
            };
        }
        let tapers = events.iter().any(|event| {
            if !event.kind.peaks() {
                return false;
            }
            let window = match event.priority {
                EventPriority::High => Self::HIGH_PRIORITY_TAPER_DAYS,
                EventPriority::Medium => Self::MEDIUM_PRIORITY_TAPER_DAYS,
                EventPriority::Low => return false,
            };
            day <= event.on
                && day
                    .checked_add(window.days())
                    .is_ok_and(|last| event.on <= last)
        });
        if tapers {
            Self {
                kind: PhaseKind::Taper,
                volume: Multiplier::NEUTRAL,
                source: PhaseSource::Event,
            }
        } else if events
            .iter()
            .any(|event| !event.kind.peaks() && event.covers(day))
        {
            Self {
                kind: PhaseKind::Maintenance,
                volume: Multiplier::NEUTRAL,
                source: PhaseSource::Event,
            }
        } else {
            Self::DEFAULT
        }
    }

    /// Phase covering most days of `span` (the later one on a tie).
    #[must_use]
    pub fn over(span: DaySpan, phases: &[Phase], events: &[Event]) -> Self {
        let mut counts: Vec<(Self, u32, Date)> = Vec::new();
        let mut day = span.first();
        loop {
            let phase = Self::on(day, phases, events);
            match counts.iter_mut().find(|(seen, _, _)| *seen == phase) {
                Some(entry) => {
                    entry.1 += 1;
                    entry.2 = day;
                }
                None => counts.push((phase, 1, day)),
            }
            match day.tomorrow() {
                Ok(next) if next <= span.last() => day = next,
                _ => break,
            }
        }
        counts
            .into_iter()
            .max_by_key(|&(_, count, last)| (count, last))
            .map_or(Self::DEFAULT, |(phase, _, _)| phase)
    }
}

/// What the range of a muscle depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RangeInputs {
    /// Goal.
    pub goal: Goal,
    /// Level.
    pub level: Level,
    /// Age in years on the evaluated week, when known.
    pub age: Option<u16>,
    /// Sex, only to show the cycle note.
    pub sex: Option<Sex>,
    /// Phase in force.
    pub phase: ActivePhase,
}

/// Where a resolved range comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RangeSource {
    /// The reference model.
    Reference(RangeModel),
    /// An override.
    Override(OverrideAuthor),
}

/// Explanation shown next to a range ("¿por qué?"). Stable codes; the UI
/// localizes each one with the range's numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RangeNote {
    /// Where ranges come from: hard sets per muscle per week, secondary at
    /// half; individual needs vary.
    General,
    /// The muscle is mostly worked by other exercises (tiers B and C).
    Indirect,
    /// Neck training is optional; no target.
    Neck,
    /// Calibration: ranges are not compared yet.
    Calibration,
    /// Deload week: about half the sets, same days, easier effort.
    Deload,
    /// Taper: about half the sets, loads and days kept.
    Taper,
    /// Maintenance: about a third of the usual volume, heavy.
    Maintenance,
    /// Intensification: heavier loads, less volume.
    Intensification,
    /// Strength: gains level off quickly with more sets; frequency helps
    /// more.
    StrengthVolume,
    /// Performance: sport training load is not counted here.
    Performance,
    /// Endurance: upper body sits at the health floor.
    EnduranceUpperBody,
    /// 65 or older: same minimums, a couple of reps short of failure,
    /// balance work.
    OlderAdults,
    /// Cycle phase does not change the ranges.
    Cycle,
    /// Set by the user.
    SetByUser,
    /// Set by a professional.
    SetByProfessional,
    /// Recomposition: the muscle-gain sets, with a small energy deficit and
    /// a high protein intake.
    Recomposition,
}

crate::codes!(RangeNote {
    General = 1,
    Indirect = 2,
    Neck = 3,
    Calibration = 4,
    Deload = 5,
    Taper = 6,
    Maintenance = 7,
    Intensification = 8,
    StrengthVolume = 9,
    Performance = 10,
    EnduranceUpperBody = 11,
    OlderAdults = 12,
    Cycle = 13,
    SetByUser = 14,
    SetByProfessional = 15,
    Recomposition = 16,
});

/// A muscle's range for one week, with its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRange {
    /// Muscle.
    pub muscle: Muscle,
    /// Range after every adjustment.
    pub range: VolumeRange,
    /// Range before the phase (what accumulation would use).
    pub base: VolumeRange,
    /// Tier of the muscle.
    pub tier: Tier,
    /// Reference or override.
    pub source: RangeSource,
    /// Phase applied.
    pub phase: ActivePhase,
    /// Explanations for the range screen, in display order.
    pub notes: Vec<RangeNote>,
}

/// Age from which the older-adult adjustment applies.
pub const OLDER_ADULT_AGE: u16 = 65;

/// Base table (tier A, thousandths): `[min, target, upper]` per level.
const fn base_milli(goal: Goal, level: Level) -> [u32; 3] {
    let row: [[u32; 3]; 3] = match goal {
        // Recomposition trains for muscle gain; the deficit limits the
        // gain, not the sets that drive it (volume-ranges.md §3.6).
        Goal::Hypertrophy | Goal::Recomposition => [[6, 10, 16], [8, 14, 22], [10, 16, 26]],
        Goal::Strength => [[4, 6, 12], [5, 8, 14], [6, 10, 16]],
        Goal::FatLoss => [[6, 10, 14], [8, 12, 18], [10, 14, 20]],
        Goal::Health => [[4, 6, 14], [4, 6, 14], [4, 6, 14]],
        Goal::Endurance => [[2, 4, 10], [3, 6, 10], [4, 6, 12]],
        Goal::Performance => [[4, 8, 12], [6, 10, 16], [6, 10, 18]],
    };
    let [min, target, upper] = row[level as usize];
    [min * 1_000, target * 1_000, upper * 1_000]
}

/// Tier factors (basis points) on `[min, target, upper]`.
const fn tier_factors(muscle: Muscle, tier: Tier) -> [u32; 3] {
    match tier {
        Tier::A => [10_000, 10_000, 10_000],
        Tier::B => [5_000, 7_000, 10_000],
        // Erector-loading lifts are the most fatiguing: a lower upper.
        Tier::C if matches!(muscle, Muscle::LowerBack) => [3_000, 5_000, 6_000],
        Tier::C => [3_000, 5_000, 8_000],
        // Neck: no min or target; the upper of tier C.
        Tier::D => [0, 0, 8_000],
    }
}

/// The volume a phase kind aims at, as a share of ordinary training
/// (its target factor); `None` for maintenance, which keeps a floor per
/// muscle instead of a share.
#[must_use]
pub const fn phase_volume(kind: PhaseKind) -> Option<Multiplier> {
    match kind {
        PhaseKind::Maintenance => None,
        PhaseKind::Calibration
        | PhaseKind::Accumulation
        | PhaseKind::Intensification
        | PhaseKind::Deload
        | PhaseKind::Taper => {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "phase factors are at most 10 000 basis points"
            )]
            let target = phase_factors(kind)[1] as u16;
            Multiplier::from_basis_points(target)
        }
    }
}

/// Phase factors (basis points) on `[min, target, upper]`, for the kinds
/// that scale (Maintenance sets a floor instead).
const fn phase_factors(kind: PhaseKind) -> [u32; 3] {
    match kind {
        PhaseKind::Calibration | PhaseKind::Accumulation | PhaseKind::Maintenance => {
            [10_000, 10_000, 10_000]
        }
        PhaseKind::Intensification => [7_000, 7_500, 8_500],
        PhaseKind::Deload | PhaseKind::Taper => [0, 5_000, 6_000],
    }
}

/// Upper bound factor (basis points) from age 65.
const OLDER_ADULT_UPPER: u32 = 8_000;
/// Share of the accumulation target kept in maintenance (basis points).
const MAINTENANCE_SHARE: u32 = 3_300;
/// Maintenance floor for a tier A muscle (thousandths): one hard session
/// of about two sets; twice that from age 65.
const MAINTENANCE_FLOOR: u32 = 2_000;

impl RangeModel {
    /// The oldest model with the same numbers for every goal both know.
    /// A version that only adds a goal keeps its predecessor's numbers, so
    /// suggestion dedupe compares this instead of the version: updating the
    /// app alone never brings back an answered suggestion.
    #[must_use]
    pub const fn numbers(self) -> Self {
        match self {
            Self::ReferenceV1 | Self::ReferenceV2 => Self::ReferenceV1,
        }
    }

    /// Tier of `muscle`.
    #[must_use]
    pub const fn tier(self, muscle: Muscle) -> Tier {
        match self {
            Self::ReferenceV1 | Self::ReferenceV2 => match muscle {
                Muscle::Chest
                | Muscle::UpperBack
                | Muscle::Quadriceps
                | Muscle::Hamstrings
                | Muscle::Glutes
                | Muscle::Biceps
                | Muscle::Triceps => Tier::A,
                Muscle::FrontDeltoids
                | Muscle::LateralDeltoids
                | Muscle::RearDeltoids
                | Muscle::Trapezius
                | Muscle::Calves
                | Muscle::Soleus
                | Muscle::Abductors
                | Muscle::Adductors => Tier::B,
                Muscle::Abs | Muscle::Obliques | Muscle::LowerBack | Muscle::Forearms => Tier::C,
                Muscle::Neck => Tier::D,
            },
        }
    }

    /// Reference range of `muscle` before the phase: base table × tier,
    /// with the older-adult upper bound.
    #[must_use]
    pub fn reference(self, muscle: Muscle, inputs: &RangeInputs) -> VolumeRange {
        match self {
            Self::ReferenceV1 | Self::ReferenceV2 => {
                // Endurance: only the lower body takes the strength-like
                // row; the upper body sits at the health floor.
                let goal = if inputs.goal == Goal::Endurance && region(muscle) != Region::Lower {
                    Goal::Health
                } else {
                    inputs.goal
                };
                let [min, target, upper] = base_milli(goal, inputs.level);
                let [f_min, f_target, f_upper] = tier_factors(muscle, self.tier(muscle));
                let range = VolumeRange { min, target, upper }.scaled(f_min, f_target, f_upper);
                if inputs.age.is_some_and(|age| age >= OLDER_ADULT_AGE) {
                    range.scaled(10_000, 10_000, OLDER_ADULT_UPPER)
                } else {
                    range
                }
            }
        }
    }

    /// Range of `muscle` for the week: the override for the goal and level
    /// if there is one, else the reference; then the phase.
    #[must_use]
    pub fn resolve(
        self,
        muscle: Muscle,
        inputs: &RangeInputs,
        overrides: &[RangeOverride],
    ) -> ResolvedRange {
        let tier = self.tier(muscle);
        let found = overrides.iter().find(|entry| {
            entry.muscle == muscle && entry.goal == inputs.goal && entry.level == inputs.level
        });
        let (base, source) = found.map_or_else(
            || (self.reference(muscle, inputs), RangeSource::Reference(self)),
            |entry| (entry.range, RangeSource::Override(entry.author)),
        );
        let range = self.apply_phase(muscle, tier, base, inputs);
        ResolvedRange {
            muscle,
            range,
            base,
            tier,
            source,
            phase: inputs.phase,
            notes: notes(muscle, tier, source, inputs),
        }
    }

    fn apply_phase(
        self,
        muscle: Muscle,
        tier: Tier,
        base: VolumeRange,
        inputs: &RangeInputs,
    ) -> VolumeRange {
        let phase = inputs.phase;
        let shaped = match phase.kind {
            PhaseKind::Maintenance => {
                let older = inputs.age.is_some_and(|age| age >= OLDER_ADULT_AGE);
                let floor = if older {
                    MAINTENANCE_FLOOR * 2
                } else {
                    MAINTENANCE_FLOOR
                };
                let [tier_min, _, _] = tier_factors(muscle, tier);
                let floor =
                    round_half(scale(floor, tier_min).max(scale(base.target, MAINTENANCE_SHARE)))
                        .min(base.upper);
                // Tier D keeps no floor.
                let floor = if tier == Tier::D { 0 } else { floor };
                VolumeRange {
                    min: floor,
                    target: floor,
                    upper: base.upper,
                }
            }
            PhaseKind::Calibration
            | PhaseKind::Accumulation
            | PhaseKind::Intensification
            | PhaseKind::Deload
            | PhaseKind::Taper => {
                let [min, target, upper] = phase_factors(phase.kind);
                base.scaled(min, target, upper)
            }
        };
        let volume = u32::from(phase.volume.basis_points());
        match self {
            Self::ReferenceV1 | Self::ReferenceV2 if volume == 10_000 => shaped,
            Self::ReferenceV1 | Self::ReferenceV2 => shaped.scaled(volume, volume, volume),
        }
    }
}

fn notes(muscle: Muscle, tier: Tier, source: RangeSource, inputs: &RangeInputs) -> Vec<RangeNote> {
    let mut notes = vec![RangeNote::General];
    match tier {
        Tier::A => {}
        Tier::B | Tier::C => notes.push(RangeNote::Indirect),
        Tier::D => notes.push(RangeNote::Neck),
    }
    match source {
        RangeSource::Reference(_) => {}
        RangeSource::Override(OverrideAuthor::User) => notes.push(RangeNote::SetByUser),
        RangeSource::Override(OverrideAuthor::Professional(_)) => {
            notes.push(RangeNote::SetByProfessional);
        }
    }
    match inputs.phase.kind {
        PhaseKind::Accumulation => {}
        PhaseKind::Calibration => notes.push(RangeNote::Calibration),
        PhaseKind::Deload => notes.push(RangeNote::Deload),
        PhaseKind::Taper => notes.push(RangeNote::Taper),
        PhaseKind::Maintenance => notes.push(RangeNote::Maintenance),
        PhaseKind::Intensification => notes.push(RangeNote::Intensification),
    }
    match inputs.goal {
        Goal::Strength => notes.push(RangeNote::StrengthVolume),
        Goal::Performance => notes.push(RangeNote::Performance),
        Goal::Endurance if region(muscle) != Region::Lower => {
            notes.push(RangeNote::EnduranceUpperBody);
        }
        Goal::Recomposition => notes.push(RangeNote::Recomposition),
        Goal::Endurance | Goal::Hypertrophy | Goal::FatLoss | Goal::Health => {}
    }
    if inputs.age.is_some_and(|age| age >= OLDER_ADULT_AGE) {
        notes.push(RangeNote::OlderAdults);
    }
    if inputs.sex == Some(Sex::Female) {
        notes.push(RangeNote::Cycle);
    }
    notes
}

/// Age on `day` counted by year, the way the profile keeps it.
#[must_use]
pub fn age_on(birth_year: Option<i16>, day: Date) -> Option<u16> {
    let years = i32::from(day.year()) - i32::from(birth_year?);
    u16::try_from(years).ok()
}
