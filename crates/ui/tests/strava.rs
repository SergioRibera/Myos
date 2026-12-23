//! Strava on A7 and O6 against a loopback server: connecting through the
//! browser (a recorded grant) sends the code, imports the activities the
//! server read as sessions, shows the last sync; "Import now" reads the
//! feed again; disconnecting asks first; every state of the card drawn
//! (signed out, not offered, not connected, the first import, connected,
//! activities not readable, offline, failed) in both themes, three widths
//! and 200 % text.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_api::account::AccountInfo;
use myos_api::auth::{SignedIn, TokenPair};
use myos_api::common::{Bytes, Secret};
use myos_api::strava::{
    StravaActivities, StravaActivity, StravaAvailability, StravaConnection, StravaLink,
    StravaStatus,
};
use myos_app::{Action, Observable};
use myos_core::profile::{Preferences, Theme};
use myos_ui::nav::{Nav, Section};
use support::server::{Reply, Request, TestServer, json, status};
use support::{Harness, Seed, start_with_server};

/// What the fake server answers about Strava.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The server has no Strava client.
    NotOffered,
    /// Linkable, not linked.
    Unlinked,
    /// Linked, the first 90 days still coming in.
    Backfilling,
    /// Linked and read.
    Linked,
    /// Linked without the activity scope.
    CannotRead,
    /// Every call fails.
    Failing,
    /// No answer at all.
    Offline,
}

#[derive(Debug)]
struct State {
    mode: Mode,
    linked_with: Option<String>,
}

fn activity(id: i64, rev: i64) -> StravaActivity {
    StravaActivity {
        id,
        rev,
        sport: "Run".into(),
        // Monday 16 November 2026, 07:30 UTC.
        start_ms: 1_794_814_200_000 + id * 60_000,
        utc_offset_s: -10_800,
        elapsed_s: 1_800,
        distance_m: Some(5_000.0),
        average_bpm: Some(150),
        max_bpm: Some(172),
        deleted: false,
    }
}

fn strava_status(mode: Mode) -> StravaStatus {
    let connection = |backfilled, can_read| {
        Some(StravaConnection {
            connected_at_ms: 1_794_900_000_000,
            can_read,
            backfilled,
            activities: 38,
            last_read_at_ms: Some(1_794_990_000_000),
        })
    };
    StravaStatus {
        available: mode != Mode::NotOffered,
        client_id: (mode != Mode::NotOffered).then(|| "1234".into()),
        connection: match mode {
            Mode::Backfilling => connection(false, true),
            Mode::Linked => connection(true, true),
            Mode::CannotRead => connection(true, false),
            Mode::NotOffered | Mode::Unlinked | Mode::Failing | Mode::Offline => None,
        },
    }
}

fn answer(state: &Mutex<State>, request: &Request) -> Reply {
    if request.path == "/v1/auth/email/verify" {
        return json(&SignedIn {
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
        });
    }
    answer_api(&mut state.lock().expect("lock"), request)
}

fn answer_api(state: &mut State, request: &Request) -> Reply {
    // Whether the server can link Strava is answered even when its other
    // calls fail: the client is configured, the rest is down.
    if request.path == "/v1/integrations/strava/available" && state.mode != Mode::Offline {
        return json(&StravaAvailability {
            available: state.mode != Mode::NotOffered,
        });
    }
    match state.mode {
        Mode::Failing => return status(500),
        Mode::Offline => return None,
        _ => {}
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/integrations/strava") => json(&strava_status(state.mode)),
        ("POST", "/v1/integrations/strava") => {
            let link: StravaLink = request.json();
            state.linked_with = Some(link.code.expose().to_owned());
            state.mode = Mode::Linked;
            json(&strava_status(state.mode))
        }
        ("DELETE", "/v1/integrations/strava") => {
            state.mode = Mode::Unlinked;
            status(204)
        }
        ("GET", "/v1/integrations/strava/activities") => {
            let after: i64 = request
                .query
                .split('&')
                .find_map(|pair| pair.strip_prefix("after="))
                .and_then(|after| after.parse().ok())
                .unwrap_or(0);
            let activities: Vec<_> = [activity(1, 10), activity(2, 11)]
                .into_iter()
                .filter(|activity| activity.rev > after)
                .collect();
            let next = activities.last().map_or(after, |activity| activity.rev);
            json(&StravaActivities { activities, next })
        }
        ("GET", _) => json(&Vec::<u8>::new()),
        _ => status(404),
    }
}

fn signed_in(name: &str, mode: Mode) -> (Harness, TestServer, Arc<Mutex<State>>) {
    signed_in_from(name, mode, Seed::Trained)
}

fn signed_in_from(name: &str, mode: Mode, seed: Seed) -> (Harness, TestServer, Arc<Mutex<State>>) {
    let state = Arc::new(Mutex::new(State {
        mode,
        linked_with: None,
    }));
    let handler = Arc::clone(&state);
    let server = TestServer::start(move |request| answer(&handler, request));
    let harness = start_with_server(name, seed, Theme::Dark, &server.base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    (harness, server, state)
}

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

fn snap(test: &mut TestingRunner, name: &str) {
    let png = test.render();
    assert!(!png.is_empty());
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), png.as_bytes()).expect("snapshot");
    }
}

fn integrations() -> Nav {
    let mut nav = Nav::default();
    nav.open_settings(Some(Section::Health));
    nav
}

