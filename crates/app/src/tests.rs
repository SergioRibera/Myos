//! Use cases end to end over fakes of every platform service and of the
//! server.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::time::Duration;

use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::shares::{RedeemedShare, ShareMode as WireMode};
use myos_api::{Bytes, CycleLevel, ErrorCode, GrantCategory};
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_core::id::Id;
use myos_core::plan::{Multiplier, Phase, PhaseKind};
use myos_core::profile::{Profile, Sex};
use myos_core::reminder::{Reminder, ReminderKind, Schedule};
use myos_core::routine::{
    FollowMode, Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem,
};
use myos_core::session::SetRecord;
use myos_core::units::Mass;
use myos_core::volume::DaySpan;
use uuid::Uuid;

use crate::auth::AuthState;
use crate::consent::{Applied, GrantChoice};
use crate::fakes::{Parts, SyncScript, offline, server_error};
use crate::health::{ChangesPage, HealthChange, HealthData, HealthError, HealthKind, HealthRecord};
use crate::platform::{SignInError, SignInMethod};
use crate::pro::{Delivery, ReportPart};
use crate::settings::OnboardingStep;
use crate::state::{Action, Empty, Remote, Screen};
use crate::sync::{Round, run_round};
use crate::{AppError, ErrorId, Observable};

fn signed_in(parts: &Parts) -> crate::fakes::Harness {
    let harness = parts.start();
    let action = Observable::new(Action::Idle);
    harness.app.sign_in(SignInMethod::Google, &action);
    assert_eq!(action.get(), Action::Done);
    harness
}

fn weigh_in(grams: i64, day: jiff::civil::Date) -> BodyMeasurement {
    BodyMeasurement {
        kind: MeasurementKind::Weight,
        side: None,
        method: MeasurementMethod::Scale,
        value: grams,
        measured_at: jiff::tz::Offset::UTC
            .to_timestamp(day.to_datetime(jiff::civil::time(7, 0, 0, 0)))
            .unwrap(),
        day,
        source: MeasurementSource::Manual,
        note: None,
    }
}

fn routine(load_kg: f64) -> RoutineContent {
    RoutineContent {
        days: vec![RoutineDay {
            id: myos_core::id::Id::generate(),
            name: "A".into(),
            weekdays: myos_core::routine::Weekdays::default(),
            blocks: vec![RoutineBlock {
                items: vec![RoutineItem {
                    id: Id::generate(),
                    exercise: Id::generate(),
                    sets: 3,
                    reps: Some((5, 8)),
                    effort: None,
                    rest: None,
                    load: Mass::from_kg(load_kg),
                    progression: Progression::None,
                    step: None,
                    note: None,
                }],
                ..RoutineBlock::default()
            }],
        }],
    }
}

#[test]
fn signing_in_binds_the_nonce_stores_the_account_and_survives_a_restart() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let request = harness.provider.seen.lock().unwrap()[0].clone();
    assert!(request.nonce.expose().starts_with("nonce-"));
    assert_eq!(request.apple_nonce.len(), 64, "SHA-256 hex for Apple");
    let AuthState::SignedIn(view) = harness.app.auth_state().get() else {
        panic!("signed in");
    };
    assert!(view.created);
    assert!(
        harness
            .secrets
            .0
            .lock()
            .unwrap()
            .contains_key(crate::auth::ACCOUNT_SECRET)
    );
    drop(harness);

    let restarted = parts.start();
    assert!(matches!(
        restarted.app.auth_state().get(),
        AuthState::SignedIn(_)
    ));
}

#[test]
fn a_cancelled_provider_leaves_the_user_signed_out() {
    let parts = Parts::new();
    let harness = parts.start();
    *harness.provider.refuse.lock().unwrap() = Some(SignInError::Cancelled);
    let action = Observable::new(Action::Idle);
    harness.app.sign_in(SignInMethod::Google, &action);
    assert!(matches!(action.get(), Action::Failed(error) if error.id == ErrorId::SignInCancelled));
    assert_eq!(harness.app.auth_state().get(), AuthState::SignedOut);
}

#[test]
fn a_wrong_mailed_code_keeps_the_code_screen() {
    let parts = Parts::new();
    let harness = parts.start();
    let action = Observable::new(Action::Idle);
    harness
        .app
        .start_email_sign_in("ana@example.com".into(), &action);
    assert_eq!(
        harness.app.auth_state().get(),
        AuthState::CodeSent {
            email: "ana@example.com".into()
        }
    );
    harness
        .app
        .verify_email_code("ana@example.com".into(), "AAAA-AAAA".into(), &action);
    assert!(matches!(action.get(), Action::Failed(error) if error.id == ErrorId::InvalidCode));
    assert_eq!(
        harness.app.auth_state().get(),
        AuthState::CodeSent {
            email: "ana@example.com".into()
        }
    );
    harness
        .app
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done);
    harness
        .app
        .verify_email_code("ana@example.com".into(), "12".into(), &action);
    assert!(matches!(action.get(), Action::Failed(error) if error.id == ErrorId::InvalidInput));
}

#[test]
fn access_tokens_refresh_and_rotate_and_a_refused_one_is_retried_once() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let session = &harness.app.core.session;
    session.call("account", crate::Backend::account).unwrap();
    assert_eq!(harness.server.lock().unwrap().refreshes, 0, "fresh token");

    harness.clock.advance_minutes(20);
    session.call("account", crate::Backend::account).unwrap();
    let refresh = harness.server.lock().unwrap().refresh.clone();
    assert_eq!(harness.server.lock().unwrap().refreshes, 1);
    let stored = harness.secrets.0.lock().unwrap()[crate::auth::ACCOUNT_SECRET].clone();
    assert!(stored.contains(&refresh), "the rotated token is stored");

    harness.server.lock().unwrap().reject_access_once = true;
    session.call("account", crate::Backend::account).unwrap();
    assert_eq!(
        harness.server.lock().unwrap().refreshes,
        2,
        "refused, refreshed, retried"
    );
}

#[test]
fn an_ended_session_asks_to_sign_in_again_and_keeps_local_data() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let today = harness.app.core.clock().today();
    harness.app.body().record(&weigh_in(80_000, today)).unwrap();
    harness.clock.advance_minutes(20);
    harness.server.lock().unwrap().refresh_answer =
        Some(server_error(401, Some(ErrorCode::InvalidToken)));
    let slot = Observable::new(Remote::Idle);
    harness.app.consent().load_links(&slot);
    assert_eq!(slot.get(), Remote::SignInRequired);
    assert!(matches!(
        harness.app.auth_state().get(),
        AuthState::SignInRequired { .. }
    ));
    assert!(harness.app.body().weight().data().is_some(), "data kept");
}

#[test]
fn a_deleted_account_erases_local_data() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let today = harness.app.core.clock().today();
    harness.app.body().record(&weigh_in(80_000, today)).unwrap();
    harness.server.lock().unwrap().account_deleted = true;
    let error = harness
        .app
        .core
        .session
        .call("account", crate::Backend::account)
        .unwrap_err();
    assert!(matches!(error, AppError::AccountDeleted));
    assert_eq!(harness.app.auth_state().get(), AuthState::AccountDeleted);
    assert!(
        !harness
            .secrets
            .0
            .lock()
            .unwrap()
            .contains_key(crate::auth::ACCOUNT_SECRET)
    );
    assert_eq!(
        harness.app.body().weight(),
        Screen::Empty(Empty::NothingYet)
    );
}

#[test]
fn another_accounts_data_is_erased_only_when_the_user_says_so() {
    let parts = Parts::new();
    let first = signed_in(&parts);
    let today = first.app.core.clock().today();
    first.app.body().record(&weigh_in(70_000, today)).unwrap();
    let action = Observable::new(Action::Idle);
    first.app.sign_out(false, crate::LocalData::Keep, &action);
    assert_eq!(action.get(), Action::Done);
    assert!(
        first.app.body().weight().data().is_some(),
        "kept on sign-out"
    );

    let other = Uuid::from_u128(2);
    *first.provider.subject.lock().unwrap() = other.to_string();
    first.app.sign_in(SignInMethod::Google, &action);
    assert!(matches!(action.get(), Action::Failed(error) if error.id == ErrorId::AccountMismatch));
    assert_eq!(
        first.app.auth_state().get(),
        AuthState::AccountMismatch { user_id: other }
    );

    first.app.erase_and_continue(&action);
    assert_eq!(action.get(), Action::Done);
    assert!(
        matches!(first.app.auth_state().get(), AuthState::SignedIn(view) if view.user_id == other)
    );
    assert!(first.app.body().weight().data().is_none(), "erased");
}

#[test]
fn sync_rounds_refresh_once_and_report_offline_and_deletion() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let core = &harness.app.core;
    let mut store = core.db.open_secondary().unwrap();
    let mut api = core.session.fork().unwrap();
    let today = core.clock().today();
    harness.app.body().record(&weigh_in(81_000, today)).unwrap();

    harness.server.lock().unwrap().sync_script = vec![SyncScript::Unauthorized];
    assert!(matches!(
        run_round(
            &core.session,
            &mut api,
            &mut store,
            core.session.user().unwrap()
        ),
        Round::Synced { .. }
    ));
    assert_eq!(
        harness.server.lock().unwrap().rows.len(),
        1,
        "pushed after the retry"
    );

    harness.server.lock().unwrap().sync_script = vec![SyncScript::Offline];
    assert_eq!(
        run_round(
            &core.session,
            &mut api,
            &mut store,
            core.session.user().unwrap()
        ),
        Round::Offline
    );

    harness.server.lock().unwrap().sync_script = vec![SyncScript::Deleted];
    assert_eq!(
        run_round(
            &core.session,
            &mut api,
            &mut store,
            core.session.user().unwrap()
        ),
        Round::AccountDeleted
    );
    assert_eq!(harness.app.auth_state().get(), AuthState::AccountDeleted);
}

#[test]
fn the_sync_thread_syncs_on_start_and_after_writes() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let core = &harness.app.core;
    let status = harness.app.sync_status();
    let syncer = crate::Syncer::start(
        core.session.user().unwrap(),
        std::sync::Arc::clone(&core.session),
        std::sync::Arc::clone(&core.db),
        std::sync::Arc::clone(&core.platform.clock),
        status.clone(),
    )
    .unwrap();
    let mut seen = status.subscribe();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while status.get().last_synced_at_ms.is_none() && std::time::Instant::now() < deadline {
        seen.wait(Duration::from_millis(200));
    }
    assert!(status.get().last_synced_at_ms.is_some());

    let today = core.clock().today();
    harness.app.body().record(&weigh_in(82_000, today)).unwrap();
    syncer.wrote();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while harness.server.lock().unwrap().rows.is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(harness.server.lock().unwrap().rows.len(), 1);
    syncer.stop();
}

#[test]
fn a_catalog_that_no_longer_attaches_never_stops_sync() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let core = &harness.app.core;
    parts
        .stores
        .unreadable
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut store = core.db.open_secondary().unwrap();
    let mut api = core.session.fork().unwrap();
    harness
        .app
        .body()
        .record(&weigh_in(80_000, core.clock().today()))
        .unwrap();
    assert!(matches!(
        run_round(
            &core.session,
            &mut api,
            &mut store,
            core.session.user().unwrap()
        ),
        Round::Synced { .. }
    ));
    assert_eq!(harness.server.lock().unwrap().rows.len(), 1);
}

#[test]
fn screens_built_with_a_catalog_that_is_gone_show_no_catalog() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let path = parts.stores.dir.join("catalog.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(myos_store::catalog::CATALOG_SCHEMA)
        .unwrap();
    conn.execute(
        "INSERT INTO catalog_meta (key, value) VALUES ('schema_version', ?1), ('version', '3')",
        [myos_store::catalog::CATALOG_SCHEMA_VERSION.to_string()],
    )
    .unwrap();
    drop(conn);
    harness
        .app
        .catalog()
        .update(|store| store.attach_reference(myos_store::catalog::Reference::Catalog, &path))
        .unwrap()
        .unwrap();
    assert!(harness.app.training().home().data().is_some());
    // The file stops attaching (damaged): the derived data was built with
    // it, so a refresh without it is refused; the screen still shows.
    harness
        .app
        .catalog()
        .update(|store| store.detach_reference(myos_store::catalog::Reference::Catalog))
        .unwrap()
        .unwrap();
    let home = harness.app.training().home();
    let Some(view) = home.data() else {
        panic!("home without its catalog: {home:?}");
    };
    assert!(
        view.notices
            .contains(&crate::training::HomeNotice::NoCatalog)
    );
}

#[test]
fn the_sync_connection_has_the_catalog_and_follows_the_region_week_start() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let core = &harness.app.core;
    let before = parts
        .stores
        .attached
        .load(std::sync::atomic::Ordering::SeqCst);
    let mut store = core.db.open_secondary().unwrap();
    assert_eq!(
        parts
            .stores
            .attached
            .load(std::sync::atomic::Ordering::SeqCst),
        before + 1,
        "derived caches built on the sync connection need the catalog"
    );
    core.db.set_region_week_start(jiff::civil::Weekday::Sunday);
    core.db.follow(&mut store);
    assert_eq!(store.week_start().unwrap(), jiff::civil::Weekday::Sunday);
}

#[test]
fn a_database_that_did_not_open_at_start_opens_on_retry() {
    let parts = Parts::new();
    let harness = parts.start_over(None, false);
    assert!(!harness.app.database_open());
    let today = harness.app.core.clock().today();
    assert!(matches!(
        harness.app.body().record(&weigh_in(82_000, today)),
        Err(AppError::DatabaseUnavailable)
    ));

    harness.app.reopen_database().unwrap();
    assert!(harness.app.database_open());
    harness.app.body().record(&weigh_in(82_000, today)).unwrap();
}

