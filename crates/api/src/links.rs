//! Client ↔ professional links and the consent grants that ride on them.
//!
//! A professional creates a client invitation (link or QR). The client
//! previews it, then accepts it choosing what to share: the link becomes
//! live together with one grant per chosen category. The client can add,
//! narrow (cycle level) or revoke grants at any time; either side can end
//! the link, which revokes every grant at once. Every professional read of
//! client data is logged and the client can list those reads.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::{CycleLevel, ErrorCode, GrantCategory, check};
use crate::orgs::{INVITE_HOURS_MAX, ProfessionalKind};

/// `POST /v1/pro/client-invites`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateClientInvite {
    /// Organization the link belongs to (the caller must be a member).
    pub org_id: Option<Uuid>,
    /// Categories the professional asks for (the client decides).
    pub categories: Vec<GrantCategory>,
    /// Cycle level asked for, when cycle is among the categories.
    pub cycle_level: Option<CycleLevel>,
    /// Hours it stays valid.
    pub expires_in_hours: u32,
}

impl CreateClientInvite {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        let mut seen = self.categories.clone();
        seen.sort_unstable();
        seen.dedup();
        check(
            seen.len() == self.categories.len()
                && !self.categories.is_empty()
                && self.categories.contains(&GrantCategory::Cycle) == self.cycle_level.is_some()
                && (1..=INVITE_HOURS_MAX).contains(&self.expires_in_hours),
        )
    }
}

/// What the client sees before accepting an invitation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    /// Who invites.
    pub professional_id: Uuid,
    /// Their name.
    pub professional_name: String,
    /// What they do.
    pub professional_kind: ProfessionalKind,
    /// Organization, if the link belongs to one.
    pub org_name: Option<String>,
    /// Categories asked for.
    pub categories: Vec<GrantCategory>,
    /// Cycle level asked for.
    pub cycle_level: Option<CycleLevel>,
    /// Invitation expiry.
    pub expires_at_ms: i64,
    /// The name the professional gave the client when inviting by mail,
    /// offered as the client's name on the link (the client may change it).
    #[serde(default)]
    pub suggested_name: Option<String>,
}

impl LinkPreview {
    /// Whether the invitation asked for `grant`: its category is among the
    /// requested ones and, for cycle data, its level is no wider than the
    /// level asked for. Accepting may grant less than asked, never more.
    #[must_use]
    pub fn offers(&self, grant: &GrantRequest) -> bool {
        if !self.categories.contains(&grant.category) {
            return false;
        }
        match grant.category {
            GrantCategory::Cycle => match (grant.cycle_level, self.cycle_level) {
                (Some(CycleLevel::Limited), Some(_))
                | (Some(CycleLevel::Full), Some(CycleLevel::Full)) => true,
                (Some(CycleLevel::Full), Some(CycleLevel::Limited)) | (None, _) | (_, None) => {
                    false
                }
            },
            GrantCategory::Training
            | GrantCategory::Body
            | GrantCategory::Diet
            | GrantCategory::Wellbeing => grant.cycle_level.is_none(),
        }
    }
}

/// One grant the client gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantRequest {
    /// Category.
    pub category: GrantCategory,
    /// Level, exactly for cycle.
    pub cycle_level: Option<CycleLevel>,
    /// Rows dated before this day stay hidden.
    pub data_from_day: Option<i32>,
    /// The grant ends at this instant.
    pub expires_at_ms: Option<i64>,
}

impl GrantRequest {
    /// Check the shape.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            (self.category == GrantCategory::Cycle) == self.cycle_level.is_some()
                && self
                    .data_from_day
                    .is_none_or(|day| (0..=73_000).contains(&day)),
        )
    }
}

/// `POST /v1/links/accept`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptLink {
    /// The invitation token.
    pub token: crate::common::Secret,
    /// What to share (may be empty: a link without data).
    pub grants: Vec<GrantRequest>,
    /// Version of the consent terms the client accepted.
    pub terms_version: u32,
    /// How the professional sees the client ("Sofía Acosta").
    #[serde(default)]
    pub client_name: Option<String>,
}

/// Longest client name on a link.
pub const CLIENT_NAME_MAX: usize = 80;

/// `PUT /v1/links/{id}/name`: how the professional sees the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetClientName {
    /// The name.
    pub client_name: String,
}

impl SetClientName {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(crate::common::valid_text(
            &self.client_name,
            CLIENT_NAME_MAX,
        ))
    }
}

