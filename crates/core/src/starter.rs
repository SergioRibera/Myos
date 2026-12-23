//! A starter routine built from the goal, the level, the training days,
//! the kinds trained and the equipment (versioned).
//!
//! Deterministic: the same inputs and exercises give the same plan,
//! whatever order the exercises come in. Every number is version 1 of the
//! generator ([`StarterModel::V1`]), derived and cited in
//! `docs/science/starter-routine.md`; changing one needs a new version.
//!
//! - **Days.** Strength days = the user's training days capped by level
//!   (2–3 a week for novices, 3–4 intermediate, 4–5 advanced).
//! - **Split.** Full body up to three days, upper / lower at four, upper /
//!   lower / push / pull / legs at five: every main muscle twice a week
//!   from two days on.
//! - **Exercises.** Each day is a list of slots (a muscle and, for
//!   compound slots, a movement pattern). A slot takes a staple lift when
//!   one fits (curated list), else the catalog exercise that works the
//!   muscle most; a slot that repeats in the week takes the next choice.
//!   Exercises must fit the kinds trained, the equipment and the level.
//!   A slot nothing fits is left out and reported ([`StarterPlan::missing`]).
//! - **Sets.** Weekly sets per muscle start at the goal's range minimum for
//!   beginners and halfway to the target otherwise ([`RangeModel`]), split
//!   over the muscle's slots at 2–4 sets each, never above the range's
//!   upper bound (sets where a muscle helps count by their share).
//! - **Reps, rest, effort.** By goal and level ([`Prescription`]).

use std::collections::BTreeMap;
use std::time::Duration;

use uuid::Uuid;

use crate::code::CodeSet;
use crate::equipment::EquipmentSet;
use crate::exercise::{Exercise, ExerciseId, Modality};
use crate::id::Id;
use crate::movement::MovementPattern;
use crate::muscle::{Muscle, MuscleRole, Share};
use crate::profile::{Goal, Level, TrainingHabits};
use crate::ranges::{ActivePhase, RangeInputs, RangeModel};
use crate::routine::{
    BlockKind, EffortTarget, Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem,
};
use crate::session::Rir;

/// Version of the starter generator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StarterModel {
    /// `docs/science/starter-routine.md`, version 1.
    V1,
    /// Version 2: people who start or restart begin with short sessions on
    /// machines and simple lifts, and grow into the longer ones.
    #[default]
    V2,
}

crate::codes!(StarterModel { V1 = 1, V2 = 2 });

/// How far along the user is, for how much the routine asks (version 2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Stage {
    /// The first sessions of a beginner, or of anyone calibrating after a
    /// break: few exercises, two sets each.
    Easing,
    /// The first sessions are done: one more exercise, up to three sets.
    Building,
    /// Trained already: the level and goal decide.
    #[default]
    Usual,
}

impl Stage {
    /// Finished sessions after which the first stage ends [convention]:
    /// two weeks at three days a week.
    pub const EASING_SESSIONS: usize = 6;

    /// The stage of a user of `level`, `calibrating` or not, with
    /// `sessions` logged lately.
    #[must_use]
    pub const fn of(level: Level, calibrating: bool, sessions: usize) -> Self {
        if !matches!(level, Level::Beginner) && !calibrating {
            Self::Usual
        } else if sessions < Self::EASING_SESSIONS {
            Self::Easing
        } else {
            Self::Building
        }
    }
}

/// How the week is divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Split {
    /// Every day trains the whole body (one to three days).
    FullBody,
    /// Upper and lower days, alternating (four days).
    UpperLower,
    /// Upper, lower, push, pull and legs (five days).
    UpperLowerPushPullLegs,
}

crate::codes!(Split {
    FullBody = 1,
    UpperLower = 2,
    UpperLowerPushPullLegs = 3,
});

/// What one day trains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayFocus {
    /// The whole body.
    FullBody,
    /// Chest, back, shoulders, arms.
    Upper,
    /// Hips, legs, trunk.
    Lower,
    /// Pressing muscles.
    Push,
    /// Pulling muscles.
    Pull,
    /// Legs and trunk.
    Legs,
}

/// A place in a day: a muscle and, for compound lifts, the pattern that
/// trains it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    /// Knee-dominant lift (squat, leg press).
    Squat,
    /// Hip-dominant lift (deadlift variations).
    Hinge,
    /// Horizontal press (bench press, push-up).
    HorizontalPush,
    /// Row.
    HorizontalPull,
    /// Overhead press.
    VerticalPush,
    /// Pull-up or pulldown.
    VerticalPull,
    /// Lunge or split squat.
    Lunge,
    /// Hip thrust or glute bridge.
    HipThrust,
    /// Leg curl.
    LegCurl,
    /// Calf raise.
    Calves,
    /// Lateral raise.
    LateralRaise,
    /// Rear deltoid work.
    RearDelts,
    /// Curl.
    Biceps,
    /// Triceps extension.
    Triceps,
    /// Trunk flexion or a plank.
    Core,
}

