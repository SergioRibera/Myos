//! Pressable controls drawn smaller than the platform's minimum target
//! (small buttons, chips) still take the target: 48 px on Android, 44 px
//! with a mouse and on iOS.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, ThemeMode};

thread_local! {
    static POINTER: Cell<ui::Pointer> = const { Cell::new(ui::Pointer::TouchAndroid) };
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        pointer: POINTER.with(Cell::get),
        ..ui::Environment::default()
    });
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding(20.)
        .spacing(12.)
        .child(
            ui::Button::secondary("Editar")
                .size(ui::ButtonSize::Small)
                .on_press(|| {}),
        )
        .child(ui::Chip::new("Comida").on_press(|| {}))
        .into_element()
}

#[test]
fn small_buttons_and_chips_take_the_minimum_target() {
    for (pointer, target) in [(ui::Pointer::TouchAndroid, 48.), (ui::Pointer::Fine, 44.)] {
        POINTER.with(|cell| cell.set(pointer));
        let test = support::runner(app, (390., 300.));
        let buttons = support::role_areas(&test, AccessibilityRole::Button);
        assert_eq!(buttons.len(), 2, "{pointer:?}");
        for area in buttons {
            assert!(
                area.height() >= target - 0.5,
                "{pointer:?}: {} px tall, needs {target}",
                area.height()
            );
        }
    }
}
