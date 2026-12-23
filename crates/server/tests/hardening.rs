//! Database-side hardening end to end: jobs that keep going past a broken
//! account, what a purge clears in others' rows, the storage quota, the
//! data epoch, the worker lease, column grants and schema privileges. Run
//! with `--features dev-auth`.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::time::Duration;

use common::Server;
use myos_api::links::{AcceptLink, CreateClientInvite, GrantRequest};
use myos_api::{CycleLevel, GrantCategory};
use myos_server::auth::DevTokens;
use myos_server::db::{Quota, reject};
use myos_sync_wire::protocol::{PushBatch, PushOp, PushResult};
use myos_sync_wire::tlv::Tlv;
use uuid::Uuid;

/// Run `sql` as the superuser on the `myos` database.
fn superuser(server: &Server, sql: &str) {
    server.runtime.block_on(async {
        let (pg, connection) = server
            .cluster
            .config_as("postgres")
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        pg.batch_execute(sql).await.unwrap();
    });
}

/// Run `sql` as the runtime role acting for `user`; the error's SQLSTATE.
fn as_runtime(server: &Server, user: Uuid, sql: &str) -> Result<(), String> {
    let config = server.cluster.config();
    server.runtime.block_on(async move {
        let (pg, connection) = config.connect(tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        pg.batch_execute(&format!("SET app.user_id = '{user}'"))
            .await
            .unwrap();
        pg.batch_execute(sql).await.map_err(|error| {
            error
                .code()
                .map_or_else(|| "none".to_owned(), |code| code.code().to_owned())
        })
    })
}

fn op(entity: u16, row_id: Uuid, bytes: usize) -> PushOp {
    let now = u64::try_from(myos_server::db::now_ms()).unwrap();
    let mut payload = Tlv::default();
    payload.put_bytes(100, &vec![7; bytes]);
    PushOp {
        op_id: Uuid::now_v7(),
        entity,
        row_id,
        op: 1,
        hlc: now << 16,
        node: 1,
        payload_ver: 1,
        payload: payload.encode(),
    }
}

fn batch(ops: Vec<PushOp>) -> PushBatch {
    PushBatch {
        device_id: Uuid::now_v7(),
        proto: 1,
        ops,
    }
}

fn due_now(server: &Server, user: Uuid) {
    superuser(
        server,
        &format!(
            "UPDATE account SET deletion_requested_at = now(),
               deletion_due_at = now() - interval '1 second' WHERE user_id = '{user}'"
        ),
    );
}

#[test]
fn a_purge_that_fails_waits_and_never_holds_up_the_others() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (_, broken) = server.google("broken");
    let (_, fine) = server.google("fine");
    let broken = broken.account.user_id;
    let fine = fine.account.user_id;
    due_now(&server, broken);
    due_now(&server, fine);
    // The broken account's purge fails inside its transaction.
    superuser(
        &server,
        &format!(
            "CREATE FUNCTION break_purge() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
               IF NEW.user_id = '{broken}' AND NEW.deleted_at IS NOT NULL THEN
                 RAISE EXCEPTION 'broken';
               END IF;
               RETURN NEW;
             END $$;
             CREATE TRIGGER break_purge BEFORE UPDATE ON account
               FOR EACH ROW EXECUTE FUNCTION break_purge();"
        ),
    );
    let report = server.runtime.block_on(server.db.run_jobs(400));
    assert_eq!(report.accounts_purged, 1);
    assert_eq!(report.purges_failed, 1);
    assert_eq!(report.failed_jobs, 0, "the other jobs ran");
    assert_eq!(
        server.cluster.scalar(&format!(
            "SELECT deleted_at IS NOT NULL FROM account WHERE user_id = '{fine}'"
        )),
        "t"
    );
    assert_eq!(
        server.cluster.scalar(&format!(
            "SELECT failures || ' ' || (retry_at > now()) FROM purge_retry WHERE user_id = '{broken}'"
        )),
        "1 true"
    );
    // Not retried before its time.
    let report = server.runtime.block_on(server.db.run_jobs(400));
    assert_eq!(report.purges_failed, 0);
    // Fixed, and its time comes: purged, the retry record goes.
    superuser(
        &server,
        "DROP TRIGGER break_purge ON account; UPDATE purge_retry SET retry_at = now();",
    );
    let report = server.runtime.block_on(server.db.run_jobs(400));
    assert_eq!(report.accounts_purged, 1);
    assert_eq!(
        server.cluster.scalar("SELECT count(*) FROM purge_retry"),
        "0"
    );
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn a_purge_clears_what_others_keep_about_the_account() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (coach, coach_id) = server.professional("coach-sub", "Coach Ana");
    let (client, signed) = server.google("leaving-client");
    let client_id = signed.account.user_id;
    let invite = coach
        .create_client_invite(&CreateClientInvite {
            org_id: None,
            categories: vec![GrantCategory::Training],
            cycle_level: None,
            expires_in_hours: 24,
        })
        .unwrap();
    client
        .accept_link(&AcceptLink {
            client_name: Some("Sofía Pérez".into()),
            token: invite.token,
            grants: vec![GrantRequest {
                category: GrantCategory::Training,
                cycle_level: None::<CycleLevel>,
                data_from_day: None,
                expires_at_ms: None,
            }],
            terms_version: 1,
        })
        .unwrap();
    let link: String = server.cluster.scalar(&format!(
        "SELECT id FROM client_link WHERE client_id = '{client_id}'"
    ));
    // What the professional's side keeps about this client.
    superuser(
        &server,
        &format!(
            "UPDATE client_invite SET suggested_name = 'Sofi' WHERE link_id = '{link}';
             INSERT INTO alert_resolution (professional_id, client_id, kind)
               VALUES ('{coach_id}', '{client_id}', 1);
             INSERT INTO alert_response (professional_id, client_id, kind, raised_at)
               VALUES ('{coach_id}', '{client_id}', 1, now() - interval '1 hour');
             INSERT INTO access_request (id, link_id, category)
               VALUES ('{}', '{link}', 2);",
            Uuid::now_v7()
        ),
    );
    // The client also owns an organization with a colleague, and another
    // organization alone.
    let (shared, alone) = (Uuid::now_v7(), Uuid::now_v7());
    let (_, colleague) = server.google("colleague");
    let colleague = colleague.account.user_id;
    superuser(
        &server,
        &format!(
            "INSERT INTO organization (id, name, seat_limit, client_limit, created_by)
               VALUES ('{shared}', 'Gym Together', 5, 50, '{client_id}'),
                      ('{alone}', 'Sofía Training', 5, 50, '{client_id}');
             INSERT INTO org_member (org_id, user_id, role) VALUES
               ('{shared}', '{client_id}', 1), ('{shared}', '{colleague}', 3),
               ('{alone}', '{client_id}', 1);
             INSERT INTO org_site (id, org_id, name, address)
               VALUES ('{}', '{alone}', 'Home studio', 'Calle Falsa 123');",
            Uuid::now_v7()
        ),
    );
    server
        .runtime
        .block_on(server.db.purge_account(client_id))
        .unwrap();
    let scalar = |sql: &str| server.cluster.scalar(sql);
    assert_eq!(
        scalar(&format!(
            "SELECT coalesce(client_name, 'none') FROM client_link WHERE id = '{link}'"
        )),
        "none"
    );
    assert_eq!(
        scalar(&format!(
            "SELECT coalesce(suggested_name, 'none') FROM client_invite WHERE link_id = '{link}'"
        )),
        "none"
    );
    for table in ["alert_resolution", "alert_response"] {
        assert_eq!(
            scalar(&format!(
                "SELECT count(*) FROM {table} WHERE client_id = '{client_id}'"
            )),
            "0",
            "{table}"
        );
    }
    assert_eq!(
        scalar(&format!(
            "SELECT count(*) FROM access_request WHERE link_id = '{link}'"
        )),
        "0"
    );
    assert_eq!(
        scalar(&format!(
            "SELECT count(*) FROM auth_session WHERE user_id = '{client_id}'
               AND device_id <> '00000000-0000-0000-0000-000000000000'"
        )),
        "0",
        "device ids are scrubbed"
    );
    // The colleague now owns the shared organization; the lone one is
    // nameless and its site gone.
    assert_eq!(
        scalar(&format!(
            "SELECT role FROM org_member WHERE org_id = '{shared}' AND user_id = '{colleague}'"
        )),
        "1"
    );
    assert_eq!(
        scalar(&format!(
            "SELECT count(*) FROM org_member WHERE user_id = '{client_id}' AND removed_at IS NULL"
        )),
        "0"
    );
    assert_eq!(
        scalar(&format!(
            "SELECT name FROM organization WHERE id = '{shared}'"
        )),
        "Gym Together"
    );
    assert_eq!(
        scalar(&format!(
            "SELECT name || coalesce(address, '') || (deleted_at IS NOT NULL)
             FROM org_site WHERE org_id = '{alone}'"
        )),
        "-true"
    );
    assert_eq!(
        scalar(&format!(
            "SELECT name FROM organization WHERE id = '{alone}'"
        )),
        "-"
    );
    // Nobody else may run it.
    let (_, stranger) = server.google("stranger");
    assert_eq!(
        as_runtime(
            &server,
            stranger.account.user_id,
            &format!("SELECT purge_user_refs('{coach_id}')")
        ),
        Err("42501".to_owned())
    );
}

