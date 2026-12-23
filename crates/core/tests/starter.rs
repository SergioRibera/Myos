//! Starter routine: determinism, splits, exercise choice and fallbacks, and
//! every goal × level × days × equipment combination inside the ranges.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use myos_core::code::Code;
use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::exercise::{Exercise, Modality};
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::profile::{Goal, Level, TrainingHabits};
use myos_core::ranges::{ActivePhase, RangeInputs};
use myos_core::starter::{
    DayFocus, Slot, Split, Stage, StarterError, StarterInputs, StarterModel, catalog_exercise_id,
};

use MovementPattern as P;
use Muscle as M;
use MuscleRole::{Primary, Secondary};

const GOALS: [Goal; 7] = [
    Goal::Hypertrophy,
    Goal::Strength,
    Goal::Endurance,
    Goal::FatLoss,
    Goal::Health,
    Goal::Performance,
    Goal::Recomposition,
];
const LEVELS: [Level; 3] = [Level::Beginner, Level::Intermediate, Level::Advanced];

fn lift(
    slug: &str,
    modality: Modality,
    targets: &[(Muscle, MuscleRole)],
    pattern: MovementPattern,
    equipment: &[Equipment],
    level: Level,
) -> Exercise {
    Exercise {
        id: catalog_exercise_id(slug),
        modality,
        activity: None,
        targets: targets
            .iter()
            .map(|&(muscle, role)| MuscleTarget::new(muscle, role))
            .collect(),
        movement: MovementSet::EMPTY.with(pattern),
        equipment: equipment.iter().copied().collect(),
        level: Some(level),
    }
}