/// `POST /v1/pro/clients/{client}/requests`: ask a client for one more
/// category. Once declined, the same category is not asked again on that
/// link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestAccess {
    /// Category asked for.
    pub category: GrantCategory,
    /// Its level, for the cycle.
    pub cycle_level: Option<CycleLevel>,
}

impl RequestAccess {
    /// Check the shape.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        // A cycle request without a level asks for the day's state only.
        check(self.category == GrantCategory::Cycle || self.cycle_level.is_none())
    }
}

/// `POST /v1/requests/{id}`: the client's answer to a request for one more
/// category (sharing it is the grant added with it). For the cycle, the
/// level the client shared: never wider than the one asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRequest {
    /// Shared.
    pub accepted: bool,
    /// The cycle level shared.
    #[serde(default)]
    pub cycle_level: Option<CycleLevel>,
}

/// A professional's request for one more category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessRequest {
    /// Id.
    pub id: Uuid,
    /// The link.
    pub link_id: Uuid,
    /// Category asked for.
    pub category: GrantCategory,
    /// Its level, for the cycle.
    pub cycle_level: Option<CycleLevel>,
    /// Asked at.
    pub created_at_ms: i64,
    /// Answered: `Some(true)` shared, `Some(false)` declined.
    pub answer: Option<bool>,
}

impl AcceptLink {
    /// Check the shape.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        let mut categories: Vec<_> = self.grants.iter().map(|grant| grant.category).collect();
        categories.sort_unstable();
        categories.dedup();
        check(
            categories.len() == self.grants.len()
                && self.terms_version > 0
                && self
                    .client_name
                    .as_deref()
                    .is_none_or(|name| crate::common::valid_text(name, CLIENT_NAME_MAX)),
        )?;
        self.grants.iter().try_for_each(GrantRequest::validate)
    }
}

/// `POST /v1/links/{id}/grants`: share one more category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddGrant {
    /// The grant.
    pub grant: GrantRequest,
    /// Version of the consent terms accepted.
    pub terms_version: u32,
}

/// `PATCH /v1/grants/{id}`: change the level of a cycle grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetCycleLevel {
    /// New level.
    pub cycle_level: CycleLevel,
}

/// A consent grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantInfo {
    /// Id.
    pub id: Uuid,
    /// Category.
    pub category: GrantCategory,
    /// Cycle level.
    pub cycle_level: Option<CycleLevel>,
    /// Hidden before this day.
    pub data_from_day: Option<i32>,
    /// Ends at.
    pub expires_at_ms: Option<i64>,
    /// Given at.
    pub granted_at_ms: i64,
    /// Revoked at.
    pub revoked_at_ms: Option<i64>,
}

/// A link between a client and a professional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkInfo {
    /// Id.
    pub id: Uuid,
    /// The client.
    pub client_id: Uuid,
    /// The professional.
    pub professional_id: Uuid,
    /// The professional's name.
    pub professional_name: Option<String>,
    /// Organization.
    pub org_id: Option<Uuid>,
    /// Its name.
    pub org_name: Option<String>,
    /// Since.
    pub created_at_ms: i64,
    /// Ended at.
    pub ended_at_ms: Option<i64>,
    /// Grants of the link, live and past.
    pub grants: Vec<GrantInfo>,
    /// How the professional sees the client.
    #[serde(default)]
    pub client_name: Option<String>,
    /// Requests for more categories.
    #[serde(default)]
    pub requests: Vec<AccessRequest>,
    /// The professional put the ended link away.
    #[serde(default)]
    pub archived: bool,
}

/// What a consent event records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentEventKind {
    /// Granted.
    Granted,
    /// Cycle level changed.
    LevelChanged,
    /// Revoked by the client or the professional.
    Revoked,
    /// Reached its expiry.
    Expired,
}

impl ConsentEventKind {
    /// Kind of a stored code.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Granted),
            2 => Some(Self::LevelChanged),
            3 => Some(Self::Revoked),
            4 => Some(Self::Expired),
            _ => None,
        }
    }
}

/// An entry of the consent history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentEvent {
    /// Grant.
    pub grant_id: Uuid,
    /// What happened.
    pub kind: ConsentEventKind,
    /// Cycle level set.
    pub cycle_level: Option<CycleLevel>,
    /// Who did it.
    pub actor_id: Uuid,
    /// When.
    pub at_ms: i64,
}

/// What a professional read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    /// Synced rows.
    Rows,
    /// The published summary and alerts.
    Summary,
}

