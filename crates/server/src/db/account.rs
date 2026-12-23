//! The account row: bootstrap, deletion with a grace period, purge, export.

use myos_api::ErrorCode;
use myos_api::account::{AccountExport, AccountInfo, DELETION_GRACE_DAYS, DeletionScheduled};
use myos_api::auth::{IdentityInfo, IdentityKind, Platform, SessionInfo};
use myos_api::deliveries::DeliveryInfo;
use myos_api::links::{AuditAction, AuditEntry, ConsentEvent, ConsentEventKind, LinkInfo};
use myos_api::orgs::{Membership, OrgRole, ProfessionalKind, ProfessionalProfile};
use myos_api::{Bytes, CycleLevel, GrantCategory};
use myos_sync_wire::category::{Category, ENTITY_CATEGORIES};
use uuid::Uuid;

use super::identity::EndReason;
use super::{Db, DbError, Scope, act_as, act_in, lock_user};
use crate::secret::random;

/// Where an account stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountState {
    /// Usable.
    Active,
    /// Deletion requested: writes are frozen until the purge or a cancel.
    PendingDeletion,
    /// Purged.
    Deleted,
}

pub(super) fn categories(codes: &[i16]) -> Vec<GrantCategory> {
    codes
        .iter()
        .filter_map(|&code| u16::try_from(code).ok().and_then(GrantCategory::from_code))
        .collect()
}

pub(super) const fn cycle_level(code: Option<i16>) -> Option<CycleLevel> {
    match code {
        Some(1) => Some(CycleLevel::Limited),
        Some(2) => Some(CycleLevel::Full),
        _ => None,
    }
}

impl Db {
    /// Create the account row of `user` if it has none (development tokens;
    /// real sign-in creates it with the identity).
    pub async fn ensure_account(&self, user: Uuid) -> Result<(), DbError> {
        let key = random::<32>()?;
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_in(&tx, Scope::Auth).await?;
        tx.execute(
            "INSERT INTO account (user_id, account_key) VALUES ($1, $2)
             ON CONFLICT (user_id) DO NOTHING",
            &[&user, &key.as_slice()],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// State of the account of `user` (no row reads as active: development
    /// tokens before their first request).
    pub async fn account_state(&self, user: Uuid) -> Result<AccountState, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_opt(
                "SELECT deleted_at IS NOT NULL, deletion_due_at IS NOT NULL
                 FROM account WHERE user_id = $1",
                &[&user],
            )
            .await?;
        tx.commit().await?;
        Ok(match row {
            Some(row) if row.get::<_, bool>(0) => AccountState::Deleted,
            Some(row) if row.get::<_, bool>(1) => AccountState::PendingDeletion,
            Some(_) | None => AccountState::Active,
        })
    }

    /// What a device needs to attach the account.
    pub async fn account(&self, user: Uuid) -> Result<AccountInfo, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_opt(
                "SELECT account_key, id_epoch, epoch_ms(created_at), epoch_ms(deletion_due_at)
                 FROM account WHERE user_id = $1 AND deleted_at IS NULL",
                &[&user],
            )
            .await?
            .ok_or(DbError::Refused(ErrorCode::NotFound))?;
        tx.commit().await?;
        Ok(AccountInfo {
            user_id: user,
            account_key: Bytes(row.get(0)),
            id_epoch: row.get(1),
            created_at_ms: row.get(2),
            deletion_due_at_ms: row.get(3),
        })
    }

