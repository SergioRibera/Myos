//! What the analysis returns: findings, their rules, inputs and
//! explanation templates.

use crate::code::Code as _;
use crate::exercise::ExerciseId;
use crate::load::{LoadModel, SetEquivalents};
use crate::muscle::Muscle;
use crate::plan::{PhaseKind, SuggestionKind};
use crate::profile::{Goal, Level};
use crate::ranges::{ActivePhase, Basis, Confidence, RangeModel, ResolvedRange};
use crate::volume::DaySpan;

/// A rule of the analysis. Codes are stable: suggestions store them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// Weekly volume below the range's minimum.
    VolumeBelowMin,
    /// Weekly volume above the upper bound (up to 1.25 ×).
    VolumeAboveUpper,
    /// Above 1.25 × the upper bound two weeks in a row.
    VolumeWellAboveUpper,
    /// Above the reduced upper bound of a deload or taper.
    PhaseVolumeAbove,
    /// Much more than the recent weekly mean.
    VolumeSpike,
    /// Upper back far below chest over four weeks.
    BalanceHorizontalPushPull,
    /// Rear deltoids far below front deltoids over four weeks.
    BalanceDeltoids,
    /// Vertical pull sets far below vertical push sets over four weeks.
    BalanceVerticalPushPull,
    /// Hamstrings far below quadriceps over four weeks.
    BalanceQuadsHamstrings,
    /// One side of the trunk untrained for four weeks (side A front, side B
    /// back).
    BalanceTrunk,
    /// Left and right volume differ over four weeks.
    AsymmetryVolume,
    /// Left and right estimated 1RM differ over four weeks.
    AsymmetryOneRepMax,
    /// More than about 11 set equivalents for a muscle in one session.
    SessionCeiling,
    /// More than 3 hard sets of one main lift in a session (strength goal).
    StrengthSessionSets,
    /// A main lift trained once in the week (strength goal).
    StrengthFrequency,
    /// Fewer than two strength days in the week (health goal).
    HealthFrequency,
    /// The weekly target needs more sessions than the muscle got.
    SessionsForTarget,
    /// Loads dropped during a taper.
    TaperIntensityDrop,
    /// Six or more weeks of accumulation without a deload.
    DeloadDue,
    /// Effort at the same loads rising over recent weeks.
    EffortRising,
}

crate::codes!(Rule {
    VolumeBelowMin = 1,
    VolumeAboveUpper = 2,
    VolumeWellAboveUpper = 3,
    PhaseVolumeAbove = 4,
    VolumeSpike = 5,
    BalanceHorizontalPushPull = 6,
    BalanceDeltoids = 7,
    BalanceVerticalPushPull = 8,
    BalanceQuadsHamstrings = 9,
    BalanceTrunk = 10,
    AsymmetryVolume = 11,
    AsymmetryOneRepMax = 12,
    SessionCeiling = 13,
    StrengthSessionSets = 14,
    StrengthFrequency = 15,
    HealthFrequency = 16,
    SessionsForTarget = 17,
    TaperIntensityDrop = 18,
    DeloadDue = 19,
    EffortRising = 20,
});

impl Rule {
    /// Version of the rule's logic and thresholds. A change that would
    /// fire differently on the same data bumps it.
    #[must_use]
    pub const fn version(self) -> u16 {
        match self {
            // Version 3: muscles not trained at all that week count too.
            Self::SessionsForTarget => 3,
            // Version 2: softened or dropped in weeks with low-capacity days
            // (`VolumeBelowMin`, `StrengthFrequency`, `HealthFrequency`); a
            // left and a right set of one exercise are one set of work per
            // side (`SessionCeiling`, `StrengthSessionSets`); two sessions on
            // one day are two sessions (`AsymmetryOneRepMax`).
            Self::VolumeBelowMin
            | Self::StrengthFrequency
            | Self::HealthFrequency
            | Self::SessionCeiling
            | Self::StrengthSessionSets
            | Self::AsymmetryOneRepMax => 2,
            Self::VolumeAboveUpper
            | Self::VolumeWellAboveUpper
            | Self::PhaseVolumeAbove
            | Self::VolumeSpike
            | Self::BalanceHorizontalPushPull
            | Self::BalanceDeltoids
            | Self::BalanceVerticalPushPull
            | Self::BalanceQuadsHamstrings
            | Self::BalanceTrunk
            | Self::AsymmetryVolume
            | Self::TaperIntensityDrop
            | Self::DeloadDue
            | Self::EffortRising => 1,
        }
    }

