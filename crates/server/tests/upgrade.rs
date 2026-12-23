//! Upgrades of a database that holds data: for every schema version N
//! from 1, migrate a fresh database step by step to N writing the rows a
//! live server would have written at each version (accounts, sessions,
//! sync rows, links, grants, summaries, push targets…), then migrate to
//! the newest version in one go and check the backfills and that the
//! runtime still reads and writes those rows. Run with `--features
//! dev-auth`.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use common::Cluster;
use myos_server::db::{Access, Db, DbTls, SCHEMA_VERSION};
use myos_server::secret::{Token, hex};
use myos_sync_wire::protocol::{PushBatch, PushOp, PushResult};
use myos_sync_wire::tlv::Tlv;
use uuid::{Uuid, uuid};

/// The client (account A).
const CLIENT: Uuid = uuid!("0190e7a0-0000-7000-8000-00000000000a");
/// The professional (account P).
const PRO: Uuid = uuid!("0190e7a0-0000-7000-8000-00000000000b");
/// The client's session.
const SESSION: Uuid = uuid!("0190e7a0-0000-7000-8000-0000000000c1");
/// The access token of that session.
const ACCESS: &str = "upgrade-test-access-token";
/// The organization.
const ORG: Uuid = uuid!("0190e7a0-0000-7000-8000-0000000000d1");
/// The link between the client and the professional.
const LINK: Uuid = uuid!("0190e7a0-0000-7000-8000-0000000000e1");

/// SHA-256 of `text` as a SQL bytea literal.
fn hash_literal(text: &str) -> String {
    format!("'\\x{}'::bytea", hex(&Token::hash_of(text)))
}

