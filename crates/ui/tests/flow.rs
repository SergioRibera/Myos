//! The logging flow end to end over a real database: start a session,
//! add an exercise from the library, log a set (haptic, rest alarm), edit
//! it, finish into the summary; and back closing a sheet then popping the
//! stack.

mod support;

use std::time::Duration;

use freya::prelude::{Key, NamedKey};
use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Sheet};
use myos_ui::platform::{Haptic, Recorded};
use support::{Seed, start};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

/// Long enough for a sheet to slide away.
fn settle_closing(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 30);
    test.sync_and_update();
}

fn press(test: &mut TestingRunner, label: &str) {
    let at = test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

#[test]
fn a_session_is_logged_from_start_to_summary() {
    let harness = start("flow", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    press(&mut test, "Start session");
    let live = harness
        .core
        .training()
        .live_session()
        .expect("read")
        .expect("a session started");
    assert!(
        shows(&test, "Add your first exercise"),
        "empty live session"
    );

    press(&mut test, "Add exercise");
    assert!(shows(&test, "Add exercise"), "library opened to pick");
    press(&mut test, "Press de banca");
    press(&mut test, "Add 1 exercise");
    assert!(
        shows(&test, "Set done"),
        "back on the live session with the exercise"
    );

    press(&mut test, "Set done");
    let view = harness
        .core
        .training()
        .session(live.id, live.day)
        .data()
        .cloned()
        .expect("session");
    assert_eq!(view.card.sets, 1, "one set logged");
    let calls = harness.recorder.calls();
    assert!(calls.contains(&Recorded::Haptic(Haptic::Success)));
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, Recorded::RestAlarm(_))),
        "the rest timer set its alarm"
    );
    assert!(shows(&test, "1:30"), "the rest timer counts down from 1:30");
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join("live-resting.png"), test.render().as_bytes()).expect("snapshot");
    }

    // The logged set opens for editing.
    // The sets are under the entry: scroll to them.
    for _ in 0..4 {
        test.scroll_at((195., 400.), (0., -150.));
        settle(&mut test);
    }
    let check = test
        .query(&find::role(freya::prelude::AccessibilityRole::CheckBox))
        .all()
        .first()
        .map(freya_testing::TestingNode::center)
        .expect("the logged set's check");
    test.click_at(check);
    settle(&mut test);
    assert!(shows(&test, "Save set"), "editing the set");
    press(&mut test, "Save set");

    press(&mut test, "Finish");
    assert!(shows(&test, "Finish the session?"));
    let buttons: Vec<_> = test
        .query(&find::text("Finish"))
        .all()
        .into_iter()
        .map(|node| node.center())
        .collect();
    let confirm = *buttons.last().expect("dialog button");
    test.click_at(confirm);
    settle(&mut test);
    assert!(
        harness
            .core
            .training()
            .live_session()
            .expect("read")
            .is_none(),
        "the session ended"
    );
    assert!(shows(&test, "Session saved") || shows(&test, "SESSION SAVED"));

    // How it felt: saved on press, cleared by pressing the same answer.
    let feeling = || {
        harness
            .core
            .training()
            .session(live.id, live.day)
            .data()
            .and_then(|view| view.card.feeling)
    };
    assert!(shows(&test, "How did it feel?"));
    press(&mut test, "Hard");
    assert_eq!(feeling(), Some(myos_core::session::Feeling::Hard));
    press(&mut test, "At the limit");
    assert_eq!(feeling(), Some(myos_core::session::Feeling::AtLimit));
    press(&mut test, "At the limit");
    assert_eq!(feeling(), None, "the same answer again clears it");
    assert!(
        harness
            .recorder
            .calls()
            .contains(&Recorded::RestAlarmCancelled)
    );
}