    /// What kind of suggestion the rule produces.
    #[must_use]
    pub const fn kind(self) -> SuggestionKind {
        match self {
            Self::VolumeBelowMin => SuggestionKind::Deficit,
            Self::VolumeAboveUpper | Self::VolumeWellAboveUpper | Self::PhaseVolumeAbove => {
                SuggestionKind::Excess
            }
            Self::VolumeSpike => SuggestionKind::Spike,
            Self::BalanceHorizontalPushPull
            | Self::BalanceDeltoids
            | Self::BalanceVerticalPushPull
            | Self::BalanceQuadsHamstrings
            | Self::BalanceTrunk
            | Self::AsymmetryVolume
            | Self::AsymmetryOneRepMax => SuggestionKind::Imbalance,
            Self::SessionCeiling
            | Self::StrengthSessionSets
            | Self::StrengthFrequency
            | Self::HealthFrequency
            | Self::SessionsForTarget => SuggestionKind::Frequency,
            Self::TaperIntensityDrop => SuggestionKind::Intensity,
            Self::DeloadDue | Self::EffortRising => SuggestionKind::Deload,
        }
    }

    /// Whether findings of the rule may raise a notification at all.
    /// Above-range volume is shown in the app only: it is about efficiency.
    #[must_use]
    pub const fn may_notify(self) -> bool {
        !matches!(
            self,
            Self::VolumeAboveUpper | Self::VolumeWellAboveUpper | Self::VolumeSpike
        )
    }

    /// Whether the rule reads a short week as missing training, so days the
    /// user reported at reduced or low capacity soften it.
    #[must_use]
    pub const fn counts_capacity(self) -> bool {
        matches!(
            self,
            Self::VolumeBelowMin
                | Self::StrengthFrequency
                | Self::HealthFrequency
                | Self::SessionsForTarget
        )
    }
}

/// Opposing groups compared by the balance rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BalancePair {
    /// Upper back (pull) against chest (push).
    HorizontalPushPull,
    /// Rear against front deltoids.
    Deltoids,
    /// Vertical pull against vertical push sets.
    VerticalPushPull,
    /// Hamstrings against quadriceps.
    QuadsHamstrings,
    /// Abs and obliques against lower back.
    Trunk,
}

crate::codes!(BalancePair {
    HorizontalPushPull = 1,
    Deltoids = 2,
    VerticalPushPull = 3,
    QuadsHamstrings = 4,
    Trunk = 5,
});

/// What a finding is about. With the rule, it is the key that keeps a
/// finding from being suggested twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// A muscle.
    Muscle(Muscle),
    /// A pair of opposing groups.
    Pair(BalancePair),
    /// An exercise.
    Exercise(ExerciseId),
    /// The week as a whole.
    Week,
}

/// Left/right measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AsymmetryMeasure {
    /// Unilateral set equivalents.
    Volume,
    /// Best estimated 1RM.
    OneRepMax,
}

crate::codes!(AsymmetryMeasure {
    Volume = 1,
    OneRepMax = 2,
});

/// One number behind a finding. Volumes are thousandths of a set
/// equivalent, ratios and percentages basis points, loads grams, codes
/// their storage code; see each key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Input {
    /// What the number is.
    pub key: InputKey,
    /// The number.
    pub value: i64,
}