impl Slot {
    /// Muscle the slot is for.
    #[must_use]
    pub const fn muscle(self) -> Muscle {
        match self {
            Self::Squat | Self::Lunge => Muscle::Quadriceps,
            Self::Hinge | Self::LegCurl => Muscle::Hamstrings,
            Self::HorizontalPush => Muscle::Chest,
            Self::HorizontalPull | Self::VerticalPull => Muscle::UpperBack,
            Self::VerticalPush => Muscle::FrontDeltoids,
            Self::HipThrust => Muscle::Glutes,
            Self::Calves => Muscle::Calves,
            Self::LateralRaise => Muscle::LateralDeltoids,
            Self::RearDelts => Muscle::RearDeltoids,
            Self::Biceps => Muscle::Biceps,
            Self::Triceps => Muscle::Triceps,
            Self::Core => Muscle::Abs,
        }
    }

    /// Patterns an exercise should have (any of them); empty for slots
    /// that take any exercise working the muscle.
    #[must_use]
    pub const fn patterns(self) -> &'static [MovementPattern] {
        match self {
            Self::Squat => &[MovementPattern::Squat],
            Self::Hinge | Self::HipThrust => &[MovementPattern::Hinge],
            Self::HorizontalPush => &[MovementPattern::HorizontalPush],
            Self::HorizontalPull => &[MovementPattern::HorizontalPull],
            Self::VerticalPush => &[MovementPattern::VerticalPush],
            Self::VerticalPull => &[MovementPattern::VerticalPull],
            Self::Lunge => &[MovementPattern::Lunge],
            Self::Core => &[
                MovementPattern::TrunkFlexion,
                MovementPattern::TrunkStability,
            ],
            Self::LegCurl
            | Self::Calves
            | Self::LateralRaise
            | Self::RearDelts
            | Self::Biceps
            | Self::Triceps => &[MovementPattern::Isolation],
        }
    }

    /// Multi-joint lift (longer rest, the goal's rep range).
    #[must_use]
    pub const fn compound(self) -> bool {
        matches!(
            self,
            Self::Squat
                | Self::Hinge
                | Self::HorizontalPush
                | Self::HorizontalPull
                | Self::VerticalPush
                | Self::VerticalPull
                | Self::Lunge
                | Self::HipThrust
        )
    }

    /// Staple lifts for the slot, preferred in this order when they fit
    /// (catalog slugs; [convention]: the common lifts of the catalog).
    #[must_use]
    pub const fn staples(self) -> &'static [&'static str] {
        match self {
            Self::Squat => &[
                "barbell-squat",
                "goblet-squat",
                "leg-press",
                "hack-squat",
                "bodyweight-squat",
            ],
            Self::Hinge => &[
                "romanian-deadlift",
                "stiff-legged-dumbbell-deadlift",
                "trap-bar-deadlift",
                "barbell-deadlift",
                "hyperextensions-back-extensions",
                "single-leg-glute-bridge",
            ],
            Self::HorizontalPush => &[
                "barbell-bench-press---medium-grip",
                "dumbbell-bench-press",
                "incline-dumbbell-press",
                "pushups",
                "dips---chest-version",
            ],
            Self::HorizontalPull => &[
                "seated-cable-rows",
                "one-arm-dumbbell-row",
                "bent-over-barbell-row",
                "bent-over-two-dumbbell-row",
                "inverted-row",
            ],
            Self::VerticalPush => &[
                "seated-dumbbell-press",
                "standing-military-press",
                "dumbbell-shoulder-press",
                "arnold-dumbbell-press",
            ],
            Self::VerticalPull => &[
                "wide-grip-lat-pulldown",
                "pullups",
                "chin-up",
                "close-grip-front-lat-pulldown",
            ],
            Self::Lunge => &[
                "split-squat-with-dumbbells",
                "dumbbell-lunges",
                "barbell-walking-lunge",
                "bodyweight-walking-lunge",
                "dumbbell-step-ups",
            ],
            Self::HipThrust => &[
                "barbell-hip-thrust",
                "barbell-glute-bridge",
                "single-leg-glute-bridge",
            ],
            Self::LegCurl => &["lying-leg-curls", "seated-leg-curl"],
            Self::Calves => &["standing-calf-raises", "seated-calf-raise"],
            Self::LateralRaise => &["side-lateral-raise"],
            Self::RearDelts => &["face-pull", "reverse-flyes"],
            Self::Biceps => &[
                "dumbbell-bicep-curl",
                "barbell-curl",
                "hammer-curls",
                "ez-bar-curl",
            ],
            Self::Triceps => &[
                "triceps-pushdown",
                "standing-dumbbell-triceps-extension",
                "tricep-dumbbell-kickback",
                "dips---triceps-version",
            ],
            Self::Core => &["plank", "crunches", "cable-crunch"],
        }
    }

    /// Staples for someone who starts: machines, cables and lifts that need
    /// no bar on the back or over the face come first [convention]. Machines
    /// and free weights give similar strength and growth
    /// (`docs/science/starter-routine.md` [8]).
    #[must_use]
    pub const fn first_staples(self) -> &'static [&'static str] {
        match self {
            Self::Squat => &[
                "leg-press",
                "goblet-squat",
                "dumbbell-squat",
                "bodyweight-squat",
            ],
            Self::HorizontalPush => &[
                "machine-bench-press",
                "leverage-chest-press",
                "dumbbell-bench-press",
                "incline-push-up",
                "pushups",
            ],
            Self::HorizontalPull => &[
                "seated-cable-rows",
                "leverage-iso-row",
                "one-arm-dumbbell-row",
                "inverted-row",
            ],
            Self::VerticalPush => &[
                "machine-shoulder-military-press",
                "leverage-shoulder-press",
                "seated-dumbbell-press",
            ],
            Self::VerticalPull => &["wide-grip-lat-pulldown", "close-grip-front-lat-pulldown"],
            Self::HipThrust => &["butt-lift-bridge", "single-leg-glute-bridge"],
            Self::LegCurl => &["seated-leg-curl", "lying-leg-curls"],
            Self::Lunge => &[
                "leg-extensions",
                "split-squat-with-dumbbells",
                "dumbbell-step-ups",
            ],
            // Counted in reps, unlike a plank.
            Self::Core => &["crunches", "dead-bug"],
            Self::Hinge
            | Self::Calves
            | Self::LateralRaise
            | Self::RearDelts
            | Self::Biceps
            | Self::Triceps => self.staples(),
        }
    }
}

