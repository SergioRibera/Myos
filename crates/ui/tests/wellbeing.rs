//! The daily check-in from Hoy (answered, saved, shown with what it left
//! for training, cleared), and the cycle: a period logged from the cycle
//! screen, the forecast it gives, then three more cycles and the estimated
//! fertile window with its notice.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_app::platform::{LocalDestination, NotificationPermission};
use myos_core::cycle::{CycleSettings, Period, Toggle};
use myos_core::profile::{Profile, Sex, Theme};
use myos_ui::nav::{Nav, Route, Tab};
use support::{Seed, start, today};

/// A phone whose sheets are at rest at once (reduced motion).
fn calm_phone() -> myos_uikit::Environment {
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    environment
}

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn texts(test: &TestingRunner) -> Vec<String> {
    test.find_many(|node, _| node.text())
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

/// Whether some text on screen contains `part`.
fn shows_part(test: &TestingRunner, part: &str) -> bool {
    texts(test).iter().any(|text| text.contains(part))
}

/// Press the first text reading `label`, scrolling it into view first.
fn press(test: &mut TestingRunner, label: &str) {
    for _ in 0..16 {
        let center = test
            .query(&find::text(label))
            .all()
            .first()
            .map(freya_testing::TestingNode::center);
        match center {
            Some(at) if at.y > 760. => test.scroll_at((at.x, 400.), (0., -150.)),
            Some(at) if at.y < 40. => test.scroll_at((at.x, 400.), (0., 150.)),
            _ => break,
        }
        settle(test);
    }
    let at = test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen: {:?}", texts(test)),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

#[test]
fn the_daily_check_in_is_answered_from_hoy_and_cleared() {
    let harness = start("wellbeing-check-in", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, Nav::default(), calm_phone(), (390., 844.));
    assert!(shows(
        &test,
        "Your daily check-in, before training: how you slept, your energy and how your body feels."
    ));
    assert!(!shows(&test, "Remind me"), "offered once it is answered");
    press(&mut test, "Answer");
    assert!(shows(&test, "Not logged"), "no sleep yet");
    press(&mut test, "Drained");
    // Sleep: 7 h from nothing, then half an hour less.
    let increase = test
        .query(&find::role(freya::prelude::AccessibilityRole::Button))
        .all()
        .into_iter()
        .filter(|node| node.text().is_none())
        .count();
    assert!(increase > 0);
    press(&mut test, "Very badly");
    press(&mut test, "Save");
    let view = harness.core.wellbeing().check_in(today());
    let saved = view
        .data()
        .and_then(|view| view.check_in.clone())
        .expect("saved");
    assert_eq!(saved.energy.map(myos_core::wellbeing::Score::get), Some(1));
    assert_eq!(
        saved.sleep_quality.map(myos_core::wellbeing::Score::get),
        Some(1)
    );
    // Energy 1 is a day to go easy, shown on Hoy with what was answered.
    assert!(shows(&test, "Day to go easy"), "{:?}", texts(&test));
    assert!(shows_part(&test, "Energy 1/5"));
    assert!(shows(&test, "You told us how you woke up"));

    // Now it offers to ask every morning; the permission is asked on yes.
    assert_eq!(
        harness.core.reminders().permission(),
        NotificationPermission::NotDetermined
    );
    press(&mut test, "Remind me");
    assert!(shows_part(&test, "Done: we remind you every morning at"));
    assert!(harness.core.reminders().reminds_check_in().expect("read"));

    press(&mut test, "Earlier days");
    assert!(shows(&test, "How you've been"));
    assert!(shows(&test, "No earlier days yet"));
    press(&mut test, "Change");
    press(&mut test, "Clear this day");
    // The dialog's confirm reads the same.
    let confirm = test
        .query(&find::text("Clear this day"))
        .all()
        .last()
        .map(freya_testing::TestingNode::center)
        .expect("confirm");
    test.click_at(confirm);
    settle(&mut test);
    assert!(
        harness
            .core
            .wellbeing()
            .check_in(today())
            .data()
            .and_then(|view| view.check_in.clone())
            .is_none(),
        "cleared"
    );
}

fn tracking(name: &str) -> support::Harness {
    let harness = start(name, Seed::Trained, Theme::Dark);
    harness
        .core
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1994),
            sex: Some(Sex::Female),
            ..Profile::default()
        })
        .expect("profile");
    harness
        .core
        .wellbeing()
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            typical_cycle_days: Some(28),
            ..CycleSettings::default()
        })
        .expect("tracking");
    harness
}

fn cycle_nav() -> Nav {
    let mut nav = Nav::default();
    nav.select(Tab::Me);
    nav.push(Route::Cycle);
    nav
}

