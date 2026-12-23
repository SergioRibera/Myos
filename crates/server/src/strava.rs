//! Strava: the OAuth client (code exchange, refresh, revoke), the API reads
//! the import needs, the read rate limits, sealed tokens and the worker
//! that handles webhook events and first reads.
//!
//! Webhook events carry no signature: they only name what to read, and the
//! worker reads it from Strava with the account's own token (a delete
//! removes an activity only when Strava no longer has it).
//!
//! Strava (`developers.strava.com`): authorization code flow with the
//! client secret on the server (no PKCE is documented); access tokens last
//! six hours and refresh tokens change on every refresh, the newest one
//! always kept; `POST /oauth/revoke` (HTTP Basic with the client) ends
//! both tokens. Webhooks: one subscription per application, a `GET`
//! handshake echoing `hub.challenge` within two seconds, events answered
//! with `200` within two seconds (up to three deliveries each). Read
//! limits: 100 requests per 15 minutes and 1,000 a day by default, reset
//! at 0/15/30/45 past the hour and at midnight UTC, reported in
//! `X-ReadRateLimit-Limit` / `X-ReadRateLimit-Usage`; `429` past them.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use myos_api::strava::{BACKFILL_DAYS, StravaActivity};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use serde::Deserialize;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::db::{Db, DbError, EventKind, StoredLink, StravaEvent, now_ms};

/// Largest answer read from Strava.
const RESPONSE_LIMIT: u64 = 2 * 1024 * 1024;
/// Activities per page of a first read.
const PAGE: u32 = 100;
/// Events handled per round.
const EVENTS_PER_ROUND: i64 = 50;
/// Tries of one event before it is dropped.
const MAX_ATTEMPTS: i16 = 8;
/// A token this close to its expiry is refreshed first.
const REFRESH_MARGIN_S: i64 = 120;
/// Requests kept in reserve under each read limit (other instances and
/// retries share it).
const LIMIT_RESERVE: (u32, u32) = (5, 20);

/// Whether a granted scope list lets the server read activities.
#[must_use]
pub fn can_read(scope: &str) -> bool {
    scope
        .split([',', ' '])
        .any(|granted| granted == "activity:read" || granted == "activity:read_all")
}

/// Strava settings (`MYOS_STRAVA_*`).
#[derive(Clone)]
pub struct StravaConfig {
    /// The application's client id.
    pub client_id: String,
    /// Its secret.
    pub client_secret: String,
    /// The token Strava echoes in the webhook handshake.
    pub verify_token: String,
    /// The unguessable last segment of the webhook's path
    /// (`/strava/webhook/<secret>`): Strava's events are unsigned, so only
    /// who was told the URL can post them.
    pub webhook_secret: String,
    /// The webhook subscription's id, once made: events of any other id
    /// are refused.
    pub subscription_id: Option<i64>,
    /// The key tokens are sealed with (32 bytes).
    pub token_key: [u8; 32],
    /// `https://www.strava.com`, or a loopback address in tests.
    pub base: String,
}

impl std::fmt::Debug for StravaConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StravaConfig")
            .field("client_id", &self.client_id)
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

/// A Strava call failed.
#[derive(Debug, thiserror::Error)]
pub enum StravaError {
    /// The read limit is used up until the given instant (Unix ms).
    #[error("rate limited until {0}")]
    Limited(i64),
    /// Strava refused the token or the code (`401`, or `400` on the token
    /// endpoint): the athlete revoked the app, or the code was used.
    #[error("token or code refused")]
    Refused,
    /// The object does not exist or is not visible with the granted scope.
    #[error("not found")]
    NotFound,
    /// Strava is unreachable or answered something unexpected.
    #[error("strava unavailable")]
    Unavailable,
    /// A token could not be sealed or opened.
    #[error("token sealing failed")]
    Seal,
    /// Another instance took the worker's lease: this one stops.
    #[error("worker lease lost")]
    LeaseLost,
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

/// Tokens sealed with ChaCha20-Poly1305 under the server's key, the user
/// id as associated data: a token is only opened for the account it was
/// sealed for.
pub struct Sealer {
    key: LessSafeKey,
}

impl std::fmt::Debug for Sealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealer").finish_non_exhaustive()
    }
}