/// Id the bundled catalog gives the exercise with `slug` (UUID v5 of
/// `https://myos.app/catalog/exercise:<slug>`).
#[must_use]
pub fn catalog_exercise_id(slug: &str) -> ExerciseId {
    Id::from(Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("https://myos.app/catalog/exercise:{slug}").as_bytes(),
    ))
}

/// What the starter routine is built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarterInputs {
    /// Goal.
    pub goal: Goal,
    /// Level.
    pub level: Level,
    /// Kinds trained and days a week; `None` until answered.
    pub habits: Option<TrainingHabits>,
    /// Equipment of the default profile; `None` when not said (no filter).
    pub equipment: Option<EquipmentSet>,
    /// Age in years, for the range's older-adult adjustment.
    pub age: Option<u16>,
    /// How far along the user is (read from version 2 on).
    pub stage: Stage,
}

/// Reps, rest and effort of a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Prescription {
    /// Rep range.
    pub reps: (u16, u16),
    /// Rest after each set.
    pub rest: Duration,
    /// Reps in reserve to stop at.
    pub reps_in_reserve: u8,
}

impl StarterModel {
    /// Strength days a week for `level` out of `wanted`: novices 2–3,
    /// intermediates 3–4, advanced 4–5 (ACSM 2009).
    #[must_use]
    pub const fn strength_days(self, level: Level, wanted: u8) -> u8 {
        let cap = match self {
            Self::V1 | Self::V2 => match level {
                Level::Beginner => 3,
                Level::Intermediate => 4,
                Level::Advanced => 5,
            },
        };
        let wanted = if wanted == 0 { 1 } else { wanted };
        if wanted < cap { wanted } else { cap }
    }

    /// Split and day plan for `days` strength days.
    #[must_use]
    pub const fn split(self, days: u8) -> Split {
        match self {
            Self::V1 | Self::V2 => match days {
                0..=3 => Split::FullBody,
                4 => Split::UpperLower,
                _ => Split::UpperLowerPushPullLegs,
            },
        }
    }

    /// Reps, rest and effort for `goal`, `level` and a slot.
    #[must_use]
    pub const fn prescription(self, goal: Goal, level: Level, slot: Slot) -> Prescription {
        let (Self::V1 | Self::V2) = self;
        let novice = matches!(level, Level::Beginner);
        let compound = slot.compound();
        let (reps, rest) = match goal {
            // Light loads, many reps, short rest.
            Goal::Endurance => ((15, 20), 60),
            Goal::Health => ((8, 12), 90),
            // Novices start at 8–12 whatever the goal.
            Goal::Strength
            | Goal::Performance
            | Goal::Hypertrophy
            | Goal::Recomposition
            | Goal::FatLoss
                if novice =>
            {
                ((8, 12), if compound { 120 } else { 90 })
            }
            Goal::Strength => (
                if compound { (3, 6) } else { (6, 10) },
                if compound { 180 } else { 90 },
            ),
            Goal::Performance => (
                if compound { (4, 8) } else { (8, 12) },
                if compound { 150 } else { 90 },
            ),
            Goal::Hypertrophy | Goal::Recomposition | Goal::FatLoss => (
                if compound { (6, 12) } else { (10, 15) },
                if compound { 120 } else { 90 },
            ),
        };
        Prescription {
            reps,
            rest: Duration::from_secs(rest),
            reps_in_reserve: if novice { 3 } else { 2 },
        }
    }

