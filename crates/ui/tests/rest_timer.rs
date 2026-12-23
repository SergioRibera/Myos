//! The rest timer after a logged set counts down while the session is on
//! screen. It moves the app's clock, so this binary is its own.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Route};
use support::{Seed, start};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

#[test]
fn the_rest_timer_counts_down() {
    let harness = start("rest-timer", Seed::Live, Theme::Dark);
    let mut nav = Nav::default();
    nav.push(Route::Live);
    let mut test = support::window(&harness, nav, support::desktop(), (1280., 1600.));
    let done = myos_ui::catalog().text("live-set-done");
    let at = test
        .query(&find::text(&done))
        .all()
        .last()
        .map(freya_testing::TestingNode::center)
        .expect("the set logger is on screen");
    test.click_at(at);
    settle(&mut test);
    assert!(shows(&test, "1:30"), "the rest starts at its full length");
    support::advance_clock(Duration::from_secs(12));
    // The session's clock ticks every second.
    test.poll(Duration::from_millis(50), Duration::from_millis(1_300));
    test.sync_and_update();
    assert!(
        shows(&test, "1:18"),
        "twelve seconds later the timer shows what is left"
    );
}
