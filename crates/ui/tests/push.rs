//! A3's "Mensajes" and remote push end to end against a small HTTP server:
//! every push state drawn in both appearances, at every width and at
//! 200 % text (registered, checking, signed out, needs the permission, no
//! distributor with its store pages, the distributor wants the user, not
//! offered here or by the server, failed), the professionals' extra
//! switch, a switch synced to what the server is told, a store page
//! opened, "I installed it" registering, a pushed message shown as a notice
//! with "See", and tapped notifications opening their screens.

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_api::account::AccountInfo;
use myos_api::auth::{SignedIn, TokenPair};
use myos_api::common::{Bytes, Secret};
use myos_api::push::{PushDestination, PushTopic, RegisterPush};
use myos_app::platform::{NotificationPermission, PushRegisterError};
use myos_app::push::PushState;
use myos_app::{Action, Observable};
use myos_core::profile::{Preferences, Theme};
use myos_ui::nav::{Nav, Section, Tab};
use myos_ui::platform::Recorded;
use support::{Harness, Seed, start_with_server};

/// What the server was told, and how it answers.
#[derive(Default)]
struct Server {
    targets: Vec<RegisterPush>,
    /// `GET /v1/push/config` answers 500.
    failing: bool,
    /// The server does not push.
    off: bool,
    /// The account has a professional profile.
    professional: bool,
}

type Shared = Arc<Mutex<Server>>;

fn answer(state: &mut Server, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let json = |value: serde_json::Result<String>| (200, value.expect("answers serialize"));
    match (method, path) {
        ("POST", "/v1/auth/email/verify") => json(serde_json::to_string(&SignedIn {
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
        })),
        ("GET", "/v1/push/config") if state.failing => (500, String::new()),
        ("GET", "/v1/push/config") => json(serde_json::to_string(&myos_api::push::PushConfig {
            available: !state.off,
            vapid_public_key: (!state.off).then(|| "vapid".to_owned()),
        })),
        ("PUT", "/v1/push/target") => {
            state
                .targets
                .push(serde_json::from_slice(body).expect("a registration"));
            (204, String::new())
        }
        ("GET", "/v1/pro/profile") => json(serde_json::to_string(&state.professional.then(|| {
            myos_api::orgs::ProfessionalProfile {
                display_name: "Ana".into(),
                kind: myos_api::orgs::ProfessionalKind::Trainer,
            }
        }))),
        _ => (404, String::new()),
    }
}

/// Serve on a free loopback port; one request per connection.
fn serve() -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let shared = Shared::default();
    let state = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("myos-test-server".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                reader.read_line(&mut line).expect("request line");
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_owned();
                let path = parts.next().unwrap_or_default().to_owned();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("header");
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("body");
                let (status, reply) =
                    answer(&mut state.lock().expect("lock"), &method, &path, &body);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n",
                    reply.len()
                );
                let _closed = stream
                    .write_all(head.as_bytes())
                    .and_then(|()| stream.write_all(reply.as_bytes()));
            }
        })
        .expect("server thread");
    (base, shared)
}

/// A signed-in app against the test server, push registering.
fn signed_in(name: &str) -> (Harness, Shared) {
    let (base, server) = serve();
    let harness = start_with_server(name, Seed::Trained, Theme::Dark, &base);
    harness.push.set(Some(Ok(())));
    harness.notifications.set(NotificationPermission::Granted);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    (harness, server)
}

const SIZES: [(&str, (f32, f32)); 3] = [
    ("compact", (390., 1400.)),
    ("medium", (820., 1400.)),
    ("expanded", (1440., 1400.)),
];

fn set_theme(harness: &Harness, theme: Theme) {
    let settings = harness.core.settings();
    let mut preferences = settings
        .view()
        .data()
        .map_or_else(Preferences::default, |view| view.preferences.clone());
    preferences.theme = theme;
    settings.set_preferences(&preferences).expect("theme");
}

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn texts(test: &TestingRunner) -> Vec<String> {
    test.find_many(|node, _| node.text())
}

fn press(test: &mut TestingRunner, label: &str) {
    let at = test.query(&find::text(label)).all().last().map_or_else(
        || panic!("{label:?} is on screen: {:?}", texts(test)),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

fn notifications() -> Nav {
    let mut nav = Nav::default();
    nav.open_settings(Some(Section::Notifications));
    nav
}

/// Render `nav` and check every text is translated; written out with
/// `MYOS_UI_SNAPSHOT`.
fn check(test: &mut TestingRunner, name: &str) {
    settle(test);
    for text in test.find_many(|node, _| node.text()) {
        let looks_like_id = text.contains('-')
            && text
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        assert!(!looks_like_id, "{name}: untranslated message {text:?}");
    }
    let png = test.render();
    assert!(!png.is_empty(), "{name} renders");
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), png.as_bytes()).expect("snapshot");
    }
}

/// A3 in both themes, every width, and the phone at 200 % text; the
/// state's text is on screen in each.
fn draw(harness: &Harness, name: &str, expected: &str) {
    for theme in [Theme::Dark, Theme::Light] {
        set_theme(harness, theme);
        let theme_name = if theme == Theme::Dark {
            "dark"
        } else {
            "light"
        };
        for (width, size) in SIZES {
            let mut environment = if width == "expanded" {
                support::desktop()
            } else {
                support::phone(1.)
            };
            environment.reduced_motion = true;
            let mut test = support::window(harness, notifications(), environment, size);
            check(&mut test, &format!("push-{name}-{theme_name}-{width}"));
            assert!(shows(&test, expected), "{name} {width}: {expected:?}");
        }
    }
    set_theme(harness, Theme::Dark);
    let mut environment = support::phone(2.);
    environment.reduced_motion = true;
    let mut test = support::window(harness, notifications(), environment, (390., 2400.));
    check(&mut test, &format!("push-{name}-dark-compact-200"));
    assert!(shows(&test, expected), "{name} at 200 %: {expected:?}");
}

