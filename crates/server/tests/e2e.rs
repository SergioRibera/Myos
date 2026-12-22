//! Devices syncing through the real server and a throwaway `PostgreSQL`
//! cluster. Needs `initdb` / `pg_ctl` on PATH (the nix devshell has them);
//! skipped otherwise. Run with `--features dev-auth`.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::id::Id;
use myos_core::profile::{Preferences, Theme};
use myos_core::session::{SessionOrigin, SetRecord};
use myos_core::units::Mass;
use myos_core::volume::DaySpan;
use myos_server::auth::DevTokens;
use myos_server::db::reject;
use myos_server::db::{Db, DbError, DbTls};
use myos_server::http::{AppState, router};
use myos_store::{DatabaseKey, SessionDraft, Store};
use myos_sync_http::HttpTransport;
use myos_sync_wire::category::{Category, CycleAccess};
use myos_sync_wire::merge;
use myos_sync_wire::protocol::{PushBatch, PushOp, PushResult};
use myos_sync_wire::tlv::Tlv;
use uuid::Uuid;

/// A `PostgreSQL` cluster on a unix socket in a temporary directory.
struct Cluster {
    dir: PathBuf,
}

impl Cluster {
    fn start() -> Option<Self> {
        let available = Command::new("initdb").arg("--version").output().is_ok();
        if !available {
            eprintln!("skipping: initdb not on PATH");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("myos-pg-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("data");
        let ok = Command::new("initdb")
            .args([
                "-D",
                data.to_str().unwrap(),
                "-U",
                "postgres",
                "--auth=trust",
                "-E",
                "UTF8",
            ])
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "initdb failed");
        let options = format!("-k {} -c listen_addresses=''", dir.display());
        let ok = Command::new("pg_ctl")
            .args([
                "-D",
                data.to_str().unwrap(),
                "-o",
                &options,
                "-l",
                dir.join("log").to_str().unwrap(),
                "-w",
                "start",
            ])
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "pg_ctl start failed");
        let cluster = Self { dir };
        // The schema belongs to the migration role; the server runs as an
        // ordinary member of `myos_runtime`: superusers and table owners
        // escape row-level security, which these tests also check.
        cluster.psql("CREATE ROLE myos_owner LOGIN");
        cluster.psql("CREATE ROLE myos_runtime NOLOGIN");
        cluster.psql("CREATE ROLE myos_app LOGIN IN ROLE myos_runtime");
        cluster.psql("CREATE DATABASE myos OWNER myos_owner");
        Some(cluster)
    }

    fn psql(&self, sql: &str) {
        let ok = Command::new("psql")
            .args([
                "-h",
                self.dir.to_str().unwrap(),
                "-U",
                "postgres",
                "-d",
                "postgres",
                "-c",
                sql,
            ])
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "psql failed: {sql}");
    }

    /// Connection settings of the runtime role.
    fn config(&self) -> tokio_postgres::Config {
        self.config_as("myos_app")
    }

    fn config_as(&self, user: &str) -> tokio_postgres::Config {
        let mut config = tokio_postgres::Config::new();
        config.host_path(&self.dir).user(user).dbname("myos");
        config
    }

    /// Migrate as the owner, then open the runtime pool (checked).
    fn db(&self, runtime: &tokio::runtime::Runtime, connections: usize) -> Db {
        let tls = DbTls::new(None).unwrap();
        let owner = Db::new(self.config_as("myos_owner"), 1, &tls).unwrap();
        runtime.block_on(owner.migrate()).unwrap();
        let db = Db::new(self.config(), connections, &tls).unwrap();
        runtime.block_on(db.check_runtime()).unwrap();
        db
    }

    fn socket_dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        let _stopped = Command::new("pg_ctl")
            .args([
                "-D",
                self.dir.join("data").to_str().unwrap(),
                "-m",
                "immediate",
                "stop",
            ])
            .output();
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

/// Server on a random local port; returns its base URL.
fn serve(runtime: &tokio::runtime::Runtime, db: Db, tokens: DevTokens) -> String {
    let state = AppState::new(db, Arc::new(tokens), 1);
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let address = listener.local_addr().unwrap();
    runtime.spawn(async move {
        axum::serve(listener, router(state)).await.unwrap();
    });
    format!("http://{address}")
}

