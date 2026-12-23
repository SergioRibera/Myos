//! The account: bootstrap, deletion with a grace period, export of what the
//! server keeps about it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::{IdentityInfo, SessionInfo};
use crate::common::Bytes;
use crate::deliveries::DeliveryInfo;
use crate::links::{AuditEntry, ConsentEvent, LinkInfo};
use crate::orgs::{Membership, ProfessionalProfile};

/// Days between a deletion request and the purge.
pub const DELETION_GRACE_DAYS: u16 = 30;

/// `GET /v1/account`: what a device needs to attach the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    /// Account id (the sync user).
    pub user_id: Uuid,
    /// 32-byte key that natural-key row ids are derived from: every device
    /// of the account rewrites its ids with it once (`attach_account`).
    pub account_key: Bytes,
    /// Generation of the account key; a change means devices rewrite their
    /// natural ids again.
    pub id_epoch: i32,
    /// Created at.
    pub created_at_ms: i64,
    /// When a requested deletion purges the account; writes are frozen
    /// until then or until it is cancelled.
    pub deletion_due_at_ms: Option<i64>,
}

/// `POST /v1/account/deletion` answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletionScheduled {
    /// When the purge runs.
    pub due_at_ms: i64,
}

/// `GET /v1/account/export`: everything the server keeps about the account
/// besides the synced rows (those come through the sync feed and the
/// device's own export).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountExport {
    /// Account id.
    pub user_id: Uuid,
    /// Created at.
    pub created_at_ms: i64,
    /// Pending deletion.
    pub deletion_due_at_ms: Option<i64>,
    /// Linked identities (kinds and times; no subject).
    pub identities: Vec<IdentityInfo>,
    /// Signed-in devices.
    pub sessions: Vec<SessionInfo>,
    /// Professional profile, if any.
    pub professional: Option<ProfessionalProfile>,
    /// Organization memberships.
    pub memberships: Vec<Membership>,
    /// Links as a client or as a professional, with their grants.
    pub links: Vec<LinkInfo>,
    /// Consent history of grants the account gave or holds.
    pub consent_events: Vec<ConsentEvent>,
    /// Reads of the account's data by professionals.
    pub access_audit: Vec<AuditEntry>,
    /// Deliveries received and sent.
    pub deliveries: Vec<DeliveryInfo>,
    /// Number of synced rows the server holds.
    pub synced_rows: i64,
    /// Push targets of the account's sessions (never their endpoints).
    #[serde(default)]
    pub push_targets: Vec<crate::push::PushTargetInfo>,
}
