//! Types every part of the API uses.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use myos_sync_wire::category::{Category, CycleAccess};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Response header of `POST /v1/push` and `GET /v1/pull`: the server's
/// data epoch (a UUID).
///
/// A different epoch than the device last saw means
/// the server was restored from a backup and may have lost writes the
/// device already had confirmed.
pub const EPOCH_HEADER: &str = "x-myos-epoch";
/// Response header of `GET /v1/pull` when the cursor sent is above the
/// account's revision (the value): the server lost writes the device saw.
pub const CURSOR_AHEAD_HEADER: &str = "x-myos-cursor-ahead";

/// Largest JSON request body the server reads.
pub const BODY_LIMIT: usize = 512 * 1024;

/// Why a request failed. Serialised as `snake_case` strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// No valid access token: refresh or sign in again.
    Unauthorized,
    /// The account was deleted: wipe local data.
    AccountDeleted,
    /// The caller may not do this.
    Forbidden,
    /// Nothing with that id the caller may see.
    NotFound,
    /// The request conflicts with the current state.
    Conflict,
    /// A field is missing, malformed or out of range.
    InvalidRequest,
    /// The body is larger than allowed.
    TooLarge,
    /// Too many requests: retry later.
    RateLimited,
    /// The identity belongs to another account.
    IdentityInUse,
    /// The last identity of an account cannot be removed.
    LastIdentity,
    /// An ID token, refresh token or invitation is not valid.
    InvalidToken,
    /// The one-time code is wrong, expired or used up.
    InvalidCode,
    /// The sign-in nonce is unknown, expired or used.
    InvalidNonce,
    /// The identity provider did not answer.
    ProviderUnavailable,
    /// The server is not configured for that provider.
    ProviderNotConfigured,
    /// The account is scheduled for deletion: writes are frozen.
    DeletionPending,
    /// The organization has no free professional seat.
    SeatLimit,
    /// The organization has no room for another client.
    ClientLimit,
    /// No live link between that client and professional.
    LinkInactive,
    /// No live consent covers that data.
    NoGrant,
    /// The share link does not exist, expired or was revoked.
    ShareUnavailable,
    /// The share link reached its use limit.
    ShareExhausted,
    /// The action needs a recent sign-in: re-check the session's owner
    /// (`POST /v1/auth/reauth/*`) and try again.
    ReauthRequired,
    /// The server failed.
    Internal,
}

/// Body of every error response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// What failed.
    pub error: ErrorCode,
}

/// A secret string (token, code): never printed by `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub String);

impl Secret {
    /// The secret text.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// Binary data, standard base64 in JSON.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Bytes(pub Vec<u8>);

impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bytes({} bytes)", self.0.len())
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD
            .decode(text.as_bytes())
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

/// A data category a client can grant a professional. Settings and a
/// professional's own notes are not representable: they are never granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantCategory {
    /// Sessions, sets, exercises, routines, plan.
    Training,
    /// Profile, measurements, body goals.
    Body,
    /// Meals, foods, nutrition plans.
    Diet,
    /// Daily check-in.
    Wellbeing,
    /// Menstrual cycle (always asked on its own, with a level).
    Cycle,
}

impl GrantCategory {
    /// Every grantable category.
    pub const ALL: [Self; 5] = [
        Self::Training,
        Self::Body,
        Self::Diet,
        Self::Wellbeing,
        Self::Cycle,
    ];

    /// The wire category.
    #[must_use]
    pub const fn category(self) -> Category {
        match self {
            Self::Training => Category::Training,
            Self::Body => Category::Body,
            Self::Diet => Category::Diet,
            Self::Wellbeing => Category::Wellbeing,
            Self::Cycle => Category::Cycle,
        }
    }

    /// The grantable category of a wire category.
    #[must_use]
    pub const fn from_category(category: Category) -> Option<Self> {
        match category {
            Category::Training => Some(Self::Training),
            Category::Body => Some(Self::Body),
            Category::Diet => Some(Self::Diet),
            Category::Wellbeing => Some(Self::Wellbeing),
            Category::Cycle => Some(Self::Cycle),
            Category::Settings | Category::Practice => None,
        }
    }

    /// Stable code (the wire category's).
    #[must_use]
    pub const fn code(self) -> u16 {
        self.category().code()
    }

    /// Category of `code`, when it can be granted.
    #[must_use]
    pub fn from_code(code: u16) -> Option<Self> {
        Category::from_code(code).and_then(Self::from_category)
    }
}

/// Access level of a cycle grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CycleLevel {
    /// Only the state of the day and its training weight.
    Limited,
    /// Dates, symptoms and forecast.
    Full,
}

impl CycleLevel {
    /// The wire level.
    #[must_use]
    pub const fn access(self) -> CycleAccess {
        match self {
            Self::Limited => CycleAccess::Limited,
            Self::Full => CycleAccess::Full,
        }
    }

    /// Level of a wire access.
    #[must_use]
    pub const fn from_access(access: CycleAccess) -> Self {
        match access {
            CycleAccess::Limited => Self::Limited,
            CycleAccess::Full => Self::Full,
        }
    }
}

/// Whether `text` is a display text of 1 to `max` characters without
/// control characters or surrounding blanks.
#[must_use]
pub fn valid_text(text: &str, max: usize) -> bool {
    let length = text.chars().count();
    (1..=max).contains(&length) && text.trim() == text && !text.chars().any(char::is_control)
}

/// `Err(InvalidRequest)` unless `ok`.
pub(crate) const fn check(ok: bool) -> Result<(), ErrorCode> {
    if ok {
        Ok(())
    } else {
        Err(ErrorCode::InvalidRequest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_and_categories_are_snake_case() {
        let json = serde_json::to_string(&ErrorBody {
            error: ErrorCode::AccountDeleted,
        })
        .expect("serialises");
        assert_eq!(json, r#"{"error":"account_deleted"}"#);
        assert_eq!(
            serde_json::to_string(&GrantCategory::Wellbeing).expect("serialises"),
            r#""wellbeing""#
        );
        for category in GrantCategory::ALL {
            assert_eq!(GrantCategory::from_code(category.code()), Some(category));
        }
        assert_eq!(GrantCategory::from_code(6), None, "settings");
        assert_eq!(GrantCategory::from_code(7), None, "practice");
    }

    #[test]
    fn bytes_are_base64_and_secrets_stay_out_of_debug() {
        let json = serde_json::to_string(&Bytes(vec![1, 2, 3])).expect("serialises");
        assert_eq!(json, r#""AQID""#);
        let back: Bytes = serde_json::from_str(&json).expect("parses");
        assert_eq!(back.0, vec![1, 2, 3]);
        assert!(serde_json::from_str::<Bytes>(r#""!!""#).is_err());
        assert_eq!(format!("{:?}", Secret("hunter2".into())), "Secret(..)");
    }

    #[test]
    fn display_text_rules() {
        assert!(valid_text("Coach Ana", 80));
        assert!(!valid_text("", 80));
        assert!(!valid_text(" padded", 80));
        assert!(!valid_text("line\nbreak", 80));
        assert!(!valid_text(&"x".repeat(81), 80));
    }
}
