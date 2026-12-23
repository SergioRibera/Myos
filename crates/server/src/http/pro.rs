//! The professional side: profile, client invitations, audited client
//! reads, deliveries, organizations.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use myos_api::ErrorCode;
use myos_api::deliveries::{CreateDelivery, DeliveryInfo};
use myos_api::links::{
    ClientEntry, CreateClientInvite, EmailInviteFailure, EmailInvites, EmailInvitesSent,
    INVITE_CODE_LEN, InviteCode,
};
use myos_api::orgs::{
    CreateInvite, CreateOrganization, CreateSite, InviteCreated, InviteInfo, Member, OrgMetrics,
    Organization, ProfessionalProfile, Site, TokenRequest, UpdateMember,
};
use myos_api::summary::ClientSummary;
use serde::Deserialize;
use uuid::Uuid;

use super::account::invite_hash;
use super::sync::binary;
use super::{ApiError, ApiResult, AppState, Body, Params, QueryOf, json};
use crate::auth::Principal;
use crate::mail::MailLanguage;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/pro/profile", get(profile).put(set_profile))
        .route("/v1/pro/client-invites", post(create_client_invite))
        .route("/v1/pro/client-invites/email", post(email_client_invites))
        .route("/v1/pro/client-invites/{id}", delete(revoke_client_invite))
        .route("/v1/pro/clients", get(clients))
        .route("/v1/pro/clients/{client}/rows", get(client_rows))
        .route("/v1/pro/clients/{client}/summary", get(client_summary))
        .route("/v1/pro/clients/{client}/deliveries", post(create_delivery))
        .route("/v1/pro/alerts", get(alerts))
        .route("/v1/orgs", post(create_org).get(orgs))
        .route("/v1/orgs/invites/accept", post(accept_invite))
        .route("/v1/orgs/{org}", get(org).patch(rename_org))
        .route("/v1/orgs/{org}/sites", get(sites).post(create_site))
        .route("/v1/orgs/{org}/sites/{site}", delete(delete_site))
        .route("/v1/orgs/{org}/members", get(members))
        .route(
            "/v1/orgs/{org}/members/{user}",
            patch(update_member).delete(remove_member),
        )
        .route("/v1/orgs/{org}/invites", get(invites).post(create_invite))
        .route("/v1/orgs/{org}/invites/{invite}", delete(revoke_invite))
        .route("/v1/orgs/{org}/metrics", get(metrics))
        .route("/v1/orgs/{org}/dashboard", get(dashboard))
        .route("/v1/pro/clients/{client}/requests", post(request_access))
        .route("/v1/pro/clients/{client}/archive", post(archive_client))
        .route(
            "/v1/pro/clients/{client}/alerts/{kind}",
            post(resolve_alert).delete(reopen_alert),
        )
}

