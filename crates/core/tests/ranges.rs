//! Reference volume ranges: table, tiers, age, overrides and phases.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use jiff::civil::{Date, date};
use myos_core::code::Code;
use myos_core::muscle::Muscle;
use myos_core::plan::{Event, EventKind, EventPriority, Multiplier, Phase, PhaseKind};
use myos_core::profile::{Goal, Level, Sex};
use myos_core::ranges::{
    ActivePhase, Basis, Confidence, OverrideAuthor, PhaseSource, RangeInputs, RangeModel,
    RangeNote, RangeOverride, RangeSource, Tier, VolumeRange, age_on,
};
use myos_core::volume::DaySpan;
use uuid::Uuid;

const MODEL: RangeModel = RangeModel::ReferenceV2;

const fn inputs(goal: Goal, level: Level) -> RangeInputs {
    RangeInputs {
        goal,
        level,
        age: Some(30),
        sex: None,
        phase: ActivePhase::DEFAULT,
    }
}

fn sets(range: VolumeRange) -> (f64, f64, f64) {
    (range.min().get(), range.target().get(), range.upper().get())
}

const fn phase(kind: PhaseKind) -> ActivePhase {
    ActivePhase {
        kind,
        volume: Multiplier::NEUTRAL,
        source: PhaseSource::Plan,
    }
}

#[test]
fn codes_are_pinned() {
    assert_eq!(RangeModel::ReferenceV1.code(), 1);
    assert_eq!(RangeModel::ReferenceV2.code(), 2);
    assert_eq!(RangeModel::default(), RangeModel::ReferenceV2);
    assert_eq!(myos_core::guidance::GuidanceModel::V1.code(), 1);
    for (tier, code) in [(Tier::A, 1), (Tier::B, 2), (Tier::C, 3), (Tier::D, 4)] {
        assert_eq!(tier.code(), code);
    }
    for (basis, code) in [
        (Basis::Evidence, 1),
        (Basis::Derived, 2),
        (Basis::Conventional, 3),
    ] {
        assert_eq!(basis.code(), code);
    }
    for (confidence, code) in [
        (Confidence::Low, 1),
        (Confidence::Moderate, 2),
        (Confidence::High, 3),
    ] {
        assert_eq!(confidence.code(), code);
    }
    for (index, note) in [
        RangeNote::General,
        RangeNote::Indirect,
        RangeNote::Neck,
        RangeNote::Calibration,
        RangeNote::Deload,
        RangeNote::Taper,
        RangeNote::Maintenance,
        RangeNote::Intensification,
        RangeNote::StrengthVolume,
        RangeNote::Performance,
        RangeNote::EnduranceUpperBody,
        RangeNote::OlderAdults,
        RangeNote::Cycle,
        RangeNote::SetByUser,
        RangeNote::SetByProfessional,
        RangeNote::Recomposition,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(usize::from(note.code()), index + 1);
    }
}

#[test]
fn tier_a_follows_the_goal_by_level_table() {
    for (goal, rows) in [
        (Goal::Hypertrophy, [(6, 10, 16), (8, 14, 22), (10, 16, 26)]),
        (Goal::Strength, [(4, 6, 12), (5, 8, 14), (6, 10, 16)]),
        (Goal::FatLoss, [(6, 10, 14), (8, 12, 18), (10, 14, 20)]),
        (Goal::Health, [(4, 6, 14), (4, 6, 14), (4, 6, 14)]),
        (Goal::Endurance, [(2, 4, 10), (3, 6, 10), (4, 6, 12)]),
        (Goal::Performance, [(4, 8, 12), (6, 10, 16), (6, 10, 18)]),
        (
            Goal::Recomposition,
            [(6, 10, 16), (8, 14, 22), (10, 16, 26)],
        ),
    ] {
        for (level, (min, target, upper)) in [Level::Beginner, Level::Intermediate, Level::Advanced]
            .into_iter()
            .zip(rows)
        {
            let range = MODEL.reference(Muscle::Quadriceps, &inputs(goal, level));
            assert_eq!(
                sets(range),
                (f64::from(min), f64::from(target), f64::from(upper)),
                "{goal:?} {level:?}"
            );
        }
    }
}