/// A small catalog with staples for every slot (gym, dumbbells and body
/// weight) and a few non-staples.
#[expect(clippy::too_many_lines, reason = "a list of exercises, one entry each")]
fn catalog() -> Vec<Exercise> {
    use Equipment::{Barbell, Bench, Cable, Dumbbell, Machine, PullUpBar};
    use Modality::{Calisthenics as C, Strength as S};
    let b = Level::Beginner;
    let i = Level::Intermediate;
    vec![
        lift(
            "barbell-squat",
            S,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Squat,
            &[Barbell],
            b,
        ),
        lift(
            "goblet-squat",
            S,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Squat,
            &[Equipment::Kettlebell],
            b,
        ),
        lift(
            "leg-press",
            S,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Squat,
            &[Machine],
            b,
        ),
        lift(
            "bodyweight-squat",
            C,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Squat,
            &[],
            b,
        ),
        lift(
            "dumbbell-squat",
            S,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Squat,
            &[Dumbbell],
            b,
        ),
        lift(
            "romanian-deadlift",
            S,
            &[
                (M::Hamstrings, Primary),
                (M::Glutes, Secondary),
                (M::LowerBack, Secondary),
            ],
            P::Hinge,
            &[Barbell],
            i,
        ),
        lift(
            "stiff-legged-dumbbell-deadlift",
            S,
            &[
                (M::Hamstrings, Primary),
                (M::Glutes, Secondary),
                (M::LowerBack, Secondary),
            ],
            P::Hinge,
            &[Dumbbell],
            b,
        ),
        lift(
            "single-leg-glute-bridge",
            C,
            &[(M::Glutes, Primary), (M::Hamstrings, Secondary)],
            P::Hinge,
            &[],
            b,
        ),
        lift(
            "barbell-bench-press---medium-grip",
            S,
            &[
                (M::Chest, Primary),
                (M::Triceps, Secondary),
                (M::FrontDeltoids, Secondary),
            ],
            P::HorizontalPush,
            &[Barbell, Bench],
            b,
        ),
        lift(
            "dumbbell-bench-press",
            S,
            &[
                (M::Chest, Primary),
                (M::Triceps, Secondary),
                (M::FrontDeltoids, Secondary),
            ],
            P::HorizontalPush,
            &[Dumbbell, Bench],
            b,
        ),
        lift(
            "pushups",
            C,
            &[
                (M::Chest, Primary),
                (M::Triceps, Secondary),
                (M::FrontDeltoids, Secondary),
            ],
            P::HorizontalPush,
            &[],
            b,
        ),
        lift(
            "seated-cable-rows",
            S,
            &[
                (M::UpperBack, Primary),
                (M::Biceps, Secondary),
                (M::RearDeltoids, Secondary),
            ],
            P::HorizontalPull,
            &[Cable],
            b,
        ),
        lift(
            "one-arm-dumbbell-row",
            S,
            &[
                (M::UpperBack, Primary),
                (M::Biceps, Secondary),
                (M::RearDeltoids, Secondary),
            ],
            P::HorizontalPull,
            &[Dumbbell],
            b,
        ),
        lift(
            "inverted-row",
            C,
            &[(M::UpperBack, Primary), (M::Biceps, Secondary)],
            P::HorizontalPull,
            &[],
            b,
        ),
        lift(
            "seated-dumbbell-press",
            S,
            &[
                (M::FrontDeltoids, Primary),
                (M::LateralDeltoids, Secondary),
                (M::Triceps, Secondary),
            ],
            P::VerticalPush,
            &[Dumbbell, Bench],
            b,
        ),
        lift(
            "standing-military-press",
            S,
            &[
                (M::FrontDeltoids, Primary),
                (M::LateralDeltoids, Secondary),
                (M::Triceps, Secondary),
            ],
            P::VerticalPush,
            &[Barbell],
            b,
        ),
        lift(
            "wide-grip-lat-pulldown",
            S,
            &[(M::UpperBack, Primary), (M::Biceps, Secondary)],
            P::VerticalPull,
            &[Cable],
            b,
        ),
        lift(
            "pullups",
            C,
            &[(M::UpperBack, Primary), (M::Biceps, Secondary)],
            P::VerticalPull,
            &[PullUpBar],
            b,
        ),
        lift(
            "split-squat-with-dumbbells",
            S,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Lunge,
            &[Dumbbell],
            b,
        ),
        lift(
            "bodyweight-walking-lunge",
            C,
            &[(M::Quadriceps, Primary), (M::Glutes, Secondary)],
            P::Lunge,
            &[],
            b,
        ),
        lift(
            "barbell-hip-thrust",
            S,
            &[(M::Glutes, Primary), (M::Hamstrings, Secondary)],
            P::Hinge,
            &[Barbell, Bench],
            i,
        ),
        lift(
            "lying-leg-curls",
            S,
            &[(M::Hamstrings, Primary)],
            P::Isolation,
            &[Machine],
            b,
        ),
        lift(
            "standing-calf-raises",
            S,
            &[(M::Calves, Primary), (M::Soleus, Secondary)],
            P::Isolation,
            &[Machine],
            b,
        ),
        lift(
            "side-lateral-raise",
            S,
            &[(M::LateralDeltoids, Primary)],
            P::Isolation,
            &[Dumbbell],
            b,
        ),
        lift(
            "face-pull",
            S,
            &[(M::RearDeltoids, Primary), (M::Trapezius, Secondary)],
            P::Isolation,
            &[Cable],
            i,
        ),
        lift(
            "reverse-flyes",
            S,
            &[(M::RearDeltoids, Primary)],
            P::Isolation,
            &[Dumbbell],
            b,
        ),
        lift(
            "dumbbell-bicep-curl",
            S,
            &[(M::Biceps, Primary), (M::Forearms, Secondary)],
            P::Isolation,
            &[Dumbbell],
            b,
        ),
        lift(
            "triceps-pushdown",
            S,
            &[(M::Triceps, Primary)],
            P::Isolation,
            &[Cable],
            b,
        ),
        lift(
            "standing-dumbbell-triceps-extension",
            S,
            &[(M::Triceps, Primary)],
            P::Isolation,
            &[Dumbbell],
            b,
        ),
        lift(
            "plank",
            C,
            &[(M::Abs, Primary), (M::Obliques, Secondary)],
            P::TrunkStability,
            &[],
            b,
        ),
        lift("crunches", C, &[(M::Abs, Primary)], P::TrunkFlexion, &[], b),
        // Not staples: never chosen over a staple that fits.
        lift(
            "zercher-squat",
            S,
            &[(M::Quadriceps, Primary)],
            P::Squat,
            &[Barbell],
            b,
        ),
        lift(
            "chair-squat",
            S,
            &[(M::Quadriceps, Primary)],
            P::Squat,
            &[Machine],
            b,
        ),
    ]
}

fn gym() -> EquipmentSet {
    Equipment::ALL.into_iter().collect()
}

fn dumbbells() -> EquipmentSet {
    [Equipment::Dumbbell, Equipment::Bench]
        .into_iter()
        .collect()
}

