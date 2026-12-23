//! The floating tab bar keeps Penpot's 72 x 64 items at the default text
//! size and never cuts a label at the largest one.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, IconName, ThemeMode};

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    static LABELS: Cell<[&'static str; 4]> = const { Cell::new(["Hoy", "Mapa", "Progreso", "Yo"]) };
}

const ICONS: [IconName; 4] = [
    IconName::Home,
    IconName::Body,
    IconName::Progress,
    IconName::Profile,
];

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        text_scale: SCALE.with(Cell::get),
        ..ui::Environment::default()
    });
    let labels = LABELS.with(Cell::get);
    let bar = ICONS
        .into_iter()
        .zip(labels)
        .enumerate()
        .fold(ui::TabBar::new(), |bar, (i, (icon, text))| {
            bar.tab(ui::TabItem::new(icon, text).active(i == 0).on_press(|| {}))
        })
        .center_action("Registrar", || {});
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .main_align(Alignment::End)
        .child(bar)
        .into_element()
}

fn render(scale: f32, labels: [&'static str; 4]) -> freya_testing::TestingRunner {
    SCALE.with(|cell| cell.set(scale));
    LABELS.with(|cell| cell.set(labels));
    let mut test = support::runner(app, (390., 240.));
    support::Frame::capture(&mut test, &format!("tab-bar-{scale}-{}", labels[2]));
    test
}

/// Penpot's floating bar: 68 px tall, items 72 x 64 at the default size.
#[test]
fn default_size_keeps_the_penpot_items() {
    let test = render(1., ["Hoy", "Mapa", "Progreso", "Yo"]);
    let bar = support::role_areas(&test, AccessibilityRole::TabList)[0];
    assert!(
        (bar.height() - 68.).abs() < 0.5,
        "bar is {} px tall",
        bar.height()
    );
    for tab in support::role_areas(&test, AccessibilityRole::Tab) {
        assert!(
            (tab.width() - 72.).abs() < 0.5,
            "tab is {} px wide",
            tab.width()
        );
        assert!(
            (tab.height() - 64.).abs() < 0.5,
            "tab is {} px tall",
            tab.height()
        );
    }
}

/// At 200 % every label is laid out on one line, whole, inside its item
/// and inside the bar.
#[test]
fn labels_stay_whole_at_the_largest_text_size() {
    for labels in [
        ["Hoy", "Mapa", "Progreso", "Yo"],
        ["Today", "Map", "Progress", "Me"],
    ] {
        let test = render(2., labels);
        let bar = support::role_areas(&test, AccessibilityRole::TabList)[0];
        let tabs = support::role_areas(&test, AccessibilityRole::Tab);
        assert_eq!(tabs.len(), 4);
        for (text, tab) in labels.into_iter().zip(tabs) {
            let area = support::text_area(&test, text);
            // Label role: 11 px at 1.2 line height, doubled.
            let line = 11. * 2. * 1.2;
            assert!(
                area.height() < line * 1.5,
                "{text}: {} px tall, more than one line of {line} px",
                area.height()
            );
            assert!(
                area.min_x() >= tab.min_x() - 0.5 && area.max_x() <= tab.max_x() + 0.5,
                "{text}: label {area:?} leaves its item {tab:?}"
            );
            assert!(
                area.max_y() <= tab.max_y() + 0.5,
                "{text}: label {area:?} below its item {tab:?}"
            );
            assert!(
                tab.min_x() >= bar.min_x() && tab.max_x() <= bar.max_x(),
                "{text}: item {tab:?} leaves the bar {bar:?}"
            );
            assert!(
                tab.width() >= 48.,
                "{text}: item narrower than a touch target"
            );
        }
        assert!(bar.height() >= 68., "the bar never shrinks below Penpot's");
    }
}

/// Horizontal offset of each label's ink from the middle of its tab.
fn label_offsets(scale: f32) -> Vec<(&'static str, f32)> {
    let labels = ["Hoy", "Mapa", "Progreso", "Yo"];
    SCALE.with(|cell| cell.set(scale));
    LABELS.with(|cell| cell.set(labels));
    let mut test = support::runner(app, (390., 240.));
    let frame = support::Frame::capture(&mut test, &format!("tab-bar-centering-{scale}"));
    let tabs = support::role_areas(&test, AccessibilityRole::Tab);
    labels
        .into_iter()
        .zip(tabs)
        .map(|(text, tab)| {
            let area = support::text_area(&test, text);
            let band = Area::new(
                (tab.min_x(), area.min_y()).into(),
                (tab.width(), area.height()).into(),
            );
            let background = frame.at_point(tab.min_x() + 1., area.min_y());
            let ink = frame
                .ink(band, background)
                .unwrap_or_else(|| panic!("{text} draws ink in its tab"));
            (text, ink.center().x - tab.center().x)
        })
        .collect()
}

#[test]
fn labels_stay_centered_in_their_tab() {
    for scale in [1., 2.] {
        let off: Vec<_> = label_offsets(scale)
            .into_iter()
            .filter(|(_, offset)| offset.abs() > 1.5)
            .collect();
        assert!(
            off.is_empty(),
            "tab labels off the middle at {scale}x text (px, + is right): {off:?}"
        );
    }
}
