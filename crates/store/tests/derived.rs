//! Derived cache, user exercises and sync ordering.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::HashMap;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::{Date, date};
use myos_core::cardio::CardioActivity;
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, ExerciseId, Modality};
use myos_core::id::Id;
use myos_core::load::{LoadModel, Skipped};
use myos_core::movement::MovementSet;
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::profile::Profile;
use myos_core::routine::RoutineContent;
use myos_core::session::{Effort, HeartRateZones, Rir, Rpe, SessionOrigin, SetRecord, Stroke};
use myos_core::units::{Distance, HeartRate, Mass};
use myos_core::volume::{DaySpan, SkipReason, VolumeReport};
use myos_store::ExerciseDraft;
use myos_store::{DatabaseKey, Entity, SessionDraft, Store};

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

fn catalog_bench() -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: vec![
            MuscleTarget::new(Muscle::Chest, MuscleRole::Primary),
            MuscleTarget::new(Muscle::Triceps, MuscleRole::Secondary),
        ],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

fn catalog(exercises: &[Exercise]) -> HashMap<ExerciseId, Exercise> {
    exercises
        .iter()
        .map(|exercise| (exercise.id, exercise.clone()))
        .collect()
}

fn train(store: &mut Store, day: Date, exercise: ExerciseId, kg: f64, reps: u16) {
    let session = store
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_790_000_000).unwrap(),
            day,
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap();
    store
        .log_set(
            session,
            &SetRecord::new(exercise)
                .with_lift(Mass::from_kg(kg).unwrap(), reps)
                .with_effort(Effort::Rir(Rir::new(2).unwrap())),
        )
        .unwrap();
}

fn computed(store: &Store, day: Date, exercises: &HashMap<ExerciseId, Exercise>) -> VolumeReport {
    // Reference: the engine over the raw history, best 1RM before the week.
    let week = DaySpan::iso_week(day);
    let before = DaySpan::new(date(2000, 1, 1), week.first().yesterday().unwrap()).unwrap();
    let history = store.sessions_in(before).unwrap().sessions;
    let references = myos_core::volume::BestOneRepMax::from_sessions(&history);
    let sessions = store.sessions_in(week).unwrap().sessions;
    VolumeReport::compute(
        week,
        LoadModel::WeightedV4,
        &sessions,
        exercises,
        &references,
    )
}

#[test]
fn cached_weeks_match_the_engine_and_refresh_incrementally() {
    let mut store = store();
    let bench = catalog_bench();
    let exercises = catalog(std::slice::from_ref(&bench));
    train(&mut store, date(2026, 11, 3), bench.id, 100.0, 5);
    train(&mut store, date(2026, 11, 10), bench.id, 50.0, 15);
    train(&mut store, date(2026, 11, 18), bench.id, 80.0, 8);

    let stats = store.refresh_derived(&exercises, 1).unwrap();
    assert!(stats.full);
    assert_eq!(stats.weeks, 3);
    for day in [date(2026, 11, 3), date(2026, 11, 10), date(2026, 11, 18)] {
        let cached = store.cached_week(day).unwrap().unwrap();
        let expected = computed(&store, day, &exercises);
        for muscle in Muscle::ALL {
            let (a, b) = (
                cached.volume.get(muscle).total().get(),
                expected.volume.get(muscle).total().get(),
            );
            assert!((a - b).abs() < 1e-3, "{day} {muscle:?}: {a} vs {b}");
        }
        assert_eq!(cached.counted_sets, expected.counted_sets);
        assert_eq!(
            cached.intensity_unknown_sets,
            expected.intensity_unknown_sets
        );
    }
    // Nothing changed: nothing to do.
    assert_eq!(
        store.refresh_derived(&exercises, 1).unwrap(),
        myos_store::RefreshStats::default()
    );

    // A new set in the last week recomputes from that week only.
    train(&mut store, date(2026, 11, 19), bench.id, 82.5, 8);
    let stats = store.refresh_derived(&exercises, 1).unwrap();
    assert!(!stats.full);
    assert_eq!((stats.days, stats.weeks), (1, 1));
    let week = store.cached_week(date(2026, 11, 18)).unwrap().unwrap();
    assert_eq!(week.counted_sets, 2);

    // A heavier old set raises later intensity references: later weeks too.
    train(&mut store, date(2026, 11, 4), bench.id, 140.0, 1);
    let stats = store.refresh_derived(&exercises, 1).unwrap();
    assert_eq!(stats.weeks, 3);
    let best = store.best_one_rep_max(bench.id).unwrap().unwrap();
    // 140 kg × 1 at RIR 2: Epley over 3 reps to failure.
    let expected = 140.0 * 1.1;
    assert!((best.kg - expected).abs() < 1e-9);

    // A new catalog version rebuilds everything.
    assert!(store.refresh_derived(&exercises, 2).unwrap().full);
    assert_eq!(store.cached_week(date(2025, 1, 1)).unwrap(), None);
}