#[test]
fn a_round_refuses_to_run_for_another_account() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let core = &harness.app.core;
    let mut store = core.db.open_secondary().unwrap();
    let mut api = core.session.fork().unwrap();
    let today = core.clock().today();
    harness.app.body().record(&weigh_in(81_000, today)).unwrap();
    harness.server.lock().unwrap().calls.clear();

    let other = Uuid::from_u128(2);
    assert_eq!(
        run_round(&core.session, &mut api, &mut store, other),
        Round::AccountChanged,
        "the session belongs to another account"
    );

    // Another account signs in: the database still holds the first one's
    // rows, so its tokens must not carry them.
    *harness.provider.subject.lock().unwrap() = other.to_string();
    let action = Observable::new(Action::Idle);
    harness.app.sign_in(SignInMethod::Google, &action);
    assert!(
        matches!(action.get(), Action::Failed(_)),
        "account mismatch"
    );
    assert_eq!(core.session.user(), Some(other));
    assert_eq!(
        run_round(&core.session, &mut api, &mut store, other),
        Round::AccountChanged,
        "the database belongs to another account"
    );
    let (calls, rows) = {
        let server = harness.server.lock().unwrap();
        (server.calls.clone(), server.rows.len())
    };
    assert!(!calls.contains(&"sync"), "nothing was sent");
    assert_eq!(rows, 0);
}

#[test]
fn signing_in_stops_the_running_sync_first_and_restarts_it_on_failure() {
    let parts = Parts::new();
    let harness = parts.start_with(true);
    let action = Observable::new(Action::Idle);
    harness.app.sign_in(SignInMethod::Google, &action);
    assert_eq!(action.get(), Action::Done);
    let core = std::sync::Arc::clone(&harness.app.core);
    assert!(core.syncer.lock().unwrap().is_some(), "sync runs");

    let syncing_during_sign_in = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&syncing_during_sign_in);
    let weak = std::sync::Arc::downgrade(&core);
    *harness.provider.during.lock().unwrap() = Some(Box::new(move || {
        if let Some(core) = weak.upgrade() {
            seen.lock()
                .unwrap()
                .push(core.syncer.lock().unwrap().is_some());
        }
    }));

    // A failed attempt: the previous account syncs again.
    *harness.provider.refuse.lock().unwrap() = Some(SignInError::Cancelled);
    harness.app.sign_in(SignInMethod::Google, &action);
    assert!(matches!(action.get(), Action::Failed(_)));
    assert!(core.syncer.lock().unwrap().is_some(), "sync restarted");

    // Another account: sync stays stopped (its data would mix).
    *harness.provider.subject.lock().unwrap() = Uuid::from_u128(2).to_string();
    harness.app.sign_in(SignInMethod::Google, &action);
    assert!(
        matches!(action.get(), Action::Failed(_)),
        "account mismatch"
    );
    assert!(core.syncer.lock().unwrap().is_none());

    assert_eq!(
        *syncing_during_sign_in.lock().unwrap(),
        vec![false, false],
        "no sync thread while the session changes"
    );
}

#[test]
fn logging_a_session_shows_in_history_and_the_session_screen() {
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    let home = training.home();
    let Screen::Ready(home) = home else {
        panic!("home")
    };
    assert!(
        home.notices
            .contains(&crate::training::HomeNotice::NoCatalog)
    );
    assert!(
        home.notices
            .contains(&crate::training::HomeNotice::NothingRecent)
    );
    assert_eq!(home.muscles.len(), myos_core::muscle::Muscle::ALL.len());

    let changes = harness.app.changes();
    let before = changes.version();
    let session = training.start_session().unwrap();
    let exercise = Id::generate();
    let set = SetRecord::new(exercise).with_lift(Mass::from_kg(60.0).unwrap(), 8);
    let set_id = training.log_set(session, &set, None).unwrap();
    assert!(changes.version() > before, "writes tell screens to re-read");
    let today = harness.app.core.clock().today();
    let Screen::Ready(view) = training.session(session, today) else {
        panic!("session")
    };
    assert_eq!(view.groups.len(), 1);
    assert_eq!(view.groups[0].sets[0].0, set_id);
    let week = DaySpan::iso_week(today);
    let Screen::Ready(history) = training.history(week) else {
        panic!("history")
    };
    assert_eq!(history[0].sets, 1);
    training.delete_session(session).unwrap();
    assert_eq!(
        training.history(week),
        Screen::Empty(Empty::NothingInPeriod)
    );
}

#[test]
fn how_a_session_felt_shows_in_history_the_session_and_its_summary() {
    use myos_core::session::Feeling;
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    let session = training.start_session().unwrap();
    let set = SetRecord::new(Id::generate()).with_lift(Mass::from_kg(60.0).unwrap(), 8);
    training.log_set(session, &set, None).unwrap();
    training.end_session(session).unwrap();
    let today = harness.app.core.clock().today();
    let week = DaySpan::iso_week(today);
    let Screen::Ready(history) = training.history(week) else {
        panic!("history")
    };
    assert_eq!(history[0].feeling, None, "unanswered at first");

    let changes = harness.app.changes();
    let before = changes.version();
    training.set_feeling(session, Some(Feeling::Hard)).unwrap();
    assert!(
        changes.version() > before,
        "the answer tells screens to re-read"
    );
    let Screen::Ready(history) = training.history(week) else {
        panic!("history")
    };
    assert_eq!(history[0].feeling, Some(Feeling::Hard));
    let Screen::Ready(view) = training.session(session, today) else {
        panic!("session")
    };
    assert_eq!(view.card.feeling, Some(Feeling::Hard));
    if let Screen::Ready(summary) = training.summary(session, today) {
        assert_eq!(summary.session.card.feeling, Some(Feeling::Hard));
    }

    training.set_feeling(session, None).unwrap();
    let Screen::Ready(view) = training.session(session, today) else {
        panic!("session")
    };
    assert_eq!(view.card.feeling, None, "cleared");
    training.delete_session(session).unwrap();
    assert!(training.set_feeling(session, Some(Feeling::Good)).is_err());
}

/// One sync round of `harness`'s signed-in app.
fn round(harness: &crate::fakes::Harness) -> Round {
    let core = &harness.app.core;
    let mut store = core.db.open_secondary().unwrap();
    let mut api = core.session.fork().unwrap();
    run_round(
        &core.session,
        &mut api,
        &mut store,
        core.session.user().unwrap(),
    )
}

#[test]
fn device_habits_move_into_the_synced_preferences_once() {
    use myos_core::code::CodeSet;
    use myos_core::exercise::Modality;
    let parts = Parts::new();
    // An older build kept strength + calisthenics, four days, on the device.
    parts
        .settings
        .0
        .lock()
        .unwrap()
        .insert(crate::settings::HABITS_KEY.into(), "3;4".into());
    let harness = parts.start();
    let moved = crate::settings::TrainingHabits {
        modalities: CodeSet::default()
            .with(Modality::Strength)
            .with(Modality::Calisthenics),
        days_per_week: 4,
    };
    assert_eq!(harness.app.settings().habits().unwrap(), moved);
    assert!(
        !harness
            .settings
            .0
            .lock()
            .unwrap()
            .contains_key(crate::settings::HABITS_KEY),
        "the device setting is gone"
    );
    drop(harness);
    let harness = parts.start();
    assert_eq!(harness.app.settings().habits().unwrap(), moved, "kept");

    // Habits already in the preferences win over a stale device setting.
    parts
        .settings
        .0
        .lock()
        .unwrap()
        .insert(crate::settings::HABITS_KEY.into(), "8;2".into());
    drop(harness);
    let harness = parts.start();
    assert_eq!(harness.app.settings().habits().unwrap(), moved);
    assert!(
        !harness
            .settings
            .0
            .lock()
            .unwrap()
            .contains_key(crate::settings::HABITS_KEY)
    );

    // An unreadable setting is dropped; the default stands until answered.
    let fresh = Parts::new();
    fresh
        .settings
        .0
        .lock()
        .unwrap()
        .insert(crate::settings::HABITS_KEY.into(), "x;9".into());
    let harness = fresh.start();
    assert_eq!(
        harness.app.settings().habits().unwrap(),
        crate::settings::TrainingHabits::default()
    );
    assert!(harness.settings.0.lock().unwrap().is_empty());
}

#[test]
fn training_habits_reach_another_device() {
    use myos_core::code::CodeSet;
    use myos_core::exercise::Modality;
    let parts = Parts::new();
    let phone = signed_in(&parts);
    let habits = crate::settings::TrainingHabits {
        modalities: CodeSet::default().with(Modality::Swimming),
        days_per_week: 2,
    };
    assert!(
        phone
            .app
            .settings()
            .set_habits(crate::settings::TrainingHabits {
                days_per_week: 0,
                ..habits
            })
            .is_err()
    );
    phone.app.settings().set_habits(habits).unwrap();
    assert!(matches!(round(&phone), Round::Synced { .. }));

    let other = Parts {
        server: parts.server.another_device(),
        secrets: std::sync::Arc::default(),
        settings: std::sync::Arc::default(),
        stores: std::sync::Arc::new(crate::fakes::TempStores::new()),
        clock: parts.clock,
    };
    let tablet = signed_in(&other);
    assert!(matches!(round(&tablet), Round::Synced { .. }));
    assert_eq!(tablet.app.settings().habits().unwrap(), habits);
}

#[test]
fn a_routine_day_reports_its_progress() {
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    let content = routine(50.0);
    let id = training.create_routine("Full body", &content).unwrap();
    let Screen::Ready(view) = training.routine(id) else {
        panic!("routine")
    };
    let version = view.routine.version;
    let item = content.days[0].blocks[0].items[0].clone();
    let day_id = content.days[0].id;
    let session = training.start_routine_day(version, day_id).unwrap();
    training
        .log_set(
            session,
            &SetRecord::new(item.exercise).with_lift(Mass::from_kg(50.0).unwrap(), 6),
            Some(item.id),
        )
        .unwrap();
    let today = harness.app.core.clock().today();
    let Screen::Ready(view) = training.session(session, today) else {
        panic!("session")
    };
    let plan = view.plan.unwrap();
    assert_eq!((plan.day_id, plan.days), (day_id, 1));
    assert_eq!((plan.items[0].done, plan.items[0].item.sets), (1, 3));
    assert_eq!((plan.done_sets(), plan.planned_sets()), (1, 3));
    assert_eq!(
        plan.item_for(item.exercise).map(|planned| planned.item.id),
        Some(item.id)
    );
    assert!(
        training
            .start_routine_day(version, myos_core::id::Id::generate())
            .is_err(),
        "a day the version does not have"
    );
}

#[test]
fn an_exercise_is_added_to_a_day_of_an_own_routine() {
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    let content = routine(50.0);
    let id = training.save_routine_edit(None, "A", &content).unwrap();
    let exercise = myos_core::exercise::ExerciseId::generate();
    let item = myos_core::routine::RoutineItem::new(exercise, 3);
    let version = training.add_to_routine(id, 0, item.clone()).unwrap();
    let Screen::Ready(view) = training.routine(id) else {
        panic!("routine")
    };
    assert_eq!(view.routine.version, version, "the next version");
    let last = view.routine.content.days[0].blocks.last().unwrap();
    assert_eq!(
        last.items,
        vec![item.clone()],
        "a block of its own, at the end"
    );
    assert!(
        training.add_to_routine(id, 3, item).is_err(),
        "a day the routine does not have"
    );
}

#[test]
fn the_routine_list_follows_the_day_last_trained() {
    use crate::training::RoutineOrigin;
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    let mut content = routine(50.0);
    let mut second = content.days[0].clone();
    second.id = myos_core::id::Id::generate();
    second.name = "B".into();
    second.blocks[0].items[0].id = myos_core::id::Id::generate();
    content.days.push(second);
    assert!(
        training.save_routine_edit(None, " ", &content).is_err(),
        "no name"
    );
    let id = training.save_routine_edit(None, "AB", &content).unwrap();
    let Screen::Ready(list) = training.routine_list() else {
        panic!("list")
    };
    assert_eq!(list.active, None, "never trained");
    let card = list.card(id).unwrap().clone();
    assert_eq!(
        (card.origin, card.days.len(), card.exercises),
        (RoutineOrigin::Own, 2, 2)
    );
    training
        .start_routine_day(card.version, card.days[0].id)
        .unwrap();
    let Screen::Ready(list) = training.routine_list() else {
        panic!("list")
    };
    let active = list.active.unwrap();
    assert_eq!((active.routine, active.next_day, active.week), (id, 1, 1));
    assert_eq!(list.card(id).unwrap().sessions, 1);

    // Renaming alone keeps the version; changed content adds one.
    training
        .save_routine_edit(Some(id), "AB 2", &content)
        .unwrap();
    let Screen::Ready(view) = training.routine(id) else {
        panic!("routine")
    };
    assert_eq!(
        (view.routine.name.as_str(), view.routine.number),
        ("AB 2", 1)
    );
    content.days.pop();
    training
        .save_routine_edit(Some(id), "AB 2", &content)
        .unwrap();
    let Screen::Ready(view) = training.routine(id) else {
        panic!("routine")
    };
    assert_eq!(view.routine.number, 2);
}

#[test]
fn without_a_catalog_there_is_no_starter_routine() {
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    assert_eq!(training.starter(), Screen::Empty(Empty::NoCatalog));
    assert!(training.create_starter("Starter", &|_| "A".into()).is_err());
    assert!(matches!(
        training.routines(),
        Screen::Empty(Empty::NothingYet)
    ));
}

#[test]
fn snoozing_into_the_past_is_refused() {
    let parts = Parts::new();
    let harness = parts.start();
    let now = harness.app.core.clock().now();
    let result = harness.app.insights().answer(
        Id::generate(),
        crate::insights::Reply::Snooze { until: now },
    );
    assert!(matches!(
        result,
        Err(AppError::Invalid {
            field: "snooze_until"
        })
    ));
    assert_eq!(
        harness.app.insights().suggestions(),
        Screen::Empty(Empty::NothingYet)
    );
    assert_eq!(harness.app.insights().evaluate_week().unwrap().created, 0);
}

