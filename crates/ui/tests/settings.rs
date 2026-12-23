//! Settings end to end: units changed in A2 re-render the loads on Yo; a
//! grant revoked and a link ended in A8 / A11 against a small HTTP server
//! that records each call; an account deletion scheduled and cancelled
//! (A10); an encrypted export saved where the user chose (A9) that opens
//! with its passphrase; a reminder added from A3; the remote states of the
//! account screens (loading, offline with the last answer, failed).

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya::prelude::{Key, NamedKey};
use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_api::account::{AccountExport, AccountInfo, DeletionScheduled};
use myos_api::auth::{
    IdentityInfo, IdentityKind, Platform as Os, SessionInfo, SignedIn, TokenPair,
};
use myos_api::common::{Bytes, GrantCategory, Secret};
use myos_api::links::{AuditAction, AuditEntry, GrantInfo, LinkInfo};
use myos_app::{Action, Observable};
use myos_core::profile::Theme;
use myos_ui::nav::{Nav, Section};
use myos_ui::platform::{Recorded, SaveOutcome};
use support::{Harness, Seed, start, start_threaded, start_with_server};

const LINK: u128 = 0x10;
const TRAINING: u128 = 0x11;
const BODY: u128 = 0x12;
const PRO: u128 = 0x20;

/// What the server was asked, and how it answers.
#[derive(Default)]
struct Server {
    calls: Vec<(String, String)>,
    revoked: Vec<uuid::Uuid>,
    ended: bool,
    /// Answers to requests for more data, by request.
    answers: Vec<(uuid::Uuid, myos_api::links::AnswerRequest)>,
    mode: Mode,
    /// Answers wait this long.
    delay: Duration,
    /// The account a mailed code signs in to (8 when unset).
    user: Option<u128>,
    /// Asking for deletion needs the owner to confirm first.
    needs_reauth: bool,
    /// Mailed codes are locked after too many tries.
    codes_locked: bool,
    /// The account's ways to sign in (Google and an address when unset).
    identities: Option<Vec<IdentityKind>>,
}

/// How the server answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    /// As asked.
    #[default]
    Normal,
    /// Every call fails with 500 (a server in trouble).
    Failing,
    /// Connections close without an answer (no network on the way).
    Offline,
}

type Shared = Arc<Mutex<Server>>;

const fn grant(id: u128, category: GrantCategory) -> GrantInfo {
    GrantInfo {
        id: uuid::Uuid::from_u128(id),
        category,
        cycle_level: None,
        data_from_day: None,
        expires_at_ms: None,
        granted_at_ms: 1_790_000_000_000,
        revoked_at_ms: None,
    }
}

