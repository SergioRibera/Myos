//! Per-muscle, per-side load totals over a span of training days.

use std::collections::{BTreeMap, HashMap};

use jiff::ToSpan;
use jiff::civil::{Date, Weekday};

use crate::cardio::{HeartRateMax, HeartRateReference};
use crate::exercise::{ExerciseId, ExerciseLookup};
use crate::load::{LoadModel, SetEquivalents, Skipped};
use crate::muscle::Muscle;
use crate::session::{Session, Side};
use crate::strength::OneRepMax;

/// Inclusive span of training days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DaySpan {
    first: Date,
    last: Date,
}

impl DaySpan {
    /// Days `first ..= last`; `None` when `last` is before `first`.
    #[must_use]
    pub fn new(first: Date, last: Date) -> Option<Self> {
        (first <= last).then_some(Self { first, last })
    }

    /// The ISO week (Monday to Sunday) containing `day`.
    ///
    /// # Panics
    ///
    /// Never for dates the app produces: only within six days of
    /// [`Date::MIN`] / [`Date::MAX`].
    #[must_use]
    pub fn iso_week(day: Date) -> Self {
        Self::week_of(day, Weekday::Monday)
    }

    /// The seven days starting on a `start` that contain `day` (the user's
    /// week: Sunday to Saturday, Saturday to Friday, ...).
    ///
    /// # Panics
    ///
    /// Never for dates the app produces: only within six days of
    /// [`Date::MIN`] / [`Date::MAX`].
    #[must_use]
    pub fn week_of(day: Date, start: Weekday) -> Self {
        let back = i64::from(day.weekday().since(start));
        let first = day
            .checked_sub(back.days())
            .expect("invariant: training days are far from Date::MIN");
        let last = first
            .checked_add(6.days())
            .expect("invariant: training days are far from Date::MAX");
        Self { first, last }
    }

    /// First day.
    #[must_use]
    pub const fn first(self) -> Date {
        self.first
    }

    /// The same span `weeks` weeks earlier (later when negative); `None`
    /// past the calendar's ends.
    #[must_use]
    pub fn shifted_weeks(self, weeks: i64) -> Option<Self> {
        let days = weeks.checked_mul(7)?;
        Some(Self {
            first: self.first.checked_sub(days.days()).ok()?,
            last: self.last.checked_sub(days.days()).ok()?,
        })
    }

    /// Last day (inclusive).
    #[must_use]
    pub const fn last(self) -> Date {
        self.last
    }

    /// Whether `day` falls in the span.
    #[must_use]
    pub fn contains(self, day: Date) -> bool {
        (self.first..=self.last).contains(&day)
    }

    /// Every day of the span, in order.
    pub fn days(self) -> impl Iterator<Item = Date> {
        let last = self.last;
        std::iter::successors(Some(self.first), move |day| {
            day.tomorrow().ok().filter(|next| *next <= last)
        })
    }
}

/// Load on the two sides of one muscle. Bilateral sets credit both sides,
/// unilateral sets only theirs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SideVolume {
    /// Left side.
    pub left: SetEquivalents,
    /// Right side.
    pub right: SetEquivalents,
}

impl SideVolume {
    /// Volume of the muscle as a whole: the mean of both sides, so one left
    /// set plus one right set count as one set.
    #[must_use]
    pub const fn total(self) -> SetEquivalents {
        self.left.mean(self.right)
    }

    fn credit(&mut self, side: Side, amount: SetEquivalents) {
        match side {
            Side::Both => {
                self.left += amount;
                self.right += amount;
            }
            Side::Left => self.left += amount,
            Side::Right => self.right += amount,
        }
    }
}

/// Load per muscle and side.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MuscleVolume {
    by_muscle: [SideVolume; Muscle::COUNT],
}

impl MuscleVolume {
    /// Load on `muscle`.
    #[must_use]
    pub const fn get(&self, muscle: Muscle) -> SideVolume {
        self.by_muscle[muscle.index()]
    }