const ACCOUNT_KEY: [u8; 32] = [9; 32];

fn device(user: Uuid) -> Store {
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    store.attach_account(user, &ACCOUNT_KEY).unwrap();
    store
}

fn week() -> DaySpan {
    DaySpan::iso_week(date(2026, 11, 18))
}

#[test]
fn devices_sync_through_postgres() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 4);
    // Migrating twice is a no-op.
    let tls = DbTls::new(None).unwrap();
    let owner = Db::new(cluster.config_as("myos_owner"), 1, &tls).unwrap();
    runtime.block_on(owner.migrate()).unwrap();
    // The runtime role cannot migrate, and the owner is refused as runtime.
    assert!(runtime.block_on(db.migrate()).is_err());
    assert!(matches!(
        runtime.block_on(owner.check_runtime()),
        Err(DbError::UnsafeRole(_))
    ));

    let alice = Uuid::now_v7();
    let bob = Uuid::now_v7();
    let base = serve(
        &runtime,
        db.clone(),
        DevTokens::default().with("alice", alice).with("bob", bob),
    );

    let mut phone = device(alice);
    let mut tablet = device(alice);
    let mut phone_link = HttpTransport::new(&base, "alice").unwrap();
    let mut tablet_link = HttpTransport::new(&base, "alice").unwrap();

    let session = phone
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_795_000_000).unwrap(),
            day: date(2026, 11, 18),
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap();
    for kg in [80.0, 82.5, 85.0] {
        phone
            .log_set(
                session,
                &SetRecord::new(Id::generate()).with_lift(Mass::from_kg(kg).unwrap(), 8),
            )
            .unwrap();
    }
    phone
        .set_preferences(&Preferences {
            theme: Theme::Dark,
            ..Preferences::default()
        })
        .unwrap();

    let report = phone.sync_once(&mut phone_link).unwrap();
    assert_eq!(report.pushed, 5);
    let report = tablet.sync_once(&mut tablet_link).unwrap();
    assert_eq!(report.applied, 5);
    assert_eq!(
        tablet.sessions_in(week()).unwrap(),
        phone.sessions_in(week()).unwrap()
    );
    assert_eq!(tablet.preferences().unwrap().theme, Theme::Dark);

    // A retried push (same op ids) is answered from receipts, not applied twice.
    tablet.delete_session(session).unwrap();
    tablet.sync_once(&mut tablet_link).unwrap();
    phone.sync_once(&mut phone_link).unwrap();
    assert_eq!(phone.sessions_in(week()).unwrap().sessions, []);

    // Row-level security: another user sees nothing of Alice's.
    let mut stranger = device(bob);
    let mut stranger_link = HttpTransport::new(&base, "bob").unwrap();
    let report = stranger.sync_once(&mut stranger_link).unwrap();
    assert_eq!(report.applied, 0);

    // A bad token is refused.
    let mut intruder = HttpTransport::new(&base, "nobody").unwrap();
    assert!(device(alice).sync_once(&mut intruder).is_err());

    // The receipt purge runs under its own policy.
    runtime.block_on(db.purge_receipts()).unwrap();
    assert!(cluster.socket_dir().exists());
}

fn op(entity: u16, row_id: Uuid, payload: Vec<u8>) -> PushOp {
    let now = u64::try_from(myos_server::db::now_ms()).unwrap();
    PushOp {
        op_id: Uuid::now_v7(),
        entity,
        row_id,
        op: 1,
        hlc: now << 16,
        node: 1,
        payload_ver: 1,
        payload,
    }
}

fn batch(ops: Vec<PushOp>) -> PushBatch {
    PushBatch {
        device_id: Uuid::now_v7(),
        proto: 1,
        ops,
    }
}

