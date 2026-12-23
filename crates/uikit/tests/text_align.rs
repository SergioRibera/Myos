//! Centered text is centered: the ink of every centered [`ui::Text`] (one
//! line and wrapped) sits in the horizontal middle of the column it is in,
//! in a cross-centered column like the welcome screen's, at phone scale
//! factors including fractional ones.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, ThemeMode};

const TITLE: &str = "Look at which muscles you are training today.";
const BODY: &str = "Log strength, cardio, calisthenics and swimming. The app shows the \
                    impact on every muscle and what you are missing.";
const CAPTION: &str = "Works offline.";
const SHORT: &str = "Estimates only.";

/// Logical width of the probed screen: a 1080 px wide phone at 2.75.
const WIDTH: f32 = 392.;

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        pointer: ui::Pointer::TouchAndroid,
        ..ui::Environment::default()
    });
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .child(
            rect()
                .width(Size::fill())
                .max_width(Size::px(560.))
                .padding((ui::Space::XL, 16.))
                .spacing(ui::Space::LG)
                .cross_align(Alignment::Center)
                .child(
                    ui::Text::new(TITLE)
                        .role(ui::TextRole::Display)
                        .align(TextAlign::Center),
                )
                .child(
                    ui::Text::new(BODY)
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted)
                        .align(TextAlign::Center),
                )
                .child(
                    ui::Text::new(CAPTION)
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Subtle)
                        .align(TextAlign::Center),
                )
                .child(
                    ui::Text::new(SHORT)
                        .role(ui::TextRole::Caption)
                        .align(TextAlign::Center),
                ),
        )
        .into_element()
}

/// Horizontal offset of each label's ink from the middle of the screen, in
/// logical px (+ is to the right).
fn offsets(scale: f32) -> Vec<(&'static str, f32)> {
    SCALE.with(|cell| cell.set(scale));
    let physical = (WIDTH * scale, 1200. * scale);
    let mut test = support::runner_scaled(app, physical, scale);
    let frame = support::Frame::capture(&mut test, &format!("text-align-{scale}"));
    [TITLE, BODY, CAPTION, SHORT]
        .into_iter()
        .map(|text| {
            // Layout areas are in physical px, like the frame. Every row
            // of the label's band counts, across the whole width: ink the
            // label paints outside its own box counts too.
            let area = support::text_area(&test, text);
            let width = support::lossy(frame.width);
            let band = Area::new((0., area.min_y()).into(), (width, area.height()).into());
            let background = frame.at_point(1., area.min_y());
            let ink = frame
                .ink(band, background)
                .unwrap_or_else(|| panic!("{text} draws ink"));
            (text, (ink.center().x - width / 2.) / scale)
        })
        .collect()
}

/// Allowed offset in logical px: glyph side bearings differ between the
/// first and last letter of a line (up to 2 px at the display size), while
/// a misplaced line is off by half the free width, tens of px.
const TOLERANCE: f32 = 3.;

fn assert_centered(scale: f32) {
    let off: Vec<_> = offsets(scale)
        .into_iter()
        .filter(|(_, offset)| offset.abs() > TOLERANCE)
        .collect();
    assert!(
        off.is_empty(),
        "centered text off the middle at scale {scale} (logical px, + is right): {off:?}"
    );
}

#[test]
fn centered_text_is_centered_at_scale_one() {
    assert_centered(1.);
}

#[test]
fn centered_text_is_centered_at_fractional_scales() {
    for scale in [1.5, 2.625, 2.75] {
        assert_centered(scale);
    }
}

#[test]
fn centered_text_is_centered_at_scale_three() {
    assert_centered(3.);
}

const QR_CAPTION: &str = "Scan to link";

fn qr_app() -> Element {
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding(16.)
        .child(ui::QrCode::new("myos://link/abc", "Myos").caption(QR_CAPTION))
        .into_element()
}

#[test]
fn qr_caption_is_centered_under_the_code() {
    for scale in [1., 2.75] {
        let mut test = support::runner_scaled(qr_app, (WIDTH * scale, 600. * scale), scale);
        let frame = support::Frame::capture(&mut test, &format!("text-align-qr-{scale}"));
        let code = support::role_areas(&test, AccessibilityRole::Image)[0];
        let area = support::text_area(&test, QR_CAPTION);
        let band = Area::new(
            (0., area.min_y()).into(),
            (support::lossy(frame.width), area.height()).into(),
        );
        let background = frame.at_point(1., area.min_y());
        let ink = frame.ink(band, background).expect("the caption draws ink");
        let offset = (ink.center().x - code.center().x) / scale;
        assert!(
            offset.abs() <= TOLERANCE,
            "caption {offset} logical px off the code's middle at scale {scale}"
        );
    }
}
