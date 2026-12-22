//! HTTP surface: `POST /v1/push`, `GET /v1/pull`,
//! `POST /v1/erase?category=<code>`, `DELETE /v1/account`, `GET /health`.
//!
//! Bodies are TLV messages ([`myos_sync_wire::message`]), authenticated with
//! `Authorization: Bearer <token>`. The token is checked before anything
//! else, the body included; each user has a few requests in flight at most,
//! and a body must arrive within [`BODY_TIMEOUT`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Extension, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use myos_sync_wire::category::Category;
use myos_sync_wire::message::MESSAGE_LIMIT;
use myos_sync_wire::protocol::{PushBatch, PushResponse};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};
use uuid::Uuid;

use crate::auth::Authenticator;
use crate::db::{Db, MAX_OPS, now_ms};

/// Shared state of the handlers.
#[derive(Clone)]
pub struct AppState {
    /// Sync store.
    pub db: Db,
    /// Token → user.
    pub auth: Arc<dyn Authenticator>,
    /// Oldest client protocol still allowed to write.
    pub min_proto: u32,
    /// Requests in flight per user.
    users: Arc<UserSlots>,
}

impl AppState {
    /// State over `db`, authenticating with `auth`.
    #[must_use]
    pub fn new(db: Db, auth: Arc<dyn Authenticator>, min_proto: u32) -> Self {
        Self {
            db,
            auth,
            min_proto,
            users: Arc::default(),
        }
    }
}

/// Requests one user may have in flight; more get `429`.
const PER_USER: usize = 4;

/// Longest wait for a request body to arrive.
pub const BODY_TIMEOUT: Duration = Duration::from_secs(10);

/// Request slots per user (entries go when a user has none in flight).
#[derive(Debug, Default)]
struct UserSlots(Mutex<HashMap<Uuid, Arc<Semaphore>>>);

/// A request slot of one user, held until the response is built.
#[derive(Debug)]
struct Slot {
    slots: Arc<UserSlots>,
    user: Uuid,
    semaphore: Arc<Semaphore>,
    permit: Option<OwnedSemaphorePermit>,
}

impl UserSlots {
    fn take(self: &Arc<Self>, user: Uuid) -> Option<Slot> {
        let semaphore = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(user)
            .or_insert_with(|| Arc::new(Semaphore::new(PER_USER)))
            .clone();
        let permit = Arc::clone(&semaphore).try_acquire_owned().ok()?;
        Some(Slot {
            slots: Arc::clone(self),
            user,
            semaphore,
            permit: Some(permit),
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        drop(self.permit.take());
        let mut slots = self.slots.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Only the map and this slot still hold it: nothing in flight.
        if Arc::strong_count(&self.semaphore) == 2 && self.semaphore.available_permits() == PER_USER
        {
            slots.remove(&self.user);
        }
    }
}

/// The authenticated caller of a request.
#[derive(Debug, Clone, Copy)]
struct Caller(Uuid);

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("min_proto", &self.min_proto)
            .finish_non_exhaustive()
    }
}

/// Requests handled at once.
const MAX_CONCURRENT: usize = 64;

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
                .map_or(Some(1), |value| value.parse().ok())?,
            after: query
                .get("after")
                .map_or(Some(0), |value| value.parse().ok())?,
            limit: query
                .get("limit")
                .map_or(Some(500), |value| value.parse().ok())?,
        })
    }
}

/// The router with every route.
///
/// Layers run outside in: the overall timeout, then authentication and the
/// per-user slot (no body read yet), then the shared concurrency limit,
/// then the body timeout and size limit.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/v1/push", post(push))
        .route("/v1/pull", get(pull))
        .route("/v1/erase", post(erase))
        .route("/v1/account", delete(erase_account))
        .layer(DefaultBodyLimit::max(MESSAGE_LIMIT))
        .layer(RequestBodyTimeoutLayer::new(BODY_TIMEOUT))
        // Requests past this wait in line instead of piling up memory (a
        // push decodes up to the message limit several times). One limit
        // shared by every route.
        .layer(GlobalConcurrencyLimitLayer::new(MAX_CONCURRENT))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate));
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .merge(api)
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .with_state(state)
}

fn user(state: &AppState, headers: &HeaderMap) -> Option<Uuid> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|token| state.auth.authenticate(token))
}

/// Refuse unauthenticated requests before their body is read, and hold one
/// of the caller's slots while the request runs.
async fn authenticate(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let Some(caller) = user(&state, request.headers()) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(slot) = state.users.take(caller) else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    request.extensions_mut().insert(Caller(caller));
    let response = next.run(request).await;
    drop(slot);
    response
}

fn binary(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response()
}

fn internal(error: &dyn std::error::Error) -> StatusCode {
    let mut chain = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        chain.push_str(": ");
        chain.push_str(&cause.to_string());
        source = cause.source();
    }
    tracing::error!(error = %chain, "request failed");
    StatusCode::INTERNAL_SERVER_ERROR
}

async fn push(
    State(state): State<AppState>,
    Extension(Caller(user)): Extension<Caller>,
    body: Bytes,
) -> Response {
    let Ok(batch) = PushBatch::decode(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if batch.ops.len() > MAX_OPS {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    // Clients older than the minimum protocol may not write; the response
    // tells them so and they turn read-only.
    let outcomes = if batch.proto < state.min_proto {
        Vec::new()
    } else {
        match state.db.push(user, &batch).await {
            Ok(outcomes) => outcomes,
            Err(error) => return internal(&error).into_response(),
        }
    };
    let response = PushResponse {
        outcomes,
        server_time_ms: now_ms(),
        min_proto: state.min_proto,
    };
    match response.encode() {
        Ok(bytes) => binary(bytes),
        Err(error) => internal(&error).into_response(),
    }
}

async fn pull(
    State(state): State<AppState>,
    Extension(Caller(user)): Extension<Caller>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(query) = PullQuery::parse(&query) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if query.stream != myos_sync_wire::protocol::STREAM_OWN {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state
        .db
        .pull(user, query.after, query.limit, state.min_proto)
        .await
    {
        Ok(page) => match page.encode() {
            Ok(bytes) => binary(bytes),
            Err(error) => internal(&error).into_response(),
        },
        Err(error) => internal(&error).into_response(),
    }
}

/// Erase every row of one data category (`?category=<code>`) on the
/// server: each becomes a tombstone without data that devices pull.
async fn erase(
    State(state): State<AppState>,
    Extension(Caller(user)): Extension<Caller>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(category) = query
        .get("category")
        .and_then(|code| code.parse::<u16>().ok())
        .and_then(Category::from_code)
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match state.db.erase_category(user, category).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => internal(&error).into_response(),
    }
}

/// Delete everything the server holds for the caller.
async fn erase_account(
    State(state): State<AppState>,
    Extension(Caller(user)): Extension<Caller>,
) -> Response {
    match state.db.erase_account(user).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => internal(&error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use uuid::Uuid;

    use super::{PER_USER, UserSlots};

    #[test]
    fn each_user_has_a_few_slots_and_frees_them() {
        let slots = Arc::new(UserSlots::default());
        let alice = Uuid::now_v7();
        let held: Vec<_> = (0..PER_USER).filter_map(|_| slots.take(alice)).collect();
        assert_eq!(held.len(), PER_USER);
        assert!(slots.take(alice).is_none(), "one more is refused");
        assert!(
            slots.take(Uuid::now_v7()).is_some(),
            "others are not affected"
        );
        drop(held);
        assert!(slots.take(alice).is_some());
        let empty = slots
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty();
        assert!(empty, "users with nothing in flight leave the map");
    }
}
