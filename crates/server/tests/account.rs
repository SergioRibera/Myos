//! Account lifecycle end to end: bootstrap, deletion with a grace period
//! (frozen writes, cancel, purge, `410`), export, the tombstone horizon and
//! migration checksums.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use common::{Cluster, Server, code, status};
use myos_api::summary::PublishSummary;
use myos_api::{ErrorCode, Secret};
use myos_server::auth::DevTokens;
use myos_server::db::{Db, DbError, DbTls};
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

fn batch(ops: Vec<PushOp>) -> PushBatch {
    PushBatch {
        device_id: Uuid::now_v7(),
        proto: 1,
        ops,
    }
}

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

#[test]
fn deletion_freezes_writes_can_be_cancelled_and_purges_after_grace() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (mut client, signed) = server.google("leaving");
    let user = signed.account.user_id;
    let summary = PublishSummary {
        week_first_day: None,
        goal: None,
        adherence_weeks: Vec::new(),
        map: Vec::new(),
        kinds: Vec::new(),
        last_session_day: Some(20_400),
        week_adherence_bp: Some(5_000),
        alerts: vec![],
    };
    client.publish_summary(&summary).unwrap();
    let mut row = Tlv::default();
    row.put_int(12, 20_400);
    server
        .runtime
        .block_on(
            server
                .db
                .push(user, &batch(vec![op(1, Uuid::now_v7(), 1, &row)])),
        )
        .unwrap();

    // Requested: writes freeze, reads and the export keep working.
    let scheduled = client.schedule_deletion().unwrap();
    let thirty_days = 30 * 24 * 3600 * 1000;
    assert!((scheduled.due_at_ms - myos_server::db::now_ms() - thirty_days).abs() < 60_000);
    assert_eq!(
        code(client.publish_summary(&summary)),
        ErrorCode::DeletionPending
    );
    assert_eq!(status(client.publish_summary(&summary)), 423);
    assert_eq!(
        client.account().unwrap().deletion_due_at_ms,
        Some(scheduled.due_at_ms)
    );
    let export = client.export().unwrap();
    assert_eq!(export.synced_rows, 1);
    assert_eq!(export.identities.len(), 1);
    // Asking again keeps the date; cancelling unfreezes.
    assert_eq!(client.schedule_deletion().unwrap(), scheduled);
    client.cancel_deletion().unwrap();
    client.publish_summary(&summary).unwrap();
    assert_eq!(code(client.cancel_deletion()), ErrorCode::NotFound);

    // Requested again, the grace period passes, the job purges.
    client.schedule_deletion().unwrap();
    superuser(
        &server,
        &format!(
            "UPDATE account SET deletion_due_at = now() - interval '1 second' WHERE user_id = '{user}'"
        ),
    );
    let report = server.runtime.block_on(server.db.run_jobs(400)).unwrap();
    assert_eq!(report.accounts_purged, 1);
    // Running again does nothing more.
    let report = server.runtime.block_on(server.db.run_jobs(400)).unwrap();
    assert_eq!(report.accounts_purged, 0);
    // Every device is told the account is gone, refresh included.
    assert_eq!(code(client.account()), ErrorCode::AccountDeleted);
    assert_eq!(status(client.account()), 410);
    assert_eq!(
        code(client.refresh(&signed.tokens.refresh_token)),
        ErrorCode::AccountDeleted
    );
    let page = server
        .runtime
        .block_on(server.db.pull(user, 0, 100, 1))
        .unwrap();
    assert_eq!(page.rows, []);
    // Nothing identifying stays: the identity is gone, so the same Google
    // account signs up afresh.
    let (_, again) = server.google("leaving");
    assert!(again.created);
    assert_ne!(again.account.user_id, user);
}

#[test]
fn development_tokens_of_a_deleted_account_get_410() {
    let user = Uuid::now_v7();
    let Some(server) = Server::start(DevTokens::default().with("dev", user)) else {
        return;
    };
    let client = server.dev("dev");
    assert_eq!(client.account().unwrap().user_id, user);
    server
        .runtime
        .block_on(server.db.purge_account(user))
        .unwrap();
    assert_eq!(status(client.account()), 410);
    let mut transport = myos_sync_http::HttpTransport::new(&server.base, "dev").unwrap();
    let pulled = myos_store::Transport::pull(&mut transport, 1, 0, 10);
    assert!(matches!(
        pulled,
        Err(myos_sync_http::HttpError::AccountDeleted)
    ));
}

