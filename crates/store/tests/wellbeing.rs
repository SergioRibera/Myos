//! Check-ins, cycle tracking, body goals, records, the weight projection,
//! per-category export and deletion, and versioned rebuilds of the cache.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::HashMap;
use std::time::Duration;

use jiff::civil::{Date, date};
use jiff::{Timestamp, ToSpan};
use myos_core::body::{
    BodyGoal, BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource,
};
use myos_core::cycle::{
    CycleContext, CycleDayLog, CycleSettings, DayState, Flow, NoForecast, Outlook, Period, Symptom,
    Toggle,
};
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, ExerciseId, Modality};
use myos_core::id::Id;
use myos_core::movement::MovementSet;
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::profile::{Profile, Sex};
use myos_core::projection::{GoalOutlook, WeightOutlook};
use myos_core::records::RecordKind;
use myos_core::session::{Effort, Rir, SessionOrigin, SetRecord};
use myos_core::units::Mass;
use myos_core::volume::DaySpan;
use myos_core::wellbeing::{Capacity, DailyCheckIn, Score};
use myos_store::{Category, CycleUnavailable, DatabaseKey, Error, SessionDraft, Store};

const TODAY: Date = date(2026, 12, 1);

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

fn with_sex(sex: Sex) -> Store {
    let mut store = store();
    store
        .set_profile(
            &Profile {
                sex: Some(sex),
                birth_year: Some(1995),
                ..Profile::default()
            },
            TODAY,
        )
        .unwrap();
    store
}

fn tracking(store: &mut Store, adjust: bool) {
    store
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            adjust_training: Some(if adjust { Toggle::On } else { Toggle::Off }),
            ..CycleSettings::default()
        })
        .unwrap();
}

fn day(offset: i64) -> Date {
    TODAY.checked_add(offset.days()).unwrap()
}

#[test]
fn check_ins_round_trip_per_day() {
    let mut store = store();
    let mut check = DailyCheckIn::new(TODAY);
    check.energy = Some(Score::new(3).unwrap());
    check.sleep = Some(Duration::from_secs(7 * 3600 + 30 * 60));
    check.note = Some("ok".to_owned());
    store.set_check_in(&check).unwrap();
    assert_eq!(store.check_in(TODAY).unwrap(), Some(check.clone()));
    // Same day again replaces it.
    check.energy = Some(Score::new(5).unwrap());
    store.set_check_in(&check).unwrap();
    let week = DaySpan::iso_week(TODAY);
    assert_eq!(store.check_ins(week).unwrap().rows, vec![check]);
    store.delete_check_in(TODAY).unwrap();
    assert_eq!(store.check_in(TODAY).unwrap(), None);
    assert!(matches!(
        store.delete_check_in(TODAY),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn cycle_writes_need_a_female_profile_with_tracking_on() {
    let mut male = with_sex(Sex::Male);
    let settings = CycleSettings {
        tracking: Some(Toggle::On),
        ..CycleSettings::default()
    };
    assert!(matches!(
        male.set_cycle_settings(&settings),
        Err(Error::CycleUnavailable(CycleUnavailable::NotFemale))
    ));
    assert!(matches!(
        male.record_period(&Period::starting(TODAY)),
        Err(Error::CycleUnavailable(CycleUnavailable::NotFemale))
    ));
    let mut other = store();
    assert_eq!(
        other.cycle_unavailable().unwrap(),
        Some(CycleUnavailable::NotFemale)
    );
    assert!(other.set_cycle_settings(&settings).is_err());

    let mut female = with_sex(Sex::Female);
    assert!(matches!(
        female.record_period(&Period::starting(TODAY)),
        Err(Error::CycleUnavailable(CycleUnavailable::TrackingOff))
    ));
    tracking(&mut female, false);
    female.record_period(&Period::starting(TODAY)).unwrap();
    assert_eq!(female.periods().unwrap().rows.len(), 1);
    // Off again: writes refused, data kept and readable.
    female
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::Off),
            ..CycleSettings::default()
        })
        .unwrap();
    assert!(female.set_cycle_day(&CycleDayLog::new(TODAY)).is_err());
    assert_eq!(female.periods().unwrap().rows.len(), 1);
    assert_eq!(
        female.cycle_outlook(TODAY).unwrap(),
        Outlook::None(NoForecast::NotTracking)
    );
}