/// Name of an [`Input`]. Codes are stable: suggestions store them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputKey {
    /// Volume of the subject this week (thousandths).
    WeekVolume,
    /// The estimated part of it (cardio, swimming; thousandths).
    EstimatedVolume,
    /// Range minimum (thousandths).
    RangeMin,
    /// Range target (thousandths).
    RangeTarget,
    /// Range upper bound (thousandths).
    RangeUpper,
    /// Volume the week before (thousandths).
    PreviousVolume,
    /// Mean of the previous active weeks (thousandths).
    BaselineMean,
    /// Weeks with logged training in the window.
    ActiveWeeks,
    /// First side of a pair (thousandths).
    SideA,
    /// Second side of a pair (thousandths).
    SideB,
    /// Side A / side B (basis points).
    Ratio,
    /// Ratio below which the rule fires (basis points).
    Threshold,
    /// Left side (thousandths, or grams for 1RM).
    Left,
    /// Right side (thousandths, or grams for 1RM).
    Right,
    /// Relative difference (basis points).
    DifferencePercent,
    /// Volume in the session (thousandths).
    SessionVolume,
    /// Sessions.
    Sessions,
    /// Sets.
    Sets,
    /// Days with strength training.
    StrengthDays,
    /// Goal code.
    Goal,
    /// Level code.
    Level,
    /// Phase kind code.
    Phase,
    /// Tier code.
    Tier,
    /// Age in years.
    Age,
    /// Sessions the target needs.
    SessionsNeeded,
    /// Heaviest load this week (grams).
    LoadThisWeek,
    /// Heaviest load before (grams).
    LoadBefore,
    /// Lifts compared.
    LiftsCompared,
    /// Lifts whose load dropped.
    LiftsDropped,
    /// Weeks into the phase.
    PhaseWeeks,
    /// Range source: 0 reference, 1 user override, 2 professional
    /// override.
    RangeSource,
    /// Asymmetry measure code.
    Measure,
    /// Days of the week at low capacity (check-in, cycle symptoms).
    LowCapacityDays,
    /// Days of the week at reduced capacity.
    ReducedCapacityDays,
    /// Lifts whose effort rose at the same or a lighter load.
    LiftsRising,
    /// Mean reps in reserve this week (thousandths).
    RirThisWeek,
    /// Mean reps in reserve in the three weeks before (thousandths).
    RirBefore,
}

crate::codes!(InputKey {
    WeekVolume = 1,
    EstimatedVolume = 2,
    RangeMin = 3,
    RangeTarget = 4,
    RangeUpper = 5,
    PreviousVolume = 6,
    BaselineMean = 7,
    ActiveWeeks = 8,
    SideA = 9,
    SideB = 10,
    Ratio = 11,
    Threshold = 12,
    Left = 13,
    Right = 14,
    DifferencePercent = 15,
    SessionVolume = 16,
    Sessions = 17,
    Sets = 18,
    StrengthDays = 19,
    Goal = 20,
    Level = 21,
    Phase = 22,
    Tier = 23,
    Age = 24,
    SessionsNeeded = 25,
    LoadThisWeek = 26,
    LoadBefore = 27,
    LiftsCompared = 28,
    LiftsDropped = 29,
    PhaseWeeks = 30,
    RangeSource = 31,
    Measure = 32,
    LowCapacityDays = 33,
    ReducedCapacityDays = 34,
    LiftsRising = 35,
    RirThisWeek = 36,
    RirBefore = 37,
});

/// Stable id of an explanation template; the UI maps it to localized text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Template {
    /// See [`Explanation::BelowMin`].
    BelowMin,
    /// See [`Explanation::BelowMinIndirect`].
    BelowMinIndirect,
    /// See [`Explanation::AboveUpper`].
    AboveUpper,
    /// See [`Explanation::StrengthAboveUpper`].
    StrengthAboveUpper,
    /// See [`Explanation::WellAboveUpper`].
    WellAboveUpper,
    /// See [`Explanation::PhaseAboveUpper`].
    PhaseAboveUpper,
    /// See [`Explanation::Spike`].
    Spike,
    /// See [`Explanation::Balance`].
    Balance,
    /// See [`Explanation::QuadsHamstrings`].
    QuadsHamstrings,
    /// See [`Explanation::LeftRight`].
    LeftRight,
    /// See [`Explanation::SessionCeiling`].
    SessionCeiling,
    /// See [`Explanation::StrengthSessionSets`].
    StrengthSessionSets,
    /// See [`Explanation::StrengthFrequency`].
    StrengthFrequency,
    /// See [`Explanation::HealthFrequency`].
    HealthFrequency,
    /// See [`Explanation::SessionsForTarget`].
    SessionsForTarget,
    /// See [`Explanation::TaperIntensity`].
    TaperIntensity,
    /// See [`Explanation::DeloadDue`].
    DeloadDue,
    /// See [`Explanation::EffortRising`].
    EffortRising,
}

crate::codes!(Template {
    BelowMin = 1,
    BelowMinIndirect = 2,
    AboveUpper = 3,
    StrengthAboveUpper = 4,
    WellAboveUpper = 5,
    PhaseAboveUpper = 6,
    Spike = 7,
    Balance = 8,
    QuadsHamstrings = 9,
    LeftRight = 10,
    SessionCeiling = 11,
    StrengthSessionSets = 12,
    StrengthFrequency = 13,
    HealthFrequency = 14,
    SessionsForTarget = 15,
    TaperIntensity = 16,
    DeloadDue = 17,
    EffortRising = 18,
});

