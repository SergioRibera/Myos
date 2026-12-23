//! Strava: link the account in the browser (the server exchanges the code
//! and holds the tokens), import what the server read from Strava with
//! the health stores' dedupe, and end the link.
//!
//! Imports keep a cursor of the server's feed on the device. Activities
//! become sessions with one cardio set of the catalog's exercise for the
//! sport, like the health stores' workouts; a Strava copy of a run the
//! health store also had is linked to the session already there. An
//! activity deleted on Strava stays in the user's log.

use std::sync::Arc;

use myos_api::strava::{PAGE_MAX, SCOPE, StravaActivity, StravaLink, StravaStatus};
use myos_core::body::MeasurementSource;
use myos_core::import::ActivitySource;

use crate::Core;
use crate::backend::Backend;
use crate::error::{AppError, PlatformError};
use crate::health::{Activity, HealthData, HealthRecord, ImportSummary, Importer};
use crate::observe::Observable;
use crate::platform::{AuthorizeProvider, AuthorizeRequest};
use crate::state::Remote;

/// Device setting: the server feed cursor of the last import.
pub(crate) const CURSOR_KEY: &str = "strava-cursor";
/// Device setting: `<last import, Unix ms> <sessions imported>`.
pub(crate) const IMPORTED_KEY: &str = "strava-imported";
/// Pages read in one import at most.
const MAX_PAGES: u32 = 50;

/// What the integration screens show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StravaView {
    /// The server's answer.
    pub status: StravaStatus,
    /// What this device imported.
    pub imported: Imported,
}

/// What this device imported from Strava.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Imported {
    /// The last import (Unix ms).
    pub last_ms: Option<i64>,
    /// Sessions it created so far.
    pub sessions: u32,
}

impl Imported {
    fn encode(self) -> String {
        format!("{} {}", self.last_ms.unwrap_or(0), self.sessions)
    }

    fn decode(text: &str) -> Self {
        let mut parts = text.split(' ');
        let last_ms = parts
            .next()
            .and_then(|value| value.parse().ok())
            .filter(|ms| *ms > 0);
        let sessions = parts
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        Self { last_ms, sessions }
    }
}

/// The health store's sport for Strava's `sport_type`; `Other` (skipped:
/// no sets to log) for what the catalog does not map.
#[must_use]
pub fn activity_of(sport: &str) -> Activity {
    match sport {
        "Run" | "TrailRun" | "VirtualRun" => Activity::Running,
        "Walk" => Activity::Walking,
        "Hike" | "Snowshoe" => Activity::Hiking,
        "Ride" | "GravelRide" | "MountainBikeRide" | "EBikeRide" | "EMountainBikeRide"
        | "VirtualRide" | "Velomobile" | "Handcycle" => Activity::Cycling,
        "Rowing" | "VirtualRow" => Activity::Rowing,
        "Elliptical" => Activity::Elliptical,
        "StairStepper" => Activity::StairClimbing,
        "Swim" => Activity::PoolSwimming,
        _ => Activity::Other,
    }
}

/// The record the importer reads for `activity`.
fn record(activity: &StravaActivity) -> HealthRecord {
    let elapsed_ms = i64::from(activity.elapsed_s) * 1000;
    HealthRecord {
        id: activity.id.to_string(),
        own: false,
        zone_offset_seconds: Some(activity.utc_offset_s),
        data: HealthData::Workout {
            activity: activity_of(&activity.sport),
            start_ms: activity.start_ms,
            end_ms: activity.start_ms.saturating_add(elapsed_ms),
            distance_mm: activity.distance_m.and_then(|meters| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a distance in meters, non-negative from the server, times 1000"
                )]
                let millimeters = (meters * 1000.0).round() as u64;
                (meters.is_finite() && meters >= 0.0).then_some(millimeters)
            }),
            average_bpm: activity.average_bpm,
            max_bpm: activity.max_bpm,
        },
    }
}

