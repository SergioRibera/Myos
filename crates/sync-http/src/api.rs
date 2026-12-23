//! Client of the JSON API (`docs/api.md`): sign-in, account, consent, the
//! professional panel, shares.
//!
//! Blocking like the sync transport; run it off the UI thread. The access
//! token is short-lived: on [`ApiError::is_unauthorized`] call
//! [`ApiClient::refresh`] with the stored refresh token (it rotates: keep
//! the new one) and retry; [`ApiError::is_account_deleted`] means the
//! account is gone and local data must be wiped.
//!
//! Sign-in with the istmo plugins:
//!
//! - `istmo-google-sign-in`: take a nonce from [`ApiClient::nonce`], put it
//!   in `SignInConfig::nonce`, then send `SignInAccount::id_token` with the
//!   same nonce to [`ApiClient::sign_in_id_token`].
//! - Sign in with Apple on Apple platforms: give Apple
//!   the result of [`apple_nonce`] and send the identity token with the nonce as
//!   issued.
//! - `istmo-web-auth` (Apple on Android / desktop, Google on desktop):
//!   build the authorization URL with the server nonce as `nonce` and the
//!   flow's PKCE challenge, then send the callback's code, the flow's
//!   verifier and redirect URI to [`ApiClient::sign_in_code`].

use std::time::Duration;

use myos_api::account::{AccountExport, AccountInfo, DeletionScheduled};
use myos_api::auth::{
    CodeSignIn, EmailStart, EmailStarted, EmailVerify, IdTokenSignIn, IdentityInfo, LinkEmail,
    LinkIdToken, NonceResponse, ReauthCode, ReauthEmail, ReauthIdToken, Reauthenticated,
    RefreshRequest, SessionInfo, SignedIn, TokenPair,
};
use myos_api::deliveries::{CreateDelivery, DeliveryInfo};
use myos_api::links::{
    AcceptLink, AddGrant, AuditEntry, ClientEntry, CreateClientInvite, GrantInfo, LinkInfo,
    LinkPreview, SetCycleLevel,
};
use myos_api::orgs::{
    CreateInvite, CreateOrganization, CreateSite, InviteCreated, InviteInfo, Member, OrgMetrics,
    Organization, ProfessionalProfile, Site, TokenRequest, UpdateMember,
};
use myos_api::shares::{RedeemedShare, ShareLimit, SharePreview, ShareToken, ShareUses};
use myos_api::summary::{ClientSummary, PublishSummary};
use myos_api::{CycleLevel, ErrorBody, ErrorCode, Secret};
use myos_sync_wire::protocol::PullPage;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::secure;

/// Largest JSON response read.
const JSON_LIMIT: u64 = 16 * 1024 * 1024;

/// An API call failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ApiError {
    /// The request could not be sent or the response read.
    #[error("request failed")]
    Request(#[from] ureq::Error),
    /// The server answered with an error.
    #[error("server answered {status} ({code:?})")]
    Server {
        /// HTTP status.
        status: u16,
        /// The error body's code, when the body had one.
        code: Option<ErrorCode>,
    },
    /// The server URL is not `https://` (plain HTTP only to loopback).
    #[error("server must be reached over https")]
    Insecure,
    /// The call needs an access token and none is set.
    #[error("not signed in")]
    NotSignedIn,
    /// A binary answer could not be decoded.
    #[error("malformed answer")]
    Message(#[from] myos_sync_wire::tlv::TlvError),
}

impl ApiError {
    /// The error code the server sent.
    #[must_use]
    pub const fn code(&self) -> Option<ErrorCode> {
        match self {
            Self::Server { code, .. } => *code,
            Self::Request(_) | Self::Insecure | Self::NotSignedIn | Self::Message(_) => None,
        }
    }

    /// The access token is missing or expired: refresh, then retry.
    #[must_use]
    pub const fn is_unauthorized(&self) -> bool {
        matches!(self.code(), Some(ErrorCode::Unauthorized)) || matches!(self, Self::NotSignedIn)
    }

    /// The account was deleted: wipe local data.
    #[must_use]
    pub const fn is_account_deleted(&self) -> bool {
        matches!(self.code(), Some(ErrorCode::AccountDeleted))
    }
}

/// What to give Sign in with Apple as the request nonce: the SHA-256 (hex)
/// of the server nonce. The server accepts the token with either form.
#[must_use]
pub fn apple_nonce(nonce: &Secret) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(nonce.expose().as_bytes()).iter().fold(
        String::with_capacity(64),
        |mut out, byte| {
            use std::fmt::Write as _;
            let _infallible = write!(out, "{byte:02x}");
            out
        },
    )
}

