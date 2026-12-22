//! The scale selector keeps Penpot's single row of pills and flows into
//! balanced rows when a label would not fit its pill.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, ThemeMode};

const LABELS: [&str; 4] = ["Liviano", "Bien", "Duro", "Al límite"];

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
            ui::ScaleSelector::new("¿Cómo te sentiste?", LABELS.map(Into::into).to_vec())
                .selected(Some(2))
                .on_select(|_| {}),
        )
        .into_element()
}

fn render(scale: f32) -> freya_testing::TestingRunner {
    SCALE.with(|cell| cell.set(scale));
    let mut test = support::runner(app, (390., 300.));
    // The first frame measures, the next lays out with the measurements.
    test.sync_and_update();
    support::Frame::capture(&mut test, &format!("scale-selector-{scale}"));
    test
}

/// Areas of the labels reading `text` (pills inset labels by 8 px a side): the pill's first, the probe's last.
fn labels(runner: &freya_testing::TestingRunner, text: &str) -> Vec<Area> {
    runner
        .query(&freya_testing::find::text(text))
        .all()
        .into_iter()
        .map(|node| node.layout().area)
        .collect()
}

fn assert_whole_labels(test: &freya_testing::TestingRunner) {
    let pills = support::role_areas(test, AccessibilityRole::RadioButton);
    assert_eq!(pills.len(), LABELS.len());
    for (text, pill) in LABELS.into_iter().zip(&pills) {
        let areas = labels(test, text);
        let natural = areas.last().expect("a probe per label").width();
        assert!(
            natural <= pill.width() - 15.5,
            "{text}: needs {natural} px, its pill is {} px",
            pill.width()
        );
        assert!(
            pill.max_x() <= 370.5,
            "{text}: pill {pill:?} leaves the row"
        );
    }
}

/// Penpot: four 82 px pills on one row at 390 px.
#[test]
fn one_row_at_the_default_size() {
    let test = render(1.);
    let pills = support::role_areas(&test, AccessibilityRole::RadioButton);
    let top = pills[0].min_y();
    for pill in &pills {
        assert!((pill.min_y() - top).abs() < 0.5, "pills share a row");
        assert!(
            (pill.width() - 81.5).abs() < 1.,
            "pill is {} px",
            pill.width()
        );
    }
    assert_whole_labels(&test);
}

/// At 200 % the pills go two and two, every label whole.
#[test]
fn balanced_rows_at_the_largest_size() {
    let test = render(2.);
    let pills = support::role_areas(&test, AccessibilityRole::RadioButton);
    assert!((pills[0].min_y() - pills[1].min_y()).abs() < 0.5);
    assert!(pills[2].min_y() > pills[0].max_y(), "a second row");
    assert!((pills[2].min_y() - pills[3].min_y()).abs() < 0.5);
    assert_whole_labels(&test);
}
