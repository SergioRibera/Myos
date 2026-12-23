//! The plan end to end over a real database: an event added from the plan
//! with its proposed taper adjusted and accepted, a name refused in place;
//! a calibration test run from Hoy, attempt by attempt; Hoy switching
//! between the calibration week, a deload week with its check-in, the
//! ordinary week and a professional's routine.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::plan::{Multiplier, Phase, PhaseKind};
use myos_core::profile::Theme;
use myos_ui::nav::Nav;
use support::{Seed, exercise, start, today};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

fn texts(test: &TestingRunner) -> Vec<String> {
    test.find_many(|node, _| node.text())
}

/// Where the first text reading `label` is, scrolled into view.
fn in_view(test: &mut TestingRunner, label: &str) -> freya::prelude::CursorPoint {
    for _ in 0..12 {
        let center = test
            .query(&find::text(label))
            .all()
            .first()
            .map(freya_testing::TestingNode::center);
        match center {
            Some(at) if at.y > 640. => test.scroll_at((at.x, 400.), (0., -150.)),
            Some(at) if at.y < 40. => test.scroll_at((at.x, 400.), (0., 150.)),
            _ => break,
        }
        settle(test);
    }
    test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen: {:?}", texts(test)),
        freya_testing::TestingNode::center,
    )
}

/// Press the first text reading `label`, scrolling it into view first.
fn press(test: &mut TestingRunner, label: &str) {
    let at = in_view(test, label);
    test.click_at(at);
    settle(test);
}

fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

fn plan_nav() -> Nav {
    let mut nav = Nav::default();
    nav.open_plan();
    nav
}

fn days(from: i64, to: i64, kind: PhaseKind) -> Phase {
    let day = |offset: i64| {
        today()
            .checked_add(jiff::Span::new().days(offset))
            .expect("day")
    };
    Phase {
        starts_on: day(from),
        ends_on: day(to),
        kind,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    }
}

#[test]
fn an_event_is_added_with_its_taper_adjusted_and_accepted() {
    let harness = start("plan-flow-event", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, plan_nav(), support::phone(1.), (390., 844.));
    assert!(
        shows(&test, "You have no plan yet"),
        "the plan starts empty"
    );
    press(&mut test, "Add an event or competition");
    assert!(shows(&test, "New event"), "the form opened");

    // A name past the limit is refused in place.
    press(&mut test, "Fight");
    test.write_text("x".repeat(121));
    settle(&mut test);
    assert!(shows(&test, "Use at most 120 characters."));
    snap(&mut test, "plan-flow-event-error");
    press(&mut test, "Save");
    assert!(
        harness.core.plan().overview().data().is_none(),
        "nothing saved: {:?}",
        harness.core.plan().overview()
    );
    drop(test);

    let mut test = support::window(&harness, plan_nav(), support::phone(1.), (390., 844.));
    press(&mut test, "Add an event or competition");
    assert!(
        shows(&test, "Taper the last 2 weeks"),
        "a main event is proposed two weeks of taper: {:?}",
        texts(&test)
    );
    press(&mut test, "Adjust weeks");
    // The stepper's plus sits at the end of the row of its value.
    let value = in_view(&mut test, "2");
    test.click_at((390. - 20. - 24., value.y));
    settle(&mut test);
    assert!(shows(&test, "Taper the last 3 weeks"));
    // The name last: a focused field keeps the page on it.
    for _ in 0..6 {
        test.scroll_at((200., 300.), (0., 150.));
        settle(&mut test);
    }
    press(&mut test, "Fight");
    test.write_text("Pelea amateur");
    settle(&mut test);
    snap(&mut test, "plan-flow-event-proposal");
    press(&mut test, "Save");

    let view = harness.core.plan().overview();
    let view = view.data().expect("a plan now");
    let event = view
        .events
        .iter()
        .find(|row| row.event.name == "Pelea amateur")
        .expect("the event");
    let taper = view
        .phases
        .iter()
        .find(|row| row.phase.kind == PhaseKind::Taper)
        .expect("the taper");
    assert_eq!(
        (taper.phase.starts_on, taper.phase.ends_on),
        (
            event
                .event
                .on
                .checked_sub(jiff::Span::new().days(21))
                .expect("day"),
            event.event.on
        ),
        "three weeks of taper ending on the event"
    );
    assert_eq!(view.current.kind, PhaseKind::Accumulation);
    assert!(view.proposals.is_empty(), "nothing left to propose");
    assert!(shows(&test, "Pelea amateur"), "back on the plan with it");
    snap(&mut test, "plan-flow-event-saved");
}

