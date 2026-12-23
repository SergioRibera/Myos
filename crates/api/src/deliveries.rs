//! What a professional sends a linked client.
//!
//! A routine, a nutrition plan, a proposed periodization or a comment. The client accepts (the app then
//! keeps it as the client's own copy) or dismisses it; accepted copies stay
//! with the client when the link ends.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::{Bytes, ErrorCode, GrantCategory, check, valid_text};

/// Longest title.
pub const TITLE_MAX: usize = 120;
/// Largest content (a routine or plan content record, or comment text).
pub const CONTENT_MAX: usize = 256 * 1024;
/// Longest comment.
pub const COMMENT_MAX: usize = 4000;

/// What is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryKind {
    /// Routine content (TLV, store layout).
    Routine,
    /// Nutrition plan content (TLV, store layout).
    NutritionPlan,
    /// Proposed plan phases (TLV list).
    Periodization,
    /// A comment (UTF-8 text), optionally about one of the client's rows.
    Comment,
    /// A progress report ([`crate::report::Report`], JSON).
    Report,
}

impl DeliveryKind {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Routine => 1,
            Self::NutritionPlan => 2,
            Self::Periodization => 3,
            Self::Comment => 4,
            Self::Report => 5,
        }
    }

    /// Kind of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Routine),
            2 => Some(Self::NutritionPlan),
            3 => Some(Self::Periodization),
            4 => Some(Self::Comment),
            5 => Some(Self::Report),
            _ => None,
        }
    }

    /// The grant the professional needs to send it.
    #[must_use]
    pub const fn category(self) -> GrantCategory {
        match self {
            Self::Routine | Self::Periodization | Self::Comment | Self::Report => {
                GrantCategory::Training
            }
            Self::NutritionPlan => GrantCategory::Diet,
        }
    }
}

/// `POST /v1/pro/clients/{client}/deliveries`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateDelivery {
    /// Kind.
    pub kind: DeliveryKind,
    /// Title shown to the client.
    pub title: String,
    /// Content.
    pub content: Bytes,
    /// Entity code of the client row a comment is about.
    pub about_entity: Option<u16>,
    /// Id of that row; for a routine, the professional's own routine it
    /// was sent from (versions sent later follow it).
    pub about_id: Option<Uuid>,
    /// A routine whose later versions reach the client on their own
    /// ("Seguir mis cambios"); a copy otherwise.
    #[serde(default)]
    pub follow: bool,
    /// The client sees it from this instant on ("Empieza lunes"); now
    /// when absent.
    #[serde(default)]
    pub deliver_at_ms: Option<i64>,
}

impl CreateDelivery {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        let content_ok = match self.kind {
            DeliveryKind::Comment => {
                std::str::from_utf8(&self.content.0).is_ok_and(|text| valid_text(text, COMMENT_MAX))
            }
            DeliveryKind::Routine | DeliveryKind::NutritionPlan | DeliveryKind::Periodization => {
                !self.content.0.is_empty() && self.content.0.len() <= CONTENT_MAX
            }
            DeliveryKind::Report => {
                self.content.0.len() <= CONTENT_MAX
                    && crate::report::Report::from_bytes(&self.content.0)
                        .is_ok_and(|report| report.validate().is_ok())
            }
        };
        check(
            valid_text(&self.title, TITLE_MAX)
                && content_ok
                && match self.kind {
                    // A comment may be about one of the client's rows.
                    DeliveryKind::Comment => self.about_entity.is_some() == self.about_id.is_some(),
                    // A routine names the professional's routine it came from.
                    DeliveryKind::Routine => self.about_entity.is_none(),
                    DeliveryKind::NutritionPlan
                    | DeliveryKind::Periodization
                    | DeliveryKind::Report => {
                        self.about_entity.is_none() && self.about_id.is_none()
                    }
                }
                && (!self.follow || self.kind == DeliveryKind::Routine && self.about_id.is_some())
                && self.deliver_at_ms.is_none_or(|at| at > 0),
        )
    }
}

/// State of a delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    /// Not answered yet.
    Pending,
    /// Kept by the client.
    Accepted,
    /// Dismissed by the client.
    Dismissed,
    /// Withdrawn by the professional before an answer.
    Withdrawn,
}

impl DeliveryState {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Pending => 1,
            Self::Accepted => 2,
            Self::Dismissed => 3,
            Self::Withdrawn => 4,
        }
    }

    /// State of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Pending),
            2 => Some(Self::Accepted),
            3 => Some(Self::Dismissed),
            4 => Some(Self::Withdrawn),
            _ => None,
        }
    }
}

/// A delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryInfo {
    /// Id.
    pub id: Uuid,
    /// Sender (professional).
    pub professional_id: Uuid,
    /// Recipient (client).
    pub client_id: Uuid,
    /// Kind.
    pub kind: DeliveryKind,
    /// Title.
    pub title: String,
    /// Content.
    pub content: Bytes,
    /// Row a comment is about.
    pub about_entity: Option<u16>,
    /// Its id.
    pub about_id: Option<Uuid>,
    /// Later versions follow (routines).
    #[serde(default)]
    pub follow: bool,
    /// Seen by the client from this instant on.
    #[serde(default)]
    pub deliver_at_ms: Option<i64>,
    /// State.
    pub state: DeliveryState,
    /// Sent at.
    pub created_at_ms: i64,
    /// Answered at.
    pub answered_at_ms: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_are_text_and_about_needs_both_parts() {
        let delivery = |kind, content: &[u8], about| CreateDelivery {
            deliver_at_ms: None,
            follow: false,
            kind,
            title: "Semana 1".into(),
            content: Bytes(content.to_vec()),
            about_entity: about,
            about_id: about.map(|_| Uuid::nil()),
        };
        assert!(
            delivery(DeliveryKind::Comment, b"Buen trabajo", Some(1))
                .validate()
                .is_ok()
        );
        assert!(
            delivery(DeliveryKind::Comment, &[0xff], None)
                .validate()
                .is_err()
        );
        assert!(
            delivery(DeliveryKind::Routine, b"\x0a\x00", Some(1))
                .validate()
                .is_err()
        );
        for code in 1..=4 {
            assert_eq!(
                DeliveryKind::from_code(code).map(DeliveryKind::code),
                Some(code)
            );
            assert_eq!(
                DeliveryState::from_code(code).map(DeliveryState::code),
                Some(code)
            );
        }
    }
}
