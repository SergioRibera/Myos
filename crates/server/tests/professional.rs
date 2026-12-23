//! The professional side end to end: client invitations, links and
//! grants, audited reads that honour revocation, expiry and `data_from`,
//! summaries cut to the grants, deliveries, organizations with roles,
//! invitations and seats. Each authorization rule has a test that plays the
//! attacker.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::collections::BTreeSet;

use common::{Server, code};
use myos_api::deliveries::{CreateDelivery, DeliveryKind, DeliveryState};
use myos_api::links::{
    AcceptLink, AddGrant, AuditAction, ConsentEventKind, CreateClientInvite, GrantRequest,
};
use myos_api::orgs::{
    CreateInvite, CreateOrganization, CreateSite, OrgRole, ProfessionalKind, ProfessionalProfile,
    UpdateMember,
};
use myos_api::summary::{Alert, AlertKind, PublishSummary};
use myos_api::{Bytes, CycleLevel, ErrorCode, GrantCategory, Secret};
use myos_server::auth::DevTokens;
use myos_sync_http::api::ApiClient;
use myos_sync_wire::protocol::{PushBatch, PushOp};
use myos_sync_wire::tlv::Tlv;
use uuid::Uuid;

fn op(entity: u16, row_id: Uuid, op_code: u16, payload: &Tlv) -> PushOp {
    let now = u64::try_from(myos_server::db::now_ms()).unwrap();
    PushOp {
        op_id: Uuid::now_v7(),
        entity,
        row_id,
        op: op_code,
        hlc: now << 16,
        node: 1,
        payload_ver: 1,
        payload: payload.encode(),
    }
}

fn dated(tag: u16, day: i64) -> Tlv {
    let mut payload = Tlv::default();
    payload.put_int(tag, day);
    payload
}

fn child(parent: Uuid) -> Tlv {
    let mut payload = Tlv::default();
    payload.put_bytes(10, parent.as_bytes());
    payload
}

fn professional(client: &ApiClient, name: &str) {
    client
        .set_professional_profile(&ProfessionalProfile {
            display_name: name.to_owned(),
            kind: ProfessionalKind::Trainer,
        })
        .unwrap();
}

const fn grant(category: GrantCategory, cycle_level: Option<CycleLevel>) -> GrantRequest {
    GrantRequest {
        category,
        cycle_level,
        data_from_day: None,
        expires_at_ms: None,
    }
}

fn invite(coach: &ApiClient, org: Option<Uuid>, categories: Vec<GrantCategory>) -> Secret {
    let cycle_level = categories
        .contains(&GrantCategory::Cycle)
        .then_some(CycleLevel::Limited);
    coach
        .create_client_invite(&CreateClientInvite {
            org_id: org,
            categories,
            cycle_level,
            expires_in_hours: 24,
        })
        .unwrap()
        .token
}

/// Ids of the rows a professional reads, every page.
fn readable(
    coach: &ApiClient,
    client: Uuid,
) -> Result<BTreeSet<Uuid>, myos_sync_http::api::ApiError> {
    let mut seen = BTreeSet::new();
    let mut after = 0;
    loop {
        let page = coach.pro_client_rows(client, after, 2)?;
        if page.rows.is_empty() {
            return Ok(seen);
        }
        seen.extend(page.rows.iter().map(|row| row.row_id));
        after = page.next;
    }
}

struct People {
    server: Server,
    client: ApiClient,
    coach: ApiClient,
    stranger: ApiClient,
    client_id: Uuid,
    coach_id: Uuid,
}

