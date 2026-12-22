//! The live session's set table: Penpot's columns with whole header labels
//! on a 390 px phone, and labelled stacked rows when the columns do not fit
//! the user's text size.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, ThemeMode};

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    static HEADERS: Cell<[&'static str; 5]> =
        const { Cell::new(["Serie", "Anterior", "kg", "Reps", "RPE"]) };
}

fn table() -> ui::SetTable {
    let [set, previous, load, reps, effort] = HEADERS.with(Cell::get);
    ui::SetTable::new(ui::SetColumns::new(set, previous, load, effort).reps(reps))
        .row(
            ui::SetRow::new(1, "22,5")
                .reps("10")
                .previous("22 × 10")
                .effort("7")
                .state(ui::SetState::Done),
        )
        .row(
            ui::SetRow::new(2, "24")
                .reps("10")
                .previous("22 × 9")
                .state(ui::SetState::Active),
        )
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment {
        text_scale: SCALE.with(Cell::get),
        ..ui::Environment::default()
    });
    let headers = HEADERS.with(Cell::get);
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding((20., 20.))
        .spacing(20.)
        .child(table())
        // The header labels at their natural width, for comparison.
        .child(
            rect()
                .width(Size::px(4000.))
                .horizontal()
                .spacing(40.)
                .children(headers.map(|text| {
                    rect()
                        .a11y_role(AccessibilityRole::Note)
                        .child(ui::Text::new(text.to_uppercase()).role(ui::TextRole::Label))
                        .into_element()
                })),
        )
        .into_element()
}

fn render(scale: f32, width: f32) -> freya_testing::TestingRunner {
    SCALE.with(|cell| cell.set(scale));
    let mut test = support::runner(app, (width, 700.));
    test.sync_and_update();
    support::Frame::capture(
        &mut test,
        &format!("set-table-{scale}-{width}-{}", HEADERS.with(Cell::get)[1]),
    );
    test
}

/// Labels reading `text` in capitals: the header cell (if shown) first,
/// the probe under the table last.
fn labels(runner: &freya_testing::TestingRunner, text: &str) -> Vec<Area> {
    let mut areas: Vec<Area> = runner
        .query(&freya_testing::find::text(&text.to_uppercase()))
        .all()
        .into_iter()
        .map(|node| node.layout().area)
        .collect();
    areas.sort_by(|a, b| a.min_y().total_cmp(&b.min_y()));
    areas
}

/// Width of `text` in capitals on one line (the probe).
fn natural(runner: &freya_testing::TestingRunner, text: &str) -> f32 {
    labels(runner, text)
        .last()
        .expect("every header has a probe")
        .width()
}

/// Area of the header cell reading `text`.
fn header(runner: &freya_testing::TestingRunner, text: &str) -> Area {
    let areas = labels(runner, text);
    assert_eq!(areas.len(), 2, "{text}: a header cell and a probe");
    areas[0]
}

/// Every header label fits its column on one line, and the columns start
/// where Penpot's do (16, 70, 150, 202, 256 in the 350 px card).
fn assert_whole_headers(test: &freya_testing::TestingRunner) {
    let headers = HEADERS.with(Cell::get);
    let areas: Vec<Area> = headers.iter().map(|text| header(test, text)).collect();
    for (i, (text, area)) in headers.iter().zip(&areas).enumerate() {
        let need = natural(test, text);
        let room = areas
            .get(i + 1)
            .map_or_else(|| area.width(), |next| next.min_x() - area.min_x());
        assert!(
            need <= room + 0.5,
            "{text}: needs {need} px, its column has {room}"
        );
    }
}

#[test]
fn penpot_columns_with_whole_headers_on_a_phone() {
    for headers in [
        ["Serie", "Anterior", "kg", "Reps", "RPE"],
        ["Set", "Previous", "kg", "Reps", "RIR"],
    ] {
        HEADERS.with(|cell| cell.set(headers));
        let test = render(1., 390.);
        assert_whole_headers(&test);
        let card_x = 20.;
        let starts: Vec<f32> = headers
            .iter()
            .map(|text| header(&test, text).min_x() - card_x)
            .collect();
        for (start, penpot) in starts.iter().zip([16., 70., 150., 202., 256.]) {
            assert!(
                (start - penpot).abs() < 1.,
                "column at {start}, Penpot {penpot}"
            );
        }
    }
}

#[test]
fn wide_screens_keep_the_columns_at_the_largest_text_size() {
    HEADERS.with(|cell| cell.set(["Serie", "Anterior", "kg", "Reps", "RPE"]));
    let test = render(2., 820.);
    assert_whole_headers(&test);
}

#[test]
fn phones_stack_labelled_rows_at_the_largest_text_size() {
    HEADERS.with(|cell| cell.set(["Serie", "Anterior", "kg", "Reps", "RPE"]));
    let test = render(2., 390.);
    // No header row: the labels travel with the values instead.
    assert_eq!(
        labels(&test, "Anterior").len(),
        1,
        "only the probe reads ANTERIOR"
    );
    let checks = support::role_areas(&test, AccessibilityRole::CheckBox);
    assert_eq!(checks.len(), 2);
    for check in checks {
        assert!(check.max_x() <= 370.5, "check {check:?} leaves the card");
    }
}
