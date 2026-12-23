//! Professionals and organizations (gyms, nutrition practices): profiles,
//! sites, members with roles, invitations, seats and aggregate metrics.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::{ErrorCode, Secret, check, valid_text};

/// Longest professional display name.
pub const DISPLAY_NAME_MAX: usize = 80;
/// Longest organization or site name.
pub const ORG_NAME_MAX: usize = 120;
/// Most uses of one invitation.
pub const INVITE_USES_MAX: u32 = 500;
/// Longest invitation lifetime.
pub const INVITE_HOURS_MAX: u32 = 24 * 30;

/// What a professional does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfessionalKind {
    /// Trainer or coach.
    Trainer,
    /// Sports nutritionist.
    Nutritionist,
    /// Both, or another health professional.
    Other,
}

impl ProfessionalKind {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Trainer => 1,
            Self::Nutritionist => 2,
            Self::Other => 3,
        }
    }

    /// Kind of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Trainer),
            2 => Some(Self::Nutritionist),
            3 => Some(Self::Other),
            _ => None,
        }
    }
}

/// `PUT /v1/pro/profile`: become (or edit) a professional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfessionalProfile {
    /// Name clients see.
    pub display_name: String,
    /// What the professional does.
    pub kind: ProfessionalKind,
}

impl ProfessionalProfile {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(valid_text(&self.display_name, DISPLAY_NAME_MAX))
    }
}

/// Role inside an organization. Lower codes hold more rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrgRole {
    /// Created it; manages everything, including admins.
    Owner,
    /// Manages sites, trainers and invitations.
    Admin,
    /// Works with clients.
    Trainer,
}

impl OrgRole {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Owner => 1,
            Self::Admin => 2,
            Self::Trainer => 3,
        }
    }

    /// Role of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Owner),
            2 => Some(Self::Admin),
            3 => Some(Self::Trainer),
            _ => None,
        }
    }
}

/// `POST /v1/orgs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateOrganization {
    /// Name.
    pub name: String,
}

impl CreateOrganization {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(valid_text(&self.name, ORG_NAME_MAX))
    }
}

/// An organization the caller belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    /// Id.
    pub id: Uuid,
    /// Name.
    pub name: String,
    /// The caller's role.
    pub role: OrgRole,
    /// What the plan allows.
    pub entitlements: Entitlements,
    /// Created at.
    pub created_at_ms: i64,
}

/// Limits of an organization's plan, set by the operator (no billing
/// provider: the numbers are data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entitlements {
    /// Members (owner and admins included) at most.
    pub seat_limit: u32,
    /// Live client links through the organization at most.
    pub client_limit: u32,
    /// Members now.
    pub seats_used: u32,
    /// Live client links now.
    pub clients_used: u32,
}

/// `POST /v1/orgs/{id}/sites`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateSite {
    /// Name of the location.
    pub name: String,
    /// Street address.
    #[serde(default)]
    pub address: Option<String>,
}

impl CreateSite {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            valid_text(&self.name, ORG_NAME_MAX)
                && self
                    .address
                    .as_deref()
                    .is_none_or(|address| valid_text(address, ORG_NAME_MAX)),
        )
    }
}

/// A location of an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    /// Id.
    pub id: Uuid,
    /// Name.
    pub name: String,
    /// Street address.
    #[serde(default)]
    pub address: Option<String>,
}

/// A colleague linked to the same client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colleague {
    /// Their account.
    pub user_id: Uuid,
    /// Display name.
    pub display_name: String,
    /// Trainer, nutritionist, other.
    pub kind: ProfessionalKind,
}

/// Periods DP5 can look back over (`?days=`), in days.
pub const DASHBOARD_RANGES: [u32; 4] = [30, 90, 180, 365];

/// `GET /v1/orgs/{org}/dashboard?site=<id>&days=<n>`: DP5, counts and
/// rates only (owners and admins).
///
/// `days` (one of [`DASHBOARD_RANGES`],
/// 90 by default) sets what "before" means for active clients and the
/// window of response times.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OrgDashboard {
    /// Clients with a live link now.
    pub active_clients: u32,
    /// Clients with a live link `range_days` ago.
    pub active_clients_before: u32,
    /// The period looked back over, in days.
    #[serde(default)]
    pub range_days: u32,
    /// Links made 90 to 180 days ago still live after 90 days (bp).
    pub retention_bp: Option<u32>,
    /// The same for links made 120 to 210 days ago (the month before).
    pub retention_before_bp: Option<u32>,
    /// Mean weekly routine adherence of the current week (bp).
    pub adherence_bp: Option<u32>,
    /// The same, last week.
    pub adherence_before_bp: Option<u32>,
    /// Clients with no session in the last 7 days.
    pub at_risk: u32,
    /// Monthly cohorts of new links, oldest first (five months).
    pub cohorts: Vec<Cohort>,
    /// Clients by kind trained (`Modality` codes).
    pub kinds: Vec<KindShare>,
    /// Members with their clients.
    pub trainers: Vec<TrainerRow>,
    /// Clients per site.
    pub sites: Vec<SiteCount>,
    /// Clients whose training a member may read (what shares are out of).
    #[serde(default)]
    pub clients_seen: u32,
    /// Clients with an imbalance alert, by the rule behind it, most
    /// common first (each only where its member holds a live training
    /// grant).
    #[serde(default)]
    pub imbalances: Vec<RuleShare>,
}

