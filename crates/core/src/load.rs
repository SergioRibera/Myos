//! Weighted load: how much one set counts toward each muscle.
//!
//! Shown to the user as *set equivalents*: one equivalent is one set close
//! to failure (RIR ≤ 3), with the muscle as prime mover, at a reference
//! intensity. The model is versioned; every stored derivative carries the
//! [`LoadModel`] that produced it so history can be recomputed from raw sets.
//!
//! Cardio and swimming have no repetitions: from [`LoadModel::WeightedV2`]
//! on their load is an estimate built from minutes, intensity and a fixed
//! per-activity muscle table ([`crate::cardio`]), and is always marked as
//! one ([`SetLoad::is_estimate`]).

use std::iter::Sum;
use std::ops::{Add, AddAssign, Mul};

use crate::cardio::{self, CardioActivity, HeartRateMax, HeartRateMaxBasis};
use crate::exercise::{Exercise, Modality};
use crate::muscle::{Muscle, Share};
use crate::session::{SetKind, SetRecord, Stroke};
use crate::strength::OneRepMax;

/// Load expressed in set equivalents.
#[derive(Debug, Clone, Copy, Default, PartialEq, PartialOrd)]
pub struct SetEquivalents(f64);

impl SetEquivalents {
    /// No load.
    pub const ZERO: Self = Self(0.0);

    /// The amount.
    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    /// Mean of two amounts.
    #[must_use]
    pub const fn mean(self, other: Self) -> Self {
        Self(f64::midpoint(self.0, other.0))
    }

    /// Thousandths, rounded: the integer form caches store.
    #[must_use]
    pub fn to_milli(self) -> i64 {
        // Volumes are small (hundreds of sets): far inside i64.
        #[expect(clippy::cast_possible_truncation, reason = "bounded domain values")]
        let milli = (self.0 * 1_000.0).round() as i64;
        milli
    }

    /// From thousandths.
    #[must_use]
    pub fn from_milli(milli: i64) -> Self {
        // Exact for any realistic cached value (< 2^53).
        #[expect(clippy::cast_precision_loss, reason = "bounded domain values")]
        let value = milli as f64 / 1_000.0;
        Self(value)
    }
}

impl Add for SetEquivalents {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl AddAssign for SetEquivalents {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}

impl Sum for SetEquivalents {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, Add::add)
    }
}

impl Mul<Share> for SetEquivalents {
    type Output = Self;

    fn mul(self, share: Share) -> Self {
        Self(self.0 * share.get())
    }
}

/// Version of the load formula.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LoadModel {
    /// `load = role × effort(RIR/RPE) × intensity(%1RM)`.
    /// See [`LoadModel::effort_factor`] and
    /// [`LoadModel::intensity_factor`]. Cardio and swimming are skipped.
    WeightedV1,
    /// [`LoadModel::WeightedV1`] for sets of reps, plus the estimated load
    /// of cardio and swimming:
    /// `minutes × intensity(HR zones | effort) / 15 × share(activity, muscle)`.
    /// See [`crate::cardio`].
    WeightedV2,
    /// [`LoadModel::WeightedV2`], plus the average heart rate of a cardio
    /// or swimming set read as a zone when no zones were recorded and the
    /// maximum heart rate is known (entered or predicted from age):
    /// zones, else average heart rate, else effort, else the default.
    WeightedV3,
    /// [`LoadModel::WeightedV3`], with a zero duration read as no duration:
    /// a cardio set logged with `0` minutes but heart-rate zones counts the
    /// time in the zones (v3 skipped it as having no volume).
    #[default]
    WeightedV4,
}

/// What was assumed while computing a set's load, so callers can mark it
/// as an estimate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags, each counted on its own in reports"
)]
pub struct Assumptions {
    /// No effort rating: the effort factor used the default. For cardio and
    /// swimming: neither heart-rate zones nor an effort rating, so the
    /// default intensity was used.
    pub effort: bool,
    /// No reference 1RM: intensity was taken as neutral.
    pub intensity: bool,
    /// No duration: minutes were derived from the distance at the
    /// activity's reference pace.
    pub pace: bool,
    /// Swimming set without a stroke: freestyle was assumed.
    pub stroke: bool,
    /// Intensity came from the average heart rate against a maximum
    /// predicted from age, not one the user entered.
    pub heart_rate_max: bool,
}

/// How a set's load was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadBasis {
    /// Counted from a set of repetitions or a hold.
    Sets,
    /// Estimated from the time and intensity of a continuous effort.
    Activity,
}

/// Which muscles a set's load goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Distribution {
    /// The exercise's muscle targets.
    Targets,
    /// The fixed table of a cardio activity.
    Activity(CardioActivity),
    /// The fixed table of a swimming stroke.
    Stroke(Stroke),
}

