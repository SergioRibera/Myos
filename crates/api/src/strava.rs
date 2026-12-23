//! Strava: the account link (OAuth on the server, tokens encrypted at
//! rest), its status, and the activities the server read from Strava for
//! the device to import.
//!
//! The device runs the browser part of the OAuth flow (`state` checked on
//! the device, Strava documents no PKCE) and hands the code to the server,
//! which exchanges it with the client secret. New activities arrive by
//! webhook; the device pages through them with a cursor and imports them
//! with the same dedupe as the health stores.

use serde::{Deserialize, Serialize};

use crate::common::{ErrorCode, Secret, check};

/// Scope the app asks for: every activity of the athlete, private ones
/// included (they are the athlete's own training), nothing else.
pub const SCOPE: &str = "activity:read_all";

/// Most activities in one page.
pub const PAGE_MAX: u32 = 200;

/// Days of history read when an account is linked.
pub const BACKFILL_DAYS: u32 = 90;

/// `GET /v1/integrations/strava`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StravaStatus {
    /// The server can link Strava (its client is configured).
    pub available: bool,
    /// The client id for the authorization URL (public).
    pub client_id: Option<String>,
    /// The link, when there is one.
    pub connection: Option<StravaConnection>,
}

/// `GET /v1/integrations/strava/available` (no account needed): whether
/// the server can link Strava at all, so the app offers it only then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StravaAvailability {
    /// The server's Strava client is configured.
    pub available: bool,
}

/// A linked Strava account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StravaConnection {
    /// Linked at.
    pub connected_at_ms: i64,
    /// The athlete granted reading activities (they may untick it).
    pub can_read: bool,
    /// The first [`BACKFILL_DAYS`] were read.
    pub backfilled: bool,
    /// Activities the server holds for the device.
    pub activities: u32,
    /// Latest activity read from Strava.
    pub last_read_at_ms: Option<i64>,
}

/// `POST /v1/integrations/strava`: the authorization code the browser
/// returned with the redirect URI it was issued for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StravaLink {
    /// The code.
    pub code: Secret,
    /// The redirect URI of the flow.
    pub redirect_uri: String,
    /// Scopes the athlete granted (the redirect's `scope`).
    pub scope: String,
}

impl StravaLink {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            (1..=512).contains(&self.code.expose().len())
                && (1..=2048).contains(&self.redirect_uri.len())
                && self.scope.len() <= 512,
        )
    }
}

/// An activity read from Strava. Units are the app's: seconds, meters,
/// beats per minute; times Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StravaActivity {
    /// Strava's activity id.
    pub id: i64,
    /// Position in the account's feed (the cursor).
    pub rev: i64,
    /// Strava's `sport_type` (`Run`, `Ride`, …).
    pub sport: String,
    /// Start.
    pub start_ms: i64,
    /// The athlete's offset from UTC at the start, seconds.
    pub utc_offset_s: i32,
    /// Elapsed time, seconds.
    pub elapsed_s: u32,
    /// Distance, meters.
    pub distance_m: Option<f64>,
    /// Average heart rate.
    pub average_bpm: Option<u16>,
    /// Highest heart rate.
    pub max_bpm: Option<u16>,
    /// Deleted on Strava (the device keeps what it imported).
    pub deleted: bool,
}

/// `GET /v1/integrations/strava/activities?after=<rev>&limit=<n>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StravaActivities {
    /// Activities after the cursor, oldest first.
    pub activities: Vec<StravaActivity>,
    /// Cursor for the next page (the last `rev`, or the one sent).
    pub next: i64,
}