fn log_cycles(store: &mut Store) -> Date {
    // Five periods 28 days apart, the last one 10 days ago.
    let last = day(-10);
    for back in (0..5).rev() {
        let start = last.checked_sub((28 * back).days()).unwrap();
        store
            .record_period(&Period {
                end: Some(start.checked_add(4.days()).unwrap()),
                ..Period::starting(start)
            })
            .unwrap();
    }
    last
}

#[test]
fn forecast_status_and_publishing() {
    let mut store = with_sex(Sex::Female);
    tracking(&mut store, true);
    store
        .set_cycle_context(&CycleContext {
            from: date(2025, 1, 1),
            contraception: Some(myos_core::cycle::Contraception::NonHormonal),
            regularity: Some(myos_core::cycle::Regularity::Regular),
            life_stage: None,
        })
        .unwrap();
    let last = log_cycles(&mut store);
    let Outlook::Forecast(forecast) = store.cycle_outlook(TODAY).unwrap() else {
        panic!("expected a forecast");
    };
    assert_eq!((forecast.cycles, forecast.median_days), (4, 28));
    assert_eq!(forecast.next_from, last.checked_add(26.days()).unwrap());
    let place = store.day_in_cycle(TODAY, TODAY).unwrap();
    assert_eq!((place.state, place.cycle_day), (DayState::Usual, Some(11)));

    // Symptoms on the first day of the expected window.
    let mut log = CycleDayLog::new(forecast.next_from);
    log.pain = Some(Score::new(4).unwrap());
    log.symptoms = vec![Symptom::Cramps, Symptom::Fatigue];
    log.unknown_symptoms = vec![900];
    store.set_cycle_day(&log).unwrap();
    let span = DaySpan::new(forecast.next_from, forecast.next_from).unwrap();
    assert_eq!(store.cycle_days(span).unwrap().rows, vec![log]);

    let written = store.publish_cycle_status(TODAY, 20).unwrap();
    assert_eq!(written, 21);
    assert_eq!(
        store.publish_cycle_status(TODAY, 20).unwrap(),
        0,
        "unchanged"
    );
    let statuses = store
        .published_cycle_status(DaySpan::new(TODAY, day(20)).unwrap())
        .unwrap();
    let expected = statuses
        .iter()
        .find(|status| status.day == forecast.next_from)
        .unwrap();
    assert_eq!(
        (expected.state, expected.capacity),
        (DayState::PeriodExpected, Capacity::Low)
    );
    // Availability carries the symptoms (adjust training is on).
    let availability = store.availability(span).unwrap();
    assert_eq!(availability[0].capacity, Capacity::Low);
    assert_eq!(store.withdraw_cycle_status().unwrap(), 21);
    assert_eq!(
        store
            .published_cycle_status(DaySpan::new(TODAY, day(20)).unwrap())
            .unwrap(),
        []
    );
}

#[test]
fn deleting_cycle_data_keeps_check_ins() {
    let mut store = with_sex(Sex::Female);
    tracking(&mut store, true);
    log_cycles(&mut store);
    let mut log = CycleDayLog::new(TODAY);
    log.flow = Some(Flow::Light);
    store.set_cycle_day(&log).unwrap();
    let mut check = DailyCheckIn::new(TODAY);
    check.stress = Some(Score::new(4).unwrap());
    store.set_check_in(&check).unwrap();
    store.refresh_derived(&HashMap::new(), 1).unwrap();
    assert_eq!(
        store
            .cached_cycle_days(DaySpan::iso_week(TODAY))
            .unwrap()
            .len(),
        7
    );

    let removed = store.delete_cycle_data().unwrap();
    assert_eq!(removed, 5 + 1 + 1, "periods, day log, settings");
    assert_eq!(store.periods().unwrap().rows, []);
    assert_eq!(store.cycle_settings().unwrap(), CycleSettings::default());
    assert_eq!(
        store.cached_cycle_days(DaySpan::iso_week(TODAY)).unwrap(),
        []
    );
    assert_eq!(store.check_in(TODAY).unwrap(), Some(check));
    // Deletes travel like any write.
    assert!(
        store
            .pending_outbox(100)
            .unwrap()
            .iter()
            .any(|entry| entry.op == Some(myos_store::Op::Delete))
    );
}

