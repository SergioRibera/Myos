//! Accounts, identities, sign-in material and sessions in the database.

use myos_api::ErrorCode;
use myos_api::auth::{DeviceInfo, IdentityInfo, IdentityKind, Platform, SessionInfo};
use tokio_postgres::Transaction;
use uuid::Uuid;

use super::{Db, DbError, Scope, act_as, act_in};
use crate::secret::{Keyed, Token, random};

/// Lifetime of an access token.
pub const ACCESS_TTL_S: u32 = 15 * 60;
/// Lifetime of a refresh token (renewed on every rotation).
pub const REFRESH_TTL_S: u32 = 60 * 24 * 3600;
/// Lifetime of a sign-in nonce.
pub const NONCE_TTL_S: u32 = 10 * 60;
/// Lifetime of a mailed code.
pub const CODE_TTL_S: u32 = 10 * 60;
/// Codes mailed to one address per hour at most.
pub const CODES_PER_HOUR: i64 = 5;
/// Wrong tries of one code before it stops working.
pub const CODE_ATTEMPTS: i16 = 5;

/// Why a session ended (`auth_session.revoke_reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndReason {
    /// Signed out on the device.
    SignedOut = 1,
    /// Signed out everywhere.
    Everywhere = 2,
    /// A used refresh token came back: the family is compromised.
    RefreshReused = 3,
    /// Removed from another device.
    Removed = 4,
    /// The account was deleted.
    AccountDeleted = 5,
}

/// What an access token is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// A live session.
    User {
        /// Account.
        user: Uuid,
        /// Session.
        session: Uuid,
    },
    /// The session belonged to a deleted account.
    Deleted,
    /// Unknown, expired or ended.
    Invalid,
}

/// What a refresh did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refreshed {
    /// New tokens are live.
    Rotated {
        /// Account.
        user: Uuid,
        /// Session.
        session: Uuid,
    },
    /// The token was already used: the session is ended.
    Reused,
    /// The session belonged to a deleted account.
    Deleted,
    /// Unknown, expired or ended.
    Invalid,
}

async fn insert_session(
    tx: &Transaction<'_>,
    user: Uuid,
    device: &DeviceInfo,
    access: &Token,
    refresh: &Token,
) -> Result<Uuid, DbError> {
    let id = Uuid::now_v7();
    tx.execute(
        "INSERT INTO auth_session
           (id, user_id, device_id, device_name, platform, access_hash, access_expires_at,
            refresh_hash, refresh_expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7),
                 $8, now() + make_interval(secs => $9))",
        &[
            &id,
            &user,
            &device.device_id,
            &device.name,
            &device.platform.code(),
            &access.hash.as_slice(),
            &f64::from(ACCESS_TTL_S),
            &refresh.hash.as_slice(),
            &f64::from(REFRESH_TTL_S),
        ],
    )
    .await?;
    Ok(id)
}

impl Db {
    /// Keep a fresh nonce's hash until it is used or expires.
    pub(crate) async fn store_nonce(&self, hash: &[u8; 32]) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        tx.execute(
            "INSERT INTO auth_nonce (hash, expires_at)
             VALUES ($1, now() + make_interval(secs => $2))",
            &[&hash.as_slice(), &f64::from(NONCE_TTL_S)],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Use up a nonce: `true` when it was live.
    pub(crate) async fn take_nonce(&self, hash: &[u8; 32]) -> Result<bool, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        let live = tx
            .query_opt(
                "DELETE FROM auth_nonce WHERE hash = $1 RETURNING expires_at > now()",
                &[&hash.as_slice()],
            )
            .await?
            .is_some_and(|row| row.get(0));
        tx.commit().await?;
        Ok(live)
    }