impl Sealer {
    /// A sealer under `key`.
    ///
    /// # Errors
    ///
    /// [`StravaError::Seal`] when the key is refused.
    pub fn new(key: &[u8; 32]) -> Result<Self, StravaError> {
        let key = UnboundKey::new(&CHACHA20_POLY1305, key).map_err(|_| StravaError::Seal)?;
        Ok(Self {
            key: LessSafeKey::new(key),
        })
    }

    /// `token` sealed for `user`: nonce then ciphertext and tag.
    ///
    /// # Errors
    ///
    /// [`StravaError::Seal`] without randomness.
    pub fn seal(&self, user: Uuid, token: &str) -> Result<Vec<u8>, StravaError> {
        let nonce = crate::secret::random::<NONCE_LEN>().map_err(|_| StravaError::Seal)?;
        let mut sealed = token.as_bytes().to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(user.as_bytes()),
                &mut sealed,
            )
            .map_err(|_| StravaError::Seal)?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// The token sealed in `sealed` for `user`.
    ///
    /// # Errors
    ///
    /// [`StravaError::Seal`] when it was sealed under another key or for
    /// another account, or is damaged.
    pub fn open(&self, user: Uuid, sealed: &[u8]) -> Result<String, StravaError> {
        let (nonce, rest) = sealed
            .split_at_checked(NONCE_LEN)
            .ok_or(StravaError::Seal)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| StravaError::Seal)?;
        let mut buffer = rest.to_vec();
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(user.as_bytes()), &mut buffer)
            .map_err(|_| StravaError::Seal)?;
        String::from_utf8(plain.to_vec()).map_err(|_| StravaError::Seal)
    }
}

/// Read limits as Strava last reported them: requests are held back once
/// the 15-minute or the daily budget (less a reserve) is spent, or after a
/// `429`, until the window resets.
#[derive(Debug, Default)]
pub struct ReadLimits {
    /// Held until this instant (Unix ms).
    until_ms: Mutex<i64>,
}

/// The next quarter-hour boundary after `now_ms`.
const fn next_quarter_hour(now_ms: i64) -> i64 {
    let quarter = 15 * 60 * 1000;
    (now_ms / quarter + 1) * quarter
}

/// The next UTC midnight after `now_ms`.
const fn next_midnight(now_ms: i64) -> i64 {
    let day = 24 * 3600 * 1000;
    (now_ms / day + 1) * day
}

fn pair(value: Option<&str>) -> Option<(u32, u32)> {
    let (short, long) = value?.split_once(',')?;
    Some((short.trim().parse().ok()?, long.trim().parse().ok()?))
}

impl ReadLimits {
    /// Fail with [`StravaError::Limited`] while held.
    fn check(&self, now_ms: i64) -> Result<(), StravaError> {
        let until = *self.until_ms.lock().unwrap_or_else(PoisonError::into_inner);
        if now_ms < until {
            return Err(StravaError::Limited(until));
        }
        Ok(())
    }

    /// Read an answer's headers (and status) at `now_ms`.
    fn observe(&self, now_ms: i64, status: u16, limit: Option<&str>, usage: Option<&str>) {
        let mut until = self.until_ms.lock().unwrap_or_else(PoisonError::into_inner);
        let spent = match (pair(limit), pair(usage)) {
            (Some((short_limit, day_limit)), Some((short_used, day_used))) => {
                if day_used + LIMIT_RESERVE.1 >= day_limit {
                    Some(next_midnight(now_ms))
                } else if short_used + LIMIT_RESERVE.0 >= short_limit {
                    Some(next_quarter_hour(now_ms))
                } else {
                    None
                }
            }
            _ => None,
        };
        let held = if status == 429 {
            Some(spent.unwrap_or_else(|| next_quarter_hour(now_ms)))
        } else {
            spent
        };
        if let Some(held) = held {
            *until = (*until).max(held);
        }
    }