/// Ops the server must refuse: entity and payload version out of range,
/// garbage TLV, a future field clock, a future row clock, an oversized
/// payload.
fn poison() -> Vec<PushOp> {
    let mut future_clock = Tlv::default();
    let mut clocks = std::collections::BTreeMap::new();
    clocks.insert(
        10,
        merge::FieldClock {
            hlc: u64::MAX >> 2,
            node: 1,
            hash: 0,
        },
    );
    future_clock.put_record(merge::TAG_FIELD_CLOCKS, &merge::write_clocks(&clocks));
    vec![
        op(40_000, Uuid::now_v7(), vec![]),
        PushOp {
            payload_ver: 40_000,
            ..op(2, Uuid::now_v7(), vec![])
        },
        op(2, Uuid::now_v7(), vec![0xff, 0xff]),
        op(2, Uuid::now_v7(), future_clock.encode()),
        PushOp {
            hlc: u64::MAX,
            ..op(2, Uuid::now_v7(), vec![])
        },
        op(2, Uuid::now_v7(), vec![0; 2 * 1024 * 1024]),
    ]
}

#[test]
fn server_rules_hold() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 8);
    let alice = Uuid::now_v7();
    let bob = Uuid::now_v7();
    let mut payload = Tlv::default();
    payload.put_uint(10, 5);
    let good = op(2, Uuid::now_v7(), payload.encode());
    let receipt = good.op_id;

    // A true retry is answered from the receipt; the same id with other
    // content is refused.
    let first = runtime
        .block_on(db.push(alice, &batch(vec![good.clone()])))
        .unwrap();
    let retry = runtime
        .block_on(db.push(alice, &batch(vec![good.clone()])))
        .unwrap();
    assert_eq!(first, retry);
    let reused = PushOp {
        payload: vec![],
        ..good
    };
    let replayed = runtime
        .block_on(db.push(alice, &batch(vec![reused])))
        .unwrap();
    assert_eq!(
        replayed[0].result,
        PushResult::Rejected {
            code: reject::REPLAYED
        }
    );

    // Poison inputs are refused, not stored, and do not fail the batch.
    let answers = runtime.block_on(db.push(alice, &batch(poison()))).unwrap();
    let codes: Vec<_> = answers
        .iter()
        .map(|answer| match answer.result {
            PushResult::Rejected { code } => code,
            other => panic!("accepted poison: {other:?}"),
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            reject::INVALID,
            reject::INVALID,
            reject::INVALID,
            reject::FUTURE_CLOCK,
            reject::FUTURE_CLOCK,
            reject::TOO_LARGE
        ]
    );

    // Concurrent pushes of one user to the same new row: one wins, the
    // other merges or is superseded; revisions stay unique and contiguous.
    let row = Uuid::now_v7();
    let pushes: Vec<_> = (0..8)
        .map(|value| {
            let db = db.clone();
            let mut payload = Tlv::default();
            payload.put_uint(10, value);
            let push = op(2, row, payload.encode());
            runtime.spawn(async move { db.push(alice, &batch(vec![push])).await })
        })
        .collect();
    for push in pushes {
        runtime.block_on(push).unwrap().unwrap();
    }
    let page = runtime.block_on(db.pull(alice, 0, 1000, 1)).unwrap();
    let revs: Vec<i64> = page.rows.iter().map(|row| row.server_rev).collect();
    assert!(revs.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(
        page.rows
            .iter()
            .filter(|stored| stored.row_id == row)
            .count(),
        1
    );
    assert!(!page.more);

    // Paging: `next` / `more` at the row limit.
    let first_page = runtime.block_on(db.pull(alice, 0, 1, 1)).unwrap();
    assert_eq!(first_page.rows.len(), 1);
    assert!(first_page.more);
    assert_eq!(first_page.next, first_page.rows[0].server_rev);

    runtime.block_on(check_row_level_security(&cluster, alice, bob, receipt));
    assert_eq!(runtime.block_on(db.purge_receipts()).unwrap(), 1);
}