fn inputs(goal: Goal, level: Level, days: u8, equipment: Option<EquipmentSet>) -> StarterInputs {
    StarterInputs {
        goal,
        level,
        habits: Some(TrainingHabits {
            days_per_week: days,
            ..TrainingHabits::default()
        }),
        equipment,
        age: None,
        stage: Stage::Usual,
    }
}

#[test]
fn codes_are_pinned() {
    assert_eq!(StarterModel::V1.code(), 1);
    assert_eq!(StarterModel::V2.code(), 2);
    assert_eq!(StarterModel::default(), StarterModel::V2);
    for (split, code) in [
        (Split::FullBody, 1),
        (Split::UpperLower, 2),
        (Split::UpperLowerPushPullLegs, 3),
    ] {
        assert_eq!(split.code(), code);
    }
}

#[test]
fn catalog_ids_follow_the_bundled_catalog() {
    // tools/catalog-build: UUID v5 of the catalog URL of the slug.
    assert_eq!(
        catalog_exercise_id("barbell-squat")
            .uuid()
            .get_version_num(),
        5
    );
    assert_ne!(
        catalog_exercise_id("barbell-squat"),
        catalog_exercise_id("goblet-squat")
    );
}

#[test]
fn the_same_inputs_give_the_same_plan_whatever_the_order() {
    let mut exercises = catalog();
    let input = inputs(Goal::Hypertrophy, Level::Intermediate, 4, Some(gym()));
    let first = StarterModel::V1.plan(&input, &exercises).unwrap();
    exercises.reverse();
    let second = StarterModel::V1.plan(&input, &exercises).unwrap();
    exercises.rotate_left(7);
    let third = StarterModel::V1.plan(&input, &exercises).unwrap();
    assert_eq!(first, second);
    assert_eq!(first, third);
}

#[test]
fn days_are_capped_by_level_and_pick_the_split() {
    let exercises = catalog();
    let plan = |level, days| {
        StarterModel::V1
            .plan(&inputs(Goal::Health, level, days, Some(gym())), &exercises)
            .unwrap()
    };
    let beginner = plan(Level::Beginner, 6);
    assert_eq!(beginner.days.len(), 3, "novices: at most 3 days");
    assert_eq!(beginner.split, Split::FullBody);
    assert!(
        beginner
            .days
            .iter()
            .all(|day| day.focus == DayFocus::FullBody)
    );
    assert_eq!(plan(Level::Beginner, 1).days.len(), 1);
    let four = plan(Level::Intermediate, 6);
    assert_eq!(four.split, Split::UpperLower);
    assert_eq!(
        four.days.iter().map(|day| day.focus).collect::<Vec<_>>(),
        [
            DayFocus::Upper,
            DayFocus::Lower,
            DayFocus::Upper,
            DayFocus::Lower
        ]
    );
    let five = plan(Level::Advanced, 7);
    assert_eq!(five.split, Split::UpperLowerPushPullLegs);
    assert_eq!(five.days.len(), 5);
    // Unanswered days: three, said so.
    let unknown = StarterModel::V1
        .plan(
            &StarterInputs {
                habits: None,
                ..inputs(Goal::Health, Level::Intermediate, 3, Some(gym()))
            },
            &exercises,
        )
        .unwrap();
    assert!(unknown.assumed_days);
    assert_eq!(unknown.days.len(), 3);
}

#[test]
fn staples_lead_and_repeated_slots_take_the_next_choice() {
    let exercises = catalog();
    let plan = StarterModel::V1
        .plan(
            &inputs(Goal::Hypertrophy, Level::Beginner, 3, Some(gym())),
            &exercises,
        )
        .unwrap();
    let day = |at: usize| &plan.days[at];
    let squat = |at: usize| {
        day(at)
            .items
            .iter()
            .find(|item| item.slot == Slot::Squat)
            .unwrap()
            .exercise
    };
    assert_eq!(squat(0), catalog_exercise_id("barbell-squat"));
    assert_eq!(
        squat(2),
        catalog_exercise_id("goblet-squat"),
        "day C varies"
    );
    // Beginners never get an intermediate lift.
    assert!(plan.days.iter().flat_map(|day| &day.items).all(|item| {
        item.exercise != catalog_exercise_id("romanian-deadlift")
            && item.exercise != catalog_exercise_id("barbell-hip-thrust")
    }));
    // Penpot's "Para empezar": six exercises a session.
    assert_eq!(plan.exercises_per_session(), 6);
}

