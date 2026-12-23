//! The professional panel against a loopback server: D4 (no profile: the
//! profile is created; no clients: the first invitation), D2 with a live
//! client and one who stopped sharing, D3 and D5 (a category not shared
//! is asked for once; the grant revoked while the client is open turns it
//! into "dejó de compartir", archived from there), DP1 with an alert
//! resolved, DP6; the client side's expired invitation. Each state is drawn
//! in both themes, three widths and 200 % text; the loading states with
//! held-back server work.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_api::account::AccountInfo;
use myos_api::auth::{SignedIn, TokenPair};
use myos_api::common::{Bytes, Secret};
use myos_api::links::{ClientEntry, GrantInfo, LinkInfo};
use myos_api::orgs::{
    Entitlements, InviteCreated, Member, OrgMetrics, OrgRole, Organization, ProfessionalKind,
    ProfessionalProfile, Site,
};
use myos_api::summary::{Alert, AlertKind, ClientSummary, MapCell};
use myos_api::{ErrorCode, GrantCategory};
use myos_app::settings::PanelMode;
use myos_app::{Action, Observable};
use myos_core::profile::{Preferences, Theme};
use myos_ui::nav::Nav;
use support::server::{Reply, Request, TestServer, error, json, status};
use support::{Harness, Seed};

const SOFIA: u128 = 0x51;
const LUCIA: u128 = 0x52;
const ORG: u128 = 0x60;

/// What the fake server holds.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of the fake"
)]
struct State {
    profile: Option<ProfessionalProfile>,
    with_clients: bool,
    /// Sofía's training grant was revoked and her link ended.
    sofia_stopped: bool,
    org: bool,
    failing: bool,
}

fn grant(category: GrantCategory) -> GrantInfo {
    GrantInfo {
        id: uuid::Uuid::now_v7(),
        category,
        cycle_level: None,
        data_from_day: None,
        expires_at_ms: None,
        granted_at_ms: 1_790_000_000_000,
        revoked_at_ms: None,
    }
}

fn entry(client: u128, name: &str, ended: bool, summary: Option<ClientSummary>) -> ClientEntry {
    ClientEntry {
        link: LinkInfo {
            id: uuid::Uuid::from_u128(client + 0x100),
            client_id: uuid::Uuid::from_u128(client),
            professional_id: uuid::Uuid::from_u128(8),
            professional_name: Some("Martina Ruiz".into()),
            org_id: Some(uuid::Uuid::from_u128(ORG)),
            org_name: Some("FitBox".into()),
            created_at_ms: 1_790_000_000_000,
            ended_at_ms: ended.then_some(1_794_500_000_000),
            grants: if ended {
                Vec::new()
            } else {
                vec![grant(GrantCategory::Training)]
            },
            client_name: Some(name.into()),
            requests: Vec::new(),
            archived: false,
        },
        summary,
        team: vec![myos_api::orgs::Colleague {
            user_id: uuid::Uuid::from_u128(0x70),
            display_name: "Ana López".into(),
            kind: ProfessionalKind::Nutritionist,
        }],
        resolved: Vec::new(),
    }
}

fn sofia_summary() -> ClientSummary {
    ClientSummary {
        client_id: uuid::Uuid::from_u128(SOFIA),
        last_session_day: Some(20_774),
        week_adherence_bp: Some(8_500),
        alerts: vec![Alert {
            kind: AlertKind::Imbalance,
            value: 2,
            detail: Some(9),
            since_ms: Some(1_794_990_000_000),
        }],
        updated_at_ms: 1_794_990_000_000,
        goal: Some(2),
        adherence_weeks: vec![Some(9_000), Some(4_100), Some(7_600), Some(8_500)],
        map: vec![
            MapCell {
                muscle: 1_100,
                level: 3,
            },
            MapCell {
                muscle: 1_400,
                level: 1,
            },
        ],
        kinds: vec![1],
    }
}

fn answer(state: &Mutex<State>, request: &Request) -> Reply {
    if request.path == "/v1/auth/refresh" {
        return json(&TokenPair {
            access_token: Secret("access".into()),
            access_expires_in_s: 3_600,
            refresh_token: Secret("refresh".into()),
            refresh_expires_in_s: 86_400,
            session_id: uuid::Uuid::from_u128(7),
        });
    }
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
    reply(&mut state.lock().expect("lock"), request)
}

