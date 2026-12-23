//! The loading state of every screen that reads the server, drawn while
//! the read is still on its way (R1's pending routines, R5's link uses,
//! R6's previews, the account and professionals settings): server work is held back
//! ([`support::Deferred`]) after signing in, each screen is drawn in both
//! appearances, at the three widths and on the phone at 200 % text, then
//! the held reads run and the screen leaves its loading state.

mod support;

use freya_testing::TestingRunner;
use myos_api::account::AccountInfo;
use myos_api::auth::{SignedIn, TokenPair};
use myos_api::common::{Bytes, Secret};
use myos_app::links::LinkKind;
use myos_app::{Action, Observable};
use myos_core::profile::{Preferences, Theme};
use myos_ui::nav::{Nav, Route, Section, Tab};
use support::server::{Reply, Request, TestServer, json};
use support::{Deferred, Harness, Seed, start_deferred};

/// The widths a screen is drawn at.
const SIZES: [(&str, (f32, f32)); 3] = [
    ("compact", (390., 844.)),
    ("medium", (820., 1180.)),
    ("expanded", (1440., 900.)),
];

fn answer(request: &Request) -> Reply {
    match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/v1/auth/email/verify") => json(&SignedIn {
            tokens: TokenPair {
                access_token: Secret("access".into()),
                access_expires_in_s: 3_600,
                refresh_token: Secret("refresh".into()),
                refresh_expires_in_s: 86_400,
                session_id: uuid::Uuid::from_u128(7),
            },
            account: AccountInfo {
                user_id: uuid::Uuid::from_u128(8),
                account_key: Bytes(vec![3; 32]),
                id_epoch: 1,
                created_at_ms: 0,
                deletion_due_at_ms: None,
            },
            created: false,
        }),
        ("GET", _) => json(&Vec::<u8>::new()),
        _ => support::server::status(404),
    }
}

/// A signed-in app whose server work is held from now on.
fn held(name: &str, seed: Seed) -> (Harness, std::sync::Arc<Deferred>) {
    let server = TestServer::start(answer);
    let (harness, deferred) = start_deferred(name, seed, Theme::Dark, &server.base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    deferred.hold();
    (harness, deferred)
}

fn set_theme(harness: &Harness, theme: Theme) {
    let settings = harness.core.settings();
    let mut preferences = settings
        .view()
        .data()
        .map_or_else(Preferences::default, |view| view.preferences.clone());
    preferences.theme = theme;
    settings.set_preferences(&preferences).expect("theme");
}

fn snap(test: &mut TestingRunner, name: &str) {
    let png = test.render();
    assert!(!png.is_empty(), "{name} renders");
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), png.as_bytes()).expect("snapshot");
    }
}

/// Draw `nav` while its reads are held, in every appearance and width;
/// each window holds at least one read back.
fn draw_loading(harness: &Harness, deferred: &Deferred, name: &str, nav: &Nav) {
    draw_loading_after(harness, deferred, name, nav, None);
}

/// [`draw_loading`] after pressing `press` (a tab of the screen).
fn draw_loading_after(
    harness: &Harness,
    deferred: &Deferred,
    name: &str,
    nav: &Nav,
    press: Option<&str>,
) {
    for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
        set_theme(harness, theme);
        for (width, size) in SIZES {
            let mut environment = if width == "expanded" {
                support::desktop()
            } else {
                support::phone(1.)
            };
            environment.reduced_motion = true;
            let before = deferred.waiting();
            let mut test = support::window(harness, nav.clone(), environment, size);
            if let Some(label) = press {
                tap(&mut test, label);
            }
            assert!(
                deferred.waiting() > before,
                "{name}: the screen reads the server"
            );
            snap(&mut test, &format!("{name}-loading-{theme_name}-{width}"));
        }
    }
    set_theme(harness, Theme::Dark);
    let mut environment = support::phone(2.);
    environment.reduced_motion = true;
    let mut test = support::window(harness, nav.clone(), environment, (390., 844.));
    if let Some(label) = press {
        tap(&mut test, label);
    }
    snap(&mut test, &format!("{name}-loading-dark-compact-200"));
}

/// Press `label` where the layout shows it (phones show tabs that wider
/// layouts list one under the other).
fn tap(test: &mut TestingRunner, label: &str) {
    let Some(at) = test
        .query(&freya_testing::prelude::find::text(label))
        .all()
        .first()
        .map(freya_testing::TestingNode::center)
    else {
        return;
    };
    test.click_at(at);
    test.poll_n(std::time::Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn settings(section: Section) -> Nav {
    let mut nav = Nav::default();
    nav.open_settings(Some(section));
    nav
}

#[test]
fn account_and_professionals_load() {
    let (harness, deferred) = held("loading-settings", Seed::Trained);
    draw_loading(
        &harness,
        &deferred,
        "settings-account",
        &settings(Section::Account),
    );
    draw_loading(
        &harness,
        &deferred,
        "settings-professionals",
        &settings(Section::Professionals),
    );
    deferred.release();
    assert_eq!(deferred.waiting(), 0, "every held read ran");
}

#[test]
fn routines_and_links_load() {
    let (harness, deferred) = held("loading-routines", Seed::Routines);
    let mut routines = Nav::default();
    routines.open_routines();
    draw_loading_after(
        &harness,
        &deferred,
        "routines-assigned",
        &routines,
        Some("Assigned"),
    );
    for (name, kind) in [
        ("link-routine", LinkKind::RoutineShare),
        ("link-invitation", LinkKind::ClientInvitation),
    ] {
        let mut nav = Nav::default();
        nav.select(Tab::Today);
        nav.push(Route::Link(kind, "token".into()));
        draw_loading(&harness, &deferred, name, &nav);
    }
    // R5: the uses of a link made before.
    let routine = harness
        .core
        .training()
        .routine_list()
        .data()
        .and_then(|view| view.cards.first().map(|card| card.id))
        .expect("a routine");
    harness
        .core
        .sharing()
        .create(
            routine,
            myos_core::routine::ShareMode::Copy,
            false,
            None,
            "https://myos.example",
        )
        .expect("a link");
    let mut share = Nav::default();
    share.open_routines();
    share.push(Route::RoutineShare(routine));
    draw_loading(&harness, &deferred, "routine-share-uses", &share);
    deferred.release();
}
