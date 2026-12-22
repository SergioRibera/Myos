//! CSV import parsing and activity overlap.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::code::Code;
use myos_core::import::{
    ActivitySource, Column, ColumnMap, ImportError, ImportSource, ImportUnits, RowProblem,
    overlaps, parse, parse_date_time, rows,
};
use myos_core::profile::{DistanceUnit, MassUnit};
use myos_core::session::{Effort, Rpe, SetKind};
use myos_core::units::Mass;

#[test]
fn codes_are_pinned() {
    assert_eq!(
        [
            ImportSource::Strong,
            ImportSource::Hevy,
            ImportSource::Generic
        ]
        .map(Code::code),
        [1, 2, 3]
    );
    assert_eq!(
        [
            ActivitySource::Garmin,
            ActivitySource::Strava,
            ActivitySource::HealthKit,
            ActivitySource::HealthConnect
        ]
        .map(Code::code),
        [1, 2, 3, 4]
    );
}

const STRONG: &str = "Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE
2026-05-11 18:30:00,Upper A,1h 2m,Bench Press (Barbell),1,185,8,,,\"Paused, first rep\",Felt strong,8
2026-05-11 18:30:00,Upper A,1h 2m,Bench Press (Barbell),2,185,7,,,,Felt strong,
2026-05-11 18:30:00,Upper A,1h 2m,Running,1,,,3.1,1500,,Felt strong,
2026-05-12 07:00:00,Legs,45m,Squat (Barbell),1,abc,5,,,,,
2026-05-12 07:00:00,Legs,45m,Squat (Barbell),2,225,5,,,,,
not a date,Legs,45m,Squat (Barbell),3,225,5,,,,,
";

#[test]
fn strong_exports_read_by_their_headers() {
    let units = ImportUnits {
        mass: MassUnit::Pound,
        distance: DistanceUnit::Mile,
    };
    let preview = parse(STRONG, None, units).unwrap();
    assert_eq!(preview.workouts.len(), 2);
    let upper = &preview.workouts[0];
    assert_eq!(upper.start, date(2026, 5, 11).at(18, 30, 0, 0));
    assert_eq!(upper.end, Some(date(2026, 5, 11).at(19, 32, 0, 0)));
    assert_eq!(upper.name.as_deref(), Some("Upper A"));
    assert_eq!(upper.sets.len(), 3);
    let bench = &upper.sets[0];
    assert_eq!(bench.load, Mass::from_kg(185.0 * 0.453_592_37));
    assert_eq!((bench.reps, bench.kind), (Some(8), SetKind::Working));
    assert_eq!(bench.effort, Rpe::new(8.0).map(Effort::Rpe));
    let run = &upper.sets[2];
    assert_eq!(
        run.distance.map(myos_core::units::Distance::meters),
        Some(4_989)
    );
    assert_eq!(run.duration, Some(Duration::from_secs(1_500)));
    assert_eq!(
        preview.exercises.iter().cloned().collect::<Vec<_>>(),
        ["Bench Press (Barbell)", "Running", "Squat (Barbell)"]
    );
    assert_eq!(
        preview.skipped,
        [(5, RowProblem::Value), (7, RowProblem::Date)]
    );
}

#[test]
fn hevy_style_headers_and_hand_mapping() {
    let text = "title;start_time;end_time;exercise_title;set_index;set_type;weight_kg;reps;distance_km;duration_seconds;rpe
Push;2026-06-01T10:00:00+02:00;2026-06-01T11:00:00+02:00;Bench Press;0;warmup;40;10;;;
Push;2026-06-01T10:00:00+02:00;2026-06-01T11:00:00+02:00;Bench Press;1;normal;82,5;5;;;9
";
    let preview = parse(text, None, ImportUnits::default()).unwrap();
    let workout = &preview.workouts[0];
    assert_eq!(workout.start, date(2026, 6, 1).at(10, 0, 0, 0));
    assert_eq!(workout.sets[0].kind, SetKind::Warmup);
    assert_eq!(workout.sets[1].load, Mass::from_kg(82.5));
    // Unrecognized headers: map them by hand.
    let text = "cuando,que,kilos,veces\n2026-06-02,Remo,50,12\n";
    assert_eq!(
        parse(text, None, ImportUnits::default()),
        Err(ImportError::MissingColumn(Column::Start))
    );
    let map = ColumnMap(vec![
        Column::Start,
        Column::Exercise,
        Column::Weight(Some(MassUnit::Kilogram)),
        Column::Reps,
    ]);
    let preview = parse(text, Some(&map), ImportUnits::default()).unwrap();
    assert_eq!(preview.workouts[0].sets[0].reps, Some(12));
}

#[test]
fn dates_and_quotes() {
    assert_eq!(
        parse_date_time("11 May 2026, 18:30"),
        Some(date(2026, 5, 11).at(18, 30, 0, 0))
    );
    assert_eq!(
        parse_date_time("2026-05-11T06:05:09-03:00"),
        Some(date(2026, 5, 11).at(6, 5, 9, 0))
    );
    assert_eq!(parse_date_time("2026-13-01"), None);
    assert_eq!(
        rows("a,\"b\nc\"\n"),
        Ok(vec![vec!["a".to_owned(), "b\nc".to_owned()]])
    );
    assert_eq!(rows("a,\"b"), Err(ImportError::Quote));
    assert_eq!(rows(""), Err(ImportError::Empty));
}

#[test]
fn activities_overlap_by_half_of_the_shorter_one() {
    let at = |minutes: i64| Timestamp::from_second(1_800_000_000 + minutes * 60).unwrap();
    assert!(overlaps((at(0), at(60)), (at(5), at(62))));
    assert!(overlaps((at(0), at(60)), (at(20), at(40))));
    assert!(!overlaps((at(0), at(60)), (at(50), at(120))));
    assert!(!overlaps((at(0), at(0)), (at(0), at(10))));
}