    /// Held until (Unix ms), if held at `now_ms`.
    #[must_use]
    pub fn held_until(&self, now_ms: i64) -> Option<i64> {
        let until = *self.until_ms.lock().unwrap_or_else(PoisonError::into_inner);
        (now_ms < until).then_some(until)
    }
}

/// A token grant from Strava.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// Access token.
    pub access: String,
    /// Refresh token (the newest one).
    pub refresh: String,
    /// Expiry of the access token, Unix seconds.
    pub expires_at_s: i64,
    /// The athlete (exchanges only).
    pub athlete_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct TokenAnswer {
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    athlete: Option<AthleteAnswer>,
}

#[derive(Debug, Deserialize)]
struct AthleteAnswer {
    id: i64,
}

#[derive(Debug, Deserialize)]
struct ActivityAnswer {
    id: i64,
    sport_type: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    start_date: String,
    utc_offset: Option<f64>,
    elapsed_time: i64,
    distance: Option<f64>,
    average_heartrate: Option<f64>,
    max_heartrate: Option<f64>,
}

impl ActivityAnswer {
    fn activity(self) -> Option<StravaActivity> {
        let start = self.start_date.parse::<jiff::Timestamp>().ok()?;
        let bpm = |value: Option<f64>| {
            value.filter(|bpm| (1.0..=300.0).contains(bpm)).map(|bpm| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "checked to lie in 1..=300"
                )]
                let whole = bpm.round() as u16;
                whole
            })
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "an offset of at most a day, checked below"
        )]
        let offset = self.utc_offset.unwrap_or(0.0).round() as i64;
        Some(StravaActivity {
            id: self.id,
            rev: 0,
            sport: self
                .sport_type
                .or(self.kind)
                .filter(|sport| (1..=64).contains(&sport.len()))?,
            start_ms: start.as_millisecond(),
            utc_offset_s: i32::try_from(offset)
                .ok()
                .filter(|offset| offset.abs() <= 86_400)?,
            elapsed_s: u32::try_from(self.elapsed_time).ok()?,
            distance_m: self.distance.filter(|meters| *meters >= 0.0),
            average_bpm: bpm(self.average_heartrate),
            max_bpm: bpm(self.max_heartrate),
            deleted: false,
        })
    }
}

/// Strava over HTTPS (a loopback address in tests).
pub struct Strava {
    /// Settings.
    pub config: StravaConfig,
    /// Token sealing.
    pub sealer: Sealer,
    /// Read limits.
    pub limits: ReadLimits,
    /// Wakes the worker when an event arrives.
    pub wake: Notify,
    /// Events accepted by the webhook (all senders together).
    pub webhook_rate: crate::limit::Limiter<()>,
    /// This instance, as holder of the worker lease: rounds of several
    /// instances never overlap (token refreshes would race and one
    /// rotation would be lost).
    holder: Uuid,
    agent: ureq::Agent,
}

/// Name of the Strava worker's lease.
const LEASE: &str = "strava";
/// How long a lease lasts without renewal (renewed before every unlink,
/// event and page of a first read, each far shorter than this).
const LEASE_S: i64 = 300;