/// Blocking client of the server's JSON API.
pub struct ApiClient {
    agent: ureq::Agent,
    base: String,
    access: Option<zeroize::Zeroizing<String>>,
}

// Manual impl: the token must not reach logs.
impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiClient")
            .field("base", &self.base)
            .field("signed_in", &self.access.is_some())
            .finish_non_exhaustive()
    }
}

enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl ApiClient {
    /// Client of the server at `base`; `https://` (plain `http://` only to a
    /// loopback address).
    pub fn new(base: &str) -> Result<Self, ApiError> {
        if !secure(base) {
            return Err(ApiError::Insecure);
        }
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build();
        Ok(Self {
            agent: ureq::Agent::new_with_config(config),
            base: base.trim_end_matches('/').to_owned(),
            access: None,
        })
    }

    /// Use `token` for authenticated calls.
    pub fn set_access_token(&mut self, token: &Secret) {
        self.access = Some(zeroize::Zeroizing::new(token.expose().to_owned()));
    }

    /// Forget the access token.
    pub fn clear_access_token(&mut self) {
        self.access = None;
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn authorization(&self) -> Result<String, ApiError> {
        self.access
            .as_ref()
            .map(|token| format!("Bearer {}", token.as_str()))
            .ok_or(ApiError::NotSignedIn)
    }

    fn call(
        &self,
        method: &Method,
        path: &str,
        body: Option<Vec<u8>>,
        auth: bool,
    ) -> Result<ureq::http::Response<ureq::Body>, ApiError> {
        let url = self.url(path);
        let authorization = if auth {
            Some(self.authorization()?)
        } else {
            None
        };
        macro_rules! with_auth {
            ($request:expr) => {{
                let request = $request;
                match &authorization {
                    Some(value) => request.header("Authorization", value),
                    None => request,
                }
            }};
        }
        let body = body.unwrap_or_default();
        let response = match method {
            Method::Get => with_auth!(self.agent.get(&url)).call()?,
            Method::Delete => with_auth!(self.agent.delete(&url)).call()?,
            Method::Post => with_auth!(self.agent.post(&url))
                .header("Content-Type", "application/json")
                .send(&body[..])?,
            Method::Put => with_auth!(self.agent.put(&url))
                .header("Content-Type", "application/json")
                .send(&body[..])?,
            Method::Patch => with_auth!(self.agent.patch(&url))
                .header("Content-Type", "application/json")
                .send(&body[..])?,
        };
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(response);
        }
        let code = response
            .into_body()
            .into_with_config()
            .limit(64 * 1024)
            .read_json::<ErrorBody>()
            .ok()
            .map(|body| body.error);
        Err(ApiError::Server { status, code })
    }

    fn json<T: DeserializeOwned>(
        &self,
        method: &Method,
        path: &str,
        body: Option<&impl Serialize>,
        auth: bool,
    ) -> Result<T, ApiError> {
        let bytes = body.map(encode).transpose()?;
        Ok(self
            .call(method, path, bytes, auth)?
            .into_body()
            .into_with_config()
            .limit(JSON_LIMIT)
            .read_json()?)
    }

    fn empty(
        &self,
        method: &Method,
        path: &str,
        body: Option<&impl Serialize>,
        auth: bool,
    ) -> Result<(), ApiError> {
        let bytes = body.map(encode).transpose()?;
        self.call(method, path, bytes, auth)?;
        Ok(())
    }

    // Sign-in.

    /// A single-use nonce for the next ID token.
    pub fn nonce(&self) -> Result<NonceResponse, ApiError> {
        self.json(&Method::Post, "/v1/auth/nonce", None::<&()>, false)
    }

    /// Sign in with an ID token obtained on the device; the access token is
    /// kept for later calls.
    pub fn sign_in_id_token(&mut self, request: &IdTokenSignIn) -> Result<SignedIn, ApiError> {
        let signed: SignedIn = self.json(&Method::Post, "/v1/auth/oidc", Some(request), false)?;
        self.set_access_token(&signed.tokens.access_token);
        Ok(signed)
    }

    /// Sign in with an authorization code from a browser flow.
    pub fn sign_in_code(&mut self, request: &CodeSignIn) -> Result<SignedIn, ApiError> {
        let signed: SignedIn =
            self.json(&Method::Post, "/v1/auth/oidc/code", Some(request), false)?;
        self.set_access_token(&signed.tokens.access_token);
        Ok(signed)
    }

    /// Mail a one-time code.
    pub fn email_start(&self, request: &EmailStart) -> Result<(), ApiError> {
        self.empty(&Method::Post, "/v1/auth/email/start", Some(request), false)
    }

    /// Mail a one-time code; the answer carries the attempt to send back
    /// with the code.
    pub fn email_start_attempt(&self, request: &EmailStart) -> Result<EmailStarted, ApiError> {
        self.json(&Method::Post, "/v1/auth/email/start", Some(request), false)
    }

    /// Sign in with a mailed code.
    pub fn email_verify(&mut self, request: &EmailVerify) -> Result<SignedIn, ApiError> {
        let signed: SignedIn =
            self.json(&Method::Post, "/v1/auth/email/verify", Some(request), false)?;
        self.set_access_token(&signed.tokens.access_token);
        Ok(signed)
    }

    /// Rotate the refresh token; the new access token is kept.
    pub fn refresh(&mut self, refresh_token: &Secret) -> Result<TokenPair, ApiError> {
        let pair: TokenPair = self.json(
            &Method::Post,
            "/v1/auth/refresh",
            Some(&RefreshRequest {
                refresh_token: refresh_token.clone(),
            }),
            false,
        )?;
        self.set_access_token(&pair.access_token);
        Ok(pair)
    }

    /// End this session.
    pub fn sign_out(&mut self) -> Result<(), ApiError> {
        self.empty(&Method::Post, "/v1/auth/sign-out", None::<&()>, true)?;
        self.clear_access_token();
        Ok(())
    }

    /// End every session of the account.
    pub fn sign_out_everywhere(&mut self) -> Result<(), ApiError> {
        self.empty(&Method::Post, "/v1/auth/sign-out-all", None::<&()>, true)?;
        self.clear_access_token();
        Ok(())
    }

    /// Signed-in devices.
    pub fn sessions(&self) -> Result<Vec<SessionInfo>, ApiError> {
        self.json(&Method::Get, "/v1/auth/sessions", None::<&()>, true)
    }

    /// Sign another device out.
    pub fn end_session(&self, session: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/auth/sessions/{session}"),
            None::<&()>,
            true,
        )
    }

    /// Linked identities.
    pub fn identities(&self) -> Result<Vec<IdentityInfo>, ApiError> {
        self.json(&Method::Get, "/v1/auth/identities", None::<&()>, true)
    }

    /// Link a provider account.
    pub fn link_id_token(&self, request: &LinkIdToken) -> Result<Vec<IdentityInfo>, ApiError> {
        self.json(
            &Method::Post,
            "/v1/auth/identities/oidc",
            Some(request),
            true,
        )
    }

    /// Link an address (after [`ApiClient::email_start`]).
    pub fn link_email(&self, request: &LinkEmail) -> Result<Vec<IdentityInfo>, ApiError> {
        self.json(
            &Method::Post,
            "/v1/auth/identities/email",
            Some(request),
            true,
        )
    }

    /// Prove again who owns the session with a fresh ID token (before
    /// linking or removing identities, or asking for deletion).
    pub fn reauth_id_token(&self, request: &ReauthIdToken) -> Result<Reauthenticated, ApiError> {
        self.json(&Method::Post, "/v1/auth/reauth/oidc", Some(request), true)
    }

    /// The same with a browser flow's authorization code (where no native
    /// provider exists).
    pub fn reauth_code(&self, request: &ReauthCode) -> Result<Reauthenticated, ApiError> {
        self.json(&Method::Post, "/v1/auth/reauth/code", Some(request), true)
    }

    /// The same with a mailed code (after [`ApiClient::email_start_attempt`]).
    pub fn reauth_email(&self, request: &ReauthEmail) -> Result<Reauthenticated, ApiError> {
        self.json(&Method::Post, "/v1/auth/reauth/email", Some(request), true)
    }

    /// Remove an identity (not the last).
    pub fn unlink_identity(&self, identity: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/auth/identities/{identity}"),
            None::<&()>,
            true,
        )
    }

    // Account.

    /// The account and its key.
    pub fn account(&self) -> Result<AccountInfo, ApiError> {
        self.json(&Method::Get, "/v1/account", None::<&()>, true)
    }

    /// What the server keeps about the account.
    pub fn export(&self) -> Result<AccountExport, ApiError> {
        self.json(&Method::Get, "/v1/account/export", None::<&()>, true)
    }

    /// Request deletion (purged after the grace period).
    pub fn schedule_deletion(&self) -> Result<DeletionScheduled, ApiError> {
        self.json(&Method::Post, "/v1/account/deletion", None::<&()>, true)
    }

    /// Cancel a pending deletion.
    pub fn cancel_deletion(&self) -> Result<(), ApiError> {
        self.empty(&Method::Delete, "/v1/account/deletion", None::<&()>, true)
    }

    // Push.

    /// Whether the server sends push messages, and its VAPID key.
    pub fn push_config(&self) -> Result<myos_api::push::PushConfig, ApiError> {
        self.json(&Method::Get, "/v1/push/config", None::<&()>, true)
    }

    /// Register this session's push target.
    pub fn register_push(&self, request: &myos_api::push::RegisterPush) -> Result<(), ApiError> {
        self.empty(&Method::Put, "/v1/push/target", Some(request), true)
    }

    /// Remove this session's push target.
    pub fn unregister_push(&self) -> Result<(), ApiError> {
        self.empty(&Method::Delete, "/v1/push/target", None::<&()>, true)
    }

    /// Publish the device's summary for professionals.
    pub fn publish_summary(&self, summary: &PublishSummary) -> Result<(), ApiError> {
        self.empty(&Method::Put, "/v1/summary", Some(summary), true)
    }

    // Links and consent (client side).

    /// Live links with professionals.
    pub fn links(&self) -> Result<Vec<LinkInfo>, ApiError> {
        self.json(&Method::Get, "/v1/links", None::<&()>, true)
    }

    /// What an invitation asks for.
    pub fn preview_link(&self, token: &Secret) -> Result<LinkPreview, ApiError> {
        self.json(
            &Method::Post,
            "/v1/links/preview",
            Some(&TokenRequest {
                token: token.clone(),
            }),
            true,
        )
    }

    /// Accept an invitation with the chosen grants.
    pub fn accept_link(&self, request: &AcceptLink) -> Result<LinkInfo, ApiError> {
        self.json(&Method::Post, "/v1/links/accept", Some(request), true)
    }

    /// End a link (either side); every grant on it ends.
    pub fn end_link(&self, link: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/links/{link}"),
            None::<&()>,
            true,
        )
    }

    /// Share one more category on a link.
    pub fn add_grant(&self, link: Uuid, request: &AddGrant) -> Result<GrantInfo, ApiError> {
        self.json(
            &Method::Post,
            &format!("/v1/links/{link}/grants"),
            Some(request),
            true,
        )
    }

    /// Change the level of a cycle grant.
    pub fn set_cycle_level(&self, grant: Uuid, level: CycleLevel) -> Result<(), ApiError> {
        self.empty(
            &Method::Patch,
            &format!("/v1/grants/{grant}"),
            Some(&SetCycleLevel { cycle_level: level }),
            true,
        )
    }

    /// Revoke a grant (client or professional).
    pub fn revoke_grant(&self, grant: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/grants/{grant}"),
            None::<&()>,
            true,
        )
    }

    /// Who read the account's data (and what the account read).
    pub fn audit(&self) -> Result<Vec<AuditEntry>, ApiError> {
        self.json(&Method::Get, "/v1/audit", None::<&()>, true)
    }

    /// Deliveries sent or received.
    pub fn deliveries(&self) -> Result<Vec<DeliveryInfo>, ApiError> {
        self.json(&Method::Get, "/v1/deliveries", None::<&()>, true)
    }

    /// Keep a delivery (client).
    pub fn accept_delivery(&self, delivery: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Post,
            &format!("/v1/deliveries/{delivery}/accept"),
            None::<&()>,
            true,
        )
    }

    /// Dismiss a delivery (client).
    pub fn dismiss_delivery(&self, delivery: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Post,
            &format!("/v1/deliveries/{delivery}/dismiss"),
            None::<&()>,
            true,
        )
    }

    /// Withdraw a pending delivery (professional).
    pub fn withdraw_delivery(&self, delivery: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Post,
            &format!("/v1/deliveries/{delivery}/withdraw"),
            None::<&()>,
            true,
        )
    }

    // Professional.

    /// The caller's professional profile.
    pub fn professional_profile(&self) -> Result<ProfessionalProfile, ApiError> {
        self.json(&Method::Get, "/v1/pro/profile", None::<&()>, true)
    }

    /// Become (or edit) a professional.
    pub fn set_professional_profile(
        &self,
        profile: &ProfessionalProfile,
    ) -> Result<ProfessionalProfile, ApiError> {
        self.json(&Method::Put, "/v1/pro/profile", Some(profile), true)
    }

    /// Invite a client.
    pub fn create_client_invite(
        &self,
        request: &CreateClientInvite,
    ) -> Result<InviteCreated, ApiError> {
        self.json(&Method::Post, "/v1/pro/client-invites", Some(request), true)
    }

    /// Mail one client invitation per recipient (link and code).
    pub fn email_client_invites(
        &self,
        request: &myos_api::links::EmailInvites,
    ) -> Result<myos_api::links::EmailInvitesSent, ApiError> {
        self.json(
            &Method::Post,
            "/v1/pro/client-invites/email",
            Some(request),
            true,
        )
    }

    /// Withdraw an unused client invitation.
    pub fn revoke_client_invite(&self, invite: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/pro/client-invites/{invite}"),
            None::<&()>,
            true,
        )
    }

    /// Live clients with their summaries (audited).
    pub fn pro_clients(&self) -> Result<Vec<ClientEntry>, ApiError> {
        self.json(&Method::Get, "/v1/pro/clients", None::<&()>, true)
    }

    /// A page of a client's rows the caller may read (audited); page until
    /// an empty page.
    pub fn pro_client_rows(
        &self,
        client: Uuid,
        after: i64,
        limit: u32,
    ) -> Result<PullPage, ApiError> {
        let response = self.call(
            &Method::Get,
            &format!("/v1/pro/clients/{client}/rows?after={after}&limit={limit}"),
            None,
            true,
        )?;
        let bytes = response
            .into_body()
            .into_with_config()
            .limit(crate::RESPONSE_LIMIT)
            .read_to_vec()?;
        Ok(PullPage::decode(&bytes)?)
    }

    /// One client's summary (audited).
    pub fn pro_client_summary(&self, client: Uuid) -> Result<ClientSummary, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/pro/clients/{client}/summary"),
            None::<&()>,
            true,
        )
    }

    /// Summaries with active alerts (audited).
    pub fn pro_alerts(&self) -> Result<Vec<ClientSummary>, ApiError> {
        self.json(&Method::Get, "/v1/pro/alerts", None::<&()>, true)
    }

    /// Send a client a routine, plan, periodization or comment.
    pub fn send_delivery(
        &self,
        client: Uuid,
        request: &CreateDelivery,
    ) -> Result<DeliveryInfo, ApiError> {
        self.json(
            &Method::Post,
            &format!("/v1/pro/clients/{client}/deliveries"),
            Some(request),
            true,
        )
    }

    // Organizations.

    /// Create an organization (the caller owns it).
    pub fn create_org(&self, request: &CreateOrganization) -> Result<Organization, ApiError> {
        self.json(&Method::Post, "/v1/orgs", Some(request), true)
    }

    /// The caller's organizations.
    pub fn orgs(&self) -> Result<Vec<Organization>, ApiError> {
        self.json(&Method::Get, "/v1/orgs", None::<&()>, true)
    }

    /// One organization.
    pub fn org(&self, org: Uuid) -> Result<Organization, ApiError> {
        self.json(&Method::Get, &format!("/v1/orgs/{org}"), None::<&()>, true)
    }

    /// Rename (owners, admins).
    pub fn rename_org(
        &self,
        org: Uuid,
        request: &CreateOrganization,
    ) -> Result<Organization, ApiError> {
        self.json(
            &Method::Patch,
            &format!("/v1/orgs/{org}"),
            Some(request),
            true,
        )
    }

    /// Sites.
    pub fn sites(&self, org: Uuid) -> Result<Vec<Site>, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/orgs/{org}/sites"),
            None::<&()>,
            true,
        )
    }

    /// Add a site (owners, admins).
    pub fn create_site(&self, org: Uuid, request: &CreateSite) -> Result<Site, ApiError> {
        self.json(
            &Method::Post,
            &format!("/v1/orgs/{org}/sites"),
            Some(request),
            true,
        )
    }

    /// Close a site (owners, admins).
    pub fn delete_site(&self, org: Uuid, site: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/orgs/{org}/sites/{site}"),
            None::<&()>,
            true,
        )
    }

    /// Members.
    pub fn members(&self, org: Uuid) -> Result<Vec<Member>, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/orgs/{org}/members"),
            None::<&()>,
            true,
        )
    }

    /// Change a member's role or site.
    pub fn update_member(
        &self,
        org: Uuid,
        member: Uuid,
        update: &UpdateMember,
    ) -> Result<(), ApiError> {
        self.empty(
            &Method::Patch,
            &format!("/v1/orgs/{org}/members/{member}"),
            Some(update),
            true,
        )
    }

    /// Remove a member, or leave.
    pub fn remove_member(&self, org: Uuid, member: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/orgs/{org}/members/{member}"),
            None::<&()>,
            true,
        )
    }

    /// Invitations (owners, admins).
    pub fn org_invites(&self, org: Uuid) -> Result<Vec<InviteInfo>, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/orgs/{org}/invites"),
            None::<&()>,
            true,
        )
    }

    /// Invite a member.
    pub fn create_org_invite(
        &self,
        org: Uuid,
        request: &CreateInvite,
    ) -> Result<InviteCreated, ApiError> {
        self.json(
            &Method::Post,
            &format!("/v1/orgs/{org}/invites"),
            Some(request),
            true,
        )
    }

    /// Revoke an invitation.
    pub fn revoke_org_invite(&self, org: Uuid, invite: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            &format!("/v1/orgs/{org}/invites/{invite}"),
            None::<&()>,
            true,
        )
    }

    /// Join through an invitation.
    pub fn accept_org_invite(&self, token: &Secret) -> Result<Organization, ApiError> {
        self.json(
            &Method::Post,
            "/v1/orgs/invites/accept",
            Some(&TokenRequest {
                token: token.clone(),
            }),
            true,
        )
    }

    /// Aggregates (owners, admins).
    pub fn org_metrics(&self, org: Uuid) -> Result<OrgMetrics, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/orgs/{org}/metrics"),
            None::<&()>,
            true,
        )
    }

    // Shares.

    /// What a share link holds, without an account.
    pub fn preview_share(&self, token: &Secret) -> Result<SharePreview, ApiError> {
        self.json(
            &Method::Post,
            "/v1/shares/preview",
            Some(&ShareToken {
                token: token.clone(),
            }),
            false,
        )
    }

    /// Redeem a share link.
    pub fn redeem_share(&self, token: &Secret) -> Result<RedeemedShare, ApiError> {
        self.json(
            &Method::Post,
            "/v1/shares/redeem",
            Some(&ShareToken {
                token: token.clone(),
            }),
            true,
        )
    }

    /// Limit how many accounts may redeem the caller's share.
    pub fn set_share_limit(&self, share: Uuid, limit: &ShareLimit) -> Result<(), ApiError> {
        self.empty(
            &Method::Put,
            &format!("/v1/shares/{share}/limit"),
            Some(limit),
            true,
        )
    }

    /// Redemptions of the caller's share.
    pub fn share_uses(&self, share: Uuid) -> Result<ShareUses, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/shares/{share}/uses"),
            None::<&()>,
            true,
        )
    }

    /// Whether the server can link Strava (no account needed).
    pub fn strava_available(&self) -> Result<myos_api::strava::StravaAvailability, ApiError> {
        self.json(
            &Method::Get,
            "/v1/integrations/strava/available",
            None::<&()>,
            false,
        )
    }

    /// The account's Strava link and whether the server can link Strava.
    pub fn strava_status(&self) -> Result<myos_api::strava::StravaStatus, ApiError> {
        self.json(&Method::Get, "/v1/integrations/strava", None::<&()>, true)
    }

    /// Link Strava with the code the browser returned.
    pub fn link_strava(
        &self,
        link: &myos_api::strava::StravaLink,
    ) -> Result<myos_api::strava::StravaStatus, ApiError> {
        self.json(&Method::Post, "/v1/integrations/strava", Some(link), true)
    }

    /// End the Strava link (the server revokes its tokens).
    pub fn unlink_strava(&self) -> Result<(), ApiError> {
        self.empty(
            &Method::Delete,
            "/v1/integrations/strava",
            None::<&()>,
            true,
        )
    }

    /// The professional puts a client's ended link away.
    pub fn archive_client(&self, client: Uuid) -> Result<(), ApiError> {
        self.empty(
            &Method::Post,
            &format!("/v1/pro/clients/{client}/archive"),
            None::<&()>,
            true,
        )
    }

    /// Mark a client's alert resolved (`true`) or open again.
    pub fn resolve_alert(
        &self,
        client: Uuid,
        kind: myos_api::summary::AlertKind,
        resolved: bool,
    ) -> Result<(), ApiError> {
        self.empty(
            if resolved {
                &Method::Post
            } else {
                &Method::Delete
            },
            &format!("/v1/pro/clients/{client}/alerts/{}", kind.code()),
            None::<&()>,
            true,
        )
    }

    /// The professional asks a client for one more category (once).
    pub fn request_access(
        &self,
        client: Uuid,
        request: &myos_api::links::RequestAccess,
    ) -> Result<Uuid, ApiError> {
        self.json(
            &Method::Post,
            &format!("/v1/pro/clients/{client}/requests"),
            Some(request),
            true,
        )
    }

    /// The client answers a request for more data.
    pub fn answer_request(
        &self,
        request: Uuid,
        accepted: bool,
        cycle_level: Option<myos_api::CycleLevel>,
    ) -> Result<(), ApiError> {
        self.empty(
            &Method::Post,
            &format!("/v1/requests/{request}"),
            Some(&myos_api::links::AnswerRequest {
                accepted,
                cycle_level,
            }),
            true,
        )
    }

    /// The client names themselves on a link.
    pub fn set_client_name(
        &self,
        link: Uuid,
        name: &myos_api::links::SetClientName,
    ) -> Result<(), ApiError> {
        self.empty(
            &Method::Put,
            &format!("/v1/links/{link}/name"),
            Some(name),
            true,
        )
    }

    /// DP5's dashboard of an organization or one site.
    pub fn org_dashboard(
        &self,
        org: Uuid,
        site: Option<Uuid>,
        days: u32,
    ) -> Result<myos_api::orgs::OrgDashboard, ApiError> {
        let path = site.map_or_else(
            || format!("/v1/orgs/{org}/dashboard?days={days}"),
            |site| format!("/v1/orgs/{org}/dashboard?site={site}&days={days}"),
        );
        self.json(&Method::Get, &path, None::<&()>, true)
    }

    /// Activities read from Strava after `after`.
    pub fn strava_activities(
        &self,
        after: i64,
        limit: u32,
    ) -> Result<myos_api::strava::StravaActivities, ApiError> {
        self.json(
            &Method::Get,
            &format!("/v1/integrations/strava/activities?after={after}&limit={limit}"),
            None::<&()>,
            true,
        )
    }
}

fn encode(body: &impl Serialize) -> Result<Vec<u8>, ApiError> {
    serde_json::to_vec(body).map_err(|_| ApiError::Server {
        status: 0,
        code: Some(ErrorCode::InvalidRequest),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_gets_the_hex_sha256_and_plain_http_is_refused() {
        assert_eq!(
            apple_nonce(&Secret("abc".into())),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(matches!(
            ApiClient::new("http://example.com"),
            Err(ApiError::Insecure)
        ));
        let client = ApiClient::new("http://127.0.0.1:1").expect("loopback");
        assert!(matches!(client.account(), Err(ApiError::NotSignedIn)));
    }
}
