//! Weekly analysis over stored data, range overrides, the suggestion
//! lifecycle and exercise candidates.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::HashMap;

use jiff::civil::{Date, date};
use jiff::{SignedDuration, Timestamp};
use myos_core::analysis::{Analysis, Rule, Status, Subject};
use myos_core::code::Code;
use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile};
use myos_core::exercise::{Exercise, ExerciseId, Modality};
use myos_core::id::Id;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::plan::{Answer, PhaseKind, Response, ResponseReason};
use myos_core::profile::{Goal, GoalPeriod, Level};
use myos_core::ranges::{OverrideAuthor, RangeOverride, VolumeRange};
use myos_core::session::{Effort, Rir, SessionOrigin, SetRecord};
use myos_core::suggest::Reason;
use myos_core::units::Mass;
use myos_store::insights::{decode_inputs, encode_inputs};
use myos_store::{DatabaseKey, Error, SessionDraft, Store};
use uuid::Uuid;

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

fn exercise(
    pattern: MovementPattern,
    targets: &[(Muscle, MuscleRole)],
    equipment: &[Equipment],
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
        level: None,
    }
}

struct Gym {
    bench: Exercise,
    row: Exercise,
    band_row: Exercise,
    catalog: HashMap<ExerciseId, Exercise>,
}

fn gym() -> Gym {
    use Muscle as M;
    use MuscleRole::{Primary as P, Secondary as S};
    let bench = exercise(
        MovementPattern::HorizontalPush,
        &[(M::Chest, P), (M::Triceps, S), (M::FrontDeltoids, S)],
        &[Equipment::Barbell, Equipment::Bench],
    );
    let row = exercise(
        MovementPattern::HorizontalPull,
        &[(M::UpperBack, P), (M::Biceps, S)],
        &[Equipment::Barbell],
    );
    let band_row = exercise(
        MovementPattern::HorizontalPull,
        &[(M::UpperBack, P), (M::RearDeltoids, S)],
        &[Equipment::Bands],
    );
    let catalog = [&bench, &row, &band_row]
        .into_iter()
        .map(|exercise| (exercise.id, exercise.clone()))
        .collect();
    Gym {
        bench,
        row,
        band_row,
        catalog,
    }
}

/// First day of the evaluated week.
const WEEK: Date = date(2026, 11, 16);

fn day(weeks_back: i64, offset: i64) -> Date {
    WEEK.checked_add(jiff::Span::new().days(offset - weeks_back * 7))
        .unwrap()
}

fn train(store: &mut Store, on: Date, exercise: &Exercise, sets: usize) {
    static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let offset = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let session = store
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_790_000_000 + offset).unwrap(),
            day: on,
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap();
    for _ in 0..sets {
        store
            .log_set(
                session,
                &SetRecord::new(exercise.id)
                    .with_lift(Mass::from_kg(60.0).unwrap(), 8)
                    .with_effort(Effort::Rir(Rir::new(2).unwrap())),
            )
            .unwrap();
    }
}

/// Four weeks of bench 10 + row 5, then this week bench 6 + row 5:
/// chest below its minimum (8), upper back far below chest.
fn trained() -> (Store, Gym) {
    let mut store = store();
    let gym = gym();
    store
        .set_goal(GoalPeriod {
            from: date(2026, 1, 1),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
        })
        .unwrap();
    for back in 1..=4 {
        train(&mut store, day(back, 0), &gym.bench, 10);
        train(&mut store, day(back, 2), &gym.row, 5);
    }
    train(&mut store, day(0, 0), &gym.bench, 6);
    train(&mut store, day(0, 2), &gym.row, 5);
    store.refresh_derived(&gym.catalog, 1).unwrap();
    (store, gym)
}

fn analysis(store: &Store, gym: &Gym) -> Analysis {
    store
        .analyze_week(WEEK, date(2026, 11, 24), &gym.catalog)
        .unwrap()
}

fn has(analysis: &Analysis, rule: Rule, subject: Subject) -> bool {
    analysis
        .findings
        .iter()
        .any(|finding| finding.rule == rule && finding.subject == subject)
}

const NOW: i64 = 1_795_600_000;

