//! Routine share links (link or QR).
//!
//! The link is created on the device (`Store::share_routine`), which keeps
//! only the SHA-256 of its 16-byte token and syncs it. The token travels
//! as unpadded base64url. Anyone may preview a token (minimal data, no
//! account); redeeming it needs an account and counts one use per account.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::{Bytes, ErrorCode, Secret, check};

/// Most uses a share limit may set.
pub const SHARE_USES_MAX: u32 = 100_000;

/// What the receiver of a share gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareMode {
    /// A copy.
    Copy,
    /// Later versions are offered.
    Follow,
}

impl From<myos_sync_wire::share::ShareMode> for ShareMode {
    fn from(mode: myos_sync_wire::share::ShareMode) -> Self {
        match mode {
            myos_sync_wire::share::ShareMode::Copy => Self::Copy,
            myos_sync_wire::share::ShareMode::Follow => Self::Follow,
        }
    }
}

/// `POST /v1/shares/preview` and `POST /v1/shares/redeem`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareToken {
    /// The token from the link.
    pub token: Secret,
}

/// What anyone holding the link sees: no content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharePreview {
    /// Routine name.
    pub routine_name: String,
    /// Copy or follow.
    pub mode: ShareMode,
    /// Whether loads travel.
    pub includes_loads: bool,
    /// Training days.
    pub days: u32,
    /// Exercises over every day.
    pub exercises: u32,
}

/// A redeemed share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedeemedShare {
    /// Share id (the owner's `routine_share` row).
    pub share_id: Uuid,
    /// Routine name.
    pub routine_name: String,
    /// Copy or follow.
    pub mode: ShareMode,
    /// Whether loads travel.
    pub includes_loads: bool,
    /// Version handed out (follow mode compares it later).
    pub version_id: Uuid,
    /// Routine content (TLV, store layout), loads stripped unless included.
    pub content: Bytes,
}

/// `PUT /v1/shares/{id}/limit` (owner): accounts that may redeem it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareLimit {
    /// `None` for no limit.
    pub max_uses: Option<u32>,
}

impl ShareLimit {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            self.max_uses
                .is_none_or(|uses| (1..=SHARE_USES_MAX).contains(&uses)),
        )
    }
}

/// `GET /v1/shares/{id}/uses` (owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareUses {
    /// Accounts that redeemed it.
    pub uses: u32,
    /// Limit.
    pub max_uses: Option<u32>,
}
