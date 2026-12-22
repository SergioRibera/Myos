//! Routine share links: anonymous preview, redemption, owner limits.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use myos_api::shares::{RedeemedShare, ShareLimit, SharePreview, ShareToken, ShareUses};
use myos_api::{Bytes, ErrorCode};
use myos_sync_wire::share::content_size;
use uuid::Uuid;

use super::{ApiError, ApiResult, AppState, Body, Params, json};
use crate::auth::Principal;
use crate::secret::{decode_fixed, sha256};

pub(super) fn public_routes() -> Router<AppState> {
    Router::new().route("/v1/shares/preview", post(preview))
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/shares/redeem", post(redeem))
        .route("/v1/shares/{id}/limit", put(set_limit))
        .route("/v1/shares/{id}/uses", get(uses))
}

/// SHA-256 of a share token: the 16 bytes of the link, unpadded base64url
/// (what the device stores in `routine_share.token_hash`).
fn token_hash(token: &ShareToken) -> Result<[u8; 32], ApiError> {
    decode_fixed::<16>(token.token.expose())
        .map(|bytes| sha256(&bytes))
        .ok_or(ApiError(ErrorCode::ShareUnavailable))
}

async fn preview(
    State(state): State<AppState>,
    Body(token): Body<ShareToken>,
) -> ApiResult<SharePreview> {
    let share = state.db.preview_share(&token_hash(&token)?).await?;
    let size = content_size(&share.content).map_err(|_| ApiError(ErrorCode::ShareUnavailable))?;
    json(SharePreview {
        routine_name: share.name,
        mode: share.mode.into(),
        includes_loads: share.include_loads,
        days: size.days,
        exercises: size.exercises,
    })
}

async fn redeem(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(token): Body<ShareToken>,
) -> ApiResult<RedeemedShare> {
    let share = state
        .db
        .redeem_share(principal.user, &token_hash(&token)?)
        .await?;
    json(RedeemedShare {
        share_id: share.share_id,
        routine_name: share.name,
        mode: share.mode.into(),
        includes_loads: share.include_loads,
        version_id: share.version_id,
        content: Bytes(share.content),
    })
}

async fn set_limit(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
    Body(limit): Body<ShareLimit>,
) -> Result<StatusCode, ApiError> {
    limit.validate()?;
    state.db.set_share_limit(principal.user, id, limit).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn uses(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Params(id): Params<Uuid>,
) -> ApiResult<ShareUses> {
    json(state.db.share_uses(principal.user, id).await?)
}