fn people() -> Option<People> {
    let client_id = Uuid::now_v7();
    let coach_id = Uuid::now_v7();
    let server = Server::start(
        DevTokens::default()
            .with("client", client_id)
            .with("coach", coach_id)
            .with("stranger", Uuid::now_v7()),
    )?;
    let client = server.dev("client");
    let coach = server.dev("coach");
    let stranger = server.dev("stranger");
    professional(&coach, "Coach Ana");
    professional(&stranger, "Someone Else");
    Some(People {
        server,
        client,
        coach,
        stranger,
        client_id,
        coach_id,
    })
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn reads_follow_the_grants_and_are_audited() {
    let Some(People {
        server,
        client,
        coach,
        stranger,
        client_id,
        coach_id,
    }) = people()
    else {
        return;
    };
    // The client's synced rows.
    let before = Uuid::now_v7();
    let after = Uuid::now_v7();
    let set_before = Uuid::now_v7();
    let set_after = Uuid::now_v7();
    let erased = Uuid::now_v7();
    let exercise = Uuid::now_v7();
    let activity_before = Uuid::now_v7();
    let activity_after = Uuid::now_v7();
    let meal = Uuid::now_v7();
    let meal_item = Uuid::now_v7();
    let cycle_day = Uuid::now_v7();
    let cycle_status = Uuid::now_v7();
    let activity = |id: Uuid, session: Uuid| {
        let mut payload = Tlv::default();
        payload.put_bytes(12, session.as_bytes());
        op(8, id, 1, &payload)
    };
    let mut tombstone = Tlv::default();
    tombstone.put_int(1, myos_server::db::now_ms());
    let ops = vec![
        op(1, before, 1, &dated(12, 20_000)),
        op(1, after, 1, &dated(12, 20_100)),
        op(2, set_before, 1, &dated(11, 20_000)),
        op(2, set_after, 1, &dated(11, 20_100)),
        op(1, erased, 1, &dated(12, 20_100)),
        op(6, exercise, 1, &Tlv::default()),
        activity(activity_before, before),
        activity(activity_after, after),
        op(12, meal, 1, &dated(11, 20_100)),
        op(13, meal_item, 1, &child(meal)),
        op(29, cycle_day, 1, &dated(10, 20_100)),
        op(30, cycle_status, 1, &dated(10, 20_100)),
        op(5, Uuid::now_v7(), 1, &Tlv::default()),
        op(3, Uuid::now_v7(), 1, &Tlv::default()),
        op(34, Uuid::now_v7(), 1, &Tlv::default()),
    ];
    server
        .runtime
        .block_on(server.db.push(
            client_id,
            &PushBatch {
                device_id: Uuid::now_v7(),
                proto: 1,
                ops,
            },
        ))
        .unwrap();
    server
        .runtime
        .block_on(server.db.push(
            client_id,
            &PushBatch {
                device_id: Uuid::now_v7(),
                proto: 1,
                ops: vec![op(1, erased, 2, &tombstone)],
            },
        ))
        .unwrap();

    // Before any link: nothing.
    assert_eq!(code(readable(&coach, client_id)), ErrorCode::NoGrant);

    // The client previews and accepts: training from day 20 050, cycle
    // limited. Diet and body are not shared.
    let token = invite(
        &coach,
        None,
        vec![
            GrantCategory::Training,
            GrantCategory::Cycle,
            GrantCategory::Diet,
        ],
    );
    let preview = client.preview_link(&token).unwrap();
    assert_eq!(preview.professional_name, "Coach Ana");
    assert_eq!(preview.professional_id, coach_id);
    let link = client
        .accept_link(&AcceptLink {
            client_name: None,
            token: token.clone(),
            grants: vec![
                GrantRequest {
                    data_from_day: Some(20_050),
                    ..grant(GrantCategory::Training, None)
                },
                grant(GrantCategory::Cycle, Some(CycleLevel::Limited)),
            ],
            terms_version: 1,
        })
        .unwrap();
    // The invitation is single use, also for someone else.
    assert_eq!(code(stranger.preview_link(&token)), ErrorCode::InvalidToken);
    assert_eq!(
        code(stranger.accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: vec![],
            terms_version: 1,
        })),
        ErrorCode::InvalidToken
    );

    // Readable: training rows from day 20 050 (their members too), undated
    // training rows, today's cycle status. Not: older rows, tombstones,
    // diet, body, settings, the professional's own notes, cycle details.
    let expected: BTreeSet<Uuid> = [after, set_after, exercise, activity_after, cycle_status]
        .into_iter()
        .collect();
    assert_eq!(readable(&coach, client_id).unwrap(), expected);
    // Others read nothing: another professional, the client through the
    // professional route, the coach about someone else.
    assert_eq!(code(readable(&stranger, client_id)), ErrorCode::NoGrant);
    assert_eq!(code(readable(&client, coach_id)), ErrorCode::NoGrant);
    // Full cycle access shows the details too.
    let cycle_grant = link
        .grants
        .iter()
        .find(|grant| grant.category == GrantCategory::Cycle)
        .unwrap()
        .id;
    // Only the client changes the level.
    assert_eq!(
        code(coach.set_cycle_level(cycle_grant, CycleLevel::Full)),
        ErrorCode::NotFound
    );
    client
        .set_cycle_level(cycle_grant, CycleLevel::Full)
        .unwrap();
    assert!(readable(&coach, client_id).unwrap().contains(&cycle_day));
    // Sharing diet later shows meals and their items.
    client
        .add_grant(
            link.id,
            &AddGrant {
                grant: grant(GrantCategory::Diet, None),
                terms_version: 1,
            },
        )
        .unwrap();
    let with_diet = readable(&coach, client_id).unwrap();
    assert!(with_diet.contains(&meal) && with_diet.contains(&meal_item));
    // Revoking cycle hides cycle at once.
    client.revoke_grant(cycle_grant).unwrap();
    let after_revoke = readable(&coach, client_id).unwrap();
    assert!(!after_revoke.contains(&cycle_day) && !after_revoke.contains(&cycle_status));
    // A revoked grant stays revoked.
    assert_eq!(code(client.revoke_grant(cycle_grant)), ErrorCode::NotFound);

    // Every read is in the client's audit, with the categories it covered.
    let audit = client.audit().unwrap();
    let reads: Vec<_> = audit
        .iter()
        .filter(|entry| entry.actor_id == coach_id && entry.action == AuditAction::Rows)
        .collect();
    assert!(reads.len() >= 4);
    assert!(reads.iter().all(|entry| entry.client_id == client_id));
    assert!(
        reads
            .iter()
            .any(|entry| entry.categories.contains(&GrantCategory::Cycle))
    );
    // The stranger's refused reads read nothing and log nothing.
    assert!(audit.iter().all(|entry| entry.actor_id == coach_id));

    // Ending the link ends every grant.
    client.end_link(link.id).unwrap();
    assert_eq!(code(readable(&coach, client_id)), ErrorCode::NoGrant);
    // The professional still sees that the client stopped sharing (D5),
    // with no summary, until they put the link away.
    let ended = coach.pro_clients().unwrap();
    assert_eq!(ended.len(), 1);
    assert!(ended[0].link.ended_at_ms.is_some() && ended[0].summary.is_none());
    coach.archive_client(client_id).unwrap();
    assert_eq!(coach.pro_clients().unwrap(), []);
    assert_eq!(code(client.end_link(link.id)), ErrorCode::NotFound);
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn summaries_show_only_granted_parts_and_expired_grants_stop() {
    let Some(People {
        server,
        client,
        coach,
        stranger,
        client_id,
        coach_id,
    }) = people()
    else {
        return;
    };
    client
        .publish_summary(&PublishSummary {
            // The first day of the client's current week.
            week_first_day: Some(20_396),
            goal: None,
            adherence_weeks: Vec::new(),
            map: Vec::new(),
            kinds: Vec::new(),
            last_session_day: Some(20_400),
            week_adherence_bp: Some(8_000),
            alerts: vec![
                Alert {
                    kind: AlertKind::NoTraining,
                    value: 9,
                    detail: None,
                    since_ms: None,
                },
                Alert {
                    kind: AlertKind::WeightOffTrack,
                    value: 0,
                    detail: None,
                    since_ms: None,
                },
                Alert {
                    kind: AlertKind::DietOffPlan,
                    value: 4,
                    detail: None,
                    since_ms: None,
                },
            ],
        })
        .unwrap();
    let token = invite(
        &coach,
        None,
        vec![GrantCategory::Training, GrantCategory::Body],
    );
    let expires = myos_server::db::now_ms() + 2_000;
    let link = client
        .accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: vec![
                grant(GrantCategory::Training, None),
                GrantRequest {
                    expires_at_ms: Some(expires),
                    ..grant(GrantCategory::Body, None)
                },
            ],
            terms_version: 1,
        })
        .unwrap();
    let summary = coach.pro_client_summary(client_id).unwrap();
    assert_eq!(summary.last_session_day, Some(20_400));
    assert_eq!(summary.week_first_day, Some(20_396), "the client's week");
    let kinds: Vec<AlertKind> = summary.alerts.iter().map(|alert| alert.kind).collect();
    assert_eq!(kinds, [AlertKind::NoTraining, AlertKind::WeightOffTrack]);
    assert_eq!(coach.pro_alerts().unwrap().len(), 1);
    let clients = coach.pro_clients().unwrap();
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].link.id, link.id);
    assert_eq!(
        code(stranger.pro_client_summary(client_id)),
        ErrorCode::NoGrant
    );

    // The body grant expires: its alert disappears; the job records it.
    std::thread::sleep(std::time::Duration::from_millis(2_500));
    let kinds: Vec<AlertKind> = coach
        .pro_client_summary(client_id)
        .unwrap()
        .alerts
        .iter()
        .map(|alert| alert.kind)
        .collect();
    assert_eq!(kinds, [AlertKind::NoTraining]);
    let report = server.runtime.block_on(server.db.run_jobs(400)).unwrap();
    assert_eq!(report.expired_grants, 1);
    let export = client.export().unwrap();
    assert!(
        export
            .consent_events
            .iter()
            .any(|event| event.kind == ConsentEventKind::Expired)
    );
    // The summary reads are audited.
    assert!(
        client
            .audit()
            .unwrap()
            .iter()
            .any(|entry| entry.actor_id == coach_id && entry.action == AuditAction::Summary)
    );
    // An expiry in the past is refused.
    assert_eq!(
        code(client.add_grant(
            link.id,
            &AddGrant {
                grant: GrantRequest {
                    expires_at_ms: Some(myos_server::db::now_ms() - 1_000),
                    ..grant(GrantCategory::Diet, None)
                },
                terms_version: 1,
            },
        )),
        ErrorCode::InvalidRequest
    );
    // Only the link's client adds grants.
    assert_eq!(
        code(coach.add_grant(
            link.id,
            &AddGrant {
                grant: grant(GrantCategory::Diet, None),
                terms_version: 1,
            },
        )),
        ErrorCode::NotFound
    );
}