fn at(days: i64) -> Timestamp {
    Timestamp::from_second(NOW)
        .unwrap()
        .checked_add(SignedDuration::from_hours(days * 24))
        .unwrap()
}

#[test]
fn stored_history_is_analyzed() {
    let (trained, gym) = trained();
    let week = analysis(&trained, &gym);
    assert_eq!(week.status, Status::Ready);
    assert_eq!(week.goal, Some((Goal::Hypertrophy, Level::Intermediate)));
    assert!(has(
        &week,
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::Chest)
    ));
    assert!(has(
        &week,
        Rule::BalanceHorizontalPushPull,
        Subject::Pair(myos_core::analysis::BalancePair::HorizontalPushPull)
    ));
    // Without a goal, nothing.
    let mut bare = store();
    train(&mut bare, day(0, 0), &gym.bench, 3);
    bare.refresh_derived(&gym.catalog, 1).unwrap();
    assert_eq!(analysis(&bare, &gym).status, Status::NoGoal);
}

#[test]
fn overrides_are_stored_per_muscle_goal_and_level() {
    let (mut store, gym) = trained();
    let coach = Uuid::from_u128(42);
    let entry = RangeOverride {
        muscle: Muscle::Chest,
        goal: Goal::Hypertrophy,
        level: Level::Intermediate,
        range: VolumeRange::from_milli(4_000, 6_000, 12_000).unwrap(),
        author: OverrideAuthor::User,
    };
    store.set_range_override(&entry).unwrap();
    assert_eq!(store.range_overrides().unwrap(), [entry]);
    // Same key again replaces it, now by a professional.
    let by_coach = RangeOverride {
        author: OverrideAuthor::Professional(coach),
        ..entry
    };
    store.set_range_override(&by_coach).unwrap();
    assert_eq!(store.range_overrides().unwrap(), [by_coach]);
    // With a minimum of 4 the chest is no longer short.
    assert!(!has(
        &analysis(&store, &gym),
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::Chest)
    ));
    store
        .delete_range_override(Muscle::Chest, Goal::Hypertrophy, Level::Intermediate)
        .unwrap();
    assert_eq!(store.range_overrides().unwrap(), []);
    assert!(matches!(
        store.delete_range_override(Muscle::Chest, Goal::Hypertrophy, Level::Intermediate),
        Err(Error::NotFound(_))
    ));
    // Set again after a delete: restored.
    store.set_range_override(&entry).unwrap();
    assert_eq!(store.range_overrides().unwrap().len(), 1);
}

#[test]
fn findings_become_suggestions_once() {
    let (mut store, gym) = trained();
    let analysis = analysis(&store, &gym);
    let recorded = store.record_findings(&analysis, at(0)).unwrap();
    assert_eq!(recorded.created.len(), analysis.findings.len());
    assert_eq!(recorded.covered, 0);
    // The same week again: covered.
    let again = store.record_findings(&analysis, at(1)).unwrap();
    assert_eq!(again.created, []);
    assert_eq!(
        usize::try_from(again.covered).unwrap(),
        analysis.findings.len()
    );

    let open = store.open_suggestions(at(1), date(2026, 11, 24)).unwrap();
    assert_eq!(open.len(), analysis.findings.len());
    for item in &open {
        let context = item.suggestion.context.unwrap();
        assert_eq!(context.week, WEEK);
        assert_eq!(context.goal, Goal::Hypertrophy);
        assert_eq!(context.phase, PhaseKind::Accumulation);
        let finding = analysis
            .findings
            .iter()
            .find(|finding| {
                finding.rule.code() == item.suggestion.rule && finding.subject == context.subject
            })
            .unwrap();
        assert_eq!(item.explanation, Some(finding.explanation));
        assert_eq!(item.inputs, finding.inputs);
        assert_eq!(context.band, finding.band);
        assert_eq!(context.notify, finding.notify);
    }
}

fn chest_suggestion(store: &Store, now: Timestamp) -> Option<myos_core::plan::SuggestionId> {
    store
        .open_suggestions(now, date(2026, 11, 24))
        .unwrap()
        .into_iter()
        .find(|item| {
            item.suggestion.rule == Rule::VolumeBelowMin.code()
                && item.suggestion.muscle == Some(Muscle::Chest)
        })
        .map(|item| item.id)
}

