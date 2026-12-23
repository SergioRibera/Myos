//! The sync store in `PostgreSQL`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod, Runtime, Timeouts};
use myos_api::ErrorCode;
use myos_sync_wire::category::Category;
use myos_sync_wire::merge::{self, Outcome, Version};
use myos_sync_wire::protocol::{
    PullPage, PushBatch, PushOp, PushOutcome, PushResult, RemoteRow, op,
};
use myos_sync_wire::tlv::Tlv;
use myos_sync_wire::{dating, share};
use tokio_postgres::Transaction;
use tokio_postgres::config::{Host, SslMode};
use tokio_postgres_rustls::MakeRustlsConnect;
use uuid::Uuid;

mod account;
mod identity;
mod jobs;
mod links;
mod orgs;
mod push;
mod shares;
mod strava;

pub use account::AccountState;
pub(crate) use identity::EndReason;
pub use identity::{
    ACCESS_TTL_S, Access, CODE_ATTEMPTS, CODE_TTL_S, CODES_PER_DAY, CODES_PER_HOUR, CodeCheck,
    GUARD_FAILURES, IssueRefusal, LOCKOUT_BASE_S, LOCKOUT_MAX_S, NONCE_TTL_S, REFRESH_TTL_S,
    Refreshed,
};
pub use jobs::JobReport;
pub use orgs::OrgDefaults;
pub use push::{
    PushEventKind, PushJob, SECURITY_DELETION_REQUESTED, SECURITY_IDENTITY_LINKED,
    SECURITY_IDENTITY_REMOVED,
};
pub use shares::ResolvedShare;
pub use strava::{EventKind, StoredLink, StravaEvent};

/// Migrations, in order. Never edit a shipped entry: append.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_sync.sql"),
    include_str!("../migrations/0002_consent.sql"),
    include_str!("../migrations/0003_roles_consent.sql"),
    include_str!("../migrations/0004_identity.sql"),
    include_str!("../migrations/0005_professional.sql"),
    include_str!("../migrations/0006_strava.sql"),
    include_str!("../migrations/0007_pro_panel.sql"),
    include_str!("../migrations/0008_pro_tools.sql"),
    include_str!("../migrations/0009_push.sql"),
    include_str!("../migrations/0010_week_start.sql"),
    include_str!("../migrations/0011_hardening.sql"),
];

/// Largest payload of one row.
pub(crate) const PAYLOAD_LIMIT: usize = 1024 * 1024;
/// Largest number of ops in one push.
pub const MAX_OPS: usize = 500;
/// Largest pull page, in rows.
pub const MAX_PAGE: u32 = 1000;
/// Largest pull page, in payload bytes (one row always fits): keeps pages
/// under the message limit clients decode.
pub(crate) const PAGE_BYTES: i64 = 6 * 1024 * 1024;
/// Clocks further ahead of the server than this are refused.
const MAX_AHEAD_MS: u64 = 60 * 1000;
/// Receipts older than this are purged.
const RECEIPT_TTL_DAYS: i32 = 30;

/// Reasons a pushed op is refused.
pub mod reject {
    /// The op's clock (or one of its field clocks) is ahead of the server
    /// clock. Not remembered: the same op may be retried later.
    pub const FUTURE_CLOCK: u16 = 1;
    /// Malformed op or payload.
    pub const INVALID: u16 = 2;
    /// Payload too large.
    pub const TOO_LARGE: u16 = 3;
    /// The op id was already used for different content.
    pub const REPLAYED: u16 = 4;
    /// The stored version of the row cannot be read (written by a broken
    /// build); the op is refused instead of failing the whole batch.
    pub const STORED_UNREADABLE: u16 = 5;
    /// The account stores as many rows or bytes as it may and the op would
    /// add more. Not remembered: the same op may pass once space is freed.
    pub const QUOTA: u16 = 6;
}

/// What one account may store: rows and payload bytes (tombstones count).
/// Ops that shrink or keep the size always pass, so an account at its
/// quota can still delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    /// Rows at most.
    pub rows: i64,
    /// Payload bytes at most.
    pub bytes: i64,
}

impl Default for Quota {
    fn default() -> Self {
        Self {
            rows: 250_000,
            bytes: 512 * 1024 * 1024,
        }
    }
}

/// Outcome codes stored in `push_receipt.outcome`.
const APPLIED: i16 = 1;
const SUPERSEDED: i16 = 2;
const REJECTED: i16 = 3;
const MERGED: i16 = 4;