#[test]
fn an_invitation_is_accepted_for_no_more_than_it_asked() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let consent = harness.app.consent();
    let asked = myos_api::links::LinkPreview {
        professional_id: Uuid::from_u128(77),
        professional_name: "Coach".into(),
        professional_kind: myos_api::orgs::ProfessionalKind::Trainer,
        org_name: None,
        categories: myos_api::GrantCategory::ALL.to_vec(),
        cycle_level: Some(CycleLevel::Limited),
        expires_at_ms: 0,
        suggested_name: None,
    };
    let training_only = myos_api::links::LinkPreview {
        categories: vec![myos_api::GrantCategory::Training],
        cycle_level: None,
        ..asked.clone()
    };
    assert!(
        matches!(
            consent.accept(
                "https://myos.example/i/invite-ok",
                &training_only,
                &[GrantChoice::of(myos_api::GrantCategory::Body)],
            ),
            Err(AppError::Invalid { field: "grants" })
        ),
        "nothing the invitation did not ask for"
    );
    assert!(
        consent
            .accept(
                "https://myos.example/i/invite-ok",
                &asked,
                &[GrantChoice::cycle(CycleLevel::Full)],
            )
            .is_err(),
        "no wider cycle access than asked"
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "one consent story end to end")]
fn accepting_an_invitation_and_deliveries_adds_them_here() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let consent = harness.app.consent();
    let asked = myos_api::links::LinkPreview {
        professional_id: Uuid::from_u128(77),
        professional_name: "Coach".into(),
        professional_kind: myos_api::orgs::ProfessionalKind::Trainer,
        org_name: None,
        categories: myos_api::GrantCategory::ALL.to_vec(),
        cycle_level: Some(CycleLevel::Limited),
        expires_at_ms: 0,
        suggested_name: None,
    };
    assert!(
        consent
            .accept("https://myos.example/i/invite-ok", &asked, &[])
            .is_err(),
        "something must be shared"
    );
    let mut choices = GrantChoice::everything();
    choices.push(GrantChoice::cycle(CycleLevel::Limited));
    let link = consent
        .accept("https://myos.example/i/invite-ok", &asked, &choices)
        .unwrap();
    assert_eq!(link.grants.len(), 5);
    let wrong = consent
        .accept("https://myos.example/i/expired", &asked, &choices)
        .unwrap_err();
    assert_eq!(wrong.user_error().id, ErrorId::InvalidLink);

    let me = harness.app.core.session.user().unwrap();
    let delivery = |kind, content: Vec<u8>| DeliveryInfo {
        deliver_at_ms: None,
        follow: false,
        id: Uuid::now_v7(),
        professional_id: Uuid::from_u128(77),
        client_id: me,
        kind,
        title: "From coach".into(),
        content: Bytes(content),
        about_entity: None,
        about_id: None,
        state: DeliveryState::Pending,
        created_at_ms: 0,
        answered_at_ms: None,
    };
    let routine_delivery = delivery(
        DeliveryKind::Routine,
        myos_store::transfer::routine_to_bytes(&routine(40.0)).unwrap(),
    );
    let phase = Phase {
        starts_on: jiff::civil::date(2027, 3, 8),
        ends_on: jiff::civil::date(2027, 3, 14),
        kind: PhaseKind::Deload,
        volume: Multiplier::from_basis_points(6_000).unwrap(),
        intensity: Multiplier::NEUTRAL,
    };
    let phases_delivery = delivery(
        DeliveryKind::Periodization,
        myos_store::transfer::phases_to_bytes(&[phase]).unwrap(),
    );
    harness.server.lock().unwrap().deliveries =
        vec![routine_delivery.clone(), phases_delivery.clone()];
    let slot = Observable::new(Remote::Idle);
    consent.load_deliveries(&slot);
    assert_eq!(slot.get().data().map(Vec::len), Some(2));

    let Applied::Routine(routine_id) = consent.accept_delivery(&routine_delivery).unwrap() else {
        panic!("routine");
    };
    let stored = harness
        .app
        .core
        .db
        .read("r", |store| store.routine(routine_id))
        .unwrap();
    assert_eq!(
        (stored.name.as_str(), stored.follow),
        ("From coach", FollowMode::Copy)
    );
    let Screen::Ready(list) = harness.app.training().routine_list() else {
        panic!("list");
    };
    assert_eq!(
        list.card(routine_id)
            .and_then(|card| card.owner_name.as_deref()),
        Some("Coach"),
        "the professional's name from the link is kept with the routine"
    );
    assert_eq!(
        consent.accept_delivery(&phases_delivery).unwrap(),
        Applied::Periodization(1)
    );
    let plan_delivery = delivery(
        DeliveryKind::NutritionPlan,
        myos_store::transfer::plan_to_bytes(&myos_core::nutrition::PlanContent::default()).unwrap(),
    );
    assert!(matches!(
        consent.accept_delivery(&plan_delivery).unwrap(),
        Applied::NutritionPlan(_)
    ));
    let Screen::Ready(plan) = harness.app.diet().plan_view() else {
        panic!("the accepted plan is in force");
    };
    assert_eq!(
        plan.plan.owner,
        crate::diet::PlanOwner::Professional {
            name: Some("Coach".into())
        },
        "the professional's name from the link is kept with the plan"
    );
    assert_eq!(harness.server.lock().unwrap().accepted.len(), 3);
    let garbage = delivery(DeliveryKind::Routine, vec![0xff, 0xff]);
    assert!(matches!(
        consent.accept_delivery(&garbage),
        Err(AppError::Unreadable { .. })
    ));
}

#[test]
fn followed_shares_take_new_versions() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let token = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        [3_u8; 16],
    );
    let share = |version: u128, load: f64| RedeemedShare {
        share_id: Uuid::from_u128(10),
        routine_name: "Push pull".into(),
        mode: WireMode::Follow,
        includes_loads: true,
        version_id: Uuid::from_u128(version),
        content: Bytes(myos_store::transfer::routine_to_bytes(&routine(load)).unwrap()),
    };
    harness
        .server
        .lock()
        .unwrap()
        .shares
        .insert(token.clone(), share(1, 40.0));
    let sharing = harness.app.sharing();
    let received = sharing
        .redeem(&format!("https://myos.example/r/{token}"))
        .unwrap();
    assert!(received.follows);
    assert_eq!(sharing.update_followed().unwrap(), 0, "same version");
    harness
        .server
        .lock()
        .unwrap()
        .shares
        .insert(token, share(2, 45.0));
    assert_eq!(sharing.update_followed().unwrap(), 1);
    let stored = harness
        .app
        .core
        .db
        .read("r", |store| store.routine(received.routine))
        .unwrap();
    assert_eq!(stored.number, 2);
    harness.server.lock().unwrap().shares.clear();
    assert_eq!(
        sharing.update_followed().unwrap(),
        0,
        "a revoked share is let go"
    );
    assert_eq!(
        harness.settings.0.lock().unwrap()[crate::sharing::FOLLOWED_KEY],
        ""
    );

    let own = harness
        .app
        .training()
        .create_routine("Mine", &routine(30.0))
        .unwrap();
    let link = sharing
        .create(
            own,
            myos_core::routine::ShareMode::Copy,
            false,
            None,
            "https://myos.example/r/",
        )
        .unwrap();
    assert_eq!(link.url, link.qr_payload);
    assert!(crate::sharing::parse_link(&link.url).is_some());
    assert_eq!(sharing.shares(own).data().map(Vec::len), Some(1));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one client copy, every read and send of the panel"
)]
fn the_professional_reads_a_clients_rows_through_an_in_memory_copy() {
    let parts = Parts::new();
    let client = signed_in(&parts);
    let core = &client.app.core;
    let today = core.clock().today();
    client.app.body().record(&weigh_in(75_000, today)).unwrap();
    // A routine planned for today's weekday, half of it done today.
    let training = client.app.training();
    let mut content = routine(50.0);
    content.days[0].weekdays = myos_core::routine::Weekdays::default().with(today.weekday());
    let routine_id = training.create_routine("Fuerza", &content).unwrap();
    let Screen::Ready(view) = training.routine(routine_id) else {
        panic!("routine")
    };
    let item = content.days[0].blocks[0].items[0].clone();
    let session = training
        .start_routine_day(view.routine.version, content.days[0].id)
        .unwrap();
    training
        .log_set(
            session,
            &SetRecord::new(item.exercise).with_lift(Mass::from_kg(50.0).unwrap(), 6),
            Some(item.id),
        )
        .unwrap();
    let mut store = core.db.open_secondary().unwrap();
    let mut api = core.session.fork().unwrap();
    assert!(matches!(
        run_round(
            &core.session,
            &mut api,
            &mut store,
            core.session.user().unwrap()
        ),
        Round::Synced { .. }
    ));
    let client_id = core.session.user().unwrap();

    // The same fake server answers the professional with those rows.
    let entry = |categories: &[GrantCategory]| myos_api::links::ClientEntry {
        resolved: Vec::new(),
        team: Vec::new(),
        link: myos_api::links::LinkInfo {
            archived: false,
            client_name: None,
            requests: Vec::new(),
            id: Uuid::now_v7(),
            client_id,
            professional_id: Uuid::from_u128(77),
            professional_name: None,
            org_id: None,
            org_name: None,
            created_at_ms: 0,
            ended_at_ms: None,
            grants: categories
                .iter()
                .map(|category| myos_api::links::GrantInfo {
                    id: Uuid::now_v7(),
                    category: *category,
                    cycle_level: None,
                    data_from_day: None,
                    expires_at_ms: None,
                    granted_at_ms: 0,
                    revoked_at_ms: None,
                })
                .collect(),
        },
        summary: None,
    };
    client.server.lock().unwrap().clients = vec![entry(&[GrantCategory::Body])];
    let pro = client.app.pro();
    let slot = Observable::new(Remote::Idle);
    pro.load_client(client_id, &slot);
    let detail = slot.get().data().cloned().unwrap();
    assert_eq!(detail.weight.map(|points| points.len()), Some(1));
    assert!(detail.sessions.is_none(), "training not shared");

    // A revoked category is read again from scratch.
    client.server.lock().unwrap().clients = vec![entry(&[GrantCategory::Training])];
    pro.load_client(client_id, &slot);
    let detail = slot.get().data().cloned().unwrap();
    assert!(detail.weight.is_none());
    assert_eq!(detail.sessions.map(|sessions| sessions.len()), Some(1));
    // Plan vs. done: the routine's day today, one set of three.
    let grid = detail.grid.expect("training shared");
    assert_eq!(grid.routine.as_deref(), Some("Fuerza"));
    assert!(grid.plans_weekdays);
    let weekday = usize::try_from(today.weekday().to_monday_zero_offset()).unwrap();
    assert_eq!(
        grid.weeks.last().map(|week| week[weekday]),
        Some(crate::pro::DayMark::Partial)
    );
    assert!(detail.advice.is_some());

    // A report asks only for what the client shares.
    client.server.lock().unwrap().profile = Some(myos_api::orgs::ProfessionalProfile {
        display_name: "Coach".into(),
        kind: myos_api::orgs::ProfessionalKind::Trainer,
    });
    let period = DaySpan::new(
        today.checked_sub(jiff::Span::new().days(27)).unwrap(),
        today,
    )
    .unwrap();
    assert!(matches!(
        pro.compose_report(client_id, &[ReportPart::Body], period, Vec::new()),
        Err(AppError::Invalid { field: "sections" })
    ));
    let report = pro
        .compose_report(
            client_id,
            &[ReportPart::Adherence, ReportPart::Strength],
            period,
            vec![myos_api::report::ReportComment {
                heading: "Lo que vimos".into(),
                body: "Bien.".into(),
            }],
        )
        .unwrap();
    assert_eq!(report.professional_name, "Coach");
    assert!(matches!(
        report.sections[0],
        myos_api::report::ReportSection::Adherence {
            sessions: 1,
            planned_days: Some(_),
            ..
        }
    ));
    pro.send_report(client_id, "Informe".into(), &report)
        .unwrap();

    // The professional's own routine goes to the client, following its
    // changes, from tomorrow.
    let own = training
        .create_routine("Plantilla", &routine(60.0))
        .unwrap();
    let tomorrow = today.tomorrow().unwrap();
    let assigned = pro
        .assign_routine(own, &[client_id], Delivery::Follow, Some(tomorrow))
        .unwrap();
    let sent = assigned[0].1.as_ref().unwrap();
    assert!(sent.follow);
    assert_eq!(sent.about_id, Some(own.uuid()));
    assert!(sent.deliver_at_ms.unwrap() > core.clock().now_ms());
    assert_eq!(
        crate::pro::routine_reach(std::slice::from_ref(sent), own),
        crate::pro::RoutineReach {
            clients: 1,
            following: 1
        }
    );
    let kinds: Vec<_> = client
        .server
        .lock()
        .unwrap()
        .sent
        .iter()
        .map(|(_, request)| request.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            myos_api::deliveries::DeliveryKind::Report,
            myos_api::deliveries::DeliveryKind::Routine
        ]
    );

    // An imported file is mailed as asked.
    let file = crate::pro::invites::parse(b"name,email\nAna,ana@example.com\n").unwrap();
    let mailed = pro
        .email_invites(&file.rows, vec![GrantCategory::Training], None, None)
        .unwrap();
    assert_eq!(mailed.results.len(), 1);

    let cards = Observable::new(Remote::Idle);
    pro.load_clients(&cards);
    assert_eq!(cards.get().data().map(Vec::len), Some(1));
}

