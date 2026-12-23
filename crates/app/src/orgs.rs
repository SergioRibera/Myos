//! Organizations (gyms, clinics): sites, members and roles, invitations,
//! seats and client limits, and aggregate metrics.

use std::sync::Arc;

use myos_api::Secret;
use myos_api::orgs::{
    CreateInvite, CreateOrganization, CreateSite, InviteInfo, Member, OrgMetrics, OrgRole,
    Organization, Site, UpdateMember,
};
use uuid::Uuid;

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::state::Remote;

/// An organization's screen. Parts the caller's role may not see are
/// `None` (invitations and metrics are for owners and admins).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgView {
    /// The organization, the caller's role and entitlements.
    pub org: Organization,
    /// Sites.
    pub sites: Vec<Site>,
    /// Members.
    pub members: Vec<Member>,
    /// Open and past invitations.
    pub invites: Option<Vec<InviteInfo>>,
    /// Counts and rates.
    pub metrics: Option<OrgMetrics>,
    /// The seat limit is reached (new trainers cannot join).
    pub seats_full: bool,
    /// The client limit is reached.
    pub clients_full: bool,
}

/// A member invitation, shown once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberInvite {
    /// Id, for revoking it.
    pub id: Uuid,
    /// The link to send.
    pub url: String,
    /// When it stops working (Unix ms).
    pub expires_at_ms: i64,
}

/// What the caller's role allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent permissions shown as toggles"
)]
pub struct Permissions {
    /// Rename, manage sites.
    pub manage: bool,
    /// Invite trainers.
    pub invite_trainers: bool,
    /// Invite admins (owner only).
    pub invite_admins: bool,
    /// See metrics.
    pub metrics: bool,
}

impl Permissions {
    /// What `role` may do.
    #[must_use]
    pub const fn of(role: OrgRole) -> Self {
        match role {
            OrgRole::Owner => Self {
                manage: true,
                invite_trainers: true,
                invite_admins: true,
                metrics: true,
            },
            OrgRole::Admin => Self {
                manage: true,
                invite_trainers: true,
                invite_admins: false,
                metrics: true,
            },
            OrgRole::Trainer => Self {
                manage: false,
                invite_trainers: false,
                invite_admins: false,
                metrics: false,
            },
        }
    }
}

