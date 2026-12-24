//! No text is cut while training on narrow phones, in both languages and at
//! large text: the open session, a strength test, the summary and Hoy.

mod support;

use freya_testing::TestingRunner;
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Route};
use support::cut::cut_texts;
use support::{Harness, Seed, exercise};

/// Phone sizes: the smallest Android width, and a common one.
const PHONES: [(f32, f32); 2] = [(320., 640.), (360., 740.)];

fn settle(test: &mut TestingRunner) {
    test.sync_and_update();
    test.poll_n(std::time::Duration::from_millis(16), 20);
    test.sync_and_update();
}

fn at(route: &Route) -> Nav {
    let mut nav = Nav::default();
    nav.push(route.clone());
    nav
}

fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

/// Training today: the open session, with and without a routine, a test
/// and the summary of a session with exercises left.
fn screens() -> Vec<(&'static str, Harness, Nav)> {
    let start = |name: &str, seed| support::start(name, seed, Theme::Dark);
    let live = start("cut-live", Seed::Live);
    let routine = start("cut-live-routine", Seed::RoutineLive);
    let left = start("cut-summary", Seed::RoutineLive);
    let session = left
        .core
        .training()
        .live_session()
        .expect("read")
        .expect("live");
    left.core.training().end_session(session.id).expect("ended");
    let test = start("cut-calibration", Seed::Routines);
    vec![
        ("live", live, at(&Route::Live)),
        ("live-routine", routine, at(&Route::Live)),
        (
            "summary",
            left,
            at(&Route::Summary(session.id, session.day)),
        ),
        (
            "calibration",
            test,
            at(&Route::Calibration(exercise(support::BENCH))),
        ),
        ("today", start("cut-today", Seed::Trained), Nav::default()),
        (
            "today-routine",
            start("cut-today-routine", Seed::Routines),
            Nav::default(),
        ),
        (
            "today-first",
            start("cut-today-first", Seed::FirstDay),
            Nav::default(),
        ),
    ]
}

#[test]
fn no_text_is_cut_while_training() {
    let screens = screens();
    let mut cut = Vec::new();
    for language in ["en", "es"] {
        support::interface_language(language);
        for (name, harness, nav) in &screens {
            for (size, scale) in [(PHONES[0], 1.), (PHONES[1], 1.), (PHONES[1], 2.)] {
                let mut test = support::window(harness, nav.clone(), support::phone(scale), size);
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