/// Load of one set before it is split across muscles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetLoad {
    /// Equivalents credited to a prime mover with share 1.0.
    pub base: SetEquivalents,
    /// What was assumed.
    pub assumed: Assumptions,
    /// Formula version.
    pub model: LoadModel,
    /// Counted or estimated.
    pub basis: LoadBasis,
    /// Which muscles receive it.
    pub distribution: Distribution,
}

impl SetLoad {
    /// Whether the value is an estimate the UI must label as such (cardio
    /// and swimming).
    #[must_use]
    pub const fn is_estimate(&self) -> bool {
        matches!(self.basis, LoadBasis::Activity)
    }

    /// The set's load per muscle it works (zero-share muscles skipped):
    /// the exercise's targets, in their order, or the activity's table in
    /// [`Muscle::ALL`] order.
    pub fn per_muscle<'a>(
        &self,
        exercise: &'a Exercise,
    ) -> impl Iterator<Item = (Muscle, SetEquivalents)> + 'a {
        let base = self.base;
        let distribution = self.distribution;
        let targets = matches!(distribution, Distribution::Targets)
            .then_some(exercise.targets.iter())
            .into_iter()
            .flatten()
            .map(|target| (target.muscle, target.share()));
        let table = Muscle::ALL.into_iter().filter_map(move |muscle| {
            let share = match distribution {
                Distribution::Targets => return None,
                Distribution::Activity(activity) => activity.share(muscle),
                Distribution::Stroke(stroke) => stroke.share(muscle),
            };
            Some((muscle, share))
        });
        targets
            .chain(table)
            .filter(|&(_, share)| share > Share::NONE)
            .map(move |(muscle, share)| (muscle, base * share))
    }
}

/// Why a set contributes no load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Skipped {
    /// Warm-ups are logged but never counted.
    Warmup,
    /// Cardio is not counted by this model version.
    Cardio,
    /// Swimming is not counted by this model version.
    Swimming,
    /// Cardio or swimming set without time to measure: no duration, no
    /// heart-rate zones and no distance the activity has a pace for, or
    /// all of them zero.
    NoVolume,
}

impl LoadModel {
    /// Load of `set`, performed as `exercise`. `reference` is the
    /// exercise's current estimated 1RM, used for the intensity factor.
    pub fn set_load(
        self,
        set: &SetRecord,
        exercise: &Exercise,
        reference: Option<OneRepMax>,
    ) -> Result<SetLoad, Skipped> {
        self.set_load_with(set, exercise, reference, None)
    }

    /// [`LoadModel::set_load`] with the maximum heart rate in force on the
    /// set's day, which [`LoadModel::WeightedV3`] uses to read an average
    /// heart rate.
    pub fn set_load_with(
        self,
        set: &SetRecord,
        exercise: &Exercise,
        reference: Option<OneRepMax>,
        heart: Option<HeartRateMax>,
    ) -> Result<SetLoad, Skipped> {
        match (self, exercise.modality) {
            (
                Self::WeightedV1 | Self::WeightedV2 | Self::WeightedV3 | Self::WeightedV4,
                Modality::Strength | Modality::Calisthenics,
            ) => self.sets_v1(set, reference),
            (Self::WeightedV1, Modality::Cardio) => Err(Skipped::Cardio),
            (Self::WeightedV1, Modality::Swimming) => Err(Skipped::Swimming),
            (Self::WeightedV2, Modality::Cardio | Modality::Swimming) => {
                self.activity_v1(set, exercise, None)
            }
            (Self::WeightedV3 | Self::WeightedV4, Modality::Cardio | Modality::Swimming) => {
                self.activity_v1(set, exercise, heart)
            }
        }
    }

    fn sets_v1(self, set: &SetRecord, reference: Option<OneRepMax>) -> Result<SetLoad, Skipped> {
        if set.kind == SetKind::Warmup {
            return Err(Skipped::Warmup);
        }

        let (effort, effort_assumed) = Self::effort_factor(set);
        let relative = set
            .load
            .zip(reference)
            .filter(|(_, reference)| reference.kg > 0.0)
            .map(|(load, reference)| load.kg() / reference.kg);
        let intensity = relative.map_or(1.0, Self::intensity_factor);

        Ok(SetLoad {
            base: SetEquivalents(effort * intensity),
            assumed: Assumptions {
                effort: effort_assumed,
                intensity: relative.is_none(),
                ..Assumptions::default()
            },
            model: self,
            basis: LoadBasis::Sets,
            distribution: Distribution::Targets,
        })
    }

