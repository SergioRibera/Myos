//! Personal records and the body-weight projection.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]
#![expect(
    clippy::suboptimal_flops,
    reason = "tests: formulas as written in the docs"
)]

use std::time::Duration;

use jiff::civil::{Date, date};
use jiff::{Timestamp, ToSpan};
use myos_core::code::Code;
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::id::Id;
use myos_core::projection::{
    GoalOutlook, Intake, TrendModel, WeightOutlook, WeightSample, WeightTarget,
};
use myos_core::ranges::Confidence;
use myos_core::records::{RecordKind, RecordModel, RecordSet, current};
use myos_core::session::{Effort, Rir, SessionId, SetKind, SetRecord, Side};
use myos_core::units::{Distance, Mass};

#[test]
fn codes_are_pinned() {
    for (kind, code) in [
        (RecordKind::OneRepMax, 1),
        (RecordKind::HeaviestForReps, 2),
        (RecordKind::MostRepsAtLoad, 3),
        (RecordKind::SessionVolume, 4),
        (RecordKind::MostReps, 5),
        (RecordKind::LongestHold, 6),
        (RecordKind::LongestDistance, 7),
        (RecordKind::LongestDuration, 8),
        (RecordKind::FastestPace, 9),
    ] {
        assert_eq!(kind.code(), code);
        assert_eq!(RecordKind::from_code(code), Some(kind));
    }
    assert_eq!(RecordModel::V1.code(), 1);
    assert_eq!(TrendModel::EwmaV1.code(), 1);
    assert_eq!(TrendModel::EwmaV2.code(), 2);
    assert_eq!(TrendModel::default(), TrendModel::EwmaV2);
}

#[test]
fn a_full_window_uses_its_own_t_value() {
    // 40 daily weigh-ins: 38 degrees of freedom, t = 2.024 (v1 used 1.96).
    let from = date(2026, 1, 1);
    let data = samples(from, 40, 90.0, -0.07, &NOISE);
    let today = date(2026, 2, 9);
    let band = |model: TrendModel| {
        let WeightOutlook::Projected(projection) = model.outlook(&data, None, None, today) else {
            panic!("expected a projection");
        };
        assert_eq!(projection.points, 40);
        projection.rate_kg_per_week
    };
    let (v1, v2) = (band(TrendModel::EwmaV1), band(TrendModel::EwmaV2));
    assert!((v1.mid - v2.mid).abs() < 1e-12, "same line");
    let ratio = (v2.high - v2.mid) / (v1.high - v1.mid);
    assert!((ratio - 2.024 / 1.96).abs() < 1e-6, "{ratio}");
}

struct Log {
    sets: Vec<(Id<SetRecord>, SessionId, Date, SetRecord, Modality, i64)>,
}

impl Log {
    fn add(
        &mut self,
        session: SessionId,
        day: Date,
        record: SetRecord,
        modality: Modality,
    ) -> Id<SetRecord> {
        let id = Id::generate();
        let position = i64::try_from(self.sets.len()).unwrap();
        self.sets
            .push((id, session, day, record, modality, position));
        id
    }

    fn view(&self) -> Vec<RecordSet<'_>> {
        self.sets
            .iter()
            .map(
                |(set, session, day, record, modality, position)| RecordSet {
                    set: *set,
                    session: *session,
                    day: *day,
                    started_at: Timestamp::UNIX_EPOCH,
                    position: *position,
                    record,
                    modality: Some(*modality),
                },
            )
            .collect()
    }
}

fn lift(exercise: ExerciseId, kg: f64, reps: u16, rir: Option<u8>) -> SetRecord {
    let set = SetRecord::new(exercise).with_lift(Mass::from_kg(kg).unwrap(), reps);
    match rir {
        Some(rir) => set.with_effort(Effort::Rir(Rir::new(rir).unwrap())),
        None => set,
    }
}