    /// Request deletion: every consent and link ends now, writes freeze,
    /// and the account is purged after [`DELETION_GRACE_DAYS`]. Asking
    /// again keeps the first date.
    pub async fn schedule_deletion(&self, user: Uuid) -> Result<DeletionScheduled, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let row = tx
            .query_opt(
                "UPDATE account SET
                   deletion_requested_at = coalesce(deletion_requested_at, now()),
                   deletion_due_at = coalesce(deletion_due_at,
                                              now() + make_interval(days => $2))
                 WHERE user_id = $1 AND deleted_at IS NULL
                 RETURNING epoch_ms(deletion_due_at)",
                &[&user, &i32::from(DELETION_GRACE_DAYS)],
            )
            .await?
            .ok_or(DbError::Refused(ErrorCode::NotFound))?;
        tx.execute("SELECT consent_revoke_all()", &[]).await?;
        tx.execute(
            "SELECT push_security_notice($1)",
            &[&super::push::SECURITY_DELETION_REQUESTED],
        )
        .await?;
        tx.commit().await?;
        Ok(DeletionScheduled {
            due_at_ms: row.get(0),
        })
    }

    /// Cancel a pending deletion (ended consents stay ended).
    pub async fn cancel_deletion(&self, user: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let changed = tx
            .execute(
                "UPDATE account SET deletion_requested_at = NULL, deletion_due_at = NULL
                 WHERE user_id = $1 AND deleted_at IS NULL AND deletion_due_at IS NOT NULL",
                &[&user],
            )
            .await?;
        tx.commit().await?;
        if changed == 0 {
            return Err(DbError::Refused(ErrorCode::NotFound));
        }
        Ok(())
    }

    /// Erase everything of `user` now: synced rows category by category,
    /// receipts, summaries, deliveries, shares, invitations, the
    /// professional profile, identities. Sessions end (their devices are
    /// told the account is gone); the account row stays, without its key,
    /// as the marker of a deleted account. Consent grants and history and
    /// the read audit stay as the record of consent (ids and times only).
    /// What others keep about the account (its name on links and
    /// invitations, alert history, requests, organization places) is
    /// cleared by `purge_user_refs`.
    pub async fn purge_account(&self, user: Uuid) -> Result<(), DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        lock_user(&tx, user).await?;
        tx.execute("SELECT consent_revoke_all()", &[]).await?;
        for category in Category::ALL {
            let entities: Vec<i16> = ENTITY_CATEGORIES
                .iter()
                .filter(|(_, owner)| *owner == category)
                .filter_map(|(entity, _)| i16::try_from(*entity).ok())
                .collect();
            tx.execute(
                "DELETE FROM sync_row WHERE user_id = $1 AND entity = ANY ($2)",
                &[&user, &entities],
            )
            .await?;
        }
        for sql in [
            // Rows of entities this build does not know.
            "DELETE FROM sync_row WHERE user_id = $1",
            "DELETE FROM push_receipt WHERE user_id = $1",
            "DELETE FROM user_rev WHERE user_id = $1",
            "DELETE FROM share_index WHERE user_id = $1",
            "DELETE FROM share_use WHERE owner_id = $1",
            "DELETE FROM share_redemption WHERE redeemer_id = $1",
            "DELETE FROM client_summary WHERE client_id = $1",
            "DELETE FROM delivery WHERE client_id = $1 OR professional_id = $1",
            "DELETE FROM client_invite WHERE professional_id = $1",
            "DELETE FROM professional WHERE user_id = $1",
            "DELETE FROM identity WHERE user_id = $1",
            // The Strava link itself goes once its tokens are revoked at
            // Strava (the Strava worker ends links of deleted accounts).
            "DELETE FROM strava_activity WHERE user_id = $1",
            // Push targets go with their sessions below.
            "DELETE FROM push_event WHERE recipient = $1",
        ] {
            tx.execute(sql, &[&user]).await?;
        }
        tx.execute("SELECT purge_user_refs($1)", &[&user]).await?;
        // Every session, ended or not, tells its device the account is gone.
        tx.execute(
            "UPDATE auth_session SET device_name = NULL, device_id = '00000000-0000-0000-0000-000000000000',
               revoked_at = coalesce(revoked_at, now()), revoke_reason = $2
             WHERE user_id = $1",
            &[&user, &(EndReason::AccountDeleted as i16)],
        )
        .await?;
        tx.execute(
            "UPDATE account SET deleted_at = now(), account_key = $2,
               deletion_requested_at = coalesce(deletion_requested_at, now()),
               deletion_due_at = coalesce(deletion_due_at, now())
             WHERE user_id = $1",
            &[&user, &[0_u8; 32].as_slice()],
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Everything the server keeps about `user` besides synced rows.
    #[expect(clippy::too_many_lines, reason = "one query per part of the export")]
    pub async fn export(&self, user: Uuid) -> Result<AccountExport, DbError> {
        let mut client = self.client().await?;
        let tx = client.transaction().await?;
        act_as(&tx, user).await?;
        let account = tx
            .query_opt(
                "SELECT epoch_ms(created_at), epoch_ms(deletion_due_at)
                 FROM account WHERE user_id = $1 AND deleted_at IS NULL",
                &[&user],
            )
            .await?
            .ok_or(DbError::Refused(ErrorCode::NotFound))?;
        let identities = tx
            .query(
                "SELECT id, kind, epoch_ms(created_at), epoch_ms(last_used_at)
                 FROM identity WHERE user_id = $1 ORDER BY created_at",
                &[&user],
            )
            .await?
            .iter()
            .map(|row| {
                Ok(IdentityInfo {
                    id: row.get(0),
                    kind: IdentityKind::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
                    created_at_ms: row.get(2),
                    last_used_at_ms: row.get(3),
                })
            })
            .collect::<Result<_, DbError>>()?;
        let sessions = tx
            .query(
                "SELECT id, device_id, device_name, platform, epoch_ms(created_at),
                        epoch_ms(last_seen_at)
                 FROM auth_session WHERE user_id = $1 ORDER BY created_at",
                &[&user],
            )
            .await?
            .iter()
            .map(|row| SessionInfo {
                id: row.get(0),
                device_id: row.get(1),
                device_name: row.get(2),
                platform: Platform::from_code(row.get(3)),
                created_at_ms: row.get(4),
                last_seen_at_ms: row.get(5),
                current: false,
            })
            .collect();
        let professional = tx
            .query_opt(
                "SELECT display_name, kind FROM professional WHERE user_id = $1",
                &[&user],
            )
            .await?
            .map(|row| {
                Ok::<_, DbError>(ProfessionalProfile {
                    display_name: row.get(0),
                    kind: ProfessionalKind::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
                })
            })
            .transpose()?;
        let memberships = tx
            .query(
                "SELECT m.org_id, coalesce(o.name, ''), m.role, epoch_ms(m.joined_at)
                 FROM org_member m LEFT JOIN organization o ON o.id = m.org_id
                 WHERE m.user_id = $1 ORDER BY m.joined_at",
                &[&user],
            )
            .await?
            .iter()
            .map(|row| {
                Ok(Membership {
                    org_id: row.get(0),
                    org_name: row.get(1),
                    role: OrgRole::from_code(row.get(2)).ok_or(DbError::Corrupt)?,
                    joined_at_ms: row.get(3),
                })
            })
            .collect::<Result<_, DbError>>()?;
        let links: Vec<LinkInfo> =
            super::links::load_links(&tx, user, super::links::Side::Both, true).await?;
        let consent_events = tx
            .query(
                "SELECT grant_id, kind, access, actor_id, epoch_ms(at) FROM consent_event
                 WHERE client_id = $1 OR actor_id = $1 ORDER BY at, id",
                &[&user],
            )
            .await?
            .iter()
            .map(|row| {
                Ok(ConsentEvent {
                    grant_id: row.get(0),
                    kind: ConsentEventKind::from_code(row.get(1)).ok_or(DbError::Corrupt)?,
                    cycle_level: cycle_level(row.get(2)),
                    actor_id: row.get(3),
                    at_ms: row.get(4),
                })
            })
            .collect::<Result<_, DbError>>()?;
        let access_audit = super::links::load_audit(&tx, user).await?;
        let deliveries: Vec<DeliveryInfo> = super::links::load_deliveries(&tx, user, None).await?;
        let synced_rows: i64 = tx
            .query_one("SELECT count(*) FROM sync_row WHERE user_id = $1", &[&user])
            .await?
            .get(0);
        let push_targets = super::push::load_targets(&tx, user).await?;
        tx.commit().await?;
        Ok(AccountExport {
            user_id: user,
            created_at_ms: account.get(0),
            deletion_due_at_ms: account.get(1),
            identities,
            sessions,
            professional,
            memberships,
            links,
            consent_events,
            access_audit,
            deliveries,
            synced_rows,
            push_targets,
        })
    }
}

/// Decode an audit row.
pub(super) fn audit_entry(row: &tokio_postgres::Row) -> Result<AuditEntry, DbError> {
    let codes: Vec<i16> = row.get(2);
    Ok(AuditEntry {
        actor_id: row.get(0),
        client_id: row.get(1),
        categories: categories(&codes),
        action: AuditAction::from_code(row.get(3)).ok_or(DbError::Corrupt)?,
        rows: row.get(4),
        at_ms: row.get(5),
    })
}