#[test]
fn pushes_past_the_quota_are_refused_but_deletes_pass() {
    let user = Uuid::now_v7();
    let Some(server) = Server::start(DevTokens::default().with("dev", user)) else {
        return;
    };
    let db = server.db.clone().with_quota(Quota {
        rows: 3,
        bytes: 10_000,
    });
    let push = |ops: Vec<PushOp>| server.runtime.block_on(db.push(user, &batch(ops))).unwrap();
    let rows: Vec<Uuid> = (0..4).map(|_| Uuid::now_v7()).collect();
    let outcomes = push(rows.iter().map(|row| op(1, *row, 1000)).collect());
    let results: Vec<PushResult> = outcomes.iter().map(|outcome| outcome.result).collect();
    assert!(matches!(results[0], PushResult::Applied { .. }));
    assert!(matches!(results[2], PushResult::Applied { .. }));
    assert_eq!(
        results[3],
        PushResult::Rejected {
            code: reject::QUOTA
        },
        "a fourth row is over the row quota"
    );
    // Growing a row past the byte quota is refused, shrinking passes.
    let grown = push(vec![op(1, rows[0], 9000)]);
    assert_eq!(
        grown[0].result,
        PushResult::Rejected {
            code: reject::QUOTA
        }
    );
    let shrunk = push(vec![op(1, rows[0], 10)]);
    assert!(matches!(shrunk[0].result, PushResult::Applied { .. }));
    // The counters follow every change, purges included.
    let usage = || {
        server.cluster.scalar(&format!(
            "SELECT row_count || ' ' || (payload_bytes = (SELECT sum(octet_length(payload))
               FROM sync_row WHERE user_id = '{user}')) FROM user_rev WHERE user_id = '{user}'"
        ))
    };
    assert_eq!(usage(), "3 true");
    // A refused op is not remembered: retried after space is freed, it passes.
    let retry = &outcomes[3];
    superuser(
        &server,
        &format!(
            "DELETE FROM sync_row WHERE user_id = '{user}' AND row_id = '{}'",
            rows[1]
        ),
    );
    assert_eq!(usage(), "2 true");
    let again = server
        .runtime
        .block_on(db.push(
            user,
            &batch(vec![PushOp {
                op_id: retry.op_id,
                ..op(1, rows[3], 1000)
            }]),
        ))
        .unwrap();
    assert!(matches!(again[0].result, PushResult::Applied { .. }));
}

