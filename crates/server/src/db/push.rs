//! Push targets of sessions and the send queue (`migrations/0009_push.sql`).

use myos_api::ErrorCode;
use myos_api::push::{PushLanguage, PushProvider, PushTargetInfo, PushTopic, RegisterPush};
use tokio_postgres::Transaction;
use uuid::Uuid;

use super::{Db, DbError, Scope, act_as, act_in};

/// What an event is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushEventKind {
    /// A professional sent the recipient something (ref: the delivery).
    Delivery,
    /// A professional asks the recipient for more data (ref: the request).
    AccessRequest,
    /// A new alert on a client's card (ref: the client, with its kind).
    ClientAlert(i16),
    /// The account's deletion is near (with the days left).
    DeletionReminder(i16),
    /// The account's security changed (one of the `SECURITY_*` details).
    Security(i16),
}

/// Security notice: an identity was linked.
pub const SECURITY_IDENTITY_LINKED: i16 = 1;
/// Security notice: an identity was removed.
pub const SECURITY_IDENTITY_REMOVED: i16 = 2;
/// Security notice: the account's deletion was requested.
pub const SECURITY_DELETION_REQUESTED: i16 = 3;

impl PushEventKind {
    const fn from_row(kind: i16, detail: Option<i16>) -> Option<Self> {
        match (kind, detail) {
            (1, None) => Some(Self::Delivery),
            (2, None) => Some(Self::AccessRequest),
            (3, Some(alert)) => Some(Self::ClientAlert(alert)),
            (4, Some(days)) => Some(Self::DeletionReminder(days)),
            (5, Some(detail)) => Some(Self::Security(detail)),
            _ => None,
        }
    }
}

/// A claimed send: one event for one target. Its endpoint and keys are
/// bearer capabilities and never logged.
pub struct PushJob {
    /// Job id.
    pub id: i64,
    /// Attempts so far, this one included.
    pub attempts: i16,
    /// What it is about.
    pub kind: PushEventKind,
    /// The delivery, request, client or account it is about.
    pub reference: Uuid,
    /// The event (one notification id per event).
    pub event: i64,
    /// The session whose target it goes to.
    pub session: Uuid,
    /// Provider.
    pub provider: PushProvider,
    /// Endpoint URL.
    pub endpoint: String,
    /// The device's public key.
    pub p256dh: Vec<u8>,
    /// The device's authentication secret.
    pub auth: Vec<u8>,
    /// Language of the texts.
    pub language: PushLanguage,
}

impl std::fmt::Debug for PushJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushJob")
            .field("id", &self.id)
            .field("attempts", &self.attempts)
            .field("kind", &self.kind)
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

fn topics_of(codes: &[i16]) -> Vec<PushTopic> {
    codes
        .iter()
        .filter_map(|code| PushTopic::from_code(*code))
        .collect()
}

/// The push targets of `user`, for the export.
pub(super) async fn load_targets(
    tx: &Transaction<'_>,
    user: Uuid,
) -> Result<Vec<PushTargetInfo>, DbError> {
    tx.query(
        "SELECT session_id, provider, topics, language, epoch_ms(created_at),
                epoch_ms(updated_at)
         FROM push_target WHERE user_id = $1 ORDER BY created_at",
        &[&user],
    )
    .await?
    .iter()
    .map(|row| {
        let topics: Vec<i16> = row.get(2);
        Ok(PushTargetInfo {
            session_id: row.get(0),
            provider: PushProvider::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
            topics: topics_of(&topics),
            language: PushLanguage::from_code(row.get(3)).ok_or(DbError::Corrupt)?,
            created_at_ms: row.get(4),
            updated_at_ms: row.get(5),
        })
    })
    .collect()
}

impl Db {
    /// Register the push target of `session` (validated by the caller).
    pub(crate) async fn register_push_target(
        &self,
        user: Uuid,
        session: Uuid,
        request: &RegisterPush,
    ) -> Result<(), DbError> {
        let (p256dh, auth) = request.keys().map_err(DbError::Refused)?;
        let topics: Vec<i16> = request.topics.iter().map(|topic| topic.code()).collect();
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        tx.execute(
            "SELECT push_target_register($1, $2, $3, $4, $5, $6, $7)",
            &[
                &session,
                &request.provider.code(),
                &request.endpoint.expose(),
                &p256dh.as_slice(),
                &auth.as_slice(),
                &topics,
                &request.language.code(),
            ],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remove the push target of `session`.
    pub(crate) async fn delete_push_target(
        &self,
        user: Uuid,
        session: Uuid,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let removed = tx
            .execute(
                "DELETE FROM push_target WHERE session_id = $1 AND user_id = $2",
                &[&session, &user],
            )
            .await?;
        tx.commit().await?;
        if removed == 0 {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        Ok(())
    }

    /// Fan due events out and claim up to `limit` due jobs (each leased
    /// for five minutes).
    pub async fn claim_push_jobs(&self, limit: i32) -> Result<Vec<PushJob>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        let rows = tx.query("SELECT * FROM push_claim($1)", &[&limit]).await?;
        tx.commit().await?;
        rows.iter()
            .map(|row| {
                Ok(PushJob {
                    id: row.get(0),
                    attempts: row.get(1),
                    kind: PushEventKind::from_row(row.get(2), row.get(4))
                        .ok_or(DbError::Corrupt)?,
                    reference: row.get(3),
                    event: row.get(5),
                    session: row.get(6),
                    provider: PushProvider::from_code(row.get(7)).ok_or(DbError::Corrupt)?,
                    endpoint: row.get(8),
                    p256dh: row.get(9),
                    auth: row.get(10),
                    language: PushLanguage::from_code(row.get(11)).ok_or(DbError::Corrupt)?,
                })
            })
            .collect()
    }

    /// The job was sent, or will never be: forget it.
    pub async fn finish_push_job(&self, job: i64) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute("DELETE FROM push_job WHERE id = $1", &[&job])
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Try the job again in `after_s` seconds.
    pub async fn retry_push_job(&self, job: i64, after_s: u32) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute(
            "UPDATE push_job SET next_at = now() + make_interval(secs => $2) WHERE id = $1",
            &[&job, &f64::from(after_s)],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The push service says the target is gone: delete it (its jobs go
    /// with it).
    pub async fn drop_push_target(&self, session: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Maintenance).await?;
        tx.execute("DELETE FROM push_target WHERE session_id = $1", &[&session])
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
