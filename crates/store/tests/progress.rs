//! Routine sessions, week ranges and substitutes through the store.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::HashMap;

use jiff::civil::{Date, date};
use jiff::{Timestamp, ToSpan};
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, ExerciseId, Modality};
use myos_core::id::Id;
use myos_core::movement::MovementSet;
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::profile::{Goal, GoalPeriod, Level};
use myos_core::routine::{
    BlockKind, Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem,
};
use myos_core::session::{Effort, Rir, SessionOrigin, SetKind, SetRecord};
use myos_core::units::Mass;
use myos_core::volume::DaySpan;
use myos_store::{DatabaseKey, Entity, SessionDraft, Store};

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

fn draft(day: Date) -> SessionDraft {
    SessionDraft {
        started_at: Timestamp::from_second(1_790_000_000).unwrap(),
        day,
        tz_offset_min: 0,
        origin: SessionOrigin::Manual,
    }
}

fn bench() -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: vec![MuscleTarget::new(Muscle::Chest, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

#[test]
fn routine_sessions_count_toward_adherence() {
    let mut store = store();
    let item = RoutineItem {
        id: Id::generate(),
        exercise: Id::generate(),
        sets: 3,
        reps: Some((8, 10)),
        effort: None,
        rest: None,
        load: None,
        progression: Progression::None,
        step: None,
        note: None,
    };
    let content = RoutineContent {
        days: vec![RoutineDay {
            id: myos_core::id::Id::generate(),
            name: "A".to_owned(),
            weekdays: myos_core::routine::Weekdays::default(),
            blocks: vec![RoutineBlock {
                kind: BlockKind::Single,
                rest: None,
                items: vec![item.clone()],
            }],
        }],
    };
    let routine = store.create_routine("Full", &content).unwrap();
    let version = store.routine(routine).unwrap().version;
    let day = date(2026, 12, 2);
    let session = store
        .start_routine_session(draft(day), version, None)
        .unwrap();
    let set = SetRecord::new(item.exercise).with_lift(Mass::from_kg(50.0).unwrap(), 8);
    store.log_routine_set(session, &set, item.id).unwrap();
    store
        .log_routine_set(session, &set.clone().with_kind(SetKind::Warmup), item.id)
        .unwrap();
    store.log_routine_set(session, &set, item.id).unwrap();
    let adherence = store
        .routine_adherence(version, DaySpan::iso_week(day))
        .unwrap();
    assert_eq!(adherence.items, [(item.id, 3, 2)]);
    assert_eq!((adherence.days_done, adherence.sets_bp), (1, 6_666));
    assert_eq!(
        store
            .sessions_in(DaySpan::iso_week(day))
            .unwrap()
            .sessions
            .len(),
        1
    );
}

#[test]
fn sessions_say_which_routine_day_they_follow() {
    let mut store = store();
    let mut first = RoutineDay::new("A");
    let mut item = RoutineItem::new(Id::generate(), 3);
    item.note = Some("Pausa abajo".into());
    first.push([item]);
    let mut second = RoutineDay::new("B");
    second.push([RoutineItem::new(Id::generate(), 2)]);
    let content = RoutineContent {
        days: vec![first.clone(), second.clone()],
    };
    let routine = store.create_routine("AB", &content).unwrap();
    let stored = store.routine(routine).unwrap();
    assert_eq!(stored.content, content, "notes and day ids are kept");
    assert!(!store.routines().unwrap()[0].from_professional);
    assert_eq!(store.routine_activity().unwrap(), []);

    let monday = date(2026, 12, 7);
    let session = store
        .start_routine_session(draft(monday), stored.version, Some(second.id))
        .unwrap();
    assert_eq!(
        store.session_routine(session).unwrap(),
        Some((stored.version, Some(second.id)))
    );
    let live = store
        .live_session(Timestamp::from_second(1_789_000_000).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(live.routine_day, Some(second.id));
    let activity = store.routine_activity().unwrap();
    assert_eq!(activity.len(), 1);
    assert_eq!(
        (
            activity[0].routine,
            activity[0].last_routine_day,
            activity[0].sessions,
            activity[0].first_day
        ),
        (routine, Some(second.id), 1, monday)
    );
    let plain = store.start_session(draft(monday)).unwrap();
    assert_eq!(store.session_routine(plain).unwrap(), None);

    let delivered = store
        .receive_delivered_routine(
            "De tu entrenadora",
            uuid::Uuid::now_v7(),
            Some("  Martina  "),
            Id::generate(),
            &content,
        )
        .unwrap();
    let listed = store.routines().unwrap();
    assert!(listed.iter().any(|summary| summary.id == delivered
        && summary.from_professional
        && summary.owner_name.as_deref() == Some("Martina")));
    let unnamed = store
        .receive_delivered_routine(
            "Sin nombre",
            uuid::Uuid::now_v7(),
            Some(" "),
            Id::generate(),
            &content,
        )
        .unwrap();
    assert!(
        store
            .routines()
            .unwrap()
            .iter()
            .any(|summary| summary.id == unnamed && summary.owner_name.is_none()),
        "a blank name is not kept"
    );
}

#[test]
fn complete_weeks_keep_their_ranges_and_volume() {
    let mut store = store();
    let bench = bench();
    let catalog: HashMap<ExerciseId, Exercise> = [(bench.id, bench.clone())].into();
    store
        .set_goal(GoalPeriod {
            from: date(2026, 1, 1),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
        })
        .unwrap();
    let monday = date(2026, 11, 23);
    let session = store.start_session(draft(monday)).unwrap();
    for _ in 0..4 {
        store
            .log_set(
                session,
                &SetRecord::new(bench.id)
                    .with_lift(Mass::from_kg(60.0).unwrap(), 8)
                    .with_effort(Effort::Rir(Rir::new(2).unwrap())),
            )
            .unwrap();
    }
    store.refresh_derived(&catalog, 1).unwrap();
    let running = store.analyze_week(monday, monday, &catalog).unwrap();
    assert_eq!(
        store.record_week_ranges(&running).unwrap(),
        0,
        "week not over"
    );
    let today = monday.checked_add(8.days()).unwrap();
    let analysis = store.analyze_week(monday, today, &catalog).unwrap();
    let written = store.record_week_ranges(&analysis).unwrap();
    assert_eq!(usize::try_from(written).unwrap(), Muscle::COUNT);
    assert_eq!(store.record_week_ranges(&analysis).unwrap(), 0, "unchanged");
    assert!(
        store
            .pending_outbox(500)
            .unwrap()
            .iter()
            .any(|entry| entry.entity == Some(Entity::WeekRange))
    );
    let export = store
        .export_category(myos_store::Category::Training)
        .unwrap();
    let ranges = export
        .tables
        .iter()
        .find(|table| table.name == "week_range")
        .unwrap();
    assert_eq!(usize::try_from(ranges.rows).unwrap(), Muscle::COUNT);
    // Chest: 4 sets reached, with the hypertrophy intermediate range.
    assert!(ranges.csv.lines().any(|line| line.contains(",4000,0")));

    let live_rows = |store: &Store| {
        let export = store
            .export_category(myos_store::Category::Training)
            .unwrap();
        let table = export
            .tables
            .iter()
            .find(|table| table.name == "week_range")
            .unwrap()
            .rows;
        usize::try_from(table).unwrap()
    };
    let sunday = date(2026, 11, 22);

    // Another device's region starts weeks on Sunday (no choice of the
    // user's): its week does not tombstone this one, or each device would
    // keep replacing the other's.
    store.set_region_week_start(jiff::civil::Weekday::Sunday);
    store.refresh_derived(&catalog, 1).unwrap();
    let regional = store.analyze_week(sunday, today, &catalog).unwrap();
    store.record_week_ranges(&regional).unwrap();
    assert_eq!(live_rows(&store), 2 * Muscle::COUNT, "both kept");

    // The user chooses Sunday: the week recorded for the same days replaces
    // the Monday one instead of counting them twice.
    store
        .set_preferences(&myos_core::profile::Preferences {
            week_start: Some(jiff::civil::Weekday::Sunday),
            ..myos_core::profile::Preferences::default()
        })
        .unwrap();
    store.refresh_derived(&catalog, 1).unwrap();
    let shifted = store.analyze_week(sunday, today, &catalog).unwrap();
    store.record_week_ranges(&shifted).unwrap();
    assert_eq!(
        live_rows(&store),
        Muscle::COUNT,
        "one week of ranges for those days"
    );
    // Alerts for that client: eight days without training, nothing else.
    let alerts = store.client_alerts(today, &catalog).unwrap();
    assert_eq!(
        alerts
            .iter()
            .map(|alert| (alert.kind, alert.value))
            .collect::<Vec<_>>(),
        [(myos_core::alerts::AlertKind::NoTraining, 8)]
    );
    // Substitutes come from the pool (nothing else does chest here).
    let other = Exercise {
        id: Id::generate(),
        ..bench.clone()
    };
    let found = store
        .substitutes_for(&bench, None, [&other], today, 5)
        .unwrap();
    assert_eq!(found[0].exercise, other.id);
}