fn reply(state: &mut State, request: &Request) -> Reply {
    if state.failing {
        return status(500);
    }
    let org = Organization {
        id: uuid::Uuid::from_u128(ORG),
        name: "FitBox".into(),
        role: OrgRole::Owner,
        entitlements: Entitlements {
            seat_limit: 10,
            client_limit: 200,
            seats_used: 2,
            clients_used: 2,
        },
        created_at_ms: 1_790_000_000_000,
    };
    let org_path = format!("/v1/orgs/{}", uuid::Uuid::from_u128(ORG));
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/pro/profile") => match &state.profile {
            Some(profile) => json(profile),
            None => error(404, "not_found"),
        },
        ("PUT", "/v1/pro/profile") => {
            let profile: ProfessionalProfile = request.json();
            state.profile = Some(profile.clone());
            json(&profile)
        }
        ("GET", "/v1/orgs") => json(&if state.org { vec![org] } else { Vec::new() }),
        ("POST", "/v1/orgs") => {
            state.org = true;
            json(&org)
        }
        ("GET", "/v1/pro/clients") => {
            let mut list = Vec::new();
            if state.with_clients {
                list.push(entry(
                    SOFIA,
                    "Sofía Acosta",
                    state.sofia_stopped,
                    (!state.sofia_stopped).then(sofia_summary),
                ));
                list.push(entry(LUCIA, "Lucía Fernández", true, None));
            }
            json(&list)
        }
        ("GET", path) if path.ends_with("/rows") => {
            if state.sofia_stopped {
                return error(403, "no_grant");
            }
            let page = myos_store::PullPage {
                rows: Vec::new(),
                next: 0,
                more: false,
                server_time_ms: 1_794_996_000_000,
                min_proto: 1,
                horizon: 0,
            };
            Some((
                200,
                "application/octet-stream",
                page.encode().expect("a page"),
            ))
        }
        ("POST", path) if path.ends_with("/requests") => json(&uuid::Uuid::from_u128(0x99)),
        ("POST", path) if path.ends_with("/archive") => status(204),
        ("POST", path) if path.contains("/alerts/") => status(204),
        ("POST", "/v1/pro/client-invites") => json(&InviteCreated {
            id: uuid::Uuid::from_u128(0x77),
            token: Secret("invite-token".into()),
            expires_at_ms: 1_795_300_000_000,
            code: Some(Secret("K7QM-2XPA".into())),
        }),
        ("POST", "/v1/links/preview") => error(401, "invalid_token"),
        ("GET", path) if path == org_path => json(&org),
        ("GET", path) if path == format!("{org_path}/sites") => json(&vec![Site {
            id: uuid::Uuid::from_u128(0x61),
            name: "FitBox Centro".into(),
            address: Some("Av. Corrientes 1234".into()),
        }]),
        ("GET", path) if path == format!("{org_path}/members") => json(&vec![
            Member {
                user_id: uuid::Uuid::from_u128(8),
                display_name: Some("Martina Ruiz".into()),
                role: OrgRole::Owner,
                site_id: Some(uuid::Uuid::from_u128(0x61)),
                joined_at_ms: 1_790_000_000_000,
            },
            Member {
                user_id: uuid::Uuid::from_u128(0x70),
                display_name: Some("Ana López".into()),
                role: OrgRole::Trainer,
                site_id: None,
                joined_at_ms: 1_790_000_000_000,
            },
        ]),
        ("GET", path) if path == format!("{org_path}/invites") => {
            json(&Vec::<myos_api::orgs::InviteInfo>::new())
        }
        ("GET", path) if path == format!("{org_path}/metrics") => json(&OrgMetrics {
            members: 2,
            clients: 2,
            active_7d: 1,
            active_30d: 2,
            mean_adherence_bp: Some(8_500),
            retention_bp: None,
        }),
        ("GET", _) => json(&Vec::<u8>::new()),
        _ => status(404),
    }
}

