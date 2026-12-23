//! The panel's tools end to end: short invitation codes (single use,
//! counted per account so they cannot be guessed), invitations mailed from
//! an import (link, code and the name offered, never the address kept),
//! reports refused for a section whose category is not shared (through the
//! API and straight in SQL), alerts that keep when they first showed, the
//! time to resolve them and the imbalance behind them on the dashboard,
//! over a chosen period. Each rule has a test that plays the attacker.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use common::{Server, code};
use myos_api::deliveries::{CreateDelivery, DeliveryKind};
use myos_api::links::{
    AcceptLink, CreateClientInvite, EmailInviteFailure, EmailInvites, EmailRecipient, GrantRequest,
};
use myos_api::orgs::{CreateOrganization, ProfessionalKind, ProfessionalProfile};
use myos_api::report::{REPORT_VERSION, Report, ReportComment, ReportSection};
use myos_api::summary::{Alert, AlertKind, PublishSummary};
use myos_api::{Bytes, ErrorCode, GrantCategory, Secret};
use myos_server::auth::DevTokens;
use myos_server::limit::{Rate, Rates};
use myos_sync_http::api::ApiClient;
use uuid::Uuid;

const fn grant(category: GrantCategory) -> GrantRequest {
    GrantRequest {
        category,
        cycle_level: None,
        data_from_day: None,
        expires_at_ms: None,
    }
}

const fn ask(categories: Vec<GrantCategory>) -> CreateClientInvite {
    CreateClientInvite {
        org_id: None,
        categories,
        cycle_level: None,
        expires_in_hours: 24,
    }
}

fn professional(client: &ApiClient, name: &str) {
    client
        .set_professional_profile(&ProfessionalProfile {
            display_name: name.to_owned(),
            kind: ProfessionalKind::Trainer,
        })
        .unwrap();
}

fn accept(client: &ApiClient, token: Secret, grants: Vec<GrantRequest>) -> Uuid {
    client
        .accept_link(&AcceptLink {
            token,
            grants,
            terms_version: 1,
            client_name: None,
        })
        .unwrap()
        .id
}

