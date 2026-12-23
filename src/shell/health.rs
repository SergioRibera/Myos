//! The platform health store through `istmo-health` (Health Connect,
//! `HealthKit`). Desktop and web register `UnavailableHealth`, which
//! reports no store.

use std::sync::Arc;

use istmo::Runtime;
use istmo_health::{
    ActivityType, Availability, BodyFatSample, Change, ChangesRequest, ClientRecordId,
    FlowLevel as Level, FlowSample, HealthClient, HealthError as Error, HealthRecord as Record,
    Mass, MassSample, NewRecord, PeriodSpan, Permission, PermissionStatus, RecordData, RecordKind,
    RecordingMethod, SleepSession, SleepStageKind, SyncAnchor, Timestamp, WorkoutSession,
};
use myos_app::health::{
    Activity, ChangesPage, FlowLevel, HealthAvailability, HealthChange, HealthData, HealthError,
    HealthKind, HealthPlatform, HealthRecord, HealthSource, HealthWrite,
};

use super::block_on;

/// The health store of the platform.
pub struct IstmoHealth {
    /// `None` when the plugin is not available here.
    client: Option<HealthClient>,
}

impl std::fmt::Debug for IstmoHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IstmoHealth")
            .field("available", &self.client.is_some())
            .finish()
    }
}

const fn record_kind(kind: HealthKind) -> RecordKind {
    match kind {
        HealthKind::Workout => RecordKind::Workout,
        HealthKind::BodyMass => RecordKind::BodyMass,
        HealthKind::BodyFat => RecordKind::BodyFat,
        HealthKind::Sleep => RecordKind::Sleep,
        HealthKind::MenstrualFlow => RecordKind::MenstrualFlow,
        HealthKind::MenstrualPeriod => RecordKind::MenstrualPeriod,
    }
}

fn health_error(error: Error) -> HealthError {
    match error {
        Error::AnchorExpired => HealthError::AnchorExpired,
        Error::PermissionDenied(_) | Error::NotDeclared(_) => HealthError::Denied,
        Error::NotAvailable(_) | Error::Unsupported | Error::UnsupportedKind(_) => {
            HealthError::Unavailable
        }
        other => HealthError::Failed(other.to_string()),
    }
}

const fn activity(activity: ActivityType) -> Activity {
    match activity {
        ActivityType::Running => Activity::Running,
        ActivityType::Walking => Activity::Walking,
        ActivityType::Hiking => Activity::Hiking,
        ActivityType::Cycling => Activity::Cycling,
        ActivityType::PoolSwimming => Activity::PoolSwimming,
        ActivityType::OpenWaterSwimming => Activity::OpenWaterSwimming,
        ActivityType::Rowing => Activity::Rowing,
        ActivityType::Elliptical => Activity::Elliptical,
        ActivityType::StairClimbing => Activity::StairClimbing,
        ActivityType::Other
        | ActivityType::StrengthTraining
        | ActivityType::Weightlifting
        | ActivityType::Calisthenics
        | ActivityType::HighIntensityIntervalTraining
        | ActivityType::Yoga
        | ActivityType::Pilates
        | ActivityType::Stretching
        | ActivityType::Dancing
        | ActivityType::Boxing
        | ActivityType::MartialArts => Activity::Other,
    }
}

const fn flow_level(level: Level) -> FlowLevel {
    match level {
        Level::Unspecified => FlowLevel::Unspecified,
        Level::Light => FlowLevel::Light,
        Level::Medium => FlowLevel::Medium,
        Level::Heavy => FlowLevel::Heavy,
    }
}

fn workout(session: &WorkoutSession) -> HealthData {
    HealthData::Workout {
        activity: activity(session.activity),
        start_ms: session.interval.start.unix_millis,
        end_ms: session.interval.end.unix_millis,
        distance_mm: session.distance.map(|length| length.millimeters),
        average_bpm: session.average_heart_rate.map(|rate| rate.beats_per_minute),
        max_bpm: session.max_heart_rate.map(|rate| rate.beats_per_minute),
    }
}

/// Time asleep: the stages that are sleep; `None` without stages.
fn sleep(session: &SleepSession) -> HealthData {
    let asleep_ms = (!session.stages.is_empty()).then(|| {
        session
            .stages
            .iter()
            .filter(|stage| {
                matches!(
                    stage.kind,
                    SleepStageKind::Asleep
                        | SleepStageKind::Light
                        | SleepStageKind::Deep
                        | SleepStageKind::Rem
                )
            })
            .map(|stage| {
                stage
                    .interval
                    .end
                    .unix_millis
                    .saturating_sub(stage.interval.start.unix_millis)
                    .max(0)
            })
            .fold(0_i64, i64::saturating_add)
    });
    HealthData::Sleep {
        start_ms: session.interval.start.unix_millis,
        end_ms: session.interval.end.unix_millis,
        asleep_ms,
    }
}