#[test]
fn equipment_and_kinds_filter_and_missing_slots_are_reported() {
    let exercises = catalog();
    // No equipment: body weight only; the leg curl and calf slots have
    // nothing and are left out.
    let bodyweight = StarterModel::V1
        .plan(
            &inputs(Goal::Health, Level::Advanced, 5, Some(EquipmentSet::EMPTY)),
            &exercises,
        )
        .unwrap();
    for item in bodyweight.days.iter().flat_map(|day| &day.items) {
        let exercise = exercises.iter().find(|e| e.id == item.exercise).unwrap();
        assert!(exercise.equipment.is_empty());
    }
    assert!(bodyweight.missing.contains(&Slot::LegCurl));
    assert!(bodyweight.missing.contains(&Slot::Calves));
    // Dumbbells and a bench: no cable rows.
    let home = StarterModel::V1
        .plan(
            &inputs(Goal::Hypertrophy, Level::Beginner, 2, Some(dumbbells())),
            &exercises,
        )
        .unwrap();
    for item in home.days.iter().flat_map(|day| &day.items) {
        let exercise = exercises.iter().find(|e| e.id == item.exercise).unwrap();
        assert!(exercise.equipment.is_subset(dumbbells()));
    }
    // Calisthenics only: body-weight lifts even with a full gym.
    let calisthenics = StarterModel::V1
        .plan(
            &StarterInputs {
                habits: Some(TrainingHabits {
                    modalities: myos_core::code::CodeSet::default().with(Modality::Calisthenics),
                    days_per_week: 2,
                }),
                ..inputs(Goal::Health, Level::Beginner, 2, Some(gym()))
            },
            &exercises,
        )
        .unwrap();
    for item in calisthenics.days.iter().flat_map(|day| &day.items) {
        let exercise = exercises.iter().find(|e| e.id == item.exercise).unwrap();
        assert_eq!(exercise.modality, Modality::Calisthenics);
    }
    // Nothing at all: an error, not an empty routine.
    assert_eq!(
        StarterModel::V1.plan(&inputs(Goal::Health, Level::Beginner, 3, Some(gym())), &[]),
        Err(StarterError::NoExercises)
    );
}

#[test]
fn a_slot_without_its_pattern_falls_back_to_the_muscle() {
    // Only a non-pattern exercise works the chest.
    let fly = lift(
        "dumbbell-flyes",
        Modality::Strength,
        &[(M::Chest, Primary)],
        P::Isolation,
        &[Equipment::Dumbbell],
        Level::Beginner,
    );
    let plan = StarterModel::V1
        .plan(
            &inputs(Goal::Health, Level::Beginner, 1, Some(gym())),
            std::slice::from_ref(&fly),
        )
        .unwrap();
    assert_eq!(plan.days[0].items.len(), 1);
    assert_eq!(plan.days[0].items[0].exercise, fly.id);
    assert_eq!(plan.days[0].items[0].slot, Slot::HorizontalPush);
}

#[test]
fn the_stage_follows_level_calibration_and_sessions() {
    assert_eq!(Stage::of(Level::Beginner, false, 0), Stage::Easing);
    assert_eq!(Stage::of(Level::Beginner, false, 5), Stage::Easing);
    assert_eq!(Stage::of(Level::Beginner, false, 6), Stage::Building);
    assert_eq!(Stage::of(Level::Intermediate, false, 0), Stage::Usual);
    assert_eq!(Stage::of(Level::Advanced, true, 0), Stage::Easing);
}

#[test]
fn whoever_starts_gets_short_days_without_a_barbell() {
    let exercises = catalog();
    let bar = EquipmentSet::from_iter([Equipment::Barbell]);
    for level in LEVELS {
        for days in 1..=7 {
            for goal in GOALS {
                let easing = StarterInputs {
                    stage: Stage::Easing,
                    ..inputs(goal, level, days, Some(gym()))
                };
                let plan = StarterModel::V2.plan(&easing, &exercises).unwrap();
                assert!(plan.days.len() <= 3);
                assert!(plan.minutes <= 40, "{goal:?} {days}: {}", plan.minutes);
                for item in plan.days.iter().flat_map(|day| &day.items) {
                    assert_eq!(item.sets, 2);
                    let exercise = exercises.iter().find(|e| e.id == item.exercise).unwrap();
                    assert!(
                        !exercise.equipment.iter().any(|piece| bar.contains(piece)),
                        "{:?} takes a barbell",
                        item.slot
                    );
                }
                assert!(plan.days.iter().all(|day| day.items.len() == 4));
                // The third day practises the first one's lifts again.
                if let [first, _, third] = plan.days.as_slice() {
                    assert_eq!(first.items, third.items);
                }
                let building = StarterInputs {
                    stage: Stage::Building,
                    ..easing
                };
                let next = StarterModel::V2.plan(&building, &exercises).unwrap();
                assert!(next.days.iter().all(|day| day.items.len() == 5));
                assert!(
                    next.days
                        .iter()
                        .flat_map(|day| &day.items)
                        .all(|item| (2..=3).contains(&item.sets))
                );
            }
        }
    }
}