impl AuditAction {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Rows => 1,
            Self::Summary => 2,
        }
    }

    /// Action of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Rows),
            2 => Some(Self::Summary),
            _ => None,
        }
    }
}

/// One professional read of a client's data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Who read.
    pub actor_id: Uuid,
    /// Whose data.
    pub client_id: Uuid,
    /// Categories the read could cover (live grants at that moment).
    pub categories: Vec<GrantCategory>,
    /// What was read.
    pub action: AuditAction,
    /// Rows returned.
    pub rows: i32,
    /// When.
    pub at_ms: i64,
}

/// A client as a professional sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientEntry {
    /// The link.
    pub link: LinkInfo,
    /// What the client publishes, filtered by the live grants.
    pub summary: Option<crate::summary::ClientSummary>,
    /// Colleagues of the caller's organizations linked to the same client
    /// ("Plan: Martina + Ana (nutri)").
    #[serde(default)]
    pub team: Vec<crate::orgs::Colleague>,
    /// Alerts the caller marked resolved (until they clear and come back).
    #[serde(default)]
    pub resolved: Vec<crate::summary::AlertKind>,
}

/// The short code of a client invitation.
///
/// Eight characters of Crockford's base 32 (no I, L, O or U), shown as
/// `K7QM-2XPA`. A client types it in
/// place of opening the link; [`InviteCode::parse`] reads what was typed
/// (case, blanks and dashes do not matter, O reads as 0, I and L as 1), so
/// the server and the app agree on one form.
#[derive(Clone, PartialEq, Eq)]
pub struct InviteCode(String);

/// Characters of an invitation code.
pub const INVITE_CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Characters in an invitation code.
pub const INVITE_CODE_LEN: usize = 8;

impl InviteCode {
    /// The code from eight random values (each taken modulo 32).
    #[must_use]
    pub fn from_random(bytes: [u8; INVITE_CODE_LEN]) -> Self {
        Self(
            bytes
                .iter()
                .map(|byte| char::from(INVITE_CODE_ALPHABET[usize::from(byte % 32)]))
                .collect(),
        )
    }

    /// What a client typed, as a code; `None` when it cannot be one.
    #[must_use]
    pub fn parse(typed: &str) -> Option<Self> {
        let mut code = String::with_capacity(INVITE_CODE_LEN);
        for c in typed.chars() {
            let c = match c.to_ascii_uppercase() {
                '-' | ' ' | '\u{2010}'..='\u{2015}' => continue,
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let known = u8::try_from(c).is_ok_and(|byte| INVITE_CODE_ALPHABET.contains(&byte));
            if !known {
                return None;
            }
            code.push(c);
        }
        (code.len() == INVITE_CODE_LEN).then_some(Self(code))
    }

    /// The normalised code (what the server hashes).
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// As shown to people: two groups of four.
    #[must_use]
    pub fn display(&self) -> String {
        let (head, tail) = self.0.split_at(INVITE_CODE_LEN / 2);
        format!("{head}-{tail}")
    }
}

// Manual: a code is a secret and never printed.
impl std::fmt::Debug for InviteCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InviteCode(..)")
    }
}

/// Most recipients of one `POST /v1/pro/client-invites/email`.
pub const EMAIL_INVITES_MAX: usize = 50;
/// Longest e-mail address.
pub const EMAIL_MAX: usize = 254;

/// One person invited by mail (a row of an imported CSV).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailRecipient {
    /// How the professional names them; offered to the client as their
    /// name on the link.
    pub name: Option<String>,
    /// Address the invitation goes to; never stored or logged by the
    /// server.
    pub email: crate::common::Secret,
}

// Manual: the address is personal data and never printed.
impl std::fmt::Debug for EmailRecipient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmailRecipient").finish_non_exhaustive()
    }
}

/// `POST /v1/pro/client-invites/email`: one single-use invitation per
/// recipient, mailed with its link and code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailInvites {
    /// What every invitation asks for.
    pub invite: CreateClientInvite,
    /// Language of the mail (BCP 47 tag).
    pub language: Option<String>,
    /// Who to invite.
    pub recipients: Vec<EmailRecipient>,
}