/// Organization use cases.
#[derive(Debug)]
pub struct Orgs<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Orgs<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Fetch the caller's organizations into `slot`.
    pub fn load_list(&self, slot: &Observable<Remote<Vec<Organization>>>) {
        self.core.fetch(slot, |core| {
            core.session.call("read organizations", Backend::orgs)
        });
    }

    /// Fetch one organization's screen into `slot`.
    pub fn load(&self, org: Uuid, slot: &Observable<Remote<OrgView>>) {
        self.core.fetch(slot, move |core| {
            let session = &core.session;
            let organization = session.call("read organization", |api| api.org(org))?;
            let allowed = Permissions::of(organization.role);
            let sites = session.call("read sites", |api| api.sites(org))?;
            let members = session.call("read members", |api| api.members(org))?;
            let invites = if allowed.invite_trainers {
                Some(session.call("read invitations", |api| api.org_invites(org))?)
            } else {
                None
            };
            let metrics = if allowed.metrics {
                Some(session.call("read metrics", |api| api.org_metrics(org))?)
            } else {
                None
            };
            let entitlements = &organization.entitlements;
            Ok(OrgView {
                seats_full: entitlements.seats_used >= entitlements.seat_limit,
                clients_full: entitlements.clients_used >= entitlements.client_limit,
                org: organization,
                sites,
                members,
                invites,
                metrics,
            })
        });
    }

    /// Fetch DP5's dashboard of `org` (one site when given) over the last
    /// `days` (one of `myos_api::orgs::DASHBOARD_RANGES`) into `slot`.
    pub fn load_dashboard(
        &self,
        org: Uuid,
        site: Option<Uuid>,
        days: u32,
        slot: &Observable<Remote<myos_api::orgs::OrgDashboard>>,
    ) {
        self.core.fetch(slot, move |core| {
            core.session
                .call("read dashboard", |api| api.org_dashboard(org, site, days))
        });
    }

    /// Create an organization (the caller owns it; needs a professional
    /// profile).
    pub fn create(&self, name: &str) -> Result<Organization, AppError> {
        let request = CreateOrganization {
            name: valid_name(name)?,
        };
        self.core
            .session
            .call("create organization", |api| api.create_org(&request))
    }

    /// Rename.
    pub fn rename(&self, org: Uuid, name: &str) -> Result<Organization, AppError> {
        let request = CreateOrganization {
            name: valid_name(name)?,
        };
        self.core
            .session
            .call("rename organization", |api| api.rename_org(org, &request))
    }

    /// Add a site.
    pub fn add_site(&self, org: Uuid, name: &str) -> Result<Site, AppError> {
        let request = CreateSite {
            address: None,
            name: valid_name(name)?,
        };
        self.core
            .session
            .call("add site", |api| api.create_site(org, &request))
    }

    /// Close a site.
    pub fn delete_site(&self, org: Uuid, site: Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("close site", |api| api.delete_site(org, site))
    }

    /// Change a member's role or site.
    pub fn update_member(
        &self,
        org: Uuid,
        member: Uuid,
        role: OrgRole,
        site: Option<Uuid>,
    ) -> Result<(), AppError> {
        if role == OrgRole::Owner {
            return Err(AppError::Invalid { field: "role" });
        }
        let update = UpdateMember {
            role,
            site_id: site,
        };
        self.core.session.call("update member", |api| {
            api.update_member(org, member, &update)
        })
    }

    /// Remove a member (or leave: pass the caller's id).
    pub fn remove_member(&self, org: Uuid, member: Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("remove member", |api| api.remove_member(org, member))
    }

    /// Invite a trainer or an admin. `base` is the link prefix the app
    /// answers.
    pub fn invite(
        &self,
        org: Uuid,
        role: OrgRole,
        max_uses: u32,
        expires_in_hours: u32,
        base: &str,
    ) -> Result<MemberInvite, AppError> {
        if role == OrgRole::Owner
            || !(1..=myos_api::orgs::INVITE_USES_MAX).contains(&max_uses)
            || !(1..=myos_api::orgs::INVITE_HOURS_MAX).contains(&expires_in_hours)
        {
            return Err(AppError::Invalid {
                field: "invitation",
            });
        }
        let request = CreateInvite {
            role,
            max_uses,
            expires_in_hours,
        };
        let created = self
            .core
            .session
            .call("invite member", |api| api.create_org_invite(org, &request))?;
        Ok(MemberInvite {
            id: created.id,
            url: format!("{}/{}", base.trim_end_matches('/'), created.token.expose()),
            expires_at_ms: created.expires_at_ms,
        })
    }

    /// Revoke an invitation.
    pub fn revoke_invite(&self, org: Uuid, invite: Uuid) -> Result<(), AppError> {
        self.core.session.call("revoke invitation", |api| {
            api.revoke_org_invite(org, invite)
        })
    }

    /// Join through an invitation link.
    pub fn join(&self, link: &str) -> Result<Organization, AppError> {
        let token = link
            .trim()
            .rsplit('/')
            .next()
            .filter(|token| !token.is_empty())
            .ok_or(AppError::Invalid {
                field: "invitation",
            })?;
        let token = Secret(token.to_owned());
        self.core
            .session
            .call("join organization", |api| api.accept_org_invite(&token))
    }
}

fn valid_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if myos_api::common::valid_text(name, myos_api::orgs::ORG_NAME_MAX) {
        Ok(name.to_owned())
    } else {
        Err(AppError::Invalid { field: "name" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_decide_what_the_panel_offers() {
        assert!(Permissions::of(OrgRole::Owner).invite_admins);
        assert!(!Permissions::of(OrgRole::Admin).invite_admins);
        assert!(Permissions::of(OrgRole::Admin).metrics);
        assert_eq!(
            Permissions::of(OrgRole::Trainer),
            Permissions {
                manage: false,
                invite_trainers: false,
                invite_admins: false,
                metrics: false
            }
        );
        assert!(valid_name("  ").is_err());
        assert_eq!(valid_name(" Gym ").expect("valid"), "Gym");
    }
}