    /// Every muscle with its load, in [`Muscle::ALL`] order.
    pub fn iter(&self) -> impl Iterator<Item = (Muscle, SideVolume)> + '_ {
        Muscle::ALL.into_iter().zip(self.by_muscle)
    }

    /// Replace the load on `muscle` (rebuilding a cached report).
    pub const fn set(&mut self, muscle: Muscle, volume: SideVolume) {
        self.by_muscle[muscle.index()] = volume;
    }

    fn credit(&mut self, muscle: Muscle, side: Side, amount: SetEquivalents) {
        self.by_muscle[muscle.index()].credit(side, amount);
    }
}

/// Where the engine finds the person's reference values: an exercise's
/// reference 1RM and the maximum heart rate on a day.
pub trait ReferenceLookup {
    /// Reference estimate for `exercise`, if any.
    fn reference(&self, exercise: ExerciseId) -> Option<OneRepMax>;

    /// Maximum heart rate in force on `day`, if known. Without one, an
    /// average heart rate does not set intensity.
    fn heart_rate_max(&self, _day: Date) -> Option<HeartRateMax> {
        None
    }
}

/// 1RM references plus the heart-rate reference of the person.
#[derive(Debug, Clone, Copy)]
pub struct WithHeartRate<'a, R: ?Sized> {
    /// 1RM references.
    pub references: &'a R,
    /// Heart-rate reference.
    pub heart: HeartRateReference,
}

impl<R: ReferenceLookup + ?Sized> ReferenceLookup for WithHeartRate<'_, R> {
    fn reference(&self, exercise: ExerciseId) -> Option<OneRepMax> {
        self.references.reference(exercise)
    }

    fn heart_rate_max(&self, day: Date) -> Option<HeartRateMax> {
        self.heart.max_on(day)
    }
}

/// No reference: every intensity is taken as neutral (and flagged).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoReferences;

impl ReferenceLookup for NoReferences {
    fn reference(&self, _exercise: ExerciseId) -> Option<OneRepMax> {
        None
    }
}

/// Best estimated 1RM per exercise over some history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BestOneRepMax {
    best: HashMap<ExerciseId, OneRepMax>,
}

impl BestOneRepMax {
    /// Best estimate per exercise over `sessions`. Pass the history before
    /// the span being measured so a session is never its own reference.
    #[must_use]
    pub fn from_sessions<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Self {
        let mut best: HashMap<ExerciseId, OneRepMax> = HashMap::new();
        let estimates = sessions.into_iter().flat_map(|session| {
            session
                .sets
                .iter()
                .filter_map(|set| Some((set.exercise, OneRepMax::estimate(set)?)))
        });
        for (exercise, estimate) in estimates {
            best.entry(exercise)
                .and_modify(|current| {
                    if estimate.kg > current.kg {
                        *current = estimate;
                    }
                })
                .or_insert(estimate);
        }
        Self { best }
    }
}

impl ReferenceLookup for BestOneRepMax {
    fn reference(&self, exercise: ExerciseId) -> Option<OneRepMax> {
        self.best.get(&exercise).copied()
    }
}

/// Load totals over a span, with what was left out or assumed.
#[derive(Debug, Clone, PartialEq)]
pub struct VolumeReport {
    /// Span measured.
    pub span: DaySpan,
    /// Formula used.
    pub model: LoadModel,
    /// Load per muscle and side, estimated load included.
    pub volume: MuscleVolume,
    /// The part of [`VolumeReport::volume`] that is an estimate (cardio and
    /// swimming): the UI labels it as such.
    pub estimated: MuscleVolume,
    /// Sets that contributed load.
    pub counted_sets: u32,
    /// Counted sets whose load is an estimate (cardio and swimming).
    pub estimated_sets: u32,
    /// Counted sets without an effort rating (cardio and swimming: without
    /// heart-rate zones or an effort rating).
    pub effort_assumed_sets: u32,
    /// Counted sets without a reference 1RM (intensity taken as neutral).
    pub intensity_unknown_sets: u32,
    /// Counted cardio and swimming sets timed from their distance.
    pub pace_assumed_sets: u32,
    /// Counted swimming sets without a stroke (freestyle assumed).
    pub stroke_assumed_sets: u32,
    /// Counted cardio and swimming sets whose intensity came from the
    /// average heart rate against a maximum predicted from age.
    pub heart_rate_max_assumed_sets: u32,
    /// Sets left out, by reason.
    pub skipped: BTreeMap<SkipReason, u32>,
}

