//! "Densidad del panel": rows and sidebar items tighten with the compact
//! density on a wide window with a mouse, and stay comfortable on phones
//! and touch screens whatever the setting.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, IconName, ThemeMode};

thread_local! {
    static SETUP: Cell<(ui::Density, ui::Pointer)> =
        const { Cell::new((ui::Density::Comfortable, ui::Pointer::Fine)) };
}

fn slot(content: impl IntoElement) -> Element {
    rect()
        .width(Size::fill())
        .a11y_role(AccessibilityRole::Figure)
        .child(content)
        .into_element()
}

fn app() -> Element {
    let (density, pointer) = SETUP.with(Cell::get);
    ui::use_provide_environment(ui::Environment {
        density,
        pointer,
        ..ui::Environment::default()
    });
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding(20.)
        .spacing(16.)
        .child(slot(ui::ListRow::new("Units").value("kg").on_press(|| {})))
        .child(slot(
            ui::ListRow::new("Bench press")
                .subtitle("4 x 6-8")
                .on_press(|| {}),
        ))
        .child(slot(rect().height(Size::px(200.)).child(ui::Sidebar::new(
            vec![ui::Destination::new(IconName::Home, "Today").active(true)],
        ))))
        .into_element()
}

/// Heights of the plain row, the subtitled row and the sidebar item.
fn heights(density: ui::Density, pointer: ui::Pointer, width: f32) -> (f32, f32, f32) {
    SETUP.with(|cell| cell.set((density, pointer)));
    let mut test = support::runner(app, (width, 700.));
    test.sync_and_update();
    let slots = support::role_areas(&test, AccessibilityRole::Figure);
    let item = test
        .query(&freya_testing::prelude::find::role(AccessibilityRole::Link))
        .all()
        .first()
        .map(|node| node.layout().area.height())
        .expect("the sidebar item");
    (slots[0].height(), slots[1].height(), item)
}

#[test]
fn compact_density_tightens_rows_with_a_mouse_on_wide_windows() {
    let comfortable = heights(ui::Density::Comfortable, ui::Pointer::Fine, 1200.);
    assert_eq!(comfortable, (50., 64., 40.), "the proposal's rows");
    let compact = heights(ui::Density::Compact, ui::Pointer::Fine, 1200.);
    assert_eq!(compact, (40., 52., 34.), "tighter rows");
}

#[test]
fn touch_screens_and_phones_keep_comfortable_rows() {
    let touch = heights(ui::Density::Compact, ui::Pointer::TouchAndroid, 1200.);
    assert_eq!(touch.0, 50., "a touch screen keeps its targets");
    let phone = heights(ui::Density::Compact, ui::Pointer::Fine, 400.);
    assert_eq!(phone.0, 50., "a narrow window keeps comfortable rows");
}
