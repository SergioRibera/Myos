//! Background jobs. Each one is idempotent and runs in its own transaction
//! under a transaction-scoped advisory lock, so several server instances
//! may run them at once without doing the work twice.

use uuid::Uuid;

use super::{Db, DbError, Scope, act_as, act_in, lock_user};

/// Advisory lock keys of the jobs.
const LOCK_EXPIRE: i64 = 7501;
const LOCK_AUTH: i64 = 7502;
const LOCK_DELETIONS: i64 = 7503;
const LOCK_TOMBSTONES: i64 = 7504;

/// Accounts handled per run (the rest wait for the next run).
const BATCH: i64 = 100;

/// What one run of the jobs did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobReport {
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

    /// Run every job once; tombstones older than `tombstone_days` go.
    pub async fn run_jobs(&self, tombstone_days: i32) -> Result<JobReport, DbError> {
        Ok(JobReport {
            expired_grants: self.expire_grants().await?,
            auth_purged: self.purge_auth().await?,
            accounts_purged: self.purge_due_accounts().await?,
            tombstones_purged: self.purge_tombstones(tombstone_days).await?,
            receipts_purged: self.purge_receipts().await?,
        })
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
        for sql in [
            "DELETE FROM auth_nonce WHERE expires_at < now()",
            "DELETE FROM email_code WHERE created_at < now() - interval '1 day'",
            "DELETE FROM auth_refresh_used WHERE used_at < now() - interval '90 days'",
            // Targets of sessions past their refresh expiry (ended sessions
            // take theirs at once).
            "DELETE FROM push_target t USING auth_session s
             WHERE s.id = t.session_id AND s.refresh_expires_at < now()",
            "DELETE FROM auth_session
             WHERE (revoked_at < now() - interval '90 days' AND revoke_reason <> 5)
                OR (revoked_at IS NULL AND refresh_expires_at < now() - interval '90 days')",
        ] {
            purged += tx.execute(sql, &[]).await?;
        }
        tx.commit().await?;
        Ok(purged)
    }

    /// Purge accounts whose deletion grace period is over.
    pub async fn purge_due_accounts(&self) -> Result<u32, DbError> {
        let due: Vec<Uuid> = {
            let mut client = self.client().await?;
            let tx = client.transaction().await?;
            act_in(&tx, Scope::Maintenance).await?;
            if !Self::job_lock(&tx, LOCK_DELETIONS).await? {
                return Ok(0);
            }
            let rows = tx
                .query(
                    "SELECT user_id FROM account
                     WHERE deletion_due_at <= now() AND deleted_at IS NULL
                     ORDER BY deletion_due_at LIMIT $1",
                    &[&BATCH],
                )
                .await?;
            tx.commit().await?;
            rows.iter().map(|row| row.get(0)).collect()
        };
        let mut purged = 0;
        for user in due {
            // Each purge is one transaction; a purged account is not listed
            // again, so a crash in between only leaves work for next time.
            self.purge_account(user).await?;
            purged += 1;
        }
        Ok(purged)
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
            purged += u64::try_from(count).unwrap_or(0);
        }
        Ok(purged)
    }
}
