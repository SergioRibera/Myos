//! Text fields and the keyboard and pointer: Tab moves from one field to
//! the next in one press and Shift+Tab back (the scroll view inside each
//! input is passed over), and a press anywhere in a field's box focuses
//! it.

mod support;

use std::time::Duration;

use freya::prelude::*;
use freya_testing::TestingRunner;
use freya_testing::prelude::{KeyboardEventName, PlatformEvent};
use myos_uikit as ui;

#[derive(Clone, PartialEq)]
struct Field(&'static str);

impl Component for Field {
    fn render(&self) -> impl IntoElement {
        let value = use_state(|| self.0.to_owned());
        ui::TextField::new(value).label(format!("Label {}", self.0))
    }
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    });
    rect()
        .expanded()
        .padding(20.)
        .spacing(12.)
        .child(ui::TabStops)
        .child(Field("first"))
        .child(Field("second"))
        .child(Field("third"))
        .into_element()
}

/// What the focused node says (an input's text).
fn focused(test: &TestingRunner) -> (AccessibilityRole, Option<String>) {
    test.run_in(|| {
        let node = Platform::get()
            .current_window()
            .focused_accessibility_node
            .peek()
            .clone();
        (node.role(), node.label().map(str::to_owned))
    })
}

/// A Tab or Shift+Tab press (the runner's window moves the focus one node
/// in that direction, as the real one does).
fn tab(test: &mut TestingRunner, forward: bool) {
    test.send_event(PlatformEvent::Keyboard {
        name: KeyboardEventName::KeyDown,
        key: Key::Named(NamedKey::Tab),
        code: Code::Tab,
        modifiers: if forward {
            Modifiers::default()
        } else {
            Modifiers::SHIFT
        },
    });
    // The focus settles over a few updates (each skip is one more move).
    for _ in 0..6 {
        test.sync_and_update();
        test.poll(Duration::from_millis(1), Duration::from_millis(5));
    }
}

#[test]
fn tab_goes_from_field_to_field_in_one_press() {
    let mut test = support::runner(app, (390., 400.));
    let first = support::text_area(&test, "first");
    test.click_at(first.center().to_f64());
    test.poll(Duration::from_millis(16), Duration::from_millis(100));
    test.sync_and_update();
    assert_eq!(
        focused(&test),
        (AccessibilityRole::TextInput, Some("first".into())),
        "the click focuses the first field"
    );
    tab(&mut test, true);
    assert_eq!(
        focused(&test),
        (AccessibilityRole::TextInput, Some("second".into())),
        "one Tab reaches the second field"
    );
    tab(&mut test, true);
    assert_eq!(
        focused(&test),
        (AccessibilityRole::TextInput, Some("third".into())),
        "the next Tab reaches the third"
    );
    tab(&mut test, false);
    assert_eq!(
        focused(&test),
        (AccessibilityRole::TextInput, Some("second".into())),
        "Shift+Tab goes back one field"
    );
}

#[derive(Clone, PartialEq)]
struct Empty;

impl Component for Empty {
    fn render(&self) -> impl IntoElement {
        let value = use_state(String::new);
        ui::TextField::new(value)
            .label("Weight")
            .placeholder("78.4")
    }
}

fn empty_app() -> Element {
    ui::use_provide_environment(ui::Environment {
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    });
    rect()
        .expanded()
        .padding(20.)
        .child(ui::TabStops)
        .child(Empty)
        .into_element()
}

#[test]
fn a_click_focuses_an_empty_field() {
    let mut test = support::runner(empty_app, (390., 400.));
    let hint = support::text_area(&test, "78.4");
    // Right of the hint, then on the box's padding above the text line:
    // both belong to the field.
    let right_of_hint = (f64::from(hint.min_x()) + 250., f64::from(hint.center().y));
    test.move_cursor_to(right_of_hint);
    test.click_at(right_of_hint);
    test.poll(Duration::from_millis(16), Duration::from_millis(100));
    test.sync_and_update();
    assert_eq!(
        focused(&test).0,
        AccessibilityRole::TextInput,
        "a press right of the hint focuses the field"
    );
    test.press_key(Key::Named(NamedKey::Escape));
    test.sync_and_update();
    assert_eq!(
        focused(&test).0,
        AccessibilityRole::Window,
        "Escape leaves it"
    );
    let above_text = (f64::from(hint.center().x), f64::from(hint.min_y()) - 10.);
    test.move_cursor_to(above_text);
    test.click_at(above_text);
    test.poll(Duration::from_millis(16), Duration::from_millis(100));
    test.sync_and_update();
    assert_eq!(
        focused(&test).0,
        AccessibilityRole::TextInput,
        "a press on the padding above the text focuses the field"
    );
}