#[test]
fn strength_records_improve_in_order() {
    let squat = Id::generate();
    let mut log = Log { sets: Vec::new() };
    let first = Id::generate();
    log.add(
        first,
        date(2026, 1, 5),
        lift(squat, 100.0, 5, Some(2)),
        Modality::Strength,
    );
    log.add(
        first,
        date(2026, 1, 5),
        lift(squat, 100.0, 5, Some(2)),
        Modality::Strength,
    );
    // A warm-up never counts.
    log.add(
        first,
        date(2026, 1, 5),
        lift(squat, 140.0, 5, None).with_kind(SetKind::Warmup),
        Modality::Strength,
    );
    let second = Id::generate();
    let best = log.add(
        second,
        date(2026, 1, 12),
        lift(squat, 110.0, 5, None),
        Modality::Strength,
    );
    log.add(
        second,
        date(2026, 1, 12),
        lift(squat, 100.0, 8, Some(0)),
        Modality::Strength,
    );

    let progress = RecordModel::V1.progress(&log.view());
    let records = current(&progress);
    let get = |kind, key| {
        records
            .iter()
            .find(|record| {
                record.key.kind == kind && record.key.key == key && record.key.side == Side::Both
            })
            .copied()
    };
    // 1RM: 100 × (1 + 7/30) = 123.33 first; then 110 × (1 + 5/30) = 128.33
    // (effort assumed) and 100 × (1 + 8/30) = 126.67.
    let one = get(RecordKind::OneRepMax, 0).unwrap();
    assert_eq!((one.value, one.set, one.estimated), (128_333, best, true));
    assert_eq!(get(RecordKind::HeaviestForReps, 5).unwrap().value, 110_000);
    assert_eq!(get(RecordKind::MostRepsAtLoad, 100_000).unwrap().value, 8);
    // Session volume: 1000 kg·reps, then 550 + 800 = 1350.
    assert_eq!(get(RecordKind::SessionVolume, 0).unwrap().value, 1_350_000);
    // Progress keeps each improvement: two 1RM records.
    assert_eq!(
        progress
            .iter()
            .filter(|record| record.key.kind == RecordKind::OneRepMax)
            .count(),
        2
    );
    // Ties are not records: the second identical set of day one added none.
    assert_eq!(
        progress
            .iter()
            .filter(|record| record.key.kind == RecordKind::HeaviestForReps && record.key.key == 5)
            .count(),
        2
    );
}

#[test]
fn cardio_and_bodyweight_records() {
    let run = Id::generate();
    let swim = Id::generate();
    let pull_up = Id::generate();
    let mut log = Log { sets: Vec::new() };
    let session = Id::generate();
    let day = date(2026, 2, 2);
    let run_set = |meters, seconds| {
        SetRecord::new(run)
            .with_distance(Distance::from_meters(meters))
            .with_duration(Duration::from_secs(seconds))
    };
    log.add(session, day, run_set(5_200, 1_560), Modality::Cardio);
    log.add(session, day, run_set(5_000, 1_400), Modality::Cardio);
    log.add(
        session,
        day,
        SetRecord::new(swim)
            .with_distance(Distance::from_meters(400))
            .with_duration(Duration::from_secs(480)),
        Modality::Swimming,
    );
    log.add(
        session,
        day,
        SetRecord::new(pull_up).with_reps(12),
        Modality::Calisthenics,
    );
    log.add(
        session,
        day,
        SetRecord::new(pull_up).with_duration(Duration::from_secs(45)),
        Modality::Calisthenics,
    );
    let records = current(&RecordModel::V1.progress(&log.view()));
    let get = |exercise, kind, key| {
        records
            .iter()
            .find(|record| {
                record.key.exercise == exercise && record.key.kind == kind && record.key.key == key
            })
            .map(|record| record.value)
    };
    // 1400 s over 5 km = 280 s/km.
    assert_eq!(get(run, RecordKind::FastestPace, 5_000), Some(280_000));
    assert_eq!(get(run, RecordKind::LongestDistance, 0), Some(5_200));
    assert_eq!(get(run, RecordKind::LongestDuration, 0), Some(1_560_000));
    // 480 s over 400 m = 120 s per 100 m.
    assert_eq!(get(swim, RecordKind::FastestPace, 400), Some(120_000));
    assert_eq!(get(pull_up, RecordKind::MostReps, 0), Some(12));
    assert_eq!(get(pull_up, RecordKind::LongestHold, 0), Some(45_000));
    assert_eq!(get(run, RecordKind::SessionVolume, 0), None);
}

