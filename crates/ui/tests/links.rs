//! A link delivered while another link's screen is open: what the screen
//! shows and what accepting sends are always the same link. A small HTTP
//! server answers previews per token and records which token each
//! accept, redeem or join carries.

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_api::account::AccountInfo;
use myos_api::auth::{SignedIn, TokenPair};
use myos_api::common::{Bytes, CycleLevel, GrantCategory, Secret};
use myos_api::links::LinkPreview;
use myos_api::orgs::ProfessionalKind;
use myos_api::shares::{ShareMode, SharePreview};
use myos_app::Observable;
use myos_app::links::LinkKind;
use myos_app::state::Action;
use myos_core::profile::Theme;
use myos_ui::nav::Nav;
use support::{Seed, start_with_server};

/// Share tokens are 16 bytes, URL-safe base64 without padding.
const FIRST: &str = "AAAAAAAAAAAAAAAAAAAAAA";
const SECOND: &str = "BAAAAAAAAAAAAAAAAAAAAA";

/// `(path, token)` of every request that carried a token.
type Requests = Arc<Mutex<Vec<(String, String)>>>;

fn name_of(token: &str) -> &'static str {
    if token == FIRST { "Ana" } else { "Bruno" }
}

fn answer(path: &str, token: &str) -> (u16, String) {
    let body = match path {
        "/v1/auth/email/verify" => serde_json::to_string(&SignedIn {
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
        "/v1/shares/preview" => serde_json::to_string(&SharePreview {
            routine_name: format!("Rutina de {}", name_of(token)),
            mode: ShareMode::Copy,
            includes_loads: true,
            days: 3,
            exercises: 12,
        }),
        "/v1/links/preview" => serde_json::to_string(&LinkPreview {
            professional_id: uuid::Uuid::from_u128(if token == FIRST { 1 } else { 2 }),
            professional_name: name_of(token).into(),
            professional_kind: ProfessionalKind::Trainer,
            org_name: None,
            categories: if token == FIRST {
                vec![GrantCategory::Training]
            } else {
                vec![GrantCategory::Training, GrantCategory::Cycle]
            },
            cycle_level: (token != FIRST).then_some(CycleLevel::Full),
            expires_at_ms: i64::MAX,
            suggested_name: None,
        }),
        // Accepting is only recorded: the answer does not matter here.
        _ => return (500, String::new()),
    };
    (200, body.expect("answers serialize"))
}

/// Serve on a free loopback port; one request per connection.
fn serve() -> (String, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let requests = Requests::default();
    let seen = Arc::clone(&requests);
    std::thread::Builder::new()
        .name("myos-test-server".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                reader.read_line(&mut line).expect("request line");
                let path = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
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
                let token = serde_json::from_slice::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|value| value.get("token")?.as_str().map(str::to_owned))
                    .unwrap_or_default();
                if !token.is_empty() {
                    seen.lock()
                        .expect("lock")
                        .push((path.clone(), token.clone()));
                }
                let (status, reply) = answer(&path, &token);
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
    (base, requests)
}

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

fn press(test: &mut TestingRunner, label: &str) {
    let at = test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

/// The token the last request to `path` carried.
fn sent(requests: &Requests, path: &str) -> Option<String> {
    requests
        .lock()
        .expect("lock")
        .iter()
        .rev()
        .find(|(seen, _)| seen == path)
        .map(|(_, token)| token.clone())
}

/// A signed-in app against the test server, a window open on link
/// `FIRST` of `kind`, and the feed to deliver more links through.
fn open(
    kind: LinkKind,
) -> (
    support::Harness,
    TestingRunner,
    flume::Sender<(LinkKind, String)>,
    Requests,
) {
    let (base, requests) = serve();
    let harness = start_with_server("links", Seed::Trained, Theme::Dark, &base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    let (links, feed) = flume::unbounded();
    let mut nav = Nav::default();
    nav.open_link(kind, FIRST.into());
    let mut test = support::window_with(
        &harness,
        nav,
        support::phone(1.),
        (390., 844.),
        myos_ui::Feeds {
            links: Some(feed),
            ..myos_ui::Feeds::default()
        },
    );
    settle(&mut test);
    (harness, test, links, requests)
}

#[test]
fn a_second_shared_routine_shows_and_saves_the_second() {
    let (_harness, mut test, links, requests) = open(LinkKind::RoutineShare);
    assert!(shows(&test, "Rutina de Ana"));
    links
        .send((LinkKind::RoutineShare, SECOND.into()))
        .expect("feed");
    settle(&mut test);
    assert!(shows(&test, "Rutina de Bruno"), "the second link's preview");
    assert!(!shows(&test, "Rutina de Ana"), "nothing of the first");
    press(&mut test, "Save a copy");
    assert_eq!(
        sent(&requests, "/v1/shares/redeem").as_deref(),
        Some(SECOND),
        "saving uses the link on screen"
    );
}

#[test]
fn a_second_invitation_shows_and_accepts_the_second() {
    let (_harness, mut test, links, requests) = open(LinkKind::ClientInvitation);
    assert!(shows(&test, "Ana, trainer"));
    links
        .send((LinkKind::ClientInvitation, SECOND.into()))
        .expect("feed");
    settle(&mut test);
    assert!(shows(&test, "Bruno, trainer"), "the second invitation");
    assert!(!shows(&test, "Ana, trainer"), "nothing of the first");
    press(&mut test, "Share and accept");
    assert_eq!(
        sent(&requests, "/v1/links/accept").as_deref(),
        Some(SECOND),
        "accepting sends the invitation on screen"
    );
}

#[test]
fn a_second_organization_invitation_joins_the_second() {
    let (_harness, mut test, links, requests) = open(LinkKind::MemberInvitation);
    links
        .send((LinkKind::MemberInvitation, SECOND.into()))
        .expect("feed");
    settle(&mut test);
    press(&mut test, "Join");
    assert_eq!(
        sent(&requests, "/v1/orgs/invites/accept").as_deref(),
        Some(SECOND)
    );
}