#[test]
fn categories_export_and_delete_on_their_own() {
    let mut store = with_sex(Sex::Female);
    let mut check = DailyCheckIn::new(TODAY);
    check.note = Some("tired, \"long\" day".to_owned());
    store.set_check_in(&check).unwrap();
    store
        .set_body_goal(&BodyGoal {
            from: TODAY,
            kind: MeasurementKind::Weight,
            target: 60_000,
            by: None,
        })
        .unwrap();
    let export = store.export_category(Category::Wellbeing).unwrap();
    assert_eq!(export.tables.len(), 2, "daily_checkin and attachment");
    let table = &export.tables[0];
    assert_eq!((table.name, table.rows), ("daily_checkin", 1));
    assert!(
        table.csv.starts_with(
            "id,day,energy,mood,stress,soreness,sleep_quality,sleep_min,source,note\r\n"
        )
    );
    assert!(table.csv.contains("\"tired, \"\"long\"\" day\""));
    let body = store.export_category(Category::Body).unwrap();
    let names: Vec<_> = body.tables.iter().map(|table| table.name).collect();
    assert_eq!(
        names,
        ["profile", "body_measurement", "body_goal", "attachment"]
    );
    // Cycle tables are in no other category.
    for category in [Category::Training, Category::Body, Category::Diet] {
        let export = store.export_category(category).unwrap();
        assert!(
            export
                .tables
                .iter()
                .all(|table| !table.name.starts_with("cycle"))
        );
    }

    assert_eq!(store.delete_category(Category::Wellbeing).unwrap(), 1);
    assert_eq!(store.check_in(TODAY).unwrap(), None);
    assert!(
        store
            .body_goal_on(MeasurementKind::Weight, TODAY)
            .unwrap()
            .is_some()
    );
}

fn weigh(store: &mut Store, on: Date, kg: f64) {
    store
        .record_measurement(
            &BodyMeasurement {
                kind: MeasurementKind::Weight,
                side: None,
                method: MeasurementMethod::Scale,
                #[expect(clippy::cast_possible_truncation, reason = "test values")]
                value: (kg * 1_000.0).round() as i64,
                measured_at: Timestamp::from_second(1_790_000_000).unwrap(),
                day: on,
                source: MeasurementSource::Manual,
                note: None,
            },
            0,
        )
        .unwrap();
}

#[test]
fn weight_outlook_reads_weigh_ins_and_the_goal() {
    let mut store = store();
    assert_eq!(store.weight_outlook(TODAY).unwrap(), WeightOutlook::NoData);
    for offset in 0..30 {
        let jitter = [0.2, -0.1, 0.0, 0.1, -0.2][usize::try_from(offset).unwrap() % 5];
        #[expect(clippy::cast_precision_loss, reason = "test values")]
        let kg = 0.05_f64.mul_add(-(offset as f64), 80.0) + jitter;
        weigh(&mut store, day(offset - 29), kg);
    }
    store
        .set_body_goal(&BodyGoal {
            from: day(-40),
            kind: MeasurementKind::Weight,
            target: 76_000,
            by: Some(day(120)),
        })
        .unwrap();
    let WeightOutlook::Projected(projection) = store.weight_outlook(TODAY).unwrap() else {
        panic!("expected a projection");
    };
    assert!(projection.rate_kg_per_week.mid < -0.25);
    assert!(matches!(projection.goal, GoalOutlook::Eta { .. }));
    assert_eq!(projection.energy.intake, None, "no detailed meals");
    store.refresh_derived(&HashMap::new(), 1).unwrap();
    let trend = store
        .weight_trend(DaySpan::new(day(-29), TODAY).unwrap())
        .unwrap();
    assert_eq!(trend.len(), 30);
}