/// Database failure.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// `PostgreSQL` reported an error. Shown by SQLSTATE only: messages
    /// and details may quote row values.
    #[error("database error (SQLSTATE {})", sqlstate(.0))]
    Postgres(#[source] tokio_postgres::Error),
    /// The request is refused (permissions, state, limits): an answer for
    /// the caller, not a server failure.
    #[error("refused: {0:?}")]
    Refused(ErrorCode),
    /// An applied migration differs from the one this build carries.
    #[error("migration {version} changed after it was applied")]
    ChangedMigration {
        /// Version whose text changed.
        version: i32,
    },
    /// The system random generator failed.
    #[error("random generator failed")]
    Random(#[from] crate::secret::RandomError),
    /// No connection could be taken from the pool.
    #[error("database pool error: {}", pool_failure(.0))]
    Pool(#[from] deadpool_postgres::PoolError),
    /// The pool could not be built.
    #[error("database pool setup failed")]
    Build(#[from] deadpool_postgres::BuildError),
    /// A stored row is corrupt.
    #[error("stored row is malformed")]
    Corrupt,
    /// The database was migrated by a newer server.
    #[error("database schema {found} is newer than this server ({supported})")]
    NewerSchema {
        /// Version in the database.
        found: i32,
        /// Newest version this build knows.
        supported: usize,
    },
    /// The database is behind this server: run the migrations first (as the
    /// migration role).
    #[error("database schema {found} is older than this server ({expected}): migrate first")]
    NotMigrated {
        /// Version in the database.
        found: i32,
        /// Version this build needs.
        expected: usize,
    },
    /// The runtime connects with a role that row-level security does not
    /// bind (superuser, BYPASSRLS or table owner).
    #[error("the runtime role must not be {0}")]
    UnsafeRole(&'static str),
    /// The extra certificate authority file cannot be read.
    #[error("cannot read the database CA file")]
    CaFile(#[source] rustls::pki_types::pem::Error),
    /// The TLS configuration cannot be built.
    #[error("TLS setup failed")]
    Tls(#[from] rustls::Error),
    /// A consent call names a category that cannot be granted, or an
    /// access level on a category without one.
    #[error("invalid consent")]
    InvalidConsent,
}

/// The SQLSTATE of a database error, `none` for connection failures.
fn sqlstate(error: &tokio_postgres::Error) -> &str {
    error
        .code()
        .map_or("none", tokio_postgres::error::SqlState::code)
}

/// What went wrong taking a pooled connection, without server messages.
fn pool_failure(error: &deadpool_postgres::PoolError) -> String {
    use deadpool_postgres::PoolError;
    match error {
        PoolError::Timeout(kind) => format!("timed out ({kind:?})"),
        PoolError::Backend(postgres) => {
            format!("connection failed (SQLSTATE {})", sqlstate(postgres))
        }
        PoolError::Closed => "pool closed".to_owned(),
        PoolError::NoRuntimeSpecified => "no runtime for timeouts".to_owned(),
        PoolError::PostCreateHook(_) => "connection setup hook failed".to_owned(),
    }
}

impl From<tokio_postgres::Error> for DbError {
    /// Errors the schema raises on purpose (custom SQLSTATEs of the
    /// functions, privilege and constraint violations) become refusals.
    fn from(error: tokio_postgres::Error) -> Self {
        use tokio_postgres::error::SqlState;
        let Some(state) = error.code() else {
            return Self::Postgres(error);
        };
        let refused = match state.code() {
            "MYNF0" | "P0002" => ErrorCode::NotFound,
            "MYFB0" | "42501" => ErrorCode::Forbidden,
            "MYCF0" => ErrorCode::Conflict,
            "MYIR0" => ErrorCode::InvalidRequest,
            "MYIV0" => ErrorCode::InvalidToken,
            "MYSL0" => ErrorCode::SeatLimit,
            "MYCL0" => ErrorCode::ClientLimit,
            "MYLI0" => ErrorCode::LinkInactive,
            "MYNG0" => ErrorCode::NoGrant,
            "MYSX0" => ErrorCode::ShareExhausted,
            _ if *state == SqlState::UNIQUE_VIOLATION => ErrorCode::Conflict,
            _ if *state == SqlState::CHECK_VIOLATION
                || *state == SqlState::FOREIGN_KEY_VIOLATION
                || *state == SqlState::NOT_NULL_VIOLATION =>
            {
                ErrorCode::InvalidRequest
            }
            _ => return Self::Postgres(error),
        };
        Self::Refused(refused)
    }
}

/// TLS to `PostgreSQL`: the Mozilla roots, plus an optional private
/// certificate authority (managed databases often use one). Remote hosts
/// always use TLS ([`Db::new`]).
#[derive(Clone)]
pub struct DbTls {
    connect: MakeRustlsConnect,
}

impl std::fmt::Debug for DbTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbTls").finish_non_exhaustive()
    }
}

impl DbTls {
    /// The Mozilla roots, and the certificates of `ca_file` (PEM) if given.
    pub fn new(ca_file: Option<&std::path::Path>) -> Result<Self, DbError> {
        use rustls::pki_types::CertificateDer;
        use rustls::pki_types::pem::PemObject as _;
        let mut roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        if let Some(path) = ca_file {
            for cert in CertificateDer::pem_file_iter(path).map_err(DbError::CaFile)? {
                roots.add(cert.map_err(DbError::CaFile)?)?;
            }
        }
        let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        Ok(Self {
            connect: MakeRustlsConnect::new(config),
        })
    }
}

/// Raise the TLS mode to `require` unless every host is local.
fn enforce_tls(config: &mut tokio_postgres::Config) {
    if !local_only(config) && !matches!(config.get_ssl_mode(), SslMode::Require) {
        config.ssl_mode(SslMode::Require);
    }
}

/// Whether every host of `config` is local (a unix socket or a loopback
/// address): only then may the connection go without TLS.
fn local_only(config: &tokio_postgres::Config) -> bool {
    let tcp_local = |host: &str| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    };
    let hosts_local = config.get_hosts().iter().all(|host| match host {
        Host::Tcp(name) => tcp_local(name),
        #[cfg(unix)]
        Host::Unix(_) => true,
    });
    let addresses_local = config
        .get_hostaddrs()
        .iter()
        .all(std::net::IpAddr::is_loopback);
    hosts_local && addresses_local
}

/// Server clock, Unix ms.
#[must_use]
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Size and time bounds of a connection pool. Every wait is bounded, so a
/// database that stops answering fails requests (and `/ready`) within
/// seconds instead of holding them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolSettings {
    /// Connections kept at most.
    pub max_size: usize,
    /// Longest wait for a free connection.
    pub wait: Duration,
    /// Longest time to open a connection (TCP, TLS and start-up).
    pub create: Duration,
    /// Longest time to check a connection before reuse.
    pub recycle: Duration,
}

impl Default for PoolSettings {
    fn default() -> Self {
        Self {
            max_size: 16,
            wait: Duration::from_secs(5),
            create: Duration::from_secs(5),
            recycle: Duration::from_secs(5),
        }
    }
}

/// Connection pool to the sync store.
#[derive(Clone)]
pub struct Db {
    pool: Pool,
    quota: Quota,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db").finish_non_exhaustive()
    }
}

/// Bind every statement of `tx` to `user` (row-level security) and bound
/// how long it may run or wait.
pub(crate) async fn act_as(tx: &Transaction<'_>, user: Uuid) -> Result<(), DbError> {
    tx.execute(
        "SELECT set_config('app.user_id', $1, true),
                set_config('statement_timeout', '15s', true),
                set_config('lock_timeout', '5s', true),
                set_config('idle_in_transaction_session_timeout', '30s', true)",
        &[&user.to_string()],
    )
    .await?;
    Ok(())
}

/// Run `tx` in a named scope (`auth`, sign-in before a caller is known;
/// `maintenance`, jobs) with the same timeouts as [`act_as`].
pub(crate) async fn act_in(tx: &Transaction<'_>, scope: Scope) -> Result<(), DbError> {
    let (name, value) = match scope {
        Scope::Auth => ("app.scope", "auth"),
        Scope::Maintenance => ("app.maintenance", "on"),
        Scope::Public => ("app.scope", "public"),
    };
    tx.execute(
        "SELECT set_config($1, $2, true),
                set_config('statement_timeout', '15s', true),
                set_config('lock_timeout', '5s', true),
                set_config('idle_in_transaction_session_timeout', '30s', true)",
        &[&name, &value],
    )
    .await?;
    Ok(())
}

/// A scope that row-level security policies name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Sign-in: secrets looked up before anyone is authenticated.
    Auth,
    /// Background jobs across accounts.
    Maintenance,
    /// Anonymous requests (share previews): no policy names it, so only
    /// SECURITY DEFINER functions reach rows.
    Public,
}