    /// The days of `split` for `days` strength days: each day's focus, its
    /// variant (0 = A, 1 = B) and its slots.
    #[must_use]
    pub fn days(self, days: u8) -> Vec<(DayFocus, u8, &'static [Slot])> {
        const FULL_A: &[Slot] = &[
            Slot::Squat,
            Slot::HorizontalPush,
            Slot::HorizontalPull,
            Slot::Hinge,
            Slot::VerticalPush,
            Slot::Core,
        ];
        const FULL_B: &[Slot] = &[
            Slot::Lunge,
            Slot::VerticalPull,
            Slot::HorizontalPush,
            Slot::HipThrust,
            Slot::LateralRaise,
            Slot::Core,
        ];
        const UPPER: &[Slot] = &[
            Slot::HorizontalPush,
            Slot::HorizontalPull,
            Slot::VerticalPush,
            Slot::VerticalPull,
            Slot::Biceps,
            Slot::Triceps,
        ];
        const LOWER: &[Slot] = &[
            Slot::Squat,
            Slot::Hinge,
            Slot::Lunge,
            Slot::LegCurl,
            Slot::Calves,
            Slot::Core,
        ];
        const PUSH: &[Slot] = &[
            Slot::HorizontalPush,
            Slot::VerticalPush,
            Slot::LateralRaise,
            Slot::Triceps,
        ];
        const PULL: &[Slot] = &[
            Slot::VerticalPull,
            Slot::HorizontalPull,
            Slot::RearDelts,
            Slot::Biceps,
        ];
        const LEGS: &[Slot] = &[
            Slot::Squat,
            Slot::HipThrust,
            Slot::LegCurl,
            Slot::Calves,
            Slot::Core,
        ];
        let (Self::V1 | Self::V2) = self;
        match self.split(days) {
            Split::FullBody => match days {
                0 | 1 => vec![(DayFocus::FullBody, 0, FULL_A)],
                2 => vec![
                    (DayFocus::FullBody, 0, FULL_A),
                    (DayFocus::FullBody, 1, FULL_B),
                ],
                _ => vec![
                    (DayFocus::FullBody, 0, FULL_A),
                    (DayFocus::FullBody, 1, FULL_B),
                    (DayFocus::FullBody, 2, FULL_A),
                ],
            },
            Split::UpperLower => vec![
                (DayFocus::Upper, 0, UPPER),
                (DayFocus::Lower, 0, LOWER),
                (DayFocus::Upper, 1, UPPER),
                (DayFocus::Lower, 1, LOWER),
            ],
            Split::UpperLowerPushPullLegs => vec![
                (DayFocus::Upper, 0, UPPER),
                (DayFocus::Lower, 0, LOWER),
                (DayFocus::Push, 0, PUSH),
                (DayFocus::Pull, 0, PULL),
                (DayFocus::Legs, 0, LEGS),
            ],
        }
    }

    /// The full-body days of someone who starts, for `days` strength days:
    /// the third repeats the first, so its lifts are practised again.
    fn first_days(stage: Stage, days: u8) -> Vec<(DayFocus, u8, &'static [Slot])> {
        const EASING_A: &[Slot] = &[
            Slot::Squat,
            Slot::HorizontalPush,
            Slot::HorizontalPull,
            Slot::Core,
        ];
        const EASING_B: &[Slot] = &[
            Slot::HipThrust,
            Slot::VerticalPull,
            Slot::VerticalPush,
            Slot::Core,
        ];
        const BUILDING_A: &[Slot] = &[
            Slot::Squat,
            Slot::HorizontalPush,
            Slot::HorizontalPull,
            Slot::LegCurl,
            Slot::Core,
        ];
        const BUILDING_B: &[Slot] = &[
            Slot::HipThrust,
            Slot::VerticalPull,
            Slot::VerticalPush,
            Slot::Lunge,
            Slot::Core,
        ];
        let (a, b) = match stage {
            Stage::Easing => (EASING_A, EASING_B),
            Stage::Building | Stage::Usual => (BUILDING_A, BUILDING_B),
        };
        [
            (DayFocus::FullBody, 0, a),
            (DayFocus::FullBody, 1, b),
            (DayFocus::FullBody, 2, a),
        ]
        .into_iter()
        .take(usize::from(days.clamp(1, 3)))
        .collect()
    }

