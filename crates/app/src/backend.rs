//! The server, as the use cases see it.
//!
//! [`Backend`] lists every call the app makes; [`HttpBackend`] makes them
//! over HTTPS with [`ApiClient`] and the sync transport. Tests implement
//! only the calls they exercise (the rest answer `501`).

use myos_api::CycleLevel;
use myos_api::Secret;
use myos_api::account::{AccountExport, AccountInfo, DeletionScheduled};
use myos_api::auth::{
    CodeSignIn, EmailStart, EmailStarted, EmailVerify, IdTokenSignIn, IdentityInfo, LinkEmail,
    LinkIdToken, NonceResponse, ReauthCode, ReauthEmail, ReauthIdToken, Reauthenticated,
    SessionInfo, SignedIn, TokenPair,
};
use myos_api::deliveries::{CreateDelivery, DeliveryInfo};
use myos_api::links::{
    AcceptLink, AddGrant, AuditEntry, ClientEntry, CreateClientInvite, GrantInfo, LinkInfo,
    LinkPreview,
};
use myos_api::orgs::{
    CreateInvite, CreateOrganization, CreateSite, InviteCreated, InviteInfo, Member, OrgMetrics,
    Organization, ProfessionalProfile, Site, UpdateMember,
};
use myos_api::shares::{RedeemedShare, ShareLimit, SharePreview, ShareUses};
use myos_api::strava::{StravaActivities, StravaLink, StravaStatus};
use myos_api::summary::{ClientSummary, PublishSummary};
use myos_store::{PullPage, Store, SyncReport};
use myos_sync_http::api::{ApiClient, ApiError};
use myos_sync_http::{HttpError, HttpTransport};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Why a sync round failed.
#[derive(Debug, thiserror::Error)]
pub enum SyncFailure {
    /// The access token was refused: refresh and retry.
    #[error("access token refused")]
    Unauthorized,
    /// The account was deleted on the server.
    #[error("account deleted")]
    AccountDeleted,
    /// The server is unreachable.
    #[error("server unreachable")]
    Offline(#[source] myos_store::Error),
    /// Anything else (server error, local database).
    #[error("sync failed")]
    Failed(#[source] myos_store::Error),
}

/// The answer of a call a backend does not implement.
#[must_use]
pub const fn not_implemented() -> ApiError {
    ApiError::Server {
        status: 501,
        code: None,
    }
}

macro_rules! backend {
    ($(
        $(#[$doc:meta])*
        fn $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;
    )*) => {
        /// Every server call the app makes. Calls are blocking; the use
        /// cases run them on worker threads.
        pub trait Backend: Send + Sized + 'static {
            /// Use `token` for authenticated calls.
            fn set_access_token(&mut self, token: &Secret);
            /// Forget the access token.
            fn clear_access_token(&mut self);
            /// A second client of the same server (the sync thread's).
            fn fork(&self) -> Result<Self, ApiError>;
            /// One sync round of `store` with the current access token.
            fn sync(&mut self, store: &mut Store) -> Result<SyncReport, SyncFailure>;
            $(
                $(#[$doc])*
                fn $name(&mut self, $(_: $ty),*) -> Result<$ret, ApiError> {
                    Err(not_implemented())
                }
            )*
        }

        impl Backend for HttpBackend {
            fn set_access_token(&mut self, token: &Secret) {
                self.api.set_access_token(token);
                self.access = Some(Zeroizing::new(token.expose().to_owned()));
            }

            fn clear_access_token(&mut self) {
                self.api.clear_access_token();
                self.access = None;
            }

            fn fork(&self) -> Result<Self, ApiError> {
                let mut fork = Self::new(&self.base)?;
                if let Some(token) = &self.access {
                    fork.set_access_token(&Secret(token.as_str().to_owned()));
                }
                Ok(fork)
            }

            fn sync(&mut self, store: &mut Store) -> Result<SyncReport, SyncFailure> {
                let token = self.access.as_ref().ok_or(SyncFailure::Unauthorized)?;
                let mut transport = HttpTransport::new(&self.base, token)
                    .map_err(|err| SyncFailure::Failed(myos_store::Error::Transport(Box::new(err))))?;
                store.sync_once(&mut transport).map_err(classify)
            }

            $(
                fn $name(&mut self, $($arg: $ty),*) -> Result<$ret, ApiError> {
                    self.api.$name($($arg),*)
                }
            )*
        }
    };
}

backend! {
    /// A single-use sign-in nonce.
    fn nonce() -> NonceResponse;
    /// Sign in with an ID token.
    fn sign_in_id_token(request: &IdTokenSignIn) -> SignedIn;
    /// Sign in with a browser flow's code.
    fn sign_in_code(request: &CodeSignIn) -> SignedIn;
    /// Mail a one-time code; the attempt it belongs to comes back.
    fn email_start_attempt(request: &EmailStart) -> EmailStarted;
    /// Sign in with a mailed code.
    fn email_verify(request: &EmailVerify) -> SignedIn;
    /// Rotate the refresh token.
    fn refresh(refresh_token: &Secret) -> TokenPair;
    /// End this session.
    fn sign_out() -> ();
    /// End every session.
    fn sign_out_everywhere() -> ();
    /// Signed-in devices.
    fn sessions() -> Vec<SessionInfo>;
    /// Sign another device out.
    fn end_session(session: Uuid) -> ();
    /// Linked identities.
    fn identities() -> Vec<IdentityInfo>;
    /// Link a provider account.
    fn link_id_token(request: &LinkIdToken) -> Vec<IdentityInfo>;
    /// Link an address.
    fn link_email(request: &LinkEmail) -> Vec<IdentityInfo>;
    /// Remove an identity.
    fn unlink_identity(identity: Uuid) -> ();
    /// Prove again who owns the session with a provider's ID token.
    fn reauth_id_token(request: &ReauthIdToken) -> Reauthenticated;
    /// Prove again who owns the session with a browser flow's code.
    fn reauth_code(request: &ReauthCode) -> Reauthenticated;
    /// Prove again who owns the session with a mailed code.
    fn reauth_email(request: &ReauthEmail) -> Reauthenticated;
    /// The account and its key.
    fn account() -> AccountInfo;
    /// What the server keeps about the account.
    fn export() -> AccountExport;
    /// Request deletion.
    fn schedule_deletion() -> DeletionScheduled;
    /// Cancel a pending deletion.
    fn cancel_deletion() -> ();
    /// Publish the device summary for professionals.
    fn publish_summary(summary: &PublishSummary) -> ();
    /// Whether the server pushes, and its VAPID key.
    fn push_config() -> myos_api::push::PushConfig;
    /// Register this session's push target.
    fn register_push(request: &myos_api::push::RegisterPush) -> ();
    /// Remove this session's push target.
    fn unregister_push() -> ();
    /// Live links with professionals.
    fn links() -> Vec<LinkInfo>;
    /// What an invitation asks for.
    fn preview_link(token: &Secret) -> LinkPreview;
    /// Accept an invitation.
    fn accept_link(request: &AcceptLink) -> LinkInfo;
    /// End a link.
    fn end_link(link: Uuid) -> ();
    /// Share one more category.
    fn add_grant(link: Uuid, request: &AddGrant) -> GrantInfo;
    /// Change a cycle grant's level.
    fn set_cycle_level(grant: Uuid, level: CycleLevel) -> ();
    /// Revoke a grant.
    fn revoke_grant(grant: Uuid) -> ();
    /// Reads of the account's data.
    fn audit() -> Vec<AuditEntry>;
    /// Deliveries sent and received.
    fn deliveries() -> Vec<DeliveryInfo>;
    /// Keep a delivery.
    fn accept_delivery(delivery: Uuid) -> ();
    /// Dismiss a delivery.
    fn dismiss_delivery(delivery: Uuid) -> ();
    /// Withdraw a delivery.
    fn withdraw_delivery(delivery: Uuid) -> ();
    /// The caller's professional profile.
    fn professional_profile() -> ProfessionalProfile;
    /// Become or edit a professional.
    fn set_professional_profile(profile: &ProfessionalProfile) -> ProfessionalProfile;
    /// Invite a client.
    fn create_client_invite(request: &CreateClientInvite) -> InviteCreated;
    /// Mail client invitations (D4's import).
    fn email_client_invites(
        request: &myos_api::links::EmailInvites
    ) -> myos_api::links::EmailInvitesSent;
    /// Withdraw a client invitation.
    fn revoke_client_invite(invite: Uuid) -> ();
    /// Live clients with summaries.
    fn pro_clients() -> Vec<ClientEntry>;
    /// A page of a client's granted rows.
    fn pro_client_rows(client: Uuid, after: i64, limit: u32) -> PullPage;
    /// One client's summary.
    fn pro_client_summary(client: Uuid) -> ClientSummary;
    /// Summaries with alerts.
    fn pro_alerts() -> Vec<ClientSummary>;
    /// Send a client a delivery.
    fn send_delivery(client: Uuid, request: &CreateDelivery) -> DeliveryInfo;
    /// Create an organization.
    fn create_org(request: &CreateOrganization) -> Organization;
    /// The caller's organizations.
    fn orgs() -> Vec<Organization>;
    /// One organization.
    fn org(org: Uuid) -> Organization;
    /// Rename an organization.
    fn rename_org(org: Uuid, request: &CreateOrganization) -> Organization;
    /// Sites.
    fn sites(org: Uuid) -> Vec<Site>;
    /// Add a site.
    fn create_site(org: Uuid, request: &CreateSite) -> Site;
    /// Close a site.
    fn delete_site(org: Uuid, site: Uuid) -> ();
    /// Members.
    fn members(org: Uuid) -> Vec<Member>;
    /// Change a member's role or site.
    fn update_member(org: Uuid, member: Uuid, update: &UpdateMember) -> ();
    /// Remove a member, or leave.
    fn remove_member(org: Uuid, member: Uuid) -> ();
    /// Invitations.
    fn org_invites(org: Uuid) -> Vec<InviteInfo>;
    /// Invite a member.
    fn create_org_invite(org: Uuid, request: &CreateInvite) -> InviteCreated;
    /// Revoke an invitation.
    fn revoke_org_invite(org: Uuid, invite: Uuid) -> ();
    /// Join through an invitation.
    fn accept_org_invite(token: &Secret) -> Organization;
    /// Aggregates.
    fn org_metrics(org: Uuid) -> OrgMetrics;
    /// A share link's content, without an account.
    fn preview_share(token: &Secret) -> SharePreview;
    /// Redeem a share link.
    fn redeem_share(token: &Secret) -> RedeemedShare;
    /// Limit a share's redemptions.
    fn set_share_limit(share: Uuid, limit: &ShareLimit) -> ();
    /// Redemptions of a share.
    fn share_uses(share: Uuid) -> ShareUses;
    /// Put a client's ended link away.
    fn archive_client(client: Uuid) -> ();
    /// Ask a client for one more category.
    fn request_access(client: Uuid, request: &myos_api::links::RequestAccess) -> Uuid;
    /// Answer a professional's request.
    fn answer_request(request: Uuid, accepted: bool, cycle_level: Option<CycleLevel>) -> ();
    /// Mark a client's alert resolved or open again.
    fn resolve_alert(client: Uuid, kind: myos_api::summary::AlertKind, resolved: bool) -> ();
    /// Name the client on a link.
    fn set_client_name(link: Uuid, name: &myos_api::links::SetClientName) -> ();
    /// DP5's dashboard.
    fn org_dashboard(org: Uuid, site: Option<Uuid>, days: u32) -> myos_api::orgs::OrgDashboard;
    /// Whether the server can link Strava (no account needed).
    fn strava_available() -> myos_api::strava::StravaAvailability;
    /// Whether Strava can be linked and the account's link.
    fn strava_status() -> StravaStatus;
    /// Link Strava with a browser flow's code.
    fn link_strava(link: &StravaLink) -> StravaStatus;
    /// End the Strava link.
    fn unlink_strava() -> ();
    /// Activities read from Strava after a cursor.
    fn strava_activities(after: i64, limit: u32) -> StravaActivities;
}

/// The server over HTTPS.
#[derive(Debug)]
pub struct HttpBackend {
    api: ApiClient,
    base: String,
    access: Option<Zeroizing<String>>,
}

impl HttpBackend {
    /// A client of the server at `base` (`https://`, or `http://` to a
    /// loopback address).
    pub fn new(base: &str) -> Result<Self, ApiError> {
        Ok(Self {
            api: ApiClient::new(base)?,
            base: base.to_owned(),
            access: None,
        })
    }
}

/// Sort a failed sync round by what the scheduler does next.
fn classify(error: myos_store::Error) -> SyncFailure {
    let http = match &error {
        myos_store::Error::Transport(inner) => inner.downcast_ref::<HttpError>(),
        _ => None,
    };
    match http {
        Some(HttpError::Unauthorized) => SyncFailure::Unauthorized,
        Some(HttpError::AccountDeleted) => SyncFailure::AccountDeleted,
        Some(HttpError::Request(_)) => SyncFailure::Offline(error),
        _ => SyncFailure::Failed(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_failures_are_sorted() {
        let wrap = |error: HttpError| myos_store::Error::Transport(Box::new(error));
        assert!(matches!(
            classify(wrap(HttpError::Unauthorized)),
            SyncFailure::Unauthorized
        ));
        assert!(matches!(
            classify(wrap(HttpError::AccountDeleted)),
            SyncFailure::AccountDeleted
        ));
        assert!(matches!(
            classify(wrap(HttpError::Status(500))),
            SyncFailure::Failed(_)
        ));
        assert!(matches!(
            classify(myos_store::Error::NoAccount),
            SyncFailure::Failed(_)
        ));
    }

    #[test]
    fn plain_http_is_refused_outside_loopback() {
        assert!(HttpBackend::new("http://sync.example.com").is_err());
        assert!(HttpBackend::new("http://127.0.0.1:9").is_ok());
    }
}