#[test]
fn version_1_ignores_the_stage_and_trained_users_keep_their_plan() {
    let exercises = catalog();
    let usual = inputs(Goal::Hypertrophy, Level::Intermediate, 4, Some(gym()));
    let easing = StarterInputs {
        stage: Stage::Easing,
        ..usual
    };
    let v1 = StarterModel::V1.plan(&usual, &exercises).unwrap();
    assert_eq!(StarterModel::V1.plan(&easing, &exercises).unwrap(), v1);
    assert_eq!(
        StarterModel::V2.plan(&usual, &exercises).unwrap().days,
        v1.days
    );
}

#[test]
fn every_combination_stays_inside_the_ranges() {
    let exercises = catalog();
    let model = StarterModel::V1;
    for goal in GOALS {
        for level in LEVELS {
            for days in TrainingHabits::DAYS {
                for equipment in [
                    Some(gym()),
                    Some(dumbbells()),
                    Some(EquipmentSet::EMPTY),
                    None,
                ] {
                    let input = inputs(goal, level, days, equipment);
                    let plan = model.plan(&input, &exercises).unwrap();
                    let case = format!("{goal:?} {level:?} {days} days {equipment:?}");
                    assert_eq!(
                        plan.days.len(),
                        usize::from(model.strength_days(level, days)),
                        "{case}"
                    );
                    assert!(
                        (10..=120).contains(&plan.minutes),
                        "{case}: {}",
                        plan.minutes
                    );
                    for item in plan.days.iter().flat_map(|day| &day.items) {
                        assert!((1..=4).contains(&item.sets), "{case}");
                        assert!(item.reps.0 <= item.reps.1, "{case}");
                        assert!(item.reps_in_reserve <= 3, "{case}");
                    }
                    let ranges = RangeInputs {
                        goal,
                        level,
                        age: None,
                        sex: None,
                        phase: ActivePhase::DEFAULT,
                    };
                    let volume = plan.weekly_volume(&exercises);
                    for (&muscle, &milli) in &volume {
                        let range = model.ranges().resolve(muscle, &ranges, &[]).range;
                        let (min, _, upper) = range.milli();
                        assert!(
                            milli <= u64::from(upper),
                            "{case}: {muscle:?} {milli} above {upper}"
                        );
                        // Slot muscles reach the minimum whenever their
                        // slots can hold it at four sets each.
                        let shares: Vec<u64> = plan
                            .days
                            .iter()
                            .flat_map(|day| &day.items)
                            .filter(|item| item.slot.muscle() == muscle)
                            .map(|item| {
                                let exercise =
                                    exercises.iter().find(|e| e.id == item.exercise).unwrap();
                                exercise
                                    .targets
                                    .iter()
                                    .filter(|target| target.muscle == muscle)
                                    .map(|target| u64::from(target.share().basis_points()))
                                    .max()
                                    .unwrap_or(0)
                            })
                            .collect();
                        let room: u64 = shares.iter().map(|share| share * 4 / 10).sum();
                        let upper_room = u64::from(upper / 1_000)
                            / u64::try_from(shares.len().max(1)).unwrap()
                            * u64::try_from(shares.len()).unwrap()
                            * 1_000;
                        if !shares.is_empty()
                            && room >= u64::from(min)
                            && upper_room >= u64::from(min)
                        {
                            assert!(
                                milli >= u64::from(min),
                                "{case}: {muscle:?} {milli} below {min}"
                            );
                        }
                    }
                    let content = plan.content(|day| format!("{:?} {}", day.focus, day.variant));
                    assert_eq!(content.days.len(), plan.days.len());
                    assert!(
                        content
                            .items()
                            .all(|item| item.reps.is_some() && item.rest.is_some())
                    );
                }
            }
        }
    }
}