/// Row-level security straight in SQL, as the server role; backdates the
/// receipt of `old_op` so the purge has one to delete.
async fn check_row_level_security(cluster: &Cluster, alice: Uuid, bob: Uuid, old_op: Uuid) {
    let (mut client, connection) = cluster
        .config()
        .connect(tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(connection);
    let count = |sql: &'static str| {
        let client = &client;
        async move { client.query_one(sql, &[]).await.unwrap().get::<_, i64>(0) }
    };
    assert_eq!(
        count("SELECT count(*) FROM sync_row").await,
        0,
        "no user set"
    );
    let tx = client.transaction().await.unwrap();
    tx.execute(
        "SELECT set_config('app.user_id', $1, true)",
        &[&bob.to_string()],
    )
    .await
    .unwrap();
    let seen: i64 = tx
        .query_one("SELECT count(*) FROM sync_row", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(seen, 0, "bob sees none of alice's rows");
    let forged = tx
        .execute(
            "INSERT INTO user_rev (user_id, rev) VALUES ($1, 0)",
            &[&alice],
        )
        .await;
    assert!(forged.is_err(), "WITH CHECK refuses another user's id");
    tx.rollback().await.unwrap();

    let tx = client.transaction().await.unwrap();
    tx.execute("SELECT set_config('app.maintenance', 'on', true)", &[])
        .await
        .unwrap();
    let read: i64 = tx
        .query_one("SELECT count(*) FROM push_receipt", &[])
        .await
        .unwrap()
        .get(0);
    assert!(read > 0, "maintenance reads receipts to purge them");
    let written = tx
        .execute("UPDATE push_receipt SET outcome = 1", &[])
        .await
        .unwrap();
    assert_eq!(written, 0, "maintenance never writes");
    tx.rollback().await.unwrap();

    // Purge removes old receipts only.
    let tx = client.transaction().await.unwrap();
    tx.execute(
        "SELECT set_config('app.user_id', $1, true)",
        &[&alice.to_string()],
    )
    .await
    .unwrap();
    tx.execute(
        "UPDATE push_receipt SET at = now() - interval '40 days' WHERE op_id = $1",
        &[&old_op],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn consent_is_written_only_through_the_database_functions() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 2);
    let client = Uuid::now_v7();
    let coach = Uuid::now_v7();
    let stranger = Uuid::now_v7();

    // Grants go through the functions: caller from the session, the time
    // from the database, history logged.
    let limited = runtime
        .block_on(db.grant_consent(
            client,
            coach,
            Category::Cycle,
            Some(CycleAccess::Limited),
            1,
        ))
        .unwrap();
    let wellbeing = runtime
        .block_on(db.grant_consent(client, coach, Category::Wellbeing, None, 1))
        .unwrap();
    // A cycle grant without a level, or settings, is refused.
    assert!(matches!(
        runtime.block_on(db.grant_consent(client, coach, Category::Cycle, None, 1)),
        Err(DbError::InvalidConsent)
    ));
    assert!(matches!(
        runtime.block_on(db.grant_consent(client, coach, Category::Settings, None, 1)),
        Err(DbError::InvalidConsent)
    ));
    // Nobody revokes a grant that is not theirs.
    assert!(
        runtime
            .block_on(db.revoke_consent(stranger, limited))
            .is_err()
    );

    runtime.block_on(async {
        let act = |user: Uuid| format!("SELECT set_config('app.user_id', '{user}', true)");
        let (mut pg, connection) = cluster
            .config()
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);

        // The runtime role reads grants but cannot write them or history.
        let tx = pg.transaction().await.unwrap();
        tx.batch_execute(&act(client)).await.unwrap();
        let direct = tx
            .execute(
                "INSERT INTO consent_grant
                   (id, client_id, professional_id, category, terms_version)
                 VALUES ($1, $2, $3, 1, 1)",
                &[&Uuid::now_v7(), &client, &coach],
            )
            .await;
        assert!(direct.is_err(), "no direct grant writes");
        tx.rollback().await.unwrap();
        for sql in [
            "UPDATE consent_grant SET revoked_at = now()",
            "DELETE FROM consent_event",
            "INSERT INTO consent_event (grant_id, client_id, kind, actor_id)
             SELECT id, client_id, 1, client_id FROM consent_grant",
        ] {
            let tx = pg.transaction().await.unwrap();
            tx.batch_execute(&act(client)).await.unwrap();
            assert!(tx.execute(sql, &[]).await.is_err(), "{sql}");
            tx.rollback().await.unwrap();
        }

        let count = |user: Uuid, sql: &'static str| {
            let act = act(user);
            let pg = &pg;
            async move {
                pg.batch_execute(&format!("BEGIN; {act};")).await.unwrap();
                let rows: i64 = pg.query_one(sql, &[]).await.unwrap().get(0);
                pg.batch_execute("COMMIT").await.unwrap();
                rows
            }
        };
        assert_eq!(count(coach, "SELECT count(*) FROM consent_grant").await, 2);
        assert_eq!(
            count(stranger, "SELECT count(*) FROM consent_grant").await,
            0
        );
        assert_eq!(
            count(client, "SELECT count(*) FROM consent_event").await,
            2,
            "one event per grant"
        );

        // Limited cycle access reads `cycle_status` (30) only.
        let readable = |entity: i16, category: i16, access: Option<i16>| {
            let pg = &pg;
            async move {
                let value: Option<bool> = pg
                    .query_one(
                        "SELECT entity_readable($1, $2, $3)",
                        &[&entity, &category, &access],
                    )
                    .await
                    .unwrap()
                    .get(0);
                value.unwrap_or(false)
            }
        };
        assert!(readable(30, 5, Some(1)).await);
        assert!(!readable(29, 5, Some(1)).await);
        assert!(readable(29, 5, Some(2)).await);
        assert!(readable(25, 4, None).await);
        assert!(!readable(25, 5, Some(2)).await);
        assert!(!readable(5, 6, None).await);
        assert!(!readable(30, 5, None).await);
    });

    // The professional ends one grant; a revoked grant is frozen, even for
    // the table owner, and history cannot be rewritten by it either.
    runtime
        .block_on(db.revoke_consent(coach, wellbeing))
        .unwrap();
    assert!(
        runtime
            .block_on(db.revoke_consent(client, wellbeing))
            .is_err()
    );
    runtime.block_on(async {
        let (mut owner, connection) = cluster
            .config_as("myos_owner")
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        for sql in [
            "UPDATE consent_grant SET revoked_at = NULL WHERE revoked_at IS NOT NULL",
            "UPDATE consent_grant SET category = 1",
            "DELETE FROM consent_grant",
            "UPDATE consent_event SET kind = 1",
            "DELETE FROM consent_event",
            "TRUNCATE consent_event",
        ] {
            let tx = owner.transaction().await.unwrap();
            tx.execute(
                "SELECT set_config('app.user_id', $1, true)",
                &[&client.to_string()],
            )
            .await
            .unwrap();
            // Refused by a trigger, or no row visible to change.
            if let Ok(changed) = tx.execute(sql, &[]).await {
                assert_eq!(changed, 0, "{sql}");
            }
            tx.rollback().await.unwrap();
        }
    });

    // Account erasure ends the grants the user still had.
    runtime.block_on(db.erase_account(client)).unwrap();
    assert!(
        runtime
            .block_on(db.revoke_consent(client, limited))
            .is_err()
    );
}

