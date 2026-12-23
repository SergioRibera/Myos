//! Strava end to end against a fake Strava on a loopback port: an account
//! links with a code (tokens sealed at rest), its first 90 days are read,
//! webhook events arrive once each and are read with a refreshed token, a
//! `429` holds reads back, forged deletes and deauthorizations change
//! nothing while real ones do, events at another path or of another
//! subscription are refused, unlinking and deleting the account revoke the
//! tokens, and the handshake answers only Strava's verify token.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Server, code, now_s};
use myos_api::strava::StravaLink;
use myos_api::{ErrorCode, Secret};
use myos_server::auth::DevTokens;
use myos_server::strava::StravaConfig;
use uuid::Uuid;

const ATHLETE: i64 = 4_242;
const VERIFY: &str = "verify-token-of-the-test";
const SECRET: &str = "webhook-path-secret-of-the-test";

/// What the fake Strava holds and saw.
#[derive(Default)]
struct Fake {
    /// Valid access tokens.
    access: Vec<String>,
    /// The valid refresh token.
    refresh: String,
    /// Codes not used yet.
    codes: Vec<String>,
    /// Activities of the athlete: id and start (Unix seconds).
    activities: Vec<(i64, i64)>,
    /// Revoked tokens.
    revoked: Vec<String>,
    /// Answer `429` to the next activity reads.
    limited: u32,
    /// Activity reads.
    reads: u32,
    /// Refreshes asked.
    refreshes: u32,
    /// Pages of the activity list asked.
    list_pages: u32,
    /// While the first page is answered, another instance takes the
    /// worker's lease (socket directory of the test cluster).
    steal_lease: Option<std::path::PathBuf>,
}

type Shared = Arc<Mutex<Fake>>;

fn activity_json(id: i64, start_s: i64) -> serde_json::Value {
    let start = jiff::Timestamp::from_second(start_s).unwrap();
    serde_json::json!({
        "id": id, "sport_type": "Run", "type": "Run",
        "start_date": start.to_string(), "utc_offset": -10800.0,
        "elapsed_time": 1800, "distance": 5000.0,
        "average_heartrate": 150.0, "max_heartrate": 172.0,
    })
}

fn tokens(fake: &mut Fake) -> serde_json::Value {
    let generation = fake.access.len() + 1;
    let access = format!("access-{generation}");
    fake.access.push(access.clone());
    fake.refresh = format!("refresh-{generation}");
    serde_json::json!({
        "token_type": "Bearer", "access_token": access, "refresh_token": fake.refresh,
        // Expired at once: every use refreshes first.
        "expires_at": now_s() - 1, "expires_in": 0,
        "athlete": { "id": ATHLETE },
    })
}

fn answer(fake: &mut Fake, method: &str, path: &str, auth: &str, body: &str) -> (u16, String) {
    let form = |name: &str| {
        body.split('&')
            .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
            .unwrap_or_default()
            .to_owned()
    };
    let bearer_ok = fake
        .access
        .iter()
        .any(|token| auth == format!("Bearer {token}"));
    match (method, path.split('?').next().unwrap_or_default()) {
        ("POST", "/oauth/token") if form("grant_type") == "authorization_code" => {
            let code = form("code");
            match fake.codes.iter().position(|known| *known == code) {
                Some(at) => {
                    fake.codes.remove(at);
                    (200, tokens(fake).to_string())
                }
                None => (400, "{}".into()),
            }
        }
        ("POST", "/oauth/token") => {
            fake.refreshes += 1;
            if form("refresh_token") == fake.refresh && !fake.refresh.is_empty() {
                (200, tokens(fake).to_string())
            } else {
                (400, "{}".into())
            }
        }
        ("POST", "/oauth/revoke") => {
            assert!(auth.starts_with("Basic "), "revoke uses HTTP Basic");
            let token = form("token");
            fake.revoked.push(token);
            fake.access.clear();
            fake.refresh.clear();
            (200, String::new())
        }
        ("GET", "/api/v3/athlete/activities") if bearer_ok => {
            let page: u32 = path
                .split("page=")
                .nth(1)
                .and_then(|rest| rest.split('&').next())
                .and_then(|page| page.parse().ok())
                .unwrap_or(1);
            fake.list_pages += 1;
            if let Some(socket) = fake.steal_lease.take() {
                let stolen = std::process::Command::new("psql")
                    .args([
                        "-h",
                        socket.to_str().unwrap(),
                        "-U",
                        "postgres",
                        "-d",
                        "myos",
                        "-c",
                    ])
                    .arg(
                        "UPDATE worker_lease SET holder = gen_random_uuid(), \
                         until = now() + interval '1 hour'",
                    )
                    .output()
                    .unwrap();
                assert!(stolen.status.success());
            }
            let list: Vec<_> = if page == 1 {
                fake.activities
                    .iter()
                    .map(|(id, start)| activity_json(*id, *start))
                    .collect()
            } else {
                Vec::new()
            };
            (200, serde_json::Value::Array(list).to_string())
        }
        ("GET", path) if path.starts_with("/api/v3/activities/") => {
            if fake.limited > 0 {
                fake.limited -= 1;
                return (429, "{}".into());
            }
            if !bearer_ok {
                return (401, "{}".into());
            }
            fake.reads += 1;
            let id: i64 = path.rsplit('/').next().unwrap().parse().unwrap();
            fake.activities
                .iter()
                .find(|(known, _)| *known == id)
                .map_or_else(
                    || (404, "{}".into()),
                    |(id, start)| (200, activity_json(*id, *start).to_string()),
                )
        }
        _ => (401, "{}".into()),
    }
}