fn panel(
    name: &str,
    state: State,
    deferred: bool,
) -> (
    Harness,
    TestServer,
    Arc<Mutex<State>>,
    Option<Arc<support::Deferred>>,
) {
    let state = Arc::new(Mutex::new(state));
    let handler = Arc::clone(&state);
    let server = TestServer::start(move |request| answer(&handler, request));
    let (harness, held) = if deferred {
        let (harness, held) =
            support::start_deferred(name, Seed::Trained, Theme::Dark, &server.base);
        (harness, Some(held))
    } else {
        (
            support::start_with_server(name, Seed::Trained, Theme::Dark, &server.base),
            None,
        )
    };
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("martina@example.com".into(), "123456".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    harness
        .core
        .settings()
        .set_panel_mode(PanelMode::Professional)
        .expect("panel mode");
    (harness, server, state, held)
}

fn ready(profile: bool, clients: bool) -> State {
    State {
        profile: profile.then(|| ProfessionalProfile {
            display_name: "Martina Ruiz".into(),
            kind: ProfessionalKind::Trainer,
        }),
        with_clients: clients,
        sofia_stopped: false,
        org: true,
        failing: false,
    }
}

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
    // Below the fold: scroll it into view first.
    for _ in 0..12 {
        let center = test
            .query(&find::text(label))
            .all()
            .first()
            .map(freya_testing::TestingNode::center);
        match center {
            Some(at) if at.y > 700. => test.scroll_at((at.x, 400.), (0., -150.)),
            _ => break,
        }
        settle(test);
    }
    let texts = test.find_many(|node, _| node.text());
    let at = test.query(&find::text(label)).all().first().map_or_else(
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

fn desktop(harness: &Harness) -> TestingRunner {
    let mut environment = support::desktop();
    environment.reduced_motion = true;
    let mut test = support::window(harness, Nav::default(), environment, (1440., 1400.));
    settle(&mut test);
    test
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

/// Every appearance and width, after `steps` (labels pressed in order).
fn draw(harness: &Harness, name: &str, steps: &[&str]) {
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
            let mut test = support::window(harness, Nav::default(), environment, size);
            settle(&mut test);
            for step in steps {
                press(&mut test, step);
            }
            snap(&mut test, &format!("{name}-{theme_name}-{width}"));
        }
    }
    set_theme(harness, Theme::Dark);
    let mut environment = support::phone(2.);
    environment.reduced_motion = true;
    let mut test = support::window(harness, Nav::default(), environment, (390., 844.));
    settle(&mut test);
    for step in steps {
        press(&mut test, step);
    }
    snap(&mut test, &format!("{name}-dark-compact-200"));
}

#[test]
fn a_professional_profile_is_created_then_the_first_client_invited() {
    let (harness, server, _state, _) = panel("pro-setup", ready(false, false), false);
    let mut test = desktop(&harness);
    expect(
        &test,
        "Your professional profile",
        "D4 asks for a profile first",
    );
    snap(&mut test, "pro-setup");
    press(&mut test, "Create professional profile");
    expect(
        &test,
        "Write the name your clients know you by.",
        "the name is required",
    );
    let field = test
        .query(&find::text("Name clients see"))
        .all()
        .first()
        .map(freya_testing::TestingNode::center)
        .expect("the name field");
    test.click_at((field.x, field.y + 34.));
    settle(&mut test);
    test.write_text("Martina Ruiz");
    settle(&mut test);
    press(&mut test, "Nutritionist");
    press(&mut test, "Create professional profile");
    let sent: ProfessionalProfile = server.requests("PUT", "/v1/pro/profile")[0].json();
    assert_eq!(sent.display_name, "Martina Ruiz");
    assert_eq!(sent.kind, ProfessionalKind::Nutritionist);
    settle(&mut test);
    expect(&test, "Invite your first client", "D4 with no clients");
    press(&mut test, "Invite client");
    press(&mut test, "Create invitation");
    assert!(server.called("POST", "/v1/pro/client-invites"));
    expect(&test, "Copy link", "the link is shown once");
    snap(&mut test, "pro-first-invitation");
}

#[test]
fn clients_are_listed_opened_asked_and_archived() {
    let (harness, server, state, _) = panel("pro-clients", ready(true, true), false);
    let mut test = desktop(&harness);
    expect(&test, "Sofía Acosta", "D2 lists the live client");
    expect(&test, "Lucía Fernández", "and the one who stopped sharing");
    press(&mut test, "Sofía Acosta");
    expect(&test, "Map · this week", "D3's summary");
    snap(&mut test, "pro-client-summary");
    // D5: body is not shared; asked once.
    press(&mut test, "Body");
    expect(
        &test,
        "Ask for access to body and measurements",
        "D5's request",
    );
    press(&mut test, "Ask for access to body and measurements");
    assert!(server.called(
        "POST",
        &format!("/v1/pro/clients/{}/requests", uuid::Uuid::from_u128(SOFIA))
    ));
    expect(&test, "Asked", "asked once");
    // The alert is resolved from the summary.
    press(&mut test, "Summary");
    press(&mut test, "Mark resolved");
    assert!(server.called(
        "POST",
        &format!(
            "/v1/pro/clients/{}/alerts/{}",
            uuid::Uuid::from_u128(SOFIA),
            AlertKind::Imbalance.code()
        )
    ));
    // The client revokes while she is open: the next read shows D5.
    state.lock().expect("lock").sofia_stopped = true;
    let mut test = desktop(&harness);
    press(&mut test, "Sofía Acosta");
    expect(
        &test,
        "Sofía Acosta stopped sharing their data",
        "the revoked grant turns into D5",
    );
    snap(&mut test, "pro-client-stopped");
    press(&mut test, "Archive the client");
    assert!(server.called(
        "POST",
        &format!("/v1/pro/clients/{}/archive", uuid::Uuid::from_u128(SOFIA))
    ));
}

#[test]
fn alerts_and_the_organization() {
    let (harness, _server, _state, _) = panel("pro-alerts", ready(true, true), false);
    let mut test = desktop(&harness);
    press(&mut test, "Alerts");
    expect(&test, "Muscles out of balance", "DP1 lists the alert");
    snap(&mut test, "pro-alerts");
    press(&mut test, "Organization");
    expect(&test, "FitBox Centro", "DP6's sites");
    expect(&test, "Ana López", "DP6's team");
    snap(&mut test, "pro-organization");
}

#[test]
fn every_state_of_the_panel() {
    for (name, state, steps) in [
        ("pro-d4-setup", ready(false, false), &[][..]),
        ("pro-d4-empty", ready(true, false), &[][..]),
        ("pro-d2", ready(true, true), &[][..]),
        ("pro-d3", ready(true, true), &["Sofía Acosta"][..]),
        (
            "pro-d5-not-shared",
            ready(true, true),
            &["Sofía Acosta", "Body"][..],
        ),
        (
            "pro-d5-stopped",
            ready(true, true),
            &["Lucía Fernández"][..],
        ),
        ("pro-dp1", ready(true, true), &["Alerts"][..]),
        ("pro-dp6", ready(true, true), &["Organization"][..]),
        (
            "pro-dp6-none",
            State {
                org: false,
                ..ready(true, true)
            },
            &["Organization"][..],
        ),
        (
            "pro-failed",
            State {
                failing: true,
                ..ready(true, true)
            },
            &[][..],
        ),
    ] {
        let (harness, _server, _state, _) = panel(name, state, false);
        draw(&harness, name, steps);
    }
    // Loading: the profile read held back.
    let (harness, _server, _state, held) = panel("pro-loading", ready(true, true), true);
    let held = held.expect("held");
    held.hold();
    draw(&harness, "pro-loading", &[]);
    held.release();
}

#[test]
fn an_expired_invitation_says_so_on_the_client_side() {
    let (harness, _server, _state, _) = panel("pro-expired", ready(true, false), false);
    harness
        .core
        .settings()
        .set_panel_mode(PanelMode::Personal)
        .expect("personal");
    let mut nav = Nav::default();
    nav.push(myos_ui::nav::Route::Link(
        myos_app::links::LinkKind::ClientInvitation,
        "expired".into(),
    ));
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    let mut test = support::window(&harness, nav, environment, (390., 844.));
    settle(&mut test);
    expect(
        &test,
        "That link isn't valid.",
        "the expired invitation is refused",
    );
    snap(&mut test, "pro-invitation-expired");
    let _ = ErrorCode::InvalidToken;
}