    /// The stage the plan is built for; version 1 knew none.
    const fn stage(self, inputs: &StarterInputs) -> Stage {
        match self {
            Self::V1 => Stage::Usual,
            Self::V2 => inputs.stage,
        }
    }

    /// The starter plan for `inputs` from `exercises` (the catalog's active
    /// exercises).
    ///
    /// # Errors
    ///
    /// [`StarterError::NoExercises`] when no slot of any day has an
    /// exercise that fits.
    pub fn plan<'a>(
        self,
        inputs: &StarterInputs,
        exercises: impl IntoIterator<Item = &'a Exercise>,
    ) -> Result<StarterPlan, StarterError> {
        let exercises: Vec<&Exercise> = exercises.into_iter().collect();
        let stage = self.stage(inputs);
        let starting = stage != Stage::Usual;
        // Whoever starts again trains as a beginner until the base is back.
        let inputs = &StarterInputs {
            level: if starting {
                Level::Beginner
            } else {
                inputs.level
            },
            ..*inputs
        };
        let wanted = inputs.habits.filter(TrainingHabits::is_valid).map_or_else(
            || TrainingHabits::default().days_per_week,
            |habits| habits.days_per_week,
        );
        let strength_days = self.strength_days(inputs.level, wanted);
        let allowed = allowed_modalities(inputs.habits);
        let mut candidates: BTreeMap<Slot, Vec<ExerciseId>> = BTreeMap::new();
        let mut occurrences: BTreeMap<Slot, usize> = BTreeMap::new();
        let mut missing = Vec::new();
        let mut planned: Vec<PlannedDay> = Vec::new();
        let week = if starting {
            Self::first_days(stage, strength_days)
        } else {
            self.days(strength_days)
        };
        for (focus, variant, slots) in week {
            let mut items: Vec<(Slot, ExerciseId)> = Vec::new();
            for &slot in slots {
                let list = candidates.entry(slot).or_insert_with(|| {
                    let staples = if starting {
                        slot.first_staples()
                    } else {
                        slot.staples()
                    };
                    ranked(
                        slot,
                        staples,
                        &exercises,
                        inputs.level,
                        inputs.equipment,
                        allowed,
                    )
                });
                let seen = occurrences.entry(slot).or_insert(0);
                let used: Vec<ExerciseId> = items.iter().map(|(_, id)| *id).collect();
                // Repeating a lift is how a beginner learns it: no rotation.
                let first = if starting { 0 } else { *seen };
                let pick = (0..list.len())
                    .filter_map(|offset| list.get((first + offset) % list.len()))
                    .find(|id| !used.contains(id));
                *seen += 1;
                match pick {
                    Some(&id) => items.push((slot, id)),
                    None => {
                        if !missing.contains(&slot) {
                            missing.push(slot);
                        }
                    }
                }
            }
            if !items.is_empty() {
                planned.push((focus, variant, items));
            }
        }
        if planned.is_empty() {
            return Err(StarterError::NoExercises);
        }
        let sets = self.sets(inputs, &planned, &exercises);
        let mut index = 0;
        let days: Vec<StarterDay> = planned
            .into_iter()
            .map(|(focus, variant, items)| StarterDay {
                focus,
                variant,
                items: items
                    .into_iter()
                    .map(|(slot, exercise)| {
                        let prescription = self.prescription(inputs.goal, inputs.level, slot);
                        let item = StarterItem {
                            slot,
                            exercise,
                            sets: sets.get(index).copied().unwrap_or(2),
                            reps: prescription.reps,
                            rest: prescription.rest,
                            reps_in_reserve: prescription.reps_in_reserve,
                        };
                        index += 1;
                        item
                    })
                    .collect(),
            })
            .collect();
        missing.sort();
        Ok(StarterPlan {
            model: self,
            split: self.split(strength_days),
            minutes: session_minutes(&days),
            days,
            missing,
            assumed_days: inputs.habits.is_none_or(|habits| !habits.is_valid()),
        })
    }

    /// Sets per item, in item order (see the module docs).
    fn sets(
        self,
        inputs: &StarterInputs,
        planned: &[PlannedDay],
        exercises: &[&Exercise],
    ) -> Vec<u16> {
        let items: Vec<(Slot, ExerciseId)> = planned
            .iter()
            .flat_map(|(_, _, items)| items.iter().copied())
            .collect();
        let range_inputs = RangeInputs {
            goal: inputs.goal,
            level: inputs.level,
            age: inputs.age,
            sex: None,
            phase: ActivePhase::DEFAULT,
        };
        let stage = self.stage(inputs);
        if stage == Stage::Easing {
            return vec![EASING_SETS; items.len()];
        }
        let max_sets = match stage {
            Stage::Building => BUILDING_MAX_SETS,
            Stage::Easing | Stage::Usual => MAX_SETS,
        };
        let model = self.ranges();
        let lookup = |id: ExerciseId| exercises.iter().find(|exercise| exercise.id == id);
        // Share of a set each item credits to its slot's muscle (a glute
        // bridge in a hamstring slot counts half).
        let slot_share = |&(slot, id): &(Slot, ExerciseId)| {
            lookup(id).map_or(0, |exercise| {
                u32::from(share_on(exercise, slot.muscle()).basis_points())
            })
        };
        let mut sets: Vec<u16> = items
            .iter()
            .map(|item| {
                let muscle = item.0.muscle();
                let shares: u32 = items
                    .iter()
                    .filter(|other| other.0.muscle() == muscle)
                    .map(slot_share)
                    .sum::<u32>()
                    .max(1);
                let count = u32::try_from(
                    items
                        .iter()
                        .filter(|other| other.0.muscle() == muscle)
                        .count(),
                )
                .unwrap_or(1)
                .max(1);
                let range = model.resolve(muscle, &range_inputs, &[]).range;
                let (min, target, upper) = range.milli();
                let weekly = match inputs.level {
                    Level::Beginner => min,
                    Level::Intermediate | Level::Advanced => min + (target - min) / 2,
                };
                // Sets per item so the slots together credit `weekly`:
                // thousandths of a set × 10 over basis points = sets,
                // whole sets up.
                let per_item = (u64::from(weekly) * 10).div_ceil(u64::from(shares));
                let per_item = u32::try_from(per_item)
                    .unwrap_or(max_sets)
                    .clamp(MIN_SETS, max_sets);
                let upper_sets = upper / 1_000;
                let per_item = if per_item * count > upper_sets {
                    (upper_sets / count).max(1)
                } else {
                    per_item
                };
                u16::try_from(per_item).unwrap_or(2)
            })
            .collect();
        // Muscles that only help (half a set, or the curated share) may
        // add up past their upper bound: take sets off the item that loads
        // them most until they fit.
        for _ in 0..TRIM_LIMIT {
            let credited = credited(&items, &sets, exercises);
            let over = credited.iter().find(|&(&muscle, &milli)| {
                let upper = model.resolve(muscle, &range_inputs, &[]).range.milli().2;
                milli > u64::from(upper)
            });
            let Some((&muscle, _)) = over else { break };
            let heaviest = items
                .iter()
                .enumerate()
                .filter(|&(at, _)| sets.get(at).is_some_and(|&n| n > 1))
                .filter_map(|(at, (_, id))| {
                    lookup(*id).map(|exercise| (at, share_on(exercise, muscle)))
                })
                .filter(|&(_, share)| share > Share::NONE)
                .max_by_key(|&(at, share)| (share, at));
            let Some((at, _)) = heaviest else { break };
            if let Some(n) = sets.get_mut(at) {
                *n -= 1;
            }
        }
        sets
    }

    /// Range model the sets come from.
    #[must_use]
    pub const fn ranges(self) -> RangeModel {
        match self {
            Self::V1 | Self::V2 => RangeModel::ReferenceV2,
        }
    }
}

