//! The interface language chosen in Idioma: it switches at once, is kept
//! in the preferences and comes back on the next start; following the
//! system clears it. The language is process-wide, so this binary is its
//! own.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Section};
use support::{Seed, start};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

fn press(test: &mut TestingRunner, label: &str) {
    let texts = test.find_many(|node, _| node.text());
    let at = test.query(&find::text(label)).all().last().map_or_else(
        || panic!("{label:?} is on screen: {texts:?}"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

#[test]
fn a_chosen_language_switches_the_interface_and_is_kept() {
    let i18n = istmo_i18n::I18n::global();
    i18n.set_supported(myos_ui::catalog().languages());
    let harness = start("language", Seed::Trained, Theme::Dark);
    let mut nav = Nav::default();
    nav.open_settings(Some(Section::Language));
    let mut test = support::window(&harness, nav.clone(), support::phone(1.), (390., 844.));
    assert!(shows(&test, "Interface language".to_uppercase().as_str()));
    press(&mut test, "Español");
    assert!(
        shows(&test, "IDIOMA DE LA APP"),
        "the interface is in Spanish at once"
    );
    let preferences = harness
        .core
        .settings()
        .view()
        .data()
        .expect("settings")
        .preferences
        .clone();
    assert_eq!(preferences.locale.as_deref(), Some("es"));
    // A new window (the next start) follows the kept choice.
    i18n.set_language(None);
    let restarted = support::window(&harness, nav, support::phone(1.), (390., 844.));
    assert!(
        shows(&restarted, "IDIOMA DE LA APP"),
        "applied again at start"
    );
    let mut test = restarted;
    press(&mut test, "Seguir al sistema");
    assert_eq!(
        harness
            .core
            .settings()
            .view()
            .data()
            .expect("settings")
            .preferences
            .locale,
        None
    );
    assert_eq!(i18n.chosen_language(), None, "the system's language again");
}