fn phone(harness: &Harness, nav: Nav) -> TestingRunner {
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    support::window(harness, nav, environment, (390., 1600.))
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

/// `nav` in both themes, three widths and the phone at 200 % text.
fn draw(harness: &Harness, name: &str, nav: &Nav) {
    for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
        set_theme(harness, theme);
        for (width, size) in [
            ("compact", (390., 844.)),
            ("medium", (820., 1180.)),
            ("expanded", (1440., 900.)),
        ] {
            let mut environment = if width == "expanded" {
                support::desktop()
            } else {
                support::phone(1.)
            };
            environment.reduced_motion = true;
            let mut test = support::window(harness, nav.clone(), environment, size);
            settle(&mut test);
            snap(&mut test, &format!("{name}-{theme_name}-{width}"));
        }
    }
    set_theme(harness, Theme::Dark);
    let mut environment = support::phone(2.);
    environment.reduced_motion = true;
    let mut test = support::window(harness, nav.clone(), environment, (390., 844.));
    settle(&mut test);
    snap(&mut test, &format!("{name}-dark-compact-200"));
}

#[test]
fn strava_is_connected_imported_and_disconnected_from_a7() {
    let (harness, _server, state) = signed_in("strava-flow", Mode::Unlinked);
    let mut test = phone(&harness, integrations());
    assert!(shows(&test, "Not connected"), "A7 offers Strava");
    press(&mut test, "Connect");
    assert_eq!(
        state.lock().expect("lock").linked_with.as_deref(),
        Some("strava-code"),
        "the browser's code reached the server"
    );
    let test = phone(&harness, integrations());
    assert!(shows(&test, "Connected"));
    let sessions = harness
        .core
        .training()
        .history(myos_core::volume::DaySpan::iso_week(support::today()))
        .data()
        .cloned()
        .unwrap_or_default();
    assert!(
        sessions
            .iter()
            .filter(|session| {
                session
                    .exercises
                    .iter()
                    .any(|named| named.id == support::exercise(support::RUN))
            })
            .count()
            >= 2,
        "both runs are sessions"
    );
}

#[test]
fn import_now_and_disconnect_ask_and_tell() {
    let (harness, server, state) = signed_in("strava-disconnect", Mode::Linked);
    let mut test = phone(&harness, integrations());
    press(&mut test, "Import");
    assert!(
        shows(&test, "Strava activities are up to date."),
        "imported"
    );
    assert!(server.called("GET", "/v1/integrations/strava/activities"));
    press(&mut test, "Disconnect Strava");
    assert!(shows(&test, "Disconnect Strava?"), "asks first");
    snap(&mut test, "strava-disconnect-question");
    let buttons = test.query(&find::text("Disconnect Strava")).count();
    assert!(buttons >= 2, "the row and the dialog's button");
    press(&mut test, "Disconnect Strava");
    assert!(server.called("DELETE", "/v1/integrations/strava"));
    assert_eq!(state.lock().expect("lock").mode, Mode::Unlinked);
    assert!(shows(&test, "Strava is disconnected."));
}

#[test]
fn strava_shows_only_where_the_server_can_link_it() {
    for (mode, offered) in [
        (Mode::NotOffered, false),
        (Mode::Offline, false),
        (Mode::Unlinked, true),
        (Mode::Failing, true),
    ] {
        let (harness, _server, _state) = signed_in(&format!("strava-offered-{mode:?}"), mode);
        let mut test = phone(&harness, integrations());
        settle(&mut test);
        assert_eq!(shows(&test, "Strava"), offered, "{mode:?}");
    }
    let signed_out = support::start("strava-offered-signed-out", Seed::Trained, Theme::Dark);
    let mut test = phone(&signed_out, integrations());
    settle(&mut test);
    assert!(!shows(&test, "Strava"), "no server to ask");
}

#[test]
fn every_state_of_the_strava_card() {
    let signed_out = support::start("strava-signed-out", Seed::Trained, Theme::Dark);
    draw(&signed_out, "strava-a7-signed-out", &integrations());
    for (name, mode) in [
        ("not-offered", Mode::NotOffered),
        ("unlinked", Mode::Unlinked),
        ("backfilling", Mode::Backfilling),
        ("linked", Mode::Linked),
        ("cannot-read", Mode::CannotRead),
        ("failed", Mode::Failing),
        ("offline", Mode::Offline),
    ] {
        let (harness, _server, _state) = signed_in(&format!("strava-{name}"), mode);
        draw(&harness, &format!("strava-a7-{name}"), &integrations());
    }
    // O6: the onboarding step with Strava's row and the first import.
    for (name, mode) in [
        ("unlinked", Mode::Unlinked),
        ("backfilling", Mode::Backfilling),
    ] {
        let (harness, _server, _state) =
            signed_in_from(&format!("strava-o6-{name}"), mode, Seed::Fresh);
        let settings = harness.core.settings();
        for step in myos_app::settings::OnboardingStep::ALL {
            if step != myos_app::settings::OnboardingStep::Connect {
                settings.pass_step(step).expect("passed");
            }
        }
        draw(&harness, &format!("strava-o6-{name}"), &Nav::default());
    }
}

#[test]
fn the_sign_in_sheet_opens_over_onboarding_and_closes_with_it() {
    // A service connected from onboarding without a live session asks to
    // sign in: the sheet shows there instead of waiting for the app.
    let (harness, _server, _state) =
        signed_in_from("strava-o6-sign-in", Mode::Unlinked, Seed::Fresh);
    let settings = harness.core.settings();
    for step in myos_app::settings::OnboardingStep::ALL {
        if step != myos_app::settings::OnboardingStep::Connect {
            settings.pass_step(step).expect("passed");
        }
    }
    let mut nav = Nav::default();
    nav.open(myos_ui::nav::Sheet::SignIn);
    let test = phone(&harness, nav);
    assert!(
        shows(&test, "Bring what you already measured"),
        "on the step"
    );
    assert!(shows(&test, "Your account"), "the sheet over it");
}
