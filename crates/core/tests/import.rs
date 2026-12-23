//! CSV import parsing and activity overlap.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::code::Code;
use myos_core::import::{
    ActivitySource, Column, ColumnMap, ImportError, ImportSource, ImportUnits, RowProblem,
    detect_source, overlaps, parse, parse_date_time, rows,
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

#[test]
fn hostile_values_are_skipped_not_panics() {
    let text = "Date,Exercise Name,Weight,Reps,Seconds,Duration
2026-05-11,Plank,,,1e300,
2026-05-11,Plank,,,30,99999999999999999999:00:00
2026-05-11,Plank,,,30,9999999999999999h 9999999999999999h
2026-05-11,Bench,1e300,5,,
";
    let preview = parse(text, None, ImportUnits::default()).unwrap();
    assert_eq!(
        preview.skipped,
        [(2, RowProblem::Value), (5, RowProblem::Value)]
    );
    // An overflowing duration leaves the end unknown.
    assert_eq!(preview.workouts[0].end, None);
    assert_eq!(preview.workouts[0].sets.len(), 2);
}

#[test]
fn files_past_the_limits_are_refused() {
    use myos_core::import::{MAX_COLUMNS, MAX_FIELD_CHARS};
    let wide = format!("Date,Exercise Name{}\n", ",x".repeat(MAX_COLUMNS));
    assert_eq!(rows(&wide), Err(ImportError::TooWide));
    let long = format!(
        "Date,Exercise Name\n2026-05-11,\"{}\"\n",
        "a".repeat(MAX_FIELD_CHARS + 1)
    );
    assert_eq!(rows(&long), Err(ImportError::TooWide));
    let big = "a".repeat(myos_core::import::MAX_BYTES + 1);
    assert_eq!(rows(&big), Err(ImportError::TooLarge));
}

#[test]
fn rows_with_only_zeros_are_empty() {
    let text = "Date,Exercise Name,Weight,Reps,Distance,Seconds
2026-05-11,Bench,0,0,0,0
2026-05-11,Push-up,0,12,,
";
    let preview = parse(text, None, ImportUnits::default()).unwrap();
    assert_eq!(preview.skipped, [(2, RowProblem::Empty)]);
    let sets = &preview.workouts[0].sets;
    assert_eq!(sets.len(), 1);
    assert_eq!(
        (sets[0].load, sets[0].reps, sets[0].line),
        (None, Some(12), 3)
    );
}

#[test]
fn strong_set_order_letters_name_the_set_kind() {
    let text = "Date,Workout Name,Exercise Name,Set Order,Weight,Reps
2026-05-11 18:30:00,Upper,Bench,W,40,10
2026-05-11 18:30:00,Upper,Bench,1,80,8
2026-05-11 18:30:00,Upper,Bench,D,60,10
2026-05-11 18:30:00,Upper,Bench,F,60,6
2026-05-11 18:30:00,Upper,Bench,Rest Timer,,
";
    let preview = parse(text, None, ImportUnits::default()).unwrap();
    let kinds: Vec<SetKind> = preview.workouts[0]
        .sets
        .iter()
        .map(|set| set.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            SetKind::Warmup,
            SetKind::Working,
            SetKind::Drop,
            SetKind::Failure
        ]
    );
    assert_eq!(preview.skipped, [(6, RowProblem::NotASet)]);
}

#[test]
fn skipped_rows_keep_their_line_in_the_file() {
    let text = "Date,Exercise Name,Weight,Reps,Notes
2026-05-11,Bench,80,8,\"first line
second line\"

bad date,Bench,80,8,
";
    let preview = parse(text, None, ImportUnits::default()).unwrap();
    assert_eq!(preview.skipped, [(5, RowProblem::Date)]);
    assert_eq!(preview.workouts[0].sets[0].line, 2);
}

#[test]
fn many_workouts_group_in_linear_time() {
    use std::fmt::Write as _;
    let mut text = String::from("Date,Exercise Name,Weight,Reps\n");
    let start = date(2000, 1, 1).at(0, 0, 0, 0);
    for minute in 0..50_000_i64 {
        let at = start
            .checked_add(jiff::SignedDuration::from_mins(minute))
            .unwrap();
        writeln!(text, "{at},Bench,80,8").unwrap();
        writeln!(text, "{at},Squat,100,5").unwrap();
    }
    let began = std::time::Instant::now();
    let preview = parse(&text, None, ImportUnits::default()).unwrap();
    assert_eq!(preview.workouts.len(), 50_000);
    assert!(
        preview
            .workouts
            .iter()
            .all(|workout| workout.sets.len() == 2)
    );
    assert!(
        began.elapsed() < Duration::from_secs(20),
        "grouping is quadratic"
    );
}

#[test]
fn the_app_that_wrote_a_file_is_told_by_its_header() {
    assert_eq!(detect_source(STRONG), ImportSource::Strong);
    let hevy = "\u{feff}title,start_time,end_time,description,exercise_title,superset_id,\
                exercise_notes,set_index,set_type,weight_kg,reps,distance_km,duration_seconds,rpe\n";
    assert_eq!(detect_source(hevy), ImportSource::Hevy);
    assert_eq!(
        detect_source("Fecha,Ejercicio,Peso,Repeticiones\n"),
        ImportSource::Generic
    );
    assert_eq!(detect_source(""), ImportSource::Generic);
}