/// Why a finding fired, as a template with its parameters. The texts
/// (neutral, short, always saying "estimate") live in the UI's
/// translations, keyed by [`Explanation::template`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Explanation {
    /// "{muscle} got about {volume} sets this week. For {goal}, studies
    /// usually see progress from around {min} sets."
    BelowMin {
        /// Muscle.
        muscle: Muscle,
        /// Goal.
        goal: Goal,
        /// Volume this week.
        volume: SetEquivalents,
        /// Range minimum.
        min: SetEquivalents,
    },
    /// "{muscle} mostly works during other exercises, and those sets count
    /// as half. Little direct work is often enough."
    BelowMinIndirect {
        /// Muscle.
        muscle: Muscle,
        /// Volume this week.
        volume: SetEquivalents,
        /// Range minimum.
        min: SetEquivalents,
    },
    /// "Above roughly {upper}, extra sets tend to add less and less while
    /// fatigue keeps adding up."
    AboveUpper {
        /// Muscle.
        muscle: Muscle,
        /// Volume this week.
        volume: SetEquivalents,
        /// Upper bound.
        upper: SetEquivalents,
    },
    /// "For strength, gains level off quickly with more sets; training the
    /// lift more often tends to help more."
    StrengthAboveUpper {
        /// Muscle.
        muscle: Muscle,
        /// Volume this week.
        volume: SetEquivalents,
        /// Upper bound.
        upper: SetEquivalents,
    },
    /// Well above the upper bound two weeks in a row: check recovery.
    WellAboveUpper {
        /// Muscle.
        muscle: Muscle,
        /// Volume this week.
        volume: SetEquivalents,
        /// Volume the week before.
        previous: SetEquivalents,
        /// Upper bound.
        upper: SetEquivalents,
    },
    /// Above the reduced upper bound of a deload or taper.
    PhaseAboveUpper {
        /// Muscle.
        muscle: Muscle,
        /// Phase.
        phase: PhaseKind,
        /// Volume this week.
        volume: SetEquivalents,
        /// The phase's upper bound.
        upper: SetEquivalents,
    },
    /// "{muscle} got {volume} sets, much more than your recent average of
    /// {average}."
    Spike {
        /// Muscle.
        muscle: Muscle,
        /// Volume this week.
        volume: SetEquivalents,
        /// Mean of the previous active weeks.
        average: SetEquivalents,
    },
    /// "Over the last 4 weeks {a} got `a_volume` sets and {b} got
    /// `b_volume`. Many coaches keep these closer together."
    Balance {
        /// Pair (names its two sides).
        pair: BalancePair,
        /// First side: the one that is short.
        a_volume: SetEquivalents,
        /// Second side.
        b_volume: SetEquivalents,
    },
    /// Hamstrings got much less work than quadriceps; strength-ratio
    /// research is mixed, a coaching suggestion.
    QuadsHamstrings {
        /// Hamstrings over four weeks.
        hamstrings: SetEquivalents,
        /// Quadriceps over four weeks.
        quadriceps: SetEquivalents,
    },
    /// "Your left and right sides differ by {percent} in {measure}. This is
    /// often a logging gap."
    LeftRight {
        /// Volume or 1RM.
        measure: AsymmetryMeasure,
        /// Difference relative to the larger side (basis points).
        percent_bp: u16,
    },
    /// "{muscle} got {volume} sets in one session; little detectable extra
    /// growth past about 11."
    SessionCeiling {
        /// Muscle.
        muscle: Muscle,
        /// Volume in the session.
        volume: SetEquivalents,
    },
    /// More than 3 hard sets of one lift in a session add little strength.
    StrengthSessionSets {
        /// Hard sets in the session.
        sets: u16,
    },
    /// "{lift} was trained once this week."
    StrengthFrequency {
        /// Sessions this week.
        sessions: u16,
    },
    /// "Guidelines suggest strength work on at least 2 days a week."
    HealthFrequency {
        /// Days with strength training this week.
        days: u16,
    },
    /// The weekly target needs about {needed} sessions; the muscle got
    /// {sessions}.
    SessionsForTarget {
        /// Muscle.
        muscle: Muscle,
        /// Weekly target.
        target: SetEquivalents,
        /// Sessions the target needs.
        needed: u16,
        /// Sessions that trained it.
        sessions: u16,
    },
    /// Loads dropped during a taper; keeping them heavy tends to help.
    TaperIntensity {
        /// Lifts whose heaviest load dropped.
        dropped: u16,
        /// Lifts compared.
        compared: u16,
    },
    /// Six or more accumulation weeks: a lighter week may help.
    DeloadDue {
        /// Weeks into the phase.
        weeks: u16,
    },
    /// "Your sets feel harder at the same weights on {rising} of
    /// {compared} lifts. A lighter week may help."
    EffortRising {
        /// Lifts whose effort rose.
        rising: u16,
        /// Lifts compared.
        compared: u16,
        /// Mean reps in reserve this week, thousandths.
        rir_now_milli: u32,
        /// Mean reps in reserve before, thousandths.
        rir_before_milli: u32,
    },
}