impl Db {
    /// Whether the database answers (readiness).
    pub async fn ping(&self) -> Result<(), DbError> {
        self.client().await?.execute("SELECT 1", &[]).await?;
        Ok(())
    }

    /// A pooled connection.
    pub(crate) async fn client(&self) -> Result<deadpool_postgres::Object, DbError> {
        Ok(self.pool.get().await?)
    }

    /// Pool over `config`. A database on another host is always reached
    /// over TLS with a verified certificate: `sslmode=disable` or `prefer`
    /// is raised to `require` unless every host is local.
    pub fn new(
        config: tokio_postgres::Config,
        max_connections: usize,
        tls: &DbTls,
    ) -> Result<Self, DbError> {
        Self::with_settings(
            config,
            &PoolSettings {
                max_size: max_connections,
                ..PoolSettings::default()
            },
            tls,
        )
    }

    /// Pool over `config` bounded by `settings` (TLS as [`Db::new`]). The
    /// connection timeout of `config` defaults to `settings.create`.
    pub fn with_settings(
        mut config: tokio_postgres::Config,
        settings: &PoolSettings,
        tls: &DbTls,
    ) -> Result<Self, DbError> {
        enforce_tls(&mut config);
        if config.get_connect_timeout().is_none() {
            config.connect_timeout(settings.create);
        }
        let manager = Manager::from_config(
            config,
            tls.connect.clone(),
            ManagerConfig {
                recycling_method: RecyclingMethod::Fast,
            },
        );
        let pool = Pool::builder(manager)
            .max_size(settings.max_size.max(1))
            .timeouts(Timeouts {
                wait: Some(settings.wait),
                create: Some(settings.create),
                recycle: Some(settings.recycle),
            })
            .runtime(Runtime::Tokio1)
            .build()?;
        Ok(Self {
            pool,
            quota: Quota::default(),
        })
    }

    /// The same pool enforcing `quota` on pushes.
    #[must_use]
    pub const fn with_quota(mut self, quota: Quota) -> Self {
        self.quota = quota;
        self
    }

