//! HTTP surface. `docs/api.md` lists every route.
//!
//! Sync bodies are TLV messages ([`myos_sync_wire::message`]); everything
//! else is JSON ([`myos_api`]), errors as [`myos_api::ErrorBody`]. The
//! bearer token is checked before any body is read; requests are limited
//! per client address and per account, each account has a few requests in
//! flight at most, anonymous requests past a bound are refused rather than
//! queued, a body must arrive within [`BODY_TIMEOUT`] ([`SYNC_BODY_TIMEOUT`]
//! for sync bodies) and a request finishes within [`REQUEST_TIMEOUT`]
//! ([`SYNC_REQUEST_TIMEOUT`]). Logs carry the request id, method, route template,
//! status and latency, never tokens, bodies or query strings.

mod account;
mod auth;
mod pro;
mod push;
mod shares;
mod site;
mod strava;
mod sync;

pub use site::{APP_PATHS, SiteAssociation, SiteError};

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{
    ConnectInfo, DefaultBodyLimit, FromRequest, FromRequestParts, MatchedPath, Request, State,
};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use myos_api::{ErrorBody, ErrorCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};
use tower_http::trace::{DefaultOnFailure, DefaultOnResponse, TraceLayer};
use tracing::Level;
use uuid::Uuid;

use crate::auth::{Authenticated, Authenticator};
use crate::db::{AccountState, Db, DbError, OrgDefaults};
use crate::identity::Identity;
use crate::limit::{ClientKey, Limits, Rates, TrustedProxies};

/// Settings of the HTTP surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpConfig {
    /// Oldest client protocol still allowed to write.
    pub min_proto: u32,
    /// Seats and clients of new organizations.
    pub org_defaults: OrgDefaults,
    /// Proxies whose `X-Forwarded-For` is believed.
    pub trusted_proxies: TrustedProxies,
    /// Request rates.
    pub rates: Rates,
    /// The `.well-known` files of the public host.
    pub site: SiteAssociation,
    /// The public base `https://<host>`: mailed client invitations link to
    /// `<base>/i/<token>`. Without it invitations are not mailed.
    pub public_url: Option<String>,
    /// Anonymous requests (sign-in, share previews) handled at once; more
    /// are refused with `429` rather than queued.
    pub anonymous_slots: usize,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            min_proto: 1,
            org_defaults: OrgDefaults::default(),
            trusted_proxies: TrustedProxies::default(),
            rates: Rates::default(),
            site: SiteAssociation::default(),
            public_url: None,
            anonymous_slots: MAX_CONCURRENT,
        }
    }
}

/// Shared state of the handlers.
#[derive(Clone)]
pub struct AppState {
    /// Store.
    pub db: Db,
    /// Token → caller.
    pub auth: Arc<dyn Authenticator>,
    /// Sign-in.
    pub identity: Arc<Identity>,
    /// Settings.
    pub config: Arc<HttpConfig>,
    /// Strava, when configured.
    pub strava: Option<Arc<crate::strava::Strava>>,
    /// Remote push, when configured.
    pub push: Option<Arc<crate::push::Pusher>>,
    users: Arc<UserSlots>,
    limits: Arc<Limits>,
    draining: Arc<AtomicBool>,
    /// Anonymous requests in flight; past [`HttpConfig::anonymous_slots`]
    /// they are refused at once instead of queueing behind each other.
    public_slots: Arc<Semaphore>,
}

impl AppState {
    /// State over `db`.
    #[must_use]
    pub fn new(
        db: Db,
        auth: Arc<dyn Authenticator>,
        identity: Arc<Identity>,
        config: HttpConfig,
    ) -> Self {
        Self {
            db,
            auth,
            identity,
            limits: Arc::new(Limits::from(config.rates)),
            public_slots: Arc::new(Semaphore::new(config.anonymous_slots)),
            config: Arc::new(config),
            strava: None,
            push: None,
            users: Arc::default(),
            draining: Arc::default(),
        }
    }

    /// The server is shutting down: `/ready` answers `503` from now on so
    /// load balancers stop sending requests while in-flight ones finish.
    pub fn start_draining(&self) {
        self.draining.store(true, Ordering::Relaxed);
    }

    /// The same state with remote push.
    #[must_use]
    pub fn with_push(mut self, push: Arc<crate::push::Pusher>) -> Self {
        self.push = Some(push);
        self
    }

    /// Something was queued for push: let the worker look now.
    pub(crate) fn wake_push(&self) {
        if let Some(push) = &self.push {
            push.wake.notify_one();
        }
    }