#[test]
fn a_logged_period_gives_a_forecast_and_cycles_give_the_fertile_estimate() {
    let harness = tracking("wellbeing-cycle");
    let mut test = support::window(&harness, cycle_nav(), calm_phone(), (390., 844.));
    assert!(shows(&test, "Log your first period"), "{:?}", texts(&test));
    press(&mut test, "Period started today");
    let view = harness.core.wellbeing().cycle();
    let view = view.data().expect("cycle");
    assert_eq!(view.periods.len(), 1);
    assert_eq!(view.periods[0].start, today());
    assert!(shows(&test, "NEXT PERIOD (ESTIMATE)"));
    assert!(shows(&test, "Low confidence"));
    assert!(shows(
        &test,
        "It rests on the usual length you gave, not on logged cycles yet."
    ));
    assert!(shows(
        &test,
        "Log at least three cycles to see an estimate."
    ));
    // The same button now ends it: still today, so it opens the period.
    assert!(shows(&test, "See the period"));

    // Three earlier cycles of 28 days: the fertile window appears.
    let wellbeing = harness.core.wellbeing();
    wellbeing.delete_period(today()).expect("undo");
    for weeks in [12_i64, 8, 4] {
        let start = today()
            .checked_sub(jiff::Span::new().days(weeks * 7))
            .expect("start");
        wellbeing
            .record_period(&Period {
                end: start.checked_add(jiff::Span::new().days(4)).ok(),
                ..Period::starting(start)
            })
            .expect("period");
    }
    settle(&mut test);
    press(&mut test, "Period started today");
    assert!(
        shows(&test, "ESTIMATED FERTILE WINDOW"),
        "{:?}",
        texts(&test)
    );
    assert!(shows(&test, "Estimate"));
    assert!(shows(
        &test,
        "An estimate, not a contraception method: don't use it to avoid or plan a pregnancy."
    ));
    assert!(shows(
        &test,
        "An estimate from the length of your past cycles. It is not a contraception method and does not confirm ovulation."
    ));

    // A day log from the calendar's day.
    press(&mut test, "Log today");
    press(&mut test, "Medium");
    press(&mut test, "Cramps");
    press(&mut test, "Save");
    let log = harness
        .core
        .wellbeing()
        .cycle_day(today())
        .expect("read")
        .expect("logged");
    assert_eq!(log.flow, Some(myos_core::cycle::Flow::Medium));
    assert_eq!(log.symptoms, [myos_core::cycle::Symptom::Cramps]);
}

#[test]
fn tapped_notifications_open_the_check_in_and_the_session_summary() {
    let harness = start("wellbeing-taps", Seed::Trained, Theme::Dark);
    let (tap, taps) = flume::unbounded();
    let feeds = myos_ui::Feeds {
        reminders: Some(taps),
        ..myos_ui::Feeds::default()
    };
    let mut nav = Nav::default();
    nav.select(Tab::Me);
    let mut test = support::window_with(&harness, nav, calm_phone(), (390., 844.), feeds);
    tap.send(LocalDestination::CheckIn).expect("open");
    settle(&mut test);
    assert!(shows(&test, "How did you wake up today?"));
    assert!(shows(&test, "Drained"), "the sheet asks");

    let training = harness.core.training();
    let history = training.history(myos_core::volume::DaySpan::iso_week(today()));
    let last = history.data().expect("sessions")[0].clone();
    tap.send(LocalDestination::Summary {
        session: last.id,
        day: last.day,
    })
    .expect("open");
    settle(&mut test);
    assert!(!shows(&test, "Drained"), "the sheet gave way");
    assert!(shows(&test, "See and edit the sets"), "{:?}", texts(&test));
}

#[test]
fn a_declined_reminder_is_not_offered_again_and_settings_still_has_it() {
    use myos_core::wellbeing::{DailyCheckIn, Score};
    let harness = start("wellbeing-decline", Seed::Trained, Theme::Dark);
    let mut check_in = DailyCheckIn::new(today());
    check_in.energy = Score::new(4);
    harness
        .core
        .wellbeing()
        .save_check_in(&check_in)
        .expect("saved");
    let mut test = support::window(&harness, Nav::default(), calm_phone(), (390., 844.));
    press(&mut test, "Not now");
    assert!(!shows(&test, "Remind me"));

    let mut nav = Nav::default();
    nav.open_settings(Some(myos_ui::nav::Section::Notifications));
    let mut test = support::window(&harness, nav, calm_phone(), (390., 844.));
    assert!(shows_part(&test, "Suggested"));
    press(&mut test, "Morning check-in");
    assert!(harness.core.reminders().reminds_check_in().expect("read"));
    assert!(!shows_part(&test, "Suggested"), "a reminder of its own now");
}
