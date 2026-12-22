//! Equipment profiles and the tags of user exercises.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile, EquipmentSet};
use myos_core::exercise::Modality;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::profile::Level;
use myos_core::units::Mass;
use myos_store::{DatabaseKey, Error, ExerciseDraft, Store};

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

fn profile(name: &str, is_default: bool, items: &[Equipment]) -> EquipmentProfile {
    EquipmentProfile {
        name: name.into(),
        is_default,
        items: items
            .iter()
            .map(|&equipment| EquipmentItem {
                equipment,
                max_load: None,
            })
            .collect(),
    }
}

#[test]
fn one_default_profile_decides_the_available_equipment() {
    let mut store = store();
    assert_eq!(store.default_equipment().unwrap(), None, "nothing said yet");
    let home = store
        .create_equipment_profile(&profile("Casa", true, &[Equipment::Dumbbell]))
        .unwrap();
    let mut gym = profile("Gimnasio", true, &[Equipment::Barbell, Equipment::Bench]);
    gym.items[0].max_load = Some(Mass::from_grams(140_000));
    let gym_id = store.create_equipment_profile(&gym).unwrap();

    let profiles = store.equipment_profiles().unwrap();
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0], (gym_id, gym.clone()));
    assert!(
        !profiles[1].1.is_default,
        "the newer default cleared the old"
    );
    assert_eq!(
        store.default_equipment().unwrap(),
        Some(
            EquipmentSet::EMPTY
                .with(Equipment::Barbell)
                .with(Equipment::Bench)
        )
    );

    store
        .update_equipment_profile(home, &profile("Casa", true, &[Equipment::Bands]))
        .unwrap();
    assert_eq!(
        store.default_equipment().unwrap(),
        Some(EquipmentSet::EMPTY.with(Equipment::Bands))
    );
    store.delete_equipment_profile(home).unwrap();
    assert_eq!(store.equipment_profiles().unwrap().len(), 1);
    assert_eq!(store.default_equipment().unwrap(), None);
    assert!(matches!(
        store.delete_equipment_profile(home),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn invalid_profiles_are_refused() {
    let mut store = store();
    assert!(
        store
            .create_equipment_profile(&profile("", false, &[]))
            .is_err()
    );
    assert!(
        store
            .create_equipment_profile(&profile(
                "Casa",
                false,
                &[Equipment::Bench, Equipment::Bench]
            ))
            .is_err()
    );
    let mut heavy = profile("Casa", false, &[Equipment::Barbell]);
    heavy.items[0].max_load = Some(Mass::from_grams(4_000_001));
    assert!(store.create_equipment_profile(&heavy).is_err());
}

#[test]
fn user_exercises_keep_movement_equipment_and_level() {
    let mut store = store();
    let draft = ExerciseDraft::new("Remo con mancuerna", Modality::Strength)
        .with_movement(MovementSet::EMPTY.with(MovementPattern::HorizontalPull))
        .with_equipment(
            EquipmentSet::EMPTY
                .with(Equipment::Dumbbell)
                .with(Equipment::Bench),
        )
        .with_level(Level::Beginner);
    let id = store.create_custom_exercise(&draft).unwrap();
    let stored = &store.custom_exercises(false).unwrap()[0].exercise;
    assert_eq!(stored.id, id);
    assert_eq!(stored.movement, draft.movement);
    assert_eq!(stored.equipment, draft.equipment);
    assert_eq!(stored.level, Some(Level::Beginner));

    let edited = ExerciseDraft::new("Remo con mancuerna", Modality::Strength)
        .with_movement(MovementSet::EMPTY.with(MovementPattern::Isolation));
    store.update_custom_exercise(id, &edited).unwrap();
    let stored = &store.custom_exercises(false).unwrap()[0].exercise;
    assert_eq!(stored.movement, edited.movement);
    assert!(stored.equipment.is_empty());
    assert_eq!(stored.level, None);
}