fn bench() -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: vec![MuscleTarget::new(Muscle::Chest, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

fn lift(store: &mut Store, on: Date, exercise: ExerciseId, kg: f64, reps: u16) {
    let session = store
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_790_000_000).unwrap(),
            day: on,
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap();
    store
        .log_set(
            session,
            &SetRecord::new(exercise)
                .with_lift(Mass::from_kg(kg).unwrap(), reps)
                .with_effort(Effort::Rir(Rir::new(1).unwrap())),
        )
        .unwrap();
}

#[test]
fn records_are_cached_and_follow_the_history() {
    let mut store = store();
    let bench = bench();
    let catalog: HashMap<ExerciseId, Exercise> = [(bench.id, bench.clone())].into();
    lift(&mut store, day(-14), bench.id, 80.0, 5);
    lift(&mut store, day(-7), bench.id, 85.0, 5);
    store.refresh_derived(&catalog, 1).unwrap();
    let records = store.personal_records(bench.id).unwrap();
    let one_rm = records
        .iter()
        .find(|record| record.key.kind == RecordKind::OneRepMax)
        .unwrap();
    // 85 × (1 + 6/30) = 102 kg.
    assert_eq!(one_rm.value, 102_000);
    assert_eq!(one_rm.day, day(-7));
    let progress = store.record_progress(bench.id).unwrap();
    assert_eq!(
        progress
            .iter()
            .filter(|record| record.key.kind == RecordKind::OneRepMax)
            .count(),
        2
    );
    let session_records = store.records_of_session(one_rm.session).unwrap();
    assert!(
        session_records
            .iter()
            .any(|record| record.key.kind == RecordKind::OneRepMax)
    );

    // Nothing changed: nothing recomputed.
    assert!(!store.refresh_derived(&catalog, 1).unwrap().full);
    // Deleting the best set moves the record back.
    let sets = store.sets_of(one_rm.session).unwrap();
    store.delete_set(sets.sets[0].id).unwrap();
    store.refresh_derived(&catalog, 1).unwrap();
    let records = store.personal_records(bench.id).unwrap();
    let one_rm = records
        .iter()
        .find(|record| record.key.kind == RecordKind::OneRepMax)
        .unwrap();
    assert_eq!((one_rm.value, one_rm.day), (96_000, day(-14)));
}

#[test]
fn check_ins_soften_the_weekly_analysis() {
    use myos_core::analysis::{InputKey, Rule, Subject};
    use myos_core::profile::{Goal, GoalPeriod, Level};
    let mut store = store();
    let bench = bench();
    let catalog: HashMap<ExerciseId, Exercise> = [(bench.id, bench.clone())].into();
    store
        .set_goal(GoalPeriod {
            from: date(2026, 1, 1),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
        })
        .unwrap();
    // Monday 2026-11-23 is the evaluated week; light history before.
    let monday = date(2026, 11, 23);
    for weeks in 1..=4 {
        lift(
            &mut store,
            monday.checked_sub((7 * weeks).days()).unwrap(),
            bench.id,
            60.0,
            8,
        );
    }
    lift(&mut store, monday, bench.id, 60.0, 8);
    store.refresh_derived(&catalog, 1).unwrap();
    let chest = |store: &Store| {
        store
            .analyze_week(monday, TODAY, &catalog)
            .unwrap()
            .findings
            .into_iter()
            .find(|finding| {
                finding.rule == Rule::VolumeBelowMin
                    && finding.subject == Subject::Muscle(Muscle::Chest)
            })
    };
    let plain = chest(&store).unwrap();
    assert_eq!(plain.input(InputKey::LowCapacityDays), None);
    for offset in 0..2 {
        let mut check = DailyCheckIn::new(monday.checked_add(offset.days()).unwrap());
        check.energy = Some(Score::MIN);
        store.set_check_in(&check).unwrap();
    }
    let soft = chest(&store).unwrap();
    assert_eq!(soft.input(InputKey::LowCapacityDays), Some(2));
    assert!(soft.confidence < plain.confidence);
    for offset in 2..4 {
        let mut check = DailyCheckIn::new(monday.checked_add(offset.days()).unwrap());
        check.soreness = Some(Score::MAX);
        store.set_check_in(&check).unwrap();
    }
    assert!(
        chest(&store).is_none(),
        "a mostly low-capacity week is no deficit"
    );
    store.refresh_derived(&catalog, 1).unwrap();
    assert_eq!(
        store
            .cached_availability(DaySpan::iso_week(monday))
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn cycle_capacity_stays_on_the_device() {
    use myos_core::analysis::{InputKey, Rule, Subject};
    use myos_core::code::Code as _;
    use myos_core::profile::{Goal, GoalPeriod, Level};
    let mut store = with_sex(Sex::Female);
    tracking(&mut store, true);
    let bench = bench();
    let catalog: HashMap<ExerciseId, Exercise> = [(bench.id, bench.clone())].into();
    store
        .set_goal(GoalPeriod {
            from: date(2026, 1, 1),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
        })
        .unwrap();
    let monday = date(2026, 11, 23);
    for weeks in 0..=4 {
        lift(
            &mut store,
            monday.checked_sub((7 * weeks).days()).unwrap(),
            bench.id,
            60.0,
            8,
        );
    }
    store.refresh_derived(&catalog, 1).unwrap();
    // Four days of strong symptoms: on this device, a week at low capacity.
    for offset in 0..4 {
        let mut log = CycleDayLog::new(monday.checked_add(offset.days()).unwrap());
        log.pain = Some(Score::new(4).unwrap());
        log.symptoms = vec![Symptom::Cramps, Symptom::Fatigue];
        store.set_cycle_day(&log).unwrap();
    }
    let is_chest_deficit = |finding: &myos_core::analysis::Finding| {
        finding.rule == Rule::VolumeBelowMin && finding.subject == Subject::Muscle(Muscle::Chest)
    };
    let analysis = store.analyze_week(monday, TODAY, &catalog).unwrap();
    let stored = analysis
        .findings
        .iter()
        .find(|finding| is_chest_deficit(finding))
        .expect("the stored analysis does not read the cycle");
    assert_eq!(stored.input(InputKey::LowCapacityDays), None);
    assert!(
        !store
            .device_findings(&analysis)
            .unwrap()
            .iter()
            .any(is_chest_deficit),
        "this device drops it"
    );
    let now: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
    store.record_findings(&analysis, now).unwrap();
    let synced = store
        .pending_outbox(500)
        .unwrap()
        .into_iter()
        .filter(|entry| entry.entity == Some(myos_store::Entity::Suggestion))
        .count();
    assert!(synced > 0);
    let open = store.open_suggestions(now, TODAY).unwrap();
    assert!(
        open.iter().all(
            |suggestion| suggestion.suggestion.rule != Rule::VolumeBelowMin.code()
                || suggestion.suggestion.muscle != Some(Muscle::Chest)
        ),
        "hidden on this device"
    );
    // Two symptom days only soften it, here and only here.
    for offset in 2..4 {
        store
            .delete_cycle_day(monday.checked_add(offset.days()).unwrap())
            .unwrap();
    }
    let softened = store
        .open_suggestions(now, TODAY)
        .unwrap()
        .into_iter()
        .find(|suggestion| {
            suggestion.suggestion.rule == Rule::VolumeBelowMin.code()
                && suggestion.suggestion.muscle == Some(Muscle::Chest)
        })
        .unwrap();
    assert!(
        softened
            .inputs
            .iter()
            .any(|input| input.key == InputKey::LowCapacityDays && input.value == 2)
    );
}

#[test]
fn a_profile_no_longer_female_withdraws_shared_cycle_status() {
    let mut store = with_sex(Sex::Female);
    tracking(&mut store, false);
    log_cycles(&mut store);
    assert!(store.publish_cycle_status(TODAY, 10).unwrap() > 0);
    let span = DaySpan::new(TODAY, day(10)).unwrap();
    assert!(!store.published_cycle_status(span).unwrap().is_empty());
    store
        .set_profile(
            &Profile {
                sex: Some(Sex::Male),
                birth_year: Some(1995),
                ..Profile::default()
            },
            TODAY,
        )
        .unwrap();
    assert_eq!(store.published_cycle_status(span).unwrap(), []);
    assert!(
        store
            .pending_outbox(500)
            .unwrap()
            .iter()
            .any(
                |entry| entry.entity == Some(myos_store::Entity::CycleStatus)
                    && entry.op == Some(myos_store::Op::Delete)
            )
    );
}

#[test]
fn exported_text_never_runs_as_a_spreadsheet_formula() {
    let mut store = store();
    for (offset, note) in ["=HYPERLINK(\"x\")", "+1", "-2", "@SUM(A1)", "\tx", "plain"]
        .into_iter()
        .enumerate()
    {
        let mut check = DailyCheckIn::new(day(-i64::try_from(offset).unwrap()));
        check.note = Some(note.to_owned());
        store.set_check_in(&check).unwrap();
    }
    let export = store.export_category(Category::Wellbeing).unwrap();
    let csv = &export.tables[0].csv;
    for line in csv.lines().skip(1) {
        let note = line.rsplit(',').next().unwrap();
        assert!(!note.starts_with(['=', '+', '-', '@', '\t']), "{line}");
    }
    assert!(csv.contains("'=HYPERLINK"));
    assert!(csv.contains(",plain"));
}