#[test]
fn old_tombstones_are_purged_and_raise_the_horizon() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let user = Uuid::now_v7();
    let db = &server.db;
    let live = Uuid::now_v7();
    let gone = Uuid::now_v7();
    let mut row = Tlv::default();
    row.put_int(12, 20_000);
    server
        .runtime
        .block_on(db.push(
            user,
            &batch(vec![op(1, live, 1, &row), op(1, gone, 1, &row)]),
        ))
        .unwrap();
    let mut tombstone = Tlv::default();
    tombstone.put_int(1, myos_server::db::now_ms());
    server
        .runtime
        .block_on(db.push(user, &batch(vec![op(1, gone, 2, &tombstone)])))
        .unwrap();
    let cursor = server
        .runtime
        .block_on(db.pull(user, 0, 1, 1))
        .unwrap()
        .next;
    // Recent tombstones stay.
    assert_eq!(server.runtime.block_on(db.purge_tombstones(30)).unwrap(), 0);
    superuser(
        &server,
        "UPDATE sync_row SET received_at = now() - interval '40 days' WHERE deleted",
    );
    assert_eq!(server.runtime.block_on(db.purge_tombstones(30)).unwrap(), 1);
    // A device whose cursor is below the horizon gets no rows and the
    // horizon; from 0 it gets the live rows.
    let below = server
        .runtime
        .block_on(db.pull(user, cursor, 100, 1))
        .unwrap();
    assert_eq!(below.rows, []);
    assert!(below.horizon > cursor);
    let fresh = server.runtime.block_on(db.pull(user, 0, 100, 1)).unwrap();
    assert_eq!(fresh.rows.len(), 1);
    assert_eq!(fresh.rows[0].row_id, live);
    let above = server
        .runtime
        .block_on(db.pull(user, below.horizon, 100, 1))
        .unwrap();
    assert_eq!(above.rows, []);
}

#[test]
fn a_changed_migration_stops_the_server() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let db = cluster.db(&runtime, 1);
    cluster.psql_on(
        "myos",
        "UPDATE schema_version SET checksum = '\\x00' WHERE version = 2",
    );
    assert!(matches!(
        runtime.block_on(db.check_runtime()),
        Err(DbError::ChangedMigration { version: 2 })
    ));
    let tls = DbTls::new(None).unwrap();
    let owner = Db::new(cluster.config_as("myos_owner"), 1, &tls).unwrap();
    assert!(matches!(
        runtime.block_on(owner.migrate()),
        Err(DbError::ChangedMigration { version: 2 })
    ));
    // Migrations applied before checksums existed get theirs recorded by
    // the migration role, then the runtime accepts them.
    cluster.psql_on("myos", "UPDATE schema_version SET checksum = NULL");
    assert!(matches!(
        runtime.block_on(db.check_runtime()),
        Err(DbError::ChangedMigration { .. })
    ));
    runtime.block_on(owner.migrate()).unwrap();
    runtime.block_on(db.check_runtime()).unwrap();
}

#[test]
fn an_unknown_token_cannot_read_anything() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let mut client = server.client();
    client.set_access_token(&Secret("a-guess".into()));
    assert_eq!(code(client.account()), ErrorCode::Unauthorized);
    assert_eq!(code(client.export()), ErrorCode::Unauthorized);
}

#[test]
fn every_user_data_table_forces_row_level_security() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _db = cluster.db(&runtime, 1);
    runtime.block_on(async {
        let (pg, connection) = cluster
            .config_as("postgres")
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        // Reference tables hold no user data.
        let reference = [
            "schema_version",
            "data_category",
            "entity_category",
            "entity_dating",
        ];
        let rows = pg
            .query(
                "SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity,
                        (SELECT count(*) FROM pg_policy p WHERE p.polrelid = c.oid),
                        pg_get_userbyid(c.relowner)
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
                 WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p')",
                &[],
            )
            .await
            .unwrap();
        assert!(rows.len() > 20);
        for row in &rows {
            let name: String = row.get(0);
            let owner: String = row.get(4);
            assert_eq!(owner, "myos_owner", "{name}: owned by the migration role");
            if reference.contains(&name.as_str()) {
                continue;
            }
            let (enabled, forced, policies): (bool, bool, i64) =
                (row.get(1), row.get(2), row.get(3));
            assert!(enabled && forced, "{name}: row-level security forced");
            assert!(policies > 0, "{name}: has policies");
        }
    });
}