    /// The data epoch and the revision of `user` (0 without rows): devices
    /// compare the epoch with the one they saw (a new one after a restore
    /// from backup), and a cursor above the revision means the server lost
    /// writes the device had seen.
    pub async fn sync_marks(&self, user: Uuid) -> Result<(Uuid, i64), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_one(
                "SELECT (SELECT epoch FROM server_epoch),
                        coalesce((SELECT rev FROM user_rev WHERE user_id = $1), 0)",
                &[&user],
            )
            .await?;
        tx.commit().await?;
        let epoch: Option<Uuid> = row.get(0);
        Ok((epoch.ok_or(DbError::Corrupt)?, row.get(1)))
    }

    /// A new data epoch (after restoring from backup). Run as the migration
    /// role.
    pub async fn rotate_epoch(&self) -> Result<Uuid, DbError> {
        let client = self.client().await?;
        let epoch = Uuid::new_v4();
        let rotated = client
            .execute(
                "UPDATE server_epoch SET epoch = $1, rotated_at = now()",
                &[&epoch],
            )
            .await?;
        if rotated != 1 {
            return Err(DbError::Refused(ErrorCode::Forbidden));
        }
        Ok(epoch)
    }

    /// Apply pending migrations (serialised across server instances). Each
    /// applied migration keeps the SHA-256 of its text; a migration whose
    /// text changed after it was applied stops the server.
    pub async fn migrate(&self) -> Result<(), DbError> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.execute("SELECT pg_advisory_xact_lock(7419)", &[])
            .await?;
        tx.batch_execute(
            "CREATE TABLE IF NOT EXISTS schema_version (version integer PRIMARY KEY);
             ALTER TABLE schema_version ADD COLUMN IF NOT EXISTS checksum bytea;",
        )
        .await?;
        let applied = verify_checksums(&tx, true).await?;
        for (index, sql) in MIGRATIONS.iter().enumerate() {
            let version = i32::try_from(index + 1).unwrap_or(i32::MAX);
            if version <= applied {
                continue;
            }
            tx.batch_execute(sql).await?;
            tx.execute(
                "INSERT INTO schema_version (version, checksum) VALUES ($1, $2)",
                &[&version, &checksum(sql).as_slice()],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Check that the database is migrated to this build and that the
    /// connection's role is bound by row-level security (not a superuser,
    /// not BYPASSRLS, not the owner of the tables nor a member of it).
    pub async fn check_runtime(&self) -> Result<(), DbError> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let found = verify_checksums(&tx, false).await?;
        tx.commit().await?;
        let expected = MIGRATIONS.len();
        if usize::try_from(found).is_ok_and(|found| found < expected) {
            return Err(DbError::NotMigrated { found, expected });
        }
        let row = client
            .query_one(
                "SELECT r.rolsuper, r.rolbypassrls,
                        EXISTS (SELECT 1 FROM pg_tables t
                                WHERE t.tablename = 'sync_row'
                                  AND pg_has_role(current_user, t.tableowner, 'USAGE')),
                        EXISTS (SELECT 1 FROM pg_tables t
                                WHERE t.tablename = 'sync_row'
                                  AND pg_has_role(current_user, t.tableowner, 'MEMBER'))
                 FROM pg_roles r WHERE r.rolname = current_user",
                &[],
            )
            .await?;
        if row.get::<_, bool>(0) {
            return Err(DbError::UnsafeRole("a superuser"));
        }
        if row.get::<_, bool>(1) {
            return Err(DbError::UnsafeRole("a BYPASSRLS role"));
        }
        if row.get::<_, bool>(2) {
            return Err(DbError::UnsafeRole("the owner of the tables"));
        }
        // A member of the owner role can SET ROLE to it and leave
        // row-level security behind.
        if row.get::<_, bool>(3) {
            return Err(DbError::UnsafeRole("a member of the tables' owner"));
        }
        Ok(())
    }

    /// Replace every row of `category` with a tombstone that carries no
    /// data, newer than every version stored (devices pull the deletes and
    /// erase their copies; a device that has not seen them loses any older
    /// write). Returns the rows erased.
    pub async fn erase_category(&self, user: Uuid, category: Category) -> Result<u64, DbError> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        lock_user(&tx, user).await?;
        let code = i16::try_from(category.code()).map_err(|_| DbError::Corrupt)?;
        let rows = tx
            .query(
                "SELECT entity, row_id, hlc, payload FROM sync_row
                 WHERE user_id = $1
                   AND entity IN (SELECT entity FROM entity_category WHERE category = $2)
                 ORDER BY rev",
                &[&user, &code],
            )
            .await?;
        let now = now_ms();
        let now_hlc = u64::try_from(now).unwrap_or(0) << 16;
        let mut erased = 0;
        for row in &rows {
            let entity: i16 = row.get(0);
            let row_id: Uuid = row.get(1);
            let stored_hlc: i64 = row.get(2);
            let bytes: Vec<u8> = row.get(3);
            // An unreadable stored row is replaced all the same.
            let stored = Tlv::decode(&bytes, PAYLOAD_LIMIT).unwrap_or_default();
            if stored.contains(merge::TAG_DELETED_AT)
                && merge::is_scrubbed(&stored).unwrap_or(false)
            {
                continue;
            }
            let hlc = now_hlc.max(u64::try_from(stored_hlc).unwrap_or(0).saturating_add(1));
            let tombstone = merge::erase(&stored, now, hlc, SERVER_NODE);
            let rev = next_rev(&tx, user).await?;
            tx.execute(
                "UPDATE sync_row SET op = $4, hlc = $5, node = $6, rev = $7, payload = $8,
                   day = NULL, parent_id = NULL, deleted = true, received_at = now()
                 WHERE user_id = $1 AND entity = $2 AND row_id = $3",
                &[
                    &user,
                    &entity,
                    &row_id,
                    &i16::try_from(op::DELETE).map_err(|_| DbError::Corrupt)?,
                    &i64::try_from(hlc).map_err(|_| DbError::Corrupt)?,
                    &SERVER_NODE,
                    &rev,
                    &tombstone.encode(),
                ],
            )
            .await?;
            if u16::try_from(entity).ok() == Some(share::entity::ROUTINE_SHARE) {
                index_share(&tx, user, row_id, None, None).await?;
            }
            erased += 1;
        }
        tx.commit().await?;
        Ok(erased)
    }

    /// Apply a push batch for `user` in one transaction.
    pub async fn push(&self, user: Uuid, batch: &PushBatch) -> Result<Vec<PushOutcome>, DbError> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        lock_user(&tx, user).await?;
        let mut usage = Usage::read(&tx, user, self.quota).await?;
        let mut outcomes = Vec::with_capacity(batch.ops.len());
        for push in batch.ops.iter().take(MAX_OPS) {
            let digest = op_digest(push);
            let result = match receipt(&tx, user, push.op_id).await? {
                Some((result, stored)) if stored == digest => result,
                Some(_) => PushResult::Rejected {
                    code: reject::REPLAYED,
                },
                None => {
                    let result = apply(&tx, user, push, &mut usage).await?;
                    let retryable = matches!(
                        result,
                        PushResult::Rejected {
                            code: reject::FUTURE_CLOCK | reject::QUOTA,
                        }
                    );
                    if !retryable {
                        store_receipt(&tx, user, push.op_id, digest, result).await?;
                    }
                    result
                }
            };
            outcomes.push(PushOutcome {
                op_id: push.op_id,
                result,
            });
        }
        tx.commit().await?;
        Ok(outcomes)
    }

    /// Rows of `user` with a revision above `after`, oldest first, at most
    /// `limit` rows and about [`PAGE_BYTES`] of payload.
    pub async fn pull(
        &self,
        user: Uuid,
        after: i64,
        limit: u32,
        min_proto: u32,
    ) -> Result<PullPage, DbError> {
        let limit = limit.clamp(1, MAX_PAGE);
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let horizon: i64 = tx
            .query_opt("SELECT horizon FROM user_rev WHERE user_id = $1", &[&user])
            .await?
            .map_or(0, |row| row.get(0));
        // Deletes below the horizon are gone: a device in that range must
        // start over from 0 (it then drops what it did not receive).
        if after > 0 && after < horizon {
            tx.commit().await?;
            return Ok(PullPage {
                next: after,
                rows: Vec::new(),
                more: false,
                server_time_ms: now_ms(),
                min_proto,
                horizon,
            });
        }
        // `octet_length` reads the stored size without detoasting.
        let rows = tx
            .query(
                "SELECT entity, row_id, op, hlc, node, rev, payload_ver, payload FROM (
                   SELECT *, sum(octet_length(payload)) OVER (ORDER BY rev) AS running
                   FROM sync_row WHERE user_id = $1 AND rev > $2 ORDER BY rev LIMIT $3
                 ) page WHERE running - octet_length(payload) < $4 ORDER BY rev",
                &[&user, &after, &i64::from(limit), &PAGE_BYTES],
            )
            .await?;
        let mut page = Vec::with_capacity(rows.len());
        for row in &rows {
            let entity: i16 = row.get(0);
            let op_code: i16 = row.get(2);
            let hlc: i64 = row.get(3);
            let payload_ver: i16 = row.get(6);
            page.push(RemoteRow {
                entity: u16::try_from(entity).map_err(|_| DbError::Corrupt)?,
                row_id: row.get(1),
                op: u16::try_from(op_code).map_err(|_| DbError::Corrupt)?,
                hlc: u64::try_from(hlc).map_err(|_| DbError::Corrupt)?,
                node: row.get(4),
                server_rev: row.get(5),
                payload_ver: u16::try_from(payload_ver).map_err(|_| DbError::Corrupt)?,
                payload: row.get(7),
            });
        }
        let next = page.last().map_or(after, |row| row.server_rev);
        let more: bool = tx
            .query_one(
                "SELECT EXISTS (SELECT 1 FROM sync_row WHERE user_id = $1 AND rev > $2)",
                &[&user, &next],
            )
            .await?
            .get(0);
        tx.commit().await?;
        Ok(PullPage {
            next,
            rows: page,
            more,
            server_time_ms: now_ms(),
            min_proto,
            horizon,
        })
    }

    /// Delete receipts past their lifetime (runs periodically; receipts are
    /// only read for retries of recent pushes).
    pub async fn purge_receipts(&self) -> Result<u64, DbError> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        // The maintenance policy only allows deleting receipts.
        tx.execute("SELECT set_config('app.maintenance', 'on', true)", &[])
            .await?;
        let purged = tx
            .execute(
                "DELETE FROM push_receipt WHERE at < now() - make_interval(days => $1)",
                &[&RECEIPT_TTL_DAYS],
            )
            .await?;
        tx.commit().await?;
        Ok(purged)
    }
}

