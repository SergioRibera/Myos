//! The page frame: the header and the action stay while the content
//! scrolls, short windows give the room back to the content, and typing in
//! a fixed field never moves it.

mod support;

use std::cell::Cell;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::{TestingRunner, find};
use myos_uikit as ui;

thread_local! {
    static ENV: Cell<Option<State<ui::Environment>>> = const { Cell::new(None) };
    static SHOWING: Cell<Option<State<usize>>> = const { Cell::new(None) };
}

#[derive(Clone, PartialEq)]
struct Page;

impl Component for Page {
    fn render(&self) -> impl IntoElement {
        let query = use_state(|| "Query".to_owned());
        let showing = use_state(|| 0);
        SHOWING.with(|cell| cell.set(Some(showing)));
        ui::PageFrame::new()
            .top(ui::NavBar::new("Title"))
            .top(ui::SearchField::new(query, "Search"))
            .bottom(
                ui::Button::primary("Action")
                    .size(ui::ButtonSize::Large)
                    .expanded(),
            )
            .showing(showing())
            .children((1..=30).map(|row| {
                rect()
                    .height(Size::px(48.))
                    .child(ui::Text::new(format!("Row {row}")))
                    .into_element()
            }))
    }
}

fn app() -> Element {
    let env = ui::use_provide_environment(ui::Environment {
        safe_area: ui::Insets {
            top: 47.,
            right: 0.,
            bottom: 34.,
            left: 0.,
        },
        ..ui::Environment::default()
    });
    ENV.with(|cell| cell.set(Some(env)));
    ui::ThemeScope::new(ui::ThemeMode::Dark)
        .expanded()
        .child(ui::AppShell::new(Vec::new(), Page))
        .into_element()
}

fn settle(test: &mut TestingRunner) {
    test.sync_and_update();
    test.poll(Duration::from_millis(16), Duration::from_millis(400));
    test.sync_and_update();
}

fn opened(height: f32) -> TestingRunner {
    let mut test = support::runner(app, (390., height));
    settle(&mut test);
    test
}

fn scroll(test: &mut TestingRunner, by: f64) {
    test.scroll_at((195., 280.), (0., by));
    settle(test);
}

#[test]
fn the_header_and_the_action_stay_while_the_content_scrolls() {
    let mut test = opened(700.);
    let title = support::text_area(&test, "Title");
    let search = support::text_area(&test, "Query");
    let action = support::text_area(&test, "Action");
    let row = support::text_area(&test, "Row 1");
    assert!(title.min_y() >= 47., "below the status bar: {title:?}");
    assert!(action.max_y() <= 666., "above the home bar: {action:?}");
    scroll(&mut test, -300.);
    support::Frame::capture(&mut test, "page-scrolled");
    assert_eq!(support::text_area(&test, "Title"), title);
    assert_eq!(support::text_area(&test, "Query"), search);
    assert_eq!(support::text_area(&test, "Action"), action);
    assert!(support::text_area(&test, "Row 1").min_y() < row.min_y() - 100.);
}

#[test]
fn new_content_starts_from_its_top() {
    let mut test = opened(700.);
    let row = support::text_area(&test, "Row 1");
    scroll(&mut test, -300.);
    test.run_in(|| {
        SHOWING.with(Cell::get).expect("the page is mounted").set(1);
    });
    settle(&mut test);
    assert_eq!(support::text_area(&test, "Row 1"), row);
}

#[test]
fn a_short_window_scrolls_the_header_with_the_content() {
    let mut test = opened(330.);
    let search = support::text_area(&test, "Query");
    test.scroll_at((195., 220.), (0., -120.));
    settle(&mut test);
    support::Frame::capture(&mut test, "page-short");
    assert!(
        support::text_area(&test, "Query").min_y() < search.min_y() - 60.,
        "the search goes with the content"
    );
}

#[test]
fn typing_in_a_fixed_search_leaves_it_in_place() {
    let mut test = opened(700.);
    let search = support::text_area(&test, "Query");
    test.click_at(search.center().to_f64());
    settle(&mut test);
    test.run_in(|| {
        ENV.with(Cell::get)
            .expect("the app provides the environment")
            .write()
            .keyboard = 320.;
    });
    settle(&mut test);
    support::Frame::capture(&mut test, "page-typing");
    assert_eq!(support::text_area(&test, "Query"), search);
    assert!(!test.query(&find::text("Row 1")).all().is_empty());
    test.write_text("abc");
    settle(&mut test);
    assert!(
        test.query(&find::text("Query")).all().is_empty(),
        "the search keeps the keyboard's text"
    );
}