#[test]
fn a_calibration_test_runs_from_hoy() {
    let harness = start("plan-flow-calibration", Seed::Routines, Theme::Dark);
    harness
        .core
        .plan()
        .add_phase(days(-2, 11, PhaseKind::Calibration))
        .expect("calibration");
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    assert!(shows(&test, "Getting to know your body"));
    press(&mut test, "Start test");
    assert!(
        shows(&test, "Strength test"),
        "P4 opened: {:?}",
        texts(&test)
    );
    assert!(shows(&test, "Press de banca") && shows(&test, "1 of 2"));
    // The answer, under the numbered steps.
    in_view(&mut test, "How many more could you have done?");
    let answer = test
        .query(&find::text("2"))
        .all()
        .iter()
        .map(freya_testing::TestingNode::center)
        .find(|at| at.x > 100.)
        .expect("the answer 2");
    test.click_at(answer);
    settle(&mut test);
    snap(&mut test, "plan-flow-calibration-answered");
    press(&mut test, "Save attempt");
    let results = harness.core.plan().calibrations(exercise(support::BENCH));
    let results = results.data().expect("one result");
    assert_eq!(results.len(), 1);
    let result = results[0].1;
    assert_eq!(result.rir.map(myos_core::session::Rir::get), Some(2));
    assert!(result.set.is_some(), "the attempt is a logged set");
    assert!(shows(&test, "Estimated working weight"));
    assert!(shows(&test, "Right on target"));
    snap(&mut test, "plan-flow-calibration-result");
    press(&mut test, "Next exercise");
    assert!(
        shows(&test, "Elevación lateral") && shows(&test, "2 of 2"),
        "the next test: {:?}",
        texts(&test)
    );
    press(&mut test, "Close");
    assert!(
        harness
            .core
            .training()
            .live_session()
            .expect("read")
            .is_some(),
        "closing without finishing keeps the attempts' session"
    );
    assert!(
        harness.core.plan().finish_calibration().expect("finished"),
        "a session with only attempts ends"
    );
}

#[test]
fn hoy_follows_the_plan_and_the_check_in_is_saved() {
    let harness = start("plan-flow-today", Seed::Routines, Theme::Dark);
    // Sheets at rest at once: the check-in sheet is answered right away.
    let mut calm = support::phone(1.);
    calm.reduced_motion = true;
    let mut test = support::window(&harness, Nav::default(), calm, (390., 844.));
    assert!(
        shows(&test, "Start Day B · Tirón") && shows(&test, "Day B · Tirón"),
        "the own routine's day leads"
    );
    let plan = harness.core.plan();
    let deload = plan
        .add_phase(days(-2, 4, PhaseKind::Deload))
        .expect("deload");
    settle(&mut test);
    assert!(shows(&test, "DELOAD WEEK") && shows(&test, "Tirón · deload version"));
    assert!(shows(&test, "2 × 6–8 (was 4)"));
    press(&mut test, "Answer");
    // Energy "Good", then stress "A little" (the first scale offering it).
    press(&mut test, "Good");
    press(&mut test, "A little");
    press(&mut test, "Save");
    let check_in = harness.core.wellbeing().check_in(today());
    let check_in = check_in
        .data()
        .and_then(|view| view.check_in.clone())
        .expect("saved");
    assert_eq!(
        (
            check_in.energy.map(myos_core::wellbeing::Score::get),
            check_in.stress.map(myos_core::wellbeing::Score::get)
        ),
        (Some(4), Some(2))
    );
    assert!(shows(&test, "Energy 4/5 · Stress 2/5"));

    plan.add_phase(days(0, 13, PhaseKind::Calibration))
        .expect("calibration");
    settle(&mut test);
    assert!(
        shows(&test, "Getting to know your body"),
        "calibration leads"
    );
    press(&mut test, "Already train often? Skip calibration");
    assert!(shows(&test, "DELOAD WEEK"), "back to the deload week");
    plan.delete_phase(deload).expect("deleted");
    settle(&mut test);
    assert!(
        shows(&test, "Start Day B · Tirón"),
        "the own routine's day again"
    );

    let professional = start("plan-flow-pro", Seed::Professional, Theme::Dark);
    let mut test = support::window(
        &professional,
        Nav::default(),
        support::phone(1.),
        (390., 844.),
    );
    assert!(shows(&test, "Martina"), "the professional is named");
    press(&mut test, "Start Day A · Empuje");
    let live = professional
        .core
        .training()
        .live_session()
        .expect("read")
        .expect("started");
    assert!(live.routine_day.is_some(), "the session follows the day");
    assert!(shows(&test, "Empuje"));
}

#[test]
fn the_earlier_deload_switch_is_kept_in_the_preferences() {
    let harness = start("plan-effort", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, plan_nav(), support::phone(1.), (390., 844.));
    let preferences = || {
        harness
            .core
            .settings()
            .view()
            .data()
            .map(|view| view.preferences.effort_deload)
    };
    assert_eq!(preferences(), Some(true), "on by default");
    let row = in_view(
        &mut test,
        "Bring the deload forward when effort rises at the same weights",
    );
    let switch = test
        .query(&find::role(freya::prelude::AccessibilityRole::Switch))
        .all()
        .into_iter()
        .map(|node| node.center())
        .min_by(|a, b| (a.y - row.y).abs().total_cmp(&(b.y - row.y).abs()))
        .expect("the switch beside it");
    test.click_at(switch);
    settle(&mut test);
    assert_eq!(preferences(), Some(false), "turned off and saved");
    test.click_at(switch);
    settle(&mut test);
    assert_eq!(preferences(), Some(true), "on again");
}
