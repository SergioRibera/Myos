//! Routines and plans that leave the database whole, and routines received
//! from someone else.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use myos_core::id::Id;
use myos_core::routine::{
    FollowMode, Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem,
};
use myos_core::units::Mass;
use myos_store::transfer::{routine_from_bytes, routine_to_bytes};
use myos_store::{DatabaseKey, Error, Store};

fn content(load_kg: f64) -> RoutineContent {
    RoutineContent {
        days: vec![RoutineDay {
            id: myos_core::id::Id::generate(),
            name: "Push".into(),
            weekdays: myos_core::routine::Weekdays::default(),
            blocks: vec![RoutineBlock {
                items: vec![RoutineItem {
                    id: Id::generate(),
                    exercise: Id::generate(),
                    sets: 3,
                    reps: Some((8, 12)),
                    effort: None,
                    rest: None,
                    load: Mass::from_kg(load_kg),
                    progression: Progression::None,
                    step: None,
                    note: None,
                }],
                ..RoutineBlock::default()
            }],
        }],
    }
}

#[test]
fn routine_bytes_round_trip_and_refuse_garbage() {
    let original = content(60.0);
    let bytes = routine_to_bytes(&original).unwrap();
    assert_eq!(routine_from_bytes(&bytes).unwrap(), original);
    assert!(matches!(
        routine_from_bytes(&[0xff, 0x01]),
        Err(Error::Payload(_))
    ));
}

#[test]
fn received_routines_remember_and_advance_the_followed_version() {
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    let first = Id::generate();
    let routine = store
        .receive_routine("Coach plan", FollowMode::Follow, first, &content(50.0))
        .unwrap();
    let stored = store.routine(routine).unwrap();
    assert_eq!(stored.follow, FollowMode::Follow);
    assert_eq!(stored.followed_version, Some(first));
    assert_eq!(stored.number, 1);

    let second = Id::generate();
    let newer = content(55.0);
    store
        .follow_routine_version(routine, second, &newer)
        .unwrap();
    let stored = store.routine(routine).unwrap();
    assert_eq!(stored.followed_version, Some(second));
    assert_eq!((stored.number, stored.content), (2, newer));

    // Own edits keep the followed version.
    store.save_routine_version(routine, &content(57.5)).unwrap();
    assert_eq!(
        store.routine(routine).unwrap().followed_version,
        Some(second)
    );
}

#[test]
fn phases_round_trip_and_refuse_unknown_fields() {
    use myos_core::plan::{Multiplier, Phase, PhaseKind};
    use myos_store::tlv::Tlv;
    use myos_store::transfer::{phases_from_bytes, phases_to_bytes};

    let phase = Phase {
        starts_on: jiff::civil::date(2027, 1, 4),
        ends_on: jiff::civil::date(2027, 1, 31),
        kind: PhaseKind::Deload,
        volume: Multiplier::from_basis_points(6_000).unwrap(),
        intensity: Multiplier::NEUTRAL,
    };
    let bytes = phases_to_bytes(std::slice::from_ref(&phase)).unwrap();
    assert_eq!(phases_from_bytes(&bytes).unwrap(), vec![phase]);
    assert!(phases_to_bytes(&[]).is_err());

    let mut member = Tlv::default();
    member
        .put_int(1, 1)
        .put_int(2, 2)
        .put_uint(3, 1)
        .put_uint(4, 1)
        .put_uint(5, 1)
        .put_uint(6, 9);
    let mut record = Tlv::default();
    record.put_record(1, &member);
    assert!(phases_from_bytes(&record.encode()).is_err());
}