#[test]
fn back_closes_the_sheet_then_pops_the_stack() {
    let harness = start("back", Seed::Trained, Theme::Dark);
    let mut nav = Nav::default();
    nav.push(myos_ui::nav::Route::History);
    nav.open(Sheet::Register);
    let mut test = support::window(&harness, nav, support::phone(1.), (390., 844.));
    assert!(shows(&test, "What did you do?"));
    test.press_key(Key::Named(NamedKey::Escape));
    settle_closing(&mut test);
    assert!(!shows(&test, "What did you do?"), "the sheet closed");
    assert!(shows(&test, "History"));
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    assert!(!shows(&test, "History"), "the history popped");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    let calls = harness.recorder.calls();
    assert!(
        calls.contains(&Recorded::DefaultBack),
        "nothing left: the system's back"
    );
    assert!(calls.contains(&Recorded::BackEnabled(true)));
    assert!(calls.contains(&Recorded::BackEnabled(false)));
}

#[test]
fn the_technique_sheet_opens_over_the_session_and_logging_goes_on() {
    let harness = start("technique-flow", Seed::Live, Theme::Dark);
    let live = harness
        .core
        .training()
        .live_session()
        .expect("read")
        .expect("a live session");
    let sets = |harness: &support::Harness| {
        harness
            .core
            .training()
            .session(live.id, live.day)
            .data()
            .map(|view| view.card.sets)
            .expect("session")
    };
    let before = sets(&harness);
    let mut nav = Nav::default();
    nav.push(myos_ui::nav::Route::Live);
    let mut test = support::window(&harness, nav, support::phone(1.), (390., 844.));
    press(&mut test, "How");
    assert!(shows(&test, "STEPS"), "the technique sheet opened");
    assert!(shows(&test, "Your last time"));
    assert!(shows(
        &test,
        "Bájala controlando el peso hasta la posición inicial."
    ));
    test.press_key(Key::Named(NamedKey::Escape));
    settle_closing(&mut test);
    assert!(!shows(&test, "STEPS"), "the sheet closed");
    assert!(shows(&test, "Set done"), "still on the live session");
    press(&mut test, "Set done");
    assert_eq!(sets(&harness), before + 1, "logging went on");

    // Swap from the sheet: the logged exercise keeps its sets, the
    // variant comes next in the session.
    let variant = harness
        .core
        .training()
        .exercise(support::exercise(support::ROW))
        .data()
        .and_then(|detail| detail.substitutes.first().cloned())
        .and_then(|substitute| substitute.name)
        .expect("a variant for the user's equipment");
    press(&mut test, "How");
    press(&mut test, "Swap");
    assert!(shows(&test, "SWAP FOR"), "the variants are listed");
    press(&mut test, &variant);
    assert!(!shows(&test, "STEPS"), "the sheet closed after the swap");
    assert!(
        shows(&test, "EXERCISE 1 OF 2"),
        "the variant joined the session"
    );
}

#[test]
fn the_starter_routine_is_created_from_the_first_day_and_followed() {
    use myos_app::training::StarterView;

    let harness = start("flow-starter", Seed::FirstDay, Theme::Dark);
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    assert!(
        shows(&test, "TO START"),
        "the starter card on the first day"
    );
    press(&mut test, "Full body · intermediate");
    assert!(shows(&test, "Starter routine"), "the preview opened");
    press(&mut test, "Create routine");
    let training = harness.core.training();
    let Some(StarterView::Created(created)) = training.starter().data().cloned() else {
        panic!("the starter routine was saved");
    };
    let routines = training.routines().data().cloned().expect("routines");
    assert_eq!(routines.len(), 1, "it is one of the user's routines");
    assert_eq!(routines[0].id, created.routine);
    assert_eq!(routines[0].name, "Starter · Full body");
    assert!(shows(&test, "Start day 1"), "the preview now starts it");
    // Asking again returns the same routine.
    assert_eq!(
        training
            .create_starter("Again", &|_| "A".into())
            .expect("idempotent"),
        created.routine
    );
    assert_eq!(training.routines().data().map(Vec::len), Some(1));

    press(&mut test, "Start day 1");
    let live = training
        .live_session()
        .expect("read")
        .expect("a session started");
    assert_eq!(
        live.routine_version,
        Some(created.version),
        "the session follows the starter routine"
    );
    let first = created.content.days[0].blocks[0].items[0].exercise;
    let name = created.names.get(&first).expect("named").clone();
    assert!(shows(&test, &name), "the first day's exercises are planned");
}

