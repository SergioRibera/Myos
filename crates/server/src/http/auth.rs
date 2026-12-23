//! Sign-in, tokens, sessions and identities.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use myos_api::ErrorCode;
use myos_api::auth::{
    CodeSignIn, EmailStart, EmailStarted, EmailVerify, IdTokenSignIn, IdentityInfo, LinkEmail,
    LinkIdToken, NonceResponse, ReauthCode, ReauthEmail, ReauthIdToken, Reauthenticated,
    RefreshRequest, SessionInfo, SignedIn, TokenPair,
};
use uuid::Uuid;

use super::{
    ApiError, ApiResult, AppState, Body, ClientAddress, Params, json, require_recent_auth,
};
use crate::auth::Principal;
use crate::db::EndReason;

pub(super) fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/v1/auth/nonce", post(nonce))
        .route("/v1/auth/oidc", post(oidc))
        .route("/v1/auth/oidc/code", post(oidc_code))
        .route("/v1/auth/email/start", post(email_start))
        .route("/v1/auth/email/verify", post(email_verify))
        .route("/v1/auth/refresh", post(refresh))
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/auth/sign-out", post(sign_out))
        .route("/v1/auth/sign-out-all", post(sign_out_all))
        .route("/v1/auth/sessions", get(sessions))
        .route("/v1/auth/sessions/{id}", delete(end_session))
        .route("/v1/auth/identities", get(identities))
        .route("/v1/auth/identities/oidc", post(link_oidc))
        .route("/v1/auth/identities/email", post(link_email))
        .route("/v1/auth/identities/{id}", delete(unlink))
        .route("/v1/auth/reauth/oidc", post(reauth_oidc))
        .route("/v1/auth/reauth/code", post(reauth_code))
        .route("/v1/auth/reauth/email", post(reauth_email))
}

async fn nonce(State(state): State<AppState>) -> ApiResult<NonceResponse> {
    json(state.identity.nonce().await?)
}

async fn oidc(
    State(state): State<AppState>,
    Body(request): Body<IdTokenSignIn>,
) -> ApiResult<SignedIn> {
    request.validate()?;
    json(state.identity.sign_in_id_token(&request).await?)
}

async fn oidc_code(
    State(state): State<AppState>,
    Body(request): Body<CodeSignIn>,
) -> ApiResult<SignedIn> {
    request.validate()?;
    json(state.identity.sign_in_code(&request).await?)
}

async fn email_start(
    State(state): State<AppState>,
    ClientAddress(source): ClientAddress,
    Body(request): Body<EmailStart>,
) -> Result<(StatusCode, axum::Json<EmailStarted>), ApiError> {
    if request.email.expose().len() > myos_api::auth::EMAIL_MAX
        || request.locale.as_ref().is_some_and(|tag| tag.len() > 35)
    {
        return Err(ApiError(ErrorCode::InvalidRequest));
    }
    let started = state.identity.email_start(&request, source).await?;
    Ok((StatusCode::ACCEPTED, axum::Json(started)))
}

async fn email_verify(
    State(state): State<AppState>,
    Body(request): Body<EmailVerify>,
) -> ApiResult<SignedIn> {
    request.validate()?;
    json(state.identity.email_verify(&request).await?)
}

async fn refresh(
    State(state): State<AppState>,
    Body(request): Body<RefreshRequest>,
) -> ApiResult<TokenPair> {
    if request.refresh_token.expose().len() > myos_api::auth::TOKEN_MAX {
        return Err(ApiError(ErrorCode::InvalidRequest));
    }
    json(
        state
            .identity
            .refresh(request.refresh_token.expose())
            .await?,
    )
}

async fn sign_out(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> Result<StatusCode, ApiError> {
    let session = principal.session.ok_or(ApiError(ErrorCode::NotFound))?;
    state
        .db
        .end_session(principal.user, session, EndReason::SignedOut)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sign_out_all(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .end_sessions(principal.user, EndReason::Everywhere)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sessions(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<SessionInfo>> {
    json(state.db.sessions(principal.user, principal.session).await?)
}

async fn end_session(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .end_session(principal.user, id, EndReason::Removed)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn identities(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Vec<IdentityInfo>> {
    json(state.db.identities(principal.user).await?)
}

async fn link_oidc(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<LinkIdToken>,
) -> ApiResult<Vec<IdentityInfo>> {
    request.validate()?;
    require_recent_auth(&state, &principal).await?;
    state
        .identity
        .link_id_token(principal.user, &request)
        .await?;
    state.wake_push();
    json(state.db.identities(principal.user).await?)
}

async fn link_email(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<LinkEmail>,
) -> ApiResult<Vec<IdentityInfo>> {
    request.validate()?;
    require_recent_auth(&state, &principal).await?;
    state.identity.link_email(principal.user, &request).await?;
    state.wake_push();
    json(state.db.identities(principal.user).await?)
}

async fn unlink(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> Result<StatusCode, ApiError> {
    require_recent_auth(&state, &principal).await?;
    state.db.unlink_identity(principal.user, id).await?;
    state
        .db
        .security_notice(principal.user, crate::db::SECURITY_IDENTITY_REMOVED)
        .await?;
    state.wake_push();
    Ok(StatusCode::NO_CONTENT)
}

async fn reauth_oidc(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<ReauthIdToken>,
) -> ApiResult<Reauthenticated> {
    request.validate()?;
    let session = principal.session.ok_or(ApiError(ErrorCode::Forbidden))?;
    json(
        state
            .identity
            .reauth_id_token(principal.user, session, &request)
            .await?,
    )
}

async fn reauth_code(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<ReauthCode>,
) -> ApiResult<Reauthenticated> {
    request.validate()?;
    let session = principal.session.ok_or(ApiError(ErrorCode::Forbidden))?;
    json(
        state
            .identity
            .reauth_code(principal.user, session, &request)
            .await?,
    )
}

async fn reauth_email(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<ReauthEmail>,
) -> ApiResult<Reauthenticated> {
    request.validate()?;
    let session = principal.session.ok_or(ApiError(ErrorCode::Forbidden))?;
    json(
        state
            .identity
            .reauth_email(principal.user, session, &request)
            .await?,
    )
}