/// Keep the token index of a share row: present while the row carries a
/// token hash and a routine, gone with its tombstone.
async fn index_share(
    tx: &Transaction<'_>,
    user: Uuid,
    share_id: Uuid,
    hash: Option<&[u8]>,
    routine: Option<Uuid>,
) -> Result<(), DbError> {
    tx.execute(
        "DELETE FROM share_index WHERE user_id = $1 AND share_id = $2",
        &[&user, &share_id],
    )
    .await?;
    if let (Some(hash), Some(routine)) = (hash, routine) {
        tx.execute(
            "INSERT INTO share_index (token_hash, user_id, share_id, routine_id)
             VALUES ($1, $2, $3, $4) ON CONFLICT (token_hash) DO NOTHING",
            &[&hash, &user, &share_id, &routine],
        )
        .await?;
    }
    Ok(())
}

/// SHA-256 of a migration's text.
fn checksum(sql: &str) -> [u8; 32] {
    crate::secret::sha256(sql.as_bytes())
}

/// Compare the checksum of every applied migration with this build's and
/// return the newest applied version. `fill` (the migration role) records
/// the checksum of migrations applied before checksums existed; without it
/// a missing checksum counts as a change.
async fn verify_checksums(tx: &Transaction<'_>, fill: bool) -> Result<i32, DbError> {
    let rows = tx
        .query(
            "SELECT version, checksum FROM schema_version ORDER BY version",
            &[],
        )
        .await?;
    let mut newest = 0;
    for row in &rows {
        let version: i32 = row.get(0);
        let stored: Option<Vec<u8>> = row.get(1);
        newest = newest.max(version);
        let Some(sql) = usize::try_from(version)
            .ok()
            .and_then(|version| version.checked_sub(1))
            .and_then(|index| MIGRATIONS.get(index))
        else {
            return Err(DbError::NewerSchema {
                found: version,
                supported: MIGRATIONS.len(),
            });
        };
        let expected = checksum(sql);
        match stored {
            Some(stored) if stored == expected => {}
            None if fill => {
                tx.execute(
                    "UPDATE schema_version SET checksum = $2 WHERE version = $1",
                    &[&version, &expected.as_slice()],
                )
                .await?;
            }
            Some(_) | None => return Err(DbError::ChangedMigration { version }),
        }
    }
    Ok(newest)
}

/// Node of writes the server makes itself (erasure).
pub(crate) const SERVER_NODE: i64 = 0;