fn log(store: &mut Store, day: Date, sets: &[SetRecord]) {
    let session = store
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_790_000_000).unwrap(),
            day,
            tz_offset_min: 0,
            origin: SessionOrigin::Wearable,
        })
        .unwrap();
    for set in sets {
        store.log_set(session, set).unwrap();
    }
}

#[test]
fn cardio_and_swimming_feed_the_cached_week_as_estimates() {
    let mut store = store();
    let bench = catalog_bench();
    let run = Exercise {
        id: Id::generate(),
        modality: Modality::Cardio,
        activity: Some(CardioActivity::Running),
        targets: vec![MuscleTarget::new(Muscle::Quadriceps, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    };
    let swim = Exercise {
        id: Id::generate(),
        modality: Modality::Swimming,
        activity: None,
        targets: Vec::new(),
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    };
    let exercises = catalog(&[bench.clone(), run.clone(), swim.clone()]);
    let rower = store
        .create_custom_exercise(
            &ExerciseDraft::new("Remo en el lago", Modality::Cardio)
                .with_activity(CardioActivity::Rowing)
                .with_targets([MuscleTarget::new(Muscle::UpperBack, MuscleRole::Primary)].to_vec()),
        )
        .unwrap();
    let day = date(2026, 11, 18);
    train(&mut store, day, bench.id, 80.0, 8);
    let minutes = |value: u64| Duration::from_secs(value * 60);
    log(
        &mut store,
        day,
        &[
            // 30 min: 10 in zone 2, 20 in zone 4.
            SetRecord::new(run.id)
                .with_duration(minutes(30))
                .with_heart_rate_zones(HeartRateZones([
                    Duration::ZERO,
                    minutes(10),
                    Duration::ZERO,
                    minutes(20),
                    Duration::ZERO,
                ])),
            SetRecord::new(swim.id)
                .with_distance(Distance::from_meters(1_000))
                .with_stroke(Stroke::Breaststroke),
            SetRecord::new(rower)
                .with_duration(minutes(15))
                .with_effort(Effort::Rpe(Rpe::new(9.0).unwrap())),
            // Nothing to measure.
            SetRecord::new(run.id),
        ],
    );

    store.refresh_derived(&exercises, 1).unwrap();
    let cached = store.cached_week(day).unwrap().unwrap();
    assert_eq!(cached.model, LoadModel::WeightedV4);
    let mut layered = exercises.clone();
    let custom = store.custom_exercises(false).unwrap();
    assert_eq!(custom[0].exercise.activity, Some(CardioActivity::Rowing));
    layered.insert(rower, custom[0].exercise.clone());
    let expected = computed(&store, day, &layered);
    for muscle in Muscle::ALL {
        for (cached, expected) in [
            (cached.volume.get(muscle), expected.volume.get(muscle)),
            (cached.estimated.get(muscle), expected.estimated.get(muscle)),
        ] {
            let (a, b) = (cached.total().get(), expected.total().get());
            assert!((a - b).abs() < 1e-3, "{muscle:?}: {a} vs {b}");
        }
    }
    // Run: 30 × (10 × 0.25 + 20 × 0.8) / 30 / 15 ≈ 1.233 × 0.75 on the
    // quadriceps; breaststroke 25 min × 0.3 / 15 = 0.5 × 1.0; rowing 1.0.
    let quads = cached.volume.get(Muscle::Quadriceps).total().get();
    let run_quads = 18.5 / 15.0 * 0.75;
    assert!((quads - run_quads - 1.5).abs() < 1e-3);
    // Chest: the bench press is counted (1.0), the breaststroke estimated
    // (0.75 × 0.5).
    let chest = (
        cached.volume.get(Muscle::Chest).total().get(),
        cached.estimated.get(Muscle::Chest).total().get(),
    );
    assert!((chest.0 - 1.375).abs() < 1e-3 && (chest.1 - 0.375).abs() < 1e-3);
    assert_eq!(cached.counted_sets, 4);
    assert_eq!(cached.estimated_sets, 3);
    assert_eq!(cached.pace_assumed_sets, 1);
    assert_eq!(cached.stroke_assumed_sets, 0);
    assert_eq!(cached.effort_assumed_sets, 1);
    assert_eq!(cached.skipped[&SkipReason::Load(Skipped::NoVolume)], 1);
    assert_eq!(cached, expected_report(&expected, &cached));
}

#[test]
fn user_cardio_activity_is_stored_and_moves_the_load() {
    let mut store = store();
    let rower = store
        .create_custom_exercise(
            &ExerciseDraft::new("Remo en el lago", Modality::Cardio)
                .with_activity(CardioActivity::Rowing)
                .with_targets([MuscleTarget::new(Muscle::UpperBack, MuscleRole::Primary)].to_vec()),
        )
        .unwrap();
    let day = date(2026, 11, 18);
    log(
        &mut store,
        day,
        &[SetRecord::new(rower)
            .with_duration(Duration::from_secs(900))
            .with_effort(Effort::Rpe(Rpe::new(9.0).unwrap()))],
    );
    let empty = HashMap::new();
    store.refresh_derived(&empty, 1).unwrap();
    let cached = store.cached_week(day).unwrap().unwrap();
    assert!((cached.estimated.get(Muscle::UpperBack).total().get() - 0.75).abs() < 1e-3);

    // Changing the user exercise's activity recomputes its week.
    store
        .update_custom_exercise(
            rower,
            &ExerciseDraft::new("Remo en el lago", Modality::Cardio)
                .with_activity(CardioActivity::Cycling),
        )
        .unwrap();
    assert_eq!(store.refresh_derived(&empty, 1).unwrap().weeks, 1);
    let week = store.cached_week(day).unwrap().unwrap();
    assert!(
        week.volume.get(Muscle::UpperBack).total().get()
            < cached.volume.get(Muscle::UpperBack).total().get()
    );

    // An activity on a strength exercise is refused.
    assert!(
        store
            .create_custom_exercise(
                &ExerciseDraft::new("Press", Modality::Strength)
                    .with_activity(CardioActivity::Running)
            )
            .is_err()
    );
}

/// `expected` with the cached volume (milli-rounded) so whole reports compare.
fn expected_report(expected: &VolumeReport, cached: &VolumeReport) -> VolumeReport {
    VolumeReport {
        volume: cached.volume,
        estimated: cached.estimated,
        ..expected.clone()
    }
}

#[test]
fn editing_a_user_exercise_recomputes_its_weeks() {
    let mut store = store();
    let exercise = store
        .create_custom_exercise(
            &ExerciseDraft::new("Remo en polea", Modality::Strength)
                .with_targets([MuscleTarget::new(Muscle::UpperBack, MuscleRole::Primary)].to_vec()),
        )
        .unwrap();
    train(&mut store, date(2026, 11, 17), exercise, 60.0, 10);
    let empty = HashMap::new();
    store.refresh_derived(&empty, 1).unwrap();
    let week = store.cached_week(date(2026, 11, 17)).unwrap().unwrap();
    assert!(week.volume.get(Muscle::UpperBack).total().get() > 0.9);

    store
        .update_custom_exercise(
            exercise,
            &ExerciseDraft::new("Remo en polea", Modality::Strength)
                .with_targets([MuscleTarget::new(Muscle::Biceps, MuscleRole::Primary)].to_vec()),
        )
        .unwrap();
    let stats = store.refresh_derived(&empty, 1).unwrap();
    assert_eq!(stats.weeks, 1);
    let week = store.cached_week(date(2026, 11, 17)).unwrap().unwrap();
    assert!(week.volume.get(Muscle::UpperBack).total().get() < 1e-9);
    assert!(week.volume.get(Muscle::Biceps).total().get() > 0.9);

    let listed = store.custom_exercises(false).unwrap();
    assert_eq!(listed[0].exercise.targets[0].muscle, Muscle::Biceps);
    store.delete_custom_exercise(exercise).unwrap();
    assert_eq!(store.custom_exercises(false).unwrap(), []);
    assert_eq!(store.custom_exercises(true).unwrap().len(), 1);
}

#[test]
fn derived_cache_survives_reopen_and_rebuilds_when_unreadable() {
    let dir = std::env::temp_dir().join(format!("myos-derived-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("user.db");
    let key = DatabaseKey::generate().unwrap();
    let bench = catalog_bench();
    let exercises = catalog(std::slice::from_ref(&bench));
    {
        let mut store = Store::open(&path, &key).unwrap();
        train(&mut store, date(2026, 11, 18), bench.id, 80.0, 8);
        store.refresh_derived(&exercises, 1).unwrap();
    }
    {
        let mut store = Store::open(&path, &key).unwrap();
        assert!(store.cached_week(date(2026, 11, 18)).unwrap().is_some());
        assert!(!store.refresh_derived(&exercises, 1).unwrap().full);
    }
    // Garbage in the cache file: dropped and rebuilt, user data untouched.
    std::fs::write(dir.join("user.derived.db"), b"not a database").unwrap();
    let mut store = Store::open(&path, &key).unwrap();
    assert_eq!(store.cached_week(date(2026, 11, 18)).unwrap(), None);
    assert!(store.refresh_derived(&exercises, 1).unwrap().full);
    assert!(store.cached_week(date(2026, 11, 18)).unwrap().is_some());
    drop(store);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn routine_heads_queue_after_their_new_version() {
    let mut store = store();
    let routine = store
        .create_routine("Full body", &RoutineContent::default())
        .unwrap();
    store
        .save_routine_version(routine, &RoutineContent::default())
        .unwrap();
    let order: Vec<Entity> = store
        .pending_outbox(10)
        .unwrap()
        .into_iter()
        .filter_map(|entry| entry.entity)
        .collect();
    assert_eq!(
        order,
        vec![
            Entity::RoutineVersion,
            Entity::RoutineVersion,
            Entity::Routine
        ]
    );
}

#[test]
fn average_heart_rate_follows_the_profile() {
    let mut store = store();
    let run = Exercise {
        id: Id::generate(),
        modality: Modality::Cardio,
        activity: Some(CardioActivity::Running),
        targets: Vec::new(),
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    };
    let exercises = catalog(std::slice::from_ref(&run));
    let day = date(2026, 11, 18);
    log(
        &mut store,
        day,
        &[SetRecord::new(run.id)
            .with_duration(Duration::from_secs(30 * 60))
            .with_heart_rate(HeartRate::from_bpm(150).unwrap())],
    );
    let soleus = |store: &Store| {
        store
            .cached_week(day)
            .unwrap()
            .unwrap()
            .volume
            .get(Muscle::Soleus)
            .total()
            .get()
    };

    // No age, no maximum: the average says nothing (weight 0.3).
    store.refresh_derived(&exercises, 1).unwrap();
    assert!((soleus(&store) - 0.6).abs() < 1e-3);
    assert_eq!(
        store
            .cached_week(day)
            .unwrap()
            .unwrap()
            .heart_rate_max_assumed_sets,
        0
    );

    // Born 1986: HRmax 180, 150 bpm is zone 4 (0.8), flagged as predicted.
    let today = date(2026, 12, 1);
    let mut profile = Profile {
        birth_year: Some(1986),
        ..Profile::default()
    };
    store.set_profile(&profile, today).unwrap();
    assert!(store.refresh_derived(&exercises, 1).unwrap().full);
    assert!((soleus(&store) - 1.6).abs() < 1e-3);
    assert_eq!(
        store
            .cached_week(day)
            .unwrap()
            .unwrap()
            .heart_rate_max_assumed_sets,
        1
    );

    // An entered maximum of 220: 68 %, zone 2 (0.25), not flagged.
    profile.max_heart_rate = HeartRate::from_bpm(220);
    store.set_profile(&profile, today).unwrap();
    assert!(store.refresh_derived(&exercises, 1).unwrap().full);
    assert!((soleus(&store) - 0.5).abs() < 1e-3);
    assert_eq!(
        store
            .cached_week(day)
            .unwrap()
            .unwrap()
            .heart_rate_max_assumed_sets,
        0
    );
    assert!(!store.refresh_derived(&exercises, 1).unwrap().full);
}

#[test]
fn weeks_follow_the_chosen_first_day_and_changing_it_rebuilds_them() {
    use jiff::civil::Weekday;
    use myos_core::profile::Preferences;
    let mut store = store();
    let bench = catalog_bench();
    let exercises = catalog(std::slice::from_ref(&bench));
    // Saturday 14, Sunday 15 and Monday 16 November 2026.
    train(&mut store, date(2026, 11, 14), bench.id, 60.0, 10);
    train(&mut store, date(2026, 11, 15), bench.id, 60.0, 10);
    train(&mut store, date(2026, 11, 16), bench.id, 60.0, 10);
    let wednesday = date(2026, 11, 18);

    // The region's start (Monday here): the week of the 18th holds Monday.
    assert_eq!(store.week_start().unwrap(), Weekday::Monday);
    assert!(store.refresh_derived(&exercises, 1).unwrap().full);
    let monday = store.cached_week(wednesday).unwrap().unwrap();
    assert_eq!(monday.counted_sets, 1);
    assert_eq!(
        store.week_of(wednesday).unwrap().first(),
        date(2026, 11, 16)
    );
    assert_eq!(
        store
            .cached_week(date(2026, 11, 15))
            .unwrap()
            .unwrap()
            .counted_sets,
        2,
        "Saturday and Sunday close the week before"
    );

    // The user starts weeks on Sunday: the same history, shifted weeks.
    store
        .set_preferences(&Preferences {
            week_start: Some(Weekday::Sunday),
            ..Preferences::default()
        })
        .unwrap();
    assert_eq!(
        store.preferences().unwrap().week_start,
        Some(Weekday::Sunday)
    );
    let stats = store.refresh_derived(&exercises, 1).unwrap();
    assert!(stats.full, "another first day rebuilds every week");
    let sunday = store.cached_week(wednesday).unwrap().unwrap();
    assert_eq!(sunday.counted_sets, 2, "Sunday and Monday");
    assert_eq!(
        store.week_of(wednesday).unwrap().first(),
        date(2026, 11, 15)
    );
    assert_eq!(
        store
            .cached_week(date(2026, 11, 14))
            .unwrap()
            .unwrap()
            .counted_sets,
        1,
        "Saturday closes the week before"
    );
    // Totals do not change: the sets are grouped differently.
    let total = |store: &Store, days: [Date; 2]| -> u32 {
        days.iter()
            .map(|day| {
                store
                    .cached_week(*day)
                    .unwrap()
                    .map_or(0, |week| week.counted_sets)
            })
            .sum()
    };
    assert_eq!(total(&store, [date(2026, 11, 14), wednesday]), 3);
    // Nothing else changed: nothing to do.
    assert_eq!(
        store.refresh_derived(&exercises, 1).unwrap(),
        myos_store::RefreshStats::default()
    );

    // Following the region again, with a region that starts on Saturday.
    store.set_preferences(&Preferences::default()).unwrap();
    store.set_region_week_start(Weekday::Saturday);
    assert!(store.refresh_derived(&exercises, 1).unwrap().full);
    assert_eq!(
        store.cached_week(wednesday).unwrap().unwrap().counted_sets,
        3,
        "Saturday to Friday"
    );
    assert_eq!(
        store
            .analyze_week(wednesday, wednesday, &exercises)
            .unwrap()
            .week
            .first(),
        date(2026, 11, 14)
    );
}

#[test]
fn a_cache_built_with_a_catalog_is_not_rebuilt_without_one() {
    let mut store = store();
    let bench = catalog_bench();
    let exercises = catalog(std::slice::from_ref(&bench));
    train(&mut store, date(2026, 11, 3), bench.id, 100.0, 5);
    store.refresh_derived(&exercises, 7).unwrap();
    let before = store.cached_week(date(2026, 11, 3)).unwrap().unwrap();

    let missing = store.refresh_derived(&HashMap::new(), 0);
    assert!(
        matches!(missing, Err(myos_store::Error::NotFound("catalog"))),
        "{missing:?}"
    );
    assert_eq!(
        store.cached_week(date(2026, 11, 3)).unwrap().unwrap(),
        before,
        "the cached weeks stay as the catalog computed them"
    );

    // A database that never had a catalog still refreshes without one.
    let mut bare = self::store();
    train(&mut bare, date(2026, 11, 3), bench.id, 100.0, 5);
    assert!(bare.refresh_derived(&HashMap::new(), 0).unwrap().full);
}
