//! Calibration tests: finding a working load at a declared effort
//! (`docs/science/calibration.md`).
//!
//! The working-load test asks for [`TARGET_REPS`] reps stopping
//! [`TARGET_RIR`] short of failure. Each attempt is a logged set; its load,
//! reps and the reps in reserve the user declares give an estimated
//! one-rep max (the same Epley-with-RIR formula as records,
//! [`OneRepMax`]), and from it the load that would have hit the target.

use crate::exercise::{ExerciseId, Modality};
use crate::plan::CalibrationProtocol;
use crate::session::{Effort, Rir, SetRecord};
use crate::strength::OneRepMax;
use crate::units::Mass;

/// Reps the working-load test asks for.
pub const TARGET_REPS: u16 = 10;
/// Reps in reserve the working-load test stops at.
pub const TARGET_RIR: u8 = 2;
/// Reps in reserve from which an attempt was too easy to say much ("4 or
/// more" on the scale).
pub const EASY_RIR: u8 = 4;
/// Tests a calibration week asks for at most.
pub const MAX_TESTS: usize = 6;
/// Tests offered on one day at most: each takes several attempts with
/// their rests, about ten minutes [convention].
pub const TESTS_PER_DAY: usize = 2;

/// The test an exercise takes: a working load for loaded lifts, reps at
/// the declared effort for bodyweight ones; `None` for kinds without a
/// strength test (cardio, swimming).
#[must_use]
pub const fn protocol_for(modality: Modality) -> Option<CalibrationProtocol> {
    match modality {
        Modality::Strength => Some(CalibrationProtocol::WorkingLoad),
        Modality::Calisthenics => Some(CalibrationProtocol::RepsTest),
        Modality::Cardio | Modality::Swimming => None,
    }
}

/// The exercises a calibration week tests: the first [`MAX_TESTS`]
/// different exercises with a strength test, in the order given (the
/// routine's order).
#[must_use]
pub fn battery(
    exercises: impl IntoIterator<Item = (ExerciseId, Modality)>,
) -> Vec<(ExerciseId, CalibrationProtocol)> {
    let mut tests: Vec<(ExerciseId, CalibrationProtocol)> = Vec::new();
    for (exercise, modality) in exercises {
        if tests.len() == MAX_TESTS {
            break;
        }
        let Some(protocol) = protocol_for(modality) else {
            continue;
        };
        if !tests.iter().any(|(seen, _)| *seen == exercise) {
            tests.push((exercise, protocol));
        }
    }
    tests
}

/// How an attempt went against the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// [`EASY_RIR`] or more in reserve: go heavier and try again.
    TooEasy,
    /// One to three in reserve: close enough to read the working load.
    OnTarget,
    /// Nothing left: the estimate holds, the next sessions go lighter.
    AtLimit,
}

/// One attempt of a test: what was lifted and how it felt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    /// External load (`None` for bodyweight).
    pub load: Option<Mass>,
    /// Reps done.
    pub reps: u16,
    /// Reps in reserve declared ([`EASY_RIR`] stands for "that many or
    /// more").
    pub rir: Rir,
}

/// What an attempt says about the working load.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    /// Load for [`TARGET_REPS`] reps at [`TARGET_RIR`] in reserve, rounded
    /// down to 0.5 kg.
    pub working: Mass,
    /// Estimated one-rep max.
    pub one_rep_max: OneRepMax,
}

impl Attempt {
    /// Reps the user could have done in all (reps plus reserve).
    #[must_use]
    pub fn reps_possible(self) -> u16 {
        self.reps.saturating_add(u16::from(self.rir.get()))
    }

    /// How it went against the target.
    #[must_use]
    pub const fn verdict(self) -> Verdict {
        match self.rir.get() {
            0 => Verdict::AtLimit,
            rir if rir >= EASY_RIR => Verdict::TooEasy,
            _ => Verdict::OnTarget,
        }
    }

    /// The set this attempt logs.
    #[must_use]
    pub const fn set(self, exercise: ExerciseId) -> SetRecord {
        let mut set = SetRecord::new(exercise).with_reps(self.reps);
        set.load = self.load;
        set.with_effort(Effort::Rir(self.rir))
    }