/// A per-field payload: `fields` written at `hlc` by node 1.
fn per_field(fields: &[(u16, &[u8])], hlc: u64) -> Tlv {
    let mut payload = Tlv::default();
    for (tag, value) in fields {
        payload.put_bytes(*tag, value);
    }
    let known: Vec<u16> = fields.iter().map(|(tag, _)| *tag).collect();
    let clocks = merge::restamp(&payload, &std::collections::BTreeMap::new(), hlc, 1, &known);
    payload.put_record(merge::TAG_FIELD_CLOCKS, &merge::write_clocks(&clocks));
    payload
}

#[test]
fn tombstones_are_stored_without_data_and_merges_stay_bounded() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 2);
    let alice = Uuid::now_v7();
    let now = u64::try_from(myos_server::db::now_ms()).unwrap() << 16;

    // A tombstone pushed with its whole row is stored as `deleted_at` only.
    let row = Uuid::now_v7();
    let mut live = Tlv::default();
    live.put_uint(10, 80_000).put_text(11, "secret note");
    runtime
        .block_on(db.push(alice, &batch(vec![op(2, row, live.encode())])))
        .unwrap();
    let mut whole = live.clone();
    whole.put_int(merge::TAG_DELETED_AT, 1_795_000_000_000);
    let delete = PushOp {
        op: 2,
        hlc: now + 1,
        ..op(2, row, whole.encode())
    };
    runtime
        .block_on(db.push(alice, &batch(vec![delete])))
        .unwrap();
    let page = runtime.block_on(db.pull(alice, 0, 1000, 1)).unwrap();
    let stored = Tlv::decode(&page.rows[0].payload, 1 << 20).unwrap();
    assert_eq!(stored.tags().collect::<Vec<_>>(), [merge::TAG_DELETED_AT]);

    // Two per-field writes that each fit but together do not: the merge is
    // refused instead of storing a row no later merge could read.
    let big = vec![7_u8; 700 * 1024];
    let row = Uuid::now_v7();
    let first = op(1, row, per_field(&[(10, &big)], now).encode());
    let second = PushOp {
        hlc: now + 2,
        ..op(1, row, per_field(&[(11, &big)], now + 2).encode())
    };
    let answers = runtime
        .block_on(db.push(alice, &batch(vec![first, second])))
        .unwrap();
    assert!(matches!(answers[0].result, PushResult::Applied { .. }));
    assert_eq!(
        answers[1].result,
        PushResult::Rejected {
            code: reject::TOO_LARGE
        }
    );
}

