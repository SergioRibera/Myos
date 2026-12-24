//! A tab opened again shows what changed while another one was on screen.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_core::profile::Theme;
use myos_ui::nav::Nav;
use support::{Seed, start};

fn open(test: &mut TestingRunner, tab: &str) {
    let label = myos_ui::catalog().text(tab);
    let at = test
        .query(&find::text(&label))
        .all()
        .last()
        .map(freya_testing::TestingNode::center)
        .expect("the tab is on screen");
    test.click_at(at);
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, part: &str) -> bool {
    test.find_many(|node, _| node.text())
        .iter()
        .any(|text| text.contains(part))
}

#[test]
fn a_weight_logged_on_another_tab_is_there_on_return() {
    let harness = start("tab-return", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, Nav::default(), support::phone(1.), (390., 2400.));
    open(&mut test, "nav-me");
    assert!(shows(&test, "78.4"), "the weight is on this tab");
    open(&mut test, "nav-today");
    harness
        .core
        .body()
        .record(&BodyMeasurement {
            kind: MeasurementKind::Weight,
            side: None,
            method: MeasurementMethod::Scale,
            value: 70_300,
            measured_at: jiff::Timestamp::from_millisecond(support::NOW_MS).expect("instant"),
            day: harness.core.today(),
            source: MeasurementSource::Manual,
            note: None,
        })
        .expect("weight logged");
    open(&mut test, "nav-me");
    // The trend, which the new weight pulls down.
    assert!(shows(&test, "74.3"), "the tab counts the new weight");
    assert!(!shows(&test, "78.4"), "nothing of the old one is left");
}