/// Clients whose imbalance comes from one rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleShare {
    /// `myos_core::analysis::Rule` code.
    pub rule: u16,
    /// Clients.
    pub clients: u32,
}

/// New links of one month and how many stayed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cohort {
    /// First day of the month (days since 1970-01-01).
    pub month_day: i32,
    /// Links made that month.
    pub size: u32,
    /// Still live after 0, 1, 2, 3 months (bp); only months already past.
    pub kept_bp: Vec<u32>,
}

/// Clients training a kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindShare {
    /// `Modality` code.
    pub kind: u16,
    /// Clients.
    pub clients: u32,
}

/// A member's row in DP5.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainerRow {
    /// Account.
    pub user_id: Uuid,
    /// Name.
    pub display_name: Option<String>,
    /// Kind.
    pub kind: Option<ProfessionalKind>,
    /// Site.
    pub site_id: Option<Uuid>,
    /// Live clients.
    pub clients: u32,
    /// Mean adherence of their clients (bp).
    pub adherence_bp: Option<u32>,
    /// Open alerts of their clients.
    pub alerts: u32,
    /// Deliveries sent in the last 30 days.
    pub deliveries_30d: u32,
    /// Mean time from an alert first showing to the member marking it
    /// resolved, over the period (ms); `None` without resolutions.
    #[serde(default)]
    pub response_ms: Option<i64>,
}

/// Clients of one site (their professional's site).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteCount {
    /// Site.
    pub site_id: Uuid,
    /// Clients.
    pub clients: u32,
}

/// A member of an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// Account id.
    pub user_id: Uuid,
    /// Professional display name.
    pub display_name: Option<String>,
    /// Role.
    pub role: OrgRole,
    /// Site the member works at.
    pub site_id: Option<Uuid>,
    /// Joined at.
    pub joined_at_ms: i64,
}

/// `PATCH /v1/orgs/{id}/members/{user}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateMember {
    /// New role (never owner: ownership does not move).
    pub role: OrgRole,
    /// New site (`null` for none).
    pub site_id: Option<Uuid>,
}

/// `POST /v1/orgs/{id}/invites`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateInvite {
    /// Role of who accepts (admin or trainer).
    pub role: OrgRole,
    /// Acceptances at most.
    pub max_uses: u32,
    /// Hours it stays valid.
    pub expires_in_hours: u32,
}

impl CreateInvite {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            self.role != OrgRole::Owner
                && (1..=INVITE_USES_MAX).contains(&self.max_uses)
                && (1..=INVITE_HOURS_MAX).contains(&self.expires_in_hours),
        )
    }
}

/// A created invitation: the token is shown once (link or QR).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteCreated {
    /// Invitation id.
    pub id: Uuid,
    /// Secret token to hand over.
    pub token: Secret,
    /// Expires at.
    pub expires_at_ms: i64,
    /// The short code a client types instead of opening the link
    /// (client invitations only, [`crate::links::InviteCode`]).
    #[serde(default)]
    pub code: Option<Secret>,
}

/// An invitation as its organization sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteInfo {
    /// Id.
    pub id: Uuid,
    /// Role it gives.
    pub role: OrgRole,
    /// Acceptances allowed.
    pub max_uses: u32,
    /// Acceptances so far.
    pub uses: u32,
    /// Expires at.
    pub expires_at_ms: i64,
    /// Revoked.
    pub revoked: bool,
}

/// `POST /v1/orgs/invites/accept` (and client invitations, by token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenRequest {
    /// The secret token.
    pub token: Secret,
}

/// A membership of the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    /// Organization.
    pub org_id: Uuid,
    /// Its name.
    pub org_name: String,
    /// Role.
    pub role: OrgRole,
    /// Joined at.
    pub joined_at_ms: i64,
}

/// `GET /v1/orgs/{id}/metrics` (owner, admin): aggregates over the
/// organization's clients, from the summaries their devices publish.
/// Counts only; no client is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgMetrics {
    /// Members.
    pub members: u32,
    /// Live client links.
    pub clients: u32,
    /// Clients that trained in the last 7 days.
    pub active_7d: u32,
    /// Clients that trained in the last 30 days.
    pub active_30d: u32,
    /// Mean weekly routine adherence (basis points) over clients that
    /// publish one.
    pub mean_adherence_bp: Option<u32>,
    /// Links created 30 to 90 days ago that are still live, of all links
    /// created then (basis points).
    pub retention_bp: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_limits() {
        for role in [OrgRole::Owner, OrgRole::Admin, OrgRole::Trainer] {
            assert_eq!(OrgRole::from_code(role.code()), Some(role));
        }
        for kind in [
            ProfessionalKind::Trainer,
            ProfessionalKind::Nutritionist,
            ProfessionalKind::Other,
        ] {
            assert_eq!(ProfessionalKind::from_code(kind.code()), Some(kind));
        }
        let invite = |role| CreateInvite {
            role,
            max_uses: 1,
            expires_in_hours: 24,
        };
        assert!(invite(OrgRole::Trainer).validate().is_ok());
        assert!(invite(OrgRole::Owner).validate().is_err());
    }
}
