//! The rules.

use std::collections::{BTreeMap, BTreeSet};

use jiff::ToSpan;
use jiff::civil::Date;

use super::finding::{
    Analysis, AsymmetryMeasure, BalancePair, Explanation, Finding, Input, InputKey, Rule, Status,
    Subject,
};
use crate::code::Code;
use crate::exercise::{ExerciseId, ExerciseLookup, Modality};
use crate::load::SetEquivalents;
use crate::movement::MovementPattern;
use crate::muscle::Muscle;
use crate::plan::{Event, Phase, PhaseKind};
use crate::profile::{Goal, Level, Sex};
use crate::ranges::{
    ActivePhase, Basis, Confidence, OverrideAuthor, PhaseSource, RangeInputs, RangeModel,
    RangeOverride, RangeSource, ResolvedRange, Tier, age_on,
};
use crate::session::{Session, SetKind, Side};
use crate::strength::OneRepMax;
use crate::volume::{DaySpan, VolumeReport};
use crate::wellbeing::{DayAvailability, capacity_days};

/// Weeks with training among the four before the evaluated one needed
/// before any finding (cold start).
pub const ACTIVE_WEEKS_FOR_RANGES: u8 = 2;
/// Weeks with training among the four of a balance window (the evaluated
/// one and three before) needed by the balance and asymmetry rules.
pub const ACTIVE_WEEKS_FOR_BALANCE: u8 = 3;
/// Set equivalents of one muscle in one session past which more add little
/// detectable growth (Remmert et al. 2026).
pub const SESSION_CEILING: f64 = 11.0;
/// Hard sets of one lift in a session past which strength gains little.
pub const STRENGTH_SETS_PER_SESSION: u16 = 3;

/// Weeks before the evaluated one that the analysis reads.
const HISTORY_WEEKS: i64 = 4;
/// Balance and asymmetry windows: the evaluated week and three before.
const WINDOW_WEEKS: i64 = 4;
const EXCESS_WELL_ABOVE: f64 = 1.25;
const SPIKE_FACTOR: f64 = 1.5;
const LEFT_RIGHT_VOLUME: f64 = 0.10;
const LEFT_RIGHT_ONE_REP_MAX: f64 = 0.15;
/// Unilateral set equivalents (both sides) a volume asymmetry needs.
const LEFT_RIGHT_MIN_VOLUME: f64 = 4.0;
/// Vertical push sets over four weeks a vertical balance needs.
const VERTICAL_MIN_SETS: f64 = 4.0;
const TAPER_LOAD_DROP: f64 = 0.9;
const DELOAD_AFTER_WEEKS: i64 = 6;
/// RIR at or below which a set counts as hard.
const HARD_SET_RIR: f64 = 3.0;
/// Low-capacity days (a reduced day counts half) from which deficit and
/// frequency findings lose a confidence level.
pub const CAPACITY_SOFTEN_DAYS: f64 = 2.0;
/// Low-capacity days from which they are not raised at all: a week mostly
/// at low capacity is not a deficit.
pub const CAPACITY_SKIP_DAYS: f64 = 4.0;
/// Drop in mean reps in reserve at the same or a lighter load that counts
/// as effort rising.
const EFFORT_RISE_RIR: f64 = 1.0;
/// Sets with an effort rating a lift needs in each window to be compared.
const EFFORT_MIN_SETS: usize = 2;

/// Per session (day, start): volume per muscle and side, and hard sets per
/// main lift and side.
type SessionTallies =
    BTreeMap<(Date, i64), (BTreeMap<Muscle, SideLoad>, BTreeMap<ExerciseId, SideSets>)>;

/// Best 1RM estimate of one side of a lift and the sessions (day, start)
/// that estimated it.
type SideBest = (f64, BTreeSet<(Date, i64)>);

/// Load of one muscle in one session: bilateral sets credit both sides.
#[derive(Debug, Clone, Copy, Default)]
struct SideLoad {
    left: f64,
    right: f64,
}

impl SideLoad {
    fn credit(&mut self, side: Side, amount: f64) {
        match side {
            Side::Both => {
                self.left += amount;
                self.right += amount;
            }
            Side::Left => self.left += amount,
            Side::Right => self.right += amount,
        }
    }

    /// The muscle as a whole: the mean of both sides, as weekly volume.
    const fn total(self) -> f64 {
        f64::midpoint(self.left, self.right)
    }
}

/// Hard sets of one lift in one session by side.
#[derive(Debug, Clone, Copy, Default)]
struct SideSets {
    both: u16,
    left: u16,
    right: u16,
}

impl SideSets {
    const fn add(&mut self, side: Side) {
        let slot = match side {
            Side::Both => &mut self.both,
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        };
        *slot = slot.saturating_add(1);
    }

    /// Sets of the lift: a left and a right set are one set of work for
    /// each side, so the busier side counts.
    const fn total(self) -> u16 {
        let busier = if self.left > self.right {
            self.left
        } else {
            self.right
        };
        self.both.saturating_add(busier)
    }
}

/// Everything the analysis of one week reads.
#[derive(Debug, Clone, Copy)]
pub struct AnalysisInput<'a, L: ExerciseLookup + ?Sized> {
    /// Volume of the evaluated ISO week.
    pub week: &'a VolumeReport,
    /// Volume of the weeks before it, any order; only the four before
    /// count, missing weeks count as untrained.
    pub previous: &'a [VolumeReport],
    /// Sessions of the evaluated week and the four before (others are
    /// ignored): per-session, side and movement-pattern rules read them.
    pub sessions: &'a [Session],
    /// Exercise lookup for those sessions.
    pub exercises: &'a L,
    /// Goal and level in force; `None` when the user set none.
    pub goal: Option<(Goal, Level)>,
    /// Birth year, for the age adjustments.
    pub birth_year: Option<i16>,
    /// Sex, for the cycle note on ranges.
    pub sex: Option<Sex>,
    /// Plan phases around the week.
    pub phases: &'a [Phase],
    /// Plan events around the week.
    pub events: &'a [Event],
    /// Range overrides.
    pub overrides: &'a [RangeOverride],
    /// Range model.
    pub model: RangeModel,
    /// Today, to tell a finished week from one in progress.
    pub today: Date,
    /// Training availability of the days of the evaluated week that have a
    /// check-in (others count as usual). Findings are stored and synced
    /// with the training data, so pass only availability that may travel
    /// with it: cycle-derived capacity is applied on the device afterwards
    /// with [`adjust_for_capacity`].
    pub availability: &'a [DayAvailability],
    /// Whether rising effort at the same loads proposes an earlier deload
    /// ([`Rule::EffortRising`]); the user's `Preferences::effort_deload`.
    pub effort_deload: bool,
}