async fn profile(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<ProfessionalProfile> {
    json(state.db.professional(principal.user).await?)
}

async fn set_profile(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(profile): Body<ProfessionalProfile>,
) -> ApiResult<ProfessionalProfile> {
    profile.validate()?;
    state.db.set_professional(principal.user, &profile).await?;
    json(profile)
}

/// A fresh short code for a client invitation.
fn fresh_code() -> Result<InviteCode, ApiError> {
    crate::secret::random::<INVITE_CODE_LEN>()
        .map(InviteCode::from_random)
        .map_err(|_| ApiError(ErrorCode::Internal))
}

async fn create_client_invite(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<CreateClientInvite>,
) -> ApiResult<InviteCreated> {
    request.validate()?;
    let code = fresh_code()?;
    let mut created = state
        .db
        .create_client_invite(
            principal.user,
            &request,
            &state.identity.invite_code_hash(&code),
            None,
            false,
        )
        .await?;
    created.code = Some(myos_api::Secret(code.display()));
    json(created)
}

/// Mailed invitations a professional may send in 24 hours.
const MAILED_PER_DAY: u32 = 100;

/// One invitation per recipient, each mailed with its link and code. The
/// addresses are only handed to the mail server: never stored or logged.
async fn email_client_invites(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<EmailInvites>,
) -> ApiResult<EmailInvitesSent> {
    request.validate()?;
    let base = state
        .config
        .public_url
        .clone()
        .ok_or(ApiError(ErrorCode::ProviderNotConfigured))?;
    let professional = state.db.professional(principal.user).await?;
    let language = MailLanguage::from_tag(request.language.as_deref());
    let mut left =
        MAILED_PER_DAY.saturating_sub(state.db.mailed_invites_today(principal.user).await?);
    let mut results = Vec::with_capacity(request.recipients.len());
    for recipient in &request.recipients {
        if crate::secret::normalise_email(recipient.email.expose()).is_none() {
            results.push(Err(EmailInviteFailure::InvalidAddress));
            continue;
        }
        if left == 0 {
            results.push(Err(EmailInviteFailure::DailyLimit));
            continue;
        }
        let code = fresh_code()?;
        let created = state
            .db
            .create_client_invite(
                principal.user,
                &request.invite,
                &state.identity.invite_code_hash(&code),
                recipient.name.as_deref(),
                true,
            )
            .await?;
        left -= 1;
        let link = format!("{base}/i/{}", created.token.expose());
        let sent = state
            .identity
            .mail_invitation(
                recipient.email.expose(),
                language,
                &professional.display_name,
                &link,
                &code.display(),
                request.invite.expires_in_hours,
            )
            .await;
        match sent {
            Ok(()) => results.push(Ok(created.id)),
            Err(failure) => {
                // Not sent: the invitation nobody received goes.
                state
                    .db
                    .revoke_client_invite(principal.user, created.id)
                    .await?;
                results.push(Err(failure));
            }
        }
    }
    json(EmailInvitesSent { results })
}

async fn revoke_client_invite(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.db.revoke_client_invite(principal.user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clients(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<ClientEntry>> {
    json(state.db.pro_clients(principal.user).await?)
}

/// Query of `GET /v1/pro/clients/{client}/rows`.
#[derive(Debug, Deserialize)]
struct RowsQuery {
    #[serde(default)]
    after: i64,
    #[serde(default = "default_limit")]
    limit: u32,
}

const fn default_limit() -> u32 {
    500
}

/// The client's rows the professional may read, as a TLV pull page
/// (`myos_sync_wire::message`); page until an empty page.
async fn client_rows(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(client): Params<Uuid>,
    QueryOf(query): QueryOf<RowsQuery>,
) -> Response {
    match state
        .db
        .pro_client_rows(principal.user, client, query.after, query.limit)
        .await
    {
        Ok(page) => page
            .encode()
            .map_or_else(|_| ApiError(ErrorCode::Internal).into_response(), binary),
        Err(error) => ApiError::from(error).into_response(),
    }
}

async fn client_summary(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(client): Params<Uuid>,
) -> ApiResult<ClientSummary> {
    json(state.db.pro_client_summary(principal.user, client).await?)
}

async fn alerts(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<ClientSummary>> {
    let entries = state.db.pro_clients(principal.user).await?;
    json(
        entries
            .into_iter()
            .filter_map(|entry| entry.summary)
            .filter(|summary| !summary.alerts.is_empty())
            .collect(),
    )
}

async fn create_delivery(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(client): Params<Uuid>,
    Body(request): Body<CreateDelivery>,
) -> ApiResult<DeliveryInfo> {
    request.validate()?;
    let delivery = state
        .db
        .create_delivery(principal.user, client, &request)
        .await?;
    state.wake_push();
    json(delivery)
}

async fn create_org(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<CreateOrganization>,
) -> ApiResult<Organization> {
    request.validate()?;
    json(
        state
            .db
            .create_org(principal.user, &request.name, state.config.org_defaults)
            .await?,
    )
}

async fn orgs(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<Organization>> {
    json(state.db.orgs(principal.user).await?)
}

async fn org(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
) -> ApiResult<Organization> {
    json(state.db.org(principal.user, org).await?)
}

async fn rename_org(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
    Body(request): Body<CreateOrganization>,
) -> ApiResult<Organization> {
    request.validate()?;
    state
        .db
        .rename_org(principal.user, org, &request.name)
        .await?;
    json(state.db.org(principal.user, org).await?)
}

async fn sites(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
) -> ApiResult<Vec<Site>> {
    json(state.db.sites(principal.user, org).await?)
}

async fn create_site(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
    Body(request): Body<CreateSite>,
) -> ApiResult<Site> {
    request.validate()?;
    json(
        state
            .db
            .create_site(
                principal.user,
                org,
                &request.name,
                request.address.as_deref(),
            )
            .await?,
    )
}

async fn delete_site(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params((org, site)): Params<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    state.db.delete_site(principal.user, org, site).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn members(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
) -> ApiResult<Vec<Member>> {
    json(state.db.members(principal.user, org).await?)
}

async fn update_member(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params((org, member)): Params<(Uuid, Uuid)>,
    Body(update): Body<UpdateMember>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .update_member(principal.user, org, member, update)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_member(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params((org, member)): Params<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    state.db.remove_member(principal.user, org, member).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn invites(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
) -> ApiResult<Vec<InviteInfo>> {
    json(state.db.org_invites(principal.user, org).await?)
}

async fn create_invite(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
    Body(request): Body<CreateInvite>,
) -> ApiResult<InviteCreated> {
    request.validate()?;
    json(
        state
            .db
            .create_org_invite(principal.user, org, request)
            .await?,
    )
}

async fn revoke_invite(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params((org, invite)): Params<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .revoke_org_invite(principal.user, org, invite)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn accept_invite(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<TokenRequest>,
) -> ApiResult<Organization> {
    let hash = invite_hash(request.token.expose())?;
    json(state.db.accept_org_invite(principal.user, &hash).await?)
}

async fn metrics(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
) -> ApiResult<OrgMetrics> {
    json(state.db.org_metrics(principal.user, org).await?)
}

#[derive(Debug, Deserialize)]
struct SiteFilter {
    site: Option<Uuid>,
    days: Option<u32>,
}

async fn dashboard(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(org): Params<Uuid>,
    QueryOf(filter): QueryOf<SiteFilter>,
) -> ApiResult<myos_api::orgs::OrgDashboard> {
    json(
        state
            .db
            .org_dashboard(principal.user, org, filter.site, filter.days.unwrap_or(90))
            .await?,
    )
}

async fn request_access(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(client): Params<Uuid>,
    Body(request): Body<myos_api::links::RequestAccess>,
) -> ApiResult<Uuid> {
    request.validate()?;
    let id = state
        .db
        .request_access(principal.user, client, &request)
        .await?;
    state.wake_push();
    json(id)
}

async fn archive_client(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(client): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.db.archive_client(principal.user, client).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn alert_kind(code: i16) -> Result<myos_api::summary::AlertKind, ApiError> {
    myos_api::summary::AlertKind::from_code(code).ok_or(ApiError(ErrorCode::InvalidRequest))
}

async fn resolve_alert(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params((client, kind)): Params<(Uuid, i16)>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .resolve_alert(principal.user, client, alert_kind(kind)?, true)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reopen_alert(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params((client, kind)): Params<(Uuid, i16)>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .resolve_alert(principal.user, client, alert_kind(kind)?, false)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