#[test]
fn only_a_full_cycle_grant_shows_the_forecast_and_fertile_window() {
    use jiff::ToSpan;
    use myos_core::cycle::{CycleSettings, FertileOutlook, Period, Toggle};

    let parts = Parts::new();
    let client = signed_in(&parts);
    let core = &client.app.core;
    let today = core.clock().today();
    client
        .app
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1995),
            sex: Some(Sex::Female),
            height: None,
            max_heart_rate: None,
            resting_heart_rate: None,
            somatotype: None,
        })
        .unwrap();
    let wellbeing = client.app.wellbeing();
    wellbeing
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            ..CycleSettings::default()
        })
        .unwrap();
    for weeks_ago in [12_i64, 8, 4, 0] {
        let start = today.checked_sub((weeks_ago * 7 + 2).days()).unwrap();
        wellbeing.record_period(&Period::starting(start)).unwrap();
    }
    let Screen::Ready(view) = wellbeing.cycle() else {
        panic!("cycle")
    };
    let FertileOutlook::Estimate(own) = view.fertile else {
        panic!("estimate: {:?}", view.fertile)
    };
    assert!(own.estimate);

    let mut store = core.db.open_secondary().unwrap();
    let mut api = core.session.fork().unwrap();
    let client_id = core.session.user().unwrap();
    assert!(matches!(
        run_round(&core.session, &mut api, &mut store, client_id),
        Round::Synced { .. }
    ));
    let entry = |level| myos_api::links::ClientEntry {
        resolved: Vec::new(),
        team: Vec::new(),
        link: myos_api::links::LinkInfo {
            archived: false,
            client_name: None,
            requests: Vec::new(),
            id: Uuid::now_v7(),
            client_id,
            professional_id: Uuid::from_u128(77),
            professional_name: None,
            org_id: None,
            org_name: None,
            created_at_ms: 0,
            ended_at_ms: None,
            grants: vec![myos_api::links::GrantInfo {
                id: Uuid::now_v7(),
                category: GrantCategory::Cycle,
                cycle_level: Some(level),
                data_from_day: None,
                expires_at_ms: None,
                granted_at_ms: 0,
                revoked_at_ms: None,
            }],
        },
        summary: None,
    };
    let pro = client.app.pro();
    let slot = Observable::new(Remote::Idle);
    client.server.lock().unwrap().clients = vec![entry(CycleLevel::Limited)];
    pro.load_client(client_id, &slot);
    let detail = slot.get().data().cloned().unwrap();
    assert!(detail.cycle.is_some(), "day status");
    assert_eq!(
        detail.cycle_forecast, None,
        "limited: no dates, no estimate"
    );

    client.server.lock().unwrap().clients = vec![entry(CycleLevel::Full)];
    pro.load_client(client_id, &slot);
    let detail = slot.get().data().cloned().unwrap();
    let forecast = detail.cycle_forecast.expect("full: forecast");
    assert_eq!(forecast.fertile(), FertileOutlook::Estimate(own));
}

#[test]
fn health_imports_are_incremental_and_idempotent() {
    let parts = Parts::new();
    let harness = parts.start();
    let at = |text: &str| text.parse::<jiff::Timestamp>().unwrap().as_millisecond();
    let mass = HealthRecord {
        id: "m1".into(),
        own: false,
        zone_offset_seconds: Some(0),
        data: HealthData::BodyMass {
            at_ms: at("2027-03-02T07:00:00Z"),
            grams: 80_500,
        },
    };
    let mine = HealthRecord {
        own: true,
        id: "m2".into(),
        ..mass.clone()
    };
    let sleep = HealthRecord {
        id: "s1".into(),
        own: false,
        zone_offset_seconds: Some(0),
        data: HealthData::Sleep {
            start_ms: at("2027-03-01T23:00:00Z"),
            end_ms: at("2027-03-02T07:00:00Z"),
            asleep_ms: Some(7 * 3_600_000),
        },
    };
    let period = HealthRecord {
        id: "p1".into(),
        own: false,
        zone_offset_seconds: Some(0),
        data: HealthData::MenstrualPeriod {
            start_ms: at("2027-02-20T00:00:00Z"),
            end_ms: at("2027-02-24T00:00:00Z"),
        },
    };
    let page = |changes, anchor: u8| {
        Ok(ChangesPage {
            changes,
            anchor: vec![anchor],
            has_more: false,
        })
    };
    {
        let mut pages = harness.health.pages.lock().unwrap();
        pages.insert(
            HealthKind::BodyMass,
            vec![page(
                vec![
                    HealthChange::Upserted(mass.clone()),
                    HealthChange::Upserted(mine),
                ],
                1,
            )],
        );
        pages.insert(
            HealthKind::Sleep,
            vec![page(vec![HealthChange::Upserted(sleep)], 1)],
        );
        pages.insert(
            HealthKind::MenstrualPeriod,
            vec![page(vec![HealthChange::Upserted(period)], 1)],
        );
    }
    let summary = harness.app.health().import().unwrap();
    assert_eq!(
        (summary.measurements, summary.nights, summary.cycle_days),
        (1, 1, 0)
    );
    assert_eq!(summary.skipped, 1, "own record");
    let check_in = harness
        .app
        .wellbeing()
        .check_in(jiff::civil::date(2027, 3, 2));
    assert_eq!(
        check_in.data().unwrap().check_in.as_ref().unwrap().sleep,
        Some(Duration::from_secs(7 * 3600))
    );

    // Anchor expired: everything again, nothing doubled.
    harness.health.pages.lock().unwrap().insert(
        HealthKind::BodyMass,
        vec![
            Err(HealthError::AnchorExpired),
            page(vec![HealthChange::Upserted(mass)], 2),
        ],
    );
    let again = harness.app.health().import().unwrap();
    assert_eq!((again.measurements, again.duplicates), (0, 1));
    let anchors = harness.health.anchors_seen.lock().unwrap().clone();
    assert!(
        anchors.contains(&(HealthKind::BodyMass, Some(vec![1]))),
        "resumed from the stored anchor"
    );
    assert!(
        anchors.contains(&(HealthKind::BodyMass, None)),
        "read from the start after expiry"
    );
}

#[test]
fn connecting_health_needs_something_granted() {
    let parts = Parts::new();
    let harness = parts.start();
    let health = harness.app.health();
    *harness.health.refused.lock().unwrap() = true;
    assert!(matches!(
        health.connect(),
        Err(AppError::Platform(
            crate::error::PlatformError::Denied { .. }
        ))
    ));
    assert!(harness.health.anchors_seen.lock().unwrap().is_empty());
    assert!(!health.connected().unwrap());
    *harness.health.refused.lock().unwrap() = false;
    assert!(!health.connected().unwrap(), "allowed, nothing read yet");
    health.connect().unwrap();
    assert!(health.connected().unwrap());
    // Taken back in the store's settings.
    *harness.health.refused.lock().unwrap() = true;
    assert!(!health.connected().unwrap());
}

#[test]
fn reminders_schedule_two_weeks_and_follow_permission() {
    let parts = Parts::new();
    let harness = parts.start();
    let reminders = harness.app.reminders();
    let id = reminders
        .add(&Reminder {
            kind: ReminderKind::WeighIn,
            schedule: Schedule::Daily(jiff::civil::time(7, 30, 0, 0)),
            enabled: true,
        })
        .unwrap();
    let reminders_scheduled = || {
        harness
            .notifier
            .scheduled
            .lock()
            .unwrap()
            .iter()
            .filter(|n| n.id.starts_with("reminder:"))
            .count()
    };
    assert_eq!(reminders_scheduled(), 14);
    reminders.delete(id).unwrap();
    assert_eq!(reminders_scheduled(), 0);
    *harness.notifier.denied.lock().unwrap() = true;
    assert!(matches!(reminders.view(), Screen::Empty(Empty::NothingYet)));
}

#[test]
fn the_morning_check_in_is_offered_once_and_not_asked_twice_a_day() {
    use crate::platform::NotificationPermission;
    use crate::platform::Topic;
    use crate::reminders::MORNING_CHECK_IN;
    use myos_core::wellbeing::{DailyCheckIn, Score};
    let parts = Parts::new();
    let harness = parts.start();
    let reminders = harness.app.reminders();
    let today = harness.app.today();
    let offset = jiff::tz::Offset::from_seconds(i32::from(harness.app.offset_min()) * 60).unwrap();
    let days = || {
        harness
            .notifier
            .scheduled
            .lock()
            .unwrap()
            .iter()
            .filter(|n| n.topic == Topic::Reminder(ReminderKind::CheckIn))
            .map(|n| offset.to_datetime(n.at).date())
            .collect::<Vec<_>>()
    };

    // Refused: nothing is added, and it can still be offered.
    *harness.notifier.denied.lock().unwrap() = true;
    assert!(reminders.offers_check_in().unwrap());
    assert_eq!(
        reminders.remind_check_in().unwrap(),
        NotificationPermission::Denied
    );
    assert!(!reminders.reminds_check_in().unwrap());
    assert!(reminders.offers_check_in().unwrap());

    *harness.notifier.denied.lock().unwrap() = false;
    reminders.remind_check_in().unwrap();
    assert!(reminders.reminds_check_in().unwrap());
    assert!(!reminders.offers_check_in().unwrap());
    let (id, reminder) = reminders.view().data().unwrap().reminders[0].clone();
    assert_eq!(reminder.schedule, Schedule::Daily(MORNING_CHECK_IN));

    // Moved to the last minute of the day and paused; turning it on again
    // keeps the time.
    let late = Reminder {
        schedule: Schedule::Daily(jiff::civil::time(23, 59, 0, 0)),
        enabled: false,
        ..reminder
    };
    reminders.update(id, &late).unwrap();
    assert!(!reminders.offers_check_in().unwrap(), "paused on purpose");
    reminders.remind_check_in().unwrap();
    let view = reminders.view();
    assert_eq!(
        view.data().unwrap().reminders,
        [(
            id,
            Reminder {
                enabled: true,
                ..late
            }
        )]
    );
    assert_eq!(days().first(), Some(&today));

    // Answered: today stays quiet, tomorrow asks. Cleared: today asks.
    let wellbeing = harness.app.wellbeing();
    let mut check_in = DailyCheckIn::new(today);
    check_in.energy = Score::new(4);
    wellbeing.save_check_in(&check_in).unwrap();
    assert_eq!(days().first(), Some(&today.tomorrow().unwrap()));
    wellbeing.delete_check_in(today).unwrap();
    assert_eq!(days().first(), Some(&today));

    // Declined after deleting it: not offered again.
    reminders.delete(id).unwrap();
    assert!(reminders.offers_check_in().unwrap());
    reminders.decline_check_in().unwrap();
    assert!(!reminders.offers_check_in().unwrap());
}

#[test]
fn a_finished_session_asks_how_it_felt_until_it_is_answered() {
    use crate::platform::{LocalDestination, Topic};
    use crate::settings::DeviceToggle;
    use myos_core::session::Feeling;
    let parts = Parts::new();
    let harness = parts.start();
    let training = harness.app.training();
    let day = harness.app.today();
    let asked = || {
        harness
            .notifier
            .scheduled
            .lock()
            .unwrap()
            .iter()
            .filter(|n| matches!(n.topic, Topic::SessionFeeling { .. }))
            .cloned()
            .collect::<Vec<_>>()
    };
    let empty = training.start_session().unwrap();
    training.end_session(empty).unwrap();
    assert_eq!(asked(), [], "nothing was logged");
    training.delete_session(empty).unwrap();

    let session = training.start_session().unwrap();
    let set = SetRecord::new(Id::generate()).with_lift(Mass::from_kg(60.0).unwrap(), 8);
    training.log_set(session, &set, None).unwrap();
    assert_eq!(asked(), [], "still training");
    training.end_session(session).unwrap();
    let [question] = asked().try_into().unwrap();
    assert!(question.at > harness.app.now());
    let destination = question.topic.destination().unwrap();
    assert_eq!(destination, LocalDestination::Summary { session, day });
    assert_eq!(
        LocalDestination::parse(&destination.url()),
        Some(destination)
    );

    training.set_feeling(session, Some(Feeling::Hard)).unwrap();
    assert_eq!(asked(), [], "answered");
    training.set_feeling(session, None).unwrap();
    assert_eq!(asked().len(), 1, "cleared");

    let settings = harness.app.settings();
    settings
        .set_toggle(DeviceToggle::FeelingReminder, false)
        .unwrap();
    harness.app.reminders().reschedule().unwrap();
    assert_eq!(asked(), [], "switched off");
    settings
        .set_toggle(DeviceToggle::FeelingReminder, true)
        .unwrap();
    harness.app.reminders().reschedule().unwrap();
    assert_eq!(asked().len(), 1);
    training.delete_session(session).unwrap();
    assert_eq!(asked(), [], "deleted");
}

#[test]
fn passing_an_onboarding_step_tells_screens_to_read_again() {
    let parts = Parts::new();
    let harness = parts.start();
    let changes = harness.app.changes();
    let before = changes.get();
    harness
        .app
        .settings()
        .pass_step(OnboardingStep::Connect)
        .unwrap();
    assert_ne!(changes.get(), before);
}

#[test]
fn an_account_onboarded_before_skips_onboarding_once_its_goal_is_here() {
    use myos_core::profile::{Goal, GoalPeriod, Level};
    let parts = Parts::new();
    let harness = parts.start();
    let settings = harness.app.settings();
    let goal = GoalPeriod {
        from: harness.app.today(),
        goal: Goal::Hypertrophy,
        level: Level::Intermediate,
    };
    settings.set_goal(goal).unwrap();
    assert!(
        !settings.adopt_account_onboarding().unwrap(),
        "signed out: onboarding stays"
    );
    assert_eq!(
        settings.onboarding().unwrap().next,
        Some(OnboardingStep::Welcome)
    );
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let settings = harness.app.settings();
    assert!(
        !settings.adopt_account_onboarding().unwrap(),
        "no goal yet (nothing synced down): onboarding stays"
    );
    settings.set_goal(goal).unwrap();
    assert!(settings.adopt_account_onboarding().unwrap(), "adopted");
    assert_eq!(settings.onboarding().unwrap().next, None, "done");
    assert!(
        !settings.adopt_account_onboarding().unwrap(),
        "once done, nothing more to do"
    );
}

#[test]
fn onboarding_walks_the_steps_and_profiles_are_checked() {
    let parts = Parts::new();
    let harness = parts.start();
    let settings = harness.app.settings();
    assert_eq!(
        settings.onboarding().unwrap().next,
        Some(OnboardingStep::Welcome)
    );
    for step in OnboardingStep::ALL {
        settings.pass_step(step).unwrap();
    }
    assert_eq!(settings.onboarding().unwrap().next, None);
    let too_young = Profile {
        birth_year: Some(2020),
        sex: Some(Sex::Female),
        height: None,
        max_heart_rate: None,
        resting_heart_rate: None,
        somatotype: None,
    };
    assert!(matches!(
        settings.set_profile(&too_young),
        Err(AppError::Invalid { field: "profile" })
    ));
    let Screen::Ready(view) = settings.view() else {
        panic!("settings")
    };
    assert_eq!(view.units, crate::quantity::Units::default());
}

