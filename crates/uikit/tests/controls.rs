//! Geometry of controls that pixels show best: the search field's insets.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, Palette, ThemeMode};

thread_local! {
    static MODE: Cell<ThemeMode> = const { Cell::new(ThemeMode::Dark) };
}

fn palette() -> &'static Palette {
    match MODE.with(Cell::get) {
        ThemeMode::Light => &Palette::LIGHT,
        ThemeMode::Dark | ThemeMode::System => &Palette::DARK,
    }
}

fn search_app() -> Element {
    ui::use_provide_environment(ui::Environment {
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    });
    let query = use_state(String::new);
    ui::ThemeScope::new(MODE.with(Cell::get))
        .expanded()
        .padding(20.)
        .child(
            ui::SearchField::new(query, "Search")
                .shortcut("Ctrl K")
                .width(Size::px(350.)),
        )
        .into_element()
}

/// The shortcut hint keeps the magnifier's inset from the other end.
#[test]
fn search_shortcut_is_as_far_from_the_end_as_the_magnifier_from_the_start() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        MODE.with(|cell| cell.set(mode));
        let mut test = support::runner(search_app, (390., 84.));
        let frame = support::Frame::capture(&mut test, &format!("search-{mode:?}"));
        let field = support::role_areas(&test, AccessibilityRole::SearchInput)[0];
        let band = Area::new(
            (field.min_x() + 1., field.center().y - 6.).into(),
            (field.width() - 2., 12.).into(),
        );
        let ink = frame
            .ink_above(band, palette().surface, 20)
            .expect("the field draws its icon and hint");
        let start = ink.min_x() - field.min_x();
        let end = field.max_x() - ink.max_x();
        assert!(
            (start - end).abs() <= 1.5,
            "{mode:?}: magnifier {start} px from the start, hint {end} px from the end"
        );
    }
}