    /// The working load it points to; `None` without a load, or too far
    /// from failure to estimate (the records' cut, past 15 reps).
    #[must_use]
    pub fn estimate(self, exercise: ExerciseId) -> Option<Estimate> {
        let one_rep_max = OneRepMax::estimate(&self.set(exercise))?;
        let target = f64::from(TARGET_REPS) + f64::from(TARGET_RIR);
        let working = one_rep_max.kg / (1.0 + target / 30.0);
        Some(Estimate {
            working: round_down_half_kg(working)?,
            one_rep_max,
        })
    }

    /// Load to try next after a [`Verdict::TooEasy`] attempt: the estimate,
    /// and at least `step` more than this attempt. `None` for other
    /// verdicts or without a load.
    #[must_use]
    pub fn next_load(self, exercise: ExerciseId, step: Mass) -> Option<Mass> {
        if self.verdict() != Verdict::TooEasy {
            return None;
        }
        let load = self.load?;
        let floor = Mass::from_grams(load.grams().saturating_add(step.grams()));
        Some(
            self.estimate(exercise)
                .map_or(floor, |estimate| estimate.working.max(floor)),
        )
    }
}

fn round_down_half_kg(kg: f64) -> Option<Mass> {
    let halves = (kg * 2.0).floor() / 2.0;
    Mass::from_kg(halves)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exercise() -> ExerciseId {
        ExerciseId::from(uuid::Uuid::from_u128(1))
    }

    fn attempt(kg: f64, reps: u16, rir: u8) -> Attempt {
        Attempt {
            load: Mass::from_kg(kg),
            reps,
            rir: Rir::new(rir).expect("rir"),
        }
    }

    #[test]
    fn ten_reps_two_in_reserve_is_the_working_load() {
        let estimate = attempt(20.0, 10, 2).estimate(exercise()).expect("estimate");
        assert_eq!(estimate.working, Mass::from_grams(20_000));
        assert!((estimate.one_rep_max.kg - 28.0).abs() < 1e-9);
        assert_eq!(attempt(20.0, 10, 2).verdict(), Verdict::OnTarget);
    }

    #[test]
    fn an_easy_attempt_points_higher() {
        let easy = attempt(12.0, 10, 4);
        assert_eq!(easy.verdict(), Verdict::TooEasy);
        assert_eq!(easy.reps_possible(), 14);
        // 12 × (1 + 14/30) = 17.6 → 17.6 / 1.4 = 12.57 → 12.5, below 12 + 2.5.
        assert_eq!(
            easy.next_load(exercise(), Mass::from_grams(2_500)),
            Some(Mass::from_grams(14_500))
        );
        assert_eq!(
            attempt(20.0, 10, 2).next_load(exercise(), Mass::from_grams(2_500)),
            None
        );
    }

    #[test]
    fn bodyweight_and_far_from_failure_have_no_load_estimate() {
        let pull_up = Attempt {
            load: None,
            reps: 8,
            rir: Rir::new(2).expect("rir"),
        };
        assert_eq!(pull_up.estimate(exercise()), None);
        assert_eq!(attempt(10.0, 14, 4).estimate(exercise()), None);
        assert_eq!(attempt(10.0, 10, 0).verdict(), Verdict::AtLimit);
    }

    #[test]
    fn the_battery_takes_strength_exercises_once_in_order() {
        let id = |n| ExerciseId::from(uuid::Uuid::from_u128(n));
        let tests = battery([
            (id(1), Modality::Strength),
            (id(2), Modality::Cardio),
            (id(1), Modality::Strength),
            (id(3), Modality::Calisthenics),
        ]);
        assert_eq!(
            tests,
            [
                (id(1), CalibrationProtocol::WorkingLoad),
                (id(3), CalibrationProtocol::RepsTest),
            ]
        );
        let many = battery((10..20).map(|n| (id(n), Modality::Strength)));
        assert_eq!(many.len(), MAX_TESTS);
    }
}