/// Strava use cases.
#[derive(Debug)]
pub struct Strava<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Strava<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// What this device imported.
    pub fn imported(&self) -> Result<Imported, AppError> {
        Ok(self
            .core
            .platform
            .settings
            .get(IMPORTED_KEY)?
            .map_or_else(Imported::default, |text| Imported::decode(&text)))
    }

    fn view(core: &Core<B>, status: StravaStatus) -> Result<StravaView, AppError> {
        let imported = core
            .platform
            .settings
            .get(IMPORTED_KEY)?
            .map_or_else(Imported::default, |text| Imported::decode(&text));
        Ok(StravaView { status, imported })
    }

    /// Fetch into `slot` whether the server can link Strava (no account
    /// needed). Strava is offered nowhere while it cannot.
    pub fn load_available(&self, slot: &Observable<Remote<bool>>) {
        self.core.fetch(slot, |core| {
            core.session
                .call_public("read Strava availability", Backend::strava_available)
                .map(|answer| answer.available)
        });
    }

    /// Fetch the link's status into `slot`.
    pub fn load(&self, slot: &Observable<Remote<StravaView>>) {
        self.core.fetch(slot, |core| {
            let status = core
                .session
                .call("read Strava status", Backend::strava_status)?;
            Self::view(core, status)
        });
    }

    /// Link Strava: the browser asks the user, the server exchanges the
    /// code, then the first activities are imported. Blocking.
    pub fn connect(&self) -> Result<StravaView, AppError> {
        let status = self
            .core
            .session
            .call("read Strava status", Backend::strava_status)?;
        let client_id = status
            .client_id
            .filter(|_| status.available)
            .ok_or(AppError::Platform(PlatformError::Unavailable {
                service: "strava",
            }))?;
        let grant = self
            .core
            .platform
            .sign_in
            .authorize(&AuthorizeRequest {
                provider: AuthorizeProvider::Strava,
                endpoint: "https://www.strava.com/oauth/authorize".to_owned(),
                client_id,
                scope: SCOPE.to_owned(),
            })
            .map_err(AppError::Provider)?;
        let link = StravaLink {
            code: grant.code,
            redirect_uri: grant.redirect_uri,
            scope: grant.scope,
        };
        let status = self
            .core
            .session
            .call("link Strava", |api| api.link_strava(&link))?;
        // A new link starts the feed again.
        self.core.platform.settings.remove(CURSOR_KEY)?;
        self.import()?;
        Self::view(&self.core, status)
    }

    /// End the link: the server revokes the tokens; what was imported
    /// stays in the log.
    pub fn disconnect(&self) -> Result<(), AppError> {
        self.core
            .session
            .call("unlink Strava", Backend::unlink_strava)?;
        let settings = &self.core.platform.settings;
        settings.remove(CURSOR_KEY)?;
        Ok(())
    }

    /// Import what the server read from Strava since the last import.
    /// Blocking.
    pub fn import(&self) -> Result<ImportSummary, AppError> {
        let settings = &self.core.platform.settings;
        let mut cursor: i64 = settings
            .get(CURSOR_KEY)?
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        let user_offset_min = self.core.clock().offset_min();
        let mut summary = ImportSummary::default();
        for _ in 0..MAX_PAGES {
            let page = self.core.session.call("read Strava activities", |api| {
                api.strava_activities(cursor, PAGE_MAX)
            })?;
            if page.activities.is_empty() {
                break;
            }
            self.core.db.write("import Strava activities", |store| {
                let catalog = store.catalog()?;
                let mut importer = Importer {
                    store,
                    catalog: &catalog,
                    source: ActivitySource::Strava,
                    measurement_source: MeasurementSource::Manual,
                    user_offset_min,
                    cycle: false,
                    summary: &mut summary,
                };
                for activity in &page.activities {
                    if activity.deleted {
                        importer.summary.skipped += 1;
                    } else {
                        importer.record(&record(activity))?;
                    }
                }
                Ok(())
            })?;
            cursor = page.next;
            settings.set(CURSOR_KEY, &cursor.to_string())?;
            if u32::try_from(page.activities.len()).unwrap_or(u32::MAX) < PAGE_MAX {
                break;
            }
        }
        let mut imported = self.imported()?;
        imported.last_ms = Some(self.core.clock().now_ms());
        imported.sessions = imported.sessions.saturating_add(summary.sessions);
        settings.set(IMPORTED_KEY, &imported.encode())?;
        Ok(summary)
    }

    /// Whether this device imported from Strava before (imports run when
    /// the app comes to the foreground only then).
    pub fn linked_here(&self) -> Result<bool, AppError> {
        Ok(self.core.platform.settings.get(CURSOR_KEY)?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sports_map_to_the_health_store_activities() {
        assert_eq!(activity_of("TrailRun"), Activity::Running);
        assert_eq!(activity_of("GravelRide"), Activity::Cycling);
        assert_eq!(activity_of("VirtualRow"), Activity::Rowing);
        assert_eq!(activity_of("WeightTraining"), Activity::Other);
        assert_eq!(activity_of("Yoga"), Activity::Other);
        let imported = Imported {
            last_ms: Some(1_794_996_000_000),
            sessions: 38,
        };
        assert_eq!(Imported::decode(&imported.encode()), imported);
        assert_eq!(Imported::decode("garbage"), Imported::default());
    }
}