/// Rows a server of `version` writes, in that version's schema. Run as
/// the superuser (as the server's definer functions and the runtime role
/// would have written them; row-level security does not hide them from a
/// migration's point of view either way).
#[expect(
    clippy::too_many_lines,
    reason = "one arm per schema version: the rows of each read best side by side"
)]
fn seed(version: usize) -> String {
    let access = hash_literal(ACCESS);
    let refresh = hash_literal("upgrade-test-refresh-token");
    let used = hash_literal("upgrade-test-used-refresh");
    let key = hash_literal("account-key");
    let mac = hash_literal("code-mac");
    let email = hash_literal("client@example.com");
    let nonce = hash_literal("nonce");
    let org_invite = hash_literal("org-invite");
    let client_invite = hash_literal("client-invite");
    let share = hash_literal("share");
    let code = hash_literal("invite-code");
    let token = "'\\x0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f'::bytea";
    let p256dh = format!("'\\x04{}'::bytea", "11".repeat(64));
    let auth = format!("'\\x{}'::bytea", "22".repeat(16));
    match version {
        1 => format!(
            "INSERT INTO user_rev (user_id, rev) VALUES ('{CLIENT}', 4), ('{PRO}', 1);
             INSERT INTO sync_row (user_id, entity, row_id, op, hlc, node, rev, payload_ver, payload)
             VALUES ('{CLIENT}', 1, gen_random_uuid(), 1, 1000, 7, 1, 1, '\\x0a0b0c'),
                    ('{CLIENT}', 3, gen_random_uuid(), 1, 1001, 7, 2, 1, '\\x0d0e'),
                    ('{CLIENT}', 5, gen_random_uuid(), 2, 1002, 7, 3, 1, '\\x0f'),
                    ('{CLIENT}', 1, gen_random_uuid(), 1, 1003, 7, 4, 1, repeat('x', 300)::bytea),
                    ('{PRO}', 5, gen_random_uuid(), 1, 2000, 9, 1, 1, '\\x01');
             INSERT INTO push_receipt (user_id, op_id, outcome, rev, digest)
             VALUES ('{CLIENT}', gen_random_uuid(), 1, 1, 42);"
        ),
        2 => format!(
            "INSERT INTO consent_grant (id, client_id, professional_id, category, terms_version)
             VALUES ('0190e7a0-0000-7000-8000-0000000000f1', '{CLIENT}', '{PRO}', 1, 1);
             INSERT INTO consent_event (grant_id, client_id, kind, actor_id)
             VALUES ('0190e7a0-0000-7000-8000-0000000000f1', '{CLIENT}', 1, '{CLIENT}');"
        ),
        4 => format!(
            "INSERT INTO account (user_id, account_key, created_at)
             VALUES ('{CLIENT}', {key}, now() - interval '30 days'),
                    ('{PRO}', {key}, now() - interval '20 days');
             INSERT INTO identity (id, user_id, kind, subject)
             VALUES (gen_random_uuid(), '{CLIENT}', 1, 'google-client'),
                    (gen_random_uuid(), '{PRO}', 3, 'pro-mail-hash');
             INSERT INTO auth_session (id, user_id, device_id, device_name, platform, created_at,
                                       access_hash, access_expires_at, refresh_hash,
                                       refresh_expires_at)
             VALUES ('{SESSION}', '{CLIENT}', gen_random_uuid(), 'Phone', 1,
                     now() - interval '3 days', {access}, now() + interval '1 hour', {refresh},
                     now() + interval '30 days');
             INSERT INTO auth_session (id, user_id, device_id, platform, created_at, revoked_at,
                                       revoke_reason, access_hash, access_expires_at,
                                       refresh_hash, refresh_expires_at)
             VALUES (gen_random_uuid(), '{PRO}', gen_random_uuid(), 5, now() - interval '9 days',
                     now() - interval '1 day', 1, {nonce}, now(), {used}, now());
             INSERT INTO auth_refresh_used (hash, session_id)
             VALUES ({mac}, '{SESSION}');
             INSERT INTO email_code (id, email_hash, code_mac, expires_at)
             VALUES (gen_random_uuid(), {email}, {mac}, now() + interval '10 minutes');
             INSERT INTO auth_nonce (hash, expires_at) VALUES ({key}, now() + interval '5 minutes');
             UPDATE user_rev SET rev = 5, horizon = 0 WHERE user_id = '{CLIENT}';
             INSERT INTO sync_row (user_id, entity, row_id, op, hlc, node, rev, payload_ver, payload,
                                   day, deleted)
             VALUES ('{CLIENT}', 1, gen_random_uuid(), 3, 1004, 7, 5, 1, '\\x', 20000, true);"
        ),
        5 => format!(
            "INSERT INTO professional (user_id, display_name, kind) VALUES ('{PRO}', 'Coach', 1);
             INSERT INTO organization (id, name, seat_limit, client_limit, created_by)
             VALUES ('{ORG}', 'Gym', 5, 50, '{PRO}');
             INSERT INTO org_site (id, org_id, name)
             VALUES ('0190e7a0-0000-7000-8000-0000000000d2', '{ORG}', 'Centro');
             INSERT INTO org_member (org_id, user_id, role, site_id)
             VALUES ('{ORG}', '{PRO}', 1, '0190e7a0-0000-7000-8000-0000000000d2');
             INSERT INTO org_invite (id, org_id, role, token_hash, created_by, expires_at, max_uses)
             VALUES (gen_random_uuid(), '{ORG}', 3, {org_invite}, '{PRO}',
                     now() + interval '7 days', 3);
             INSERT INTO client_link (id, client_id, professional_id, org_id)
             VALUES ('{LINK}', '{CLIENT}', '{PRO}', '{ORG}');
             INSERT INTO client_invite (id, professional_id, org_id, token_hash, categories,
                                        expires_at, used_at, link_id)
             VALUES (gen_random_uuid(), '{PRO}', '{ORG}', {client_invite}, '{{1,2}}',
                     now() + interval '7 days', now(), '{LINK}');
             INSERT INTO consent_grant (id, client_id, professional_id, org_id, category,
                                        access, terms_version, link_id)
             VALUES ('0190e7a0-0000-7000-8000-0000000000f2', '{CLIENT}', '{PRO}', '{ORG}', 2,
                     NULL, 1, '{LINK}'),
                    ('0190e7a0-0000-7000-8000-0000000000f3', '{CLIENT}', '{PRO}', '{ORG}', 5,
                     1, 1, '{LINK}');
             INSERT INTO consent_event (grant_id, client_id, kind, actor_id)
             VALUES ('0190e7a0-0000-7000-8000-0000000000f2', '{CLIENT}', 1, '{CLIENT}');
             INSERT INTO access_audit (actor_id, client_id, categories, action, rows)
             VALUES ('{PRO}', '{CLIENT}', '{{1}}', 1, 4);
             INSERT INTO client_summary (client_id, last_session_day, week_adherence_bp,
                                         alert_kinds, alert_values)
             VALUES ('{CLIENT}', 20000, 7500, '{{1,3}}', '{{5,9}}');
             INSERT INTO delivery (id, professional_id, client_id, kind, title, content)
             VALUES (gen_random_uuid(), '{PRO}', '{CLIENT}', 1, 'Push day', '\\x0102');
             INSERT INTO share_index (token_hash, user_id, share_id, routine_id)
             VALUES ({share}, '{CLIENT}', '0190e7a0-0000-7000-8000-0000000000a1',
                     gen_random_uuid());
             INSERT INTO share_use (share_id, owner_id, max_uses)
             VALUES ('0190e7a0-0000-7000-8000-0000000000a1', '{CLIENT}', 10);
             INSERT INTO share_redemption (share_id, redeemer_id)
             VALUES ('0190e7a0-0000-7000-8000-0000000000a1', '{PRO}');"
        ),
        6 => format!(
            "INSERT INTO strava_link (user_id, athlete_id, access_token, refresh_token, expires_at,
                                      scope)
             VALUES ('{CLIENT}', 77, {token}, {token}, now() + interval '6 hours',
                     'activity:read_all');
             INSERT INTO strava_event (owner_id, object_type, object_id, aspect, event_time)
             VALUES (77, 1, 123, 1, 1700000000);
             INSERT INTO strava_activity (user_id, activity_id, rev, sport, start_ms, utc_offset_s,
                                          elapsed_s, distance_m)
             VALUES ('{CLIENT}', 123, 1, 'Run', 1700000000000, 3600, 1800, 5000);"
        ),
        7 => format!(
            "UPDATE client_link SET client_name = 'Ana' WHERE id = '{LINK}';
             INSERT INTO access_request (id, link_id, category)
             VALUES (gen_random_uuid(), '{LINK}', 3);
             INSERT INTO alert_resolution (professional_id, client_id, kind)
             VALUES ('{PRO}', '{CLIENT}', 3);
             UPDATE client_summary SET goal = 1, adherence_weeks = '{{5000,7500}}'
             WHERE client_id = '{CLIENT}';
             INSERT INTO delivery (id, professional_id, client_id, kind, title, content,
                                   deliver_at)
             VALUES (gen_random_uuid(), '{PRO}', '{CLIENT}', 3, 'Note', '\\x03',
                     now() + interval '1 day');"
        ),
        8 => format!(
            "INSERT INTO client_invite (id, professional_id, token_hash, categories, expires_at,
                                        code_hash, suggested_name, emailed)
             VALUES (gen_random_uuid(), '{PRO}', {nonce}, '{{1}}', now() + interval '7 days',
                     {code}, 'Luis', true);
             INSERT INTO alert_response (professional_id, client_id, kind, raised_at)
             VALUES ('{PRO}', '{CLIENT}', 1, now() - interval '2 days');"
        ),
        9 => format!(
            "INSERT INTO push_target (session_id, user_id, provider, endpoint, p256dh, auth,
                                      topics, language)
             VALUES ('{SESSION}', '{CLIENT}', 1, 'https://push.example.com/up/abc', {p256dh},
                     {auth}, '{{2}}', 2);
             INSERT INTO push_event (recipient, kind, ref, due_at)
             VALUES ('{CLIENT}', 1, gen_random_uuid(), now());
             INSERT INTO push_job (event_id, session_id)
             SELECT id, '{SESSION}' FROM push_event WHERE recipient = '{CLIENT}' LIMIT 1;"
        ),
        10 => format!(
            "UPDATE client_summary SET week_first_day = 19998 WHERE client_id = '{CLIENT}';"
        ),
        11 => format!(
            "INSERT INTO email_code (id, email_hash, code_mac, expires_at, attempt_hash,
                                     source_hash, consumed_at)
             VALUES (gen_random_uuid(), {email}, {code}, now() + interval '10 minutes', {share},
                     {nonce}, now());
             INSERT INTO email_guard (email_hash, failures, lockouts, locked_until)
             VALUES ({email}, 6, 1, now() + interval '5 minutes');
             INSERT INTO worker_lease (name, holder, until)
             VALUES ('strava', gen_random_uuid(), now() + interval '1 minute');
             INSERT INTO purge_retry (user_id, failures, retry_at)
             VALUES ('{PRO}', 1, now() + interval '1 hour');"
        ),
        12 => format!(
            "INSERT INTO email_source (email_hash, source_hash)
             VALUES ({key}, {nonce}) ON CONFLICT DO NOTHING;"
        ),
        _ => String::new(),
    }
}