#[test]
fn tiers_scale_the_table_and_round_to_half_sets() {
    let hypertrophy = inputs(Goal::Hypertrophy, Level::Intermediate);
    assert_eq!(MODEL.tier(Muscle::Chest), Tier::A);
    // Tier B: 8 × 0.5, 14 × 0.7 = 9.8 → 10, 22.
    assert_eq!(MODEL.tier(Muscle::RearDeltoids), Tier::B);
    assert_eq!(
        sets(MODEL.reference(Muscle::RearDeltoids, &hypertrophy)),
        (4.0, 10.0, 22.0)
    );
    // Tier C: 8 × 0.3 = 2.4 → 2.5, 7, 22 × 0.8 = 17.6 → 17.5.
    assert_eq!(
        sets(MODEL.reference(Muscle::Abs, &hypertrophy)),
        (2.5, 7.0, 17.5)
    );
    // Lower back: upper × 0.6 = 13.2 → 13.
    assert_eq!(
        sets(MODEL.reference(Muscle::LowerBack, &hypertrophy)),
        (2.5, 7.0, 13.0)
    );
    // The lateral deltoid is ranged like the other deltoid heads.
    assert_eq!(MODEL.tier(Muscle::LateralDeltoids), Tier::B);
    assert_eq!(
        MODEL.reference(Muscle::LateralDeltoids, &hypertrophy),
        MODEL.reference(Muscle::RearDeltoids, &hypertrophy)
    );
    assert_eq!(
        myos_core::ranges::region(Muscle::LateralDeltoids),
        myos_core::ranges::Region::Upper
    );
    // Neck: nothing to reach.
    assert_eq!(MODEL.tier(Muscle::Neck), Tier::D);
    assert_eq!(
        sets(MODEL.reference(Muscle::Neck, &hypertrophy)),
        (0.0, 0.0, 17.5)
    );
    for muscle in Muscle::ALL {
        let range = MODEL.reference(muscle, &hypertrophy);
        assert!(range.min() <= range.target() && range.target() <= range.upper());
    }
}

#[test]
fn endurance_keeps_the_upper_body_at_the_health_row() {
    let endurance = inputs(Goal::Endurance, Level::Advanced);
    assert_eq!(
        sets(MODEL.reference(Muscle::Quadriceps, &endurance)),
        (4.0, 6.0, 12.0)
    );
    assert_eq!(
        sets(MODEL.reference(Muscle::Chest, &endurance)),
        (4.0, 6.0, 14.0)
    );
    let resolved = MODEL.resolve(Muscle::Chest, &endurance, &[]);
    assert!(resolved.notes.contains(&RangeNote::EnduranceUpperBody));
}

#[test]
fn from_65_the_upper_bound_drops_by_a_fifth() {
    let mut older = inputs(Goal::Hypertrophy, Level::Intermediate);
    older.age = Some(64);
    assert_eq!(
        sets(MODEL.reference(Muscle::Chest, &older)),
        (8.0, 14.0, 22.0)
    );
    older.age = Some(65);
    // 22 × 0.8 = 17.6 → 17.5; min and target kept.
    assert_eq!(
        sets(MODEL.reference(Muscle::Chest, &older)),
        (8.0, 14.0, 17.5)
    );
    // Target never above the lowered upper: 16 × 0.8 = 12.8 → 13 < 14.
    let mut health = inputs(Goal::Health, Level::Beginner);
    health.age = Some(70);
    let range = MODEL.reference(Muscle::Chest, &health);
    assert_eq!(sets(range), (4.0, 6.0, 11.0));
    assert!(
        MODEL
            .resolve(Muscle::Chest, &health, &[])
            .notes
            .contains(&RangeNote::OlderAdults)
    );
    assert_eq!(age_on(Some(1960), date(2026, 1, 1)), Some(66));
    assert_eq!(age_on(None, date(2026, 1, 1)), None);
    assert_eq!(age_on(Some(2030), date(2026, 1, 1)), None);
}

