//! Exercise suggestions: filters, ranking and reasons.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::BTreeMap;

use myos_core::analysis::{BalancePair, Explanation, Finding, Input, InputKey, Rule, Subject};
use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::exercise::{Exercise, Modality};
use myos_core::id::Id;
use myos_core::load::SetEquivalents;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget, Share};
use myos_core::profile::{Goal, Level};
use myos_core::ranges::{Basis, Confidence};
use myos_core::suggest::{Reason, Request, Situation, Target, rank};

fn exercise(
    targets: &[(Muscle, MuscleRole)],
    pattern: MovementPattern,
    equipment: &[Equipment],
    level: Option<Level>,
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
        equipment: equipment.iter().copied().collect(),
        level,
    }
}

fn situation(equipment: Option<&[Equipment]>) -> Situation {
    Situation {
        equipment: equipment.map(|items| items.iter().copied().collect::<EquipmentSet>()),
        level: Level::Intermediate,
        familiar: BTreeMap::new(),
    }
}

const fn finding(rule: Rule, subject: Subject, inputs: Vec<Input>) -> Finding {
    Finding {
        rule,
        rule_version: rule.version(),
        kind: rule.kind(),
        subject,
        basis: Basis::Conventional,
        confidence: Confidence::Low,
        estimated: false,
        notify: false,
        band: 0,
        explanation: Explanation::BelowMin {
            muscle: Muscle::Chest,
            goal: Goal::Hypertrophy,
            volume: SetEquivalents::ZERO,
            min: SetEquivalents::ZERO,
        },
        inputs,
    }
}

#[test]
fn findings_map_to_their_short_side() {
    let deficit = finding(
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::Glutes),
        vec![],
    );
    assert_eq!(
        Request::for_finding(&deficit).unwrap().target,
        Target::Muscle(Muscle::Glutes)
    );
    let push_pull = finding(
        Rule::BalanceHorizontalPushPull,
        Subject::Pair(BalancePair::HorizontalPushPull),
        vec![],
    );
    let request = Request::for_finding(&push_pull).unwrap();
    assert_eq!(
        (request.target, request.avoid),
        (Target::Muscle(Muscle::UpperBack), vec![Muscle::Chest])
    );
    let vertical = finding(
        Rule::BalanceVerticalPushPull,
        Subject::Pair(BalancePair::VerticalPushPull),
        vec![],
    );
    assert_eq!(
        Request::for_finding(&vertical).unwrap().target,
        Target::Pattern(MovementPattern::VerticalPull)
    );
    let trunk = |front| {
        finding(
            Rule::BalanceTrunk,
            Subject::Pair(BalancePair::Trunk),
            vec![Input {
                key: InputKey::SideA,
                value: front,
            }],
        )
    };
    assert_eq!(
        Request::for_finding(&trunk(0)).unwrap().target,
        Target::Muscle(Muscle::Abs)
    );
    assert_eq!(
        Request::for_finding(&trunk(9_000)).unwrap().target,
        Target::Muscle(Muscle::LowerBack)
    );
    let spike = finding(Rule::VolumeSpike, Subject::Muscle(Muscle::Chest), vec![]);
    assert_eq!(Request::for_finding(&spike), None);
}

#[test]
fn candidates_follow_target_share_avoidance_and_familiarity() {
    use Muscle as M;
    use MuscleRole::{Primary as P, Secondary as S};
    let row = exercise(
        &[(M::UpperBack, P), (M::Biceps, S)],
        MovementPattern::HorizontalPull,
        &[Equipment::Barbell],
        None,
    );
    let face_pull = exercise(
        &[(M::RearDeltoids, P), (M::UpperBack, S)],
        MovementPattern::HorizontalPull,
        &[Equipment::Cable],
        None,
    );
    // Works the back but presses too: penalized for loading the chest.
    let odd = exercise(
        &[(M::UpperBack, P), (M::Chest, P)],
        MovementPattern::HorizontalPull,
        &[],
        None,
    );
    let bench = exercise(
        &[(M::Chest, P)],
        MovementPattern::HorizontalPush,
        &[Equipment::Barbell],
        None,
    );
    let mut cardio = exercise(&[(M::UpperBack, P)], MovementPattern::Locomotion, &[], None);
    cardio.modality = Modality::Cardio;
    let all = [row.clone(), face_pull.clone(), odd.clone(), bench, cardio];
    let request = Request {
        target: Target::Muscle(M::UpperBack),
        avoid: vec![M::Chest],
    };

    let ranked = rank(&all, &request, &situation(None), 10);
    let order: Vec<_> = ranked.iter().map(|candidate| candidate.exercise).collect();
    // Row 10 000, odd 10 000 − 5 000, face pull 5 000: ties keep the
    // higher target share first.
    assert_eq!(order, [row.id, odd.id, face_pull.id]);
    assert_eq!(ranked[0].score, 10_000);
    assert!(ranked[0].reasons.contains(&Reason::EquipmentUnknown));
    assert!(ranked[1].reasons.contains(&Reason::AlsoLoads {
        muscle: M::Chest,
        share: Share::FULL
    }));

    // Familiar exercises move up.
    let mut familiar = situation(None);
    familiar.familiar.insert(face_pull.id, 3);
    let ranked = rank(&all, &request, &familiar, 10);
    assert_eq!(ranked[1].exercise, face_pull.id);
    assert_eq!(ranked[1].score, 7_500);
    assert!(
        ranked[1]
            .reasons
            .contains(&Reason::AlreadyInTraining { sessions: 3 })
    );

    // Equipment filters: only the body-weight and cable ones.
    let ranked = rank(&all, &request, &situation(Some(&[Equipment::Cable])), 10);
    let order: Vec<_> = ranked.iter().map(|candidate| candidate.exercise).collect();
    assert_eq!(order, [odd.id, face_pull.id]);
    assert!(ranked[0].reasons.contains(&Reason::FitsEquipment));
    assert_eq!(rank(&all, &request, &situation(None), 1).len(), 1);
}

#[test]
fn levels_and_patterns_filter() {
    let pull_up = exercise(
        &[(Muscle::UpperBack, MuscleRole::Primary)],
        MovementPattern::VerticalPull,
        &[Equipment::PullUpBar],
        Some(Level::Beginner),
    );
    let muscle_up = exercise(
        &[(Muscle::UpperBack, MuscleRole::Primary)],
        MovementPattern::VerticalPull,
        &[Equipment::PullUpBar],
        Some(Level::Advanced),
    );
    let row = exercise(
        &[(Muscle::UpperBack, MuscleRole::Primary)],
        MovementPattern::HorizontalPull,
        &[],
        None,
    );
    let all = [pull_up.clone(), muscle_up, row];
    let request = Request {
        target: Target::Pattern(MovementPattern::VerticalPull),
        avoid: vec![],
    };
    let ranked = rank(&all, &request, &situation(None), 10);
    assert_eq!(ranked.len(), 1, "too advanced and wrong pattern left out");
    assert_eq!(ranked[0].exercise, pull_up.id);
    assert!(
        ranked[0]
            .reasons
            .contains(&Reason::Pattern(MovementPattern::VerticalPull))
    );
}