/// What the low-capacity days of a week do to its deficit and frequency
/// findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityOutcome {
    /// Fewer than [`CAPACITY_SOFTEN_DAYS`] day-equivalents: nothing.
    Usual,
    /// Softened, with the days counted.
    Softened {
        /// Low-capacity days.
        low: u16,
        /// Reduced-capacity days (half a day each).
        reduced: u16,
    },
    /// [`CAPACITY_SKIP_DAYS`] or more: not raised.
    Skipped,
}

/// [`CapacityOutcome`] of the days of `availability` that fall in `week`.
#[must_use]
pub fn capacity_outcome(week: DaySpan, availability: &[DayAvailability]) -> CapacityOutcome {
    let days: Vec<DayAvailability> = availability
        .iter()
        .filter(|day| week.contains(day.day))
        .cloned()
        .collect();
    let (low, reduced) = capacity_days(&days);
    let weight = f64::from(low) + f64::from(reduced) / 2.0;
    if weight >= CAPACITY_SKIP_DAYS {
        CapacityOutcome::Skipped
    } else if weight >= CAPACITY_SOFTEN_DAYS {
        CapacityOutcome::Softened { low, reduced }
    } else {
        CapacityOutcome::Usual
    }
}

/// Findings of `week` adjusted for its low-capacity days.
///
/// A day the user reported as hard is not a missed day. Deficit and
/// frequency findings are
/// softened (one confidence level lower, no notification unless still
/// allowed, the day counts as inputs) from [`CAPACITY_SOFTEN_DAYS`]
/// day-equivalents and dropped from [`CAPACITY_SKIP_DAYS`]; others pass.
///
/// Applying it again with more days (the cycle part a device adds on top of
/// the check-ins it stored) moves a finding to the stronger outcome without
/// lowering its confidence twice: the stored counts are replaced.
#[must_use]
pub fn adjust_for_capacity(
    findings: Vec<Finding>,
    week: DaySpan,
    availability: &[DayAvailability],
) -> Vec<Finding> {
    let outcome = capacity_outcome(week, availability);
    let (low, reduced) = match outcome {
        CapacityOutcome::Usual => return findings,
        CapacityOutcome::Skipped => (0, 0),
        CapacityOutcome::Softened { low, reduced } => (low, reduced),
    };
    let skipped = outcome == CapacityOutcome::Skipped;
    findings
        .into_iter()
        .filter_map(|mut finding| {
            if !finding.rule.counts_capacity() {
                return Some(finding);
            }
            if skipped {
                return None;
            }
            let softened = finding.input(InputKey::LowCapacityDays).is_some();
            finding.inputs.retain(|input| {
                !matches!(
                    input.key,
                    InputKey::LowCapacityDays | InputKey::ReducedCapacityDays
                )
            });
            if !softened {
                finding.confidence = finding.confidence.lowered();
                finding.notify = may_notify(finding.rule, finding.basis, finding.confidence);
            }
            finding
                .inputs
                .push(input(InputKey::LowCapacityDays, i64::from(low)));
            finding
                .inputs
                .push(input(InputKey::ReducedCapacityDays, i64::from(reduced)));
            finding.inputs.sort_by_key(|input| input.key);
            Some(finding)
        })
        .collect()
}

/// Analyze the evaluated week.
#[must_use]
pub fn analyze<L: ExerciseLookup + ?Sized>(input: &AnalysisInput<'_, L>) -> Analysis {
    let span = input.week.span;
    let phase = ActivePhase::over(span, input.phases, input.events);
    let mut analysis = Analysis {
        week: span,
        complete: input.today > span.last(),
        model: input.week.model,
        ranges_model: input.model,
        goal: input.goal,
        phase,
        status: Status::Ready,
        ranges: Vec::new(),
        findings: Vec::new(),
    };
    let Some((goal, level)) = input.goal else {
        analysis.status = Status::NoGoal;
        return analysis;
    };
    let context = Context::new(input, goal, level, phase);
    analysis.ranges = Muscle::ALL
        .into_iter()
        .map(|muscle| context.range(muscle, span, phase))
        .collect();
    if phase.kind == PhaseKind::Calibration {
        analysis.status = Status::Calibrating;
        return analysis;
    }
    let active = context.active_previous_weeks();
    if active < ACTIVE_WEEKS_FOR_RANGES || input.week.counted_sets == 0 {
        analysis.status = Status::ColdStart {
            active_weeks: active,
            needed: ACTIVE_WEEKS_FOR_RANGES,
        };
        return analysis;
    }
    let mut findings = Vec::new();
    context.volume_rules(&analysis.ranges, analysis.complete, &mut findings);
    context.balance_rules(&analysis.ranges, &mut findings);
    context.session_rules(analysis.complete, &mut findings);
    context.plan_rules(&mut findings);
    context.effort_rule(&mut findings);
    let findings = context.apply_capacity(findings);
    let mut findings = findings;
    findings.sort_by_key(|finding| (finding.rule, finding.subject));
    analysis.findings = findings;
    analysis
}

/// Reps in reserve of the rated sets of a lift and its heaviest load (kg).
type EffortWindow = (Vec<f64>, f64);

/// What every rule shares.
struct Context<'a, L: ExerciseLookup + ?Sized> {
    input: &'a AnalysisInput<'a, L>,
    goal: Goal,
    level: Level,
    phase: ActivePhase,
    /// Reports of the four weeks before, most recent first (`None` when
    /// absent).
    previous: [Option<&'a VolumeReport>; 4],
}

fn to_milli(value: f64) -> i64 {
    // Volumes are small: far inside i64.
    #[expect(clippy::cast_possible_truncation, reason = "bounded domain values")]
    let milli = (value * 1_000.0).round() as i64;
    milli
}

fn basis_points(ratio: f64) -> i64 {
    #[expect(clippy::cast_possible_truncation, reason = "bounded ratios")]
    let points = (ratio * 10_000.0).round() as i64;
    points
}