#[test]
fn ranges_follow_the_goal_and_take_the_users_own() {
    use myos_core::muscle::Muscle;
    use myos_core::profile::{Goal, GoalPeriod, Level};
    use myos_core::ranges::{OverrideAuthor, RangeSource, VolumeRange};
    let parts = Parts::new();
    let harness = parts.start();
    let settings = harness.app.settings();
    assert_eq!(settings.ranges(), Screen::Empty(Empty::NoGoal));
    assert_eq!(settings.reset_ranges().unwrap(), 0, "nothing to reset");
    settings
        .set_goal(GoalPeriod {
            from: harness.app.today(),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
        })
        .unwrap();
    let Screen::Ready(view) = settings.ranges() else {
        panic!("ranges")
    };
    assert_eq!(view.rows.len(), Muscle::ALL.len());
    assert_eq!(view.set_by_user(), 0);
    let chest = |view: &crate::settings::RangesView| {
        view.rows
            .iter()
            .find(|row| row.muscle == Muscle::Chest)
            .cloned()
            .unwrap()
    };
    let reference = chest(&view).reference;
    assert_eq!(chest(&view).range, reference);
    let mine = VolumeRange::from_milli(8_000, 12_000, 16_000).unwrap();
    settings.set_range(Muscle::Chest, mine).unwrap();
    let Screen::Ready(view) = settings.ranges() else {
        panic!("ranges")
    };
    assert_eq!(chest(&view).range, mine);
    assert_eq!(chest(&view).reference, reference);
    assert_eq!(
        chest(&view).source,
        RangeSource::Override(OverrideAuthor::User)
    );
    assert_eq!(view.set_by_user(), 1);
    settings.reset_range(Muscle::Chest).unwrap();
    let Screen::Ready(view) = settings.ranges() else {
        panic!("ranges")
    };
    assert_eq!(chest(&view).range, reference);
    settings.set_range(Muscle::Chest, mine).unwrap();
    settings.set_range(Muscle::Calves, mine).unwrap();
    assert_eq!(settings.reset_ranges().unwrap(), 2);
    let Screen::Ready(view) = settings.ranges() else {
        panic!("ranges")
    };
    assert_eq!(view.set_by_user(), 0);
}

#[test]
fn the_panel_density_is_kept_on_the_device_with_pinned_codes() {
    use crate::settings::PanelDensity;
    let parts = Parts::new();
    let harness = parts.start();
    let settings = harness.app.settings();
    assert_eq!(settings.panel_density().unwrap(), PanelDensity::Comfortable);
    settings.set_panel_density(PanelDensity::Compact).unwrap();
    assert_eq!(settings.panel_density().unwrap(), PanelDensity::Compact);
    assert_eq!(
        harness
            .app
            .core
            .platform
            .settings
            .get("panel-density")
            .unwrap()
            .as_deref(),
        Some("compact"),
        "the stored code is pinned"
    );
    harness
        .app
        .core
        .platform
        .settings
        .set("panel-density", "roomy")
        .unwrap();
    assert_eq!(
        settings.panel_density().unwrap(),
        PanelDensity::Comfortable,
        "an unknown code reads as the default"
    );
}

#[test]
fn device_toggles_start_on_and_recalibrating_opens_one_phase() {
    use crate::settings::DeviceToggle;
    let parts = Parts::new();
    let harness = parts.start();
    let settings = harness.app.settings();
    assert!(settings.toggle(DeviceToggle::Haptics).unwrap());
    assert!(settings.toggle(DeviceToggle::RestAlarm).unwrap());
    settings.set_toggle(DeviceToggle::Haptics, false).unwrap();
    assert!(!settings.toggle(DeviceToggle::Haptics).unwrap());
    assert!(settings.toggle(DeviceToggle::RestAlarm).unwrap(), "apart");
    assert!(settings.recalibrate().unwrap(), "a calibration phase opens");
    assert!(!settings.recalibrate().unwrap(), "not twice");
    assert_eq!(
        harness.app.wellbeing().cycle_settings().unwrap(),
        myos_core::cycle::CycleSettings::default()
    );
    assert_eq!(harness.app.catalog().sources().unwrap(), Vec::new());
}

#[test]
fn server_reads_go_offline_with_the_last_answer() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let slot = Observable::new(Remote::Idle);
    harness.app.consent().load_links(&slot);
    assert!(matches!(slot.get(), Remote::Ready { .. }));
    harness
        .app
        .load(&slot, |_| Err(AppError::api("links", offline())));
    assert!(matches!(
        slot.get(),
        Remote::Offline {
            previous: Some(_),
            ..
        }
    ));
    let signed_out = parts.start();
    let action = Observable::new(Action::Idle);
    signed_out
        .app
        .sign_out(false, crate::LocalData::Erase, &action);
    let fresh = Observable::new(Remote::<Vec<myos_api::links::LinkInfo>>::Idle);
    signed_out.app.consent().load_links(&fresh);
    assert_eq!(fresh.get(), Remote::SignInRequired);
}

#[test]
fn scheduling_deletion_shows_the_date_and_summaries_publish() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let account = harness.app.account();
    assert_eq!(account.schedule_deletion().unwrap().due_at_ms, 42);
    assert!(
        matches!(harness.app.auth_state().get(), AuthState::SignedIn(view) if view.deletion_due_at_ms == Some(42))
    );
    account.publish_summary().unwrap();
    let summary = harness.server.lock().unwrap().summaries[0].clone();
    assert_eq!(summary.last_session_day, None);
    assert_eq!(
        summary.adherence_weeks,
        vec![None; 8],
        "eight weeks, none followed"
    );
    assert!(
        summary.map.iter().all(|cell| cell.level == 0),
        "an untrained week's map"
    );
    let dest = harness.stores.dir.join("export.myos");
    assert!(matches!(
        account.export_local(&dest, "short"),
        Err(AppError::Invalid {
            field: "passphrase"
        })
    ));
    let bytes = account
        .export_local(&dest, "a long enough passphrase")
        .unwrap();
    assert_eq!(bytes, std::fs::metadata(&dest).unwrap().len());
    assert_eq!(account.last_export().unwrap(), None);
    account
        .record_export(crate::data_export::ExportKind::Encrypted, bytes)
        .unwrap();
    let last = account.last_export().unwrap().expect("recorded");
    assert_eq!(last.kind, crate::data_export::ExportKind::Encrypted);
    assert_eq!(last.bytes, bytes);
}

#[test]
fn events_propose_a_taper_and_the_plan_shows_it() {
    use crate::plan::{PhaseTime, TodayFocus};
    use myos_core::plan::{Event, EventKind, EventPriority};
    let parts = Parts::new();
    let harness = parts.start();
    let plan = harness.app.plan();
    assert_eq!(plan.overview(), Screen::Empty(Empty::NothingYet));
    let today = harness.app.today();
    let fight = Event {
        on: today.checked_add(jiff::Span::new().weeks(9)).unwrap(),
        ends_on: None,
        kind: EventKind::Fight,
        priority: EventPriority::High,
        name: " Pelea amateur ".into(),
    };
    let proposal = plan.propose(None, &fight, 7);
    let taper = *proposal.key_phase().unwrap();
    assert_eq!(taper.kind, PhaseKind::Taper);
    assert_eq!(
        taper.starts_on,
        fight.on.checked_sub(jiff::Span::new().days(7)).unwrap()
    );
    assert_eq!(proposal.phases[0].starts_on, today);
    let past = Event {
        on: today.yesterday().unwrap(),
        ..fight.clone()
    };
    assert!(
        plan.save_event(None, &past, &[]).is_err(),
        "a new event in the past"
    );
    let id = plan.save_event(None, &fight, &proposal.phases).unwrap();
    let Screen::Ready(view) = plan.overview() else {
        panic!("plan");
    };
    assert_eq!(view.events[0].event.name, "Pelea amateur");
    assert_eq!(view.target.as_ref().map(|row| row.id), Some(id));
    assert_eq!(view.proposals, [], "the taper is planned");
    assert_eq!(view.current.kind, PhaseKind::Accumulation);
    assert_eq!((view.current.week, view.current.weeks), (1, Some(4)));
    assert_eq!(view.phases[0].time, PhaseTime::Current);
    assert_eq!(view.next.map(|row| row.phase.kind), Some(PhaseKind::Deload));

    // A trip with nothing planned for it is proposed as maintenance.
    let trip = Event {
        on: today.checked_add(jiff::Span::new().weeks(20)).unwrap(),
        ends_on: Some(today.checked_add(jiff::Span::new().weeks(21)).unwrap()),
        kind: EventKind::Travel,
        priority: EventPriority::Medium,
        name: "Viaje".into(),
    };
    plan.save_event(None, &trip, &[]).unwrap();
    let Screen::Ready(view) = plan.overview() else {
        panic!("plan");
    };
    assert_eq!(view.proposals.len(), 1);
    assert_eq!(
        view.proposals[0].key_phase().map(|phase| phase.kind),
        Some(PhaseKind::Maintenance)
    );
    assert_eq!(plan.accept_proposal(&view.proposals[0]).unwrap(), 1);

    // A deload today: Hoy leads with the reduced week.
    assert_eq!(plan.today_focus(), Screen::Ready(TodayFocus::Normal));
    let current = view.current.id.unwrap();
    plan.update_phase(
        current,
        Phase {
            kind: PhaseKind::Deload,
            ..view.phases[0].phase
        },
    )
    .unwrap();
    let Screen::Ready(TodayFocus::Reduced(week)) = plan.today_focus() else {
        panic!("reduced week");
    };
    assert_eq!(
        (week.kind, week.volume.basis_points(), week.day),
        (PhaseKind::Deload, 5_000, None)
    );

    // A calibration phase leads, and skipping it gives the day back.
    plan.add_phase(Phase {
        starts_on: today,
        ends_on: today.checked_add(jiff::Span::new().days(13)).unwrap(),
        kind: PhaseKind::Calibration,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    })
    .unwrap();
    let Screen::Ready(TodayFocus::Calibration(week)) = plan.today_focus() else {
        panic!("calibration");
    };
    assert_eq!((week.week, week.weeks, week.tests.len()), (1, 2, 0));
    plan.skip_calibration().unwrap();
    assert!(matches!(
        plan.today_focus(),
        Screen::Ready(TodayFocus::Reduced(_))
    ));
    assert!(plan.skip_calibration().is_err(), "nothing left to skip");
    plan.delete_event(id).unwrap();
}

#[test]
fn a_professional_routine_leads_hoy_and_deload_weeks_halve_its_sets() {
    use crate::plan::TodayFocus;
    let parts = Parts::new();
    let harness = parts.start();
    let content = routine(40.0);
    let routine_id = harness
        .app
        .core
        .db
        .write("receive", |store| {
            store.receive_delivered_routine(
                "Fuerza 4 días",
                Uuid::from_u128(77),
                Some("Martina"),
                Id::generate(),
                &content,
            )
        })
        .unwrap();
    let plan = harness.app.plan();
    let Screen::Ready(TodayFocus::Professional(day)) = plan.today_focus() else {
        panic!("professional day");
    };
    assert_eq!(
        (
            day.routine,
            day.owner_name.as_deref(),
            day.index,
            day.items[0].sets
        ),
        (routine_id, Some("Martina"), 0, 3)
    );
    let today = harness.app.today();
    plan.add_phase(Phase {
        starts_on: today,
        ends_on: today.checked_add(jiff::Span::new().days(6)).unwrap(),
        kind: PhaseKind::Deload,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    })
    .unwrap();
    let Screen::Ready(TodayFocus::Reduced(week)) = plan.today_focus() else {
        panic!("reduced week");
    };
    let day = week.day.unwrap();
    assert_eq!((day.items[0].sets, day.items[0].full_sets), (2, Some(3)));
    // The started day plans the reduced sets.
    let training = harness.app.training();
    let session = training.start_routine_day(day.version, day.day).unwrap();
    let Screen::Ready(view) = training.session(session, today) else {
        panic!("session");
    };
    let planned = &view.plan.unwrap().items[0];
    assert_eq!((planned.item.sets, planned.full_sets), (2, Some(3)));
}

mod diet {
    use myos_core::diet::{
        CustomFood, FoodRef, Meal, MealContent, MealSlot, Nutrient, Nutrients, Portion,
        PortionSize, ProteinLevel,
    };
    use myos_core::nutrition::{
        DayKind, DayPlan, DayTargets, MealOutcome, PlanContent, PlanHeader, PlannedFood,
        PlannedMeal,
    };
    use myos_store::catalog::{FOOD_FACTS_SCHEMA, FOOD_FACTS_SCHEMA_VERSION, Reference};

    use super::*;
    use crate::diet::{BarcodeLookup, FoodSource, FrequentSource, MealRow, MealTitle, PlanOwner};

    const KJ: u64 = 4_184;

    fn egg() -> CustomFood {
        CustomFood {
            name: "Huevo entero".into(),
            brand: None,
            barcode: Some("77900011".into()),
            density: Nutrients::default()
                .with(Nutrient::Energy, 143 * KJ)
                .with(Nutrient::Protein, 12_600)
                .with(Nutrient::Carbohydrate, 700)
                .with(Nutrient::Fat, 9_500),
            portions: vec![Portion {
                label: "unidad".into(),
                grams_mg: 50_000,
            }],
        }
    }

    fn at(harness: &crate::fakes::Harness, hour: i8) -> (jiff::civil::Date, jiff::Timestamp) {
        let day = harness.app.today();
        let instant = jiff::tz::Offset::UTC
            .to_timestamp(day.at(hour, 0, 0, 0))
            .unwrap();
        (day, instant)
    }