/// Lock the user's revision row (created when missing) until commit: writes
/// of one user run one at a time (no lost update on new rows, no lock-order
/// deadlock between rows) and revisions commit in order.
pub(crate) async fn lock_user(tx: &Transaction<'_>, user: Uuid) -> Result<(), DbError> {
    tx.execute(
        "INSERT INTO user_rev (user_id) VALUES ($1)
         ON CONFLICT (user_id) DO UPDATE SET rev = user_rev.rev",
        &[&user],
    )
    .await?;
    Ok(())
}

/// The user's next revision (the row is locked by [`lock_user`]).
async fn next_rev(tx: &Transaction<'_>, user: Uuid) -> Result<i64, DbError> {
    Ok(tx
        .query_one(
            "UPDATE user_rev SET rev = rev + 1 WHERE user_id = $1 RETURNING rev",
            &[&user],
        )
        .await?
        .get(0))
}

/// Digest of what an op carries, so a reused op id with other content is
/// told apart from a retry.
fn op_digest(push: &PushOp) -> i64 {
    let mut bytes = Vec::with_capacity(push.payload.len() + 48);
    bytes.extend_from_slice(&push.entity.to_le_bytes());
    bytes.extend_from_slice(push.row_id.as_bytes());
    bytes.extend_from_slice(&push.op.to_le_bytes());
    bytes.extend_from_slice(&push.hlc.to_le_bytes());
    bytes.extend_from_slice(&push.node.to_le_bytes());
    bytes.extend_from_slice(&push.payload_ver.to_le_bytes());
    bytes.extend_from_slice(&push.payload);
    i64::from_le_bytes(merge::value_hash(Some(&bytes)).to_le_bytes())
}

async fn receipt(
    tx: &Transaction<'_>,
    user: Uuid,
    op_id: Uuid,
) -> Result<Option<(PushResult, i64)>, DbError> {
    let Some(row) = tx
        .query_opt(
            "SELECT outcome, rev, code, digest FROM push_receipt WHERE user_id = $1 AND op_id = $2",
            &[&user, &op_id],
        )
        .await?
    else {
        return Ok(None);
    };
    let outcome: i16 = row.get(0);
    let rev: Option<i64> = row.get(1);
    let code: Option<i32> = row.get(2);
    let rev = || rev.ok_or(DbError::Corrupt);
    let result = match outcome {
        APPLIED => PushResult::Applied { server_rev: rev()? },
        SUPERSEDED => PushResult::Superseded { server_rev: rev()? },
        MERGED => PushResult::Merged { server_rev: rev()? },
        REJECTED => PushResult::Rejected {
            code: code
                .and_then(|code| u16::try_from(code).ok())
                .ok_or(DbError::Corrupt)?,
        },
        _ => return Err(DbError::Corrupt),
    };
    Ok(Some((result, row.get(3))))
}

async fn store_receipt(
    tx: &Transaction<'_>,
    user: Uuid,
    op_id: Uuid,
    digest: i64,
    result: PushResult,
) -> Result<(), DbError> {
    let (outcome, rev, code) = match result {
        PushResult::Applied { server_rev } => (APPLIED, Some(server_rev), None),
        PushResult::Superseded { server_rev } => (SUPERSEDED, Some(server_rev), None),
        PushResult::Merged { server_rev } => (MERGED, Some(server_rev), None),
        PushResult::Rejected { code } => (REJECTED, None, Some(i32::from(code))),
    };
    tx.execute(
        "INSERT INTO push_receipt (user_id, op_id, outcome, rev, code, digest)
         VALUES ($1, $2, $3, $4, $5, $6)",
        &[&user, &op_id, &outcome, &rev, &code, &digest],
    )
    .await?;
    Ok(())
}

/// An op that passed validation, in storage types.
struct Valid {
    payload: Tlv,
    entity: i16,
    payload_ver: i16,
    hlc: i64,
}

/// Validate one op; `Err(code)` refuses it. Everything stored here must be
/// readable by every later merge, or one bad op would block the row.
fn validate(push: &PushOp) -> Result<Valid, u16> {
    if !(op::UPSERT..=op::RESTORE).contains(&push.op) {
        return Err(reject::INVALID);
    }
    let entity = i16::try_from(push.entity)
        .ok()
        .filter(|entity| *entity > 0)
        .ok_or(reject::INVALID)?;
    let payload_ver = i16::try_from(push.payload_ver)
        .ok()
        .filter(|version| *version > 0)
        .ok_or(reject::INVALID)?;
    if push.payload.len() > PAYLOAD_LIMIT {
        return Err(reject::TOO_LARGE);
    }
    let now = u64::try_from(now_ms()).unwrap_or(0);
    let ahead = |hlc: u64| (hlc >> 16) > now.saturating_add(MAX_AHEAD_MS);
    if ahead(push.hlc) {
        return Err(reject::FUTURE_CLOCK);
    }
    let hlc = i64::try_from(push.hlc).map_err(|_| reject::INVALID)?;
    let payload = Tlv::decode(&push.payload, PAYLOAD_LIMIT).map_err(|_| reject::INVALID)?;
    let clocks = merge::read_clocks(&payload).map_err(|_| reject::INVALID)?;
    if clocks.values().any(|clock| ahead(clock.hlc)) {
        return Err(reject::FUTURE_CLOCK);
    }
    if clocks
        .values()
        .any(|clock| i64::try_from(clock.hlc).is_err())
    {
        return Err(reject::INVALID);
    }
    Ok(Valid {
        payload,
        entity,
        payload_ver,
        hlc,
    })
}

/// Whether a payload about to be stored can be read back by every later
/// merge (TLV and field clocks within their limits).
fn readable(payload: &[u8]) -> Result<(), myos_sync_wire::tlv::TlvError> {
    let decoded = Tlv::decode(payload, PAYLOAD_LIMIT)?;
    merge::read_clocks(&decoded)?;
    Ok(())
}