#[test]
fn an_acceptance_cannot_grant_more_than_the_invitation_asked_for() {
    // The server lives as long as its binding.
    let Some(People {
        server: _server,
        client,
        coach,
        ..
    }) = people()
    else {
        return;
    };
    let token = invite(&coach, None, vec![GrantCategory::Training]);
    // A category never asked for, then cycle data never asked for: refused,
    // and the invitation stays usable.
    for extra in [
        grant(GrantCategory::Body, None),
        grant(GrantCategory::Cycle, Some(CycleLevel::Full)),
    ] {
        assert_eq!(
            code(client.accept_link(&AcceptLink {
                client_name: None,
                token: token.clone(),
                grants: vec![grant(GrantCategory::Training, None), extra],
                terms_version: 1,
            })),
            ErrorCode::InvalidRequest
        );
    }
    // Wider cycle access than asked: refused too.
    let cycle = invite(
        &coach,
        None,
        vec![GrantCategory::Training, GrantCategory::Cycle],
    );
    assert_eq!(
        code(client.accept_link(&AcceptLink {
            client_name: None,
            token: cycle,
            grants: vec![grant(GrantCategory::Cycle, Some(CycleLevel::Full))],
            terms_version: 1,
        })),
        ErrorCode::InvalidRequest
    );
    let link = client
        .accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: vec![grant(GrantCategory::Training, None)],
            terms_version: 1,
        })
        .unwrap();
    assert_eq!(link.grants.len(), 1);
    assert_eq!(link.grants[0].category, GrantCategory::Training);
}