fn chest_created(store: &mut Store, analysis: &Analysis, now: Timestamp) -> bool {
    let recorded = store.record_findings(analysis, now).unwrap();
    let after = chest_suggestion(store, now);
    after.is_some_and(|id| recorded.created.contains(&id))
}

#[test]
fn answers_hold_a_finding_back_by_rule() {
    // Ignored: four weeks, or earlier when it gets worse.
    let (mut store, gym) = trained();
    let analysis = analysis(&store, &gym);
    store.record_findings(&analysis, at(0)).unwrap();
    let id = chest_suggestion(&store, at(0)).unwrap();
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::Ignored,
                reason: None,
                at: at(0),
                snooze_until: None,
            },
            0,
        )
        .unwrap();
    assert_eq!(chest_suggestion(&store, at(1)), None, "answered");
    assert!(!chest_created(&mut store, &analysis, at(27)));
    assert!(chest_created(&mut store, &analysis, at(28)));

    // Not applicable: only a new context brings it back.
    let id = chest_suggestion(&store, at(28)).unwrap();
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::NotApplicable,
                reason: Some(ResponseReason::NotMyGoal),
                at: at(28),
                snooze_until: None,
            },
            0,
        )
        .unwrap();
    assert!(!chest_created(&mut store, &analysis, at(400)));
    store
        .set_goal(GoalPeriod {
            from: date(2026, 11, 1),
            goal: Goal::Hypertrophy,
            level: Level::Advanced,
        })
        .unwrap();
    let advanced = store
        .analyze_week(WEEK, date(2026, 11, 24), &gym.catalog)
        .unwrap();
    assert!(chest_created(&mut store, &advanced, at(29)));

    // Snoozed: back when the snooze ends; a snooze needs its end.
    let id = chest_suggestion(&store, at(29)).unwrap();
    assert!(matches!(
        store.answer_suggestion(
            id,
            Answer {
                response: Response::Snoozed,
                reason: None,
                at: at(29),
                snooze_until: None,
            },
            0,
        ),
        Err(Error::OutOfRange(_))
    ));
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::Snoozed,
                reason: None,
                at: at(29),
                snooze_until: Some(at(32)),
            },
            0,
        )
        .unwrap();
    assert_eq!(chest_suggestion(&store, at(31)), None);
    assert_eq!(chest_suggestion(&store, at(32)), Some(id), "snooze ended");
    assert!(!chest_created(&mut store, &advanced, at(31)));
    assert!(chest_created(&mut store, &advanced, at(32)));

    // Accepted: two weeks.
    let id = chest_suggestion(&store, at(32)).unwrap();
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::Accepted,
                reason: None,
                at: at(32),
                snooze_until: None,
            },
            0,
        )
        .unwrap();
    assert!(!chest_created(&mut store, &advanced, at(45)));
    assert!(chest_created(&mut store, &advanced, at(46)));
}

#[test]
fn answers_keep_their_context() {
    let (mut store, gym) = trained();
    let analysis = analysis(&store, &gym);
    store.record_findings(&analysis, at(0)).unwrap();
    let id = chest_suggestion(&store, at(0)).unwrap();
    // Answered during the evaluated week: its volume is in the cache.
    // 2026-11-18 00:00 UTC.
    let during = Timestamp::from_second(1_794_960_000).unwrap();
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::Accepted,
                reason: None,
                at: during,
                snooze_until: None,
            },
            0,
        )
        .unwrap();
    let answers = store.suggestion_answers(id).unwrap();
    assert_eq!(answers.len(), 1);
    let context = answers[0].1.unwrap();
    assert_eq!(context.week, Some(WEEK));
    assert_eq!(context.goal, Some(Goal::Hypertrophy));
    assert_eq!(context.level, Some(Level::Intermediate));
    assert_eq!(context.volume_milli, Some(6_000));
}