/// What to store: `(op, hlc, node, payload, merged)`.
type Chosen = (u16, i64, i64, Tlv, bool);

/// Decide what an op leaves stored, given the stored version (`row`).
/// `Ok(Err(answer))`: nothing to store, answer with that.
fn choose(
    stored: Option<tokio_postgres::Row>,
    push: &PushOp,
    valid: &Valid,
) -> Result<Result<Chosen, PushResult>, DbError> {
    let unreadable = PushResult::Rejected {
        code: reject::STORED_UNREADABLE,
    };
    Ok(Ok(match stored {
        None => (push.op, valid.hlc, push.node, valid.payload.clone(), false),
        Some(row) => {
            let stored_op: i16 = row.get(0);
            let stored_hlc: i64 = row.get(1);
            let stored_rev: i64 = row.get(3);
            let stored_bytes: Vec<u8> = row.get(4);
            let (Ok(stored_payload), Ok(stored_op), Ok(stored_hlc)) = (
                Tlv::decode(&stored_bytes, PAYLOAD_LIMIT),
                u16::try_from(stored_op),
                u64::try_from(stored_hlc),
            ) else {
                tracing::error!(entity = valid.entity, row = %push.row_id, "stored row unreadable");
                return Ok(Err(unreadable));
            };
            let stored_version = Version {
                op: stored_op,
                hlc: stored_hlc,
                node: row.get(2),
                payload: &stored_payload,
            };
            let incoming_version = Version {
                op: push.op,
                hlc: push.hlc,
                node: push.node,
                payload: &valid.payload,
            };
            let Ok(outcome) = merge::resolve(&stored_version, &incoming_version) else {
                return Ok(Err(PushResult::Rejected {
                    code: reject::INVALID,
                }));
            };
            match outcome {
                Outcome::KeepStored => {
                    return Ok(Err(PushResult::Superseded {
                        server_rev: stored_rev,
                    }));
                }
                Outcome::TakeIncoming => (
                    merge::op_after(&stored_version, &incoming_version),
                    valid.hlc,
                    push.node,
                    valid.payload.clone(),
                    false,
                ),
                Outcome::Merged {
                    payload,
                    hlc: merged_hlc,
                    node,
                } => (
                    op::UPSERT,
                    i64::try_from(merged_hlc).map_err(|_| DbError::Corrupt)?,
                    node,
                    payload,
                    true,
                ),
            }
        }
    }))
}

/// What an account stores while a push runs (the user row is locked).
struct Usage {
    rows: i64,
    bytes: i64,
    quota: Quota,
}

impl Usage {
    async fn read(tx: &Transaction<'_>, user: Uuid, quota: Quota) -> Result<Self, DbError> {
        let row = tx
            .query_one(
                "SELECT row_count, payload_bytes FROM user_rev WHERE user_id = $1",
                &[&user],
            )
            .await?;
        Ok(Self {
            rows: row.get(0),
            bytes: row.get(1),
            quota,
        })
    }

    /// Whether replacing a row of `old` bytes (none: a new row) with `new`
    /// bytes fits; growth past the quota is refused, anything else passes.
    fn admits(&self, old: Option<usize>, new: usize) -> bool {
        let new = i64::try_from(new).unwrap_or(i64::MAX);
        let old_bytes = old.map_or(0, |old| i64::try_from(old).unwrap_or(0));
        let rows = self.rows + i64::from(old.is_none());
        let bytes = self.bytes.saturating_add(new - old_bytes);
        let grows_rows = old.is_none() && rows > self.quota.rows;
        let grows_bytes = new > old_bytes && bytes > self.quota.bytes;
        !(grows_rows || grows_bytes)
    }

    fn record(&mut self, old: Option<usize>, new: usize) {
        let new = i64::try_from(new).unwrap_or(i64::MAX);
        let old_bytes = old.map_or(0, |old| i64::try_from(old).unwrap_or(0));
        self.rows += i64::from(old.is_none());
        self.bytes = self.bytes.saturating_add(new - old_bytes);
    }
}