    /// Activity model v1 (cardio and swimming): minutes × intensity weight
    /// / [`cardio::REFERENCE_MINUTES_PER_SET`]. Minutes come from the
    /// duration, else the time in heart-rate zones, else the distance at
    /// the reference pace. Intensity comes from the heart-rate zones, else
    /// the average heart rate when `heart` is given (v3, v4), else the effort
    /// rating, else [`cardio::DEFAULT_INTENSITY`].
    fn activity_v1(
        self,
        set: &SetRecord,
        exercise: &Exercise,
        heart: Option<HeartRateMax>,
    ) -> Result<SetLoad, Skipped> {
        if set.kind == SetKind::Warmup {
            return Err(Skipped::Warmup);
        }
        let mut assumed = Assumptions::default();
        let distribution = match exercise.modality {
            Modality::Swimming => {
                assumed.stroke = set.stroke.is_none();
                Distribution::Stroke(set.stroke.unwrap_or(Stroke::Freestyle))
            }
            Modality::Cardio | Modality::Strength | Modality::Calisthenics => exercise
                .activity
                .map_or(Distribution::Targets, Distribution::Activity),
        };
        let pace = match (exercise.modality, exercise.activity) {
            (Modality::Swimming, _) => Some(cardio::SWIM_PACE),
            (_, Some(activity)) => activity.reference_pace(),
            (_, None) => None,
        };

        let zone_time: f64 = set
            .zones
            .iter()
            .flat_map(|zones| zones.0)
            .map(|time| time.as_secs_f64() / 60.0)
            .sum();
        // v4: a zero duration says nothing about the time spent.
        let duration = set
            .duration
            .filter(|duration| self != Self::WeightedV4 || !duration.is_zero());
        let minutes = if let Some(duration) = duration {
            duration.as_secs_f64() / 60.0
        } else if zone_time > 0.0 {
            zone_time
        } else if let Some((distance, pace)) = set.distance.zip(pace) {
            assumed.pace = true;
            pace.minutes_for(distance)
        } else {
            return Err(Skipped::NoVolume);
        };
        if minutes <= 0.0 {
            return Err(Skipped::NoVolume);
        }

        let zones = set.zones.as_ref().and_then(cardio::zone_intensity);
        let average = set.heart_rate.zip(heart);
        let intensity = match (zones, average, set.effort) {
            (Some(weight), _, _) => weight,
            (None, Some((average, heart)), _) => {
                assumed.heart_rate_max = heart.basis == HeartRateMaxBasis::AgePredicted;
                cardio::average_heart_rate_intensity(average, heart)
            }
            (None, None, Some(effort)) => cardio::effort_intensity(effort),
            (None, None, None) => {
                assumed.effort = true;
                cardio::DEFAULT_INTENSITY
            }
        };

        Ok(SetLoad {
            base: SetEquivalents(minutes * intensity / cardio::REFERENCE_MINUTES_PER_SET),
            assumed,
            model: self,
            basis: LoadBasis::Activity,
            distribution,
        })
    }

    /// v1 effort factor and whether it was assumed: RIR 0–3 → 1.0, RIR 4 →
    /// 0.7, RIR ≥ 5 → 0.4; no rating → 0.8 (assumed), except failure sets
    /// which are RIR 0 by definition.
    #[must_use]
    pub fn effort_factor(set: &SetRecord) -> (f64, bool) {
        let Some(effort) = set.effort else {
            return match set.kind {
                SetKind::Failure => (1.0, false),
                SetKind::Warmup | SetKind::Working | SetKind::Drop => (0.8, true),
            };
        };
        let rir = effort.reps_in_reserve();
        let factor = if rir <= 3.0 {
            1.0
        } else if rir <= 4.0 {
            0.7
        } else {
            0.4
        };
        (factor, false)
    }

    /// v1 intensity factor for a load at `relative` × 1RM: neutral (1.0)
    /// from 60 % up, falling linearly to 0.5 at 30 % and flat below.
    #[must_use]
    pub fn intensity_factor(relative: f64) -> f64 {
        const NEUTRAL_FROM: f64 = 0.60;
        const FLOOR_AT: f64 = 0.30;
        const FLOOR: f64 = 0.5;
        if relative >= NEUTRAL_FROM {
            1.0
        } else if relative <= FLOOR_AT {
            FLOOR
        } else {
            FLOOR + (1.0 - FLOOR) * (relative - FLOOR_AT) / (NEUTRAL_FROM - FLOOR_AT)
        }
    }
}

crate::codes!(LoadModel {
    WeightedV1 = 1,
    WeightedV2 = 2,
    WeightedV3 = 3,
    WeightedV4 = 4,
});