/// Run `sql` as the superuser on `database`.
async fn superuser(cluster: &Cluster, database: &str, sql: &str) {
    let (pg, connection) = cluster
        .config_on("postgres", database)
        .connect(tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(connection);
    pg.batch_execute(sql)
        .await
        .unwrap_or_else(|error| panic!("{error:?} running {sql}"));
}

fn op(row_id: Uuid) -> PushOp {
    let now = u64::try_from(myos_server::db::now_ms()).unwrap();
    let mut payload = Tlv::default();
    payload.put_bytes(100, &[7; 64]);
    PushOp {
        op_id: Uuid::now_v7(),
        entity: 3,
        row_id,
        op: 1,
        hlc: now << 16,
        node: 1,
        payload_ver: 1,
        payload: payload.encode(),
    }
}

/// Migrate a fresh database to `start` with data, then to the newest
/// version, and check it.
async fn upgrade_from(cluster: &Cluster, tls: &DbTls, start: usize) {
    let database = format!("myos_up{start}");
    cluster.psql(&format!("CREATE DATABASE {database} OWNER myos_owner"));
    let owner = Db::new(cluster.config_on("myos_owner", &database), 1, tls).unwrap();
    for version in 1..=start {
        owner.migrate_to(version).await.unwrap();
        superuser(cluster, &database, &seed(version)).await;
    }
    owner
        .migrate()
        .await
        .unwrap_or_else(|error| panic!("upgrade from {start}: {error:?}"));

    check_backfills(cluster, &database, start).await;
    check_runtime(cluster, tls, &database, start).await;
}

/// The single text value `sql` returns, as the superuser on `database`.
async fn scalar(cluster: &Cluster, database: &str, sql: &str) -> String {
    let (pg, connection) = cluster
        .config_on("postgres", database)
        .connect(tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(connection);
    pg.query_one(sql, &[]).await.unwrap().get::<_, String>(0)
}

/// Columns added to tables that already held rows were filled in.
async fn check_backfills(cluster: &Cluster, database: &str, start: usize) {
    if start >= 4 {
        assert_eq!(
            scalar(
                cluster,
                database,
                "SELECT count(*)::text FROM auth_session
                 WHERE verified_at IS DISTINCT FROM created_at"
            )
            .await,
            "0",
            "from {start}: sessions count as verified when they signed in"
        );
    }
    assert_eq!(
        scalar(
            cluster,
            database,
            "SELECT count(*)::text FROM user_rev u
             LEFT JOIN (SELECT user_id, count(*) AS n, sum(octet_length(payload)) AS bytes
                        FROM sync_row GROUP BY user_id) s ON s.user_id = u.user_id
             WHERE u.row_count <> coalesce(s.n, 0)
                OR u.payload_bytes <> coalesce(s.bytes, 0)"
        )
        .await,
        "0",
        "from {start}: storage counters match the stored rows"
    );
    if start == 11 {
        assert_eq!(
            scalar(cluster, database, "SELECT count(*)::text FROM email_source").await,
            "1",
            "from {start}: blocks that signed in with a code are known"
        );
    }
    if start >= 5 {
        assert_eq!(
            scalar(
                cluster,
                database,
                "SELECT array_length(alert_details, 1)::text || ',' ||
                        array_length(alert_since, 1)::text
                 FROM client_summary"
            )
            .await,
            "2,2",
            "from {start}: alerts carry their rule and first sighting"
        );
    }
}

/// The runtime reads the old rows, signs requests with old sessions,
/// writes and runs its jobs.
async fn check_runtime(cluster: &Cluster, tls: &DbTls, database: &str, start: usize) {
    let runtime = Db::new(cluster.config_on("myos_app", database), 2, tls).unwrap();
    runtime.check_runtime().await.unwrap();
    let before = runtime.pull(CLIENT, 0, 100, 1).await.unwrap();
    let expected = if start >= 4 { 5 } else { 4 };
    assert_eq!(before.rows.len(), expected, "from {start}: rows still read");
    if start >= 4 {
        let access = runtime
            .resolve_access(&Token::hash_of(ACCESS))
            .await
            .unwrap();
        assert!(
            matches!(access, Access::User { user, session } if user == CLIENT && session == SESSION),
            "from {start}: the session still signs requests ({access:?})"
        );
    }
    let outcome = runtime
        .push(
            CLIENT,
            &PushBatch {
                device_id: Uuid::now_v7(),
                proto: 1,
                ops: vec![op(Uuid::now_v7())],
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(outcome[0].result, PushResult::Applied { .. }),
        "from {start}: a write after the upgrade is applied ({outcome:?})"
    );
    assert_eq!(
        scalar(
            cluster,
            database,
            "SELECT row_count::text FROM user_rev
             WHERE user_id = '0190e7a0-0000-7000-8000-00000000000a'"
        )
        .await,
        (expected + 1).to_string(),
        "from {start}: the counters keep counting"
    );
    let report = runtime.run_jobs(400).await;
    assert_eq!(report.failed_jobs, 0, "from {start}: jobs run ({report:?})");
}

#[test]
fn every_version_upgrades_to_the_newest_with_data() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let tls = DbTls::new(None).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        for start in 1..=SCHEMA_VERSION {
            upgrade_from(&cluster, &tls, start).await;
        }
    });
}
