//! Reviewed CSV imports and wearable activities.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::HashMap;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::id::Id;
use myos_core::import::{ActivitySource, ImportSource, ImportUnits, parse};
use myos_core::session::SetRecord;
use myos_core::units::Distance;
use myos_core::volume::DaySpan;
use myos_store::{ActivityOutcome, DatabaseKey, Error, ExternalActivity, Store};

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

const FILE: &str = "Date,Workout Name,Exercise Name,Set Order,Weight,Reps
2026-05-11 18:30,Upper,Bench,1,80,8
2026-05-11 18:30,Upper,Bench,2,80,7
2026-05-11 18:30,Upper,Curl,1,12,10
2026-05-13 18:30,Upper,Bench,1,82.5,6
";

#[test]
fn imports_write_matched_sets_once_and_can_be_reverted() {
    let mut store = store();
    let preview = parse(FILE, None, ImportUnits::default()).unwrap();
    let candidates = store
        .exercise_candidates_for(&preview.exercises, "es", 5)
        .unwrap();
    assert!(
        candidates.values().all(Vec::is_empty),
        "no catalog attached"
    );
    let bench = Id::generate();
    let matches: HashMap<String, _> = [("Bench".to_owned(), bench)].into();
    let report = store
        .import_workouts(
            &preview,
            &matches,
            ImportSource::Strong,
            FILE.as_bytes(),
            -180,
        )
        .unwrap();
    assert_eq!(
        (
            report.sessions,
            report.sets,
            report.duplicates,
            report.unmatched_sets
        ),
        (2, 3, 0, 1)
    );
    let week = DaySpan::iso_week(date(2026, 5, 11));
    let sessions = store.sessions_in(week).unwrap().sessions;
    assert_eq!(sessions.len(), 2);
    // 18:30 at UTC−3 is 21:30 UTC.
    assert_eq!(
        sessions[0].started_at,
        "2026-05-11T21:30:00Z".parse::<Timestamp>().unwrap()
    );
    assert!(matches!(
        store.import_workouts(
            &preview,
            &matches,
            ImportSource::Strong,
            FILE.as_bytes(),
            -180
        ),
        Err(Error::AlreadyImported)
    ));
    assert_eq!(store.revert_import(report.batch).unwrap(), 2);
    assert_eq!(store.sessions_in(week).unwrap().sessions, []);
    // Reverted: the same file may come in again.
    let again = store
        .import_workouts(
            &preview,
            &matches,
            ImportSource::Strong,
            FILE.as_bytes(),
            -180,
        )
        .unwrap();
    assert_eq!(again.sessions, 2);
}

fn run(source: ActivitySource, id: &str, start_min: i64, end_min: i64) -> ExternalActivity {
    let at = |minutes: i64| Timestamp::from_second(1_800_000_000 + minutes * 60).unwrap();
    ExternalActivity {
        source,
        external_id: id.to_owned(),
        started_at: at(start_min),
        ended_at: at(end_min),
        day: date(2027, 1, 15),
        tz_offset_min: 0,
        sets: vec![
            SetRecord::new(Id::generate())
                .with_distance(Distance::from_meters(10_000))
                .with_duration(Duration::from_secs(3_000)),
        ],
    }
}

#[test]
fn wearable_activities_are_not_duplicated() {
    let mut store = store();
    let ActivityOutcome::Created(session) = store
        .record_external_activity(&run(ActivitySource::Garmin, "g-1", 0, 50))
        .unwrap()
    else {
        panic!("expected a new session");
    };
    assert_eq!(
        store
            .record_external_activity(&run(ActivitySource::Garmin, "g-1", 0, 50))
            .unwrap(),
        ActivityOutcome::AlreadyRecorded(session)
    );
    // The same run from Strava, a minute off: linked, not duplicated.
    assert_eq!(
        store
            .record_external_activity(&run(ActivitySource::Strava, "s-9", 1, 51))
            .unwrap(),
        ActivityOutcome::SameAs(session)
    );
    // Another run later that day is new.
    assert!(matches!(
        store
            .record_external_activity(&run(ActivitySource::Strava, "s-10", 300, 340))
            .unwrap(),
        ActivityOutcome::Created(_)
    ));
    let day = DaySpan::new(date(2027, 1, 15), date(2027, 1, 15)).unwrap();
    assert_eq!(store.sessions_in(day).unwrap().sessions.len(), 2);
}

#[test]
fn a_set_a_session_cannot_hold_is_left_out_with_its_line() {
    let mut store = store();
    let file = "Date,Workout Name,Exercise Name,Set Order,Weight,Reps
2026-05-11 18:30,Upper,Bench,1,80,8
2026-05-11 18:30,Upper,Bench,2,80,20000
2026-05-11 18:30,Upper,Bench,3,80,6
";
    let preview = parse(file, None, ImportUnits::default()).unwrap();
    let matches: HashMap<String, _> = [("Bench".to_owned(), Id::generate())].into();
    let report = store
        .import_workouts(&preview, &matches, ImportSource::Strong, file.as_bytes(), 0)
        .unwrap();
    assert_eq!((report.sessions, report.sets), (1, 2));
    assert_eq!(report.invalid_lines, [3]);
}
