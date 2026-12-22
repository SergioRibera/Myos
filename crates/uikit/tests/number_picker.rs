//! The days-per-week picker keeps Penpot's 56 px track and 48 px circles at
//! the default text size and flows into rows at large text sizes.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, ThemeMode};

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
        .child(ui::NumberPicker::new(1..=7, Some(4), "Días por semana").on_select(|_| {}))
        .into_element()
}

fn picker(scale: f32) -> (freya_testing::TestingRunner, Vec<Area>, Area) {
    SCALE.with(|cell| cell.set(scale));
    let mut test = support::runner(app, (390., 500.));
    support::Frame::capture(&mut test, &format!("number-picker-{scale}"));
    let circles = support::role_areas(&test, AccessibilityRole::RadioButton);
    let track = support::role_areas(&test, AccessibilityRole::RadioGroup)
        .first()
        .copied()
        .expect("the track");
    (test, circles, track)
}

/// Penpot `dias-semana` at 390 px: track 350 × 56 at x 20, circles 48 px
/// from x 24, one px apart (24, 73, …, 318).
#[test]
fn default_size_matches_penpot() {
    let (_test, circles, track) = picker(1.);
    assert!((track.height() - 56.).abs() < 1., "track {track:?}");
    assert!((track.width() - 350.).abs() < 1., "track {track:?}");
    assert_eq!(circles.len(), 7);
    for (step, circle) in (0_u8..).zip(&circles) {
        assert!((circle.width() - 48.).abs() < 1., "circle {circle:?}");
        assert!((circle.height() - 48.).abs() < 1., "circle {circle:?}");
        let expected = 49_f32.mul_add(f32::from(step), 24.);
        assert!(
            (circle.min_x() - expected).abs() < 1.5,
            "circle {step} at {}",
            circle.min_x()
        );
        assert!((circle.min_y() - track.min_y() - 4.).abs() < 1.);
    }
}

/// At 200 % the circles double and no longer fit one row: they flow into
/// balanced rows inside the track, every circle whole.
#[test]
fn large_text_flows_into_rows() {
    let (_test, circles, track) = picker(2.);
    assert_eq!(circles.len(), 7);
    let first = circles[0].min_y();
    assert!(
        circles.iter().any(|circle| circle.min_y() > first + 1.),
        "more than one row"
    );
    for circle in &circles {
        assert!((circle.width() - 96.).abs() < 1., "circle {circle:?}");
        assert!(circle.min_x() >= track.min_x() && circle.max_x() <= track.max_x());
    }
}
