//! The exercise movements on the exercise page and the technique sheet:
//! both bodies in both themes, playing, pausing, turning, and leaving the
//! page free to scroll. With `MYOS_UI_SNAPSHOT=<dir>` the renders are
//! written there.

#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

mod support;

use std::time::{Duration, Instant};

use freya::prelude::*;
use freya_testing::TestingRunner;
use myos_core::exercise::ExerciseId;
use myos_core::profile::{Preferences, Profile, Sex, Theme};
use myos_core::starter::catalog_exercise_id;
use myos_ui::nav::{Nav, Route, Sheet, Tab};
use support::{CatalogFile, Harness, Seed, start_in};

const PHONE: (f32, f32) = (390., 844.);
const SLUGS: [&str; 3] = [
    "bodyweight-squat",
    "seated-cable-rows",
    "dumbbell-bench-press",
];

fn harness(name: &str, language: &str) -> Harness {
    start_in(
        name,
        Seed::Live,
        Theme::Dark,
        language,
        CatalogFile::WithMovements,
    )
}

fn page(exercise: ExerciseId) -> Nav {
    let mut nav = Nav::default();
    nav.select(Tab::Progress);
    nav.push(Route::Exercise(exercise));
    nav
}

fn sheet(exercise: ExerciseId) -> Nav {
    let mut nav = Nav::default();
    nav.select(Tab::Today);
    nav.push(Route::Live);
    nav.open(Sheet::Technique(exercise));
    nav
}

fn dress(harness: &Harness, theme: Theme, sex: Sex) {
    let settings = harness.core.settings();
    settings
        .set_preferences(&Preferences {
            theme,
            ..Preferences::default()
        })
        .unwrap();
    let mut profile = settings
        .view()
        .data()
        .map_or_else(Profile::default, |view| view.profile.clone());
    profile.sex = Some(sex);
    settings.set_profile(&profile).unwrap();
}

/// Keep the window on screen for `time`: it is painted over and over, as a
/// real one is.
fn show(test: &mut TestingRunner, time: Duration) {
    let start = Instant::now();
    while start.elapsed() < time {
        test.render_to_surface();
        test.poll_n(Duration::from_millis(4), 1);
    }
}

fn png(test: &mut TestingRunner) -> Vec<u8> {
    test.render().as_bytes().to_vec()
}

/// Paint until the picture stops changing.
fn rest(test: &mut TestingRunner) -> Vec<u8> {
    let start = Instant::now();
    let mut last = png(test);
    loop {
        show(test, Duration::from_millis(150));
        let next = png(test);
        if next == last {
            return next;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "it never comes to rest"
        );
        last = next;
    }
}

/// Where the movement is and what it is announced as.
fn view(test: &TestingRunner) -> Option<(Area, String)> {
    test.find(|node, element| {
        let label = element.accessibility().builder.label()?.to_owned();
        (label.starts_with("Pause the movement") || label.starts_with("Play the movement"))
            .then(|| (node.layout().area, label))
    })
}

fn is_playing(test: &TestingRunner) -> bool {
    view(test).unwrap().1.starts_with("Pause")
}

fn middle(area: Area) -> (f64, f64) {
    let center = area.center();
    (f64::from(center.x), f64::from(center.y))
}

fn open(harness: &Harness, nav: Nav, calm: bool) -> TestingRunner {
    let mut environment = support::phone(1.);
    environment.reduced_motion = calm;
    support::window(harness, nav, environment, PHONE)
}

fn save(test: &mut TestingRunner, name: &str) {
    let png = png(test);
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
    }
}

#[test]
fn both_bodies_in_both_themes() {
    let harness = harness("movement-looks", "es");
    for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
        for (sex, body) in [(Sex::Female, "female"), (Sex::Male, "male")] {
            dress(&harness, theme, sex);
            for slug in SLUGS {
                let id = catalog_exercise_id(slug);
                for (place, nav) in [("page", page(id)), ("sheet", sheet(id))] {
                    let mut test = open(&harness, nav, true);
                    rest(&mut test);
                    save(
                        &mut test,
                        &format!("movement-{place}-{slug}-{body}-{theme_name}"),
                    );
                }
            }
        }
    }
    let id = catalog_exercise_id(SLUGS[1]);
    let mut wide = support::desktop();
    wide.reduced_motion = true;
    let mut test = support::window(&harness, page(id), wide, (1440., 900.));
    rest(&mut test);
    save(&mut test, "movement-page-expanded");
    let mut large = support::phone(2.);
    large.reduced_motion = true;
    let mut test = support::window(&harness, sheet(id), large, PHONE);
    rest(&mut test);
    save(&mut test, "movement-sheet-200");
}

