//! Background jobs. Each one is idempotent and runs in its own transaction
//! under a transaction-scoped advisory lock, so several server instances
//! may run them at once without doing the work twice. Jobs are independent:
//! one failing is logged and the others still run; an account whose purge
//! fails waits (doubling, up to a day) instead of holding up the others.

use uuid::Uuid;

use super::{Db, DbError, Scope, act_as, act_in, lock_user};

/// Advisory lock keys of the jobs.
const LOCK_EXPIRE: i64 = 7501;
const LOCK_AUTH: i64 = 7502;
const LOCK_DELETIONS: i64 = 7503;
const LOCK_TOMBSTONES: i64 = 7504;

/// Accounts handled per run (the rest wait for the next run).
const BATCH: i64 = 100;
/// Rows one delete statement removes at most (short locks, small WAL bursts).
const DELETE_BATCH: i64 = 5000;
/// Delete statements per leftover kind per run.
const DELETE_ROUNDS: u32 = 20;

/// What one run of the jobs did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobReport {
    /// Jobs that failed this run (each logged by SQLSTATE).
    pub failed_jobs: u32,
    /// Accounts whose purge failed this run (they wait before a retry).
    pub purges_failed: u32,
    /// Grants closed at their expiry.
    pub expired_grants: i32,
    /// Sign-in leftovers deleted (nonces, codes, old sessions).
    pub auth_purged: u64,
    /// Accounts purged after their grace period.
    pub accounts_purged: u32,
    /// Tombstones purged past the retention.
    pub tombstones_purged: u64,
    /// Push receipts purged.
    pub receipts_purged: u64,
}

impl Db {
    /// Whether this transaction holds the job's lock (another instance may).
    async fn job_lock(tx: &tokio_postgres::Transaction<'_>, key: i64) -> Result<bool, DbError> {
        Ok(tx
            .query_one("SELECT pg_try_advisory_xact_lock($1)", &[&key])
            .await?
            .get(0))
    }

