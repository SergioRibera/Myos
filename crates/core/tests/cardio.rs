//! Estimated load of cardio and swimming (weighted load v2).
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::cardio::{self, CardioActivity};
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, Modality};
use myos_core::id::Id;
use myos_core::load::{Distribution, LoadBasis, LoadModel, SetLoad, Skipped};
use myos_core::movement::MovementSet;
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget, Share};
use myos_core::session::{Effort, HeartRateZones, Rir, Rpe, Session, SetKind, SetRecord, Stroke};
use myos_core::units::{Distance, Mass};
use myos_core::volume::{DaySpan, NoReferences, SkipReason, VolumeReport};

const EPSILON: f64 = 1e-9;

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < EPSILON,
        "expected {expected}, got {actual}"
    );
}

fn cardio(activity: Option<CardioActivity>) -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Cardio,
        activity,
        targets: vec![MuscleTarget::new(Muscle::Quadriceps, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

fn swim() -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Swimming,
        activity: None,
        targets: Vec::new(),
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

const fn minutes(value: u64) -> Duration {
    Duration::from_secs(value * 60)
}

fn rpe(value: f64) -> Effort {
    Effort::Rpe(Rpe::new(value).unwrap())
}

fn zones(per_zone: [u64; 5]) -> HeartRateZones {
    HeartRateZones(per_zone.map(minutes))
}

fn load(set: &SetRecord, exercise: &Exercise) -> Result<SetLoad, Skipped> {
    LoadModel::WeightedV2.set_load(set, exercise, None)
}

fn split(load: &SetLoad, exercise: &Exercise) -> Vec<(Muscle, f64)> {
    load.per_muscle(exercise)
        .map(|(muscle, amount)| (muscle, amount.get()))
        .collect()
}

#[test]
fn default_model_counts_cardio() {
    assert_eq!(LoadModel::default(), LoadModel::WeightedV2);
}

#[test]
fn every_activity_credits_its_table() {
    for activity in CardioActivity::ALL {
        let exercise = cardio(Some(activity));
        // RPE 9 = zone 5 (weight 1.0): 15 minutes are one set equivalent.
        let set = SetRecord::new(exercise.id)
            .with_duration(minutes(15))
            .with_effort(rpe(9.0));
        let load = load(&set, &exercise).unwrap();
        approx(load.base.get(), 1.0);
        assert!(load.is_estimate());
        assert_eq!(load.basis, LoadBasis::Activity);
        assert_eq!(load.distribution, Distribution::Activity(activity));
        assert_eq!(load.assumed, myos_core::load::Assumptions::default());
        let credited = split(&load, &exercise);
        assert!(!credited.is_empty(), "{activity:?}");
        for (muscle, amount) in &credited {
            approx(*amount, activity.share(*muscle).get());
        }
        let top = credited
            .iter()
            .map(|(_, amount)| *amount)
            .fold(0.0, f64::max);
        approx(top, 1.0);
        // The exercise's own targets are not used.
        assert_eq!(
            credited
                .iter()
                .filter(|(muscle, _)| *muscle == Muscle::Quadriceps)
                .count(),
            usize::from(activity.share(Muscle::Quadriceps) > Share::NONE)
        );
    }
}

#[test]
fn running_without_heart_rate_uses_the_default_intensity() {
    let run = cardio(Some(CardioActivity::Running));
    let set = SetRecord::new(run.id).with_duration(minutes(30));
    let load = load(&set, &run).unwrap();
    // 30 min × 0.3 / 15.
    approx(load.base.get(), 0.6);
    assert!(load.assumed.effort);
    assert!(!load.assumed.pace);
    let credited = split(&load, &run);
    assert_eq!(
        credited
            .iter()
            .map(|(muscle, _)| *muscle)
            .collect::<Vec<_>>(),
        vec![
            Muscle::Glutes,
            Muscle::Abductors,
            Muscle::Quadriceps,
            Muscle::Hamstrings,
            Muscle::Calves,
            Muscle::Soleus,
        ]
    );
    let soleus = credited
        .iter()
        .find(|(muscle, _)| *muscle == Muscle::Soleus);
    approx(soleus.unwrap().1, 0.6);
    let hamstrings = credited
        .iter()
        .find(|(muscle, _)| *muscle == Muscle::Hamstrings);
    approx(hamstrings.unwrap().1, 0.3);
}

#[test]
fn heart_rate_zones_scale_the_load() {
    let run = cardio(Some(CardioActivity::Running));
    let easy = SetRecord::new(run.id)
        .with_duration(minutes(30))
        .with_heart_rate_zones(zones([0, 30, 0, 0, 0]));
    let hard = SetRecord::new(run.id)
        .with_duration(minutes(30))
        .with_heart_rate_zones(zones([0, 10, 0, 20, 0]));
    let easy = load(&easy, &run).unwrap();
    let hard = load(&hard, &run).unwrap();
    // 30 × 0.25 / 15.
    approx(easy.base.get(), 0.5);
    // 30 × (10 × 0.25 + 20 × 0.8) / 30 / 15.
    approx(hard.base.get(), 18.5 / 15.0);
    assert!(!easy.assumed.effort && !hard.assumed.effort);

    // Zones win over an effort rating.
    let rated = SetRecord::new(run.id)
        .with_duration(minutes(30))
        .with_effort(rpe(10.0))
        .with_heart_rate_zones(zones([0, 30, 0, 0, 0]));
    approx(load(&rated, &run).unwrap().base.get(), 0.5);

    // Zone time alone gives the minutes.
    let zones_only = SetRecord::new(run.id).with_heart_rate_zones(zones([0, 0, 0, 0, 20]));
    approx(load(&zones_only, &run).unwrap().base.get(), 20.0 / 15.0);

    // Empty zones fall back to the effort rating, then the default.
    let empty = SetRecord::new(run.id)
        .with_duration(minutes(15))
        .with_heart_rate_zones(zones([0; 5]));
    let empty = load(&empty, &run).unwrap();
    approx(empty.base.get(), 0.3);
    assert!(empty.assumed.effort);
}

#[test]
fn effort_rating_replaces_missing_heart_rate() {
    let ride = cardio(Some(CardioActivity::Cycling));
    let at = |effort| {
        let set = SetRecord::new(ride.id)
            .with_duration(minutes(15))
            .with_effort(effort);
        load(&set, &ride).unwrap().base.get()
    };
    approx(at(rpe(2.0)), 0.15);
    approx(at(rpe(3.0)), 0.25);
    approx(at(rpe(6.0)), 0.35);
    approx(at(rpe(7.5)), 0.8);
    approx(at(rpe(10.0)), 1.0);
    // RIR 1 reads as RPE 9.
    approx(at(Effort::Rir(Rir::new(1).unwrap())), 1.0);
    // Low-intensity steady state counts far less than hard work.
    assert!(at(rpe(3.0)) * 3.0 < at(rpe(9.0)));
}

#[test]
fn distance_only_uses_the_reference_pace() {
    let run = cardio(Some(CardioActivity::Running));
    let set = SetRecord::new(run.id).with_distance(Distance::from_meters(5_000));
    let load = load(&set, &run).unwrap();
    // 5 km at 6 min/km = 30 min.
    approx(load.base.get(), 0.6);
    assert!(load.assumed.pace);

    // A duration wins over the distance.
    let timed = SetRecord::new(run.id)
        .with_distance(Distance::from_meters(5_000))
        .with_duration(minutes(15));
    let timed = LoadModel::WeightedV2.set_load(&timed, &run, None).unwrap();
    approx(timed.base.get(), 0.3);
    assert!(!timed.assumed.pace);

    // No pace for an elliptical: nothing to measure.
    let elliptical = cardio(Some(CardioActivity::Elliptical));
    let set = SetRecord::new(elliptical.id).with_distance(Distance::from_meters(3_000));
    assert_eq!(
        LoadModel::WeightedV2.set_load(&set, &elliptical, None),
        Err(Skipped::NoVolume)
    );
}

#[test]
fn empty_and_zero_sets_have_no_volume() {
    let run = cardio(Some(CardioActivity::Running));
    let skipped = |set: SetRecord| LoadModel::WeightedV2.set_load(&set, &run, None);
    assert_eq!(skipped(SetRecord::new(run.id)), Err(Skipped::NoVolume));
    assert_eq!(
        skipped(SetRecord::new(run.id).with_duration(Duration::ZERO)),
        Err(Skipped::NoVolume)
    );
    assert_eq!(
        skipped(SetRecord::new(run.id).with_distance(Distance::from_meters(0))),
        Err(Skipped::NoVolume)
    );
    assert_eq!(
        skipped(
            SetRecord::new(run.id)
                .with_kind(SetKind::Warmup)
                .with_duration(minutes(10))
        ),
        Err(Skipped::Warmup)
    );
    // External load does not matter for cardio.
    let vest = SetRecord::new(run.id)
        .with_duration(minutes(30))
        .with_lift(Mass::from_kg(10.0).unwrap(), 1);
    approx(skipped(vest).unwrap().base.get(), 0.6);
}

#[test]
fn custom_cardio_without_activity_uses_its_targets() {
    let custom = cardio(None);
    let set = SetRecord::new(custom.id).with_duration(minutes(30));
    let load = load(&set, &custom).unwrap();
    assert!(load.is_estimate());
    assert_eq!(load.distribution, Distribution::Targets);
    assert_eq!(split(&load, &custom), vec![(Muscle::Quadriceps, 0.6)]);
    // No activity, no pace: a distance alone cannot be timed.
    let set = SetRecord::new(custom.id).with_distance(Distance::from_meters(5_000));
    assert_eq!(
        LoadModel::WeightedV2.set_load(&set, &custom, None),
        Err(Skipped::NoVolume)
    );
}

#[test]
fn swimming_splits_by_stroke() {
    let swim = swim();
    let set = SetRecord::new(swim.id)
        .with_duration(minutes(30))
        .with_stroke(Stroke::Breaststroke);
    let load = load(&set, &swim).unwrap();
    assert_eq!(
        load.distribution,
        Distribution::Stroke(Stroke::Breaststroke)
    );
    assert!(load.is_estimate());
    let credited = split(&load, &swim);
    let share = |muscle| {
        credited
            .iter()
            .find(|(entry, _)| *entry == muscle)
            .map_or(0.0, |(_, amount)| *amount)
    };
    approx(share(Muscle::Quadriceps), 0.6);
    approx(share(Muscle::Adductors), 0.45);
    approx(share(Muscle::Neck), 0.0);

    let crawl = SetRecord::new(swim.id)
        .with_duration(minutes(30))
        .with_stroke(Stroke::Freestyle);
    let crawl = split(
        &LoadModel::WeightedV2.set_load(&crawl, &swim, None).unwrap(),
        &swim,
    );
    assert_eq!(crawl[0].0, Muscle::Trapezius);
    assert!(crawl.contains(&(Muscle::UpperBack, 0.6)));

    let kick = SetRecord::new(swim.id)
        .with_duration(minutes(15))
        .with_effort(rpe(9.0))
        .with_stroke(Stroke::Kick);
    let kick = LoadModel::WeightedV2.set_load(&kick, &swim, None).unwrap();
    let kick = split(&kick, &swim);
    assert!(kick.contains(&(Muscle::Quadriceps, 1.0)));
    assert!(kick.iter().all(|(muscle, _)| *muscle != Muscle::Chest));

    let medley = SetRecord::new(swim.id)
        .with_duration(minutes(15))
        .with_effort(rpe(9.0))
        .with_stroke(Stroke::Medley);
    let medley = LoadModel::WeightedV2
        .set_load(&medley, &swim, None)
        .unwrap();
    assert!(split(&medley, &swim).contains(&(Muscle::UpperBack, 0.9375)));
}

#[test]
fn swimming_distance_and_stroke_can_be_assumed() {
    let swim = swim();
    let set = SetRecord::new(swim.id).with_distance(Distance::from_meters(1_000));
    let load = load(&set, &swim).unwrap();
    // 1 km at 2:30 / 100 m = 25 min; 25 × 0.3 / 15.
    approx(load.base.get(), 0.5);
    assert!(load.assumed.pace && load.assumed.stroke && load.assumed.effort);
    assert_eq!(load.distribution, Distribution::Stroke(Stroke::Freestyle));
    approx(
        cardio::SWIM_PACE.minutes_for(Distance::from_meters(100)),
        2.5,
    );
}

#[test]
fn version_one_still_skips_cardio_and_swimming() {
    let run = cardio(Some(CardioActivity::Running));
    let swim = swim();
    let jog = SetRecord::new(run.id).with_duration(minutes(30));
    let lap = SetRecord::new(swim.id).with_duration(minutes(30));
    assert_eq!(
        LoadModel::WeightedV1.set_load(&jog, &run, None),
        Err(Skipped::Cardio)
    );
    assert_eq!(
        LoadModel::WeightedV1.set_load(&lap, &swim, None),
        Err(Skipped::Swimming)
    );
    // Strength sets are the same in both versions.
    let bench = Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: vec![MuscleTarget::new(Muscle::Chest, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    };
    let set = SetRecord::new(bench.id)
        .with_lift(Mass::from_kg(80.0).unwrap(), 8)
        .with_effort(rpe(8.0));
    let v1 = LoadModel::WeightedV1.set_load(&set, &bench, None).unwrap();
    let v2 = LoadModel::WeightedV2.set_load(&set, &bench, None).unwrap();
    assert_eq!(v1.base, v2.base);
    assert!(!v2.is_estimate());
    assert_eq!(v2.model, LoadModel::WeightedV2);
}

#[test]
fn weekly_report_keeps_the_estimated_part_apart() {
    let run = cardio(Some(CardioActivity::Running));
    let swim = swim();
    let squat = Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: vec![MuscleTarget::new(Muscle::Quadriceps, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    };
    let catalog = vec![run.clone(), swim.clone(), squat.clone()];
    let sessions = vec![Session {
        id: Id::generate(),
        started_at: Timestamp::UNIX_EPOCH,
        day: date(2026, 11, 18),
        sets: vec![
            SetRecord::new(squat.id)
                .with_lift(Mass::from_kg(100.0).unwrap(), 5)
                .with_effort(rpe(8.0)),
            SetRecord::new(run.id).with_distance(Distance::from_meters(5_000)),
            SetRecord::new(swim.id).with_duration(minutes(30)),
            SetRecord::new(run.id),
        ],
    }];
    let week = DaySpan::iso_week(date(2026, 11, 18));
    let report = VolumeReport::compute(
        week,
        LoadModel::WeightedV2,
        &sessions,
        catalog.as_slice(),
        &NoReferences,
    );
    // Squat 1.0 + run 0.45 (quads 0.75 × 0.6) + freestyle 0.15 (0.25 × 0.6).
    approx(report.volume.get(Muscle::Quadriceps).total().get(), 1.6);
    approx(report.estimated.get(Muscle::Quadriceps).total().get(), 0.6);
    approx(report.volume.get(Muscle::Soleus).total().get(), 0.6);
    approx(report.estimated.get(Muscle::Soleus).total().get(), 0.6);
    assert_eq!(report.counted_sets, 3);
    assert_eq!(report.estimated_sets, 2);
    assert_eq!(report.pace_assumed_sets, 1);
    assert_eq!(report.stroke_assumed_sets, 1);
    assert_eq!(report.effort_assumed_sets, 2);
    assert_eq!(report.skipped[&SkipReason::Load(Skipped::NoVolume)], 1);
}