impl Explanation {
    /// Template id.
    #[must_use]
    pub const fn template(&self) -> Template {
        match self {
            Self::BelowMin { .. } => Template::BelowMin,
            Self::BelowMinIndirect { .. } => Template::BelowMinIndirect,
            Self::AboveUpper { .. } => Template::AboveUpper,
            Self::StrengthAboveUpper { .. } => Template::StrengthAboveUpper,
            Self::WellAboveUpper { .. } => Template::WellAboveUpper,
            Self::PhaseAboveUpper { .. } => Template::PhaseAboveUpper,
            Self::Spike { .. } => Template::Spike,
            Self::Balance { .. } => Template::Balance,
            Self::QuadsHamstrings { .. } => Template::QuadsHamstrings,
            Self::LeftRight { .. } => Template::LeftRight,
            Self::SessionCeiling { .. } => Template::SessionCeiling,
            Self::StrengthSessionSets { .. } => Template::StrengthSessionSets,
            Self::StrengthFrequency { .. } => Template::StrengthFrequency,
            Self::HealthFrequency { .. } => Template::HealthFrequency,
            Self::SessionsForTarget { .. } => Template::SessionsForTarget,
            Self::TaperIntensity { .. } => Template::TaperIntensity,
            Self::DeloadDue { .. } => Template::DeloadDue,
            Self::EffortRising { .. } => Template::EffortRising,
        }
    }

    /// Rebuild an explanation from what a stored suggestion keeps: its
    /// template, subject and inputs. `None` when a parameter is missing or
    /// out of range.
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "one arm per template")]
    pub fn from_parts(template: Template, subject: Subject, inputs: &[Input]) -> Option<Self> {
        let get = |key: InputKey| {
            inputs
                .iter()
                .find(|input| input.key == key)
                .map(|input| input.value)
        };
        let sets = |key| get(key).map(SetEquivalents::from_milli);
        let small = |key| get(key).and_then(|value| u16::try_from(value).ok());
        let code = |key| small(key);
        let muscle = match subject {
            Subject::Muscle(muscle) => Some(muscle),
            Subject::Pair(_) | Subject::Exercise(_) | Subject::Week => None,
        };
        Some(match template {
            Template::BelowMin => Self::BelowMin {
                muscle: muscle?,
                goal: Goal::from_code(code(InputKey::Goal)?)?,
                volume: sets(InputKey::WeekVolume)?,
                min: sets(InputKey::RangeMin)?,
            },
            Template::BelowMinIndirect => Self::BelowMinIndirect {
                muscle: muscle?,
                volume: sets(InputKey::WeekVolume)?,
                min: sets(InputKey::RangeMin)?,
            },
            Template::AboveUpper => Self::AboveUpper {
                muscle: muscle?,
                volume: sets(InputKey::WeekVolume)?,
                upper: sets(InputKey::RangeUpper)?,
            },
            Template::StrengthAboveUpper => Self::StrengthAboveUpper {
                muscle: muscle?,
                volume: sets(InputKey::WeekVolume)?,
                upper: sets(InputKey::RangeUpper)?,
            },
            Template::WellAboveUpper => Self::WellAboveUpper {
                muscle: muscle?,
                volume: sets(InputKey::WeekVolume)?,
                previous: sets(InputKey::PreviousVolume)?,
                upper: sets(InputKey::RangeUpper)?,
            },
            Template::PhaseAboveUpper => Self::PhaseAboveUpper {
                muscle: muscle?,
                phase: PhaseKind::from_code(code(InputKey::Phase)?)?,
                volume: sets(InputKey::WeekVolume)?,
                upper: sets(InputKey::RangeUpper)?,
            },
            Template::Spike => Self::Spike {
                muscle: muscle?,
                volume: sets(InputKey::WeekVolume)?,
                average: sets(InputKey::BaselineMean)?,
            },
            Template::Balance => Self::Balance {
                pair: match subject {
                    Subject::Pair(pair) => pair,
                    Subject::Muscle(_) | Subject::Exercise(_) | Subject::Week => return None,
                },
                a_volume: sets(InputKey::SideA)?,
                b_volume: sets(InputKey::SideB)?,
            },
            Template::QuadsHamstrings => Self::QuadsHamstrings {
                hamstrings: sets(InputKey::SideA)?,
                quadriceps: sets(InputKey::SideB)?,
            },
            Template::LeftRight => Self::LeftRight {
                measure: AsymmetryMeasure::from_code(code(InputKey::Measure)?)?,
                percent_bp: small(InputKey::DifferencePercent)?,
            },
            Template::SessionCeiling => Self::SessionCeiling {
                muscle: muscle?,
                volume: sets(InputKey::SessionVolume)?,
            },
            Template::StrengthSessionSets => Self::StrengthSessionSets {
                sets: small(InputKey::Sets)?,
            },
            Template::StrengthFrequency => Self::StrengthFrequency {
                sessions: small(InputKey::Sessions)?,
            },
            Template::HealthFrequency => Self::HealthFrequency {
                days: small(InputKey::StrengthDays)?,
            },
            Template::SessionsForTarget => Self::SessionsForTarget {
                muscle: muscle?,
                target: sets(InputKey::RangeTarget)?,
                needed: small(InputKey::SessionsNeeded)?,
                sessions: small(InputKey::Sessions)?,
            },
            Template::TaperIntensity => Self::TaperIntensity {
                dropped: small(InputKey::LiftsDropped)?,
                compared: small(InputKey::LiftsCompared)?,
            },
            Template::DeloadDue => Self::DeloadDue {
                weeks: small(InputKey::PhaseWeeks)?,
            },
            Template::EffortRising => Self::EffortRising {
                rising: small(InputKey::LiftsRising)?,
                compared: small(InputKey::LiftsCompared)?,
                rir_now_milli: get(InputKey::RirThisWeek).and_then(|v| u32::try_from(v).ok())?,
                rir_before_milli: get(InputKey::RirBefore).and_then(|v| u32::try_from(v).ok())?,
            },
        })
    }
}