/// Why a set is missing from a [`VolumeReport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkipReason {
    /// The load model left it out.
    Load(Skipped),
    /// The exercise is not in the catalog (deleted custom exercise, catalog
    /// not synced yet).
    UnknownExercise,
}

impl VolumeReport {
    /// Total load of the sessions whose training day falls in `span`.
    #[must_use]
    pub fn compute<'a>(
        span: DaySpan,
        model: LoadModel,
        sessions: impl IntoIterator<Item = &'a Session>,
        exercises: &(impl ExerciseLookup + ?Sized),
        references: &impl ReferenceLookup,
    ) -> Self {
        let mut report = Self {
            span,
            model,
            volume: MuscleVolume::default(),
            estimated: MuscleVolume::default(),
            counted_sets: 0,
            estimated_sets: 0,
            effort_assumed_sets: 0,
            intensity_unknown_sets: 0,
            pace_assumed_sets: 0,
            stroke_assumed_sets: 0,
            heart_rate_max_assumed_sets: 0,
            skipped: BTreeMap::new(),
        };
        let sets = sessions
            .into_iter()
            .filter(|session| span.contains(session.day))
            .flat_map(|session| {
                let heart = references.heart_rate_max(session.day);
                session.sets.iter().map(move |set| (set, heart))
            });
        for (set, heart) in sets {
            let Some(exercise) = exercises.exercise(set.exercise) else {
                report.skip(SkipReason::UnknownExercise);
                continue;
            };
            match model.set_load_with(set, exercise, references.reference(set.exercise), heart) {
                Ok(load) => {
                    let estimate = load.is_estimate();
                    report.counted_sets += 1;
                    report.estimated_sets += u32::from(estimate);
                    report.effort_assumed_sets += u32::from(load.assumed.effort);
                    report.intensity_unknown_sets += u32::from(load.assumed.intensity);
                    report.pace_assumed_sets += u32::from(load.assumed.pace);
                    report.stroke_assumed_sets += u32::from(load.assumed.stroke);
                    report.heart_rate_max_assumed_sets += u32::from(load.assumed.heart_rate_max);
                    for (muscle, amount) in load.per_muscle(exercise) {
                        report.volume.credit(muscle, set.side, amount);
                        if estimate {
                            report.estimated.credit(muscle, set.side, amount);
                        }
                    }
                }
                Err(skipped) => report.skip(SkipReason::Load(skipped)),
            }
        }
        report
    }

    fn skip(&mut self, reason: SkipReason) {
        *self.skipped.entry(reason).or_default() += 1;
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{Weekday, date};

    use super::DaySpan;

    #[test]
    fn weeks_start_on_the_chosen_day() {
        // Wednesday 18 November 2026.
        let day = date(2026, 11, 18);
        let monday = DaySpan::week_of(day, Weekday::Monday);
        assert_eq!(
            (monday.first(), monday.last()),
            (date(2026, 11, 16), date(2026, 11, 22))
        );
        assert_eq!(monday, DaySpan::iso_week(day));
        let sunday = DaySpan::week_of(day, Weekday::Sunday);
        assert_eq!(
            (sunday.first(), sunday.last()),
            (date(2026, 11, 15), date(2026, 11, 21))
        );
        let saturday = DaySpan::week_of(day, Weekday::Saturday);
        assert_eq!(saturday.first(), date(2026, 11, 14));
        // The start day itself begins its week.
        assert_eq!(
            DaySpan::week_of(date(2026, 11, 15), Weekday::Sunday).first(),
            date(2026, 11, 15)
        );
        assert_eq!(
            sunday.shifted_weeks(1).map(DaySpan::first),
            Some(date(2026, 11, 8))
        );
    }
}
