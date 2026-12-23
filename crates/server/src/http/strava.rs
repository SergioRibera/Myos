//! Strava: the account's link and its activities (bearer), the webhook
//! Strava calls (anonymous, under a secret path segment: the handshake
//! checks the verify token, events must name the subscription and only
//! make the server read from Strava with its own tokens), and the
//! page a browser lands on when the app does not open the return link.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use myos_api::ErrorCode;
use myos_api::strava::{PAGE_MAX, StravaActivities, StravaAvailability, StravaLink, StravaStatus};
use serde::Deserialize;

use super::{ApiError, ApiResult, AppState, Body, Params, QueryOf, json};
use crate::auth::Principal;
use crate::db::EventKind;
use crate::secret::constant_eq;
use crate::strava::{Strava, StravaError};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/integrations/strava",
            get(status).post(link).delete(unlink),
        )
        .route("/v1/integrations/strava/activities", get(activities))
}

pub(super) fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/strava/webhook/{secret}", get(handshake).post(event))
        .route("/strava/callback", get(landing))
        .route("/v1/integrations/strava/available", get(available))
}

/// Whether Strava can be linked here (no account needed: the app hides
/// Strava everywhere, onboarding included, when it cannot).
async fn available(State(state): State<AppState>) -> ApiResult<StravaAvailability> {
    json(StravaAvailability {
        available: state.strava.is_some(),
    })
}

fn configured(state: &AppState) -> Result<&Strava, ApiError> {
    state
        .strava
        .as_deref()
        .ok_or(ApiError(ErrorCode::ProviderNotConfigured))
}

impl From<StravaError> for ApiError {
    fn from(error: StravaError) -> Self {
        match error {
            StravaError::Refused => Self(ErrorCode::InvalidToken),
            StravaError::Db(error) => Self::from(error),
            StravaError::Limited(_)
            | StravaError::Unavailable
            | StravaError::NotFound
            | StravaError::LeaseLost => Self(ErrorCode::ProviderUnavailable),
            StravaError::Seal => Self(ErrorCode::Internal),
        }
    }
}

async fn status(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<StravaStatus> {
    let Some(strava) = state.strava.as_deref() else {
        return json(StravaStatus {
            available: false,
            client_id: None,
            connection: None,
        });
    };
    json(StravaStatus {
        available: true,
        client_id: Some(strava.config.client_id.clone()),
        connection: state.db.strava_status(principal.user).await?,
    })
}

async fn link(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Body(request): Body<StravaLink>,
) -> ApiResult<StravaStatus> {
    request.validate().map_err(ApiError)?;
    let strava = configured(&state)?;
    strava
        .link(
            &state.db,
            principal.user,
            request.code.expose(),
            &request.scope,
        )
        .await?;
    json(StravaStatus {
        available: true,
        client_id: Some(strava.config.client_id.clone()),
        connection: state.db.strava_status(principal.user).await?,
    })
}

async fn unlink(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> Result<StatusCode, ApiError> {
    let strava = configured(&state)?;
    strava.unlink(&state.db, principal.user).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct Page {
    after: Option<i64>,
    limit: Option<u32>,
}

async fn activities(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    QueryOf(page): QueryOf<Page>,
) -> ApiResult<StravaActivities> {
    let after = page.after.unwrap_or(0).max(0);
    let limit = page.limit.unwrap_or(PAGE_MAX).clamp(1, PAGE_MAX);
    let activities = state
        .db
        .strava_activities(principal.user, after, limit)
        .await?;
    let next = activities.last().map_or(after, |activity| activity.rev);
    json(StravaActivities { activities, next })
}

#[derive(Debug, Deserialize)]
struct Handshake {
    #[serde(rename = "hub.mode")]
    mode: Option<String>,
    #[serde(rename = "hub.challenge")]
    challenge: Option<String>,
    #[serde(rename = "hub.verify_token")]
    verify_token: Option<String>,
}

/// The subscription handshake: echo `hub.challenge` when the verify token
/// is ours.
async fn handshake(State(state): State<AppState>, QueryOf(query): QueryOf<Handshake>) -> Response {
    let (Some(strava), Some("subscribe"), Some(challenge), Some(token)) = (
        state.strava.as_deref(),
        query.mode.as_deref(),
        query.challenge,
        query.verify_token,
    ) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if challenge.len() > 256
        || !constant_eq(token.as_bytes(), strava.config.verify_token.as_bytes())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    axum::Json(serde_json::json!({ "hub.challenge": challenge })).into_response()
}

/// Strava, when `secret` is the webhook's path secret.
fn webhook<'a>(state: &'a AppState, secret: &str) -> Option<&'a Strava> {
    state
        .strava
        .as_deref()
        .filter(|strava| constant_eq(secret.as_bytes(), strava.config.webhook_secret.as_bytes()))
}

#[derive(Debug, Deserialize)]
struct Event {
    object_type: String,
    object_id: i64,
    aspect_type: String,
    owner_id: i64,
    #[serde(rename = "event_time")]
    time: i64,
    #[serde(default)]
    updates: serde_json::Map<String, serde_json::Value>,
    subscription_id: Option<i64>,
}

impl Event {
    fn kind(&self) -> Option<EventKind> {
        match (self.object_type.as_str(), self.aspect_type.as_str()) {
            ("activity", "create") => Some(EventKind::Created),
            ("activity", "update") => Some(EventKind::Updated),
            ("activity", "delete") => Some(EventKind::Deleted),
            ("athlete", "update")
                if self
                    .updates
                    .get("authorized")
                    .is_some_and(|value| value == "false" || value == false) =>
            {
                Some(EventKind::Deauthorized)
            }
            _ => None,
        }
    }
}

/// An event: kept once and handled by the worker; answered at once
/// (Strava waits two seconds).
async fn event(
    State(state): State<AppState>,
    Params(secret): Params<String>,
    Body(event): Body<Event>,
) -> Result<StatusCode, ApiError> {
    let Some(strava) = webhook(&state, &secret) else {
        return Err(ApiError(ErrorCode::NotFound));
    };
    if !strava.webhook_rate.allow(()) {
        return Err(ApiError(ErrorCode::RateLimited));
    }
    if strava
        .config
        .subscription_id
        .is_some_and(|ours| event.subscription_id != Some(ours))
    {
        return Err(ApiError(ErrorCode::Forbidden));
    }
    if let Some(kind) = event.kind()
        && state
            .db
            .record_strava_event(event.owner_id, kind, event.object_id, event.time)
            .await?
    {
        strava.wake.notify_one();
    }
    Ok(StatusCode::OK)
}

/// Where the browser lands when the app did not take the return link
/// (the app is not installed on this device, or links are not set up):
/// a short page, the code never stored.
async fn landing() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\">\
         <title>Myos</title><body style=\"font-family:sans-serif;margin:2rem\">\
         <h1>Myos</h1><p>Open Myos on the device where you started linking Strava to finish.</p>\
         <p lang=\"es\">Abre Myos en el dispositivo donde empezaste a conectar Strava para terminar.</p>\
         </body></html>",
    )
        .into_response()
}