/// One result of the analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// Rule that fired.
    pub rule: Rule,
    /// Its version.
    pub rule_version: u16,
    /// Kind of suggestion it becomes.
    pub kind: SuggestionKind,
    /// What it is about.
    pub subject: Subject,
    /// Evidence behind the rule.
    pub basis: Basis,
    /// Confidence (one level lower when estimated volume is at least half
    /// of the numbers that drive it).
    pub confidence: Confidence,
    /// Estimated volume (cardio, swimming) contributes to its numbers: the
    /// UI says "≈ estimado".
    pub estimated: bool,
    /// May raise a notification: only rules that allow it, with evidence
    /// or derived basis and at least moderate confidence. Everything else
    /// stays on screen.
    pub notify: bool,
    /// Coarse severity, 0 = mildest. A dismissed suggestion comes back
    /// early when the band rises.
    pub band: u8,
    /// Why, as a template with parameters.
    pub explanation: Explanation,
    /// Every number that produced it, explanation parameters included, in
    /// key order.
    pub inputs: Vec<Input>,
}

impl Finding {
    /// The value of `key`, if recorded.
    #[must_use]
    pub fn input(&self, key: InputKey) -> Option<i64> {
        self.inputs
            .iter()
            .find(|input| input.key == key)
            .map(|input| input.value)
    }
}

/// Whether the analysis could run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Findings were evaluated.
    Ready,
    /// A calibration phase: ranges are shown greyed, nothing is compared.
    Calibrating,
    /// Not enough history yet.
    ColdStart {
        /// Weeks with training among the four before the evaluated one.
        active_weeks: u8,
        /// Weeks needed.
        needed: u8,
    },
    /// No goal set: no range applies.
    NoGoal,
}

/// The analysis of one week.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Week evaluated.
    pub week: DaySpan,
    /// Whether the week had ended (deficits wait for that).
    pub complete: bool,
    /// Load model of the volumes.
    pub model: LoadModel,
    /// Range model.
    pub ranges_model: RangeModel,
    /// Goal and level in force.
    pub goal: Option<(Goal, Level)>,
    /// Phase in force.
    pub phase: ActivePhase,
    /// Whether findings were evaluated.
    pub status: Status,
    /// Range of every muscle (empty without a goal).
    pub ranges: Vec<ResolvedRange>,
    /// Findings, in rule order then subject order.
    pub findings: Vec<Finding>,
}