/// A day while exercises are chosen: focus, variant, slots with their
/// exercise.
type PlannedDay = (DayFocus, u8, Vec<(Slot, ExerciseId)>);

/// Fewest sets per exercise (ACSM 2026: at least two).
const MIN_SETS: u32 = 2;
/// Most sets per exercise in a starter routine [convention].
const MAX_SETS: u32 = 4;
/// Sets per exercise in the first sessions [convention], the least that
/// counts as a dose (ACSM 2026: at least two).
const EASING_SETS: u16 = 2;
/// Most sets per exercise while building up [convention].
const BUILDING_MAX_SETS: u32 = 3;
/// Seconds to reach and set up the next exercise, for the estimate
/// [convention].
const SETUP_SECONDS: u64 = 120;
/// Bound on the trimming loop (every pass removes a set).
const TRIM_LIMIT: usize = 400;
/// Seconds of work per set, for the duration estimate [convention].
const SET_SECONDS: u64 = 40;
/// Warm-up minutes added to each session estimate [convention].
const WARM_UP_MINUTES: u64 = 5;

/// Kinds the routine may use: strength users also get body-weight lifts,
/// calisthenics users only those; anyone else both (everyone benefits from
/// resistance training).
fn allowed_modalities(habits: Option<TrainingHabits>) -> CodeSet<Modality> {
    let both = CodeSet::default()
        .with(Modality::Strength)
        .with(Modality::Calisthenics);
    match habits {
        Some(habits) if habits.modalities.contains(Modality::Strength) => both,
        Some(habits) if habits.modalities.contains(Modality::Calisthenics) => {
            CodeSet::default().with(Modality::Calisthenics)
        }
        Some(_) | None => both,
    }
}

