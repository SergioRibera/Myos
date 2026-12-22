//! The on-screen keyboard: the shell ends above it and hides the tab bar,
//! the focused field scrolls into view, dismissing the keyboard leaves the
//! field, and keyboard edits replayed as key presses edit the field.

mod support;

use std::cell::Cell;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::TestingRunner;
use myos_uikit::{self as ui, IconName};

const HEIGHT: f32 = 700.;
const KEYBOARD: f32 = 300.;

thread_local! {
    static ENV: Cell<Option<State<ui::Environment>>> = const { Cell::new(None) };
    static ACTIVE: Cell<Option<ui::FieldArea>> = const { Cell::new(None) };
}

#[derive(Clone, PartialEq)]
struct Field(usize);

impl Component for Field {
    fn render(&self) -> impl IntoElement {
        let value = use_state(|| format!("Value {}", self.0));
        ui::TextField::new(value).label(format!("Field {}", self.0))
    }
}

/// Reads the active field into the test after every change.
#[derive(Clone, PartialEq)]
struct Probe;

impl Component for Probe {
    fn render(&self) -> impl IntoElement {
        ACTIVE.with(|cell| cell.set(ui::use_active_field()));
        rect()
    }
}

fn app() -> Element {
    let env = ui::use_provide_environment(ui::Environment {
        safe_area: ui::Insets {
            top: 47.,
            right: 0.,
            bottom: 34.,
            left: 0.,
        },
        ..ui::Environment::default()
    });
    ENV.with(|cell| cell.set(Some(env)));
    let destinations = vec![
        ui::Destination::new(IconName::Home, "Today")
            .active(true)
            .in_tab_bar()
            .on_press(|| {}),
        ui::Destination::new(IconName::Profile, "Me")
            .in_tab_bar()
            .on_press(|| {}),
    ];
    let content = ui::SafeArea::new(ui::Edges::ALL).expanded().child(
        ui::ScrollArea::new()
            .spacing(16.)
            .children((1..=12).map(|index| Field(index).into_element())),
    );
    ui::ThemeScope::new(ui::ThemeMode::Dark)
        .expanded()
        .child(Probe)
        .child(ui::AppShell::new(destinations, content))
        .into_element()
}

fn set_keyboard(test: &mut TestingRunner, height: f32) {
    test.run_in(|| {
        let mut env = ENV
            .with(Cell::get)
            .expect("the app provides the environment");
        env.write().keyboard = height;
    });
    test.sync_and_update();
    test.poll(Duration::from_millis(16), Duration::from_millis(400));
    test.sync_and_update();
}

fn focus(test: &mut TestingRunner, value: &str) {
    let point = support::text_area(test, value).center();
    test.click_at(point.to_f64());
    test.poll(Duration::from_millis(16), Duration::from_millis(100));
    test.sync_and_update();
}

#[test]
fn the_shell_ends_above_the_keyboard_and_hides_the_tab_bar() {
    let mut test = support::runner(app, (390., HEIGHT));
    assert_eq!(
        support::role_areas(&test, AccessibilityRole::TabList).len(),
        1,
        "the tab bar shows while the keyboard is down"
    );
    set_keyboard(&mut test, KEYBOARD);
    support::Frame::capture(&mut test, "keyboard-up");
    assert!(
        support::role_areas(&test, AccessibilityRole::TabList).is_empty(),
        "the tab bar steps aside for the keyboard"
    );
    let first = support::text_area(&test, "Field 1");
    assert!(first.min_y() >= 47., "content stays below the status bar");
}

#[test]
fn the_focused_field_scrolls_above_the_keyboard() {
    let mut test = support::runner(app, (390., HEIGHT));
    focus(&mut test, "Value 5");
    let before = support::text_area(&test, "Value 5");
    assert!(
        before.max_y() > HEIGHT - KEYBOARD,
        "the field starts where the keyboard will be"
    );
    assert_eq!(
        ACTIVE.with(Cell::get).map(|field| field.bottom > 0.),
        Some(true)
    );
    set_keyboard(&mut test, KEYBOARD);
    support::Frame::capture(&mut test, "keyboard-field");
    let after = support::text_area(&test, "Value 5");
    assert!(
        after.max_y() <= HEIGHT - KEYBOARD - ui::keyboard::FIELD_MARGIN,
        "the field ends above the keyboard: {after:?}"
    );
    assert!(after.min_y() >= 47., "the field stays below the status bar");
}

#[test]
fn dismissing_the_keyboard_leaves_the_field() {
    let mut test = support::runner(app, (390., HEIGHT));
    focus(&mut test, "Value 2");
    set_keyboard(&mut test, KEYBOARD);
    assert!(
        ACTIVE.with(Cell::get).is_some(),
        "the field is being typed in"
    );
    set_keyboard(&mut test, 0.);
    assert!(
        ACTIVE.with(Cell::get).is_none(),
        "the field gives up focus once the keyboard is gone"
    );
}

#[test]
fn keyboard_edits_reach_the_focused_field() {
    let mut test = support::runner(app, (390., HEIGHT));
    focus(&mut test, "Value 3");
    let strokes = [
        ui::KeyStroke::Backspace,
        ui::KeyStroke::Text("ñé".to_owned()),
        ui::KeyStroke::Enter,
    ];
    for stroke in strokes {
        for event in stroke.platform_events() {
            test.send_event(event);
        }
    }
    test.sync_and_update();
    assert!(
        test.query(&freya_testing::find::text("Value ñé")).count() > 0,
        "backspace removed the 3 and the composed text arrived whole"
    );
}