    #[test]
    #[expect(clippy::too_many_lines, reason = "one logging story end to end")]
    fn a_quick_log_counts_as_an_estimate_and_detailed_meals_add_up() {
        let parts = Parts::new();
        let harness = parts.start();
        let diet = harness.app.diet();
        assert_eq!(
            diet.day_view(harness.app.today()),
            Screen::Empty(Empty::NothingYet)
        );
        let food = diet.create_food(&egg()).unwrap();
        let choice = diet
            .search_foods("huevo")
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(choice.source, FoodSource::Custom);
        assert_eq!(choice.food, FoodRef::Custom(food));
        let (portion, grams) = choice.default_amount();
        assert_eq!(
            portion.map(|portion| portion.label.as_str()),
            Some("unidad")
        );
        let item = choice.item(grams * 2, Some("unidad"));
        // Three breakfasts of two eggs (≈ 143 kcal) before today.
        for back in 1..=3 {
            let (today, instant) = at(&harness, 8);
            let day = today.checked_sub(jiff::Span::new().days(back)).unwrap();
            let eaten_at = instant
                .checked_sub(jiff::SignedDuration::from_hours(24 * back))
                .unwrap();
            diet.log_meal(&Meal {
                eaten_at,
                day,
                slot: Some(MealSlot::Breakfast),
                plan_meal: None,
                content: MealContent::Detailed(vec![item.clone()]),
                note: None,
            })
            .unwrap();
        }
        let (day, breakfast) = at(&harness, 8);
        diet.log_meal(&Meal {
            eaten_at: breakfast,
            day,
            slot: Some(MealSlot::Breakfast),
            plan_meal: None,
            content: MealContent::Quick {
                size: PortionSize::Medium,
                protein: ProteinLevel::High,
            },
            note: None,
        })
        .unwrap();
        let (_, lunch) = at(&harness, 13);
        let id = diet
            .log_meal(&Meal {
                eaten_at: lunch,
                day,
                slot: Some(MealSlot::Lunch),
                plan_meal: None,
                content: MealContent::Detailed(vec![item.clone()]),
                note: None,
            })
            .unwrap();
        let Screen::Ready(view) = diet.day_view(day) else {
            panic!("a day with meals");
        };
        assert_eq!(view.rows.len(), 2);
        let MealRow::Logged(quick) = &view.rows[0] else {
            panic!("logged first");
        };
        assert!(quick.estimated);
        assert_eq!(quick.kcal, Some(143), "the median of the own breakfasts");
        assert_eq!(quick.title, MealTitle::Slot(MealSlot::Breakfast));
        let MealRow::Logged(detailed) = &view.rows[1] else {
            panic!("logged second");
        };
        assert_eq!(detailed.minute, 13 * 60);
        assert_eq!(detailed.foods, ["Huevo entero"]);
        assert_eq!(detailed.protein_g, Some(13));
        assert_eq!(view.totals.kcal, 286);
        assert!(view.totals.estimated);
        let edited = Meal {
            eaten_at: lunch,
            day,
            slot: Some(MealSlot::Lunch),
            plan_meal: None,
            content: MealContent::Detailed(vec![choice.item(150_000, Some("unidad"))]),
            note: None,
        };
        diet.edit_meal(id, &edited).unwrap();
        let read = diet.meal(id, day).unwrap().unwrap();
        let MealContent::Detailed(items) = &read.content else {
            panic!("detailed");
        };
        assert_eq!(items[0].portion.as_deref(), Some("unidad"));
        assert_eq!(items[0].grams_mg, 150_000);
        let guess = diet.quick_guess(day, Some(MealSlot::Breakfast)).unwrap();
        assert_eq!(guess.estimate.map(|estimate| estimate.meals), Some(3));
        assert_eq!(guess.plan_kcal, None);

        let recent = diet.recent_foods().unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].uses, 4);
        assert_eq!(recent[0].portion.as_deref(), Some("unidad"));
        let frequent = diet.frequent_meals(Some(MealSlot::Breakfast)).unwrap();
        assert!(matches!(frequent[0].source, FrequentSource::Repeated(3)));
        assert_eq!(frequent[0].name, "Huevo entero");
        diet.save_meal("Dos huevos", &[item]).unwrap();
        let frequent = diet.frequent_meals(None).unwrap();
        assert_eq!(frequent[0].name, "Dos huevos");
        assert!(matches!(frequent[0].source, FrequentSource::Saved(_)));
        assert_eq!(frequent[0].kcal, Some(143));
        assert!(
            diet.search_foods("huevos")
                .unwrap()
                .iter()
                .any(|choice| choice.source == FoodSource::Saved)
        );
        diet.delete_meal(id).unwrap();
        assert!(diet.meal(id, day).unwrap().is_none());
    }

    fn food_facts(dir: &std::path::Path) -> std::path::PathBuf {
        let path = dir.join("off-ar.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(FOOD_FACTS_SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', ?1), ('version', '1'),
               ('country', 'ar'), ('license', 'ODbL'), ('attribution', 'Open Food Facts')",
            [FOOD_FACTS_SCHEMA_VERSION.to_string()],
        )
        .unwrap();
        let mut nutrients = myos_store::tlv::Tlv::default();
        nutrients
            .put_uint(1, 97 * KJ)
            .put_uint(2, 9_000)
            .put_uint(3, 4_000)
            .put_uint(4, 5_000);
        conn.execute(
            "INSERT INTO product (barcode, name, brand, nutrients) VALUES ('7790001000017', 'Yogur griego', 'Marca', ?1)",
            [nutrients.encode()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO product_search (product_search) VALUES ('rebuild')",
            [],
        )
        .unwrap();
        path
    }

    #[test]
    fn barcodes_find_own_foods_then_the_regions_products() {
        let parts = Parts::new();
        let harness = parts.start();
        let diet = harness.app.diet();
        assert_eq!(diet.barcode("12").unwrap(), BarcodeLookup::Invalid);
        assert_eq!(
            diet.barcode("7790001000017").unwrap(),
            BarcodeLookup::NoProducts
        );
        assert_eq!(diet.food_facts().unwrap(), None);
        diet.create_food(&egg()).unwrap();
        let BarcodeLookup::Own(own) = diet.barcode("77900011").unwrap() else {
            panic!("the own food");
        };
        assert_eq!(own.name, "Huevo entero");
        let path = food_facts(&parts.stores.dir);
        harness
            .app
            .catalog()
            .update(|store| store.attach_reference(Reference::FoodFacts, &path))
            .unwrap()
            .unwrap();
        let info = diet.food_facts().unwrap().unwrap();
        assert_eq!(info.country.as_deref(), Some("ar"));
        assert_eq!(info.attribution.as_deref(), Some("Open Food Facts"));
        let BarcodeLookup::Product(product) = diet.barcode(" 7790001000017 ").unwrap() else {
            panic!("the product");
        };
        assert_eq!(product.brand.as_deref(), Some("Marca"));
        assert_eq!(product.default_amount(), (None, 100_000));
        assert_eq!(
            diet.barcode("7790001000024").unwrap(),
            BarcodeLookup::NotFound
        );
        assert!(
            diet.search_foods("griego")
                .unwrap()
                .iter()
                .any(|choice| choice.source == FoodSource::OpenFoodFacts)
        );
    }

    #[test]
    fn a_planned_meal_eaten_as_planned_is_followed_and_the_plan_shows_its_energy() {
        let parts = Parts::new();
        let harness = parts.start();
        let diet = harness.app.diet();
        let food = diet.create_food(&egg()).unwrap();
        let meal = |name: &str, slot, time| PlannedMeal {
            id: Id::generate(),
            slot: Some(slot),
            name: name.into(),
            time: Some(time),
            foods: vec![PlannedFood {
                food: FoodRef::Custom(food),
                grams_mg: 100_000,
                name: "Huevo entero".into(),
            }],
        };
        let breakfast = meal("Desayuno", MealSlot::Breakfast, 8 * 60);
        let dinner = meal("Cena", MealSlot::Dinner, 21 * 60);
        let content = PlanContent {
            days: vec![DayPlan {
                kind: DayKind::Any,
                targets: DayTargets {
                    energy_kcal: Some(2_400),
                    protein_g: Some(160),
                    carbohydrate_g: None,
                    fat_g: None,
                },
                meals: vec![breakfast.clone(), dinner],
            }],
            schedule: None,
            swaps: Vec::new(),
        };
        diet.create_plan(
            &PlanHeader {
                name: "Mi plan".into(),
                starts_on: None,
                ends_on: None,
                default_mode: None,
            },
            &content,
        )
        .unwrap();
        let (day, instant) = at(&harness, 8);
        let Screen::Ready(view) = diet.day_view(day) else {
            panic!("a day with a plan");
        };
        assert_eq!(
            view.plan.as_ref().map(|plan| &plan.owner),
            Some(&PlanOwner::Own)
        );
        assert_eq!(view.kind, Some(DayKind::Any));
        assert!(matches!(&view.rows[0], MealRow::Planned(row) if row.kcal == Some(143)));
        diet.eat_planned(day, breakfast.id, instant).unwrap();
        let Screen::Ready(view) = diet.day_view(day) else {
            panic!("a day with a meal");
        };
        let MealRow::Logged(logged) = &view.rows[0] else {
            panic!("breakfast logged");
        };
        assert_eq!(logged.title, MealTitle::Planned("Desayuno".into()));
        assert_eq!(logged.outcome, Some(MealOutcome::Followed));
        assert!(matches!(&view.rows[1], MealRow::Planned(row) if row.name == "Cena"));
        assert_eq!(view.totals.kcal, 143);
        assert!(!view.totals.estimated);
        let guess = diet.quick_guess(day, Some(MealSlot::Dinner)).unwrap();
        assert_eq!(guess.plan_kcal, Some(143));

        let Screen::Ready(plan) = diet.plan_view() else {
            panic!("a plan");
        };
        assert_eq!(plan.days[0].meals[0].kcal, Some(143));
        assert_eq!(plan.days[0].meals[0].time, Some(8 * 60));
        assert_eq!(plan.today, Some(DayKind::Any));
        assert_eq!(plan.guidance, None, "no goal set");
    }

    #[test]
    fn tape_measurements_are_saved_with_the_weigh_in_and_summed_up() {
        let parts = Parts::new();
        let harness = parts.start();
        let body = harness.app.body();
        assert_eq!(body.summary(), Screen::Empty(Empty::NothingYet));
        let today = harness.app.today();
        let mut waist = weigh_in(820, today);
        waist.kind = MeasurementKind::Waist;
        waist.method = MeasurementMethod::Tape;
        let mut wrong = waist.clone();
        wrong.kind = MeasurementKind::Arm;
        assert!(body.record_all(&[weigh_in(78_400, today), wrong]).is_err());
        assert_eq!(
            body.summary(),
            Screen::Empty(Empty::NothingYet),
            "none saved"
        );
        let earlier = today.checked_sub(jiff::Span::new().days(20)).unwrap();
        body.record(&weigh_in(79_600, earlier)).unwrap();
        body.record_all(&[weigh_in(78_400, today), waist]).unwrap();
        let Screen::Ready(summary) = body.summary() else {
            panic!("measurements");
        };
        assert_eq!(
            summary.latest(MeasurementKind::Waist).map(|m| m.value),
            Some(820)
        );
        assert_eq!(
            summary.latest(MeasurementKind::Weight).map(|m| m.value),
            Some(78_400)
        );
        assert!(summary.weight_change_kg.is_some_and(|change| change < 0.0));
    }
}

#[test]
fn check_in_history_lists_earlier_days_newest_first() {
    use jiff::ToSpan;
    use myos_core::wellbeing::{Capacity, DailyCheckIn, Score};

    let parts = Parts::new();
    let harness = parts.start();
    let wellbeing = harness.app.wellbeing();
    assert_eq!(
        wellbeing.check_in_history(30),
        Screen::Empty(Empty::NothingYet)
    );
    let today = harness.app.core.clock().today();
    for (days_ago, energy) in [(0_i64, 4_u8), (1, 1), (3, 3), (40, 5)] {
        let mut check_in = DailyCheckIn::new(today.checked_sub(days_ago.days()).unwrap());
        check_in.energy = Score::new(energy);
        wellbeing.save_check_in(&check_in).unwrap();
    }
    let Screen::Ready(history) = wellbeing.check_in_history(30) else {
        panic!("history")
    };
    let days: Vec<_> = history.iter().map(|view| view.day).collect();
    assert_eq!(
        days,
        [
            today.checked_sub(1.days()).unwrap(),
            today.checked_sub(3.days()).unwrap()
        ],
        "today and days past the window are left out"
    );
    assert_eq!(
        history[0].availability.as_ref().map(|day| day.capacity),
        Some(Capacity::Low)
    );
}

#[test]
fn answered_suggestions_are_empty_before_any_answer() {
    let parts = Parts::new();
    let harness = parts.start();
    assert_eq!(
        harness.app.insights().answered(),
        Screen::Empty(Empty::NothingYet)
    );
}

#[test]
fn a_period_moves_and_a_day_log_is_read_and_deleted() {
    use jiff::ToSpan;
    use myos_core::cycle::{CycleDayLog, CycleSettings, Flow, Period, Toggle};

    let parts = Parts::new();
    let harness = parts.start();
    harness
        .app
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1995),
            sex: Some(Sex::Female),
            height: None,
            max_heart_rate: None,
            resting_heart_rate: None,
            somatotype: None,
        })
        .unwrap();
    let wellbeing = harness.app.wellbeing();
    wellbeing
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            ..CycleSettings::default()
        })
        .unwrap();
    let today = harness.app.core.clock().today();
    let start = today.checked_sub(3.days()).unwrap();
    wellbeing.record_period(&Period::starting(start)).unwrap();
    let earlier = today.checked_sub(4.days()).unwrap();
    wellbeing
        .change_period(
            start,
            &Period {
                end: Some(today),
                ..Period::starting(earlier)
            },
        )
        .unwrap();
    let Screen::Ready(view) = wellbeing.cycle() else {
        panic!("cycle")
    };
    assert_eq!(view.periods.len(), 1);
    assert_eq!(view.periods[0].start, earlier);
    assert_eq!(view.periods[0].end, Some(today));
    assert_eq!(view.context, None);

    assert_eq!(wellbeing.cycle_day(today).unwrap(), None);
    let mut log = CycleDayLog::new(today);
    log.flow = Some(Flow::Light);
    wellbeing.log_day(&log).unwrap();
    assert_eq!(wellbeing.cycle_day(today).unwrap(), Some(log));
    wellbeing.delete_cycle_day(today).unwrap();
    assert_eq!(wellbeing.cycle_day(today).unwrap(), None);
}

#[test]
fn snoozing_to_a_day_starts_at_its_midnight() {
    let parts = Parts::new();
    let harness = parts.start();
    let today = harness.app.core.clock().today();
    // Today's midnight is already past.
    let result = harness.app.insights().answer(
        Id::generate(),
        crate::insights::Reply::SnoozeUntilDay(today),
    );
    assert!(matches!(
        result,
        Err(AppError::Invalid {
            field: "snooze_until"
        })
    ));
}