#[test]
fn every_push_state_in_a3() {
    let (harness, server) = signed_in("push-states");
    assert_eq!(harness.core.push().state().get(), PushState::Registered);
    draw(
        &harness,
        "registered",
        "We let you know even when Myos is closed.",
    );

    harness.notifications.set(NotificationPermission::Denied);
    harness.core.push().refresh();
    draw(
        &harness,
        "permission",
        "Allow notifications above to see them.",
    );
    harness.notifications.set(NotificationPermission::Granted);

    harness
        .push
        .set(Some(Err(PushRegisterError::NoDistributor)));
    harness.core.push().refresh();
    draw(
        &harness,
        "no-distributor",
        "Get notices with the app closed",
    );

    harness
        .push
        .set(Some(Err(PushRegisterError::ActionRequired)));
    harness.core.push().refresh();
    draw(
        &harness,
        "action-required",
        "Open your notices app to finish setting it up.",
    );

    harness.push.set(None);
    harness.core.push().refresh();
    draw(
        &harness,
        "unsupported",
        "On this device notices arrive while Myos is open.",
    );

    harness.push.set(Some(Ok(())));
    server.lock().expect("lock").off = true;
    harness.core.push().refresh();
    draw(
        &harness,
        "server-off",
        "The server does not send notices yet; you will see them when you open Myos.",
    );

    let mut state = server.lock().expect("lock");
    state.off = false;
    state.failing = true;
    drop(state);
    harness.core.push().refresh();
    assert!(matches!(
        harness.core.push().state().get(),
        PushState::Failed(_)
    ));
    draw(&harness, "failed", "Messages from professionals");
}

#[test]
fn signed_out_and_professional_variants() {
    let (base, _server) = serve();
    let signed_out = start_with_server("push-signed-out", Seed::Trained, Theme::Dark, &base);
    signed_out.push.set(Some(Ok(())));
    signed_out.core.push().refresh();
    draw(
        &signed_out,
        "signed-out",
        "Sign in to get these notices with the app closed.",
    );

    let (harness, server) = signed_in("push-professional");
    server.lock().expect("lock").professional = true;
    draw(&harness, "professional", "Client alerts");
}

#[test]
fn switches_store_pages_and_installing_a_distributor() {
    let (harness, server) = signed_in("push-actions");
    let topics = || {
        server
            .lock()
            .expect("lock")
            .targets
            .last()
            .map(|target| target.topics.clone())
    };
    assert_eq!(
        topics(),
        Some(vec![PushTopic::Professionals, PushTopic::ClientAlerts])
    );
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    let mut test = support::window(&harness, notifications(), environment, (390., 1400.));
    settle(&mut test);
    press(&mut test, "Messages from professionals");
    settle(&mut test);
    assert_eq!(
        topics(),
        Some(vec![PushTopic::ClientAlerts]),
        "the server is told"
    );

    harness
        .push
        .set(Some(Err(PushRegisterError::NoDistributor)));
    harness.core.push().refresh();
    settle(&mut test);
    press(&mut test, "Sunup");
    settle(&mut test);
    assert!(harness.recorder.calls().contains(&Recorded::OpenedUrl(
        "https://f-droid.org/en/packages/org.unifiedpush.distributor.sunup/".into()
    )));
    harness.push.set(Some(Ok(())));
    press(&mut test, "I installed it");
    settle(&mut test);
    assert_eq!(harness.core.push().state().get(), PushState::Registered);
    assert!(shows(&test, "We let you know even when Myos is closed."));
}

#[test]
fn pushed_messages_show_as_notices_and_taps_open_their_screen() {
    let (harness, _server) = signed_in("push-notices");
    let (notice, notices) = flume::unbounded();
    let (destination, destinations) = flume::unbounded();
    let feeds = myos_ui::Feeds {
        notices: Some(notices),
        destinations: Some(destinations),
        ..myos_ui::Feeds::default()
    };
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    let mut nav = Nav::default();
    nav.select(Tab::Today);
    let mut test = support::window_with(&harness, nav, environment, (390., 844.), feeds);
    settle(&mut test);
    notice
        .send(myos_ui::PushNotice {
            title: "Tu profesional te envió algo".into(),
            body: Some("Ábrelo en Myos para verlo.".into()),
            destination: Some(PushDestination::Professionals),
        })
        .expect("sent");
    settle(&mut test);
    check(&mut test, "push-notice-dark-compact");
    assert!(shows(
        &test,
        "Tu profesional te envió algo · Ábrelo en Myos para verlo."
    ));
    press(&mut test, "See");
    settle(&mut test);
    assert!(shows(&test, "Professionals"), "A8 opened");

    // A tapped notification of a client alert opens the panel on the card.
    destination
        .send(PushDestination::AccountDeletion)
        .expect("sent");
    settle(&mut test);
    assert!(shows(&test, "Delete account and data"), "A10 opened");
    // A security notice (an identity linked, deletion asked) opens the
    // ways to sign in and devices.
    destination
        .send(PushDestination::AccountSecurity)
        .expect("sent");
    settle(&mut test);
    assert!(shows(&test, "WAYS TO SIGN IN"), "the account opened");
    assert_eq!(
        harness.core.settings().panel_mode().unwrap_or_default(),
        myos_app::settings::PanelMode::Personal
    );
    destination
        .send(PushDestination::Client(uuid::Uuid::from_u128(0x30)))
        .expect("sent");
    settle(&mut test);
    assert_eq!(
        harness.core.settings().panel_mode().unwrap_or_default(),
        myos_app::settings::PanelMode::Professional
    );
}
