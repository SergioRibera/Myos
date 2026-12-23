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
        note: None,
    };
    let (a, b, c) = (item(3), item(3), item(4));
    let day = |items: Vec<RoutineItem>| RoutineDay {
        id: myos_core::id::Id::generate(),
        name: "D".to_owned(),
        weekdays: myos_core::routine::Weekdays::default(),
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
    assert_eq!(AlertModel::V2.code(), 2);
    assert_eq!(AlertModel::default(), AlertModel::V2);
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
    let alerts = AlertModel::V2.alerts(&input(Some(date(2026, 12, 3))));
    assert_eq!(alerts.len(), 1);
    assert_eq!(
        (alerts[0].kind, alerts[0].value),
        (AlertKind::NoTraining, 7)
    );
    assert_eq!(AlertModel::V2.alerts(&input(Some(date(2026, 12, 4)))), []);
    assert_eq!(AlertModel::V2.alerts(&input(None)), []);
}

#[test]
fn proposed_plans_build_then_taper() {
    use myos_core::plan::{Event, EventKind, EventPriority, PhaseKind, propose_phases};
    let event = |priority| Event {
        on: date(2027, 3, 14),
        ends_on: None,
        kind: EventKind::Race,
        priority,
        name: "10K".to_owned(),
    };
    let phases = propose_phases(date(2026, 12, 1), &event(EventPriority::High));
    let kinds: Vec<_> = phases.iter().map(|phase| phase.kind).collect();
    assert_eq!(
        kinds,
        [
            PhaseKind::Accumulation,
            PhaseKind::Deload,
            PhaseKind::Accumulation,
            PhaseKind::Deload,
            PhaseKind::Accumulation,
            PhaseKind::Intensification,
            PhaseKind::Taper,
        ]
    );
    // Contiguous, from the start to the event.
    assert_eq!(phases[0].starts_on, date(2026, 12, 1));
    assert_eq!(
        phases.last().map(|phase| phase.ends_on),
        Some(date(2027, 3, 14))
    );
    for pair in phases.windows(2) {
        assert_eq!(pair[0].ends_on.tomorrow().ok(), Some(pair[1].starts_on));
    }
    // A close event: taper only. Low priority: no taper.
    let close = propose_phases(date(2027, 3, 8), &event(EventPriority::High));
    assert_eq!(close.len(), 1);
    assert_eq!(close[0].kind, PhaseKind::Taper);
    let low = propose_phases(date(2027, 2, 1), &event(EventPriority::Low));
    assert!(low.iter().all(|phase| phase.kind != PhaseKind::Taper));
    assert_eq!(
        propose_phases(date(2027, 4, 1), &event(EventPriority::High)),
        []
    );
}

#[test]
fn proposals_adjust_the_taper_and_keep_trips_at_maintenance() {
    use myos_core::plan::{
        Event, EventKind, EventPriority, Multiplier, PhaseKind, propose_phases_with, reduced_sets,
    };
    use myos_core::ranges::{ActivePhase, PhaseSource};
    let fight = Event {
        on: date(2027, 1, 20),
        ends_on: None,
        kind: EventKind::Fight,
        priority: EventPriority::Medium,
        name: "Pelea".to_owned(),
    };
    let three_weeks = propose_phases_with(date(2026, 11, 18), &fight, 21);
    let taper = three_weeks.last().expect("taper");
    assert_eq!(
        (taper.kind, taper.starts_on, taper.ends_on),
        (PhaseKind::Taper, date(2026, 12, 30), date(2027, 1, 20))
    );
    let through = propose_phases_with(date(2026, 11, 18), &fight, 0);
    assert!(through.iter().all(|phase| phase.kind != PhaseKind::Taper));
    // Past the cap, three weeks.
    assert_eq!(
        propose_phases_with(date(2026, 11, 18), &fight, 60).last(),
        Some(taper)
    );

    let trip = Event {
        on: date(2026, 12, 27),
        ends_on: Some(date(2026, 12, 31)),
        kind: EventKind::Travel,
        priority: EventPriority::High,
        name: "Costa".to_owned(),
    };
    let away = propose_phases_with(date(2026, 11, 18), &trip, 14);
    assert_eq!(away.len(), 1);
    assert_eq!(
        (away[0].kind, away[0].starts_on, away[0].ends_on),
        (
            PhaseKind::Maintenance,
            date(2026, 12, 27),
            date(2026, 12, 31)
        )
    );
    // A trip is never tapered for; its days are maintenance.
    let events = [trip];
    assert_eq!(
        ActivePhase::on(date(2026, 12, 20), &[], &events).kind,
        PhaseKind::Accumulation
    );
    let during = ActivePhase::on(date(2026, 12, 29), &[], &events);
    assert_eq!(
        (during.kind, during.source),
        (PhaseKind::Maintenance, PhaseSource::Event)
    );

    let half = Multiplier::from_basis_points(5_000).expect("half");
    assert_eq!(reduced_sets(4, half), 2);
    assert_eq!(reduced_sets(3, half), 2);
    assert_eq!(reduced_sets(1, half), 1);
    assert_eq!(reduced_sets(5, Multiplier::NEUTRAL), 5);
}