/// A fake Strava on a free loopback port.
fn fake_strava() -> (String, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shared = Shared::default();
    let state = Arc::clone(&shared);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut parts = line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let path = parts.next().unwrap_or_default().to_owned();
            let (mut length, mut auth) = (0, String::new());
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    if name.eq_ignore_ascii_case("authorization") {
                        value.trim().clone_into(&mut auth);
                    }
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let (status, reply) = answer(
                &mut state.lock().unwrap(),
                &method,
                &path,
                &auth,
                &String::from_utf8_lossy(&body),
            );
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                 X-ReadRateLimit-Limit: 100,1000\r\nX-ReadRateLimit-Usage: 3,40\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                reply.len()
            );
            let _closed = stream
                .write_all(head.as_bytes())
                .and_then(|()| stream.write_all(reply.as_bytes()));
        }
    });
    (base, shared)
}

fn config(base: &str) -> StravaConfig {
    StravaConfig {
        client_id: "1234".into(),
        client_secret: "client-secret".into(),
        verify_token: VERIFY.into(),
        webhook_secret: SECRET.into(),
        subscription_id: Some(1),
        token_key: [9; 32],
        base: base.into(),
    }
}

/// Wait up to five seconds for `done`.
fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{what} did not happen");
}

fn post_event(base: &str, event: &serde_json::Value) -> u16 {
    post_to(base, SECRET, event)
}

fn post_to(base: &str, secret: &str, event: &serde_json::Value) -> u16 {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent()
        .post(format!("{base}/strava/webhook/{secret}"))
        .header("content-type", "application/json")
        .send(event.to_string())
        .unwrap()
        .status()
        .as_u16()
}

fn event(aspect: &str, object: &str, id: i64, time: i64) -> serde_json::Value {
    let updates = if object == "athlete" {
        serde_json::json!({ "authorized": "false" })
    } else {
        serde_json::json!({})
    };
    serde_json::json!({
        "object_type": object, "object_id": id, "aspect_type": aspect,
        "updates": updates, "owner_id": ATHLETE, "subscription_id": 1, "event_time": time,
    })
}

