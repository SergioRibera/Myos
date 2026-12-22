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
        .session(live.id, live.day, None)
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

    // The logged set opens for editing.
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
            .session(live.id, live.day, None)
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
    settle(&mut test);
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