fn answer(state: &mut Server, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    if state.mode == Mode::Failing && path != "/v1/auth/email/verify" {
        return (500, String::new());
    }
    let json = |value: serde_json::Result<String>| (200, value.expect("answers serialize"));
    match (method, path) {
        ("POST", "/v1/auth/email/verify") if state.codes_locked => {
            (429, r#"{"error":"rate_limited"}"#.to_owned())
        }
        ("POST", "/v1/auth/email/verify") => json(serde_json::to_string(&SignedIn {
            tokens: TokenPair {
                access_token: Secret("access".into()),
                access_expires_in_s: 3_600,
                refresh_token: Secret("refresh".into()),
                refresh_expires_in_s: 86_400,
                session_id: uuid::Uuid::from_u128(7),
            },
            account: AccountInfo {
                user_id: uuid::Uuid::from_u128(state.user.unwrap_or(8)),
                account_key: Bytes(vec![3; 32]),
                id_epoch: 1,
                created_at_ms: 0,
                deletion_due_at_ms: None,
            },
            created: false,
        })),
        ("GET", "/v1/links") => {
            let grants = [
                grant(TRAINING, GrantCategory::Training),
                grant(BODY, GrantCategory::Body),
            ]
            .into_iter()
            .filter(|grant| !state.revoked.contains(&grant.id))
            .collect();
            let links = if state.ended {
                Vec::new()
            } else {
                vec![LinkInfo {
                    archived: false,
                    client_name: None,
                    requests: [
                        (0x40, GrantCategory::Diet, None),
                        (0x41, GrantCategory::Cycle, Some(myos_api::CycleLevel::Full)),
                    ]
                    .into_iter()
                    .map(
                        |(id, category, cycle_level)| myos_api::links::AccessRequest {
                            id: uuid::Uuid::from_u128(id),
                            link_id: uuid::Uuid::from_u128(LINK),
                            category,
                            cycle_level,
                            created_at_ms: 1_794_900_000_000,
                            answer: None,
                        },
                    )
                    .filter(|request| {
                        !state
                            .answers
                            .iter()
                            .any(|(answered, _)| *answered == request.id)
                    })
                    .collect(),
                    id: uuid::Uuid::from_u128(LINK),
                    client_id: uuid::Uuid::from_u128(8),
                    professional_id: uuid::Uuid::from_u128(PRO),
                    professional_name: Some("Ana López".into()),
                    org_id: None,
                    org_name: None,
                    created_at_ms: 1_790_000_000_000,
                    ended_at_ms: None,
                    grants,
                }]
            };
            json(serde_json::to_string(&links))
        }
        ("GET", "/v1/audit") => json(serde_json::to_string(&[AuditEntry {
            actor_id: uuid::Uuid::from_u128(PRO),
            client_id: uuid::Uuid::from_u128(8),
            categories: vec![GrantCategory::Training],
            action: AuditAction::Rows,
            rows: 42,
            at_ms: 1_794_990_000_000,
        }])),
        ("GET", "/v1/deliveries" | "/v1/orgs") => (200, "[]".into()),
        ("GET", "/v1/auth/identities") => {
            let kinds = state
                .identities
                .clone()
                .unwrap_or_else(|| vec![IdentityKind::Google, IdentityKind::Email]);
            let list: Vec<IdentityInfo> = kinds
                .into_iter()
                .zip(0x30_u128..)
                .map(|(kind, id)| IdentityInfo {
                    id: uuid::Uuid::from_u128(id),
                    kind,
                    created_at_ms: 1_790_000_000_000,
                    last_used_at_ms: 1_794_990_000_000,
                })
                .collect();
            json(serde_json::to_string(&list))
        }
        ("GET", "/v1/auth/sessions") => json(serde_json::to_string(&[
            SessionInfo {
                id: uuid::Uuid::from_u128(7),
                device_id: uuid::Uuid::from_u128(1),
                device_name: Some("Test".into()),
                platform: Os::Linux,
                created_at_ms: 1_790_000_000_000,
                last_seen_at_ms: 1_794_996_000_000,
                current: true,
            },
            SessionInfo {
                id: uuid::Uuid::from_u128(9),
                device_id: uuid::Uuid::from_u128(2),
                device_name: Some("Pixel".into()),
                platform: Os::Android,
                created_at_ms: 1_790_000_000_000,
                last_seen_at_ms: 1_794_900_000_000,
                current: false,
            },
        ])),
        ("POST", "/v1/account/deletion") if state.needs_reauth => {
            (403, r#"{"error":"reauth_required"}"#.to_owned())
        }
        ("POST", "/v1/account/deletion") => json(serde_json::to_string(&DeletionScheduled {
            due_at_ms: 1_797_588_000_000,
        })),
        ("POST", "/v1/auth/email/start") => (
            202,
            r#"{"attempt":"attempt-1","expires_in_s":600}"#.to_owned(),
        ),
        ("POST", "/v1/auth/reauth/email") => {
            state.needs_reauth = false;
            (200, r#"{"valid_for_s":600}"#.to_owned())
        }
        ("POST", "/v1/auth/sign-out" | "/v1/auth/sign-out-all")
        | ("DELETE", "/v1/account/deletion") => (204, String::new()),
        ("GET", "/v1/account/export") => json(serde_json::to_string(&AccountExport {
            user_id: uuid::Uuid::from_u128(8),
            created_at_ms: 1_790_000_000_000,
            deletion_due_at_ms: None,
            identities: Vec::new(),
            sessions: Vec::new(),
            professional: None,
            memberships: Vec::new(),
            links: Vec::new(),
            consent_events: Vec::new(),
            access_audit: Vec::new(),
            deliveries: Vec::new(),
            synced_rows: 1_204,
            push_targets: Vec::new(),
        })),
        ("DELETE", path) if path.starts_with("/v1/grants/") => {
            if let Ok(id) = path.trim_start_matches("/v1/grants/").parse() {
                state.revoked.push(id);
            }
            (204, String::new())
        }
        ("POST", path) if path.starts_with("/v1/requests/") => {
            if let (Ok(id), Ok(answer)) = (
                path.trim_start_matches("/v1/requests/").parse(),
                serde_json::from_slice(body),
            ) {
                state.answers.push((id, answer));
            }
            (204, String::new())
        }
        ("DELETE", path) if path.starts_with("/v1/links/") => {
            state.ended = true;
            (204, String::new())
        }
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
                let (status, reply, delay) = {
                    let mut state = state.lock().expect("lock");
                    state.calls.push((method.clone(), path.clone()));
                    if state.mode == Mode::Offline && path != "/v1/auth/email/verify" {
                        continue;
                    }
                    let (status, reply) = answer(&mut state, &method, &path, &body);
                    (status, reply, state.delay)
                };
                std::thread::sleep(delay);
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

fn expect(test: &TestingRunner, label: &str, why: &str) {
    assert!(
        shows(test, label),
        "{why}: {label:?} is not on screen: {:?}",
        texts(test)
    );
}

fn press(test: &mut TestingRunner, label: &str) {
    let at = test.query(&find::text(label)).all().last().map_or_else(
        || panic!("{label:?} is on screen: {:?}", texts(test)),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

/// Focus the text field under `label` and type `text`.
fn type_into(test: &mut TestingRunner, label: &str, typed: &str) {
    let at = test.query(&find::text(label)).all().last().map_or_else(
        || panic!("{label:?} is on screen: {:?}", texts(test)),
        freya_testing::TestingNode::center,
    );
    test.click_at((at.x, at.y + 34.));
    settle(test);
    test.write_text(typed);
    settle(test);
}

/// Write the window as `<name>.png` when `MYOS_UI_SNAPSHOT` is set.
fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

fn settings(section: Option<Section>) -> Nav {
    let mut nav = Nav::default();
    nav.open_settings(section);
    nav
}

/// A tall phone, sheets and dialogs at rest.
fn phone(harness: &Harness, nav: Nav) -> TestingRunner {
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    support::window(harness, nav, environment, (390., 1600.))
}

/// A signed-in app against the test server.
fn signed_in(name: &str) -> (Harness, Shared) {
    let (base, server) = serve();
    let harness = start_with_server(name, Seed::Trained, Theme::Dark, &base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    (harness, server)
}

fn called(server: &Shared, method: &str, path: &str) -> bool {
    server
        .lock()
        .expect("lock")
        .calls
        .iter()
        .any(|(seen_method, seen_path)| seen_method == method && seen_path == path)
}

#[test]
fn vibration_is_offered_only_where_the_device_vibrates() {
    let harness = start("settings-vibration", Seed::Trained, Theme::Dark);
    let test = phone(&harness, settings(Some(Section::Appearance)));
    expect(&test, "Vibration", "a phone offers vibration");
    drop(test);
    harness.recorder.without_vibration();
    let test = support::window(
        &harness,
        settings(Some(Section::Appearance)),
        support::desktop(),
        (1280., 1200.),
    );
    assert!(
        !shows(&test, "Vibration"),
        "a device that does not vibrate does not offer it: {:?}",
        texts(&test)
    );
}

#[test]
fn units_changed_in_settings_re_render_the_loads() {
    let harness = start("settings-units", Seed::Trained, Theme::Dark);
    let mut test = phone(&harness, settings(Some(Section::Units)));
    expect(&test, "Weight", "A2");
    press(&mut test, "lb");
    assert_eq!(
        harness.core.settings().units().expect("units").mass,
        myos_core::profile::MassUnit::Pound
    );
    press(&mut test, "in");
    press(&mut test, "yd");
    let units = harness.core.settings().units().expect("units");
    assert_eq!(
        (units.length, units.swim),
        (
            myos_core::profile::LengthUnit::Inch,
            myos_core::profile::SwimUnit::Yard
        )
    );
    // Yo's weight follows at once: 78.4 kg is 172.8 lb.
    let mut me = phone(&harness, Nav::default());
    press(&mut me, "Me");
    expect(&me, "172.8", "the weight in pounds");
    expect(&me, "lb", "its unit");
}

#[test]
fn a_grant_is_revoked_and_the_link_ended() {
    let (harness, server) = signed_in("settings-links");
    let mut me = phone(&harness, Nav::default());
    press(&mut me, "Me");
    expect(&me, "Ana López", "Yo lists who sees what");
    expect(&me, "Training · Body", "and what they see");
    let mut test = phone(&harness, settings(Some(Section::Professionals)));
    expect(&test, "Ana López", "the professional");
    expect(&test, "WHO READ WHAT", "the audit");
    expect(&test, "Since Sep 21", "since when");
    snap(&mut test, "settings-professionals-signed-in");
    press(&mut test, "Body");
    assert!(
        called(
            &server,
            "DELETE",
            &format!("/v1/grants/{}", uuid::Uuid::from_u128(BODY))
        ),
        "the body grant is revoked"
    );
    press(&mut test, "Revoke all");
    expect(&test, "Revoke Ana López?", "A11 asks first");
    snap(&mut test, "settings-professionals-revoke");
    press(&mut test, "Revoke access");
    assert!(called(
        &server,
        "DELETE",
        &format!("/v1/links/{}", uuid::Uuid::from_u128(LINK))
    ));
    expect(&test, "You don't share data with anyone", "no link left");
}

#[test]
fn deletion_is_scheduled_with_the_typed_word_and_cancelled() {
    let (harness, server) = signed_in("settings-delete");
    let mut test = phone(&harness, settings(Some(Section::DeleteAccount)));
    expect(&test, "Everything is deleted, for good", "A10");
    snap(&mut test, "settings-delete-signed-in");
    press(&mut test, "Delete account and data");
    assert!(
        !called(&server, "POST", "/v1/account/deletion"),
        "nothing happens before the word is typed"
    );
    type_into(&mut test, "Type DELETE to confirm", "delete");
    press(&mut test, "Delete account and data");
    assert!(called(&server, "POST", "/v1/account/deletion"));
    expect(&test, "Deletion scheduled", "the scheduled date shows");
    snap(&mut test, "settings-delete-scheduled");
    press(&mut test, "Keep my account");
    assert!(called(&server, "DELETE", "/v1/account/deletion"));
    expect(
        &test,
        "Everything is deleted, for good",
        "back to the warning",
    );
}

#[test]
fn an_encrypted_export_is_saved_and_opens_with_its_passphrase() {
    let harness = start("settings-export", Seed::Trained, Theme::Dark);
    let mut test = phone(&harness, settings(Some(Section::Export)));
    press(&mut test, "Encrypted copy");
    type_into(&mut test, "Passphrase", "short");
    press(&mut test, "Prepare file");
    expect(&test, "Use 8 characters or more.", "too short");
    type_into(&mut test, "Passphrase", " horse battery");
    type_into(&mut test, "Repeat the passphrase", "another one");
    press(&mut test, "Prepare file");
    expect(&test, "The two passphrases are different.", "mismatch");
    // Clear the repeat field by typing over nothing: a fresh window.
    let mut test = phone(&harness, settings(Some(Section::Export)));
    press(&mut test, "Encrypted copy");
    type_into(&mut test, "Passphrase", "correct horse");
    type_into(&mut test, "Repeat the passphrase", "correct horse");
    press(&mut test, "Prepare file");
    settle(&mut test);
    expect(&test, "The file was saved where you chose.", "saved");
    snap(&mut test, "settings-export-saved");
    let name = format!("myos-{}.myos", support::today());
    assert!(harness.recorder.calls().contains(&Recorded::Saved(
        name.clone(),
        "application/octet-stream".into()
    )));
    let saved = harness.recorder.saved_path(&name);
    let key = myos_store::DatabaseKey::generate().expect("key");
    let dest = harness.dir.join("restored.db");
    let restored =
        myos_store::Store::import(&saved, "correct horse", &dest, &key).expect("it opens");
    assert!(
        !restored
            .sessions_in(myos_core::volume::DaySpan::iso_week(support::today()))
            .expect("sessions")
            .sessions
            .is_empty(),
        "the week's sessions are in the export"
    );
    assert!(
        myos_store::Store::import(&saved, "wrong horse!", &harness.dir.join("x.db"), &key).is_err(),
        "another passphrase does not open it"
    );
    // A cancelled dialog says nothing was saved.
    harness.recorder.queue_save(SaveOutcome::Cancelled);
    let mut test = phone(&harness, settings(Some(Section::Export)));
    press(&mut test, "Encrypted copy");
    type_into(&mut test, "Passphrase", "correct horse");
    type_into(&mut test, "Repeat the passphrase", "correct horse");
    press(&mut test, "Prepare file");
    settle(&mut test);
    expect(&test, "Nothing was saved.", "cancelled");
    let last = harness.core.account().last_export().expect("read");
    assert_eq!(
        last.map(|last| last.kind),
        Some(myos_app::data_export::ExportKind::Encrypted),
        "a cancelled dialog keeps the export saved before"
    );
}

#[test]
fn a_reminder_is_added_from_notifications() {
    let harness = start("settings-reminder", Seed::Trained, Theme::Dark);
    let mut test = phone(&harness, settings(Some(Section::Notifications)));
    press(&mut test, "Allow notifications");
    expect(&test, "Notifications are on.", "granted");
    press(&mut test, "Add a reminder");
    expect(&test, "REMIND ME OF", "the sheet");
    press(&mut test, "Weigh-in");
    press(&mut test, "Every day");
    press(&mut test, "Save");
    let view = harness.core.reminders().view();
    let reminders = view.data().expect("reminders").reminders.clone();
    assert_eq!(reminders.len(), 1);
    assert_eq!(
        reminders[0].1.kind,
        myos_core::reminder::ReminderKind::WeighIn
    );
    expect(&test, "Weigh-in", "listed");
}

#[test]
fn account_screens_show_every_remote_state() {
    let (harness, server) = signed_in("settings-account");
    let mut test = phone(&harness, settings(Some(Section::Account)));
    expect(&test, "Google", "a way to sign in");
    expect(&test, "Pixel", "another device");
    snap(&mut test, "settings-account-signed-in");
    press(&mut test, "Sign out");
    assert!(called(
        &server,
        "DELETE",
        &format!("/v1/auth/sessions/{}", uuid::Uuid::from_u128(9))
    ));
    // The server in trouble: the last answer stays with a failure.
    server.lock().expect("lock").mode = Mode::Failing;
    let mut failed = phone(&harness, settings(Some(Section::Account)));
    expect(&failed, "Something went wrong", "failed");
    snap(&mut failed, "settings-account-failed");
    let mut export = phone(&harness, settings(Some(Section::Export)));
    press(&mut export, "See what the server keeps");
    expect(&export, "Something went wrong", "failed");
    server.lock().expect("lock").mode = Mode::Normal;
    let mut export = phone(&harness, settings(Some(Section::Export)));
    press(&mut export, "See what the server keeps");
    expect(&export, "1,204", "synced records");
    snap(&mut export, "settings-export-server");
}

#[test]
fn professionals_load_then_go_offline_with_what_they_showed() {
    let (harness, server) = signed_in("settings-offline");
    let mut test = phone(&harness, settings(Some(Section::Professionals)));
    expect(&test, "Ana López", "loaded");
    server.lock().expect("lock").mode = Mode::Offline;
    // A change that cannot reach the server reads again: offline, the
    // links shown stay with the time they are from.
    press(&mut test, "Body");
    settle(&mut test);
    expect(&test, "Ana López", "the last answer stays");
    expect(
        &test,
        "You're offline. Showing what we had before.",
        "offline with the last answer",
    );
    snap(&mut test, "settings-professionals-offline");
    let mut fresh = phone(&harness, settings(Some(Section::Professionals)));
    expect(
        &fresh,
        "You're offline. This shows up once you're back online.",
        "offline with nothing yet",
    );
    snap(&mut fresh, "settings-professionals-offline-empty");
}

#[test]
fn professionals_show_loading_while_the_server_answers() {
    let (base, server) = serve();
    let harness = start_threaded("settings-loading", Seed::Trained, Theme::Dark, &base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    for _ in 0..200 {
        if action.get() == Action::Done {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(action.get(), Action::Done, "signed in");
    server.lock().expect("lock").delay = Duration::from_millis(800);
    let mut test = phone(&harness, settings(Some(Section::Professionals)));
    assert!(!shows(&test, "Ana López"), "nothing yet while loading");
    snap(&mut test, "settings-professionals-loading");
    for _ in 0..100 {
        settle(&mut test);
        if shows(&test, "Ana López") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    expect(&test, "Ana López", "loaded after the wait");
}

#[test]
fn a_csv_export_holds_the_categories_and_period_chosen() {
    use std::io::Read as _;
    let harness = start("settings-export-csv", Seed::Trained, Theme::Dark);
    let mut test = phone(&harness, settings(Some(Section::Export)));
    expect(&test, "CSV (spreadsheet)", "CSV is the default format");
    // Nothing chosen is refused in place.
    for name in [
        "Workouts, sets, routines and plans",
        "Body and measurements",
        "Eating",
        "Daily check-ins",
    ] {
        press(&mut test, name);
    }
    press(&mut test, "Prepare file");
    expect(
        &test,
        "Choose at least one thing to include.",
        "none chosen",
    );
    press(&mut test, "Workouts, sets, routines and plans");
    press(&mut test, "Last month");
    press(&mut test, "Prepare file");
    settle(&mut test);
    expect(&test, "The file was saved where you chose.", "saved");
    snap(&mut test, "settings-export-csv-saved");
    let name = format!("myos-{}.zip", support::today());
    let size = std::fs::metadata(harness.recorder.saved_path(&name))
        .expect("saved")
        .len();
    let last = harness
        .core
        .account()
        .last_export()
        .expect("read")
        .expect("kept after the save");
    assert_eq!(
        (last.kind, last.bytes),
        (myos_app::data_export::ExportKind::Csv, size)
    );
    let test = phone(&harness, settings(Some(Section::Export)));
    assert!(
        test.query(&freya_testing::find::text_includes("Last export:"))
            .count()
            > 0,
        "A9 shows the last export"
    );
    assert!(
        harness
            .recorder
            .calls()
            .contains(&Recorded::Saved(name.clone(), "application/zip".into()))
    );
    let saved = harness.recorder.saved_path(&name);
    let mut archive =
        zip::ZipArchive::new(std::fs::File::open(&saved).expect("saved")).expect("a zip archive");
    let mut sessions = String::new();
    archive
        .by_name("training/workout_session.csv")
        .expect("the sessions")
        .read_to_string(&mut sessions)
        .expect("text");
    let header = sessions.lines().next().expect("a header");
    assert!(header.starts_with("id,") && header.contains("day"));
    let recent = harness
        .core
        .training()
        .history(
            myos_core::volume::DaySpan::new(
                support::today()
                    .checked_sub(jiff::Span::new().months(1))
                    .expect("day"),
                support::today(),
            )
            .expect("span"),
        )
        .data()
        .map_or(0, Vec::len);
    assert!(recent > 0, "the seed has sessions this month");
    assert_eq!(
        sessions.lines().count(),
        recent + 1,
        "this month's sessions only: {sessions}"
    );
    assert!(
        archive.by_name("body/body_measurement.csv").is_err(),
        "body left out"
    );
}

#[test]
fn weekly_notices_and_gym_mode_are_switched_in_a3() {
    use myos_core::reminder::NotificationKind;
    let harness = start("settings-notices", Seed::Trained, Theme::Dark);
    let mut test = phone(&harness, settings(Some(Section::Notifications)));
    let preferences = || {
        harness
            .core
            .settings()
            .view()
            .data()
            .map(|view| view.preferences.clone())
            .expect("preferences")
    };
    assert!(
        preferences()
            .notifications
            .contains(NotificationKind::WeeklySummary)
    );
    assert!(!preferences().gym_mode);
    expect(&test, "Monday at 8:00\u{202f}AM", "the suggestions' time");
    press(&mut test, "Weekly summary");
    assert!(
        !preferences()
            .notifications
            .contains(NotificationKind::WeeklySummary),
        "the summary is off"
    );
    assert!(
        preferences()
            .notifications
            .contains(NotificationKind::Suggestions)
    );
    press(&mut test, "Gym mode");
    assert!(preferences().gym_mode, "gym mode is on");
    expect(
        &test,
        "During a session only the rest timer sounds.",
        "what it does",
    );
    snap(&mut test, "settings-notifications-notices");
}

/// The pitch of the sidebar's destinations ("Today" to "Map").
fn sidebar_pitch(test: &TestingRunner) -> f32 {
    let top = |label: &str| {
        test.query(&find::text(label)).all().first().map_or_else(
            || panic!("{label:?} is on screen"),
            |node| node.layout().area.min_y(),
        )
    };
    top("Map") - top("Today")
}

#[test]
fn the_panel_density_is_chosen_on_desktop_and_applies_at_once() {
    use myos_app::settings::PanelDensity;
    let harness = start("settings-density", Seed::Trained, Theme::Dark);
    let mut environment = support::desktop();
    environment.reduced_motion = true;
    let mut test = support::window(
        &harness,
        settings(Some(Section::Appearance)),
        environment,
        (1440., 900.),
    );
    settle(&mut test);
    expect(&test, "Comfortable", "the density in force");
    let before = sidebar_pitch(&test);
    press(&mut test, "Panel density");
    press(&mut test, "Compact");
    assert_eq!(
        harness.core.settings().panel_density().expect("density"),
        PanelDensity::Compact
    );
    test.press_key(freya::prelude::Key::Named(freya::prelude::NamedKey::Escape));
    settle(&mut test);
    let after = sidebar_pitch(&test);
    assert!(after < before, "tighter sidebar: {before} then {after}");
    expect(&test, "Compact", "the row names the new density");

    // Phones do not offer it.
    let phone = support::window(
        &harness,
        settings(Some(Section::Appearance)),
        support::phone(1.),
        (390., 844.),
    );
    assert!(!shows(&phone, "Panel density"));
}

#[test]
fn a_request_for_more_data_is_declined_from_a8() {
    let (harness, server) = signed_in("settings-request");
    let mut test = phone(&harness, settings(Some(Section::Professionals)));
    expect(
        &test,
        "Asks to also see diet.",
        "the request shows on the professional's card",
    );
    snap(&mut test, "settings-professionals-request");
    // Diet's buttons come before the cycle's.
    let first = test
        .query(&find::text("Not now"))
        .all()
        .first()
        .map(freya_testing::TestingNode::center)
        .expect("diet's answer");
    test.click_at(first);
    settle(&mut test);
    assert!(called(
        &server,
        "POST",
        &format!("/v1/requests/{}", uuid::Uuid::from_u128(0x40))
    ));
    settle(&mut test);
    assert!(!shows(&test, "Asks to also see diet."), "answered once");
}

#[test]
fn a_cycle_request_says_what_each_level_shows_and_shares_the_least_by_default() {
    let (harness, server) = signed_in("settings-request-cycle");
    let mut test = phone(&harness, settings(Some(Section::Professionals)));
    expect(
        &test,
        "Asks to also see your cycle. Choose how much:",
        "the cycle request is its own",
    );
    expect(
        &test,
        "Only the day's state (usual, period, period expected) and how it weighs on training. No dates, symptoms or forecast.",
        "what the day's state shows",
    );
    expect(
        &test,
        "Your periods' dates, day logs with symptoms, and the forecast with the estimated fertile window.",
        "what everything shows, offered because it was asked for",
    );
    snap(&mut test, "settings-professionals-request-cycle");
    // The cycle's buttons are the last ones on the card.
    press(&mut test, "Share it");
    let answers = server.lock().expect("lock").answers.clone();
    assert_eq!(
        answers,
        [(
            uuid::Uuid::from_u128(0x41),
            myos_api::links::AnswerRequest {
                accepted: true,
                cycle_level: Some(myos_api::CycleLevel::Limited),
            }
        )],
        "the least detailed level unless the client picks more"
    );
}

#[test]
fn erasing_on_sign_out_asks_again_while_changes_are_not_on_the_server() {
    // The test server takes no sync pushes: the last round leaves the
    // seeded data unsent.
    let (harness, _server) = signed_in("settings-sign-out-erase");
    assert!(harness.core.local_changes().expect("count").pending > 0);
    let mut test = phone(&harness, settings(Some(Section::Account)));
    press(&mut test, "Sign out on this device");
    press(&mut test, "Also delete this device's data");
    press(&mut test, "Sign out");
    expect(
        &test,
        "Delete changes that aren't synced?",
        "the loss is confirmed again",
    );
    snap(&mut test, "settings-sign-out-unsynced");
    assert!(
        matches!(
            harness.core.auth_state().get(),
            myos_app::AuthState::SignedIn(_)
        ),
        "still signed in"
    );
    assert!(harness.core.local_changes().expect("count").pending > 0);
    press(&mut test, "Cancel");
    assert!(
        !shows(&test, "Delete changes that aren't synced?"),
        "{:?}",
        texts(&test)
    );
    assert!(
        harness.core.body().weight().data().is_some(),
        "nothing erased"
    );
}

#[test]
fn another_accounts_data_is_kept_exported_or_erased_after_a_confirmation() {
    let (harness, server) = signed_in("settings-mismatch");
    let action = Observable::new(Action::Idle);
    harness
        .core
        .sign_out(false, myos_app::LocalData::Keep, &action);
    server.lock().expect("lock").user = Some(9);
    harness
        .core
        .verify_email_code("bea@example.com".into(), "K7QM-2XPA".into(), &action);
    assert!(matches!(
        harness.core.auth_state().get(),
        myos_app::AuthState::AccountMismatch { .. }
    ));
    let mut nav = Nav::default();
    nav.open(myos_ui::nav::Sheet::SignIn);
    let mut test = phone(&harness, nav);
    expect(&test, "Sign out and keep the data", "keeping is offered");
    expect(&test, "Export a copy first", "exporting is offered");
    snap(&mut test, "sign-in-mismatch");
    // The copy is made in place (settings are out of reach while signing
    // in during onboarding).
    press(&mut test, "Export a copy first");
    expect(&test, "Passphrase", "the encrypted copy opens here");
    assert!(
        matches!(
            harness.core.auth_state().get(),
            myos_app::AuthState::AccountMismatch { .. }
        ),
        "still on the choice"
    );
    press(&mut test, "Export a copy first");
    press(&mut test, "Erase and continue");
    expect(
        &test,
        "Erase the other account's data?",
        "erasing asks first",
    );
    assert!(
        harness.core.body().weight().data().is_some(),
        "not erased yet"
    );
    press(&mut test, "Cancel");
    press(&mut test, "Sign out and keep the data");
    assert_eq!(
        harness.core.auth_state().get(),
        myos_app::AuthState::SignedOut
    );
    assert!(harness.core.body().weight().data().is_some(), "kept");
}

#[test]
fn signing_in_by_email_works_from_the_keyboard() {
    let (base, server) = serve();
    let harness = start_with_server("sign-in-keys", Seed::Trained, Theme::Dark, &base);
    let mut nav = Nav::default();
    nav.open(myos_ui::nav::Sheet::SignIn);
    let mut test = phone(&harness, nav);
    assert!(
        !shows(&test, "Or with your email"),
        "no other way is offered here, so the address needs no \"or\""
    );
    press(&mut test, "you@example.com");
    test.write_text("ana@example.com");
    settle(&mut test);
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    expect(
        &test,
        "We sent a code to ana@example.com.",
        "Enter sends the code",
    );
    press(&mut test, "The 8 characters we sent you, like K7QM-2XPA");
    test.write_text("K7QM-2XPA");
    settle(&mut test);
    test.press_key(Key::Named(NamedKey::Enter));
    settle(&mut test);
    assert!(
        called(&server, "POST", "/v1/auth/email/verify"),
        "Enter signs in: {:?}",
        server.lock().expect("lock").calls
    );
}

#[test]
fn the_code_screen_offers_another_address_and_a_new_code() {
    let (base, server) = serve();
    let harness = start_with_server("sign-in-code", Seed::Trained, Theme::Dark, &base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .start_email_sign_in("ana@example.com".into(), &action);
    let mut nav = Nav::default();
    nav.open(myos_ui::nav::Sheet::SignIn);
    let mut test = phone(&harness, nav);
    expect(
        &test,
        "We sent a code to ana@example.com.",
        "where the code went",
    );
    snap(&mut test, "sign-in-code-sent");
    press(&mut test, "Send the code again");
    assert_eq!(
        server
            .lock()
            .expect("lock")
            .calls
            .iter()
            .filter(|(_, path)| path == "/v1/auth/email/start")
            .count(),
        2,
        "mailed again"
    );
    press(&mut test, "Use another email");
    expect(&test, "Send me a code", "back to the address");
    // A code locked after too many tries asks for a new one.
    harness
        .core
        .start_email_sign_in("ana@example.com".into(), &action);
    let mut nav = Nav::default();
    nav.open(myos_ui::nav::Sheet::SignIn);
    let mut test = phone(&harness, nav);
    server.lock().expect("lock").codes_locked = true;
    press(&mut test, "The 8 characters we sent you, like K7QM-2XPA");
    test.write_text("K7QM-2XPA");
    settle(&mut test);
    press(&mut test, "Sign in");
    expect(
        &test,
        "Too many tries for this code. Send a new one.",
        "a locked code asks for a new one",
    );
    expect(&test, "Send the code again", "from the code screen");
}

#[test]
fn asking_for_deletion_confirms_the_owner_first_and_then_goes_ahead() {
    let (harness, server) = signed_in("settings-delete-reauth");
    server.lock().expect("lock").needs_reauth = true;
    let mut test = phone(&harness, settings(Some(Section::DeleteAccount)));
    type_into(&mut test, "Type DELETE to confirm", "delete");
    press(&mut test, "Delete account and data");
    expect(&test, "Confirm it's you", "the owner is asked to confirm");
    snap(&mut test, "settings-reauth");
    type_into(&mut test, "One of your addresses", "ana@example.com");
    press(&mut test, "Send me a code");
    // The code field, by its placeholder.
    press(&mut test, "The 8 characters we sent you, like K7QM-2XPA");
    test.write_text("k7qm2xpa");
    settle(&mut test);
    press(&mut test, "Confirm");
    assert!(
        called(&server, "POST", "/v1/auth/reauth/email"),
        "{:?}",
        server.lock().expect("lock").calls
    );
    expect(&test, "Deletion scheduled", "the change went ahead");
    assert!(!shows(&test, "Confirm it's you"));
}

fn calls_to(server: &Shared, method: &str, path: &str) -> usize {
    server
        .lock()
        .expect("lock")
        .calls
        .iter()
        .filter(|(seen_method, seen_path)| seen_method == method && seen_path == path)
        .count()
}

#[test]
fn a_mailed_confirmation_can_be_sent_again_or_to_another_address() {
    let (harness, server) = signed_in("settings-reauth-resend");
    server.lock().expect("lock").needs_reauth = true;
    let mut test = phone(&harness, settings(Some(Section::DeleteAccount)));
    type_into(&mut test, "Type DELETE to confirm", "delete");
    press(&mut test, "Delete account and data");
    type_into(&mut test, "One of your addresses", "ana@exampel.com");
    press(&mut test, "Send me a code");
    let sent = calls_to(&server, "POST", "/v1/auth/email/start");
    press(&mut test, "Send another code");
    assert_eq!(
        calls_to(&server, "POST", "/v1/auth/email/start"),
        sent + 1,
        "a code that never arrived goes again"
    );
    // A typo in the address: back to it, and the code goes to the new one.
    press(&mut test, "Use another address");
    expect(&test, "Send me a code", "the address can be changed");
    type_into(&mut test, "One of your addresses", "ana@example.com");
    press(&mut test, "Send me a code");
    expect(&test, "Send another code", "a new code is on its way");
}

#[test]
fn only_the_accounts_ways_to_sign_in_are_offered_to_confirm() {
    let (harness, server) = signed_in("settings-reauth-apple");
    {
        let mut state = server.lock().expect("lock");
        state.needs_reauth = true;
        state.identities = Some(vec![IdentityKind::Apple]);
    }
    let mut test = phone(&harness, settings(Some(Section::DeleteAccount)));
    type_into(&mut test, "Type DELETE to confirm", "delete");
    press(&mut test, "Delete account and data");
    expect(&test, "Continue with Apple", "the account's provider");
    assert!(!shows(&test, "Continue with Google"), "not the account's");
    assert!(
        !shows(&test, "One of your addresses"),
        "the account has no address"
    );
}

#[test]
fn an_account_with_no_way_to_confirm_here_is_told_so() {
    support::without_providers();
    let (harness, server) = signed_in("settings-reauth-none");
    {
        let mut state = server.lock().expect("lock");
        state.needs_reauth = true;
        state.identities = Some(vec![IdentityKind::Apple]);
    }
    let mut test = phone(&harness, settings(Some(Section::DeleteAccount)));
    type_into(&mut test, "Type DELETE to confirm", "delete");
    press(&mut test, "Delete account and data");
    expect(
        &test,
        "None of this account's ways to sign in (Apple) works on this device. Confirm on a device where you use one of them.",
        "what to do instead",
    );
}