#[test]
fn sync_answers_carry_the_epoch_and_flag_cursors_from_the_future() {
    let user = Uuid::now_v7();
    let Some(server) = Server::start(DevTokens::default().with("dev", user)) else {
        return;
    };
    server.dev("dev").account().unwrap();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    let pull = |after: i64| {
        agent
            .get(&format!("{}/v1/pull?after={after}", server.base))
            .header("Authorization", "Bearer dev")
            .call()
            .unwrap()
    };
    let first = pull(0);
    assert_eq!(first.status().as_u16(), 200);
    let epoch = first.headers()[myos_api::EPOCH_HEADER]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(Uuid::parse_str(&epoch).is_ok());
    assert!(first.headers().get(myos_api::CURSOR_AHEAD_HEADER).is_none());
    // The device saw revision 40; the server only has 0 (a restore).
    let ahead = pull(40);
    assert_eq!(
        ahead.headers()[myos_api::CURSOR_AHEAD_HEADER]
            .to_str()
            .unwrap(),
        "0"
    );
    // The operator rotates the epoch after the restore.
    let owner = myos_server::db::Db::new(
        server.cluster.config_as("myos_owner"),
        1,
        &myos_server::db::DbTls::new(None).unwrap(),
    )
    .unwrap();
    let rotated = server.runtime.block_on(owner.rotate_epoch()).unwrap();
    let after = pull(0);
    assert_eq!(
        after.headers()[myos_api::EPOCH_HEADER].to_str().unwrap(),
        rotated.to_string()
    );
    assert_ne!(rotated.to_string(), epoch);
    // The runtime role cannot rotate it.
    assert!(server.runtime.block_on(server.db.rotate_epoch()).is_err());
}

