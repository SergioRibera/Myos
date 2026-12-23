//! `POST /v1/push`, `GET /v1/pull`, `POST /v1/erase` (binary TLV bodies).
//!
//! Push and pull answers carry the data epoch in [`myos_api::EPOCH_HEADER`]; a pull
//! whose cursor is above the account's revision also carries
//! [`myos_api::CURSOR_AHEAD_HEADER`] with that revision. Either one changing means
//! the server lost writes the device had seen (a restore from backup): the
//! device sends its rows again and pulls from the start.

use std::collections::HashMap;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Extension, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use myos_sync_wire::category::Category;
use myos_sync_wire::message::MESSAGE_LIMIT;
use myos_sync_wire::protocol::{PushBatch, PushResponse, STREAM_OWN};

use super::{ApiError, AppState};
use crate::auth::Principal;
use crate::db::{MAX_OPS, now_ms};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/push", post(push))
        .route("/v1/pull", get(pull))
        .route("/v1/erase", post(erase))
        .layer(DefaultBodyLimit::max(MESSAGE_LIMIT))
}

/// Query of `GET /v1/pull`.
#[derive(Debug)]
struct PullQuery {
    stream: u16,
    after: i64,
    limit: u32,
}

impl PullQuery {
    fn parse(query: &HashMap<String, String>) -> Option<Self> {
        Some(Self {
            stream: query
                .get("stream")
                .map_or(Some(STREAM_OWN), |value| value.parse().ok())?,
            after: query
                .get("after")
                .map_or(Some(0), |value| value.parse().ok())?,
            limit: query
                .get("limit")
                .map_or(Some(500), |value| value.parse().ok())?,
        })
    }
}

/// `response` with the epoch, and the revision when `after` is above it.
fn marked(mut response: Response, epoch: uuid::Uuid, rev: i64, after: Option<i64>) -> Response {
    let headers = response.headers_mut();
    if let Ok(value) = axum::http::HeaderValue::from_str(&epoch.to_string()) {
        headers.insert(myos_api::EPOCH_HEADER, value);
    }
    if after.is_some_and(|after| after > rev)
        && let Ok(value) = axum::http::HeaderValue::from_str(&rev.to_string())
    {
        headers.insert(myos_api::CURSOR_AHEAD_HEADER, value);
    }
    response
}

pub(super) fn binary(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response()
}

fn bad_request() -> Response {
    ApiError(myos_api::ErrorCode::InvalidRequest).into_response()
}

async fn push(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    body: Bytes,
) -> Response {
    let Ok(batch) = PushBatch::decode(&body) else {
        return bad_request();
    };
    if batch.ops.len() > MAX_OPS {
        return ApiError(myos_api::ErrorCode::TooLarge).into_response();
    }
    // Clients older than the minimum protocol may not write; the response
    // tells them so and they turn read-only.
    let outcomes = if batch.proto < state.config.min_proto {
        Vec::new()
    } else {
        match state.db.push(principal.user, &batch).await {
            Ok(outcomes) => outcomes,
            Err(error) => return ApiError::from(error).into_response(),
        }
    };
    let response = PushResponse {
        outcomes,
        server_time_ms: now_ms(),
        min_proto: state.config.min_proto,
    };
    let (epoch, rev) = match state.db.sync_marks(principal.user).await {
        Ok(marks) => marks,
        Err(error) => return ApiError::from(error).into_response(),
    };
    let answer = response.encode().map_or_else(
        |_| ApiError(myos_api::ErrorCode::Internal).into_response(),
        binary,
    );
    marked(answer, epoch, rev, None)
}

async fn pull(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(query) = PullQuery::parse(&query) else {
        return bad_request();
    };
    if query.stream != STREAM_OWN {
        return ApiError(myos_api::ErrorCode::NotFound).into_response();
    }
    let (epoch, rev) = match state.db.sync_marks(principal.user).await {
        Ok(marks) => marks,
        Err(error) => return ApiError::from(error).into_response(),
    };
    match state
        .db
        .pull(
            principal.user,
            query.after,
            query.limit,
            state.config.min_proto,
        )
        .await
    {
        Ok(page) => marked(
            page.encode().map_or_else(
                |_| ApiError(myos_api::ErrorCode::Internal).into_response(),
                binary,
            ),
            epoch,
            rev,
            Some(query.after),
        ),
        Err(error) => ApiError::from(error).into_response(),
    }
}

/// Erase every row of one data category (`?category=<code>`) on the
/// server: each becomes a tombstone without data that devices pull.
async fn erase(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(category) = query
        .get("category")
        .and_then(|code| code.parse::<u16>().ok())
        .and_then(Category::from_code)
    else {
        return bad_request();
    };
    match state.db.erase_category(principal.user, category).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => ApiError::from(error).into_response(),
    }
}