#[test]
fn inputs_round_trip_through_their_encoding() {
    let (store, gym) = trained();
    let analysis = analysis(&store, &gym);
    for finding in &analysis.findings {
        let stored = decode_inputs(&encode_inputs(finding)).unwrap();
        assert_eq!(stored.template, Some(finding.explanation.template()));
        assert_eq!(stored.basis, Some(finding.basis));
        assert_eq!(stored.confidence, Some(finding.confidence));
        assert_eq!(stored.inputs, finding.inputs);
    }
}

#[test]
fn candidates_follow_the_default_equipment() {
    let (mut store, gym) = trained();
    let analysis = analysis(&store, &gym);
    let balance = analysis
        .findings
        .iter()
        .find(|finding| finding.rule == Rule::BalanceHorizontalPushPull)
        .unwrap();
    // Nothing said about equipment: every candidate, the familiar row first.
    let candidates = store
        .exercise_candidates(&analysis, balance, gym.catalog.values(), 5)
        .unwrap();
    let order: Vec<_> = candidates
        .iter()
        .map(|candidate| candidate.exercise)
        .collect();
    assert_eq!(order, [gym.row.id, gym.band_row.id]);
    assert!(
        candidates[0]
            .reasons
            .contains(&Reason::AlreadyInTraining { sessions: 4 })
    );
    assert!(candidates[0].reasons.contains(&Reason::EquipmentUnknown));
    // Only bands at home.
    store
        .create_equipment_profile(&EquipmentProfile {
            name: "Casa".into(),
            is_default: true,
            items: vec![EquipmentItem {
                equipment: Equipment::Bands,
                max_load: None,
            }],
        })
        .unwrap();
    let candidates = store
        .exercise_candidates(&analysis, balance, gym.catalog.values(), 5)
        .unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].exercise, gym.band_row.id);
    // A user exercise counts too.
    let custom = store
        .create_custom_exercise(
            &myos_store::ExerciseDraft::new("Remo con toalla", Modality::Calisthenics)
                .with_targets(vec![MuscleTarget::new(
                    Muscle::UpperBack,
                    MuscleRole::Primary,
                )])
                .with_movement(MovementSet::EMPTY.with(MovementPattern::HorizontalPull)),
        )
        .unwrap();
    let candidates = store
        .exercise_candidates(&analysis, balance, gym.catalog.values(), 5)
        .unwrap();
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.exercise == custom)
    );
    // A deficit asks for the muscle itself: the bench press for the chest.
    let deficit = analysis
        .findings
        .iter()
        .find(|finding| {
            finding.rule == Rule::VolumeBelowMin
                && finding.subject == Subject::Muscle(Muscle::Chest)
        })
        .unwrap();
    assert_eq!(
        store
            .exercise_candidates(&analysis, deficit, gym.catalog.values(), 5)
            .unwrap(),
        [],
        "the bench needs a barbell and a bench"
    );
}

#[test]
fn a_new_rule_version_suggests_again() {
    let (mut store, gym) = trained();
    let current = analysis(&store, &gym);
    // What an older build recorded: every rule one version behind.
    let mut older = current.clone();
    for finding in &mut older.findings {
        finding.rule_version -= 1;
    }
    store.record_findings(&older, at(0)).unwrap();
    let recorded = store.record_findings(&current, at(1)).unwrap();
    assert_eq!(recorded.created.len(), current.findings.len());
    assert_eq!(recorded.covered, 0);
}

#[test]
fn the_answer_week_is_the_users_week() {
    let (mut store, gym) = trained();
    let analysis = analysis(&store, &gym);
    store.record_findings(&analysis, at(0)).unwrap();
    let id = chest_suggestion(&store, at(0)).unwrap();
    // Monday after the evaluated week, 02:00 UTC: still Sunday evening of
    // the evaluated week at UTC−5.
    let monday_utc: Timestamp = "2026-11-23T02:00:00Z".parse().unwrap();
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::Accepted,
                reason: None,
                at: monday_utc,
                snooze_until: None,
            },
            -300,
        )
        .unwrap();
    let context = store.suggestion_answers(id).unwrap()[0].1.unwrap();
    assert_eq!(context.week, Some(WEEK));
    assert!(matches!(
        store.answer_suggestion(
            id,
            Answer {
                response: Response::Accepted,
                reason: None,
                at: monday_utc,
                snooze_until: None,
            },
            900,
        ),
        Err(Error::OutOfRange(_))
    ));
}