fn link(code: &str) -> StravaLink {
    StravaLink {
        code: Secret(code.into()),
        redirect_uri: "https://myos.example/strava/callback".into(),
        scope: "read,activity:read_all".into(),
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "one story from link to deletion")]
fn an_account_links_imports_and_unlinks_strava() {
    let (fake_base, fake) = fake_strava();
    let user = Uuid::now_v7();
    let Some((server, _strava)) =
        Server::start_strava(DevTokens::default().with("dev", user), config(&fake_base))
    else {
        return;
    };
    // Anyone may ask whether Strava can be linked here.
    assert!(server.client().strava_available().unwrap().available);
    let client = server.dev("dev");
    client.account().unwrap();
    let now = now_s();
    {
        let mut fake = fake.lock().unwrap();
        fake.codes.push("good-code".into());
        fake.activities = vec![(1, now - 3 * 86_400), (2, now - 86_400)];
    }
    let status = client.strava_status().unwrap();
    assert!(status.available && status.connection.is_none());
    assert_eq!(status.client_id.as_deref(), Some("1234"));

    // A bad code is refused; the good one links and the first days arrive.
    assert_eq!(
        code(client.link_strava(&link("bad-code"))),
        ErrorCode::InvalidToken
    );
    let linked = client.link_strava(&link("good-code")).unwrap();
    assert!(linked.connection.unwrap().can_read);
    eventually("the first read", || {
        client.strava_activities(0, 50).unwrap().activities.len() == 2
    });
    let page = client.strava_activities(0, 50).unwrap();
    assert_eq!(page.activities[0].sport, "Run");
    assert_eq!(page.activities[0].utc_offset_s, -10_800);
    assert_eq!(page.activities[0].average_bpm, Some(150));
    assert!(
        client
            .strava_status()
            .unwrap()
            .connection
            .unwrap()
            .backfilled
    );
    assert!(
        client
            .strava_activities(page.next, 50)
            .unwrap()
            .activities
            .is_empty(),
        "the cursor moves past what was read"
    );

    // Tokens are sealed at rest.
    let sealed: Vec<u8> = server.runtime.block_on(async {
        let link = server.db.strava_link(user).await.unwrap().unwrap();
        link.access
    });
    assert!(!sealed.windows(6).any(|window| window == b"access"));

    // A new activity by webhook, delivered twice, is read once.
    fake.lock().unwrap().activities.push((3, now - 600));
    let created = event("create", "activity", 3, now);
    assert_eq!(post_event(&server.base, &created), 200);
    assert_eq!(post_event(&server.base, &created), 200);
    eventually("the new activity", || {
        client
            .strava_activities(page.next, 50)
            .unwrap()
            .activities
            .iter()
            .any(|activity| activity.id == 3)
    });
    assert_eq!(fake.lock().unwrap().reads, 1, "one read for two deliveries");

    // Events are unsigned: a delete of an activity Strava still has is
    // forged or stale and changes nothing; events at another path or of
    // another subscription are refused.
    let reads = fake.lock().unwrap().reads;
    assert_eq!(
        post_event(&server.base, &event("delete", "activity", 1, now + 2)),
        200
    );
    eventually("the check with Strava", || {
        fake.lock().unwrap().reads > reads
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        client
            .strava_activities(0, 50)
            .unwrap()
            .activities
            .iter()
            .any(|activity| activity.id == 1 && !activity.deleted),
        "a forged delete keeps the activity"
    );
    assert_eq!(
        post_to(
            &server.base,
            "guessed",
            &event("delete", "activity", 2, now + 2)
        ),
        404
    );
    let mut other = event("delete", "activity", 2, now + 2);
    other["subscription_id"] = serde_json::json!(99);
    assert_eq!(post_event(&server.base, &other), 403);
    // Deleted on Strava: marked deleted, kept on devices.
    fake.lock().unwrap().activities.retain(|(id, _)| *id != 1);
    assert_eq!(
        post_event(&server.base, &event("delete", "activity", 1, now + 5)),
        200
    );
    eventually("the deletion", || {
        client
            .strava_activities(0, 50)
            .unwrap()
            .activities
            .iter()
            .any(|activity| activity.id == 1 && activity.deleted)
    });

    // A forged deauthorization keeps the link (its refresh still works).
    assert_eq!(
        post_event(&server.base, &event("update", "athlete", ATHLETE, now + 3)),
        200
    );
    let refreshes = fake.lock().unwrap().refreshes;
    eventually("the check", || fake.lock().unwrap().refreshes > refreshes);
    std::thread::sleep(Duration::from_millis(200));
    assert!(client.strava_status().unwrap().connection.is_some());

    // The handshake answers only Strava's verify token.
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut good = agent
        .get(format!(
            "{}/strava/webhook/{SECRET}?hub.mode=subscribe&hub.challenge=abc&hub.verify_token={VERIFY}",
            server.base
        ))
        .call()
        .unwrap();
    assert_eq!(good.status().as_u16(), 200);
    let echoed: serde_json::Value = good.body_mut().read_json().unwrap();
    assert_eq!(echoed["hub.challenge"], "abc");
    let bad = agent
        .get(format!(
            "{}/strava/webhook/{SECRET}?hub.mode=subscribe&hub.challenge=abc&hub.verify_token=nope",
            server.base
        ))
        .call()
        .unwrap();
    assert_eq!(bad.status().as_u16(), 403);
    let landing = agent
        .get(format!("{}/strava/callback?code=x&state=y", server.base))
        .call()
        .unwrap();
    assert_eq!(landing.status().as_u16(), 200);

    // Unlinking revokes the tokens and removes what was read.
    client.unlink_strava().unwrap();
    assert!(
        !fake.lock().unwrap().revoked.is_empty(),
        "revoked at Strava"
    );
    assert!(client.strava_status().unwrap().connection.is_none());
    assert_eq!(
        client.strava_activities(0, 50).unwrap().activities,
        Vec::new()
    );

    // Linked again, then the athlete revokes the app on Strava: the
    // deauthorization ends the link.
    fake.lock().unwrap().codes.push("second-code".into());
    client.link_strava(&link("second-code")).unwrap();
    {
        let mut fake = fake.lock().unwrap();
        fake.access.clear();
        fake.refresh.clear();
    }
    assert_eq!(
        post_event(&server.base, &event("update", "athlete", ATHLETE, now + 4)),
        200
    );
    eventually("the link ends", || {
        client.strava_status().unwrap().connection.is_none()
    });

    // Deleting the account revokes a link it still has.
    fake.lock().unwrap().codes.push("third-code".into());
    client.link_strava(&link("third-code")).unwrap();
    let revoked = fake.lock().unwrap().revoked.len();
    client.schedule_deletion().unwrap();
    eventually("revoked on deletion", || {
        fake.lock().unwrap().revoked.len() > revoked
    });
    assert!(
        server
            .runtime
            .block_on(server.db.strava_link(user))
            .unwrap()
            .is_none()
    );
}

#[test]
fn one_athlete_links_one_account() {
    let (fake_base, fake) = fake_strava();
    let (alice, bob) = (Uuid::now_v7(), Uuid::now_v7());
    let Some((server, _strava)) = Server::start_strava(
        DevTokens::default().with("alice", alice).with("bob", bob),
        config(&fake_base),
    ) else {
        return;
    };
    let (first, second) = (server.dev("alice"), server.dev("bob"));
    first.account().unwrap();
    second.account().unwrap();
    fake.lock().unwrap().codes = vec!["a".into(), "b".into()];
    first.link_strava(&link("a")).unwrap();
    assert_eq!(
        code(second.link_strava(&link("b"))),
        ErrorCode::IdentityInUse
    );
    assert!(
        !fake.lock().unwrap().revoked.is_empty(),
        "the refused link's tokens go back"
    );
}

#[test]
fn a_429_holds_reads_back_until_the_window_resets() {
    let (fake_base, fake) = fake_strava();
    let user = Uuid::now_v7();
    let Some((server, strava)) =
        Server::start_strava(DevTokens::default().with("dev", user), config(&fake_base))
    else {
        return;
    };
    let client = server.dev("dev");
    client.account().unwrap();
    let now = now_s();
    fake.lock().unwrap().codes.push("code".into());
    client.link_strava(&link("code")).unwrap();
    eventually("the first read", || {
        client
            .strava_status()
            .unwrap()
            .connection
            .unwrap()
            .backfilled
    });
    {
        let mut fake = fake.lock().unwrap();
        fake.activities.push((4, now - 300));
        fake.limited = 1;
    }
    assert_eq!(
        post_event(&server.base, &event("create", "activity", 4, now)),
        200
    );
    eventually("the limit is hit", || fake.lock().unwrap().limited == 0);
    assert!(
        strava.limits.held_until(now_s() * 1000).is_some(),
        "reads wait for the next window"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.lock().unwrap().reads, 0, "nothing read while held");
    assert_eq!(
        client.strava_activities(0, 50).unwrap().activities,
        Vec::new()
    );
}

#[test]
fn strava_is_not_available_without_its_client() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    assert!(!server.client().strava_available().unwrap().available);
}

#[test]
fn a_first_read_stops_when_another_instance_takes_the_worker() {
    let (fake_base, fake) = fake_strava();
    let user = Uuid::now_v7();
    let Some((server, _strava)) =
        Server::start_strava(DevTokens::default().with("dev", user), config(&fake_base))
    else {
        return;
    };
    let client = server.dev("dev");
    client.account().unwrap();
    let now = now_s();
    {
        let mut fake = fake.lock().unwrap();
        fake.codes.push("good-code".into());
        // A full first page: a second one would be asked.
        fake.activities = (1..=100).map(|id| (id, now - id * 600)).collect();
        fake.steal_lease = Some(server.cluster.socket_dir().to_path_buf());
    }
    client.link_strava(&link("good-code")).unwrap();
    eventually("the first page", || {
        client.strava_activities(0, 200).unwrap().activities.len() == 100
    });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        fake.lock().unwrap().list_pages,
        1,
        "no page read without the lease"
    );
    assert!(
        !client
            .strava_status()
            .unwrap()
            .connection
            .unwrap()
            .backfilled,
        "left for the instance that holds the worker"
    );
}