    /// The same state with Strava.
    #[must_use]
    pub fn with_strava(mut self, strava: Arc<crate::strava::Strava>) -> Self {
        self.strava = Some(strava);
        self
    }
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Requests one account may have in flight; more get `429`.
const PER_USER: usize = 4;

/// Longest wait for a JSON request body to arrive.
pub const BODY_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait for a sync body (up to the message limit, several MiB) to
/// arrive: about 1 Mbit/s on a slow mobile link.
pub const SYNC_BODY_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest time a JSON request may take, body included.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest time a sync request may take, body included.
pub const SYNC_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// Requests handled at once.
const MAX_CONCURRENT: usize = 64;

/// Request slots per account (entries go when an account has none in
/// flight).
#[derive(Debug, Default)]
struct UserSlots(Mutex<HashMap<Uuid, Arc<Semaphore>>>);

/// A request slot of one account, held until the response is built.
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

/// An API error: status and [`ErrorBody`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiError(pub ErrorCode);

/// HTTP status of an error code.
#[must_use]
pub const fn status_of(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::Unauthorized
        | ErrorCode::InvalidToken
        | ErrorCode::InvalidCode
        | ErrorCode::InvalidNonce => StatusCode::UNAUTHORIZED,
        ErrorCode::AccountDeleted => StatusCode::GONE,
        ErrorCode::Forbidden | ErrorCode::NoGrant | ErrorCode::ReauthRequired => {
            StatusCode::FORBIDDEN
        }
        ErrorCode::NotFound | ErrorCode::ShareUnavailable => StatusCode::NOT_FOUND,
        ErrorCode::Conflict
        | ErrorCode::IdentityInUse
        | ErrorCode::LastIdentity
        | ErrorCode::SeatLimit
        | ErrorCode::ClientLimit
        | ErrorCode::LinkInactive
        | ErrorCode::ShareExhausted => StatusCode::CONFLICT,
        ErrorCode::InvalidRequest => StatusCode::BAD_REQUEST,
        ErrorCode::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::RateLimited => StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::ProviderUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        ErrorCode::ProviderNotConfigured => StatusCode::NOT_IMPLEMENTED,
        ErrorCode::DeletionPending => StatusCode::LOCKED,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (status_of(self.0), axum::Json(ErrorBody { error: self.0 })).into_response()
    }
}

impl From<ErrorCode> for ApiError {
    fn from(code: ErrorCode) -> Self {
        Self(code)
    }
}

impl From<DbError> for ApiError {
    fn from(error: DbError) -> Self {
        match error {
            DbError::Refused(code) => Self(code),
            other => {
                internal(&other);
                Self(ErrorCode::Internal)
            }
        }
    }
}

/// Log a server failure without values: database errors are reported by
/// SQLSTATE only, since their messages may quote row values.
fn internal(error: &DbError) {
    match error {
        DbError::Postgres(postgres) => {
            let state = postgres.code().map_or("none", |state| state.code());
            tracing::error!(sqlstate = state, "database failure");
        }
        other => tracing::error!(error = %other, "request failed"),
    }
}

/// Result of a JSON handler.
pub type ApiResult<T> = Result<axum::Json<T>, ApiError>;

/// `Ok(Json(value))`.
#[expect(clippy::unnecessary_wraps, reason = "handlers return ApiResult")]
const fn json<T: Serialize>(value: T) -> ApiResult<T> {
    Ok(axum::Json(value))
}

/// A JSON body; malformed bodies answer [`ErrorCode::InvalidRequest`].
#[derive(Debug)]
pub struct Body<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(request, state).await {
            Ok(axum::Json(value)) => Ok(Self(value)),
            Err(JsonRejection::BytesRejection(_)) => Err(ApiError(ErrorCode::TooLarge)),
            Err(_) => Err(ApiError(ErrorCode::InvalidRequest)),
        }
    }
}

/// Path parameters; malformed ones answer [`ErrorCode::InvalidRequest`].
#[derive(Debug)]
pub struct Params<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(value)| Self(value))
            .map_err(|_: PathRejection| ApiError(ErrorCode::InvalidRequest))
    }
}

/// Query parameters; malformed ones answer [`ErrorCode::InvalidRequest`].
#[derive(Debug)]
pub struct QueryOf<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for QueryOf<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Query(value)| Self(value))
            .map_err(|_: QueryRejection| ApiError(ErrorCode::InvalidRequest))
    }
}