impl std::fmt::Debug for Strava {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Strava")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// An answer: status, the read-limit headers, the body.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Strava {
    /// A client with `config`.
    ///
    /// # Errors
    ///
    /// [`StravaError::Seal`] when the key is refused.
    pub fn new(config: StravaConfig) -> Result<Self, StravaError> {
        Ok(Self {
            sealer: Sealer::new(&config.token_key)?,
            config,
            limits: ReadLimits::default(),
            wake: Notify::new(),
            holder: Uuid::new_v4(),
            // Strava sends bursts for busy athletes; anything faster is
            // refused with `429` and retried by Strava.
            webhook_rate: crate::limit::Limiter::new(crate::limit::Rate {
                burst: 300,
                per_minute: 600,
            }),
            agent: ureq::Agent::new_with_config(
                ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(15)))
                    .http_status_as_error(false)
                    .build(),
            ),
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.config.base.trim_end_matches('/'))
    }

    /// The authorization URL a device opens (without `redirect_uri` and
    /// `state`, which the device adds).
    #[must_use]
    pub fn authorize_base(&self) -> String {
        self.url("/oauth/mobile/authorize")
    }

    /// One request off the async runtime; reads the limits of the answer.
    async fn send(&self, request: Request, counts_as_read: bool) -> Result<Answer, StravaError> {
        if counts_as_read {
            self.limits.check(now_ms())?;
        }
        let agent = self.agent.clone();
        let answer = tokio::task::spawn_blocking(move || request.send(&agent))
            .await
            .map_err(|_| StravaError::Unavailable)?
            .ok_or(StravaError::Unavailable)?;
        if counts_as_read {
            self.limits.observe(
                now_ms(),
                answer.0.status,
                answer.1.as_deref(),
                answer.2.as_deref(),
            );
        }
        let (answer, ..) = answer;
        match answer.status {
            429 => Err(StravaError::Limited(
                self.limits
                    .held_until(now_ms())
                    .unwrap_or_else(|| next_quarter_hour(now_ms())),
            )),
            401 => Err(StravaError::Refused),
            404 => Err(StravaError::NotFound),
            _ => Ok(answer),
        }
    }

    async fn token(&self, form: Vec<(&'static str, String)>) -> Result<Grant, StravaError> {
        let answer = self
            .send(
                Request::Form {
                    url: self.url("/oauth/token"),
                    basic: None,
                    form,
                },
                false,
            )
            .await?;
        match answer.status {
            200 => {}
            // A used, expired or revoked code or refresh token.
            400 => return Err(StravaError::Refused),
            _ => return Err(StravaError::Unavailable),
        }
        let token: TokenAnswer =
            serde_json::from_slice(&answer.body).map_err(|_| StravaError::Unavailable)?;
        Ok(Grant {
            access: token.access_token,
            refresh: token.refresh_token,
            expires_at_s: token.expires_at,
            athlete_id: token.athlete.map(|athlete| athlete.id),
        })
    }

    /// Exchange an authorization code.
    ///
    /// # Errors
    ///
    /// [`StravaError::Refused`] for a bad or used code.
    pub async fn exchange(&self, code: &str) -> Result<Grant, StravaError> {
        self.token(vec![
            ("client_id", self.config.client_id.clone()),
            ("client_secret", self.config.client_secret.clone()),
            ("code", code.to_owned()),
            ("grant_type", "authorization_code".to_owned()),
        ])
        .await
    }

    /// Refresh with `refresh_token`.
    ///
    /// # Errors
    ///
    /// [`StravaError::Refused`] once the athlete revoked the app.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Grant, StravaError> {
        self.token(vec![
            ("client_id", self.config.client_id.clone()),
            ("client_secret", self.config.client_secret.clone()),
            ("grant_type", "refresh_token".to_owned()),
            ("refresh_token", refresh_token.to_owned()),
        ])
        .await
    }

    /// Revoke `token` (and the other token of its pair).
    ///
    /// # Errors
    ///
    /// [`StravaError::Unavailable`] when Strava did not confirm it.
    pub async fn revoke(&self, token: &str, hint: &'static str) -> Result<(), StravaError> {
        let basic = STANDARD.encode(format!(
            "{}:{}",
            self.config.client_id, self.config.client_secret
        ));
        let answer = self
            .send(
                Request::Form {
                    url: self.url("/oauth/revoke"),
                    basic: Some(basic),
                    form: vec![
                        ("token", token.to_owned()),
                        ("token_type_hint", hint.to_owned()),
                    ],
                },
                false,
            )
            .await;
        match answer {
            Ok(answer) if answer.status == 200 => Ok(()),
            // Already gone.
            Err(StravaError::Refused) => Ok(()),
            Ok(_) => Err(StravaError::Unavailable),
            Err(error) => Err(error),
        }
    }

    /// One activity.
    ///
    /// # Errors
    ///
    /// [`StravaError::NotFound`] when it is gone or not visible.
    pub async fn activity(&self, access: &str, id: i64) -> Result<StravaActivity, StravaError> {
        let answer = self
            .send(
                Request::Get {
                    url: self.url(&format!("/api/v3/activities/{id}")),
                    bearer: access.to_owned(),
                },
                true,
            )
            .await?;
        if answer.status != 200 {
            return Err(StravaError::Unavailable);
        }
        serde_json::from_slice::<ActivityAnswer>(&answer.body)
            .ok()
            .and_then(ActivityAnswer::activity)
            .ok_or(StravaError::Unavailable)
    }

    /// One page of the athlete's activities that started after `after_s`.
    ///
    /// # Errors
    ///
    /// [`StravaError::Limited`] past the read limits.
    pub async fn activities(
        &self,
        access: &str,
        after_s: i64,
        page: u32,
    ) -> Result<Vec<StravaActivity>, StravaError> {
        let answer = self
            .send(
                Request::Get {
                    url: self.url(&format!(
                        "/api/v3/athlete/activities?after={after_s}&page={page}&per_page={PAGE}"
                    )),
                    bearer: access.to_owned(),
                },
                true,
            )
            .await?;
        if answer.status != 200 {
            return Err(StravaError::Unavailable);
        }
        let list: Vec<ActivityAnswer> =
            serde_json::from_slice(&answer.body).map_err(|_| StravaError::Unavailable)?;
        Ok(list
            .into_iter()
            .filter_map(ActivityAnswer::activity)
            .collect())
    }

    /// The webhook subscription: create it (Strava calls the handshake of
    /// `callback` while this runs), show it, or delete it.
    ///
    /// # Errors
    ///
    /// [`StravaError::Unavailable`] when Strava refused it.
    pub async fn subscription(&self, action: Subscription) -> Result<String, StravaError> {
        let credentials = format!(
            "client_id={}&client_secret={}",
            self.config.client_id, self.config.client_secret
        );
        let request = match action {
            Subscription::Create(callback) => Request::Form {
                url: self.url("/api/v3/push_subscriptions"),
                basic: None,
                form: vec![
                    ("client_id", self.config.client_id.clone()),
                    ("client_secret", self.config.client_secret.clone()),
                    ("callback_url", callback),
                    ("verify_token", self.config.verify_token.clone()),
                ],
            },
            Subscription::Show => Request::Plain {
                method: "GET",
                url: self.url(&format!("/api/v3/push_subscriptions?{credentials}")),
            },
            Subscription::Delete(id) => Request::Plain {
                method: "DELETE",
                url: self.url(&format!("/api/v3/push_subscriptions/{id}?{credentials}")),
            },
        };
        let answer = self.send(request, false).await?;
        if !(200..300).contains(&answer.status) {
            return Err(StravaError::Unavailable);
        }
        Ok(String::from_utf8_lossy(&answer.body).into_owned())
    }

    /// A usable access token of `link`, refreshed (and kept) when it
    /// expires soon.
    async fn access(&self, db: &Db, link: &StoredLink) -> Result<String, StravaError> {
        if link.expires_at_s - REFRESH_MARGIN_S > now_ms() / 1000 {
            return self.sealer.open(link.user, &link.access);
        }
        let refresh = self.sealer.open(link.user, &link.refresh)?;
        let grant = self.refresh(&refresh).await?;
        db.update_strava_tokens(
            link.user,
            &self.sealer.seal(link.user, &grant.access)?,
            &self.sealer.seal(link.user, &grant.refresh)?,
            grant.expires_at_s,
        )
        .await?;
        Ok(grant.access)
    }

    /// End the link of `user`: revoke its tokens at Strava (best effort:
    /// an unreachable Strava leaves them to expire, the athlete can still
    /// remove the app there) and delete it with its activities.
    ///
    /// # Errors
    ///
    /// The database failed.
    pub async fn unlink(&self, db: &Db, user: Uuid) -> Result<(), StravaError> {
        if let Some(link) = db.delete_strava_link(user).await? {
            let revoked = match self.sealer.open(user, &link.refresh) {
                Ok(refresh) => self.revoke(&refresh, "refresh_token").await,
                Err(error) => Err(error),
            };
            if let Err(error) = revoked {
                tracing::warn!(%error, "a Strava link was removed without revoking it");
            }
        }
        Ok(())
    }

    /// Link `user` with a code from the device.
    ///
    /// # Errors
    ///
    /// [`StravaError::Refused`] for a bad code; the database refuses an
    /// athlete linked to another account.
    pub async fn link(
        &self,
        db: &Db,
        user: Uuid,
        code: &str,
        scope: &str,
    ) -> Result<(), StravaError> {
        let grant = self.exchange(code).await?;
        let athlete_id = grant.athlete_id.ok_or(StravaError::Unavailable)?;
        let saved = db
            .save_strava_link(&StoredLink {
                user,
                athlete_id,
                access: self.sealer.seal(user, &grant.access)?,
                refresh: self.sealer.seal(user, &grant.refresh)?,
                expires_at_s: grant.expires_at_s,
                scope: scope.chars().take(512).collect(),
            })
            .await;
        if let Err(error) = saved {
            // The tokens are of no use: give them back.
            let _revoked = self.revoke(&grant.refresh, "refresh_token").await;
            return Err(error.into());
        }
        self.wake.notify_one();
        Ok(())
    }

    /// Handle one event; `Ok(false)` asks for a later try.
    async fn handle(&self, db: &Db, event: StravaEvent) -> Result<bool, StravaError> {
        let Some(link) = db.strava_link_of_athlete(event.owner_id).await? else {
            // Not (or no longer) linked here.
            return Ok(true);
        };
        match event.kind {
            EventKind::Deleted => {
                // Events are unsigned: the activity goes only when Strava no
                // longer has it.
                let access = match self.access(db, &link).await {
                    Ok(access) => access,
                    Err(StravaError::Refused) => {
                        db.delete_strava_link(link.user).await?;
                        return Ok(true);
                    }
                    Err(error) => return Err(error),
                };
                match self.activity(&access, event.object_id).await {
                    Err(StravaError::NotFound) => {
                        db.delete_strava_activity(link.user, event.object_id)
                            .await?;
                        Ok(true)
                    }
                    // Still there: a forged or stale event; keep the fresh
                    // copy.
                    Ok(activity) => {
                        db.save_strava_activity(link.user, &activity).await?;
                        Ok(true)
                    }
                    Err(StravaError::Refused) => {
                        db.delete_strava_link(link.user).await?;
                        Ok(true)
                    }
                    Err(error) => Err(error),
                }
            }
            EventKind::Deauthorized => {
                // Anyone can post to the webhook: the link ends only when
                // Strava refuses its refresh token.
                let refresh = self.sealer.open(link.user, &link.refresh)?;
                match self.refresh(&refresh).await {
                    Err(StravaError::Refused) => {
                        db.delete_strava_link(link.user).await?;
                        Ok(true)
                    }
                    Ok(grant) => {
                        db.update_strava_tokens(
                            link.user,
                            &self.sealer.seal(link.user, &grant.access)?,
                            &self.sealer.seal(link.user, &grant.refresh)?,
                            grant.expires_at_s,
                        )
                        .await?;
                        Ok(true)
                    }
                    Err(error) => Err(error),
                }
            }
            EventKind::Created | EventKind::Updated => {
                if !can_read(&link.scope) {
                    return Ok(true);
                }
                let access = match self.access(db, &link).await {
                    Ok(access) => access,
                    Err(StravaError::Refused) => {
                        db.delete_strava_link(link.user).await?;
                        return Ok(true);
                    }
                    Err(error) => return Err(error),
                };
                match self.activity(&access, event.object_id).await {
                    Ok(activity) => {
                        db.save_strava_activity(link.user, &activity).await?;
                        Ok(true)
                    }
                    // Deleted since, or private without `read_all`.
                    Err(StravaError::NotFound) => Ok(true),
                    Err(StravaError::Refused) => {
                        db.delete_strava_link(link.user).await?;
                        Ok(true)
                    }
                    Err(error) => Err(error),
                }
            }
        }
    }

    /// Read the first [`BACKFILL_DAYS`] of `user`.
    async fn backfill(&self, db: &Db, user: Uuid) -> Result<(), StravaError> {
        let Some(link) = db.strava_link(user).await? else {
            return Ok(());
        };
        if !can_read(&link.scope) {
            db.finish_strava_backfill(user).await?;
            return Ok(());
        }
        let access = self.access(db, &link).await?;
        let after_s = now_ms() / 1000 - i64::from(BACKFILL_DAYS) * 86_400;
        for page in 1.. {
            self.renew(db).await?;
            let activities = self.activities(&access, after_s, page).await?;
            for activity in &activities {
                db.save_strava_activity(user, activity).await?;
            }
            if u32::try_from(activities.len()).unwrap_or(u32::MAX) < PAGE {
                break;
            }
        }
        db.finish_strava_backfill(user).await?;
        Ok(())
    }

    /// Renew the worker's lease; [`StravaError::LeaseLost`] when another
    /// instance holds it now.
    async fn renew(&self, db: &Db) -> Result<(), StravaError> {
        if db.take_lease(LEASE, self.holder, LEASE_S).await? {
            Ok(())
        } else {
            Err(StravaError::LeaseLost)
        }
    }

    /// One round of work: end links of deleted accounts, handle due
    /// events, read first histories.
    ///
    /// # Errors
    ///
    /// The database failed.
    pub async fn round(&self, db: &Db) -> Result<(), DbError> {
        if !db.take_lease(LEASE, self.holder, LEASE_S).await? {
            // Another instance holds the worker.
            return Ok(());
        }
        for user in db.strava_links_to_end().await? {
            if !db.take_lease(LEASE, self.holder, LEASE_S).await? {
                return Ok(());
            }
            if let Err(StravaError::Db(error)) = self.unlink(db, user).await {
                return Err(error);
            }
        }
        for event in db.due_strava_events(EVENTS_PER_ROUND).await? {
            if !db.take_lease(LEASE, self.holder, LEASE_S).await? {
                return Ok(());
            }
            match self.handle(db, event).await {
                Ok(true) => db.finish_strava_event(event.id).await?,
                Ok(false) => db.retry_strava_event(event.id, 60).await?,
                Err(StravaError::Db(error)) => return Err(error),
                Err(StravaError::Limited(until)) => {
                    let wait = (until - now_ms()) / 1000 + 1;
                    db.retry_strava_event(event.id, wait.max(1)).await?;
                    // Nothing more reads until the window resets.
                    return Ok(());
                }
                Err(error) => {
                    if event.attempts + 1 >= MAX_ATTEMPTS {
                        tracing::warn!(%error, "a Strava event was dropped after its tries");
                        db.finish_strava_event(event.id).await?;
                    } else {
                        let backoff = 60_i64 << event.attempts.clamp(0, 10);
                        db.retry_strava_event(event.id, backoff).await?;
                    }
                }
            }
        }
        for user in db.strava_backfills().await? {
            if !db.take_lease(LEASE, self.holder, LEASE_S).await? {
                return Ok(());
            }
            match self.backfill(db, user).await {
                Ok(()) => {}
                Err(StravaError::Db(error)) => return Err(error),
                Err(StravaError::Limited(_) | StravaError::LeaseLost) => return Ok(()),
                Err(StravaError::Refused) => {
                    db.delete_strava_link(user).await?;
                }
                Err(error) => tracing::warn!(%error, "a Strava first read waits for next round"),
            }
        }
        Ok(())
    }

    /// Run rounds forever: at start, whenever an event or a link arrives,
    /// and every minute.
    pub async fn run(self: Arc<Self>, db: Db) {
        loop {
            if let Err(error) = self.round(&db).await {
                tracing::warn!(%error, "Strava round failed");
            }
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
        }
    }
}