/// The app's view of a record; `None` for kinds it does not read.
fn record(record: &Record) -> Option<HealthRecord> {
    let data = match &record.data {
        RecordData::Workout(session) => workout(session),
        RecordData::BodyMass(MassSample { time, mass }) => HealthData::BodyMass {
            at_ms: time.unix_millis,
            grams: mass.grams,
        },
        RecordData::BodyFat(BodyFatSample { time, proportion }) => HealthData::BodyFat {
            at_ms: time.unix_millis,
            basis_points: proportion.basis_points,
        },
        RecordData::Sleep(session) => sleep(session),
        RecordData::MenstrualFlow(FlowSample { time, level, .. }) => HealthData::MenstrualFlow {
            at_ms: time.unix_millis,
            level: flow_level(*level),
        },
        RecordData::MenstrualPeriod(PeriodSpan { interval }) => HealthData::MenstrualPeriod {
            start_ms: interval.start.unix_millis,
            end_ms: interval.end.unix_millis,
        },
        RecordData::HeartRate(_)
        | RecordData::RestingHeartRate(_)
        | RecordData::Height(_)
        | RecordData::Steps(_)
        | RecordData::ActiveEnergy(_) => return None,
    };
    Some(HealthRecord {
        id: record.id.value.clone(),
        own: record.own,
        zone_offset_seconds: record.zone_offset_seconds,
        data,
    })
}

/// Those of `kinds` whose read permission lets the app proceed.
fn readable(kinds: &[HealthKind], statuses: &[PermissionStatus]) -> Vec<HealthKind> {
    kinds
        .iter()
        .copied()
        .filter(|kind| {
            statuses.iter().any(|status| {
                status.permission == Permission::Read(record_kind(*kind))
                    && status.state.may_proceed()
            })
        })
        .collect()
}

impl IstmoHealth {
    /// The store through `runtime`.
    #[must_use]
    pub fn new(runtime: &Arc<Runtime>) -> Self {
        Self {
            client: HealthClient::from_runtime(runtime)
                .inspect_err(|err| log::warn!("health data unavailable: {err}"))
                .ok(),
        }
    }

    fn client(&self) -> Result<&HealthClient, HealthError> {
        self.client.as_ref().ok_or(HealthError::Unavailable)
    }
}

impl HealthSource for IstmoHealth {
    fn platform(&self) -> Option<HealthPlatform> {
        if cfg!(target_os = "android") {
            Some(HealthPlatform::HealthConnect)
        } else if cfg!(target_os = "ios") {
            Some(HealthPlatform::HealthKit)
        } else {
            None
        }
    }

    fn availability(&self) -> HealthAvailability {
        let Some(client) = &self.client else {
            return HealthAvailability::Unsupported;
        };
        match block_on(client.availability()) {
            Ok(Availability::Available) => HealthAvailability::Available,
            Ok(Availability::NotInstalled) => HealthAvailability::NotInstalled,
            Ok(Availability::UpdateRequired) => HealthAvailability::UpdateRequired,
            Ok(Availability::Restricted) => HealthAvailability::Restricted,
            Ok(Availability::Unsupported) => HealthAvailability::Unsupported,
            Err(err) => {
                log::warn!("health availability unknown: {err}");
                HealthAvailability::Unsupported
            }
        }
    }

    fn open_provider(&self) -> Result<(), HealthError> {
        block_on(self.client()?.open_provider())
            .map_err(Error::from)
            .map_err(health_error)
    }