impl EmailInvites {
    /// Check the limits (the addresses are checked by the server one by
    /// one: a bad one is reported, the others still go).
    pub fn validate(&self) -> Result<(), ErrorCode> {
        self.invite.validate()?;
        check(
            !self.recipients.is_empty()
                && self.recipients.len() <= EMAIL_INVITES_MAX
                && self
                    .language
                    .as_deref()
                    .is_none_or(|tag| !tag.is_empty() && tag.len() <= 35)
                && self.recipients.iter().all(|recipient| {
                    recipient.email.expose().len() <= EMAIL_MAX
                        && recipient
                            .name
                            .as_deref()
                            .is_none_or(|name| crate::common::valid_text(name, CLIENT_NAME_MAX))
                }),
        )
    }
}

/// Why one recipient got no mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmailInviteFailure {
    /// The address is not one.
    InvalidAddress,
    /// The mail server refused it or did not answer.
    NotSent,
    /// The daily number of mailed invitations is used up.
    DailyLimit,
}

/// What happened to each recipient, in the order sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailInvitesSent {
    /// Per recipient: the invitation made and mailed, or why not.
    pub results: Vec<Result<Uuid, EmailInviteFailure>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_needs_a_level_and_only_cycle() {
        let grant = |category, cycle_level| GrantRequest {
            category,
            cycle_level,
            data_from_day: None,
            expires_at_ms: None,
        };
        assert!(grant(GrantCategory::Cycle, None).validate().is_err());
        assert!(
            grant(GrantCategory::Training, Some(CycleLevel::Full))
                .validate()
                .is_err()
        );
        assert!(
            grant(GrantCategory::Cycle, Some(CycleLevel::Limited))
                .validate()
                .is_ok()
        );
        let twice = AcceptLink {
            client_name: None,
            token: crate::common::Secret("t".into()),
            grants: vec![
                grant(GrantCategory::Body, None),
                grant(GrantCategory::Body, None),
            ],
            terms_version: 1,
        };
        assert!(twice.validate().is_err());
    }
}

#[cfg(test)]
mod offer_tests {
    use super::*;

    fn preview(categories: Vec<GrantCategory>, cycle_level: Option<CycleLevel>) -> LinkPreview {
        LinkPreview {
            professional_id: Uuid::from_u128(1),
            professional_name: "Ana".into(),
            professional_kind: ProfessionalKind::Trainer,
            org_name: None,
            categories,
            cycle_level,
            expires_at_ms: 0,
            suggested_name: None,
        }
    }

    const fn grant(category: GrantCategory, cycle_level: Option<CycleLevel>) -> GrantRequest {
        GrantRequest {
            category,
            cycle_level,
            data_from_day: None,
            expires_at_ms: None,
        }
    }

    #[test]
    fn an_invitation_offers_only_what_it_asked_for() {
        let asked = preview(vec![GrantCategory::Training], None);
        assert!(asked.offers(&grant(GrantCategory::Training, None)));
        assert!(!asked.offers(&grant(GrantCategory::Body, None)));
        assert!(!asked.offers(&grant(GrantCategory::Cycle, Some(CycleLevel::Limited))));
        let cycle = preview(
            vec![GrantCategory::Training, GrantCategory::Cycle],
            Some(CycleLevel::Limited),
        );
        assert!(cycle.offers(&grant(GrantCategory::Cycle, Some(CycleLevel::Limited))));
        assert!(!cycle.offers(&grant(GrantCategory::Cycle, Some(CycleLevel::Full))));
        let full = preview(vec![GrantCategory::Cycle], Some(CycleLevel::Full));
        assert!(full.offers(&grant(GrantCategory::Cycle, Some(CycleLevel::Limited))));
        assert!(full.offers(&grant(GrantCategory::Cycle, Some(CycleLevel::Full))));
    }

    #[test]
    fn invitation_codes_read_what_people_type() {
        let code = InviteCode::from_random([0, 31, 32, 7, 200, 13, 21, 99]);
        assert_eq!(code.as_str().len(), INVITE_CODE_LEN);
        let shown = code.display();
        assert_eq!(InviteCode::parse(&shown), Some(code.clone()));
        assert_eq!(
            InviteCode::parse(&shown.to_lowercase().replace('-', " ")),
            Some(code)
        );
        assert_eq!(
            InviteCode::parse("oil0-1234").map(|code| code.as_str().to_owned()),
            Some("01101234".to_owned())
        );
        assert!(InviteCode::parse("ABCD-EFG").is_none());
        assert!(InviteCode::parse("ABCD-EFGU").is_none());
        assert!(InviteCode::parse("ABCD-EFGHJ").is_none());
        assert_eq!(
            format!("{:?}", InviteCode::parse("ABCDEFGH")),
            "Some(InviteCode(..))"
        );
    }
}
