//! Register-sheet tiles keep Penpot's 102 px at the default text size and
//! grow only with the user's text size.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, IconName, ThemeMode};

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        text_scale: SCALE.with(Cell::get),
        ..ui::Environment::default()
    });
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding((20., 20.))
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(8.)
                .child(
                    ui::KindTile::new(IconName::Dumbbell, "Fuerza", "Series, peso, RPE")
                        .on_press(|| {}),
                )
                .child(
                    ui::KindTile::new(IconName::Run, "Cardio", "Distancia, ritmo, FC")
                        .on_press(|| {}),
                ),
        )
        .into_element()
}

fn tiles(scale: f32) -> (freya_testing::TestingRunner, Vec<Area>) {
    SCALE.with(|cell| cell.set(scale));
    let mut test = support::runner(app, (390., 360.));
    support::Frame::capture(&mut test, &format!("kind-tile-{scale}"));
    let areas = support::role_areas(&test, AccessibilityRole::Button);
    (test, areas)
}

/// Penpot: 171 x 102 at 390 px, icon tile at (14, 14), title at y 62 and
/// the detail line at y 81.
#[test]
fn default_size_matches_penpot() {
    let (test, areas) = tiles(1.);
    assert_eq!(areas.len(), 2);
    for tile in &areas {
        assert!(
            (tile.height() - 102.).abs() < 1.,
            "tile is {} px tall",
            tile.height()
        );
        assert!(
            (tile.width() - 171.).abs() < 1.,
            "tile is {} px wide",
            tile.width()
        );
    }
    let heading = support::text_area(&test, "Fuerza");
    let detail = support::text_area(&test, "Series, peso, RPE");
    let tile = areas[0];
    assert!(
        (heading.min_x() - tile.min_x() - 14.).abs() < 1.,
        "title {heading:?}"
    );
    assert!(
        (heading.min_y() - tile.min_y() - 62.).abs() < 1.,
        "title {heading:?}"
    );
    assert!(
        (detail.min_y() - tile.min_y() - 81.).abs() < 1.5,
        "detail {detail:?}"
    );
}

/// Larger text makes the tile taller, never cuts its lines.
#[test]
fn grows_with_the_text_size() {
    let (test, areas) = tiles(2.);
    for tile in &areas {
        assert!(tile.height() > 102., "tile is {} px tall", tile.height());
    }
    let tile = areas[0];
    let detail = support::text_area(&test, "Series, peso, RPE");
    assert!(
        detail.max_y() <= tile.max_y(),
        "detail {detail:?} leaves {tile:?}"
    );
}
