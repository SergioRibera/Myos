//! Importing history from another app's file over a real database: a Strong
//! export picked, reviewed with its exercises matched (a candidate, the
//! library, one left out), imported, the same file refused, the import
//! undone; a Hevy export whose workout is already here skipped as a
//! duplicate; an unknown file and a cancelled picker.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Route, Tab};
use myos_ui::platform::{OpenKind, OpenOutcome, Recorded};
use support::{Seed, start};

const STRONG: &[u8] = include_bytes!("../../app/tests/fixtures/strong.csv");
const HEVY: &[u8] = include_bytes!("../../app/tests/fixtures/hevy.csv");
const UNKNOWN: &[u8] = include_bytes!("../../app/tests/fixtures/unknown.csv");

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

fn press(test: &mut TestingRunner, label: &str) {
    let at = in_view(test, label);
    test.click_at(at);
    settle(test);
}

fn expect(test: &TestingRunner, label: &str, why: &str) {
    assert!(shows(test, label), "{why}: {label:?} in {:?}", texts(test));
}

fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        test.render_to_file(dir.join(format!("{name}-dark-compact.png")));
    }
}

fn import_nav() -> Nav {
    let mut nav = Nav::default();
    nav.select(Tab::Me);
    nav.open_routines();
    nav.open_import();
    nav
}

fn sessions(harness: &support::Harness) -> usize {
    harness
        .core
        .training()
        .history(
            myos_core::volume::DaySpan::new(
                jiff::civil::date(2026, 11, 1),
                jiff::civil::date(2026, 11, 10),
            )
            .expect("span"),
        )
        .data()
        .map_or(0, Vec::len)
}

fn pick(test: &mut TestingRunner) {
    press(test, "Choose file");
    test.wait_until(Duration::from_secs(3), |test| {
        !shows(test, "Bring your workouts from another app")
            || test.query(&find::text_includes("cannot be read")).count() > 0
            || test
                .query(&find::text_includes("no date or exercise"))
                .count()
                > 0
    });
    settle(test);
}

#[test]
fn a_strong_export_is_reviewed_imported_and_undone() {
    let harness = start("import-strong", Seed::FirstDay, Theme::Dark);
    harness
        .recorder
        .queue_open(OpenOutcome::Opened(STRONG.to_vec()));
    let mut test = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    expect(&test, "Import history", "the import opened");
    snap(&mut test, "flow-import-start");
    pick(&mut test);
    assert!(
        harness
            .recorder
            .calls()
            .contains(&Recorded::Opened(OpenKind::Csv))
    );
    expect(&test, "FROM STRONG", "the source is told");
    expect(&test, "2 workouts · 4 sets", "what the file holds");
    expect(&test, "3 rows cannot be read and stay out", "skipped rows");
    expect(&test, "Line 5: a rest timer, not a set", "a rest timer row");
    snap(&mut test, "flow-import-review");

    // The pulldown: picked from the library.
    press(&mut test, "Lat Pulldown (Cable)");
    expect(&test, "Search the library", "the match sheet opened");
    press(&mut test, "Search the library");
    expect(&test, "Which exercise is it?", "the library to match");
    // Searched by its name first; nothing like it in the catalog here.
    expect(&test, "No exercise matches", "searched as Lat Pulldown");
    press(&mut test, "Clear filters");
    press(&mut test, "Remo con mancuerna");
    expect(&test, "As Remo con mancuerna", "matched from the library");
    // The squat: left out.
    press(&mut test, "Squat (Barbell)");
    press(&mut test, "Do not import this exercise");
    expect(&test, "Not matched: its sets stay out", "left out");

    let before = sessions(&harness);
    press(&mut test, "Import 1 workout");
    expect(&test, "IMPORTED", "the import ran");
    snap(&mut test, "flow-import-done");
    assert_eq!(sessions(&harness), before + 1, "one session written");

    // The same file again is refused.
    harness
        .recorder
        .queue_open(OpenOutcome::Opened(STRONG.to_vec()));
    let mut again = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    pick(&mut again);
    // A fresh review matches the squat again.
    press(&mut again, "Import 2 workouts");
    expect(&again, "That file was already imported.", "refused");

    // Undone from the result.
    press(&mut test, "Undo import");
    expect(&test, "Undo this import?", "asks first");
    let undo = test
        .query(&find::text("Undo import"))
        .all()
        .last()
        .map(freya_testing::TestingNode::center)
        .expect("the dialog's button");
    test.click_at(undo);
    settle(&mut test);
    assert_eq!(sessions(&harness), before, "the session is gone");
}

#[test]
fn a_workout_already_here_is_skipped_and_bad_files_are_told() {
    let harness = start("import-hevy", Seed::FirstDay, Theme::Dark);
    harness
        .recorder
        .queue_open(OpenOutcome::Opened(HEVY.to_vec()));
    let mut test = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    pick(&mut test);
    expect(&test, "FROM HEVY", "Hevy's export");
    press(&mut test, "Import 1 workout");
    expect(&test, "IMPORTED", "imported once");

    // The same workout in another file (one line less): a duplicate.
    let mut shorter = HEVY.to_vec();
    let cut = shorter
        .iter()
        .rposition(|byte| *byte == b'\n')
        .and_then(|end| shorter[..end].iter().rposition(|byte| *byte == b'\n'))
        .expect("lines");
    shorter.truncate(cut + 1);
    harness.recorder.queue_open(OpenOutcome::Opened(shorter));
    let mut again = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    pick(&mut again);
    press(&mut again, "Import 1 workout");
    expect(
        &again,
        "1 workout was already here and was skipped.",
        "a duplicate",
    );

    harness
        .recorder
        .queue_open(OpenOutcome::Opened(UNKNOWN.to_vec()));
    let mut unknown = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    pick(&mut unknown);
    assert!(
        unknown
            .query(&find::text_includes("no date or exercise column"))
            .count()
            > 0,
        "an unknown file: {:?}",
        texts(&unknown)
    );
    snap(&mut unknown, "flow-import-unknown");

    harness
        .recorder
        .queue_open(OpenOutcome::Opened(vec![0xff, 0xfe, 0x00]));
    let mut binary = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    pick(&mut binary);
    expect(
        &binary,
        "That file cannot be read as a CSV export.",
        "not text",
    );

    // Closing the picker leaves the screen as it was.
    let mut cancelled = support::window(&harness, import_nav(), support::phone(1.), (390., 844.));
    press(&mut cancelled, "Choose file");
    settle(&mut cancelled);
    expect(
        &cancelled,
        "Bring your workouts from another app",
        "nothing changed",
    );
    assert_eq!(cancelled.query(&find::text_includes("cannot")).count(), 0);
    let _ = Route::Import;
}
