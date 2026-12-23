//! Account, summary publication, links and grants (client side), audit and
//! deliveries.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post, put};
use myos_api::account::{AccountExport, AccountInfo, DeletionScheduled};
use myos_api::deliveries::{DeliveryInfo, DeliveryState};
use myos_api::links::{
    AcceptLink, AddGrant, AuditEntry, GrantInfo, LinkInfo, LinkPreview, SetCycleLevel,
};
use myos_api::orgs::TokenRequest;
use myos_api::summary::PublishSummary;
use uuid::Uuid;

use super::{ApiError, ApiResult, AppState, Body, Params, json};
use crate::auth::Principal;
use crate::secret::Token;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/account", get(account))
        .route("/v1/account/export", get(export))
        .route(
            "/v1/account/deletion",
            post(schedule_deletion).delete(cancel_deletion),
        )
        .route("/v1/summary", put(publish_summary))
        .route("/v1/links", get(links))
        .route("/v1/links/preview", post(preview_link))
        .route("/v1/links/accept", post(accept_link))
        .route("/v1/links/{id}", delete(end_link))
        .route("/v1/links/{id}/grants", post(add_grant))
        .route("/v1/links/{id}/name", put(set_client_name))
        .route("/v1/requests/{id}", post(answer_request))
        .route(
            "/v1/grants/{id}",
            patch(set_cycle_level).delete(revoke_grant),
        )
        .route("/v1/audit", get(audit))
        .route("/v1/deliveries", get(deliveries))
        .route("/v1/deliveries/{id}/accept", post(accept_delivery))
        .route("/v1/deliveries/{id}/dismiss", post(dismiss_delivery))
        .route("/v1/deliveries/{id}/withdraw", post(withdraw_delivery))
}

async fn account(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<AccountInfo> {
    json(state.db.account(principal.user).await?)
}

async fn export(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<AccountExport> {
    json(state.db.export(principal.user).await?)
}

async fn schedule_deletion(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<DeletionScheduled> {
    let scheduled = state.db.schedule_deletion(principal.user).await?;
    // The Strava worker ends the account's link (its tokens revoked).
    if let Some(strava) = &state.strava {
        strava.wake.notify_one();
    }
    json(scheduled)
}

async fn cancel_deletion(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> Result<StatusCode, ApiError> {
    state.db.cancel_deletion(principal.user).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn publish_summary(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(summary): Body<PublishSummary>,
) -> Result<StatusCode, ApiError> {
    summary.validate()?;
    state.db.publish_summary(principal.user, &summary).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn links(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<LinkInfo>> {
    json(state.db.client_links(principal.user).await?)
}

/// Hash of an invitation token (32 random bytes, base64url).
pub(super) fn invite_hash(token: &str) -> Result<[u8; 32], ApiError> {
    if token.len() > 64 {
        return Err(ApiError(myos_api::ErrorCode::InvalidToken));
    }
    Ok(Token::hash_of(token))
}

async fn preview_link(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<TokenRequest>,
) -> ApiResult<LinkPreview> {
    let hash = invite_hash(request.token.expose())?;
    json(state.db.preview_link(principal.user, &hash).await?)
}

async fn accept_link(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<AcceptLink>,
) -> ApiResult<LinkInfo> {
    request.validate()?;
    let hash = invite_hash(request.token.expose())?;
    json(
        state
            .db
            .accept_link(principal.user, &hash, &request)
            .await?,
    )
}

async fn end_link(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.db.end_link(principal.user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_grant(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(link): Params<Uuid>,
    Body(request): Body<AddGrant>,
) -> ApiResult<GrantInfo> {
    request.grant.validate()?;
    if request.terms_version == 0 {
        return Err(ApiError(myos_api::ErrorCode::InvalidRequest));
    }
    json(state.db.add_grant(principal.user, link, &request).await?)
}

async fn set_cycle_level(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
    Body(request): Body<SetCycleLevel>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .set_cycle_level(principal.user, id, request.cycle_level)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke_grant(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.db.revoke_grant(principal.user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn audit(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<AuditEntry>> {
    json(state.db.audit(principal.user).await?)
}

async fn deliveries(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<DeliveryInfo>> {
    json(state.db.deliveries(principal.user).await?)
}

async fn answer(
    state: &AppState,
    principal: Principal,
    id: Uuid,
    answer: DeliveryState,
) -> Result<StatusCode, ApiError> {
    state.db.answer_delivery(principal.user, id, answer).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn accept_delivery(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    answer(&state, principal, id, DeliveryState::Accepted).await
}

async fn dismiss_delivery(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    answer(&state, principal, id, DeliveryState::Dismissed).await
}

async fn withdraw_delivery(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    answer(&state, principal, id, DeliveryState::Withdrawn).await
}

async fn set_client_name(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(link): Params<Uuid>,
    Body(request): Body<myos_api::links::SetClientName>,
) -> Result<StatusCode, ApiError> {
    request.validate()?;
    state
        .db
        .set_client_name(principal.user, link, &request.client_name)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/requests/{id}`: the client's answer to a request for more
/// data (sharing is the grant added with it).
#[derive(Debug, serde::Deserialize, serde::Serialize)]
struct Answer {
    accepted: bool,
}

async fn answer_request(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(request): Params<Uuid>,
    Body(answer): Body<Answer>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .answer_request(principal.user, request, answer.accepted)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