    fn request_access(&self, kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError> {
        let permissions = kinds
            .iter()
            .map(|kind| Permission::Read(record_kind(*kind)))
            .chain(std::iter::once(Permission::Write(RecordKind::BodyMass)))
            .collect();
        block_on(self.client()?.request_permissions(permissions))
            .map(|statuses| readable(kinds, &statuses))
            .map_err(Error::from)
            .map_err(health_error)
    }

    fn granted(&self, kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError> {
        let permissions = kinds
            .iter()
            .map(|kind| Permission::Read(record_kind(*kind)))
            .collect();
        block_on(self.client()?.permission_status(permissions))
            .map(|statuses| readable(kinds, &statuses))
            .map_err(Error::from)
            .map_err(health_error)
    }

    fn changes(
        &self,
        kind: HealthKind,
        anchor: Option<&[u8]>,
        limit: u32,
    ) -> Result<ChangesPage, HealthError> {
        let client = self.client()?;
        let page = block_on(client.changes(ChangesRequest {
            kind: record_kind(kind),
            anchor: anchor.map(|bytes| SyncAnchor {
                bytes: bytes.to_vec(),
            }),
            since: None,
            limit,
        }))
        .map_err(Error::from)
        .map_err(health_error)?;
        Ok(ChangesPage {
            changes: page
                .changes
                .iter()
                .filter_map(|change| match change {
                    Change::Upserted(upserted) => record(upserted).map(HealthChange::Upserted),
                    Change::Deleted(_) => Some(HealthChange::Deleted),
                })
                .collect(),
            anchor: page.anchor.bytes,
            has_more: page.has_more,
        })
    }

    fn write_weights(&self, records: &[HealthWrite]) -> Result<(), HealthError> {
        let client = self.client()?;
        let records = records
            .iter()
            .map(|write| NewRecord {
                client_id: ClientRecordId::new(write.client_id.clone()),
                client_version: 1,
                recording: RecordingMethod::Manual,
                zone_offset_seconds: Some(write.zone_offset_seconds),
                data: RecordData::BodyMass(MassSample {
                    time: Timestamp::from_unix_millis(write.at_ms),
                    mass: Mass::from_grams(write.grams),
                }),
            })
            .collect();
        block_on(client.write_checked(records))
            .map(drop)
            .map_err(health_error)
    }
}

#[cfg(test)]
mod tests {
    use istmo_health::{Interval, RecordId, SleepStage, SourceApp};

    use super::*;

    fn at(ms: i64) -> Timestamp {
        Timestamp::from_unix_millis(ms)
    }

    fn interval(start: i64, end: i64) -> Interval {
        Interval::new(at(start), at(end)).expect("ordered")
    }

    fn of(data: RecordData) -> Record {
        Record {
            id: RecordId { value: "x".into() },
            source: SourceApp { id: "app".into() },
            own: false,
            client_id: None,
            client_version: None,
            recording: RecordingMethod::Automatic,
            zone_offset_seconds: Some(3_600),
            data,
        }
    }

    #[test]
    fn sleep_counts_only_the_stages_asleep() {
        let session = SleepSession {
            interval: interval(0, 8_000),
            title: None,
            stages: vec![
                SleepStage {
                    interval: interval(0, 1_000),
                    kind: SleepStageKind::Awake,
                },
                SleepStage {
                    interval: interval(1_000, 5_000),
                    kind: SleepStageKind::Deep,
                },
                SleepStage {
                    interval: interval(5_000, 8_000),
                    kind: SleepStageKind::Rem,
                },
            ],
        };
        let read = record(&of(RecordData::Sleep(session.clone()))).expect("sleep");
        assert_eq!(
            read.data,
            HealthData::Sleep {
                start_ms: 0,
                end_ms: 8_000,
                asleep_ms: Some(7_000)
            }
        );
        assert_eq!(read.zone_offset_seconds, Some(3_600));
        let bare = SleepSession {
            stages: Vec::new(),
            ..session
        };
        assert!(matches!(
            record(&of(RecordData::Sleep(bare))).map(|read| read.data),
            Some(HealthData::Sleep {
                asleep_ms: None,
                ..
            })
        ));
    }

    #[test]
    fn records_map_to_the_app_kinds() {
        let mass = record(&of(RecordData::BodyMass(MassSample {
            time: at(10),
            mass: Mass::from_grams(80_500),
        })))
        .expect("mass");
        assert_eq!(
            mass.data,
            HealthData::BodyMass {
                at_ms: 10,
                grams: 80_500
            }
        );
        let flow = record(&of(RecordData::MenstrualFlow(FlowSample {
            time: at(20),
            level: Level::Heavy,
            cycle_start: true,
        })))
        .expect("flow");
        assert_eq!(
            flow.data,
            HealthData::MenstrualFlow {
                at_ms: 20,
                level: FlowLevel::Heavy
            }
        );
        assert_eq!(activity(ActivityType::Yoga), Activity::Other);
        assert_eq!(
            health_error(Error::PermissionDenied(Permission::Read(RecordKind::Sleep))),
            HealthError::Denied
        );
        assert_eq!(
            health_error(Error::AnchorExpired),
            HealthError::AnchorExpired
        );
    }
}