#[test]
fn one_worker_lease_holder_at_a_time() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let take = |holder: Uuid, seconds: i64| {
        server
            .runtime
            .block_on(server.db.take_lease("strava", holder, seconds))
            .unwrap()
    };
    assert!(take(a, 60));
    assert!(!take(b, 60), "held by another instance");
    assert!(take(a, 60), "the holder renews");
    superuser(
        &server,
        "UPDATE worker_lease SET until = now() - interval '1 second'",
    );
    assert!(take(b, 60), "an expired lease is taken over");
    assert!(!take(a, 60));
}

#[test]
fn the_runtime_writes_only_the_columns_it_needs_and_creates_nothing() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (coach, coach_id) = server.professional("admin-sub", "Coach Admin");
    let org = coach
        .create_org(&myos_api::orgs::CreateOrganization { name: "Gym".into() })
        .unwrap();
    let org_id = org.id;
    // An admin renames, but cannot raise the organization's limits.
    assert_eq!(
        as_runtime(
            &server,
            coach_id,
            &format!("UPDATE organization SET name = 'Gym 2' WHERE id = '{org_id}'")
        ),
        Ok(())
    );
    assert_eq!(
        as_runtime(
            &server,
            coach_id,
            &format!("UPDATE organization SET seat_limit = 100000 WHERE id = '{org_id}'")
        ),
        Err("42501".to_owned())
    );
    // A professional revokes an invitation, but cannot rewrite it.
    let invite = coach
        .create_client_invite(&CreateClientInvite {
            org_id: None,
            categories: vec![GrantCategory::Training],
            cycle_level: None,
            expires_in_hours: 24,
        })
        .unwrap();
    let invite_id = invite.id;
    for column in [
        "expires_at = now() + interval '10 years'",
        "categories = ARRAY[1,2,3,4]::smallint[]",
        "used_at = now()",
    ] {
        assert_eq!(
            as_runtime(
                &server,
                coach_id,
                &format!("UPDATE client_invite SET {column} WHERE id = '{invite_id}'")
            ),
            Err("42501".to_owned()),
            "{column}"
        );
    }
    assert_eq!(
        as_runtime(
            &server,
            coach_id,
            &format!("UPDATE client_invite SET revoked_at = now() WHERE id = '{invite_id}'")
        ),
        Ok(())
    );
    // Nothing new can be created in the schema by the runtime role.
    assert_eq!(
        as_runtime(&server, coach_id, "CREATE TABLE sneaky (id int)"),
        Err("42501".to_owned())
    );
}