#[test]
fn the_starter_routine_grows_after_the_first_sessions() {
    use myos_app::training::StarterView;
    use myos_core::profile::{Goal, GoalPeriod, Level};
    use myos_core::session::SetRecord;

    let harness = start("flow-starter-update", Seed::FirstDay, Theme::Dark);
    harness
        .core
        .settings()
        .set_goal(GoalPeriod {
            from: support::today(),
            goal: Goal::Hypertrophy,
            level: Level::Beginner,
        })
        .expect("a beginner");
    let training = harness.core.training();
    let created = || {
        let Some(StarterView::Created(created)) = training.starter().data().cloned() else {
            panic!("the starter routine is saved");
        };
        created
    };
    training
        .create_starter("Starter", &|_| "Day".into())
        .expect("created");
    let first = created();
    let short = first.exercises_per_session();
    assert!(short <= 4, "a short day to start");
    assert!(first.update.is_none(), "it is the one that suits now");
    let exercise = first.content.days[0].blocks[0].items[0].exercise;
    for _ in 0..6 {
        let live = training.start_session().expect("started");
        training
            .log_set(live, &SetRecord::new(exercise).with_reps(10), None)
            .expect("logged");
        training.end_session(live).expect("ended");
    }
    let grown = created();
    let update = grown.update.expect("one step up");
    let longer = update.plan.exercises_per_session();
    assert!(longer > short);
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    press(&mut test, "Your routine, one step up");
    press(&mut test, "Use this version");
    let after = created();
    assert_eq!(after.routine, first.routine, "the same routine");
    assert_ne!(after.version, first.version, "its next version");
    assert_eq!(after.exercises_per_session(), longer);
    assert!(after.update.is_none());
}

#[test]
fn days_per_week_are_picked_on_the_round_track() {
    use myos_app::settings::OnboardingStep;
    use myos_core::profile::{Goal, GoalPeriod, Level};

    let harness = start("flow-days", Seed::Fresh, Theme::Dark);
    let settings = harness.core.settings();
    settings
        .pass_step(OnboardingStep::Welcome)
        .expect("welcome");
    settings
        .set_goal(GoalPeriod {
            from: support::today(),
            goal: Goal::Hypertrophy,
            level: Level::Beginner,
        })
        .expect("goal");
    settings.pass_step(OnboardingStep::Goal).expect("goal step");
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    assert!(shows(&test, "Days per week") || shows(&test, "DAYS PER WEEK"));
    press(&mut test, "5");
    press(&mut test, "Continue");
    let habits = settings.habits().expect("habits");
    assert_eq!(habits.days_per_week, 5, "the pressed circle is saved");
}

#[test]
fn onboarding_steps_continue_with_enter_and_go_back_with_escape() {
    use myos_app::settings::OnboardingStep;

    let harness = start("flow-keys", Seed::Fresh, Theme::Dark);
    let settings = harness.core.settings();
    settings
        .pass_step(OnboardingStep::Welcome)
        .expect("welcome");
    let mut test = support::window(&harness, Nav::default(), support::desktop(), (1440., 900.));
    assert!(shows(&test, "Enter to continue · Esc to go back"));
    // Nothing chosen: continue is disabled, Enter does nothing.
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    assert!(settings.view().data().and_then(|view| view.goal).is_none());
    press(&mut test, "Build muscle");
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    assert!(
        settings.view().data().and_then(|view| view.goal).is_some(),
        "Enter saved the goal"
    );
    assert!(shows(&test, "Days per week") || shows(&test, "DAYS PER WEEK"));
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    assert!(shows(&test, "Build muscle"), "Escape went back to the goal");
}