#[test]
fn overrides_replace_the_reference_for_their_goal_and_level() {
    let coach = Uuid::from_u128(7);
    let custom = VolumeRange::from_milli(12_000, 18_000, 30_000).unwrap();
    let overrides = [RangeOverride {
        muscle: Muscle::Chest,
        goal: Goal::Hypertrophy,
        level: Level::Intermediate,
        range: custom,
        author: OverrideAuthor::Professional(coach),
    }];
    let base = inputs(Goal::Hypertrophy, Level::Intermediate);
    let resolved = MODEL.resolve(Muscle::Chest, &base, &overrides);
    assert_eq!(resolved.range, custom);
    assert_eq!(
        resolved.source,
        RangeSource::Override(OverrideAuthor::Professional(coach))
    );
    assert!(resolved.notes.contains(&RangeNote::SetByProfessional));
    // Another level or muscle keeps the reference.
    let other = MODEL.resolve(
        Muscle::Chest,
        &inputs(Goal::Hypertrophy, Level::Advanced),
        &overrides,
    );
    assert_eq!(other.source, RangeSource::Reference(MODEL));
    assert_eq!(
        MODEL.resolve(Muscle::Biceps, &base, &overrides).source,
        RangeSource::Reference(MODEL)
    );
    // Phases still scale an override: deload 0 / 9 / 18.
    let deload = RangeInputs {
        phase: phase(PhaseKind::Deload),
        ..base
    };
    assert_eq!(
        sets(MODEL.resolve(Muscle::Chest, &deload, &overrides).range),
        (0.0, 9.0, 18.0)
    );
    assert_eq!(VolumeRange::from_milli(3, 2, 4), None);
}

#[test]
fn phases_scale_the_range() {
    let base = inputs(Goal::Hypertrophy, Level::Intermediate);
    let with = |kind| {
        sets(
            MODEL
                .resolve(
                    Muscle::Chest,
                    &RangeInputs {
                        phase: phase(kind),
                        ..base
                    },
                    &[],
                )
                .range,
        )
    };
    assert_eq!(with(PhaseKind::Accumulation), (8.0, 14.0, 22.0));
    assert_eq!(with(PhaseKind::Calibration), (8.0, 14.0, 22.0));
    // 8 × 0.7 = 5.6 → 5.5; 14 × 0.75 = 10.5; 22 × 0.85 = 18.7 → 18.5.
    assert_eq!(with(PhaseKind::Intensification), (5.5, 10.5, 18.5));
    assert_eq!(with(PhaseKind::Deload), (0.0, 7.0, 13.0));
    assert_eq!(with(PhaseKind::Taper), (0.0, 7.0, 13.0));
    // Maintenance: max(2, 0.33 × 14 = 4.62 → 4.5).
    assert_eq!(with(PhaseKind::Maintenance), (4.5, 4.5, 22.0));
    // A plan's own multiplier goes on top: accumulation at 120 %.
    let pushed = RangeInputs {
        phase: ActivePhase {
            volume: Multiplier::from_basis_points(12_000).unwrap(),
            ..phase(PhaseKind::Accumulation)
        },
        ..base
    };
    assert_eq!(
        sets(MODEL.resolve(Muscle::Chest, &pushed, &[]).range),
        (9.5, 17.0, 26.5)
    );
}

#[test]
fn maintenance_floor_follows_tier_and_age() {
    let maintenance = RangeInputs {
        phase: phase(PhaseKind::Maintenance),
        ..inputs(Goal::Strength, Level::Beginner)
    };
    // Strength beginner chest: max(2, 0.33 × 6 = 1.98) = 2.
    assert_eq!(
        sets(MODEL.resolve(Muscle::Chest, &maintenance, &[]).range),
        (2.0, 2.0, 12.0)
    );
    // Tier B: max(2 × 0.5, 0.33 × 4) = 1.32 → 1.5.
    assert_eq!(
        MODEL
            .resolve(Muscle::Calves, &maintenance, &[])
            .range
            .min()
            .get(),
        1.5
    );
    // 65+: floor 4 (upper 12 × 0.8 = 9.5 still above).
    let older = RangeInputs {
        age: Some(67),
        ..maintenance
    };
    assert_eq!(
        sets(MODEL.resolve(Muscle::Chest, &older, &[]).range),
        (4.0, 4.0, 9.5)
    );
    assert_eq!(
        MODEL
            .resolve(Muscle::Neck, &maintenance, &[])
            .range
            .min()
            .get(),
        0.0
    );
}

fn event(on: Date, priority: EventPriority) -> Event {
    Event {
        on,
        ends_on: None,
        kind: EventKind::Race,
        priority,
        name: "10K".into(),
    }
}