/// Merge one op into the stored row under the shared rules.
async fn apply(
    tx: &Transaction<'_>,
    user: Uuid,
    push: &PushOp,
    usage: &mut Usage,
) -> Result<PushResult, DbError> {
    let valid = match validate(push) {
        Ok(valid) => valid,
        Err(code) => return Ok(PushResult::Rejected { code }),
    };
    let stored = tx
        .query_opt(
            "SELECT op, hlc, node, rev, payload FROM sync_row
             WHERE user_id = $1 AND entity = $2 AND row_id = $3",
            &[&user, &valid.entity, &push.row_id],
        )
        .await?;
    let stored_size = stored.as_ref().map(|row| row.get::<_, &[u8]>(4).len());
    let (op_code, hlc, node, payload, merged) = match choose(stored, push, &valid)? {
        Ok(chosen) => chosen,
        Err(answer) => return Ok(answer),
    };
    // A tombstone is stored without data, whatever the sender put in it.
    let Ok(payload) = merge::scrub(&payload) else {
        return Ok(PushResult::Rejected {
            code: reject::INVALID,
        });
    };
    let entity = push.entity;
    let deleted = payload.contains(merge::TAG_DELETED_AT);
    let day = dating::row_day(entity, &payload);
    let parent = dating::row_parent(entity, &payload);
    let share = (entity == share::entity::ROUTINE_SHARE)
        .then(|| payload.bytes(share::share_tag::TOKEN_HASH))
        .flatten()
        .filter(|hash| hash.len() == 32)
        .map(<[u8]>::to_vec);
    let payload = payload.encode();
    // A merge can grow a row past what later merges and pulls accept.
    if payload.len() > PAYLOAD_LIMIT || readable(&payload).is_err() {
        return Ok(PushResult::Rejected {
            code: reject::TOO_LARGE,
        });
    }
    if !usage.admits(stored_size, payload.len()) {
        return Ok(PushResult::Rejected {
            code: reject::QUOTA,
        });
    }
    usage.record(stored_size, payload.len());
    let rev = next_rev(tx, user).await?;
    let op_code = i16::try_from(op_code).map_err(|_| DbError::Corrupt)?;
    tx.execute(
        "INSERT INTO sync_row
           (user_id, entity, row_id, op, hlc, node, rev, payload_ver, payload, day, parent_id,
            deleted)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         ON CONFLICT (user_id, entity, row_id) DO UPDATE SET
           op = excluded.op, hlc = excluded.hlc, node = excluded.node, rev = excluded.rev,
           payload_ver = excluded.payload_ver, payload = excluded.payload,
           day = excluded.day, parent_id = excluded.parent_id, deleted = excluded.deleted,
           received_at = now()",
        &[
            &user,
            &valid.entity,
            &push.row_id,
            &op_code,
            &hlc,
            &node,
            &rev,
            &valid.payload_ver,
            &payload,
            &day,
            &parent,
            &deleted,
        ],
    )
    .await?;
    if entity == share::entity::ROUTINE_SHARE {
        index_share(tx, user, push.row_id, share.as_deref(), parent).await?;
    }
    Ok(if merged {
        PushResult::Merged { server_rev: rev }
    } else {
        PushResult::Applied { server_rev: rev }
    })
}

#[cfg(test)]
mod tests {
    use myos_sync_wire::category::{Category, ENTITY_CATEGORIES};
    use tokio_postgres::config::SslMode;

    #[test]
    fn databases_on_other_hosts_always_use_tls() {
        for (url, local) in [
            ("host=/run/postgresql dbname=myos", true),
            ("host=localhost dbname=myos", true),
            ("host=127.0.0.1 dbname=myos sslmode=disable", true),
            ("postgresql://app@[::1]/myos", true),
            ("host=db.example.com dbname=myos", false),
            ("host=db.example.com dbname=myos sslmode=disable", false),
            ("host=localhost,db.example.com dbname=myos", false),
            ("host=localhost hostaddr=10.0.0.5 dbname=myos", false),
        ] {
            let mut config: tokio_postgres::Config =
                url.parse().expect("invariant: test URLs parse");
            let before = config.get_ssl_mode();
            super::enforce_tls(&mut config);
            if local {
                assert_eq!(config.get_ssl_mode(), before, "{url}");
            } else {
                assert_eq!(config.get_ssl_mode(), SslMode::Require, "{url}");
            }
        }
    }

    /// `(a, b)` pairs of the `INSERT INTO {table}` statement of a migration.
    fn pairs(sql: &str, table: &str) -> Vec<(u16, u16)> {
        let start = sql
            .find(&format!("INSERT INTO {table} "))
            .expect("invariant: the migration seeds the table");
        let values = &sql[start..];
        let end = values.find(';').expect("invariant: statement ends");
        values[..end]
            .split('(')
            .skip(2)
            .filter_map(|tuple| {
                let mut numbers = tuple
                    .split([',', ')'])
                    .map(str::trim)
                    .filter_map(|part| part.parse::<u16>().ok());
                Some((numbers.next()?, numbers.next()?))
            })
            .collect()
    }

    #[test]
    fn category_tables_mirror_the_wire_crate() {
        let sql = super::MIGRATIONS[1];
        let entities = pairs(sql, "entity_category");
        let expected: Vec<(u16, u16)> = ENTITY_CATEGORIES
            .iter()
            .map(|&(entity, category)| (entity, category.code()))
            .collect();
        assert_eq!(entities, expected);
        for category in Category::ALL {
            let row = format!("({}, '", category.code());
            let line = sql
                .lines()
                .find(|line| line.trim_start().starts_with(&row))
                .expect("invariant: every category is seeded");
            let flags: Vec<bool> = line
                .split(',')
                .skip(2)
                .filter(|part| part.contains("true") || part.contains("false"))
                .map(|part| part.contains("true"))
                .collect();
            assert_eq!(
                flags,
                [category.shareable(), category.in_full_grant()],
                "{category:?}"
            );
        }
    }

    #[test]
    fn dating_table_mirrors_the_wire_crate() {
        use myos_sync_wire::dating;
        let sql = super::MIGRATIONS[4];
        let start = sql
            .find("INSERT INTO entity_dating ")
            .expect("invariant: the migration seeds the table");
        let end = sql[start..].find(';').expect("invariant: statement ends") + start;
        let seeded: Vec<(u16, Option<u16>)> = sql[start..end]
            .split('(')
            .skip(2)
            .filter_map(|tuple| {
                let mut parts = tuple.split([',', ')']).map(str::trim);
                let entity = parts.next()?.parse().ok()?;
                Some((entity, parts.next()?.parse().ok()))
            })
            .collect();
        let expected: Vec<(u16, Option<u16>)> = ENTITY_CATEGORIES
            .iter()
            .map(|&(entity, _)| entity)
            .filter(|&entity| dating::is_dated(entity))
            .map(|entity| {
                let parent = dating::day_tag(entity)
                    .is_none()
                    .then(|| dating::parent(entity).map(|(_, parent)| parent))
                    .flatten();
                (entity, parent)
            })
            .collect();
        assert_eq!(seeded, expected);
    }

    #[test]
    fn checksums_follow_the_text() {
        assert_ne!(super::checksum("a"), super::checksum("b"));
        assert_eq!(super::checksum("a"), super::checksum("a"));
    }
}