/// The caller's bucket key (see [`TrustedProxies::client_address`]).
fn client_key(
    state: &AppState,
    headers: &HeaderMap,
    extensions: &axum::http::Extensions,
) -> ClientKey {
    let peer = extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |info| info.0.ip());
    // Every header line: proxies may add their own instead of appending.
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok());
    ClientKey::from(state.config.trusted_proxies.client_address(peer, forwarded))
}

fn address(state: &AppState, request: &Request) -> ClientKey {
    client_key(state, request.headers(), request.extensions())
}

/// The caller's address block, for handlers that key something by it.
#[derive(Debug, Clone, Copy)]
pub struct ClientAddress(pub ClientKey);

impl FromRequestParts<AppState> for ClientAddress {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Ok(Self(client_key(
            state,
            &parts.headers,
            &parts.extensions,
        ))))
    }
}

/// Refuse with [`ErrorCode::ReauthRequired`] unless the caller's session
/// proved its owner recently (sign-in or `POST /v1/auth/reauth/*`).
/// Development tokens carry no session and pass.
pub(crate) async fn require_recent_auth(
    state: &AppState,
    principal: &crate::auth::Principal,
) -> Result<(), ApiError> {
    let Some(session) = principal.session else {
        return Ok(());
    };
    if state.db.verified_recently(principal.user, session).await? {
        Ok(())
    } else {
        Err(ApiError(ErrorCode::ReauthRequired))
    }
}

/// Every request: one bucket per client address.
async fn limit_address(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if !state.limits.address.allow(address(&state, &request)) {
        return ApiError(ErrorCode::RateLimited).into_response();
    }
    next.run(request).await
}

/// Sign-in and anonymous routes: a stricter bucket per client address.
async fn limit_sensitive(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if !state.limits.sensitive.allow(address(&state, &request)) {
        return ApiError(ErrorCode::RateLimited).into_response();
    }
    next.run(request).await
}

/// Anonymous routes: a free slot or `429` at once (no queue an attacker
/// could fill to delay everyone's sign-in). The body (small JSON) is read
/// first, within [`BODY_TIMEOUT`]: a client sending it slowly holds its own
/// connection, never one of the slots everyone's sign-in shares.
async fn shed_public(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let (parts, body) = request.into_parts();
    let read = axum::body::to_bytes(body, myos_api::common::BODY_LIMIT);
    let bytes = match tokio::time::timeout(BODY_TIMEOUT, read).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => return ApiError(ErrorCode::TooLarge).into_response(),
        Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
    };
    let Ok(slot) = Arc::clone(&state.public_slots).try_acquire_owned() else {
        return ApiError(ErrorCode::RateLimited).into_response();
    };
    let request = Request::from_parts(parts, axum::body::Body::from(bytes));
    let response = next.run(request).await;
    drop(slot);
    response
}

fn timeout(limit: Duration) -> TimeoutLayer {
    TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, limit)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty() && token.len() <= myos_api::auth::TOKEN_MAX)
}

/// Writes still allowed while a deletion is pending: cancelling it,
/// signing out, and the push target (deletion reminders reach it).
fn allowed_while_frozen(method: &Method, path: &str) -> bool {
    *method == Method::GET
        || path == "/v1/account/deletion"
        || path == "/v1/push/target"
        || path.starts_with("/v1/auth/sign-out")
        || (*method == Method::DELETE && path.starts_with("/v1/auth/sessions/"))
}

/// Refuse requests without a valid token before their body is read, limit
/// them per account, hold one of the account's slots while the request
/// runs, and freeze writes of an account whose deletion is pending.
async fn authenticate(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let Some(token) = bearer(request.headers()) else {
        return ApiError(ErrorCode::Unauthorized).into_response();
    };
    let principal = match state.auth.authenticate(token).await {
        Ok(Authenticated::User(principal)) => principal,
        Ok(Authenticated::Deleted) => return ApiError(ErrorCode::AccountDeleted).into_response(),
        Ok(Authenticated::Invalid) => return ApiError(ErrorCode::Unauthorized).into_response(),
        Err(error) => return ApiError::from(error).into_response(),
    };
    if !state.limits.account.allow(principal.user) {
        return ApiError(ErrorCode::RateLimited).into_response();
    }
    let Some(slot) = state.users.take(principal.user) else {
        return ApiError(ErrorCode::RateLimited).into_response();
    };
    let path = request.extensions().get::<MatchedPath>().map_or_else(
        || request.uri().path().to_owned(),
        |path| path.as_str().to_owned(),
    );
    if !allowed_while_frozen(request.method(), &path) {
        match state.db.account_state(principal.user).await {
            Ok(AccountState::PendingDeletion) => {
                return ApiError(ErrorCode::DeletionPending).into_response();
            }
            Ok(AccountState::Deleted) => {
                return ApiError(ErrorCode::AccountDeleted).into_response();
            }
            Ok(AccountState::Active) => {}
            Err(error) => return ApiError::from(error).into_response(),
        }
    }
    request.extensions_mut().insert(principal);
    let response = next.run(request).await;
    drop(slot);
    response
}