    /// Take or renew the lease `name` for `holder` for `seconds`: `false`
    /// while another holder's lease runs.
    pub async fn take_lease(
        &self,
        name: &str,
        holder: Uuid,
        seconds: i64,
    ) -> Result<bool, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let taken = tx
            .execute(
                "INSERT INTO worker_lease (name, holder, until)
                 VALUES ($1, $2, now() + make_interval(secs => $3::bigint))
                 ON CONFLICT (name) DO UPDATE SET holder = excluded.holder, until = excluded.until
                 WHERE worker_lease.holder = excluded.holder OR worker_lease.until < now()",
                &[&name, &holder, &seconds],
            )
            .await?;
        tx.commit().await?;
        Ok(taken == 1)
    }

    /// Run every job once; tombstones older than `tombstone_days` go. A
    /// failing job is logged and counted; the others run all the same.
    pub async fn run_jobs(&self, tombstone_days: i32) -> JobReport {
        let mut report = JobReport::default();
        report.expired_grants = settle(&mut report, "expire grants", self.expire_grants().await);
        report.auth_purged = settle(
            &mut report,
            "purge sign-in leftovers",
            self.purge_auth().await,
        );
        let (purged, failed) = settle(
            &mut report,
            "purge accounts",
            self.purge_due_accounts().await,
        );
        report.accounts_purged = purged;
        report.purges_failed = failed;
        report.tombstones_purged = settle(
            &mut report,
            "purge tombstones",
            self.purge_tombstones(tombstone_days).await,
        );
        report.receipts_purged = settle(&mut report, "purge receipts", self.purge_receipts().await);
        report
    }

    /// Close grants past their expiry, with a history entry.
    pub async fn expire_grants(&self) -> Result<i32, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        if !Self::job_lock(&tx, LOCK_EXPIRE).await? {
            return Ok(0);
        }
        let ended: i32 = tx
            .query_one("SELECT consent_expire_due()", &[])
            .await?
            .get(0);
        tx.commit().await?;
        Ok(ended)
    }

    /// Delete expired nonces, old codes and long-ended sessions (except
    /// the markers of deleted accounts).
    pub async fn purge_auth(&self) -> Result<u64, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        if !Self::job_lock(&tx, LOCK_AUTH).await? {
            return Ok(0);
        }
        let mut purged = 0;
        for (table, condition) in [
            ("auth_nonce", "expires_at < now()"),
            ("email_code", "created_at < now() - interval '1 day'"),
            (
                "email_guard",
                "window_start < now() - interval '2 days'
                             AND (locked_until IS NULL OR locked_until < now())",
            ),
            ("auth_refresh_used", "used_at < now() - interval '90 days'"),
            ("email_source", "verified_at < now() - interval '90 days'"),
            // Targets of sessions past their refresh expiry (ended sessions
            // take theirs at once).
            (
                "push_target",
                "session_id IN (SELECT id FROM auth_session
                                            WHERE refresh_expires_at < now())",
            ),
            (
                "auth_session",
                "(revoked_at < now() - interval '90 days' AND revoke_reason <> 5)
                              OR (revoked_at IS NULL
                                  AND refresh_expires_at < now() - interval '90 days')",
            ),
        ] {
            let sql = format!(
                "DELETE FROM {table} WHERE ctid IN
                   (SELECT ctid FROM {table} WHERE {condition} LIMIT $1)"
            );
            for _ in 0..DELETE_ROUNDS {
                let deleted = tx.execute(&sql, &[&DELETE_BATCH]).await?;
                purged += deleted;
                if deleted < u64::try_from(DELETE_BATCH).unwrap_or(u64::MAX) {
                    break;
                }
            }
        }
        tx.commit().await?;
        Ok(purged)
    }

    /// Purge accounts whose deletion grace period is over. Returns the
    /// accounts purged and those whose purge failed (each waits before its
    /// next try).
    pub async fn purge_due_accounts(&self) -> Result<(u32, u32), DbError> {
        let due: Vec<Uuid> = {
            let mut client = self.client().await?;
            let tx = client.transaction().await?;
            act_in(&tx, Scope::Maintenance).await?;
            if !Self::job_lock(&tx, LOCK_DELETIONS).await? {
                return Ok((0, 0));
            }
            let rows = tx
                .query(
                    "SELECT a.user_id FROM account a
                     LEFT JOIN purge_retry r ON r.user_id = a.user_id
                     WHERE a.deletion_due_at <= now() AND a.deleted_at IS NULL
                       AND (r.retry_at IS NULL OR r.retry_at <= now())
                     ORDER BY a.deletion_due_at LIMIT $1",
                    &[&BATCH],
                )
                .await?;
            tx.commit().await?;
            rows.iter().map(|row| row.get(0)).collect()
        };
        let mut purged = 0;
        let mut failed = 0;
        for user in due {
            // Each purge is one transaction; a purged account is not listed
            // again, so a crash in between only leaves work for next time.
            match self.purge_account(user).await {
                Ok(()) => {
                    purged += 1;
                    self.purge_settled(user, true).await?;
                }
                Err(error) => {
                    failed += 1;
                    log_failure("purge an account", &error);
                    self.purge_settled(user, false).await?;
                }
            }
        }
        Ok((purged, failed))
    }

    /// Forget the retry record of a purged account, or push the next try
    /// of a failed one back (one minute, doubling, at most a day).
    async fn purge_settled(&self, user: Uuid, purged: bool) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        if purged {
            tx.execute("DELETE FROM purge_retry WHERE user_id = $1", &[&user])
                .await?;
        } else {
            tx.execute(
                "INSERT INTO purge_retry (user_id, failures, retry_at)
                 VALUES ($1, 1, now() + interval '1 minute')
                 ON CONFLICT (user_id) DO UPDATE SET
                   failures = purge_retry.failures + 1,
                   retry_at = now() + least(interval '1 day',
                     interval '1 minute' * power(2, least(purge_retry.failures, 20)))",
                &[&user],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Delete tombstones older than `days` and raise each account's
    /// horizon to the newest purged revision.
    pub async fn purge_tombstones(&self, days: i32) -> Result<u64, DbError> {
        let users: Vec<Uuid> = {
            let mut client = self.client().await?;
            let tx = client.transaction().await?;
            act_in(&tx, Scope::Maintenance).await?;
            if !Self::job_lock(&tx, LOCK_TOMBSTONES).await? {
                return Ok(0);
            }
            let rows = tx
                .query(
                    "SELECT DISTINCT user_id FROM sync_row
                     WHERE deleted AND received_at < now() - make_interval(days => $1)
                     LIMIT $2",
                    &[&days, &BATCH],
                )
                .await?;
            tx.commit().await?;
            rows.iter().map(|row| row.get(0)).collect()
        };
        let mut purged = 0;
        for user in users {
            match self.purge_tombstones_of(user, days).await {
                Ok(count) => purged += count,
                Err(error) => log_failure("purge tombstones of an account", &error),
            }
        }
        Ok(purged)
    }

    /// Delete the old tombstones of one account and raise its horizon.
    async fn purge_tombstones_of(&self, user: Uuid, days: i32) -> Result<u64, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        lock_user(&tx, user).await?;
        let row = tx
            .query_one(
                "WITH gone AS (
                       DELETE FROM sync_row
                       WHERE user_id = $1 AND deleted
                         AND received_at < now() - make_interval(days => $2)
                       RETURNING rev
                     )
                     SELECT count(*), coalesce(max(rev), 0) FROM gone",
                &[&user, &days],
            )
            .await?;
        let count: i64 = row.get(0);
        let newest: i64 = row.get(1);
        tx.execute(
            "UPDATE user_rev SET horizon = greatest(horizon, $2) WHERE user_id = $1",
            &[&user, &newest],
        )
        .await?;
        tx.commit().await?;
        Ok(u64::try_from(count).unwrap_or(0))
    }
}

/// Log a failed job by SQLSTATE only (messages may quote row values).
fn log_failure(job: &'static str, error: &DbError) {
    tracing::error!(job, %error, "job failed");
}

/// The result of one job, or its default after logging the failure.
fn settle<T: Default>(report: &mut JobReport, job: &'static str, result: Result<T, DbError>) -> T {
    result.unwrap_or_else(|error| {
        log_failure(job, &error);
        report.failed_jobs += 1;
        T::default()
    })
}
