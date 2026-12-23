//! Desktop keyboard shortcuts end to end over a real database: the number
//! keys follow the sidebar, `N` opens Registrar, `Ctrl+K` the search (or
//! `⌘K` on an Apple keyboard) and `Ctrl+,` the settings; none fires while a
//! text field is typed in or a sheet is open; the search finds screens,
//! exercises and routines, moves with the arrows and opens with Enter;
//! DB7 lists the shortcuts with the keyboard's own modifier names.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use freya_testing::prelude::{Code, Key, KeyboardEventName, Modifiers, NamedKey, PlatformEvent};
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Route, Section, Tab};
use myos_ui::platform::UiPlatform as _;
use myos_uikit::ShortcutKeys;
use support::{Harness, Seed, start};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

fn expect(test: &TestingRunner, label: &str, why: &str) {
    assert!(
        shows(test, label),
        "{why}: {label:?} is not on screen: {:?}",
        test.find_many(|node, _| node.text())
    );
}

fn press(test: &mut TestingRunner, label: &str) {
    let at = test.query(&find::text(label)).all().last().map_or_else(
        || panic!("{label:?} is on screen"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

/// Press `key` with `modifiers` held.
fn key(test: &mut TestingRunner, key: Key, modifiers: Modifiers) {
    test.send_event(PlatformEvent::Keyboard {
        name: KeyboardEventName::KeyDown,
        key,
        code: Code::Unidentified,
        modifiers,
    });
    test.sync_and_update();
    settle(test);
}

fn character(test: &mut TestingRunner, typed: &str) {
    key(test, Key::Character(typed.to_owned()), Modifiers::empty());
}

/// Write the window as `<name>.png` when `MYOS_UI_SNAPSHOT` is set.
fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

/// The navigation the window keeps now.
fn nav_now(harness: &Harness) -> Nav {
    Nav::decode(
        &harness
            .recorder
            .saved_navigation()
            .expect("navigation kept"),
    )
}

fn desktop(harness: &Harness, keys: ShortcutKeys, nav: Nav) -> TestingRunner {
    let mut environment = support::desktop();
    environment.reduced_motion = true;
    environment.shortcut_keys = keys;
    let mut test = support::window(harness, nav, environment, (1440., 900.));
    settle(&mut test);
    test
}

#[test]
fn number_keys_go_to_the_sidebar_destinations() {
    let harness = start("shortcuts-places", Seed::Routines, Theme::Dark);
    let mut test = desktop(&harness, ShortcutKeys::Standard, Nav::default());
    character(&mut test, "3");
    assert_eq!(
        nav_now(&harness).top(),
        Some(&Route::Routines),
        "3: Rutinas"
    );
    character(&mut test, "4");
    assert!(
        matches!(nav_now(&harness).top(), Some(Route::Diet(_))),
        "4: Alimentación"
    );
    character(&mut test, "2");
    assert_eq!(nav_now(&harness).tab(), Tab::Map, "2: Mapa");
    character(&mut test, "9");
    assert_eq!(
        nav_now(&harness).top(),
        Some(&Route::Settings(None)),
        "9: Ajustes"
    );
    character(&mut test, "8");
    assert_eq!(
        nav_now(&harness).top(),
        Some(&Route::Settings(Some(Section::Professionals))),
        "8: Mis profesionales"
    );
    character(&mut test, "1");
    let nav = nav_now(&harness);
    assert_eq!((nav.tab(), nav.top()), (Tab::Today, None), "1: Hoy");
    // A modifier makes it another key.
    key(&mut test, Key::Character("3".into()), Modifiers::ALT);
    assert_eq!(nav_now(&harness).tab(), Tab::Today);
}

#[test]
fn n_opens_registrar_and_the_command_keys_search_and_settings() {
    let harness = start("shortcuts-command", Seed::Routines, Theme::Dark);
    let mut test = desktop(&harness, ShortcutKeys::Standard, Nav::default());
    character(&mut test, "n");
    expect(&test, "What did you do?", "N opens Registrar");
    // A sheet keeps its keys: the number keys do nothing under it.
    character(&mut test, "3");
    assert_eq!(nav_now(&harness).tab(), Tab::Today);
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    key(&mut test, Key::Character(",".into()), Modifiers::CONTROL);
    assert_eq!(nav_now(&harness).top(), Some(&Route::Settings(None)));
    // ⌘ is not the command key on a PC keyboard.
    key(&mut test, Key::Character("k".into()), Modifiers::META);
    assert!(!shows(&test, "Screens, exercises and routines"));
    key(&mut test, Key::Character("k".into()), Modifiers::CONTROL);
    expect(
        &test,
        "Screens, exercises and routines",
        "Ctrl+K opens the search",
    );
    expect(&test, "Ctrl+K", "the field shows its own shortcut");

    let apple = start("shortcuts-apple", Seed::Routines, Theme::Dark);
    let mut test = desktop(&apple, ShortcutKeys::Apple, Nav::default());
    key(&mut test, Key::Character("k".into()), Modifiers::CONTROL);
    assert!(
        !shows(&test, "Screens, exercises and routines"),
        "Control is not Command on a Mac"
    );
    key(&mut test, Key::Character("k".into()), Modifiers::META);
    expect(
        &test,
        "Screens, exercises and routines",
        "⌘K opens the search",
    );
    expect(&test, "\u{2318}K", "the Apple modifier is named");
}

#[test]
fn shortcuts_never_fire_while_a_text_field_is_typed_in() {
    let harness = start("shortcuts-typing", Seed::Routines, Theme::Dark);
    let mut nav = Nav::default();
    nav.open_routines();
    let mut test = desktop(&harness, ShortcutKeys::Standard, nav);
    // The exercises pane's search field (DB2).
    press(&mut test, "Search exercises");
    character(&mut test, "3");
    character(&mut test, "n");
    let nav = nav_now(&harness);
    assert_eq!(nav.top(), Some(&Route::Routines), "still on the routines");
    assert!(!shows(&test, "What did you do?"), "N typed, not pressed");
    expect(&test, "3n", "both keys went into the field");
}

#[test]
fn the_search_finds_screens_exercises_and_routines() {
    let harness = start("shortcuts-search", Seed::Routines, Theme::Dark);
    let mut test = desktop(&harness, ShortcutKeys::Standard, Nav::default());
    key(&mut test, Key::Character("k".into()), Modifiers::CONTROL);
    // Nothing typed: the destinations with their number keys.
    expect(&test, "SCREENS", "the destinations first");
    expect(&test, "Nutrition", "a destination");
    snap(&mut test, "flow-search-empty");
    // The field has the focus: typing goes into it, not to the shortcuts.
    test.write_text("press");
    settle(&mut test);
    expect(&test, "EXERCISES", "exercises found");
    expect(&test, "Press de banca", "by name");
    snap(&mut test, "flow-search-exercise");
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    let nav = nav_now(&harness);
    assert!(
        matches!(nav.top(), Some(Route::Exercise(_))),
        "Enter opens the first result: {:?}",
        nav.top()
    );

    // A routine, chosen with the arrows, opens beside the list (DB2).
    key(&mut test, Key::Character("k".into()), Modifiers::CONTROL);
    test.write_text("piernas");
    settle(&mut test);
    expect(&test, "ROUTINES", "routines found");
    for _ in 0..12 {
        test.press_key(Key::Named(NamedKey::ArrowDown));
    }
    settle(&mut test);
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    assert_eq!(nav_now(&harness).top(), Some(&Route::Routines));
    assert_eq!(
        test.query(&find::text("Empuje / Tirón / Piernas")).count(),
        3,
        "the routine is open beside the list"
    );

    // A settings section by its name, accents aside.
    key(&mut test, Key::Character("k".into()), Modifiers::CONTROL);
    test.write_text("units");
    settle(&mut test);
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    assert_eq!(
        nav_now(&harness).top(),
        Some(&Route::Settings(Some(Section::Units)))
    );

    // Nothing found.
    key(&mut test, Key::Character("k".into()), Modifiers::CONTROL);
    test.write_text("zzqx");
    settle(&mut test);
    expect(&test, "Nothing found", "an empty result says so");
    snap(&mut test, "flow-search-none");
}

#[test]
fn db7_lists_the_shortcuts_in_the_keyboards_names() {
    let harness = start("shortcuts-list", Seed::Trained, Theme::Dark);
    let mut nav = Nav::default();
    nav.open_settings(Some(Section::Appearance));
    let mut test = desktop(&harness, ShortcutKeys::Standard, nav.clone());
    expect(
        &test,
        "Shortcuts: 1 – 9 sections · N log · Ctrl+K search · Ctrl+, settings",
        "the line under the details",
    );
    press(&mut test, "Keyboard shortcuts");
    for label in ["1 – 9", "N", "Ctrl+K", "Ctrl+,", "Esc", "↑ ↓", "Enter"] {
        expect(&test, label, "a key of the list");
    }
    snap(&mut test, "flow-shortcuts-list");

    let apple = start("shortcuts-list-apple", Seed::Trained, Theme::Dark);
    let test = desktop(&apple, ShortcutKeys::Apple, nav);
    expect(
        &test,
        "Shortcuts: 1 – 9 sections · N log · \u{2318}K search · \u{2318}, settings",
        "Apple's modifier",
    );
    let phone = support::window(
        &harness,
        {
            let mut nav = Nav::default();
            nav.open_settings(Some(Section::Appearance));
            nav
        },
        support::phone(1.),
        (390., 844.),
    );
    assert!(
        !shows(&phone, "Keyboard shortcuts"),
        "phones do not list them"
    );
}