#[test]
fn getting_started_follows_the_first_steps() {
    use myos_core::routine::RoutineContent;

    let parts = Parts::new();
    let harness = parts.start();
    let Screen::Ready(steps) = harness.app.settings().getting_started() else {
        panic!("steps")
    };
    assert_eq!(steps.done(), 0);
    harness
        .app
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1990),
            sex: None,
            height: Some(myos_core::units::Length::from_millimeters(1_750)),
            max_heart_rate: None,
            resting_heart_rate: None,
            somatotype: None,
        })
        .unwrap();
    harness
        .app
        .training()
        .create_routine("Mía", &RoutineContent::default())
        .unwrap();
    let Screen::Ready(steps) = harness.app.settings().getting_started() else {
        panic!("steps")
    };
    assert!(steps.body);
    assert!(steps.routine);
    assert_eq!(steps.done(), 2);
    assert!(!steps.health);
    assert!(!steps.diet);
}

#[test]
fn a_csv_export_of_a_period_holds_the_chosen_categories() {
    use std::io::Read as _;
    let parts = Parts::new();
    let harness = parts.start();
    let today = harness.app.today();
    let old = today.checked_sub(jiff::Span::new().days(200)).unwrap();
    let body = harness.app.body();
    body.record(&weigh_in(82_000, old)).unwrap();
    body.record(&weigh_in(80_000, today)).unwrap();
    let account = harness.app.account();
    assert_eq!(
        account
            .history_start(&[myos_store::Category::Body])
            .unwrap(),
        Some(old)
    );
    let dir = std::env::temp_dir().join(format!("myos-csv-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("export.zip");
    assert!(matches!(
        account.export_csv(&[], None, &dest),
        Err(AppError::Invalid {
            field: "categories"
        })
    ));
    let since = today.checked_sub(jiff::Span::new().days(90)).unwrap();
    let summary = account
        .export_csv(
            &[myos_store::Category::Body, myos_store::Category::Diet],
            Some(since),
            &dest,
        )
        .unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
    let mut csv = String::new();
    archive
        .by_name("body/body_measurement.csv")
        .unwrap()
        .read_to_string(&mut csv)
        .unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 2, "the header and today's weigh-in: {csv}");
    assert!(lines[1].contains("80000"));
    assert!(archive.by_name("diet/meal.csv").is_ok());
    assert!(archive.by_name("training/workout_session.csv").is_err());
    assert_eq!(summary.attachments, 0);
    assert!(summary.rows >= 1 && summary.bytes > 0);
    let _removed = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_strong_export_is_reviewed_imported_once_and_undone() {
    use crate::imports::ImportFileProblem;
    use myos_core::import::ImportSource;
    let parts = Parts::new();
    let harness = parts.start();
    // The user's own exercise matches the file's name.
    let bench = harness
        .app
        .core
        .db
        .write("custom exercise", |store| {
            store.create_custom_exercise(&myos_store::ExerciseDraft::new(
                "Bench Press (Barbell)",
                myos_core::exercise::Modality::Strength,
            ))
        })
        .unwrap();
    let imports = harness.app.imports();
    let strong = include_bytes!("../tests/fixtures/strong.csv").to_vec();
    let review = imports.review(strong.clone()).unwrap();
    assert_eq!(review.source, ImportSource::Strong);
    assert_eq!(review.preview.workouts.len(), 2);
    assert_eq!(
        review.sets, 4,
        "the rest timer and the bad rows are not sets"
    );
    assert_eq!(review.preview.skipped.len(), 3);
    assert_eq!(
        review.days,
        Some((
            jiff::civil::date(2026, 11, 2),
            jiff::civil::date(2026, 11, 4)
        ))
    );
    let bench_name = review
        .names
        .iter()
        .find(|name| name.name == "Bench Press (Barbell)")
        .unwrap();
    assert_eq!(bench_name.sets, 2);
    assert_eq!(bench_name.candidates[0].id, bench);
    let matches = review.suggested();
    assert_eq!(matches.len(), 1, "only the bench press has a candidate");

    let report = imports.commit(&review, &matches).unwrap();
    assert_eq!((report.sessions, report.sets), (1, 2));
    assert_eq!(report.unmatched_sets, 2, "pulldown and squat left out");
    let again = imports.review(strong).unwrap();
    assert!(matches!(
        imports.commit(&again, &again.suggested()),
        Err(error) if error.user_error().id == ErrorId::AlreadyImported
    ));
    assert_eq!(imports.revert(report.batch).unwrap(), 1);

    let hevy = imports
        .review(include_bytes!("../tests/fixtures/hevy.csv").to_vec())
        .unwrap();
    assert_eq!(hevy.source, ImportSource::Hevy);
    assert_eq!(hevy.sets, 3);

    let unknown = imports.review(include_bytes!("../tests/fixtures/unknown.csv").to_vec());
    assert!(matches!(
        unknown,
        Err(AppError::ImportFile(ImportFileProblem::UnknownFormat))
    ));
    assert!(matches!(
        imports.review(vec![0xff, 0xfe, 0x00]),
        Err(AppError::ImportFile(ImportFileProblem::Unreadable))
    ));
}

#[test]
fn weekly_notifications_follow_the_preferences_and_gym_mode_quiets_a_session() {
    use crate::platform::Topic;
    use myos_core::reminder::NotificationKind;
    let parts = Parts::new();
    let harness = parts.start();
    let reminders = harness.app.reminders();
    // Wednesday 2027-03-03 10:00 UTC: a reminder every day at 11:00.
    reminders
        .add(&Reminder {
            kind: ReminderKind::Workout,
            schedule: Schedule::Daily(jiff::civil::time(11, 0, 0, 0)),
            enabled: true,
        })
        .unwrap();
    let scheduled = || harness.notifier.scheduled.lock().unwrap().clone();
    let weekly = |topic| {
        scheduled()
            .into_iter()
            .filter(|n| n.topic == topic)
            .map(|n| n.at)
            .collect::<Vec<_>>()
    };
    let offset = harness.app.offset_min();
    let local = |day: jiff::civil::Date, hour: i8| {
        jiff::tz::Offset::from_seconds(i32::from(offset) * 60)
            .unwrap()
            .to_timestamp(day.at(hour, 0, 0, 0))
            .unwrap()
    };
    // Two Mondays at 8:00 and two Sundays at 20:00 in the two weeks ahead.
    assert_eq!(
        weekly(Topic::WeeklySuggestions),
        [
            local(jiff::civil::date(2027, 3, 8), 8),
            local(jiff::civil::date(2027, 3, 15), 8)
        ]
    );
    assert_eq!(weekly(Topic::WeeklySummary).len(), 2);

    // The summary switched off: only the suggestions stay.
    let settings = harness.app.settings();
    let mut preferences = settings.view().data().unwrap().preferences.clone();
    preferences.notifications = preferences
        .notifications
        .without(NotificationKind::WeeklySummary);
    preferences.gym_mode = true;
    settings.set_preferences(&preferences).unwrap();
    reminders.reschedule().unwrap();
    assert_eq!(weekly(Topic::WeeklySummary), Vec::new());
    assert_eq!(weekly(Topic::WeeklySuggestions).len(), 2);

    // Gym mode: a session started now quiets the next three hours.
    let today_at_11 = local(harness.app.today(), 11);
    let reminder_at = |at| {
        scheduled()
            .iter()
            .any(|n| n.topic == Topic::Reminder(ReminderKind::Workout) && n.at == at)
    };
    let now = harness.app.now();
    if today_at_11 > now {
        assert!(reminder_at(today_at_11), "scheduled before the session");
    }
    let session = harness.app.training().start_session().unwrap();
    let quiet_until = now
        .checked_add(jiff::SignedDuration::from_hours(
            crate::reminders::GYM_QUIET_HOURS,
        ))
        .unwrap();
    assert!(
        scheduled().iter().all(|n| n.at >= quiet_until),
        "nothing fires during the session"
    );
    harness.app.training().end_session(session).unwrap();
    if today_at_11 > now {
        assert!(reminder_at(today_at_11), "back once the session ended");
    }
}

#[test]
fn strava_links_in_the_browser_imports_from_a_cursor_and_unlinks() {
    use myos_api::strava::StravaActivity;
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let strava = harness.app.strava();
    let activity = |id: i64, rev: i64, deleted: bool| StravaActivity {
        id,
        rev,
        sport: "Run".into(),
        start_ms: 1_794_996_000_000,
        utc_offset_s: -10_800,
        elapsed_s: 1_800,
        distance_m: Some(5_000.0),
        average_bpm: Some(150),
        max_bpm: Some(172),
        deleted,
    };
    {
        let mut server = harness.server.lock().unwrap();
        server.strava_activities = vec![activity(1, 3, false), activity(2, 4, true)];
    }
    // A code the server does not know is refused.
    assert!(strava.connect().is_err());
    assert!(!strava.linked_here().unwrap());
    harness.server.lock().unwrap().strava_code = Some("strava-code".into());
    let view = strava.connect().unwrap();
    assert!(view.status.connection.is_some());
    assert!(strava.linked_here().unwrap());
    assert!(
        view.imported.last_ms.is_some(),
        "imported right after linking"
    );
    assert_eq!(
        crate::platform::KeyValue::get(&*harness.settings, crate::strava::CURSOR_KEY)
            .unwrap()
            .as_deref(),
        Some("4"),
        "the cursor moved past both"
    );
    // Nothing new: the next import reads from the cursor and finds nothing.
    let again = strava.import().unwrap();
    assert_eq!((again.sessions, again.duplicates, again.skipped), (0, 0, 0));
    // A refused browser flow says so.
    *harness.provider.refuse.lock().unwrap() = Some(SignInError::Cancelled);
    assert!(matches!(strava.connect(), Err(AppError::Provider(_))));
    strava.disconnect().unwrap();
    assert!(!strava.linked_here().unwrap());
    assert!(!harness.server.lock().unwrap().strava_linked);
}

#[test]
fn followed_routines_update_on_their_own_only_while_shared() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let consent = harness.app.consent();
    let asked = myos_api::links::LinkPreview {
        professional_id: Uuid::from_u128(77),
        professional_name: "Coach".into(),
        professional_kind: myos_api::orgs::ProfessionalKind::Trainer,
        org_name: None,
        categories: vec![myos_api::GrantCategory::Training],
        cycle_level: None,
        expires_at_ms: 0,
        suggested_name: None,
    };
    consent
        .accept(
            "https://myos.example/i/invite-ok",
            &asked,
            &[GrantChoice::everything()[0]],
        )
        .unwrap();
    let me = harness.app.core.session.user().unwrap();
    let upstream = Uuid::now_v7();
    let version = |load: f64| DeliveryInfo {
        deliver_at_ms: None,
        follow: true,
        id: Uuid::now_v7(),
        professional_id: Uuid::from_u128(77),
        client_id: me,
        kind: DeliveryKind::Routine,
        title: "Fuerza".into(),
        content: Bytes(myos_store::transfer::routine_to_bytes(&routine(load)).unwrap()),
        about_entity: None,
        about_id: Some(upstream),
        state: DeliveryState::Pending,
        created_at_ms: 0,
        answered_at_ms: None,
    };
    let first = version(40.0);
    let Applied::Routine(routine_id) = consent.accept_delivery(&first).unwrap() else {
        panic!("routine");
    };
    let stored = |harness: &crate::fakes::Harness| {
        harness
            .app
            .core
            .db
            .read("r", |store| store.routine(routine_id))
            .unwrap()
    };
    assert_eq!(stored(&harness).follow, FollowMode::Follow);
    // A new version while the link and the grant live: taken at once.
    let second = version(45.0);
    harness.server.lock().unwrap().deliveries = vec![second.clone()];
    let slot = Observable::new(Remote::Idle);
    consent.load_deliveries(&slot);
    assert!(harness.server.lock().unwrap().accepted.contains(&second.id));
    let load =
        |harness: &crate::fakes::Harness| stored(harness).content.days[0].blocks[0].items[0].load;
    assert_eq!(
        load(&harness),
        routine(45.0).days[0].blocks[0].items[0].load
    );
    // The link ended: a later version waits for the user.
    harness.server.lock().unwrap().links[0].ended_at_ms = Some(1);
    let third = version(50.0);
    harness.server.lock().unwrap().deliveries = vec![third.clone()];
    consent.load_deliveries(&slot);
    assert!(!harness.server.lock().unwrap().accepted.contains(&third.id));
    assert_eq!(
        load(&harness),
        routine(45.0).days[0].blocks[0].items[0].load
    );
}

#[test]
fn the_panel_archives_asks_resolves_and_exports_notes() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let pro = harness.app.pro();
    let client = Uuid::from_u128(5);
    pro.archive(client).unwrap();
    assert!(
        pro.request_access(
            client,
            myos_api::GrantCategory::Diet,
            Some(myos_api::CycleLevel::Full)
        )
        .is_err(),
        "a level only for the cycle"
    );
    pro.request_access(client, myos_api::GrantCategory::Diet, None)
        .unwrap();
    pro.resolve_alert(client, myos_api::summary::AlertKind::NoTraining, true)
        .unwrap();
    let calls = harness.server.lock().unwrap().calls.clone();
    for call in ["archive", "request", "resolve"] {
        assert!(calls.contains(&call), "{call} reached the server");
    }
    pro.add_note(client, None, "Molestia leve en el hombro, \"press\" bajado")
        .unwrap();
    let dest = harness.stores.dir.join("notes.csv");
    assert_eq!(pro.export_notes(client, &dest).unwrap(), 1);
    let csv = std::fs::read_to_string(&dest).unwrap();
    assert!(csv.starts_with("written_at_ms,note\n"));
    assert!(csv.contains("\"\"press\"\""), "quotes doubled: {csv}");
    pro.add_note(client, None, "=HYPERLINK(\"http://x\")")
        .unwrap();
    assert_eq!(pro.export_notes(client, &dest).unwrap(), 2);
    let csv = std::fs::read_to_string(&dest).unwrap();
    assert!(csv.contains("\"'=HYPERLINK"), "formula neutralised: {csv}");
    assert!(!csv.contains(",=") && !csv.contains(",\"="), "{csv}");
}

