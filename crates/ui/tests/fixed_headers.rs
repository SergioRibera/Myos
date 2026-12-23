//! Every screen keeps its header in place while its content scrolls, and
//! no text is cut on narrow phones, in both languages and at large text.

mod support;

use freya::prelude::*;
use freya_testing::{TestingRunner, find};
use myos_core::muscle::Muscle;
use myos_core::profile::Theme;
use myos_ui::nav::{LibraryPurpose, Nav, Route, Section};
use support::cut::cut_texts;
use support::{Harness, Seed, exercise};

/// Phone sizes: the smallest Android width, and a common one.
const PHONES: [(f32, f32); 2] = [(320., 640.), (360., 740.)];

fn settle(test: &mut TestingRunner) {
    test.sync_and_update();
    test.poll_n(std::time::Duration::from_millis(16), 20);
    test.sync_and_update();
}

/// The screens over the trained weeks, by name.
fn trained(harness: &Harness) -> Vec<(&'static str, Route)> {
    let week = harness
        .core
        .training()
        .history(myos_core::volume::DaySpan::iso_week(support::today()));
    let mut screens = vec![
        ("muscle", Route::Muscle(Muscle::Chest)),
        ("missing", Route::Missing),
        ("exercise", Route::Exercise(exercise(support::RDL))),
        ("library", Route::Library(LibraryPurpose::Browse)),
        ("history", Route::History),
        ("routines", Route::Routines),
        ("routine-editor", Route::RoutineEditor(None)),
        ("plan", Route::Plan),
        ("event", Route::Event(None)),
        ("projection", Route::Projection),
        ("cycle", Route::Cycle),
        ("import", Route::Import),
        ("settings", Route::Settings(None)),
    ];
    if let myos_app::Screen::Ready(cards) = week
        && let Some(card) = cards.first()
    {
        screens.push(("session", Route::Session(card.id, card.day)));
    }
    for (name, section) in [
        ("settings-account", Section::Account),
        ("settings-appearance", Section::Appearance),
        ("settings-units", Section::Units),
        ("settings-goal", Section::Goal),
        ("settings-body", Section::Body),
        ("settings-equipment", Section::Equipment),
        ("settings-ranges", Section::Ranges),
        ("settings-cycle", Section::Cycle),
        ("settings-export", Section::Export),
        ("settings-about", Section::About),
    ] {
        screens.push((name, Route::Settings(Some(section))));
    }
    screens
}

/// The screens over a followed nutrition plan.
fn eating() -> Vec<(&'static str, Route)> {
    vec![
        ("diet", Route::Diet(None)),
        ("nutrition-plan", Route::NutritionPlan),
        ("nutrition-editor", Route::NutritionPlanEditor),
    ]
}

fn at(route: &Route) -> Nav {
    let mut nav = Nav::default();
    if matches!(route, Route::RoutineEditor(_)) {
        nav.push(Route::Routines);
    }
    nav.push(route.clone());
    nav
}

fn heading(test: &TestingRunner) -> Option<Area> {
    test.query(&find::role(AccessibilityRole::Heading))
        .all()
        .first()
        .map(|node| node.layout().area)
}

fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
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

#[test]
fn headers_stay_while_the_content_scrolls() {
    let harness = support::start("fixed-headers", Seed::Trained, Theme::Dark);
    for (name, route) in trained(&harness) {
        keeps_its_header(&harness, name, &route);
    }
    let harness = support::start("fixed-headers-diet", Seed::Diet, Theme::Dark);
    for (name, route) in eating() {
        keeps_its_header(&harness, name, &route);
    }
}

#[test]
fn no_text_is_cut_on_narrow_phones() {
    let mut cut = Vec::new();
    let trained_weeks = support::start("cut-texts", Seed::Trained, Theme::Dark);
    let plan = support::start("cut-texts-diet", Seed::Diet, Theme::Dark);
    for language in ["en", "es"] {
        support::interface_language(language);
        let screens = trained(&trained_weeks)
            .into_iter()
            .map(|screen| (&trained_weeks, screen))
            .chain(eating().into_iter().map(|screen| (&plan, screen)));
        for (harness, (name, route)) in screens {
            for (size, scale) in [(PHONES[0], 1.), (PHONES[1], 1.), (PHONES[1], 2.)] {
                let mut test = support::window(harness, at(&route), support::phone(scale), size);
                settle(&mut test);
                let label = format!("{name}-{language}-{}-{scale}", size.0);
                snap(&mut test, &label);
                cut.extend(
                    cut_texts(&test)
                        .into_iter()
                        .map(|text| format!("{label}: {text}")),
                );
            }
        }
    }
    support::interface_language("en");
    assert!(cut.is_empty(), "{} cut:\n{}", cut.len(), cut.join("\n"));
}