fn share_on(exercise: &Exercise, muscle: Muscle) -> Share {
    exercise
        .targets
        .iter()
        .filter(|target| target.muscle == muscle)
        .map(crate::muscle::MuscleTarget::share)
        .max()
        .unwrap_or(Share::NONE)
}

fn primary_on(exercise: &Exercise, muscle: Muscle) -> bool {
    exercise
        .targets
        .iter()
        .any(|target| target.muscle == muscle && target.role == MuscleRole::Primary)
}

/// Set equivalents per muscle the items credit, thousandths.
fn credited(
    items: &[(Slot, ExerciseId)],
    sets: &[u16],
    exercises: &[&Exercise],
) -> BTreeMap<Muscle, u64> {
    let mut credited: BTreeMap<Muscle, u64> = BTreeMap::new();
    for ((_, id), &count) in items.iter().zip(sets) {
        let Some(exercise) = exercises.iter().find(|exercise| exercise.id == *id) else {
            continue;
        };
        for target in &exercise.targets {
            if target.role == MuscleRole::Stabilizer {
                continue;
            }
            *credited.entry(target.muscle).or_default() +=
                u64::from(count) * u64::from(target.share().basis_points()) / 10;
        }
    }
    credited
}

/// The slot's choices, best first: staples in their order, then the rest
/// by pattern, share on the muscle, closeness to the level, fewest pieces
/// of equipment and id.
fn ranked(
    slot: Slot,
    staples: &[&str],
    exercises: &[&Exercise],
    level: Level,
    equipment: Option<EquipmentSet>,
    allowed: CodeSet<Modality>,
) -> Vec<ExerciseId> {
    let muscle = slot.muscle();
    let patterns = slot.patterns();
    // Jumps, conditioning and locomotion are not the slow, loaded sets a
    // starter routine counts on.
    let explosive = |exercise: &Exercise| {
        [
            MovementPattern::Jump,
            MovementPattern::Conditioning,
            MovementPattern::Locomotion,
        ]
        .into_iter()
        .any(|pattern| exercise.movement.contains(pattern))
    };
    let fits = |exercise: &Exercise| {
        !explosive(exercise)
            && allowed.contains(exercise.modality)
            && exercise.level.is_none_or(|needed| needed <= level)
            && equipment.is_none_or(|available| exercise.equipment.is_subset(available))
            && share_on(exercise, muscle) > Share::NONE
    };
    let staples: Vec<ExerciseId> = staples
        .iter()
        .map(|slug| catalog_exercise_id(slug))
        .collect();
    let mut chosen: Vec<(usize, bool, Share, bool, u32, ExerciseId)> = exercises
        .iter()
        .filter(|exercise| fits(exercise))
        .filter_map(|exercise| {
            let staple = staples
                .iter()
                .position(|id| *id == exercise.id)
                .unwrap_or(usize::MAX);
            let has_pattern = patterns
                .iter()
                .any(|pattern| exercise.movement.contains(*pattern));
            // Outside the staples, the muscle must be a prime mover.
            if staple == usize::MAX && !primary_on(exercise, muscle) {
                return None;
            }
            Some((
                staple,
                has_pattern,
                share_on(exercise, muscle),
                exercise.level == Some(level),
                exercise
                    .equipment
                    .iter()
                    .count()
                    .try_into()
                    .unwrap_or(u32::MAX),
                exercise.id,
            ))
        })
        .collect();
    chosen.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.cmp(&a.1))
            .then(b.2.cmp(&a.2))
            .then(b.3.cmp(&a.3))
            .then(a.4.cmp(&b.4))
            .then(a.5.cmp(&b.5))
    });
    // A slot with a pattern keeps exercises of that pattern when any
    // exists; without one it falls back to anything working the muscle.
    let with_pattern = chosen.iter().any(|entry| entry.1 || entry.0 != usize::MAX);
    chosen
        .into_iter()
        .filter(|entry| !with_pattern || entry.1 || entry.0 != usize::MAX)
        .map(|entry| entry.5)
        .collect()
}

/// Minutes of an average session, rounded to five [estimate].
fn session_minutes(days: &[StarterDay]) -> u16 {
    let total: u64 = days
        .iter()
        .map(|day| {
            let seconds: u64 = day
                .items
                .iter()
                .map(|item| {
                    SETUP_SECONDS + u64::from(item.sets) * (SET_SECONDS + item.rest.as_secs())
                })
                .sum();
            seconds / 60 + WARM_UP_MINUTES
        })
        .sum();
    let count = u64::try_from(days.len()).unwrap_or(1).max(1);
    let average = total / count;
    u16::try_from((average + 2) / 5 * 5).unwrap_or(u16::MAX)
}