#[test]
fn it_plays_until_tapped_and_goes_on_when_tapped_again() {
    let harness = harness("movement-tap", "en");
    let mut test = open(&harness, page(catalog_exercise_id(SLUGS[0])), false);
    show(&mut test, Duration::from_millis(1500));
    assert!(is_playing(&test));
    let before = png(&mut test);
    show(&mut test, Duration::from_millis(400));
    assert!(before != png(&mut test), "it moves");

    let at = middle(view(&test).unwrap().0);
    test.press_touch_at(at);
    test.release_touch_at(at);
    assert!(!is_playing(&test));
    let still = rest(&mut test);
    show(&mut test, Duration::from_millis(400));
    assert!(still == png(&mut test), "it stands still");

    test.press_touch_at(at);
    test.release_touch_at(at);
    assert!(is_playing(&test));
    show(&mut test, Duration::from_millis(400));
    assert!(still != png(&mut test), "it moves again");
}

#[test]
fn reduced_motion_waits_for_a_tap() {
    let harness = harness("movement-calm", "en");
    let mut test = open(&harness, page(catalog_exercise_id(SLUGS[0])), true);
    assert!(!is_playing(&test));
    let still = rest(&mut test);
    let at = middle(view(&test).unwrap().0);
    test.click_at(at);
    assert!(is_playing(&test));
    show(&mut test, Duration::from_millis(400));
    assert!(still != png(&mut test), "the tap plays it");
}

#[test]
fn a_sideways_drag_turns_the_body_and_a_vertical_one_scrolls_the_page() {
    let harness = harness("movement-drag", "en");
    let mut test = open(&harness, page(catalog_exercise_id(SLUGS[0])), true);
    let front = rest(&mut test);
    let area = view(&test).unwrap().0;
    let (x, y) = middle(area);

    test.press_touch_at((x, y));
    for step in 1..=10 {
        test.move_touch_to((f64::from(step).mul_add(8., x), y + 3.));
    }
    test.release_touch_at((x + 80., y + 3.));
    let turned = rest(&mut test);
    assert!(front != turned, "the body turned");
    assert_eq!(view(&test).unwrap().0, area, "the page stayed");
    assert!(!is_playing(&test), "a turn is not a tap");

    test.press_touch_at((x, y));
    for step in 1..=10 {
        test.move_touch_to((x + 3., f64::from(step).mul_add(-8., y)));
    }
    test.release_touch_at((x + 3., y - 80.));
    show(&mut test, Duration::from_millis(300));
    assert!(
        view(&test).unwrap().0.min_y() < area.min_y() - 40.,
        "the page scrolled"
    );
    assert!(!is_playing(&test), "a scroll is not a tap");
}

#[test]
fn a_mouse_turns_it_too() {
    let harness = harness("movement-mouse", "en");
    let mut test = open(&harness, page(catalog_exercise_id(SLUGS[2])), true);
    let before = rest(&mut test);
    let (x, y) = middle(view(&test).unwrap().0);
    test.press_at((x, y));
    test.move_cursor_to((x + 30., y));
    test.move_cursor_to((x + 90., y));
    test.release_at((x + 90., y));
    assert!(!is_playing(&test), "a turn is not a click");
    assert!(before != rest(&mut test), "the body turned");
}

#[test]
fn a_sideways_drag_leaves_the_sheet_in_place() {
    let harness = harness("movement-sheet-drag", "en");
    let mut test = open(&harness, sheet(catalog_exercise_id(SLUGS[1])), true);
    rest(&mut test);
    let area = view(&test).unwrap().0;
    let (x, y) = middle(area);
    test.press_touch_at((x, y));
    for step in 1..=12 {
        let along = f64::from(step);
        test.move_touch_to((along.mul_add(8., x), along.mul_add(3., y)));
    }
    assert_eq!(view(&test).unwrap().0, area, "neither moved nor scrolled");
    test.release_touch_at((x + 96., y + 36.));
    assert!(!is_playing(&test));
}

#[test]
fn it_stops_under_a_sheet() {
    let harness = harness("movement-covered", "en");
    let id = catalog_exercise_id(SLUGS[0]);
    let mut nav = page(id);
    nav.open(Sheet::AddToRoutine(id));
    let mut test = open(&harness, nav, false);
    show(&mut test, Duration::from_millis(1500));
    let covered = png(&mut test);
    show(&mut test, Duration::from_millis(400));
    assert!(covered == png(&mut test), "nothing moves behind the sheet");
}

#[test]
fn an_exercise_without_a_movement_keeps_its_figures() {
    let harness = harness("movement-none", "en");
    let test = open(&harness, page(support::exercise(support::ROW)), true);
    assert!(view(&test).is_none());
}