/// What to do with the webhook subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subscription {
    /// Create it for this callback URL.
    Create(String),
    /// Show it.
    Show,
    /// Delete the one with this id.
    Delete(String),
}

/// A blocking request to Strava.
enum Request {
    Get {
        url: String,
        bearer: String,
    },
    Form {
        url: String,
        basic: Option<String>,
        form: Vec<(&'static str, String)>,
    },
    Plain {
        method: &'static str,
        url: String,
    },
}

type Sent = (Answer, Option<String>, Option<String>);

impl Request {
    fn send(self, agent: &ureq::Agent) -> Option<Sent> {
        let response = match self {
            Self::Get { url, bearer } => agent
                .get(&url)
                .header("Authorization", &format!("Bearer {bearer}"))
                .call(),
            Self::Form { url, basic, form } => {
                let request = agent.post(&url);
                let request = match basic {
                    Some(basic) => request.header("Authorization", &format!("Basic {basic}")),
                    None => request,
                };
                request.send_form(form.iter().map(|(key, value)| (*key, value.as_str())))
            }
            Self::Plain { method, url } => match method {
                "DELETE" => agent.delete(&url).call(),
                _ => agent.get(&url).call(),
            },
        }
        .ok()?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        let limit = header("x-readratelimit-limit");
        let usage = header("x-readratelimit-usage");
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .into_with_config()
            .limit(RESPONSE_LIMIT)
            .read_to_vec()
            .ok()?;
        Some((Answer { status, body }, limit, usage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_open_only_for_their_account() {
        let sealer = Sealer::new(&[7; 32]).expect("key");
        let alice = Uuid::from_u128(1);
        let boxed = sealer.seal(alice, "secret-token").expect("sealed");
        assert!(!boxed.windows(12).any(|window| window == b"secret-token"));
        assert_eq!(sealer.open(alice, &boxed).expect("opened"), "secret-token");
        assert!(sealer.open(Uuid::from_u128(2), &boxed).is_err());
        let other = Sealer::new(&[8; 32]).expect("key");
        assert!(other.open(alice, &boxed).is_err());
    }

    #[test]
    fn reads_wait_for_the_window_once_the_budget_is_spent() {
        let limits = ReadLimits::default();
        // 10:07 UTC on some day.
        let now = 1_794_996_000_000 + 7 * 60 * 1000;
        limits.observe(now, 200, Some("100,1000"), Some("50,300"));
        assert!(limits.check(now).is_ok());
        limits.observe(now, 200, Some("100,1000"), Some("96,300"));
        let until = limits.held_until(now).expect("held");
        assert_eq!(until, next_quarter_hour(now));
        assert!(limits.check(until).is_ok(), "free again at :15");
        limits.observe(until, 200, Some("100,1000"), Some("10,985"));
        assert_eq!(limits.held_until(until), Some(next_midnight(until)));
        let fresh = ReadLimits::default();
        fresh.observe(now, 429, None, None);
        assert_eq!(fresh.held_until(now), Some(next_quarter_hour(now)));
    }

    #[test]
    fn activity_answers_become_activities() {
        let answer: ActivityAnswer = serde_json::from_str(
            r#"{"id": 154504250376823, "sport_type": "TrailRun", "type": "Run",
                "start_date": "2026-11-17T07:30:00Z", "utc_offset": -10800.0,
                "elapsed_time": 3725, "distance": 10234.5,
                "average_heartrate": 151.4, "max_heartrate": 183.0}"#,
        )
        .expect("parses");
        let activity = answer.activity().expect("valid");
        assert_eq!(activity.sport, "TrailRun");
        assert_eq!(activity.utc_offset_s, -10_800);
        assert_eq!(
            (activity.average_bpm, activity.max_bpm),
            (Some(151), Some(183))
        );
        assert_eq!(activity.elapsed_s, 3_725);
        assert!(can_read("read,activity:read_all"));
        assert!(!can_read("read"));
    }
}