#[test]
fn answered_suggestions_list_answers_and_running_snoozes() {
    let (mut store, gym) = trained();
    let analysis = analysis(&store, &gym);
    store.record_findings(&analysis, at(0)).unwrap();
    let id = chest_suggestion(&store, at(0)).unwrap();
    let since = at(0).checked_sub(SignedDuration::from_hours(24)).unwrap();
    assert_eq!(store.answered_suggestions(at(1), since).unwrap(), []);
    let until = at(0).checked_add(SignedDuration::from_hours(48)).unwrap();
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::Snoozed,
                reason: None,
                at: at(0),
                snooze_until: Some(until),
            },
            0,
        )
        .unwrap();
    // A running snooze is answered; once it ends, the suggestion is open
    // again and leaves the answered list.
    let answered = store.answered_suggestions(at(1), since).unwrap();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0].id, id);
    assert!(answered[0].explanation.is_some());
    let later = until.checked_add(SignedDuration::from_hours(1)).unwrap();
    assert_eq!(store.answered_suggestions(later, since).unwrap(), []);
    store
        .answer_suggestion(
            id,
            Answer {
                response: Response::NotApplicable,
                reason: Some(ResponseReason::Injury),
                at: later,
                snooze_until: None,
            },
            0,
        )
        .unwrap();
    let answered = store.answered_suggestions(later, since).unwrap();
    assert_eq!(answered.len(), 1);
    let answer = answered[0].answer.unwrap();
    assert_eq!(answer.response, Response::NotApplicable);
    assert_eq!(answer.reason, Some(ResponseReason::Injury));
    assert!(chest_suggestion(&store, later).is_none());
}

#[test]
fn an_earlier_deload_for_rising_effort_waits_only_while_it_is_on() {
    use myos_core::analysis::{Explanation, Finding};
    use myos_core::profile::Preferences;

    let (mut store, gym) = trained();
    let mut analysis = analysis(&store, &gym);
    let template = analysis.findings.first().cloned().unwrap();
    analysis.findings = vec![Finding {
        rule: Rule::EffortRising,
        kind: Rule::EffortRising.kind(),
        subject: Subject::Week,
        explanation: Explanation::EffortRising {
            rising: 2,
            compared: 2,
            rir_now_milli: 1_000,
            rir_before_milli: 3_000,
        },
        inputs: Vec::new(),
        ..template
    }];
    store.record_findings(&analysis, at(0)).unwrap();
    let effort = |store: &Store| {
        store
            .open_suggestions(at(1), date(2026, 11, 24))
            .unwrap()
            .iter()
            .any(|item| item.suggestion.rule == Rule::EffortRising.code())
    };
    assert!(effort(&store), "on by default: it waits");
    store
        .set_preferences(&Preferences {
            effort_deload: false,
            ..Preferences::default()
        })
        .unwrap();
    assert!(!effort(&store), "turned off: it no longer waits");
    store.set_preferences(&Preferences::default()).unwrap();
    assert!(effort(&store));
}

#[test]
fn a_new_first_day_does_not_suggest_the_same_finding_twice() {
    let (mut store, gym) = trained();
    let monday = analysis(&store, &gym);
    assert!(chest_created(&mut store, &monday, at(0)));
    let open = store
        .open_suggestions(at(0), date(2026, 11, 24))
        .unwrap()
        .len();
    // Weeks from Sunday: the evaluated week moves back a day and keeps the
    // same sets, so its findings are the same ones.
    store
        .set_preferences(&myos_core::profile::Preferences {
            week_start: Some(jiff::civil::Weekday::Sunday),
            ..myos_core::profile::Preferences::default()
        })
        .unwrap();
    store.refresh_derived(&gym.catalog, 1).unwrap();
    let sunday = analysis(&store, &gym);
    assert_eq!(sunday.week.first(), date(2026, 11, 15));
    assert!(has(
        &sunday,
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::Chest)
    ));
    assert!(
        !chest_created(&mut store, &sunday, at(1)),
        "covered by the first"
    );
    assert_eq!(
        store
            .open_suggestions(at(1), date(2026, 11, 24))
            .unwrap()
            .len(),
        open
    );
}