#[test]
fn invitations_expire_and_cannot_be_self_accepted() {
    let Some(People {
        server,
        client,
        coach,
        ..
    }) = people()
    else {
        return;
    };
    let token = invite(&coach, None, vec![GrantCategory::Training]);
    assert_eq!(
        code(coach.accept_link(&AcceptLink {
            client_name: None,
            token: token.clone(),
            grants: vec![],
            terms_version: 1,
        })),
        ErrorCode::Forbidden
    );
    server.cluster.psql_on(
        "myos",
        "UPDATE client_invite SET expires_at = now() - interval '1 second'",
    );
    assert_eq!(code(client.preview_link(&token)), ErrorCode::InvalidToken);
    assert_eq!(
        code(client.accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: vec![],
            terms_version: 1,
        })),
        ErrorCode::InvalidToken
    );
    // A client cannot invite: no professional profile.
    assert_eq!(
        code(client.create_client_invite(&CreateClientInvite {
            org_id: None,
            categories: vec![GrantCategory::Training],
            cycle_level: None,
            expires_in_hours: 1,
        })),
        ErrorCode::Forbidden
    );
    // A revoked invitation does not work.
    let created = coach
        .create_client_invite(&CreateClientInvite {
            org_id: None,
            categories: vec![GrantCategory::Training],
            cycle_level: None,
            expires_in_hours: 1,
        })
        .unwrap();
    coach.revoke_client_invite(created.id).unwrap();
    assert_eq!(
        code(client.preview_link(&created.token)),
        ErrorCode::InvalidToken
    );
}