/// Readiness: not shutting down, and the database answers (bounded by the
/// pool's timeouts).
async fn ready(State(state): State<AppState>) -> StatusCode {
    if state.draining.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE;
    }
    match state.db.ping().await {
        Ok(()) => StatusCode::OK,
        Err(error) => {
            internal(&error);
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

/// The router with every route.
///
/// Layers run outside in: request id, trace, the per address limit; then,
/// for authenticated routes, authentication with the per-account limit and
/// slot (no body read yet), the shared concurrency limit, the request and
/// body timeouts and the size limit; for anonymous routes the stricter
/// address limit, a slot or `429`, the timeouts and the size limit.
pub fn router(state: AppState) -> Router {
    let sync = sync::routes()
        .layer(RequestBodyTimeoutLayer::new(SYNC_BODY_TIMEOUT))
        .layer(timeout(SYNC_REQUEST_TIMEOUT));
    let json_routes = Router::new()
        .merge(auth::routes())
        .merge(account::routes())
        .merge(pro::routes())
        .merge(shares::routes())
        .merge(strava::routes())
        .merge(push::routes())
        .layer(DefaultBodyLimit::max(myos_api::common::BODY_LIMIT))
        .layer(RequestBodyTimeoutLayer::new(BODY_TIMEOUT))
        .layer(timeout(REQUEST_TIMEOUT));
    let authenticated = Router::new()
        .merge(sync)
        .merge(json_routes)
        .layer(GlobalConcurrencyLimitLayer::new(MAX_CONCURRENT))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate));
    let public = Router::new()
        .merge(auth::public_routes())
        .merge(shares::public_routes())
        .layer(DefaultBodyLimit::max(myos_api::common::BODY_LIMIT))
        .layer(RequestBodyTimeoutLayer::new(BODY_TIMEOUT))
        .layer(timeout(REQUEST_TIMEOUT))
        .layer(middleware::from_fn_with_state(state.clone(), shed_public))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            limit_sensitive,
        ));
    // Strava's webhook: no token, the per-address limit only (one sender
    // with many events).
    let webhook = strava::public_routes()
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(RequestBodyTimeoutLayer::new(BODY_TIMEOUT))
        .layer(timeout(REQUEST_TIMEOUT));
    let plain = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ready", get(ready))
        .merge(site::routes())
        .layer(timeout(REQUEST_TIMEOUT));
    Router::new()
        .merge(plain)
        .merge(webhook)
        .merge(public)
        .merge(authenticated)
        .layer(middleware::from_fn_with_state(state.clone(), limit_address))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request| {
                    let route = request
                        .extensions()
                        .get::<MatchedPath>()
                        .map_or("unmatched", MatchedPath::as_str);
                    let id = request
                        .headers()
                        .get("x-request-id")
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or("");
                    tracing::info_span!("request", method = %request.method(), route, id)
                })
                // One line per request (status and latency) at the default level.
                .on_response(DefaultOnResponse::new().level(Level::INFO))
                .on_failure(DefaultOnFailure::new().level(Level::WARN)),
        )
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        // Ids are always the server's: a client-chosen one never reaches
        // the logs.
        .layer(middleware::map_request(|mut request: Request| async move {
            request.headers_mut().remove("x-request-id");
            request
        }))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::http::Method;
    use uuid::Uuid;

    use super::{PER_USER, UserSlots, allowed_while_frozen, status_of};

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

    #[test]
    fn frozen_accounts_still_cancel_and_sign_out() {
        assert!(allowed_while_frozen(
            &Method::DELETE,
            "/v1/account/deletion"
        ));
        assert!(allowed_while_frozen(&Method::POST, "/v1/auth/sign-out"));
        assert!(allowed_while_frozen(&Method::GET, "/v1/account/export"));
        assert!(!allowed_while_frozen(&Method::POST, "/v1/push"));
        assert!(allowed_while_frozen(&Method::PUT, "/v1/push/target"));
        assert_eq!(
            status_of(myos_api::ErrorCode::AccountDeleted),
            axum::http::StatusCode::GONE
        );
    }
}
