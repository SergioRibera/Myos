//! Text sits in the vertical middle of every row-like component (rows,
//! buttons, chips, tags, badges, fields, banners, toasts, navigation), at
//! the default and the largest text size. The ink of an all-capitals label
//! (cap height to baseline, no descenders) is compared with the middle of
//! the component's box.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, IconName, ThemeMode};

/// Every label below is in capitals, so its ink is cap height to baseline.
const ROW: &str = "REMINDERS";
const VALUE: &str = "SYSTEM";
const SWITCH_ROW: &str = "NOTIFY ME";
const SUBTITLED: &str = "BEST SET";
const HEADER: &str = "GENERAL";
const BUTTON: &str = "SAVE";
const CHIP: &str = "DUMBBELLS";
const TAG: &str = "SHARED";
const BANNER: &str = "OFFLINE";
const TOAST: &str = "SET SAVED";
const FIELD: &str = "ANA";
const SEGMENT: &str = "WEEK";
const SYNC: &str = "UP TO DATE";
const NAV: &str = "SETTINGS";

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
}

/// One probed component in a box whose area the test reads.
fn slot(content: impl IntoElement) -> Element {
    rect()
        .width(Size::fill())
        .a11y_role(AccessibilityRole::Figure)
        .child(content)
        .into_element()
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        text_scale: SCALE.with(Cell::get),
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    });
    let field = use_state(|| FIELD.to_owned());
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding(20.)
        .spacing(16.)
        .child(slot(
            ui::ListRow::new(ROW)
                .leading(ui::Leading::Icon(IconName::Bell))
                .value(VALUE)
                .trailing(ui::Trailing::Chevron)
                .on_press(|| {}),
        ))
        .child(slot(
            ui::ListRow::new(SWITCH_ROW)
                .leading(ui::Leading::Icon(IconName::Bell))
                .trailing(ui::Trailing::Switch(true))
                .on_press(|| {}),
        ))
        .child(slot(
            ui::ListRow::new(SUBTITLED)
                .leading(ui::Leading::Tile(IconName::Trophy, ui::Signal::Positive))
                .trailing(ui::Trailing::Chevron),
        ))
        .child(slot(ui::SectionHeader::new(HEADER).action("ALL", || {})))
        .child(slot(ui::Button::primary(BUTTON).expanded().on_press(|| {})))
        .child(slot(rect().horizontal().child(
            ui::Chip::new(CHIP).icon(IconName::Dumbbell).on_press(|| {}),
        )))
        .child(slot(
            rect()
                .horizontal()
                .child(ui::Tag::new(ui::Signal::Positive, TAG)),
        ))
        .child(slot(ui::TextField::new(field)))
        .child(slot(ui::SegmentedControl::new(
            vec![SEGMENT.into(), "MONTH".into()],
            0,
        )))
        .child(slot(ui::SyncBanner::new(ui::SyncStatus::UpToDate, SYNC)))
        .child(slot(
            ui::Banner::new(ui::Signal::Neutral, IconName::Info, BANNER)
                .style(ui::BannerStyle::Pill),
        ))
        .child(slot(
            rect()
                .horizontal()
                .child(ui::Toast::new(TOAST).icon(IconName::Check)),
        ))
        .child(slot(ui::NavBar::new(NAV).on_back(|| {})))
        .into_element()
}

/// The middle of the caps ink of each label, against the middle of the
/// slot it is in.
fn offsets(scale: f32) -> Vec<(&'static str, f32)> {
    SCALE.with(|cell| cell.set(scale));
    let mut test = support::runner(app, (430., 1400.));
    let name = if scale > 1. {
        "centering-large-text"
    } else {
        "centering"
    };
    let frame = support::Frame::capture(&mut test, name);
    let slots = support::role_areas(&test, AccessibilityRole::Figure);
    let labels = [
        (ROW, 0),
        (VALUE, 0),
        (SWITCH_ROW, 1),
        (HEADER, 3),
        (BUTTON, 4),
        (CHIP, 5),
        (TAG, 6),
        (FIELD, 7),
        (SEGMENT, 8),
        (SYNC, 9),
        (BANNER, 10),
        (TOAST, 11),
        (NAV, 12),
    ];
    labels
        .into_iter()
        .map(|(text, index)| {
            let slot = slots[index];
            let area = support::text_area(&test, text);
            let background = frame.at_point(area.min_x(), area.min_y());
            let ink = frame
                .ink(area, background)
                .unwrap_or_else(|| panic!("{text} draws ink"));
            (text, ink.center().y - slot.center().y)
        })
        .collect()
}

fn assert_centered(scale: f32) {
    let off: Vec<_> = offsets(scale)
        .into_iter()
        .filter(|(_, offset)| offset.abs() > 1.5)
        .collect();
    assert!(
        off.is_empty(),
        "labels off the middle of their box at {scale}x (px, + is low): {off:?}"
    );
}

#[test]
fn labels_sit_in_the_middle_of_their_box() {
    assert_centered(1.);
}

#[test]
fn labels_stay_in_the_middle_at_the_largest_text_size() {
    assert_centered(2.);
}
