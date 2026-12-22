//! Interaction states the static gallery cannot show: pointer hover (the
//! "Presionado" fill) and the keyboard focus ring. With
//! `MYOS_UIKIT_SNAPSHOT=<dir>` writes `interaction-*.png`.

use std::collections::HashMap;

use freya::prelude::*;
use freya_testing::TestingRunner;
use myos_uikit::{self as ui, FONT_FAMILY, IconName, ThemeMode, fonts};

fn controls(mode: ThemeMode) -> Element {
    ui::ThemeScope::new(mode)
        .width(Size::px(390.))
        .height(Size::fill())
        .padding(20.)
        .spacing(12.)
        .child(ui::Button::primary("Primary").expanded().on_press(|| {}))
        .child(
            ui::Button::secondary("Secondary")
                .expanded()
                .on_press(|| {}),
        )
        .child(ui::Button::ghost("Ghost").expanded().on_press(|| {}))
        .child(
            ui::Button::destructive("Destructive")
                .expanded()
                .on_press(|| {}),
        )
        .child(
            rect()
                .horizontal()
                .spacing(8.)
                .child(ui::IconButton::new(IconName::Bell, "Bell").on_press(|| {}))
                .child(ui::Chip::new("Chip").on_press(|| {})),
        )
        .child(
            ui::ListRow::new("Row")
                .trailing(ui::Trailing::Chevron)
                .on_press(|| {}),
        )
        .into_element()
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    });
    rect()
        .horizontal()
        .child(controls(ThemeMode::Dark))
        .child(controls(ThemeMode::Light))
        .into_element()
}

fn runner() -> TestingRunner {
    let (mut test, ()) = TestingRunner::new(app, (780., 520.).into(), |_| (), 1.);
    for face in fonts::FACES {
        test.set_fonts(HashMap::from([(FONT_FAMILY, face)]));
    }
    test.set_default_fonts(&[FONT_FAMILY.into()]);
    test.sync_and_update();
    test
}

fn save(test: &mut TestingRunner, name: &str) {
    test.sync_and_update();
    let png = test.render();
    assert!(!png.is_empty());
    if let Some(dir) = std::env::var_os("MYOS_UIKIT_SNAPSHOT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("snapshot dir is writable");
        std::fs::write(dir.join(format!("interaction-{name}.png")), png.as_bytes())
            .expect("snapshot dir is writable");
    }
}

#[test]
fn hover_shows_the_pressed_fill() {
    let mut test = runner();
    // Over the primary button of each column.
    test.move_cursor_to((195., 48.));
    test.poll(
        std::time::Duration::from_millis(5),
        std::time::Duration::from_millis(200),
    );
    save(&mut test, "hover");
}

#[test]
fn tab_moves_a_visible_focus_ring() {
    let mut test = runner();
    // What the window does on Tab: keyboard navigation mode, next node.
    for _ in 0..3 {
        test.run_in(|| {
            let window = Platform::get().current_window();
            let mut mode = window.navigation_mode;
            mode.set(NavigationMode::Keyboard);
            window.send(WindowCommand::FocusAccessibilityNode(
                AccessibilityFocusStrategy::Forward(AccessibilityFocusMovement::OutsideGroup),
            ));
        });
        test.process_focus_strategy();
        test.sync_and_update();
    }
    test.poll(
        std::time::Duration::from_millis(5),
        std::time::Duration::from_millis(200),
    );
    save(&mut test, "focus");
}