fn count(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// The week `weeks` before `span` (a whole week of the user's), on the
/// same start day.
fn week_back(span: DaySpan, weeks: i64) -> Option<DaySpan> {
    let first = span.first().checked_sub((weeks * 7).days()).ok()?;
    Some(DaySpan::week_of(first, span.first().weekday()))
}

/// Notification policy: the rule allows it, the basis is evidence or
/// derived, and confidence is at least moderate.
const fn may_notify(rule: Rule, basis: Basis, confidence: Confidence) -> bool {
    rule.may_notify()
        && !matches!(basis, Basis::Conventional)
        && !matches!(confidence, Confidence::Low)
}

struct Draft {
    rule: Rule,
    subject: Subject,
    basis: Basis,
    confidence: Confidence,
    /// Estimated part of the numbers, and their total.
    estimated: (f64, f64),
    band: u8,
    explanation: Explanation,
    inputs: Vec<Input>,
}

impl Draft {
    fn finish(self) -> Finding {
        let (estimated, total) = self.estimated;
        let is_estimated = estimated > 0.0;
        // Key order: the order storage keeps them in.
        let mut inputs = self.inputs;
        inputs.sort_by_key(|input| input.key);
        let confidence = if is_estimated && estimated * 2.0 >= total {
            self.confidence.lowered()
        } else {
            self.confidence
        };
        Finding {
            rule: self.rule,
            rule_version: self.rule.version(),
            kind: self.rule.kind(),
            subject: self.subject,
            basis: self.basis,
            confidence,
            estimated: is_estimated,
            notify: may_notify(self.rule, self.basis, confidence),
            band: self.band,
            explanation: self.explanation,
            inputs,
        }
    }
}

const fn input(key: InputKey, value: i64) -> Input {
    Input { key, value }
}

const fn range_source(source: RangeSource) -> i64 {
    match source {
        RangeSource::Reference(_) => 0,
        RangeSource::Override(OverrideAuthor::User) => 1,
        RangeSource::Override(OverrideAuthor::Professional(_)) => 2,
    }
}

impl<'a, L: ExerciseLookup + ?Sized> Context<'a, L> {
    fn new(input: &'a AnalysisInput<'a, L>, goal: Goal, level: Level, phase: ActivePhase) -> Self {
        let span = input.week.span;
        let mut previous = [None; 4];
        for (slot, weeks) in previous.iter_mut().zip(1..=HISTORY_WEEKS) {
            if let Some(back) = week_back(span, weeks) {
                *slot = input.previous.iter().find(|report| report.span == back);
            }
        }
        Self {
            input,
            goal,
            level,
            phase,
            previous,
        }
    }

    fn range_inputs(&self, day: Date, phase: ActivePhase) -> RangeInputs {
        RangeInputs {
            goal: self.goal,
            level: self.level,
            age: age_on(self.input.birth_year, day),
            sex: self.input.sex,
            phase,
        }
    }

    fn range(&self, muscle: Muscle, span: DaySpan, phase: ActivePhase) -> ResolvedRange {
        self.input.model.resolve(
            muscle,
            &self.range_inputs(span.first(), phase),
            self.input.overrides,
        )
    }

    fn active_previous_weeks(&self) -> u8 {
        let active = self
            .previous
            .iter()
            .flatten()
            .filter(|report| report.counted_sets > 0)
            .count();
        u8::try_from(active).unwrap_or(u8::MAX)
    }

    /// Reports of the balance window: the evaluated week and three before.
    fn window(&self) -> impl Iterator<Item = &'a VolumeReport> + '_ {
        std::iter::once(self.input.week).chain(
            self.previous
                .iter()
                .take(usize::try_from(WINDOW_WEEKS - 1).unwrap_or(0))
                .flatten()
                .copied(),
        )
    }

    /// The day the user's weeks start on: the evaluated week's first.
    fn week_start(&self) -> jiff::civil::Weekday {
        self.input.week.span.first().weekday()
    }

    fn window_span(&self) -> Option<DaySpan> {
        let first = week_back(self.input.week.span, WINDOW_WEEKS - 1)?;
        DaySpan::new(first.first(), self.input.week.span.last())
    }

    fn history_span(&self) -> Option<DaySpan> {
        let first = week_back(self.input.week.span, HISTORY_WEEKS)?;
        DaySpan::new(first.first(), self.input.week.span.last())
    }

    fn previous_phase(&self) -> Option<ActivePhase> {
        let back = week_back(self.input.week.span, 1)?;
        Some(ActivePhase::over(
            back,
            self.input.phases,
            self.input.events,
        ))
    }

    fn base_inputs(&self, range: &ResolvedRange, volume: f64, estimated: f64) -> Vec<Input> {
        let (min, target, upper) = range.range.milli();
        vec![
            input(InputKey::WeekVolume, to_milli(volume)),
            input(InputKey::EstimatedVolume, to_milli(estimated)),
            input(InputKey::RangeMin, i64::from(min)),
            input(InputKey::RangeTarget, i64::from(target)),
            input(InputKey::RangeUpper, i64::from(upper)),
            input(InputKey::Goal, i64::from(self.goal.code())),
            input(InputKey::Level, i64::from(self.level.code())),
            input(InputKey::Phase, i64::from(self.phase.kind.code())),
            input(InputKey::Tier, i64::from(range.tier.code())),
            input(InputKey::RangeSource, range_source(range.source)),
        ]
    }

    /// Evidence behind the minimum of `range`.
    const fn min_basis(&self, range: &ResolvedRange) -> (Basis, Confidence) {
        match (range.source, range.tier) {
            (RangeSource::Override(OverrideAuthor::Professional(_)), _) => {
                (Basis::Derived, Confidence::Moderate)
            }
            (RangeSource::Override(OverrideAuthor::User), _) | (_, Tier::B | Tier::C | Tier::D) => {
                (Basis::Derived, Confidence::Low)
            }
            (RangeSource::Reference(_), Tier::A) => match self.goal {
                Goal::Health => (Basis::Evidence, Confidence::High),
                Goal::Hypertrophy | Goal::Strength => (Basis::Evidence, Confidence::Moderate),
                // Recomposition borrows the hypertrophy rows in a deficit:
                // derived, and as uncertain as fat loss.
                Goal::FatLoss | Goal::Endurance | Goal::Recomposition => {
                    (Basis::Derived, Confidence::Low)
                }
                Goal::Performance => (Basis::Conventional, Confidence::Low),
            },
        }
    }

    /// Below min, above upper, phase adherence and spikes.
    fn volume_rules(&self, ranges: &[ResolvedRange], complete: bool, out: &mut Vec<Finding>) {
        let week = self.input.week;
        let kind = self.phase.kind;
        let reduced = matches!(kind, PhaseKind::Deload | PhaseKind::Taper);
        let after_reduced = self
            .previous_phase()
            .is_some_and(|phase| matches!(phase.kind, PhaseKind::Deload | PhaseKind::Taper));
        for range in ranges {
            let muscle = range.muscle;
            let volume = week.volume.get(muscle).total().get();
            let estimated = week.estimated.get(muscle).total().get();
            let (min, upper) = (range.range.min().get(), range.range.upper().get());
            let base = self.base_inputs(range, volume, estimated);

            let skip_min = match kind {
                PhaseKind::Intensification => matches!(range.tier, Tier::B | Tier::C),
                PhaseKind::Deload | PhaseKind::Taper | PhaseKind::Calibration => true,
                PhaseKind::Accumulation | PhaseKind::Maintenance => false,
            };
            if complete && !skip_min && range.tier != Tier::D && min > 0.0 && volume < min {
                let (basis, confidence) = self.min_basis(range);
                let ratio = volume / min;
                let band = if ratio < 0.25 {
                    3
                } else if ratio < 0.5 {
                    2
                } else {
                    u8::from(ratio < 0.75)
                };
                let explanation = if range.tier == Tier::A {
                    Explanation::BelowMin {
                        muscle,
                        goal: self.goal,
                        volume: SetEquivalents::from_milli(to_milli(volume)),
                        min: range.range.min(),
                    }
                } else {
                    Explanation::BelowMinIndirect {
                        muscle,
                        volume: SetEquivalents::from_milli(to_milli(volume)),
                        min: range.range.min(),
                    }
                };
                out.push(
                    Draft {
                        rule: Rule::VolumeBelowMin,
                        subject: Subject::Muscle(muscle),
                        basis,
                        confidence,
                        estimated: (estimated, volume),
                        band,
                        explanation,
                        inputs: base.clone(),
                    }
                    .finish(),
                );
            }

            if volume <= upper || kind == PhaseKind::Maintenance {
                continue;
            }
            if reduced {
                let (basis, confidence) = if kind == PhaseKind::Taper {
                    (Basis::Evidence, Confidence::Moderate)
                } else {
                    (Basis::Conventional, Confidence::Low)
                };
                out.push(
                    Draft {
                        rule: Rule::PhaseVolumeAbove,
                        subject: Subject::Muscle(muscle),
                        basis,
                        confidence,
                        estimated: (estimated, volume),
                        band: 0,
                        explanation: Explanation::PhaseAboveUpper {
                            muscle,
                            phase: kind,
                            volume: SetEquivalents::from_milli(to_milli(volume)),
                            upper: range.range.upper(),
                        },
                        inputs: base,
                    }
                    .finish(),
                );
                continue;
            }
            out.push(self.excess(range, volume, estimated, base.clone()));
            if !after_reduced && let Some(spike) = self.spike(range, volume, estimated, base) {
                out.push(spike);
            }
        }
    }

    fn excess(
        &self,
        range: &ResolvedRange,
        volume: f64,
        estimated: f64,
        mut inputs: Vec<Input>,
    ) -> Finding {
        let muscle = range.muscle;
        let upper = range.range.upper().get();
        let well_above = volume > upper * EXCESS_WELL_ABOVE;
        // The week before, against its own range.
        let previous = self.previous[0].map(|report| {
            let phase = ActivePhase::over(report.span, self.input.phases, self.input.events);
            let range = self.range(muscle, report.span, phase);
            (
                report.volume.get(muscle).total().get(),
                range.range.upper().get(),
            )
        });
        let twice = well_above
            && previous.is_some_and(|(volume, upper)| volume > upper * EXCESS_WELL_ABOVE);
        let rounded = SetEquivalents::from_milli(to_milli(volume));
        if let (true, Some((previous, _))) = (twice, previous) {
            inputs.push(input(InputKey::PreviousVolume, to_milli(previous)));
            return Draft {
                rule: Rule::VolumeWellAboveUpper,
                subject: Subject::Muscle(muscle),
                basis: Basis::Derived,
                confidence: Confidence::Low,
                estimated: (estimated, volume),
                band: 1,
                explanation: Explanation::WellAboveUpper {
                    muscle,
                    volume: rounded,
                    previous: SetEquivalents::from_milli(to_milli(previous)),
                    upper: range.range.upper(),
                },
                inputs,
            }
            .finish();
        }
        let explanation = if self.goal == Goal::Strength {
            Explanation::StrengthAboveUpper {
                muscle,
                volume: rounded,
                upper: range.range.upper(),
            }
        } else {
            Explanation::AboveUpper {
                muscle,
                volume: rounded,
                upper: range.range.upper(),
            }
        };
        Draft {
            rule: Rule::VolumeAboveUpper,
            subject: Subject::Muscle(muscle),
            basis: Basis::Derived,
            confidence: Confidence::Moderate,
            estimated: (estimated, volume),
            band: u8::from(well_above),
            explanation,
            inputs,
        }
        .finish()
    }

    /// `volume > 1.5 × mean(previous active weeks)` while above the upper
    /// bound and with a mean at or above the minimum.
    fn spike(
        &self,
        range: &ResolvedRange,
        volume: f64,
        estimated: f64,
        mut inputs: Vec<Input>,
    ) -> Option<Finding> {
        let muscle = range.muscle;
        let previous: Vec<f64> = self
            .previous
            .iter()
            .flatten()
            .filter(|report| report.counted_sets > 0)
            .map(|report| report.volume.get(muscle).total().get())
            .collect();
        if previous.len() < usize::from(ACTIVE_WEEKS_FOR_RANGES) {
            return None;
        }
        #[expect(clippy::cast_precision_loss, reason = "at most four weeks")]
        let mean = previous.iter().sum::<f64>() / previous.len() as f64;
        if mean < range.range.min().get() || mean <= 0.0 || volume <= SPIKE_FACTOR * mean {
            return None;
        }
        let ratio = volume / mean;
        inputs.push(input(InputKey::BaselineMean, to_milli(mean)));
        inputs.push(input(
            InputKey::ActiveWeeks,
            i64::from(count(previous.len())),
        ));
        Some(
            Draft {
                rule: Rule::VolumeSpike,
                subject: Subject::Muscle(muscle),
                basis: Basis::Derived,
                confidence: Confidence::Low,
                estimated: (estimated, volume),
                band: if ratio > 3.0 {
                    2
                } else {
                    u8::from(ratio > 2.0)
                },
                explanation: Explanation::Spike {
                    muscle,
                    volume: SetEquivalents::from_milli(to_milli(volume)),
                    average: SetEquivalents::from_milli(to_milli(mean)),
                },
                inputs,
            }
            .finish(),
        )
    }

    /// Balance rules over the four-week window.
    fn balance_rules(&self, ranges: &[ResolvedRange], out: &mut Vec<Finding>) {
        if matches!(
            self.phase.kind,
            PhaseKind::Deload | PhaseKind::Taper | PhaseKind::Maintenance
        ) {
            return;
        }
        let window: Vec<&VolumeReport> = self.window().collect();
        let active = window
            .iter()
            .filter(|report| report.counted_sets > 0)
            .count();
        if active < usize::from(ACTIVE_WEEKS_FOR_BALANCE) {
            return;
        }
        let sum = |muscles: &[Muscle]| -> (f64, f64) {
            window
                .iter()
                .fold((0.0, 0.0), |(total, estimated), report| {
                    let week: f64 = muscles
                        .iter()
                        .map(|&m| report.volume.get(m).total().get())
                        .sum();
                    let est: f64 = muscles
                        .iter()
                        .map(|&m| report.estimated.get(m).total().get())
                        .sum();
                    (total + week, estimated + est)
                })
        };
        // A four-week window holds four weekly minimums.
        let window_min = |muscles: &[Muscle]| -> f64 {
            muscles
                .iter()
                .filter_map(|&m| ranges.iter().find(|range| range.muscle == m))
                .map(|range| range.range.min().get() * 4.0)
                .sum()
        };
        for (pair, short, long, threshold) in [
            (
                BalancePair::HorizontalPushPull,
                &[Muscle::UpperBack][..],
                &[Muscle::Chest][..],
                0.67,
            ),
            (
                BalancePair::Deltoids,
                &[Muscle::RearDeltoids][..],
                &[Muscle::FrontDeltoids][..],
                0.5,
            ),
            (
                BalancePair::QuadsHamstrings,
                &[Muscle::Hamstrings][..],
                &[Muscle::Quadriceps][..],
                0.5,
            ),
        ] {
            let (a, a_est) = sum(short);
            let (b, b_est) = sum(long);
            let above_min = a >= window_min(short) || b >= window_min(long);
            if a > 0.0 && b > 0.0 && above_min && a < threshold * b {
                out.push(Self::balance(pair, (a, a_est), (b, b_est), threshold));
            }
        }
        self.vertical_balance(out);
        // Trunk: one side untrained while the other reaches its minimum.
        let front = [Muscle::Abs, Muscle::Obliques];
        let back = [Muscle::LowerBack];
        let ((f, f_est), (b, b_est)) = (sum(&front), sum(&back));
        let one_sided = (f <= 0.0 && b > 0.0 && b >= window_min(&back))
            || (b <= 0.0 && f > 0.0 && f >= window_min(&front));
        if one_sided {
            // Side A is always the front (abs and obliques), side B the back.
            out.push(Self::balance(
                BalancePair::Trunk,
                (f, f_est),
                (b, b_est),
                0.0,
            ));
        }
        self.volume_asymmetry(out);
        self.one_rep_max_asymmetry(out);
    }

    fn balance(
        pair: BalancePair,
        (a, a_est): (f64, f64),
        (b, b_est): (f64, f64),
        threshold: f64,
    ) -> Finding {
        let ratio = if b > 0.0 { a / b } else { 0.0 };
        let relative = if threshold > 0.0 {
            ratio / threshold
        } else {
            0.0
        };
        let band = if relative >= 0.75 {
            0
        } else if relative >= 0.5 {
            1
        } else {
            2
        };
        let (a_milli, b_milli) = (to_milli(a), to_milli(b));
        let explanation = if pair == BalancePair::QuadsHamstrings {
            Explanation::QuadsHamstrings {
                hamstrings: SetEquivalents::from_milli(a_milli),
                quadriceps: SetEquivalents::from_milli(b_milli),
            }
        } else {
            Explanation::Balance {
                pair,
                a_volume: SetEquivalents::from_milli(a_milli),
                b_volume: SetEquivalents::from_milli(b_milli),
            }
        };
        let rule = match pair {
            BalancePair::HorizontalPushPull => Rule::BalanceHorizontalPushPull,
            BalancePair::Deltoids => Rule::BalanceDeltoids,
            BalancePair::VerticalPushPull => Rule::BalanceVerticalPushPull,
            BalancePair::QuadsHamstrings => Rule::BalanceQuadsHamstrings,
            BalancePair::Trunk => Rule::BalanceTrunk,
        };
        Draft {
            rule,
            subject: Subject::Pair(pair),
            basis: Basis::Conventional,
            confidence: Confidence::Low,
            estimated: (a_est + b_est, a + b),
            band,
            explanation,
            inputs: vec![
                input(InputKey::SideA, a_milli),
                input(InputKey::SideB, b_milli),
                input(InputKey::EstimatedVolume, to_milli(a_est + b_est)),
                input(InputKey::Ratio, basis_points(ratio)),
                input(InputKey::Threshold, basis_points(threshold)),
            ],
        }
        .finish()
    }

    /// Sets of counted resistance work in `span`: `(session, set, load)`
    /// with the exercise, never estimated (cardio, swimming) sets.
    fn resistance_sets(
        &self,
        span: DaySpan,
    ) -> impl Iterator<
        Item = (
            &'a Session,
            &'a crate::session::SetRecord,
            &'a crate::exercise::Exercise,
            SetEquivalents,
        ),
    > + '_ {
        let model = self.input.week.model;
        let exercises = self.input.exercises;
        self.input
            .sessions
            .iter()
            .filter(move |session| span.contains(session.day))
            .flat_map(|session| session.sets.iter().map(move |set| (session, set)))
            .filter_map(move |(session, set)| {
                let exercise = exercises.exercise(set.exercise)?;
                if !matches!(
                    exercise.modality,
                    Modality::Strength | Modality::Calisthenics
                ) {
                    return None;
                }
                // Intensity neutral: these rules count hard sets, not load.
                let load = model.set_load(set, exercise, None).ok()?;
                Some((session, set, exercise, load.base))
            })
    }

    fn vertical_balance(&self, out: &mut Vec<Finding>) {
        let Some(window) = self.window_span() else {
            return;
        };
        let (mut push, mut pull) = (0.0, 0.0);
        for (_, _, exercise, base) in self.resistance_sets(window) {
            if exercise.movement.contains(MovementPattern::VerticalPush) {
                push += base.get();
            }
            if exercise.movement.contains(MovementPattern::VerticalPull) {
                pull += base.get();
            }
        }
        let threshold = 0.67;
        if pull > 0.0 && push >= VERTICAL_MIN_SETS && pull < threshold * push {
            out.push(Self::balance(
                BalancePair::VerticalPushPull,
                (pull, 0.0),
                (push, 0.0),
                threshold,
            ));
        }
    }

    fn volume_asymmetry(&self, out: &mut Vec<Finding>) {
        let Some(window) = self.window_span() else {
            return;
        };
        // Per muscle: left, right, weeks with unilateral work.
        let mut sides: BTreeMap<Muscle, (f64, f64, BTreeSet<Date>)> = BTreeMap::new();
        for (session, set, exercise, base) in self.resistance_sets(window) {
            if set.side == Side::Both {
                continue;
            }
            let week = DaySpan::week_of(session.day, self.week_start()).first();
            for target in &exercise.targets {
                let amount = base.get() * target.share().get();
                if amount <= 0.0 {
                    continue;
                }
                let entry = sides.entry(target.muscle).or_default();
                match set.side {
                    Side::Left => entry.0 += amount,
                    Side::Right => entry.1 += amount,
                    Side::Both => {}
                }
                entry.2.insert(week);
            }
        }
        for (muscle, (left, right, weeks)) in sides {
            let larger = left.max(right);
            if left <= 0.0
                || right <= 0.0
                || left + right < LEFT_RIGHT_MIN_VOLUME
                || weeks.len() < 2
            {
                continue;
            }
            let difference = (left - right).abs() / larger;
            if difference > LEFT_RIGHT_VOLUME {
                out.push(Self::asymmetry(
                    Rule::AsymmetryVolume,
                    Subject::Muscle(muscle),
                    AsymmetryMeasure::Volume,
                    (to_milli(left), to_milli(right)),
                    difference,
                ));
            }
        }
    }

    fn one_rep_max_asymmetry(&self, out: &mut Vec<Finding>) {
        let Some(window) = self.window_span() else {
            return;
        };
        // Per exercise and side: best estimate and the sessions (day,
        // start) with one.
        let mut best: BTreeMap<(ExerciseId, bool), SideBest> = BTreeMap::new();
        for (session, set, _, _) in self.resistance_sets(window) {
            let left = match set.side {
                Side::Left => true,
                Side::Right => false,
                Side::Both => continue,
            };
            let Some(estimate) = OneRepMax::estimate(set) else {
                continue;
            };
            let entry = best
                .entry((set.exercise, left))
                .or_insert((0.0, BTreeSet::new()));
            entry.0 = entry.0.max(estimate.kg);
            entry
                .1
                .insert((session.day, session.started_at.as_millisecond()));
        }
        let exercises: BTreeSet<ExerciseId> = best.keys().map(|(id, _)| *id).collect();
        for exercise in exercises {
            let (Some(left), Some(right)) =
                (best.get(&(exercise, true)), best.get(&(exercise, false)))
            else {
                continue;
            };
            if left.1.len() < 2 || right.1.len() < 2 {
                continue;
            }
            let difference = (left.0 - right.0).abs() / left.0.max(right.0);
            if difference > LEFT_RIGHT_ONE_REP_MAX {
                // Grams, like the other loads.
                out.push(Self::asymmetry(
                    Rule::AsymmetryOneRepMax,
                    Subject::Exercise(exercise),
                    AsymmetryMeasure::OneRepMax,
                    (to_milli(left.0), to_milli(right.0)),
                    difference,
                ));
            }
        }
    }

    fn asymmetry(
        rule: Rule,
        subject: Subject,
        measure: AsymmetryMeasure,
        (left, right): (i64, i64),
        difference: f64,
    ) -> Finding {
        let percent = basis_points(difference);
        Draft {
            rule,
            subject,
            basis: Basis::Conventional,
            confidence: Confidence::Low,
            estimated: (0.0, 1.0),
            band: if difference >= 0.35 {
                2
            } else {
                u8::from(difference >= 0.2)
            },
            explanation: Explanation::LeftRight {
                measure,
                percent_bp: u16::try_from(percent).unwrap_or(u16::MAX),
            },
            inputs: vec![
                input(InputKey::Left, left),
                input(InputKey::Right, right),
                input(InputKey::DifferencePercent, percent),
                input(InputKey::Measure, i64::from(measure.code())),
            ],
        }
        .finish()
    }

    /// Per-session and weekly frequency hints.
    fn session_rules(&self, complete: bool, out: &mut Vec<Finding>) {
        let kind = self.phase.kind;
        if matches!(kind, PhaseKind::Deload | PhaseKind::Taper) {
            return;
        }
        let week = self.input.week.span;
        // Per session: volume per muscle, hard sets per exercise.
        let mut per_session: SessionTallies = BTreeMap::new();
        let mut days: BTreeSet<Date> = BTreeSet::new();
        let mut sessions_per_muscle: BTreeMap<Muscle, BTreeSet<(Date, i64)>> = BTreeMap::new();
        let mut sessions_per_lift: BTreeMap<ExerciseId, BTreeSet<(Date, i64)>> = BTreeMap::new();
        for (session, set, exercise, base) in self.resistance_sets(week) {
            let key = (session.day, session.started_at.as_millisecond());
            days.insert(session.day);
            let entry = per_session.entry(key).or_default();
            for target in &exercise.targets {
                let amount = base.get() * target.share().get();
                if amount > 0.0 {
                    entry
                        .0
                        .entry(target.muscle)
                        .or_default()
                        .credit(set.side, amount);
                    sessions_per_muscle
                        .entry(target.muscle)
                        .or_default()
                        .insert(key);
                }
            }
            let main_lift = exercise.movement.iter().any(MovementPattern::is_main_lift);
            if main_lift {
                sessions_per_lift
                    .entry(exercise.id)
                    .or_default()
                    .insert(key);
                let hard = set.kind != SetKind::Warmup
                    && set
                        .effort
                        .is_none_or(|effort| effort.reps_in_reserve() <= HARD_SET_RIR);
                if hard {
                    entry.1.entry(exercise.id).or_default().add(set.side);
                }
            }
        }
        if kind != PhaseKind::Maintenance {
            Self::session_ceiling(&per_session, out);
        }
        if self.goal == Goal::Strength && kind != PhaseKind::Maintenance {
            Self::strength_sets(&per_session, out);
            if complete {
                self.strength_frequency(&sessions_per_lift, out);
            }
        }
        if self.goal == Goal::Health && complete && days.len() < 2 {
            out.push(
                Draft {
                    rule: Rule::HealthFrequency,
                    subject: Subject::Week,
                    basis: Basis::Evidence,
                    confidence: Confidence::High,
                    estimated: (0.0, 1.0),
                    band: u8::from(days.is_empty()),
                    explanation: Explanation::HealthFrequency {
                        days: count(days.len()),
                    },
                    inputs: vec![input(InputKey::StrengthDays, i64::from(count(days.len())))],
                }
                .finish(),
            );
        }
        if matches!(self.goal, Goal::Hypertrophy | Goal::Recomposition)
            && complete
            && kind == PhaseKind::Accumulation
        {
            self.sessions_for_target(&sessions_per_muscle, out);
        }
    }

    fn session_ceiling(per_session: &SessionTallies, out: &mut Vec<Finding>) {
        let mut worst: BTreeMap<Muscle, f64> = BTreeMap::new();
        for (volumes, _) in per_session.values() {
            for (&muscle, volume) in volumes {
                let entry = worst.entry(muscle).or_default();
                *entry = entry.max(volume.total());
            }
        }
        for (muscle, volume) in worst {
            if volume > SESSION_CEILING {
                out.push(
                    Draft {
                        rule: Rule::SessionCeiling,
                        subject: Subject::Muscle(muscle),
                        basis: Basis::Evidence,
                        confidence: Confidence::Moderate,
                        estimated: (0.0, volume),
                        band: u8::from(volume > SESSION_CEILING * 1.5),
                        explanation: Explanation::SessionCeiling {
                            muscle,
                            volume: SetEquivalents::from_milli(to_milli(volume)),
                        },
                        inputs: vec![input(InputKey::SessionVolume, to_milli(volume))],
                    }
                    .finish(),
                );
            }
        }
    }

    fn strength_sets(per_session: &SessionTallies, out: &mut Vec<Finding>) {
        let mut worst: BTreeMap<ExerciseId, u16> = BTreeMap::new();
        for (_, sets) in per_session.values() {
            for (&exercise, hard) in sets {
                let entry = worst.entry(exercise).or_default();
                *entry = (*entry).max(hard.total());
            }
        }
        for (exercise, sets) in worst {
            if sets > STRENGTH_SETS_PER_SESSION {
                out.push(
                    Draft {
                        rule: Rule::StrengthSessionSets,
                        subject: Subject::Exercise(exercise),
                        basis: Basis::Evidence,
                        confidence: Confidence::Moderate,
                        estimated: (0.0, 1.0),
                        band: u8::from(sets > STRENGTH_SETS_PER_SESSION * 2),
                        explanation: Explanation::StrengthSessionSets { sets },
                        inputs: vec![input(InputKey::Sets, i64::from(sets))],
                    }
                    .finish(),
                );
            }
        }
    }

    /// A main lift trained once this week that is a regular lift: trained in
    /// at least three of the four window weeks.
    fn strength_frequency(
        &self,
        sessions_per_lift: &BTreeMap<ExerciseId, BTreeSet<(Date, i64)>>,
        out: &mut Vec<Finding>,
    ) {
        let Some(window) = self.window_span() else {
            return;
        };
        let mut weeks_per_lift: BTreeMap<ExerciseId, BTreeSet<Date>> = BTreeMap::new();
        for (session, _, exercise, _) in self.resistance_sets(window) {
            weeks_per_lift
                .entry(exercise.id)
                .or_default()
                .insert(DaySpan::week_of(session.day, self.week_start()).first());
        }
        for (exercise, sessions) in sessions_per_lift {
            let regular = weeks_per_lift
                .get(exercise)
                .is_some_and(|weeks| weeks.len() >= 3);
            if sessions.len() == 1 && regular {
                out.push(
                    Draft {
                        rule: Rule::StrengthFrequency,
                        subject: Subject::Exercise(*exercise),
                        basis: Basis::Evidence,
                        confidence: Confidence::Moderate,
                        estimated: (0.0, 1.0),
                        band: 0,
                        explanation: Explanation::StrengthFrequency { sessions: 1 },
                        inputs: vec![input(InputKey::Sessions, 1)],
                    }
                    .finish(),
                );
            }
        }
    }

    /// Hypertrophy and recomposition (same rows): `ceil(target / 11)`
    /// sessions needed, fewer trained it,
    /// and the muscle stayed below target.
    fn sessions_for_target(
        &self,
        sessions_per_muscle: &BTreeMap<Muscle, BTreeSet<(Date, i64)>>,
        out: &mut Vec<Finding>,
    ) {
        let week = self.input.week;
        let none = BTreeSet::new();
        // Every muscle: one not trained at all this week needs sessions too.
        for muscle in Muscle::ALL {
            let sessions = sessions_per_muscle.get(&muscle).unwrap_or(&none);
            let range = self.range(muscle, week.span, self.phase);
            if range.tier != Tier::A {
                continue;
            }
            let target = range.range.target().get();
            let volume = week.volume.get(muscle).total().get();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "targets are a few dozen sets"
            )]
            let needed = (target / SESSION_CEILING).ceil() as u16;
            let trained = count(sessions.len());
            if volume < target && trained < needed {
                let (_, target_milli, _) = range.range.milli();
                out.push(
                    Draft {
                        rule: Rule::SessionsForTarget,
                        subject: Subject::Muscle(muscle),
                        basis: Basis::Derived,
                        confidence: Confidence::Moderate,
                        estimated: (week.estimated.get(muscle).total().get(), volume),
                        band: 0,
                        explanation: Explanation::SessionsForTarget {
                            muscle,
                            target: range.range.target(),
                            needed,
                            sessions: trained,
                        },
                        inputs: vec![
                            input(InputKey::WeekVolume, to_milli(volume)),
                            input(InputKey::RangeTarget, i64::from(target_milli)),
                            input(InputKey::SessionsNeeded, i64::from(needed)),
                            input(InputKey::Sessions, i64::from(trained)),
                        ],
                    }
                    .finish(),
                );
            }
        }
    }

    /// Deficit and frequency findings in a week with low-capacity days
    /// ([`adjust_for_capacity`]).
    fn apply_capacity(&self, findings: Vec<Finding>) -> Vec<Finding> {
        adjust_for_capacity(findings, self.input.week.span, self.input.availability)
    }

    /// Effort at the same work rising: for lifts rated in the evaluated week
    /// and in the three before, mean reps in reserve dropped by at least
    /// [`EFFORT_RISE_RIR`] while the heaviest load did not go up, on most
    /// compared lifts. A coaching signal of accumulated fatigue, outside
    /// deloads and tapers, raised only while the user keeps
    /// [`AnalysisInput::effort_deload`] on.
    fn effort_rule(&self, out: &mut Vec<Finding>) {
        if !self.input.effort_deload {
            return;
        }
        if matches!(
            self.phase.kind,
            PhaseKind::Deload | PhaseKind::Taper | PhaseKind::Calibration
        ) {
            return;
        }
        let week = self.input.week.span;
        let Some(window) = self.window_span() else {
            return;
        };
        // Per lift: (rir values, heaviest kg) this week and before.
        let mut lifts: BTreeMap<ExerciseId, (EffortWindow, EffortWindow)> = BTreeMap::new();
        for (session, set, exercise, _) in self.resistance_sets(window) {
            let (Some(effort), Some(load)) = (set.effort, set.load) else {
                continue;
            };
            if set.kind == SetKind::Warmup || load.grams() == 0 {
                continue;
            }
            let entry = lifts.entry(exercise.id).or_default();
            let side = if week.contains(session.day) {
                &mut entry.0
            } else {
                &mut entry.1
            };
            side.0.push(effort.reps_in_reserve());
            side.1 = side.1.max(load.kg());
        }
        let mean = |values: &[f64]| {
            #[expect(clippy::cast_precision_loss, reason = "a few dozen sets")]
            let n = values.len() as f64;
            values.iter().sum::<f64>() / n
        };
        let mut compared = 0_usize;
        let mut rising = 0_usize;
        let (mut now_sum, mut before_sum) = (0.0, 0.0);
        for ((now, now_load), (before, before_load)) in lifts.values() {
            if now.len() < EFFORT_MIN_SETS || before.len() < EFFORT_MIN_SETS {
                continue;
            }
            compared += 1;
            let (now_rir, before_rir) = (mean(now), mean(before));
            now_sum += now_rir;
            before_sum += before_rir;
            if before_rir - now_rir >= EFFORT_RISE_RIR && now_load <= before_load {
                rising += 1;
            }
        }
        if compared == 0 || rising * 2 <= compared {
            return;
        }
        #[expect(clippy::cast_precision_loss, reason = "a few lifts")]
        let lifts = compared as f64;
        let (now_rir, before_rir) = (now_sum / lifts, before_sum / lifts);
        let (rising, compared) = (count(rising), count(compared));
        out.push(
            Draft {
                rule: Rule::EffortRising,
                subject: Subject::Week,
                basis: Basis::Conventional,
                confidence: Confidence::Low,
                estimated: (0.0, 1.0),
                band: u8::from(rising == compared),
                explanation: Explanation::EffortRising {
                    rising,
                    compared,
                    rir_now_milli: u32::try_from(to_milli(now_rir)).unwrap_or(0),
                    rir_before_milli: u32::try_from(to_milli(before_rir)).unwrap_or(0),
                },
                inputs: vec![
                    input(InputKey::LiftsCompared, i64::from(compared)),
                    input(InputKey::LiftsRising, i64::from(rising)),
                    input(InputKey::RirThisWeek, to_milli(now_rir)),
                    input(InputKey::RirBefore, to_milli(before_rir)),
                ],
            }
            .finish(),
        );
    }

    /// Taper loads and deload timing.
    fn plan_rules(&self, out: &mut Vec<Finding>) {
        match self.phase.kind {
            PhaseKind::Taper => self.taper_intensity(out),
            PhaseKind::Accumulation if self.phase.source == PhaseSource::Plan => {
                self.deload_due(out);
            }
            PhaseKind::Accumulation
            | PhaseKind::Calibration
            | PhaseKind::Deload
            | PhaseKind::Intensification
            | PhaseKind::Maintenance => {}
        }
    }

    fn taper_intensity(&self, out: &mut Vec<Finding>) {
        let week = self.input.week.span;
        let Some(history) = self.history_span() else {
            return;
        };
        let mut heaviest: BTreeMap<ExerciseId, (f64, f64)> = BTreeMap::new();
        for (session, set, exercise, _) in self.resistance_sets(history) {
            if !exercise.movement.iter().any(MovementPattern::is_main_lift) {
                continue;
            }
            let Some(load) = set.load else {
                continue;
            };
            let entry = heaviest.entry(exercise.id).or_default();
            if week.contains(session.day) {
                entry.0 = entry.0.max(load.kg());
            } else {
                entry.1 = entry.1.max(load.kg());
            }
        }
        let compared: Vec<(f64, f64)> = heaviest
            .into_values()
            .filter(|&(now, before)| now > 0.0 && before > 0.0)
            .collect();
        let dropped = compared
            .iter()
            .filter(|&&(now, before)| now < TAPER_LOAD_DROP * before)
            .count();
        if !compared.is_empty() && dropped * 2 > compared.len() {
            let (dropped, compared) = (count(dropped), count(compared.len()));
            out.push(
                Draft {
                    rule: Rule::TaperIntensityDrop,
                    subject: Subject::Week,
                    basis: Basis::Evidence,
                    confidence: Confidence::Moderate,
                    estimated: (0.0, 1.0),
                    band: u8::from(dropped == compared),
                    explanation: Explanation::TaperIntensity { dropped, compared },
                    inputs: vec![
                        input(InputKey::LiftsDropped, i64::from(dropped)),
                        input(InputKey::LiftsCompared, i64::from(compared)),
                    ],
                }
                .finish(),
            );
        }
    }

    fn deload_due(&self, out: &mut Vec<Finding>) {
        let last = self.input.week.span.last();
        let Some(phase) = self
            .input
            .phases
            .iter()
            .filter(|phase| {
                phase.kind == PhaseKind::Accumulation
                    && phase.starts_on <= last
                    && last <= phase.ends_on
            })
            .max_by_key(|phase| phase.starts_on)
        else {
            return;
        };
        let Ok(days) = phase.starts_on.until(last).map(|span| span.get_days()) else {
            return;
        };
        let weeks = i64::from(days) / 7 + 1;
        if weeks >= DELOAD_AFTER_WEEKS {
            let weeks = u16::try_from(weeks).unwrap_or(u16::MAX);
            out.push(
                Draft {
                    rule: Rule::DeloadDue,
                    subject: Subject::Week,
                    basis: Basis::Conventional,
                    confidence: Confidence::Low,
                    estimated: (0.0, 1.0),
                    band: u8::from(i64::from(weeks) >= DELOAD_AFTER_WEEKS + 2),
                    explanation: Explanation::DeloadDue { weeks },
                    inputs: vec![input(InputKey::PhaseWeeks, i64::from(weeks))],
                }
                .finish(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_policy() {
        assert!(may_notify(
            Rule::VolumeBelowMin,
            Basis::Evidence,
            Confidence::Moderate
        ));
        assert!(may_notify(
            Rule::VolumeBelowMin,
            Basis::Derived,
            Confidence::High
        ));
        assert!(!may_notify(
            Rule::VolumeBelowMin,
            Basis::Derived,
            Confidence::Low
        ));
        assert!(!may_notify(
            Rule::BalanceDeltoids,
            Basis::Conventional,
            Confidence::High
        ));
        assert!(!may_notify(
            Rule::VolumeAboveUpper,
            Basis::Evidence,
            Confidence::High
        ));
        assert_eq!(to_milli(1.2345), 1_235);
        assert_eq!(basis_points(0.67), 6_700);
    }
}