#[test]
fn the_desktop_map_shows_the_muscle_under_the_pointer_and_the_weekly_groups() {
    use freya::prelude::AccessibilityRole;
    let harness = start("flow-map-hover", Seed::Trained, Theme::Dark);
    let mut nav = Nav::default();
    nav.select(myos_ui::nav::Tab::Map);
    let mut test = support::window(&harness, nav, support::desktop(), (1440., 900.));
    assert!(shows(&test, "Sets per week"), "the weekly groups card");
    assert!(shows(&test, "Push") && shows(&test, "Pull") && shows(&test, "Legs"));
    let maps = test.query(&find::role(AccessibilityRole::Image)).all();
    let front = maps.first().expect("the front figure");
    let area = front.layout().area;
    let hovered = |test: &TestingRunner| test.query(&find::text_includes(" sets · ")).count() > 0;
    let mut found = false;
    'scan: for row in 1..12 {
        for column in 1..6 {
            let at = (
                f64::from(area.min_x() + area.width() * column as f32 / 6.),
                f64::from(area.min_y() + area.height() * row as f32 / 12.),
            );
            test.move_cursor_to(at);
            settle(&mut test);
            if hovered(&test) {
                found = true;
                break 'scan;
            }
        }
    }
    assert!(found, "a muscle under the pointer shows its sets and range");
    if let Some(dir) = support::snapshot_dir() {
        test.render_to_file(dir.join("map-desk-hover-dark-expanded.png"));
    }
    // Away from the figures the popover goes.
    test.move_cursor_to((1400., 880.));
    settle(&mut test);
    assert!(!hovered(&test), "gone once the pointer leaves");
}

#[test]
fn a_database_that_did_not_open_is_retried_and_nothing_is_lost_meanwhile() {
    let harness = start("locked", Seed::Broken, Theme::Dark);
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    assert!(shows(&test, "Your data can't be opened on this device."));
    assert!(!shows(&test, "Start session"), "no screen works without it");
    press(&mut test, "Try again");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !shows(
        &test,
        "Still locked. Unlock your device or your keyring and try again in a moment. Nothing was deleted.",
    ) && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(20));
        settle(&mut test);
    }
    assert!(
        shows(
            &test,
            "Still locked. Unlock your device or your keyring and try again in a moment. Nothing was deleted."
        ),
        "the retry reports that it is still locked"
    );
}

/// A window fed with a system back the test triggers.
fn with_back(
    harness: &support::Harness,
    nav: Nav,
    environment: myos_uikit::Environment,
    size: (f32, f32),
) -> (TestingRunner, flume::Sender<()>) {
    let (back, feed) = flume::unbounded();
    let test = support::window_with(
        harness,
        nav,
        environment,
        size,
        myos_ui::Feeds {
            back: Some(feed),
            ..myos_ui::Feeds::default()
        },
    );
    (test, back)
}

fn system_back(test: &mut TestingRunner, back: &flume::Sender<()>) {
    back.send(()).expect("the window listens");
    settle(test);
}

#[test]
fn the_system_back_goes_to_the_previous_onboarding_step_before_leaving() {
    use myos_app::settings::OnboardingStep;
    let harness = start("back-onboarding", Seed::Fresh, Theme::Dark);
    harness
        .core
        .settings()
        .pass_step(OnboardingStep::Welcome)
        .expect("welcome");
    let (mut test, back) = with_back(&harness, Nav::default(), support::phone(1.), (390., 844.));
    assert!(shows(&test, "Build muscle"), "on the goal step");
    system_back(&mut test, &back);
    assert!(shows(&test, "Get started"), "back on the welcome");
    assert!(!harness.recorder.calls().contains(&Recorded::DefaultBack));
    system_back(&mut test, &back);
    assert!(harness.recorder.calls().contains(&Recorded::DefaultBack));
}