/// Minutes of an average day of `content`, rounded to five [estimate]:
/// two minutes to set up each exercise, 40 s of work per set plus its rest
/// (90 s when unset), plus a 5 minute warm-up.
#[must_use]
pub fn routine_minutes(content: &RoutineContent) -> u16 {
    let days: Vec<StarterDay> = content
        .days
        .iter()
        .map(|day| StarterDay {
            focus: DayFocus::FullBody,
            variant: 0,
            items: day
                .blocks
                .iter()
                .flat_map(|block| &block.items)
                .map(|item| StarterItem {
                    slot: Slot::Core,
                    exercise: item.exercise,
                    sets: item.sets,
                    reps: item.reps.unwrap_or((0, 0)),
                    rest: item
                        .rest
                        .unwrap_or(Duration::from_secs(DEFAULT_REST_SECONDS)),
                    reps_in_reserve: 0,
                })
                .collect(),
        })
        .collect();
    session_minutes(&days)
}

/// Rest assumed for items without one, for [`routine_minutes`].
const DEFAULT_REST_SECONDS: u64 = 90;

/// Why no plan could be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StarterError {
    /// No exercise fits any slot (no catalog, or nothing for the equipment
    /// and kinds).
    NoExercises,
}

impl std::fmt::Display for StarterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoExercises => f.write_str("no exercise fits the starter routine"),
        }
    }
}

impl std::error::Error for StarterError {}

/// One exercise of a starter day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StarterItem {
    /// Slot it fills.
    pub slot: Slot,
    /// Exercise.
    pub exercise: ExerciseId,
    /// Working sets.
    pub sets: u16,
    /// Rep range.
    pub reps: (u16, u16),
    /// Rest after each set.
    pub rest: Duration,
    /// Reps in reserve to stop at.
    pub reps_in_reserve: u8,
}

/// One day of the starter routine.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StarterDay {
    /// What it trains.
    pub focus: DayFocus,
    /// 0 = A, 1 = B, 2 = C.
    pub variant: u8,
    /// Exercises, in order.
    pub items: Vec<StarterItem>,
}

/// A starter routine before it is saved.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StarterPlan {
    /// Generator version.
    pub model: StarterModel,
    /// How the week is divided.
    pub split: Split,
    /// Days, in order.
    pub days: Vec<StarterDay>,
    /// Slots no exercise fitted, left out.
    pub missing: Vec<Slot>,
    /// No training days were given: the plan assumed three.
    pub assumed_days: bool,
    /// Average session length, minutes [estimate].
    pub minutes: u16,
}

impl StarterPlan {
    /// Distinct exercises in the plan.
    #[must_use]
    pub fn exercise_count(&self) -> usize {
        let mut ids: Vec<ExerciseId> = self
            .days
            .iter()
            .flat_map(|day| day.items.iter().map(|item| item.exercise))
            .collect();
        ids.sort();
        ids.dedup();
        ids.len()
    }

    /// Exercises of the longest day (what one session holds).
    #[must_use]
    pub fn exercises_per_session(&self) -> usize {
        self.days
            .iter()
            .map(|day| day.items.len())
            .max()
            .unwrap_or(0)
    }

    /// The routine to save, with each day named by `day_name`.
    #[must_use]
    pub fn content(&self, mut day_name: impl FnMut(&StarterDay) -> String) -> RoutineContent {
        RoutineContent {
            days: self
                .days
                .iter()
                .map(|day| RoutineDay {
                    id: Id::generate(),
                    name: day_name(day),
                    weekdays: crate::routine::Weekdays::default(),
                    blocks: day
                        .items
                        .iter()
                        .map(|item| RoutineBlock {
                            kind: BlockKind::Single,
                            rest: None,
                            items: vec![RoutineItem {
                                id: Id::generate(),
                                exercise: item.exercise,
                                sets: item.sets,
                                reps: Some(item.reps),
                                effort: Rir::new(item.reps_in_reserve).map(EffortTarget::Rir),
                                rest: Some(item.rest),
                                load: None,
                                progression: Progression::DoubleProgression,
                                step: None,
                                note: None,
                            }],
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Set equivalents a week per muscle the plan gives, counting each
    /// exercise's targets by their share (thousandths).
    #[must_use]
    pub fn weekly_volume(&self, exercises: &[Exercise]) -> BTreeMap<Muscle, u64> {
        let items: Vec<(Slot, ExerciseId)> = self
            .days
            .iter()
            .flat_map(|day| day.items.iter().map(|item| (item.slot, item.exercise)))
            .collect();
        let sets: Vec<u16> = self
            .days
            .iter()
            .flat_map(|day| day.items.iter().map(|item| item.sets))
            .collect();
        let refs: Vec<&Exercise> = exercises.iter().collect();
        credited(&items, &sets, &refs)
    }
}