#[test]
fn deliveries_need_a_grant_and_each_side_answers_its_way() {
    let Some(People {
        server: _server,
        client,
        coach,
        stranger,
        client_id,
        ..
    }) = people()
    else {
        return;
    };
    let routine = CreateDelivery {
        deliver_at_ms: None,
        follow: false,
        kind: DeliveryKind::Routine,
        title: "Fuerza 4 dias".into(),
        content: Bytes(vec![0x0a, 0x00]),
        about_entity: None,
        about_id: None,
    };
    // No link: refused.
    assert_eq!(
        code(coach.send_delivery(client_id, &routine)),
        ErrorCode::NoGrant
    );
    let token = invite(&coach, None, vec![GrantCategory::Training]);
    client
        .accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: vec![grant(GrantCategory::Training, None)],
            terms_version: 1,
        })
        .unwrap();
    let sent = coach.send_delivery(client_id, &routine).unwrap();
    assert_eq!(sent.state, DeliveryState::Pending);
    // A plan needs a diet grant.
    let plan = CreateDelivery {
        kind: DeliveryKind::NutritionPlan,
        ..routine.clone()
    };
    assert_eq!(
        code(coach.send_delivery(client_id, &plan)),
        ErrorCode::NoGrant
    );
    // Another professional cannot send.
    assert_eq!(
        code(stranger.send_delivery(client_id, &routine)),
        ErrorCode::NoGrant
    );
    // Only the client accepts; others do not even see it.
    assert_eq!(code(coach.accept_delivery(sent.id)), ErrorCode::Forbidden);
    assert_eq!(code(stranger.accept_delivery(sent.id)), ErrorCode::NotFound);
    assert_eq!(stranger.deliveries().unwrap(), []);
    assert_eq!(
        code(client.withdraw_delivery(sent.id)),
        ErrorCode::Forbidden
    );
    client.accept_delivery(sent.id).unwrap();
    assert_eq!(code(client.dismiss_delivery(sent.id)), ErrorCode::NotFound);
    let received = client.deliveries().unwrap();
    assert_eq!(received[0].state, DeliveryState::Accepted);
    assert_eq!(received[0].content, routine.content);
    // The professional withdraws a pending one.
    let comment = coach
        .send_delivery(
            client_id,
            &CreateDelivery {
                deliver_at_ms: None,
                follow: false,
                kind: DeliveryKind::Comment,
                title: "Sesion del lunes".into(),
                content: Bytes(b"Buen trabajo".to_vec()),
                about_entity: Some(1),
                about_id: Some(Uuid::now_v7()),
            },
        )
        .unwrap();
    coach.withdraw_delivery(comment.id).unwrap();
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn organizations_keep_roles_seats_and_invitations_in_check() {
    let ids: Vec<Uuid> = (0..7).map(|_| Uuid::now_v7()).collect();
    let names = [
        "owner", "admin", "trainer", "late", "other", "client1", "client2",
    ];
    let tokens = names
        .iter()
        .zip(&ids)
        .fold(DevTokens::default(), |tokens, (name, id)| {
            tokens.with(name, *id)
        });
    let Some(server) = Server::start(tokens) else {
        return;
    };
    let [owner, admin, trainer, late, other, client1, client2] = names.map(|name| server.dev(name));
    let [_, admin_id, trainer_id, late_id, ..] = ids[..] else {
        unreachable!()
    };
    for (api, name) in [
        (&owner, "Gym Owner"),
        (&admin, "Gym Admin"),
        (&trainer, "Gym Trainer"),
        (&late, "Late Trainer"),
        (&other, "Other Owner"),
    ] {
        professional(api, name);
    }
    let org = owner
        .create_org(&CreateOrganization {
            name: "Gimnasio Centro".into(),
        })
        .unwrap();
    assert_eq!(org.role, OrgRole::Owner);
    let site = owner
        .create_site(
            org.id,
            &CreateSite {
                address: None,
                name: "Sede Norte".into(),
            },
        )
        .unwrap();
    let invite_of = |api: &ApiClient, role, uses| {
        api.create_org_invite(
            org.id,
            &CreateInvite {
                role,
                max_uses: uses,
                expires_in_hours: 24,
            },
        )
    };
    admin
        .accept_org_invite(&invite_of(&owner, OrgRole::Admin, 1).unwrap().token)
        .unwrap();
    // Admins invite trainers, never admins; trainers invite nobody.
    let by_admin = invite_of(&admin, OrgRole::Trainer, 5).unwrap();
    assert_eq!(
        code(invite_of(&admin, OrgRole::Admin, 1)),
        ErrorCode::Forbidden
    );
    trainer.accept_org_invite(&by_admin.token).unwrap();
    assert_eq!(
        code(invite_of(&trainer, OrgRole::Trainer, 1)),
        ErrorCode::Forbidden
    );
    // Nor through the database directly: the policy refuses an admin
    // inserting an admin invitation.
    server.runtime.block_on(async {
        let (pg, connection) = server
            .cluster
            .config()
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        pg.batch_execute(&format!(
            "BEGIN; SELECT set_config('app.user_id', '{admin_id}', true);"
        ))
        .await
        .unwrap();
        let direct = pg
            .execute(
                "INSERT INTO org_invite (id, org_id, role, token_hash, created_by, expires_at, max_uses)
                 VALUES ($1, $2, 2, $3, $4, now() + interval '1 day', 1)",
                &[&Uuid::now_v7(), &org.id, &[7_u8; 32].as_slice(), &admin_id],
            )
            .await;
        assert!(direct.is_err(), "admins cannot mint admin invitations");
        pg.batch_execute("ROLLBACK").await.unwrap();
    });

    // An invitation whose maker is no longer a member stops working.
    let orphan = invite_of(&admin, OrgRole::Trainer, 5).unwrap();
    // The admin is demoted: invitations they could no longer give end.
    owner
        .update_member(
            org.id,
            admin_id,
            &UpdateMember {
                role: OrgRole::Trainer,
                site_id: Some(site.id),
            },
        )
        .unwrap();
    assert_eq!(
        code(late.accept_org_invite(&orphan.token)),
        ErrorCode::InvalidToken
    );
    assert!(
        owner
            .org_invites(org.id)
            .unwrap()
            .iter()
            .find(|invite| invite.id == orphan.id)
            .unwrap()
            .revoked
    );
    // A removed member cannot rejoin through an invitation made before the
    // removal, even a shared multi-use one.
    let shared = invite_of(&owner, OrgRole::Trainer, 10).unwrap();
    owner.remove_member(org.id, trainer_id).unwrap();
    assert_eq!(
        code(trainer.accept_org_invite(&shared.token)),
        ErrorCode::InvalidToken
    );
    assert_eq!(code(trainer.members(org.id)), ErrorCode::NotFound);
    late.accept_org_invite(&shared.token).unwrap();
    let fresh = invite_of(&owner, OrgRole::Trainer, 1).unwrap();
    trainer.accept_org_invite(&fresh.token).unwrap();

    // Roles: nobody removes or demotes the owner; trainers manage nobody.
    let owner_id = ids[0];
    assert_eq!(
        code(admin.remove_member(org.id, owner_id)),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(trainer.remove_member(org.id, late_id)),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(owner.update_member(
            org.id,
            trainer_id,
            &UpdateMember {
                role: OrgRole::Owner,
                site_id: None,
            }
        )),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(owner.remove_member(org.id, owner_id)),
        ErrorCode::Forbidden
    );

    // Seats: full organizations refuse new members.
    server.cluster.psql_on(
        "myos",
        &format!(
            "UPDATE organization SET seat_limit = 4, client_limit = 1 WHERE id = '{}'",
            org.id
        ),
    );
    let one_more = invite_of(&owner, OrgRole::Trainer, 1).unwrap();
    assert_eq!(
        code(other.accept_org_invite(&one_more.token)),
        ErrorCode::SeatLimit
    );

    // Clients through the organization: one allowed.
    let client_invite = |api: &ApiClient| {
        api.create_client_invite(&CreateClientInvite {
            org_id: Some(org.id),
            categories: vec![GrantCategory::Training],
            cycle_level: None,
            expires_in_hours: 24,
        })
    };
    let accept = |api: &ApiClient, token| {
        api.accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: vec![grant(GrantCategory::Training, None)],
            terms_version: 1,
        })
    };
    accept(&client1, client_invite(&trainer).unwrap().token).unwrap();
    assert_eq!(
        code(accept(&client2, client_invite(&late).unwrap().token)),
        ErrorCode::ClientLimit
    );
    // Someone outside cannot invite clients on the organization's behalf.
    assert_eq!(code(client_invite(&other)), ErrorCode::Forbidden);

    // Another organization sees nothing of this one.
    let elsewhere = other
        .create_org(&CreateOrganization {
            name: "Otro".into(),
        })
        .unwrap();
    assert_eq!(code(other.members(org.id)), ErrorCode::NotFound);
    assert_eq!(code(other.org_metrics(org.id)), ErrorCode::NotFound);
    assert_eq!(code(other.org(org.id)), ErrorCode::NotFound);
    assert_eq!(code(owner.members(elsewhere.id)), ErrorCode::NotFound);
    assert_eq!(code(trainer.org_metrics(org.id)), ErrorCode::Forbidden);
    let metrics = owner.org_metrics(org.id).unwrap();
    assert_eq!((metrics.members, metrics.clients), (4, 1));
    assert_eq!(owner.members(org.id).unwrap().len(), 4);

    // Removing the trainer ends their organization links and grants.
    let client1_id = ids[5];
    assert!(readable(&trainer, client1_id).is_ok());
    owner.remove_member(org.id, trainer_id).unwrap();
    assert_eq!(code(readable(&trainer, client1_id)), ErrorCode::NoGrant);
    assert_eq!(client1.links().unwrap(), []);
    // Deleting a site keeps its members, without a site.
    owner.delete_site(org.id, site.id).unwrap();
    assert!(
        owner
            .members(org.id)
            .unwrap()
            .iter()
            .all(|member| member.site_id.is_none())
    );
    assert_eq!(
        code(admin.delete_site(org.id, site.id)),
        ErrorCode::Forbidden
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn the_panel_names_clients_asks_once_and_follows_routines() {
    let Some(People {
        server: _server,
        client,
        coach,
        stranger,
        client_id,
        coach_id,
    }) = people()
    else {
        return;
    };
    // An organization with an address, the coach and a nutritionist in it.
    let org = coach
        .create_org(&CreateOrganization {
            name: "FitBox".into(),
        })
        .unwrap();
    let site = coach
        .create_site(
            org.id,
            &CreateSite {
                name: "Centro".into(),
                address: Some("Av. Corrientes 1234".into()),
            },
        )
        .unwrap();
    assert_eq!(coach.sites(org.id).unwrap()[0].address, site.address);
    let joining = coach
        .create_org_invite(
            org.id,
            &CreateInvite {
                role: OrgRole::Trainer,
                max_uses: 1,
                expires_in_hours: 24,
            },
        )
        .unwrap();
    stranger.accept_org_invite(&joining.token).unwrap();

    // The client names themselves at acceptance; colleagues around the
    // client show as the team.
    let link = client
        .accept_link(&AcceptLink {
            token: invite(&coach, Some(org.id), vec![GrantCategory::Training]),
            grants: vec![grant(GrantCategory::Training, None)],
            terms_version: 1,
            client_name: Some("Sofía Acosta".into()),
        })
        .unwrap();
    client
        .accept_link(&AcceptLink {
            token: invite(&stranger, Some(org.id), vec![GrantCategory::Training]),
            grants: vec![grant(GrantCategory::Training, None)],
            terms_version: 1,
            client_name: Some("Sofía".into()),
        })
        .unwrap();
    let clients = coach.pro_clients().unwrap();
    assert_eq!(clients[0].link.client_name.as_deref(), Some("Sofía Acosta"));
    assert_eq!(clients[0].team.len(), 1, "the colleague linked to her");
    assert_eq!(clients[0].team[0].display_name, "Someone Else");
    assert_eq!(
        code(coach.set_client_name(
            link.id,
            &myos_api::links::SetClientName {
                client_name: "Renamed".into(),
            }
        )),
        ErrorCode::NotFound,
        "only the client names themselves"
    );
    client
        .set_client_name(
            link.id,
            &myos_api::links::SetClientName {
                client_name: "Sofi".into(),
            },
        )
        .unwrap();
    assert_eq!(
        coach.pro_clients().unwrap()[0].link.client_name.as_deref(),
        Some("Sofi")
    );

    // The richer summary reaches the coach under the training grant.
    client
        .publish_summary(&PublishSummary {
            week_first_day: None,
            last_session_day: Some(20_400),
            week_adherence_bp: Some(8_100),
            alerts: vec![
                Alert {
                    kind: AlertKind::Imbalance,
                    value: 2,
                    detail: Some(9),
                    since_ms: None,
                },
                Alert {
                    kind: AlertKind::DietOffPlan,
                    value: 4,
                    detail: None,
                    since_ms: None,
                },
            ],
            goal: Some(2),
            adherence_weeks: vec![Some(9_000), None, Some(7_000), Some(8_100)],
            map: vec![myos_api::summary::MapCell {
                muscle: 1_400,
                level: 2,
            }],
            kinds: vec![1, 2],
        })
        .unwrap();
    let summary = coach.pro_clients().unwrap()[0].summary.clone().unwrap();
    assert_eq!(summary.goal, Some(2));
    assert_eq!(summary.adherence_weeks[1], None);
    assert_eq!(summary.map[0].level, 2);
    assert_eq!(
        summary
            .alerts
            .iter()
            .map(|alert| alert.kind)
            .collect::<Vec<_>>(),
        [AlertKind::Imbalance],
        "the diet alert stays out without a diet grant"
    );

    // An alert marked resolved stays so until a summary clears it.
    coach
        .resolve_alert(client_id, AlertKind::Imbalance, true)
        .unwrap();
    assert_eq!(
        coach.pro_clients().unwrap()[0].resolved,
        [AlertKind::Imbalance]
    );
    assert_eq!(
        code(stranger.resolve_alert(Uuid::now_v7(), AlertKind::Imbalance, true)),
        ErrorCode::Forbidden,
        "not someone who is not a client"
    );
    assert_eq!(
        code(coach.resolve_alert(client_id, AlertKind::DietOffPlan, true)),
        ErrorCode::Forbidden,
        "not an alert of a category the coach cannot read"
    );

    // Asking for diet once; the client declines; not again.
    let asked = coach
        .request_access(
            client_id,
            &myos_api::links::RequestAccess {
                category: GrantCategory::Diet,
                cycle_level: None,
            },
        )
        .unwrap();
    let requests = &client.links().unwrap()[0].requests;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].answer, None);
    assert_eq!(
        code(stranger.request_access(
            client_id,
            &myos_api::links::RequestAccess {
                category: GrantCategory::Training,
                cycle_level: None,
            }
        )),
        ErrorCode::Conflict,
        "what is shared is not asked for"
    );
    assert_eq!(
        code(coach.answer_request(asked, false, None)),
        ErrorCode::NotFound,
        "only the client answers"
    );
    client.answer_request(asked, false, None).unwrap();
    // The cycle without a level asks for the day's state: the client may
    // not answer with more, nor attach a level to another category.
    let cycle = coach
        .request_access(
            client_id,
            &myos_api::links::RequestAccess {
                category: GrantCategory::Cycle,
                cycle_level: None,
            },
        )
        .unwrap();
    assert_eq!(
        code(client.answer_request(cycle, true, Some(myos_api::CycleLevel::Full))),
        ErrorCode::InvalidRequest,
        "never wider than asked for"
    );
    client
        .answer_request(cycle, true, Some(myos_api::CycleLevel::Limited))
        .unwrap();
    assert_eq!(
        code(coach.request_access(
            client_id,
            &myos_api::links::RequestAccess {
                category: GrantCategory::Diet,
                cycle_level: None,
            }
        )),
        ErrorCode::Conflict,
        "a declined category is not asked again"
    );

    // A routine that follows its source, seen from a later day; a report.
    let source = Uuid::now_v7();
    let later = myos_server::db::now_ms() + 86_400_000;
    let sent = coach
        .send_delivery(
            client_id,
            &CreateDelivery {
                kind: DeliveryKind::Routine,
                title: "Fuerza 4 días".into(),
                content: Bytes(vec![1, 2, 3]),
                about_entity: None,
                about_id: Some(source),
                follow: true,
                deliver_at_ms: Some(later),
            },
        )
        .unwrap();
    assert!(sent.follow);
    assert!(
        client.deliveries().unwrap().is_empty(),
        "the client sees it from that day"
    );
    assert_eq!(coach.deliveries().unwrap().len(), 1);
    coach
        .send_delivery(
            client_id,
            &CreateDelivery {
                kind: DeliveryKind::Report,
                title: "Informe de progreso".into(),
                content: Bytes(
                    myos_api::report::Report {
                        version: myos_api::report::REPORT_VERSION,
                        first_day: 20_380,
                        last_day: 20_400,
                        professional_name: "Coach Ana".into(),
                        org_name: None,
                        client_name: None,
                        sections: Vec::new(),
                        comments: vec![myos_api::report::ReportComment {
                            heading: "Lo que vimos".into(),
                            body: "Buen mes.".into(),
                        }],
                    }
                    .to_bytes()
                    .unwrap(),
                ),
                about_entity: None,
                about_id: None,
                follow: false,
                deliver_at_ms: None,
            },
        )
        .unwrap();
    assert_eq!(client.deliveries().unwrap()[0].kind, DeliveryKind::Report);

    // The dashboard counts the organization's clients; trainers cannot see
    // it.
    let dashboard = coach.org_dashboard(org.id, None, 90).unwrap();
    assert_eq!(dashboard.active_clients, 1);
    let row = dashboard
        .trainers
        .iter()
        .find(|row| row.user_id == coach_id)
        .unwrap();
    assert_eq!(
        row.alerts, 1,
        "alerts of categories nobody may read are not counted"
    );
    assert_eq!(dashboard.trainers.len(), 2);
    assert_eq!(dashboard.cohorts.len(), 5);
    assert_eq!(
        dashboard.sites[0].clients, 0,
        "nobody works at the site yet"
    );
    assert_eq!(
        code(stranger.org_dashboard(org.id, None, 90)),
        ErrorCode::Forbidden
    );
    let _ = coach_id;
}