#[test]
fn erasure_reaches_every_device_and_the_server() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 4);
    let alice = Uuid::now_v7();
    let base = serve(
        &runtime,
        db.clone(),
        DevTokens::default().with("alice", alice),
    );
    let mut phone = device(alice);
    let mut tablet = device(alice);
    let mut phone_link = HttpTransport::new(&base, "alice").unwrap();
    let mut tablet_link = HttpTransport::new(&base, "alice").unwrap();
    let session = phone
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_795_000_000).unwrap(),
            day: date(2026, 11, 18),
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap();
    phone
        .log_set(
            session,
            &SetRecord::new(Id::generate()).with_lift(Mass::from_kg(80.0).unwrap(), 8),
        )
        .unwrap();
    phone
        .set_preferences(&Preferences {
            theme: Theme::Dark,
            ..Preferences::default()
        })
        .unwrap();
    phone.sync_once(&mut phone_link).unwrap();
    tablet.sync_once(&mut tablet_link).unwrap();

    // Training is erased on the server: rows become tombstones without
    // data, devices drop their copies, settings stay.
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();
    let status = agent
        .post(format!("{base}/v1/erase?category=1"))
        .header("Authorization", "Bearer alice")
        .send_empty()
        .unwrap()
        .status()
        .as_u16();
    assert_eq!(status, 204);
    let page = runtime.block_on(db.pull(alice, 0, 1000, 1)).unwrap();
    for row in &page.rows {
        let payload = Tlv::decode(&row.payload, 1 << 20).unwrap();
        if row.entity == 5 {
            assert!(!payload.contains(merge::TAG_DELETED_AT));
        } else {
            assert!(merge::is_scrubbed(&payload).unwrap());
            assert!(payload.contains(merge::TAG_DELETED_AT));
        }
    }
    phone.sync_once(&mut phone_link).unwrap();
    tablet.sync_once(&mut tablet_link).unwrap();
    assert_eq!(phone.sessions_in(week()).unwrap().sessions, []);
    assert_eq!(tablet.sessions_in(week()).unwrap().sessions, []);
    assert_eq!(tablet.preferences().unwrap().theme, Theme::Dark);

    // The account goes: nothing is left to pull.
    let status = agent
        .delete(format!("{base}/v1/account"))
        .header("Authorization", "Bearer alice")
        .call()
        .unwrap()
        .status()
        .as_u16();
    assert_eq!(status, 204);
    assert_eq!(
        runtime.block_on(db.pull(alice, 0, 1000, 1)).unwrap().rows,
        []
    );
    // An unknown category is refused.
    let status = agent
        .post(format!("{base}/v1/erase?category=99"))
        .header("Authorization", "Bearer alice")
        .send_empty()
        .unwrap()
        .status()
        .as_u16();
    assert_eq!(status, 400);
}

#[test]
fn unauthenticated_requests_are_refused_before_their_body() {
    use std::io::{Read as _, Write as _};
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 2);
    let base = serve(&runtime, db, DevTokens::default());
    let address = base.trim_start_matches("http://");
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    // Announces a large body and never sends it.
    write!(
        stream,
        "POST /v1/push HTTP/1.1\r\nHost: {address}\r\nContent-Length: 4000000\r\n\r\n"
    )
    .unwrap();
    let mut answer = [0_u8; 12];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1 401");
}
