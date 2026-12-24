//! Suggestions: every open one on M6 answered each way (accept, not now,
//! later with a day, does not apply with a reason) leaves the list for the
//! answered history; the "¿por qué?" sheet opens from Hoy, M6, MD1 and the
//! history.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::plan::{Response, ResponseReason};
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Route, Tab};
use support::{Seed, start};

fn calm_phone() -> myos_uikit::Environment {
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    environment
}

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn texts(test: &TestingRunner) -> Vec<String> {
    test.find_many(|node, _| node.text())
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

/// Press the first text reading `label`, scrolling it into view first.
fn press(test: &mut TestingRunner, label: &str) {
    for _ in 0..20 {
        let center = test
            .query(&find::text(label))
            .all()
            .first()
            .map(freya_testing::TestingNode::center);
        match center {
            Some(at) if at.y > 600. => test.scroll_at((at.x, 400.), (0., -150.)),
            Some(at) if at.y < 60. => test.scroll_at((at.x, 400.), (0., 150.)),
            _ => break,
        }
        settle(test);
    }
    let at = test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen: {:?}", texts(test)),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

fn missing() -> Nav {
    let mut nav = Nav::default();
    nav.select(Tab::Map);
    nav.push(Route::Missing);
    nav
}

fn open_ids(harness: &support::Harness) -> Vec<myos_core::plan::SuggestionId> {
    harness
        .core
        .insights()
        .suggestions()
        .data()
        .map(|cards| cards.iter().map(|card| card.id).collect())
        .unwrap_or_default()
}

fn answer_of(
    harness: &support::Harness,
    id: myos_core::plan::SuggestionId,
) -> Option<myos_core::plan::Answer> {
    harness.core.insights().answered().data().and_then(|cards| {
        cards
            .iter()
            .find(|card| card.id == id)
            .map(|card| card.answer)
    })
}

#[test]
fn each_answer_takes_a_suggestion_off_the_list() {
    let harness = start("suggestions-answer", Seed::Suggestions, Theme::Dark);
    let open = open_ids(&harness);
    assert!(
        open.len() >= 4,
        "the trained week has suggestions: {}",
        open.len()
    );
    let mut test = support::window(&harness, missing(), calm_phone(), (390., 844.));

    // Accept the first.
    let first = open[0];
    press(&mut test, "I'll do it");
    assert!(!open_ids(&harness).contains(&first));
    assert_eq!(
        answer_of(&harness, first).map(|answer| answer.response),
        Some(Response::Accepted)
    );

    // Not now.
    let second = open_ids(&harness)[0];
    press(&mut test, "Not now");
    assert_eq!(
        answer_of(&harness, second).map(|answer| answer.response),
        Some(Response::Ignored)
    );

    // Later: in three days.
    let third = open_ids(&harness)[0];
    press(&mut test, "Later");
    assert!(shows(&test, "When should it come back?"));
    press(&mut test, "In three days");
    let snoozed = answer_of(&harness, third).expect("snoozed");
    assert_eq!(snoozed.response, Response::Snoozed);
    let back = jiff::tz::Offset::UTC
        .to_timestamp(
            support::today()
                .checked_add(jiff::Span::new().days(3))
                .expect("day")
                .to_datetime(jiff::civil::Time::midnight()),
        )
        .expect("instant");
    assert_eq!(snoozed.snooze_until, Some(back));

    // Does not apply: an injury.
    let fourth = open_ids(&harness)[0];
    press(&mut test, "Doesn't apply");
    assert!(shows(&test, "Why doesn't it apply?"));
    press(&mut test, "I have an injury");
    let set_aside = answer_of(&harness, fourth).expect("not applicable");
    assert_eq!(set_aside.response, Response::NotApplicable);
    assert_eq!(set_aside.reason, Some(ResponseReason::Injury));

    for id in [first, second, third, fourth] {
        assert!(
            !open_ids(&harness).contains(&id),
            "answered ones leave the list"
        );
    }
    // The history lists them with the answer, and opens their "why?".
    press(&mut test, "Answered");
    assert!(
        shows(&test, "Doesn't apply · I have an injury"),
        "{:?}",
        texts(&test)
    );
    assert!(
        texts(&test)
            .iter()
            .any(|text| text.starts_with("Comes back on"))
    );
    press(&mut test, "Doesn't apply · I have an injury");
    assert!(
        shows(&test, "Your answer"),
        "the why sheet of an answered one"
    );
}

#[test]
fn why_opens_from_every_place_a_suggestion_shows() {
    let harness = start("suggestions-why", Seed::Suggestions, Theme::Dark);
    let cards = harness.core.insights().suggestions();
    let cards = cards.data().expect("open suggestions");
    // Hoy's card.
    let mut test = support::window(&harness, Nav::default(), calm_phone(), (390., 844.));
    press(&mut test, "Why?");
    assert!(shows(&test, "Got it"), "{:?}", texts(&test));
    // M6.
    let mut test = support::window(&harness, missing(), calm_phone(), (390., 844.));
    press(&mut test, "Why this?");
    assert!(shows(&test, "Got it"), "{:?}", texts(&test));
    // MD1 of a muscle with an open suggestion.
    let muscle = cards
        .iter()
        .find_map(|card| card.suggestion.muscle)
        .expect("a muscle suggestion");
    let mut nav = Nav::default();
    nav.select(Tab::Map);
    nav.push(Route::Muscle(muscle));
    let mut test = support::window(&harness, nav, calm_phone(), (390., 844.));
    press(&mut test, "Why?");
    assert!(shows(&test, "Got it"), "{:?}", texts(&test));
}

#[test]
fn hoy_answers_its_suggestion_and_lists_the_rest() {
    let harness = start("suggestions-hoy", Seed::Suggestions, Theme::Dark);
    let open = open_ids(&harness);
    let mut test = support::window(&harness, Nav::default(), calm_phone(), (390., 844.));
    let see_all = format!("See all {} suggestions", open.len());
    assert!(shows(&test, &see_all), "{:?}", texts(&test));
    // Hoy's accept answers the first; the next one takes its place.
    press(&mut test, "Add");
    assert_eq!(
        answer_of(&harness, open[0]).map(|answer| answer.response),
        Some(Response::Accepted)
    );
    press(&mut test, "Add");
    assert_eq!(
        answer_of(&harness, open[1]).map(|answer| answer.response),
        Some(Response::Accepted),
        "the card in its place answers for itself"
    );
    press(
        &mut test,
        &format!("See all {} suggestions", open.len() - 2),
    );
    assert!(shows(&test, "What's missing"), "{:?}", texts(&test));
}
