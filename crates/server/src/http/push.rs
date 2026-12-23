//! Remote push: the server's VAPID key and the calling session's push
//! target.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use myos_api::ErrorCode;
use myos_api::push::{PushConfig, RegisterPush};

use super::{ApiError, ApiResult, AppState, Body, json};
use crate::auth::Principal;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/push/config", get(config))
        .route("/v1/push/target", put(register).delete(unregister))
}

/// Whether the server sends push messages, and its VAPID public key.
async fn config(State(state): State<AppState>) -> ApiResult<PushConfig> {
    json(PushConfig {
        available: state.push.is_some(),
        vapid_public_key: state.push.as_ref().map(|push| push.public_key().to_owned()),
    })
}

/// Register the calling session's target (sessions only: development
/// tokens have none).
async fn register(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<RegisterPush>,
) -> Result<StatusCode, ApiError> {
    if state.push.is_none() {
        return Err(ApiError(ErrorCode::ProviderNotConfigured));
    }
    let session = principal.session.ok_or(ApiError(ErrorCode::Forbidden))?;
    request.validate()?;
    state
        .db
        .register_push_target(principal.user, session, &request)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Remove the calling session's target.
async fn unregister(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> Result<StatusCode, ApiError> {
    let session = principal.session.ok_or(ApiError(ErrorCode::Forbidden))?;
    state.db.delete_push_target(principal.user, session).await?;
    Ok(StatusCode::NO_CONTENT)
}