#[test]
fn a_dialog_takes_the_back_and_escape_once() {
    let harness = start("back-dialog", Seed::Trained, Theme::Dark);
    let mut nav = Nav::default();
    nav.open_settings(Some(myos_ui::nav::Section::Account));
    let (mut test, back) = with_back(&harness, nav, support::phone(1.), (390., 844.));
    press(&mut test, "Delete this device's data");
    assert!(shows(&test, "Delete everything on this device?"));
    system_back(&mut test, &back);
    assert!(!shows(&test, "Delete everything on this device?"), "closed");
    assert!(shows(&test, "Account"), "the page under it stays");
    press(&mut test, "Delete this device's data");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    assert!(!shows(&test, "Delete everything on this device?"), "closed");
    assert!(shows(&test, "Account"), "Escape did not also go back");
}

#[test]
fn a_phone_leaves_the_professional_panel_and_its_back_stays_inside() {
    use myos_app::settings::PanelMode;
    let harness = start("back-pro", Seed::Trained, Theme::Dark);
    harness
        .core
        .settings()
        .set_panel_mode(PanelMode::Professional)
        .expect("mode");
    let mut nav = Nav::default();
    nav.push(myos_ui::nav::Route::History);
    let (mut test, back) = with_back(&harness, nav, support::phone(1.), (390., 844.));
    assert!(shows(&test, "The panel needs your account"));
    // The personal navigation under the panel is not popped.
    system_back(&mut test, &back);
    assert!(harness.recorder.calls().contains(&Recorded::DefaultBack));
    assert!(shows(&test, "The panel needs your account"));
    press(&mut test, "My training");
    assert_eq!(
        harness.core.settings().panel_mode().expect("mode"),
        PanelMode::Personal
    );
    assert!(shows(&test, "History"), "back where the personal side was");
}

#[test]
fn a_health_import_that_fails_says_why() {
    let harness = start("health-refused", Seed::FirstDay, Theme::Dark);
    harness
        .health
        .set(myos_app::health::HealthAvailability::Available);
    harness.health.refuse();
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    press(&mut test, "Import history");
    let said = "Permission was denied. You can allow it in the system settings.";
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !shows(&test, said) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        settle(&mut test);
    }
    assert!(shows(&test, said), "the failure reaches a toast");
}

#[test]
fn onboarding_connects_the_health_store_from_every_state() {
    use myos_app::health::HealthAvailability;
    use myos_app::settings::OnboardingStep;
    let harness = start("onboarding-health", Seed::Fresh, Theme::Dark);
    for step in OnboardingStep::ALL {
        if step != OnboardingStep::Connect {
            harness.core.settings().pass_step(step).expect("passed");
        }
    }
    harness.health.set(HealthAvailability::NotInstalled);
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    settle(&mut test);
    press(&mut test, "Install");
    assert_eq!(harness.health.opened(), 1, "the store's page opens");

    // Installed meanwhile: coming back to the app shows it.
    harness.health.set(HealthAvailability::Available);
    harness.core.set_foreground(true);
    settle(&mut test);
    harness.health.refuse();
    press(&mut test, "Connect");
    assert!(shows(
        &test,
        "You didn't allow access, so nothing was imported."
    ));
    press(&mut test, "Open Health Connect");
    assert_eq!(harness.health.opened(), 2, "its settings open");

    harness.health.allow();
    press(&mut test, "Try again");
    assert!(shows(&test, "Connected. Your data is in Myos."));
    assert!(harness.core.health().connected().expect("read"));

    // Without an account, a new visit still knows.
    let mut again = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    settle(&mut again);
    assert!(shows(&again, "Connected. Your data is in Myos."));
}