    /// Sign in with an identity: the account it belongs to (created with
    /// the identity when new) gets a session for `device`. Returns the
    /// user, whether the account was created and the session.
    pub(crate) async fn sign_in(
        &self,
        kind: IdentityKind,
        subject: &str,
        device: &DeviceInfo,
        access: &Token,
        refresh: &Token,
    ) -> Result<(Uuid, bool, Uuid), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        let known = tx
            .query_opt(
                "UPDATE identity SET last_used_at = now()
                 WHERE kind = $1 AND subject = $2 RETURNING user_id",
                &[&kind.code(), &subject],
            )
            .await?;
        let (user, created) = if let Some(row) = known {
            (row.get(0), false)
        } else {
            let user = Uuid::now_v7();
            let key = random::<32>()?;
            tx.execute(
                "INSERT INTO account (user_id, account_key) VALUES ($1, $2)",
                &[&user, &key.as_slice()],
            )
            .await?;
            tx.execute(
                "INSERT INTO identity (id, user_id, kind, subject) VALUES ($1, $2, $3, $4)",
                &[&Uuid::now_v7(), &user, &kind.code(), &subject],
            )
            .await?;
            (user, true)
        };
        let session = insert_session(&tx, user, device, access, refresh).await?;
        tx.commit().await?;
        Ok((user, created, session))
    }

    /// Record a mailed code; `false` (nothing stored) when the address had
    /// [`CODES_PER_HOUR`] codes in the last hour.
    pub(crate) async fn issue_code(
        &self,
        email: &[u8; 32],
        mac: &[u8; 32],
    ) -> Result<bool, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        // One address at a time, so concurrent requests cannot pass the
        // limit together.
        tx.execute(
            "SELECT pg_advisory_xact_lock(hashtextextended(encode($1, 'hex'), 7420))",
            &[&email.as_slice()],
        )
        .await?;
        let recent: i64 = tx
            .query_one(
                "SELECT count(*) FROM email_code
                 WHERE email_hash = $1 AND created_at > now() - interval '1 hour'",
                &[&email.as_slice()],
            )
            .await?
            .get(0);
        if recent >= CODES_PER_HOUR {
            return Ok(false);
        }
        // A new code replaces the earlier ones.
        tx.execute(
            "UPDATE email_code SET consumed_at = now()
             WHERE email_hash = $1 AND consumed_at IS NULL",
            &[&email.as_slice()],
        )
        .await?;
        tx.execute(
            "INSERT INTO email_code (id, email_hash, code_mac, expires_at)
             VALUES ($1, $2, $3, now() + make_interval(secs => $4))",
            &[
                &Uuid::now_v7(),
                &email.as_slice(),
                &mac.as_slice(),
                &f64::from(CODE_TTL_S),
            ],
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Check `code` against the live code of `email`; a match uses it up,
    /// a miss counts against [`CODE_ATTEMPTS`].
    pub(crate) async fn check_code(
        &self,
        keyed: &Keyed,
        email: &[u8; 32],
        code: &str,
    ) -> Result<bool, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        let Some(row) = tx
            .query_opt(
                "SELECT id, code_mac FROM email_code
                 WHERE email_hash = $1 AND consumed_at IS NULL AND expires_at > now()
                   AND attempts < $2
                 ORDER BY created_at DESC LIMIT 1 FOR UPDATE",
                &[&email.as_slice(), &CODE_ATTEMPTS],
            )
            .await?
        else {
            return Ok(false);
        };
        let id: Uuid = row.get(0);
        let mac: Vec<u8> = row.get(1);
        let matches = keyed.code_matches(email, code, &mac);
        let sql = if matches {
            "UPDATE email_code SET consumed_at = now() WHERE id = $1"
        } else {
            "UPDATE email_code SET attempts = attempts + 1 WHERE id = $1"
        };
        tx.execute(sql, &[&id]).await?;
        tx.commit().await?;
        Ok(matches)
    }

    /// Rotate the refresh token `old`: the session gets `access` and
    /// `refresh`. A token already rotated away ends its session.
    pub(crate) async fn refresh(
        &self,
        old: &[u8; 32],
        access: &Token,
        refresh: &Token,
    ) -> Result<Refreshed, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        let current = tx
            .query_opt(
                "SELECT s.id, s.user_id, s.revoked_at IS NOT NULL, s.revoke_reason,
                        s.refresh_expires_at > now(), a.deleted_at IS NOT NULL
                 FROM auth_session s JOIN account a ON a.user_id = s.user_id
                 WHERE s.refresh_hash = $1 FOR UPDATE OF s",
                &[&old.as_slice()],
            )
            .await?;
        let outcome = if let Some(row) = current {
            let session: Uuid = row.get(0);
            let user: Uuid = row.get(1);
            let revoked: bool = row.get(2);
            let reason: Option<i16> = row.get(3);
            let live: bool = row.get(4);
            let deleted: bool = row.get(5);
            if deleted || reason == Some(EndReason::AccountDeleted as i16) {
                Refreshed::Deleted
            } else if revoked || !live {
                Refreshed::Invalid
            } else {
                tx.execute(
                    "INSERT INTO auth_refresh_used (hash, session_id) VALUES ($1, $2)",
                    &[&old.as_slice(), &session],
                )
                .await?;
                tx.execute(
                    "UPDATE auth_session SET
                       access_hash = $2, access_expires_at = now() + make_interval(secs => $3),
                       refresh_hash = $4, refresh_expires_at = now() + make_interval(secs => $5),
                       last_seen_at = now()
                     WHERE id = $1",
                    &[
                        &session,
                        &access.hash.as_slice(),
                        &f64::from(ACCESS_TTL_S),
                        &refresh.hash.as_slice(),
                        &f64::from(REFRESH_TTL_S),
                    ],
                )
                .await?;
                Refreshed::Rotated { user, session }
            }
        } else {
            let reused = tx
                .query_opt(
                    "UPDATE auth_session s SET revoked_at = now(), revoke_reason = $2
                     FROM auth_refresh_used u
                     WHERE u.hash = $1 AND s.id = u.session_id AND s.revoked_at IS NULL
                     RETURNING s.revoked_at",
                    &[&old.as_slice(), &(EndReason::RefreshReused as i16)],
                )
                .await;
            match reused {
                Ok(Some(_)) => Refreshed::Reused,
                // The session already ended: still a reuse.
                Ok(None) => {
                    let known = tx
                        .query_opt(
                            "SELECT 1 FROM auth_refresh_used WHERE hash = $1",
                            &[&old.as_slice()],
                        )
                        .await?
                        .is_some();
                    if known {
                        Refreshed::Reused
                    } else {
                        Refreshed::Invalid
                    }
                }
                Err(error) => return Err(error.into()),
            }
        };
        tx.commit().await?;
        Ok(outcome)
    }

    /// The session an access token belongs to.
    pub async fn resolve_access(&self, hash: &[u8; 32]) -> Result<Access, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        let Some(row) = tx
            .query_opt(
                "SELECT s.id, s.user_id, s.revoked_at IS NULL, s.revoke_reason,
                        s.access_expires_at > now(), a.deleted_at IS NOT NULL,
                        s.last_seen_at < now() - interval '5 minutes'
                 FROM auth_session s JOIN account a ON a.user_id = s.user_id
                 WHERE s.access_hash = $1",
                &[&hash.as_slice()],
            )
            .await?
        else {
            return Ok(Access::Invalid);
        };
        let session: Uuid = row.get(0);
        let user: Uuid = row.get(1);
        let open: bool = row.get(2);
        let reason: Option<i16> = row.get(3);
        let live: bool = row.get(4);
        let deleted: bool = row.get(5);
        let stale: bool = row.get(6);
        let access = if deleted || reason == Some(EndReason::AccountDeleted as i16) {
            Access::Deleted
        } else if open && live {
            if stale {
                tx.execute(
                    "UPDATE auth_session SET last_seen_at = now() WHERE id = $1",
                    &[&session],
                )
                .await?;
            }
            Access::User { user, session }
        } else {
            Access::Invalid
        };
        tx.commit().await?;
        Ok(access)
    }

    /// The account's live sessions, newest first.
    pub(crate) async fn sessions(
        &self,
        user: Uuid,
        current: Option<Uuid>,
    ) -> Result<Vec<SessionInfo>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let rows = tx
            .query(
                "SELECT id, device_id, device_name, platform, epoch_ms(created_at),
                        epoch_ms(last_seen_at)
                 FROM auth_session
                 WHERE user_id = $1 AND revoked_at IS NULL AND refresh_expires_at > now()
                 ORDER BY created_at DESC",
                &[&user],
            )
            .await?;
        tx.commit().await?;
        Ok(rows
            .iter()
            .map(|row| {
                let id: Uuid = row.get(0);
                SessionInfo {
                    id,
                    device_id: row.get(1),
                    device_name: row.get(2),
                    platform: Platform::from_code(row.get(3)),
                    created_at_ms: row.get(4),
                    last_seen_at_ms: row.get(5),
                    current: Some(id) == current,
                }
            })
            .collect())
    }

    /// End one session of the account.
    pub(crate) async fn end_session(
        &self,
        user: Uuid,
        session: Uuid,
        reason: EndReason,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let ended = tx
            .execute(
                "UPDATE auth_session SET revoked_at = now(), revoke_reason = $3
                 WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
                &[&session, &user, &(reason as i16)],
            )
            .await?;
        tx.commit().await?;
        if ended == 0 {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        Ok(())
    }

    /// End every live session of the account.
    pub(crate) async fn end_sessions(&self, user: Uuid, reason: EndReason) -> Result<u64, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let ended = tx
            .execute(
                "UPDATE auth_session SET revoked_at = now(), revoke_reason = $2
                 WHERE user_id = $1 AND revoked_at IS NULL",
                &[&user, &(reason as i16)],
            )
            .await?;
        tx.commit().await?;
        Ok(ended)
    }

    /// Identities linked to the account.
    pub(crate) async fn identities(&self, user: Uuid) -> Result<Vec<IdentityInfo>, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let rows = tx
            .query(
                "SELECT id, kind, epoch_ms(created_at), epoch_ms(last_used_at)
                 FROM identity WHERE user_id = $1 ORDER BY created_at",
                &[&user],
            )
            .await?;
        tx.commit().await?;
        rows.iter()
            .map(|row| {
                Ok(IdentityInfo {
                    id: row.get(0),
                    kind: IdentityKind::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
                    created_at_ms: row.get(2),
                    last_used_at_ms: row.get(3),
                })
            })
            .collect()
    }

    /// Link another identity to the account; refused when it belongs to
    /// another account. Linking one already linked here is a no-op.
    pub(crate) async fn link_identity(
        &self,
        user: Uuid,
        kind: IdentityKind,
        subject: &str,
    ) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        let owner = tx
            .query_opt(
                "SELECT user_id FROM identity WHERE kind = $1 AND subject = $2",
                &[&kind.code(), &subject],
            )
            .await?
            .map(|row| row.get::<_, Uuid>(0));
        match owner {
            Some(owner) if owner == user => {}
            Some(_) => return Err(DbError::Refused(ErrorCode::IdentityInUse)),
            None => {
                tx.execute(
                    "INSERT INTO identity (id, user_id, kind, subject) VALUES ($1, $2, $3, $4)",
                    &[&Uuid::now_v7(), &user, &kind.code(), &subject],
                )
                .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// Remove an identity; the last one stays (the account would be
    /// unreachable).
    pub(crate) async fn unlink_identity(&self, user: Uuid, identity: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let count: i64 = tx
            .query_one(
                "SELECT count(*) FROM (SELECT 1 FROM identity WHERE user_id = $1 FOR UPDATE) i",
                &[&user],
            )
            .await?
            .get(0);
        let exists = tx
            .query_opt(
                "SELECT 1 FROM identity WHERE id = $1 AND user_id = $2",
                &[&identity, &user],
            )
            .await?
            .is_some();
        if !exists {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        if count <= 1 {
            return Err(DbError::Refused(ErrorCode::LastIdentity));
        }
        tx.execute(
            "DELETE FROM identity WHERE id = $1 AND user_id = $2",
            &[&identity, &user],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