#[test]
fn push_registers_on_sign_in_and_follows_switches_language_and_endpoint() {
    use crate::push::PushState;
    use myos_api::push::{PushLanguage, PushTopic};
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let targets = || harness.server.lock().unwrap().push_targets.clone();
    assert_eq!(harness.app.push().state().get(), PushState::Registered);
    assert_eq!(targets().len(), 1);
    assert_eq!(
        targets()[0].topics,
        [PushTopic::Professionals, PushTopic::ClientAlerts]
    );
    assert_eq!(targets()[0].language, PushLanguage::En);
    assert_eq!(
        harness.push.vapid.lock().unwrap().as_deref(),
        Some("vapid-public")
    );
    // The foreground registers again with the service, but the server
    // already has it.
    harness.app.set_foreground(true);
    assert_eq!(*harness.push.registered.lock().unwrap(), 2);
    assert_eq!(targets().len(), 1);
    // A switch turned off changes what the server pushes.
    let settings = harness.app.settings();
    let mut preferences = settings.view().data().unwrap().preferences.clone();
    preferences.notifications = preferences
        .notifications
        .without(myos_core::reminder::NotificationKind::Professionals);
    settings.set_preferences(&preferences).unwrap();
    assert_eq!(targets().last().unwrap().topics, [PushTopic::ClientAlerts]);
    // The language of the texts follows the interface.
    harness.app.set_language("es");
    assert_eq!(targets().last().unwrap().language, PushLanguage::Es);
    // A new endpoint from the distributor.
    *harness.push.endpoint.lock().unwrap() = "https://ntfy.example/upB".to_owned();
    harness.app.push().endpoint_changed();
    assert_eq!(
        targets().last().unwrap().endpoint.expose(),
        "https://ntfy.example/upB"
    );
    // Without permission it is registered but says so.
    *harness.notifier.denied.lock().unwrap() = true;
    harness.app.push().refresh();
    assert_eq!(
        harness.app.push().state().get(),
        PushState::PermissionNeeded
    );
    // Signing out forgets what was sent; the server drops the target.
    let action = Observable::new(Action::Idle);
    harness.app.sign_out(false, crate::LocalData::Keep, &action);
    assert_eq!(action.get(), Action::Done);
    assert_eq!(harness.app.push().state().get(), PushState::SignedOut);
    assert_eq!(
        crate::platform::KeyValue::get(harness.settings.as_ref(), crate::push::SENT_KEY).unwrap(),
        None
    );
}

#[test]
fn push_says_why_it_cannot_register() {
    use crate::platform::PushAvailability;
    use crate::push::PushState;
    let parts = Parts::new();
    let harness = parts.start();
    harness.app.push().refresh();
    assert_eq!(harness.app.push().state().get(), PushState::SignedOut);
    *harness.push.availability.lock().unwrap() = PushAvailability::NoDistributor;
    let action = Observable::new(Action::Idle);
    harness.app.sign_in(SignInMethod::Google, &action);
    assert_eq!(harness.app.push().state().get(), PushState::NoDistributor);
    assert_eq!(harness.app.push().distributors()[0].name, "ntfy");
    assert_eq!(harness.server.lock().unwrap().push_targets.len(), 0);
    *harness.push.availability.lock().unwrap() = PushAvailability::Unsupported;
    harness.app.push().refresh();
    assert_eq!(harness.app.push().state().get(), PushState::Unsupported);
    *harness.push.availability.lock().unwrap() = PushAvailability::Available;
    harness.server.lock().unwrap().push_vapid = None;
    harness.app.push().refresh();
    assert_eq!(harness.app.push().state().get(), PushState::ServerOff);
    // Installing a distributor and coming back registers.
    harness.server.lock().unwrap().push_vapid = Some("vapid-public".to_owned());
    harness.app.set_foreground(true);
    assert_eq!(harness.app.push().state().get(), PushState::Registered);
    assert_eq!(harness.server.lock().unwrap().push_targets.len(), 1);
}

#[test]
fn weekly_notices_and_the_summary_follow_the_weeks_first_day() {
    use crate::platform::Topic;
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let reminders = harness.app.reminders();
    reminders.reschedule().unwrap();
    let weekly = |topic| {
        harness
            .notifier
            .scheduled
            .lock()
            .unwrap()
            .iter()
            .filter(|n| n.topic == topic)
            .map(|n| n.at)
            .collect::<Vec<_>>()
    };
    let offset = harness.app.offset_min();
    let local = |day: jiff::civil::Date, hour: i8| {
        jiff::tz::Offset::from_seconds(i32::from(offset) * 60)
            .unwrap()
            .to_timestamp(day.at(hour, 0, 0, 0))
            .unwrap()
    };
    // Wednesday 2027-03-03, weeks from Monday (the region's here).
    assert_eq!(
        harness.app.week_of(harness.app.today()).first(),
        jiff::civil::date(2027, 3, 1)
    );
    assert_eq!(
        harness.app.account().summary().unwrap().week_first_day,
        Some(day_number(jiff::civil::date(2027, 3, 1)))
    );
    // Weeks from Sunday: the suggestions on Sundays at 8:00, the summary on
    // Saturdays at 20:00, moved as soon as the preference changes.
    let settings = harness.app.settings();
    let mut preferences = settings.view().data().unwrap().preferences.clone();
    preferences.week_start = Some(jiff::civil::Weekday::Sunday);
    settings.set_preferences(&preferences).unwrap();
    assert_eq!(
        weekly(Topic::WeeklySuggestions),
        [
            local(jiff::civil::date(2027, 3, 7), 8),
            local(jiff::civil::date(2027, 3, 14), 8)
        ]
    );
    assert_eq!(
        weekly(Topic::WeeklySummary),
        [
            local(jiff::civil::date(2027, 3, 6), 20),
            local(jiff::civil::date(2027, 3, 13), 20)
        ]
    );
    assert_eq!(
        harness.app.week_of(harness.app.today()).first(),
        jiff::civil::date(2027, 2, 28)
    );
    assert_eq!(
        harness.app.account().summary().unwrap().week_first_day,
        Some(day_number(jiff::civil::date(2027, 2, 28)))
    );
    // Following a region whose weeks start on Saturday.
    preferences.week_start = None;
    settings.set_preferences(&preferences).unwrap();
    harness
        .app
        .set_region_week_start(jiff::civil::Weekday::Saturday);
    assert_eq!(
        harness.app.week_start().unwrap(),
        jiff::civil::Weekday::Saturday
    );
    assert_eq!(
        harness.app.week_of(harness.app.today()).first(),
        jiff::civil::date(2027, 2, 27)
    );
}

fn day_number(day: jiff::civil::Date) -> i32 {
    (day - jiff::civil::date(1970, 1, 1)).get_days()
}

#[test]
fn erasing_on_sign_out_waits_for_unsynced_changes_and_takes_notifications_along() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let today = harness.app.core.clock().today();
    harness.app.body().record(&weigh_in(70_000, today)).unwrap();
    harness
        .notifier
        .scheduled
        .lock()
        .unwrap()
        .push(crate::platform::Notification {
            id: "reminder:cycle".into(),
            topic: crate::platform::Topic::WeeklySummary,
            at: harness.app.core.clock().now(),
        });
    assert_eq!(harness.app.local_changes().unwrap().pending, 1);

    // Offline: the last round cannot send the weigh-in, so nothing is
    // erased and the user is told what would be lost.
    harness.server.lock().unwrap().sync_script = vec![SyncScript::Offline];
    let action = Observable::new(Action::Idle);
    harness
        .app
        .sign_out(false, crate::LocalData::EraseIfSynced, &action);
    assert!(matches!(
        action.get(),
        Action::Failed(error) if error.id == ErrorId::UnsyncedChanges
            && error.params.contains(&("pending", crate::Param::Count(1)))
    ));
    assert!(matches!(
        harness.app.auth_state().get(),
        AuthState::SignedIn(_)
    ));
    assert!(harness.app.body().weight().data().is_some(), "kept");

    // Online: the last round sends it and the erase goes ahead.
    harness
        .app
        .sign_out(false, crate::LocalData::EraseIfSynced, &action);
    assert_eq!(action.get(), Action::Done);
    assert_eq!(harness.server.lock().unwrap().rows.len(), 1, "pushed first");
    assert!(harness.app.body().weight().data().is_none(), "erased");
    assert!(
        harness.notifier.scheduled.lock().unwrap().is_empty(),
        "no reminder about erased data keeps firing"
    );
    assert_eq!(harness.app.core.mirrors.len(), 0);
}

#[test]
fn erasing_goes_ahead_without_a_notification_backend() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    let today = harness.app.core.clock().today();
    harness.app.body().record(&weigh_in(70_000, today)).unwrap();
    *harness.notifier.missing.lock().unwrap() = true;
    let action = Observable::new(Action::Idle);
    harness
        .app
        .sign_out(false, crate::LocalData::Erase, &action);
    assert_eq!(action.get(), Action::Done);
    assert!(harness.app.body().weight().data().is_none(), "erased");
    assert!(matches!(
        harness.app.auth_state().get(),
        AuthState::SignedOut
    ));
}

#[test]
fn the_code_screen_remembers_the_address_and_can_be_left() {
    let parts = Parts::new();
    let harness = parts.start();
    let action = Observable::new(Action::Idle);
    harness
        .app
        .start_email_sign_in(" ana@example.com ".into(), &action);
    assert_eq!(
        harness.app.auth_state().get(),
        AuthState::CodeSent {
            email: "ana@example.com".into()
        }
    );
    harness.app.cancel_email_sign_in();
    assert_eq!(harness.app.auth_state().get(), AuthState::SignedOut);
}

#[test]
fn a_mailed_code_goes_back_with_the_attempt_it_belongs_to() {
    let parts = Parts::new();
    let harness = parts.start();
    let action = Observable::new(Action::Idle);
    // Without asking for a code first there is no attempt: refused.
    harness
        .app
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert!(matches!(action.get(), Action::Failed(error) if error.id == ErrorId::InvalidCode));
    harness
        .app
        .start_email_sign_in("Ana@Example.com".into(), &action);
    harness
        .app
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done);
}

#[test]
fn asking_for_deletion_after_a_while_needs_the_owner_to_confirm() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    harness.server.lock().unwrap().reauth = crate::fakes::Reauth::Needed;
    let account = harness.app.account();
    let refused = account.schedule_deletion();
    assert!(
        matches!(&refused, Err(error) if error.user_error().id == ErrorId::ReauthRequired),
        "{refused:?}"
    );
    // Another account's identity does not count.
    *harness.provider.subject.lock().unwrap() = Uuid::from_u128(77).to_string();
    let other = account.reauthenticate_provider(SignInMethod::Google);
    assert!(
        matches!(&other, Err(error) if error.user_error().id == ErrorId::NotThisAccount),
        "{other:?}"
    );
    // A code mailed to the owner's address does.
    account.start_reauth_email("ana@example.com").unwrap();
    account
        .reauthenticate_email("ana@example.com", "k7qm 2xpa")
        .unwrap();
    assert_eq!(account.schedule_deletion().unwrap().due_at_ms, 42);
}

#[test]
fn an_owner_without_a_native_provider_confirms_in_the_browser() {
    let parts = Parts::new();
    let harness = signed_in(&parts);
    harness.server.lock().unwrap().reauth = crate::fakes::Reauth::Needed;
    let user = harness.app.core.session.user().unwrap();
    *harness.provider.subject.lock().unwrap() = user.to_string();
    let account = harness.app.account();
    // Apple outside Apple's systems is a browser flow: its code confirms.
    account
        .reauthenticate_provider(SignInMethod::AppleBrowser)
        .unwrap();
    assert_eq!(account.schedule_deletion().unwrap().due_at_ms, 42);
}

#[test]
fn a_harder_day_shortens_the_session_and_the_user_has_the_last_word() {
    use myos_core::cycle::{CycleSettings, Period, Toggle};
    use myos_core::day_load::DayLoadReason;
    use myos_core::wellbeing::{DailyCheckIn, Score};

    let parts = Parts::new();
    let harness = parts.start();
    let (training, plan, wellbeing) = (
        harness.app.training(),
        harness.app.plan(),
        harness.app.wellbeing(),
    );
    let today = harness.app.core.clock().today();
    let id = training
        .save_routine_edit(None, "A", &routine(50.0))
        .unwrap();
    let Screen::Ready(list) = training.routine_list() else {
        panic!("list")
    };
    let card = list.card(id).unwrap().clone();
    let session = training
        .start_routine_day(card.version, card.days[0].id)
        .unwrap();
    let sets = || {
        let Screen::Ready(view) = training.session(session, today) else {
            panic!("session")
        };
        let item = view.plan.unwrap().items[0].clone();
        (item.item.sets, item.full_sets)
    };
    let (whole, _) = sets();
    assert_eq!(sets(), (whole, None), "an ordinary day");
    assert_eq!(plan.day_load().unwrap(), None);

    // A period day is only an offer.
    harness
        .app
        .settings()
        .set_profile(&Profile {
            sex: Some(Sex::Female),
            ..Profile::default()
        })
        .unwrap();
    wellbeing
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            ..CycleSettings::default()
        })
        .unwrap();
    wellbeing.record_period(&Period::starting(today)).unwrap();
    let offer = plan.day_load().unwrap().unwrap();
    assert_eq!(
        (offer.load.reason, offer.lighter),
        (DayLoadReason::Cycle, false)
    );
    assert_eq!(sets(), (whole, None), "nothing changes until she says so");
    plan.choose_day_load(true).unwrap();
    assert!(sets().0 < whole, "the short one");
    assert_eq!(sets().1, Some(whole), "with what the routine asks for");
    plan.choose_day_load(false).unwrap();
    assert_eq!(sets(), (whole, None));

    // A low check-in shortens it by itself on a day without a choice.
    let tomorrow = today.tomorrow().unwrap();
    harness.clock.advance_minutes(24 * 60);
    let mut low = DailyCheckIn::new(tomorrow);
    low.energy = Score::new(1);
    wellbeing.save_check_in(&low).unwrap();
    let load = plan.day_load().unwrap().unwrap();
    assert_eq!(
        (load.load.reason, load.lighter),
        (DayLoadReason::CheckIn, true)
    );
}
