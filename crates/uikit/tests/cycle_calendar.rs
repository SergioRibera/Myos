//! The cycle calendar fills logged period days, tints the estimated
//! fertile window, and lets only days up to its limit be pressed.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use istmo_i18n::Date;
use myos_uikit::{self as ui, CycleDayKind, ThemeMode};

thread_local! {
    static PRESSED: Cell<Option<Date>> = const { Cell::new(None) };
}

fn day(d: u8) -> Date {
    Date::new(2026, 11, d).expect("valid day")
}

fn app() -> Element {
    let mut days: Vec<(Date, CycleDayKind)> =
        (2..=6).map(|d| (day(d), CycleDayKind::Period)).collect();
    days.extend((13..=17).map(|d| (day(d), CycleDayKind::Fertile)));
    days.push((day(18), CycleDayKind::Ovulation));
    days.extend((28..=30).map(|d| (day(d), CycleDayKind::PredictedPeriod)));
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding((20., 20.))
        .child(
            ui::CycleCalendar::new(None, day(18))
                .days(days)
                .logged(vec![day(3)])
                .max(day(18))
                .on_select(|date: Date| PRESSED.with(|cell| cell.set(Some(date)))),
        )
        .into_element()
}

fn cell(test: &freya_testing::TestingRunner, d: u8) -> Area {
    support::text_area(test, &d.to_string())
}

#[test]
fn marks_draw_and_only_past_days_press() {
    let mut test = support::runner(app, (390., 420.));
    let frame = support::Frame::capture(&mut test, "cycle-calendar");
    let theme = ui::Palette::DARK;
    let period = cell(&test, 4);
    let fill = frame.at_point(period.min_x() - 6., period.center().y);
    assert_eq!(fill, theme.excess, "a period day is filled");
    let fertile = cell(&test, 14);
    let tint = frame.at_point(fertile.min_x() - 6., fertile.center().y);
    assert_eq!(tint, theme.deficit_surface, "the fertile window is tinted");

    test.click_at(cell(&test, 10).center().to_f64());
    test.sync_and_update();
    assert_eq!(PRESSED.with(Cell::get), Some(day(10)));
    PRESSED.with(|cell| cell.set(None));
    test.click_at(cell(&test, 29).center().to_f64());
    test.sync_and_update();
    assert_eq!(PRESSED.with(Cell::get), None, "days ahead cannot be logged");
}