#[test]
fn events_taper_by_priority_and_plans_win() {
    let race = date(2026, 12, 20);
    let high = [event(race, EventPriority::High)];
    let medium = [event(race, EventPriority::Medium)];
    let low = [event(race, EventPriority::Low)];
    let taper = |day, events: &[Event]| ActivePhase::on(day, &[], events).kind;
    assert_eq!(taper(date(2026, 12, 6), &high), PhaseKind::Taper);
    assert_eq!(taper(date(2026, 12, 5), &high), PhaseKind::Accumulation);
    assert_eq!(taper(race, &high), PhaseKind::Taper);
    assert_eq!(taper(date(2026, 12, 21), &high), PhaseKind::Accumulation);
    assert_eq!(taper(date(2026, 12, 13), &medium), PhaseKind::Taper);
    assert_eq!(taper(date(2026, 12, 12), &medium), PhaseKind::Accumulation);
    assert_eq!(taper(date(2026, 12, 19), &low), PhaseKind::Accumulation);
    assert_eq!(
        ActivePhase::on(date(2026, 12, 19), &[], &high).source,
        PhaseSource::Event
    );

    let plan = [Phase {
        starts_on: date(2026, 12, 14),
        ends_on: date(2026, 12, 20),
        kind: PhaseKind::Intensification,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    }];
    let planned = ActivePhase::on(date(2026, 12, 15), &plan, &high);
    assert_eq!(
        (planned.kind, planned.source),
        (PhaseKind::Intensification, PhaseSource::Plan)
    );
}

#[test]
fn a_week_takes_the_phase_of_most_of_its_days() {
    // Monday 2026-12-14 to Sunday 2026-12-20; deload from Thursday on.
    let week = DaySpan::iso_week(date(2026, 12, 16));
    let deload = |from| Phase {
        starts_on: from,
        ends_on: date(2026, 12, 31),
        kind: PhaseKind::Deload,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    };
    assert_eq!(
        ActivePhase::over(week, &[deload(date(2026, 12, 17))], &[]).kind,
        PhaseKind::Deload
    );
    assert_eq!(
        ActivePhase::over(week, &[deload(date(2026, 12, 18))], &[]).kind,
        PhaseKind::Accumulation
    );
}

#[test]
fn notes_explain_the_range() {
    let mut inputs = inputs(Goal::Strength, Level::Intermediate);
    inputs.sex = Some(Sex::Female);
    inputs.phase = phase(PhaseKind::Deload);
    let notes = MODEL.resolve(Muscle::Calves, &inputs, &[]).notes;
    assert_eq!(
        notes,
        [
            RangeNote::General,
            RangeNote::Indirect,
            RangeNote::Deload,
            RangeNote::StrengthVolume,
            RangeNote::Cycle,
        ]
    );
    let neck = MODEL.resolve(Muscle::Neck, &inputs, &[]).notes;
    assert!(neck.contains(&RangeNote::Neck));
}

#[test]
fn recomposition_takes_the_hypertrophy_rows_in_every_version() {
    for model in [RangeModel::ReferenceV1, RangeModel::ReferenceV2] {
        for level in [Level::Beginner, Level::Intermediate, Level::Advanced] {
            for muscle in Muscle::ALL {
                let recomposition = model.reference(muscle, &inputs(Goal::Recomposition, level));
                let hypertrophy = model.reference(muscle, &inputs(Goal::Hypertrophy, level));
                assert_eq!(recomposition, hypertrophy, "{model:?} {level:?} {muscle:?}");
            }
        }
    }
}

#[test]
fn versions_agree_on_the_goals_version_one_knew() {
    for goal in [
        Goal::Hypertrophy,
        Goal::Strength,
        Goal::Endurance,
        Goal::FatLoss,
        Goal::Health,
        Goal::Performance,
    ] {
        for level in [Level::Beginner, Level::Intermediate, Level::Advanced] {
            for muscle in Muscle::ALL {
                let inputs = inputs(goal, level);
                assert_eq!(
                    RangeModel::ReferenceV1.resolve(muscle, &inputs, &[]).range,
                    RangeModel::ReferenceV2.resolve(muscle, &inputs, &[]).range,
                );
            }
        }
    }
}

#[test]
fn recomposition_ranges_carry_their_note() {
    let resolved = MODEL.resolve(
        Muscle::Chest,
        &inputs(Goal::Recomposition, Level::Beginner),
        &[],
    );
    assert!(resolved.notes.contains(&RangeNote::Recomposition));
    let hypertrophy = MODEL.resolve(
        Muscle::Chest,
        &inputs(Goal::Hypertrophy, Level::Beginner),
        &[],
    );
    assert!(!hypertrophy.notes.contains(&RangeNote::Recomposition));
}