fn samples(from: Date, days: i64, start_kg: f64, per_day: f64, noise: &[f64]) -> Vec<WeightSample> {
    (0..days)
        .map(|offset| {
            let jitter = noise[usize::try_from(offset).unwrap() % noise.len()];
            let kg = start_kg + per_day * f64::from(i32::try_from(offset).unwrap()) + jitter;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "test values"
            )]
            let grams = (kg * 1_000.0).round() as u32;
            WeightSample {
                day: from.checked_add(offset.days()).unwrap(),
                grams,
            }
        })
        .collect()
}

const NOISE: [f64; 5] = [0.3, -0.2, 0.1, -0.4, 0.2];

#[test]
fn projection_follows_the_rate_and_slows_down() {
    let from = date(2026, 1, 1);
    let data = samples(from, 35, 90.0, -0.07, &NOISE);
    let today = date(2026, 2, 5);
    let target = WeightTarget {
        kg: 85.0,
        by: Some(date(2026, 6, 1)),
    };
    let intake = Intake {
        kcal_per_day: 2_000.0,
        days: 20,
    };
    let WeightOutlook::Projected(projection) =
        TrendModel::EwmaV2.outlook(&data, Some(target), Some(intake), today)
    else {
        panic!("expected a projection");
    };
    assert_eq!(projection.points, 35);
    assert_eq!(projection.confidence, Confidence::High);
    let rate = projection.rate_kg_per_week;
    assert!((rate.mid + 0.49).abs() < 0.05, "{rate:?}");
    assert!(rate.low < rate.mid && rate.mid < rate.high);
    // 26 weeks ahead the exponential approach is below the straight line.
    let far = projection.horizon.last().unwrap();
    let straight = projection.level_kg.mid + rate.mid / 7.0 * 182.0;
    assert!(far.kg.mid > straight);
    assert!(far.kg.low < far.kg.mid && far.kg.mid < far.kg.high);
    let GoalOutlook::Eta {
        day,
        earliest,
        latest,
        on_time,
    } = projection.goal
    else {
        panic!("expected an eta: {:?}", projection.goal);
    };
    assert!(earliest <= day && latest.is_none_or(|latest| day <= latest));
    assert_eq!(on_time, Some(day <= date(2026, 6, 1)));
    // A deficit: negative imbalance, expenditure above intake.
    let energy = projection.energy;
    assert!(energy.imbalance_kcal_per_day.mid < 0.0);
    assert!(energy.expenditure_kcal_per_day.unwrap().mid > 2_000.0);
    // The trend is smooth: between the noisy samples.
    assert!(projection.trend_kg > 87.0 && projection.trend_kg < 89.0);
}

#[test]
fn projection_states_are_typed() {
    let model = TrendModel::EwmaV2;
    let from = date(2026, 1, 1);
    let today = date(2026, 2, 5);
    assert_eq!(model.outlook(&[], None, None, today), WeightOutlook::NoData);
    let few = samples(date(2026, 1, 30), 5, 80.0, 0.0, &NOISE);
    assert!(matches!(
        model.outlook(&few, None, None, today),
        WeightOutlook::TooFewPoints {
            have: 5,
            need: 8,
            ..
        }
    ));
    let old = samples(from, 20, 80.0, 0.0, &NOISE);
    assert!(matches!(
        model.outlook(&old, None, None, date(2026, 3, 1)),
        WeightOutlook::Stale { .. }
    ));
    let losing = samples(from, 35, 90.0, -0.07, &NOISE);
    let project = |target: f64| match model.outlook(
        &losing,
        Some(WeightTarget {
            kg: target,
            by: None,
        }),
        None,
        today,
    ) {
        WeightOutlook::Projected(projection) => projection.goal,
        other => panic!("{other:?}"),
    };
    assert_eq!(project(95.0), GoalOutlook::WrongDirection);
    assert_eq!(project(40.0), GoalOutlook::OutOfReach);
    let level = match model.outlook(&losing, None, None, today) {
        WeightOutlook::Projected(projection) => projection.level_kg.mid,
        other => panic!("{other:?}"),
    };
    assert_eq!(project(level - 0.1), GoalOutlook::Reached);
    let flat = samples(from, 35, 80.0, 0.0, &NOISE);
    let WeightOutlook::Projected(projection) = model.outlook(
        &flat,
        Some(WeightTarget { kg: 75.0, by: None }),
        None,
        today,
    ) else {
        panic!("expected a projection");
    };
    assert_eq!(projection.goal, GoalOutlook::Stalled);
}
