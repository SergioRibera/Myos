//! Geometry of controls that pixels show best: the search field's insets
//! and the slider thumb painted over its track.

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

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(true) };
}

fn slider_app() -> Element {
    ui::ThemeScope::new(MODE.with(Cell::get))
        .expanded()
        .padding(20.)
        .child(
            ui::Slider::new(0.5, "Portion")
                .enabled(ENABLED.with(Cell::get))
                .on_change(|_| {}),
        )
        .into_element()
}

/// The thumb paints over the track and its fill in every state.
#[test]
fn slider_thumb_is_drawn_over_the_track() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for enabled in [true, false] {
            MODE.with(|cell| cell.set(mode));
            ENABLED.with(|cell| cell.set(enabled));
            let mut test = support::runner(slider_app, (390., 84.));
            let name = format!("slider-{mode:?}-{}", if enabled { "on" } else { "off" });
            let frame = support::Frame::capture(&mut test, &name);
            let slider = support::role_areas(&test, AccessibilityRole::Slider)[0];
            // The thumb at value 0.5 is centered and the fill runs under its
            // left half: sample there.
            let center = slider.center();
            let pixel = frame.at_point(center.x - 6., center.y);
            let palette = palette();
            // Disabled sliders are dimmed over the ground.
            let seen = |color: Color| {
                if enabled {
                    color
                } else {
                    Color::lerp(palette.ground, color, ui::DISABLED_OPACITY)
                }
            };
            assert!(
                support::distance(pixel, seen(palette.cta))
                    < support::distance(pixel, seen(palette.accent)),
                "{name}: thumb pixel {pixel:?} reads as the track fill"
            );
        }
    }
}