#[test]
fn invitation_codes_open_once_and_cannot_be_guessed() {
    let (client_id, coach_id, guesser_id) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let Some(server) = Server::start_with(
        DevTokens::default()
            .with("client", client_id)
            .with("coach", coach_id)
            .with("guesser", guesser_id),
        Rates {
            codes: Rate {
                burst: 4,
                per_minute: 1,
            },
            ..common::generous()
        },
    ) else {
        return;
    };
    let (client, coach, guesser) = (
        server.dev("client"),
        server.dev("coach"),
        server.dev("guesser"),
    );
    professional(&coach, "Coach Ana");
    let created = coach
        .create_client_invite(&ask(vec![GrantCategory::Training]))
        .unwrap();
    let shown = created.code.unwrap();
    assert_eq!(shown.expose().len(), 9, "two groups of four");
    // Typed loosely: lowercase, a blank instead of the dash.
    let typed = Secret(shown.expose().to_lowercase().replace('-', " "));
    let preview = client.preview_link(&typed).unwrap();
    assert_eq!(preview.professional_name, "Coach Ana");
    assert_eq!(preview.suggested_name, None);
    accept(&client, typed.clone(), vec![grant(GrantCategory::Training)]);
    assert_eq!(coach.pro_clients().unwrap().len(), 1);
    // Single use: the code and the link both stop working.
    assert_eq!(code(guesser.preview_link(&typed)), ErrorCode::InvalidToken);
    assert_eq!(
        code(guesser.preview_link(&created.token)),
        ErrorCode::InvalidToken
    );
    // Guessing: a handful of tries, then refused before any lookup.
    let mut refused = false;
    for attempt in 0..8_u8 {
        let guess = format!("ABCD-{attempt:04}");
        let answer = guesser.preview_link(&Secret(guess));
        match code(answer) {
            ErrorCode::InvalidToken => assert!(!refused, "no answer after the limit"),
            ErrorCode::RateLimited => refused = true,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(refused, "codes are counted per account");
}

#[test]
#[expect(clippy::too_many_lines, reason = "one import, step by step")]
fn mailed_invitations_carry_the_link_the_code_and_the_name() {
    let (client_id, coach_id, plain_id) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let Some(server) = Server::start(
        DevTokens::default()
            .with("client", client_id)
            .with("coach", coach_id)
            .with("plain", plain_id),
    ) else {
        return;
    };
    let (client, coach, plain) = (
        server.dev("client"),
        server.dev("coach"),
        server.dev("plain"),
    );
    professional(&coach, "Coach Ana");
    let request = EmailInvites {
        invite: ask(vec![GrantCategory::Training, GrantCategory::Body]),
        language: Some("es-AR".into()),
        recipients: vec![
            EmailRecipient {
                name: Some("Sofía Acosta".into()),
                email: Secret("Sofia@Example.com".into()),
            },
            EmailRecipient {
                name: None,
                email: Secret("not an address".into()),
            },
            EmailRecipient {
                name: Some("Tomás".into()),
                email: Secret("tomas@example.com".into()),
            },
        ],
    };
    // Someone who is not a professional mails nothing.
    assert_eq!(
        code(plain.email_client_invites(&request)),
        ErrorCode::NotFound
    );
    assert_eq!(server.mailer.text_count(), 0);
    let sent = coach.email_client_invites(&request).unwrap();
    assert!(sent.results[0].is_ok());
    assert_eq!(sent.results[1], Err(EmailInviteFailure::InvalidAddress));
    assert!(sent.results[2].is_ok());
    assert_eq!(server.mailer.text_count(), 2);
    let body = server.mailer.last_text("sofia@example.com").unwrap();
    assert!(
        body.contains("“Coach Ana” en Myos te invita"),
        "in the asked language"
    );
    let link = body
        .split_whitespace()
        .find(|word| word.starts_with("https://myos.example/i/"))
        .unwrap();
    let token = link.trim_start_matches("https://myos.example/i/");
    let code_typed = body
        .split_whitespace()
        .find(|word| word.len() == 10 && word.as_bytes()[4] == b'-')
        .unwrap()
        .trim_end_matches('.');
    let preview = client.preview_link(&Secret(code_typed.to_owned())).unwrap();
    assert_eq!(preview.suggested_name.as_deref(), Some("Sofía Acosta"));
    assert_eq!(
        client
            .preview_link(&Secret(token.to_owned()))
            .unwrap()
            .suggested_name
            .as_deref(),
        Some("Sofía Acosta"),
        "the link opens the same invitation"
    );
    // The address is never kept: nothing in the invitation rows holds it.
    let rows = server.runtime.block_on(async {
        let (db, connection) = server
            .cluster
            .config_as("postgres")
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        db.query_one(
            "SELECT count(*) FROM client_invite i
             WHERE row_to_json(i)::text ILIKE '%example.com%'",
            &[],
        )
        .await
        .unwrap()
        .get::<_, i64>(0)
    });
    assert_eq!(rows, 0);

    // The daily limit: what is left of a hundred is mailed, then no more.
    let many = EmailInvites {
        recipients: (0..50)
            .map(|at| EmailRecipient {
                name: None,
                email: Secret(format!("c{at}@example.com")),
            })
            .collect(),
        ..request
    };
    let first = coach.email_client_invites(&many).unwrap();
    assert!(first.results.iter().all(Result::is_ok));
    let second = coach.email_client_invites(&many).unwrap();
    let mailed = second
        .results
        .iter()
        .filter(|result| result.is_ok())
        .count();
    assert_eq!(mailed, 48, "two were mailed before");
    assert_eq!(
        second.results.last(),
        Some(&Err(EmailInviteFailure::DailyLimit))
    );
}

fn report(sections: Vec<ReportSection>) -> CreateDelivery {
    CreateDelivery {
        kind: DeliveryKind::Report,
        title: "Informe de progreso".into(),
        content: Bytes(
            Report {
                version: REPORT_VERSION,
                first_day: 20_380,
                last_day: 20_410,
                professional_name: "Coach Ana".into(),
                org_name: None,
                client_name: Some("Sofía".into()),
                sections,
                comments: vec![ReportComment {
                    heading: "Lo que vimos".into(),
                    body: "Fuerza en alza.".into(),
                }],
            }
            .to_bytes()
            .unwrap(),
        ),
        about_entity: None,
        about_id: None,
        follow: false,
        deliver_at_ms: None,
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "the API and the SQL attacker")]
fn reports_need_a_grant_of_every_section() {
    let (client_id, coach_id) = (Uuid::now_v7(), Uuid::now_v7());
    let Some(server) = Server::start(
        DevTokens::default()
            .with("client", client_id)
            .with("coach", coach_id),
    ) else {
        return;
    };
    let (client, coach) = (server.dev("client"), server.dev("coach"));
    professional(&coach, "Coach Ana");
    let token = coach
        .create_client_invite(&ask(vec![GrantCategory::Training, GrantCategory::Body]))
        .unwrap()
        .token;
    accept(
        &client,
        token,
        vec![grant(GrantCategory::Training), grant(GrantCategory::Body)],
    );
    let body = ReportSection::Body {
        start_g: Some(64_000),
        end_g: Some(63_200),
    };
    let diet = ReportSection::Diet {
        days_logged: 20,
        mean_kcal: Some(2_100),
        target_kcal: Some(2_200),
        on_plan_bp: Some(7_000),
    };
    assert_eq!(
        code(coach.send_delivery(client_id, &report(vec![body.clone(), diet]))),
        ErrorCode::NoGrant,
        "diet is not shared"
    );
    coach
        .send_delivery(client_id, &report(vec![body.clone()]))
        .unwrap();
    assert_eq!(client.deliveries().unwrap().len(), 1);
    // A malformed report never reaches the database.
    let mut broken = report(vec![body.clone()]);
    broken.content = Bytes(b"{\"version\":1}".to_vec());
    assert_eq!(
        code(coach.send_delivery(client_id, &broken)),
        ErrorCode::InvalidRequest
    );
    // The client stops sharing the body: the same report is refused.
    let body_grant = client
        .links()
        .unwrap()
        .into_iter()
        .flat_map(|link| link.grants)
        .find(|grant| grant.category == GrantCategory::Body)
        .unwrap();
    client.revoke_grant(body_grant.id).unwrap();
    assert_eq!(
        code(coach.send_delivery(client_id, &report(vec![body]))),
        ErrorCode::NoGrant
    );

    // Straight in SQL as the server's role: the insert policy refuses a
    // report whose categories are not all granted, or that names none.
    server.runtime.block_on(async {
        let (mut db, connection) = server
            .cluster
            .config()
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        for categories in [Some(vec![1_i16, 3]), Some(vec![2_i16]), None] {
            let tx = db.transaction().await.unwrap();
            tx.execute(
                "SELECT set_config('app.user_id', $1, true)",
                &[&coach_id.to_string()],
            )
            .await
            .unwrap();
            let forged = tx
                .execute(
                    "INSERT INTO delivery
                       (id, professional_id, client_id, kind, title, content, report_categories)
                     VALUES ($1, $2, $3, 5, 'x', '\\x7b7d', $4)",
                    &[&Uuid::now_v7(), &coach_id, &client_id, &categories],
                )
                .await;
            assert!(forged.is_err(), "{categories:?} refused");
            tx.rollback().await.unwrap();
        }
        let tx = db.transaction().await.unwrap();
        tx.execute(
            "SELECT set_config('app.user_id', $1, true)",
            &[&coach_id.to_string()],
        )
        .await
        .unwrap();
        let allowed = tx
            .execute(
                "INSERT INTO delivery
                   (id, professional_id, client_id, kind, title, content, report_categories)
                 VALUES ($1, $2, $3, 5, 'x', '\\x7b7d', ARRAY[1]::smallint[])",
                &[&Uuid::now_v7(), &coach_id, &client_id],
            )
            .await;
        assert!(allowed.is_ok(), "training only is granted");
        tx.rollback().await.unwrap();
    });
}

fn summary(alerts: Vec<Alert>, weeks: usize) -> PublishSummary {
    PublishSummary {
        week_first_day: None,
        last_session_day: Some(20_400),
        week_adherence_bp: Some(8_000),
        alerts,
        goal: None,
        adherence_weeks: vec![Some(7_000); weeks],
        map: Vec::new(),
        kinds: vec![1],
    }
}

const fn alert(kind: AlertKind, value: i64, detail: Option<u16>) -> Alert {
    Alert {
        kind,
        value,
        detail,
        since_ms: None,
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "one summary history, step by step")]
fn alerts_keep_their_start_and_the_dashboard_times_their_resolution() {
    let (client_id, coach_id, stranger_id) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let Some(server) = Server::start(
        DevTokens::default()
            .with("client", client_id)
            .with("coach", coach_id)
            .with("stranger", stranger_id),
    ) else {
        return;
    };
    let (client, coach, stranger) = (
        server.dev("client"),
        server.dev("coach"),
        server.dev("stranger"),
    );
    professional(&coach, "Coach Ana");
    professional(&stranger, "Someone Else");
    let org = coach
        .create_org(&CreateOrganization {
            name: "FitBox".into(),
        })
        .unwrap();
    let token = coach
        .create_client_invite(&CreateClientInvite {
            org_id: Some(org.id),
            ..ask(vec![GrantCategory::Training, GrantCategory::Diet])
        })
        .unwrap()
        .token;
    accept(
        &client,
        token,
        vec![grant(GrantCategory::Training), grant(GrantCategory::Diet)],
    );
    // Eight weeks of adherence are kept; nine are refused.
    assert_eq!(
        code(client.publish_summary(&summary(Vec::new(), 9))),
        ErrorCode::InvalidRequest
    );
    client
        .publish_summary(&summary(vec![alert(AlertKind::Imbalance, 2, Some(6))], 8))
        .unwrap();
    let first = coach.pro_client_summary(client_id).unwrap();
    assert_eq!(first.adherence_weeks.len(), 8);
    let since = first.alerts[0].since_ms.unwrap();
    assert_eq!(first.alerts[0].detail, Some(6));
    std::thread::sleep(std::time::Duration::from_millis(30));
    // A later summary keeps the imbalance's start; a new alert starts now.
    client
        .publish_summary(&summary(
            vec![
                alert(AlertKind::Imbalance, 3, Some(6)),
                alert(AlertKind::DietOffPlan, 4, None),
            ],
            8,
        ))
        .unwrap();
    let later = coach.pro_client_summary(client_id).unwrap();
    assert_eq!(later.alerts[0].since_ms, Some(since));
    assert!(later.alerts[1].since_ms.unwrap() > since);

    // Resolving times the response; the dashboard reports it and the rule.
    coach
        .resolve_alert(client_id, AlertKind::Imbalance, true)
        .unwrap();
    let dashboard = coach.org_dashboard(org.id, None, 30).unwrap();
    assert_eq!(dashboard.range_days, 30);
    assert_eq!(dashboard.clients_seen, 1);
    assert_eq!(dashboard.imbalances.len(), 1);
    assert_eq!(
        (
            dashboard.imbalances[0].rule,
            dashboard.imbalances[0].clients
        ),
        (6, 1)
    );
    let row = dashboard
        .trainers
        .iter()
        .find(|row| row.user_id == coach_id)
        .unwrap();
    assert!(row.response_ms.is_some_and(|ms| ms >= 0));
    assert_eq!(
        code(coach.org_dashboard(org.id, None, 45)),
        ErrorCode::InvalidRequest,
        "only the offered periods"
    );
    assert_eq!(
        code(stranger.org_dashboard(org.id, None, 30)),
        ErrorCode::NotFound,
        "not a member"
    );
    // A stranger cannot resolve, so cannot plant a response time.
    assert_eq!(
        code(stranger.resolve_alert(client_id, AlertKind::Imbalance, true)),
        ErrorCode::Forbidden
    );

    // Training no longer shared: the imbalance and its start are hidden,
    // and the dashboard stops counting it.
    let training = client
        .links()
        .unwrap()
        .into_iter()
        .flat_map(|link| link.grants)
        .find(|grant| grant.category == GrantCategory::Training)
        .unwrap();
    client.revoke_grant(training.id).unwrap();
    let hidden = coach.pro_client_summary(client_id).unwrap();
    assert!(
        hidden
            .alerts
            .iter()
            .all(|alert| alert.kind == AlertKind::DietOffPlan)
    );
    let dashboard = coach.org_dashboard(org.id, None, 30).unwrap();
    assert_eq!(dashboard.clients_seen, 0);
    assert_eq!(dashboard.imbalances, [] as [myos_api::orgs::RuleShare; 0]);
}
