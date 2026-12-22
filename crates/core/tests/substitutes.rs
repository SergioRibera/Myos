//! Exercise substitution, routine adherence and client alerts.

use std::collections::BTreeMap;

use jiff::civil::date;
use myos_core::alerts::{AlertInput, AlertKind, AlertModel};
use myos_core::code::Code;
use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::exercise::{Exercise, Modality};
use myos_core::id::Id;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::profile::Level;
use myos_core::routine::{
    BlockKind, Progression, RoutineAdherence, RoutineBlock, RoutineContent, RoutineDay, RoutineItem,
};
use myos_core::suggest::{Reason, Situation, substitutes};

fn exercise(
    targets: &[(Muscle, MuscleRole)],
    pattern: MovementPattern,
    equipment: EquipmentSet,
) -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: targets
            .iter()
            .map(|&(muscle, role)| MuscleTarget::new(muscle, role))
            .collect(),
        movement: MovementSet::EMPTY.with(pattern),
        equipment,
        level: None,
    }
}

#[test]
fn substitutes_keep_the_muscles_with_the_equipment_at_hand() {
    use Muscle as M;
    use MuscleRole::{Primary as P, Secondary as S};
    let barbell = EquipmentSet::EMPTY.with(Equipment::Barbell);
    let dumbbells = EquipmentSet::EMPTY.with(Equipment::Dumbbell);
    let bench = exercise(
        &[(M::Chest, P), (M::Triceps, S), (M::FrontDeltoids, S)],
        MovementPattern::HorizontalPush,
        barbell.with(Equipment::Bench),
    );
    let db_press = exercise(
        &[(M::Chest, P), (M::Triceps, S), (M::FrontDeltoids, S)],
        MovementPattern::HorizontalPush,
        dumbbells,
    );
    let push_up = exercise(
        &[(M::Chest, P), (M::Triceps, S)],
        MovementPattern::HorizontalPush,
        EquipmentSet::EMPTY,
    );
    let curl = exercise(&[(M::Biceps, P)], MovementPattern::Isolation, dumbbells);
    let situation = Situation {
        equipment: Some(dumbbells),
        level: Level::Intermediate,
        familiar: [(push_up.id, 3)].into(),
    };
    let pool = [bench.clone(), db_press.clone(), push_up.clone(), curl];
    let ranked = substitutes(&bench, &pool, &situation, 5);
    let ids: Vec<_> = ranked.iter().map(|candidate| candidate.exercise).collect();
    // Same score (a closer match against a familiar one): the closer match
    // first. The curl works other muscles and never comes up.
    assert_eq!(ids, [db_press.id, push_up.id]);
    assert!(matches!(ranked[1].reasons[0], Reason::Similar { .. }));
    assert!(
        ranked[1]
            .reasons
            .contains(&Reason::Pattern(MovementPattern::HorizontalPush))
    );
}

#[test]
fn routine_adherence_counts_sets_per_item_and_days() {
    let item = |sets| RoutineItem {
        id: Id::generate(),
        exercise: Id::generate(),
        sets,
        reps: None,
        effort: None,
        rest: None,
        load: None,
        progression: Progression::None,
        step: None,
    };
    let (a, b, c) = (item(3), item(3), item(4));
    let day = |items: Vec<RoutineItem>| RoutineDay {
        name: "D".to_owned(),
        blocks: vec![RoutineBlock {
            kind: BlockKind::Single,
            rest: None,
            items,
        }],
    };
    let content = RoutineContent {
        days: vec![day(vec![a.clone(), b.clone()]), day(vec![c])],
    };
    let done: BTreeMap<_, u16> = [(a.id, 5), (b.id, 1)].into();
    let adherence = RoutineAdherence::compute(&content, &done);
    assert_eq!((adherence.days_done, adherence.days), (1, 2));
    // min(5, 3) + 1 + 0 over 10 planned sets.
    assert_eq!(adherence.sets_bp, 4_000);
    assert_eq!(adherence.items[0], (a.id, 3, 5));
}

#[test]
fn alerts_need_their_thresholds() {
    assert_eq!(AlertModel::V1.code(), 1);
    assert_eq!(
        [
            AlertKind::NoTraining,
            AlertKind::Imbalance,
            AlertKind::WeightOffTrack,
            AlertKind::EffortRising,
            AlertKind::DietOffPlan
        ]
        .map(Code::code),
        [1, 2, 3, 4, 5]
    );
    let input = |last| AlertInput {
        today: date(2026, 12, 10),
        last_session: last,
        analysis: None,
        weight: None,
        diet: &[],
    };
    let alerts = AlertModel::V1.alerts(&input(Some(date(2026, 12, 3))));
    assert_eq!(alerts.len(), 1);
    assert_eq!(
        (alerts[0].kind, alerts[0].value),
        (AlertKind::NoTraining, 7)
    );
    assert_eq!(AlertModel::V1.alerts(&input(Some(date(2026, 12, 4)))), []);
    assert_eq!(AlertModel::V1.alerts(&input(None)), []);
}
