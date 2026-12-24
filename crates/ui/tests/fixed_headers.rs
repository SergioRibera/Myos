//! Every screen keeps its header in place while its content scrolls.

mod support;

use freya::prelude::*;
use freya_testing::{TestingRunner, find};
use myos_core::profile::Theme;
use myos_ui::nav::Route;
use support::routes::{PHONES, at, eating, settle, snap, trained};
use support::{Harness, Seed};

fn heading(test: &TestingRunner) -> Option<Area> {
    test.query(&find::role(AccessibilityRole::Heading))
        .all()
        .first()
        .map(|node| node.layout().area)
}

fn keeps_its_header(harness: &Harness, name: &str, route: &Route) {
    let mut test = support::window(harness, at(route), support::phone(1.), PHONES[1]);
    settle(&mut test);
    let before = heading(&test).unwrap_or_else(|| panic!("{name} has a heading"));
    for _ in 0..6 {
        test.scroll_at((180., 560.), (0., -400.));
        settle(&mut test);
    }
    snap(&mut test, &format!("scrolled-{name}"));
    assert_eq!(heading(&test), Some(before), "{name} keeps its header");
}

/// How many tests share the screens, so they run at the same time.
const PARTS: usize = 5;

/// Checks one of every [`PARTS`] screens over the trained weeks.
fn trained_part(part: usize) {
    let harness = support::start(&format!("fixed-headers-{part}"), Seed::Trained, Theme::Dark);
    for (name, route) in trained(&harness).into_iter().skip(part).step_by(PARTS) {
        keeps_its_header(&harness, name, &route);
    }
}

#[test]
fn headers_stay_while_the_content_scrolls_1() {
    trained_part(0);
}

#[test]
fn headers_stay_while_the_content_scrolls_2() {
    trained_part(1);
}

#[test]
fn headers_stay_while_the_content_scrolls_3() {
    trained_part(2);
}

#[test]
fn headers_stay_while_the_content_scrolls_4() {
    trained_part(3);
}

#[test]
fn headers_stay_while_the_content_scrolls_5() {
    trained_part(4);
}

#[test]
fn diet_headers_stay_while_the_content_scrolls() {
    let harness = support::start("fixed-headers-diet", Seed::Diet, Theme::Dark);
    for (name, route) in eating() {
        keeps_its_header(&harness, name, &route);
    }
}
