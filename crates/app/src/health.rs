//! Health data from the platform store (Health Connect, `HealthKit`).
//!
//! Shaped after istmo-health: workouts become sessions (one cardio set),
//! weigh-ins and body fat become measurements, sleep fills the check-in,
//! periods and flow fill cycle tracking. Weigh-ins logged here are written
//! back.
//!
//! Reading is incremental: each kind keeps the platform's change anchor in
//! the device settings. Every import is idempotent: a workout is keyed by
//! its platform id (and matched against copies from other platforms), a
//! measurement by kind, instant and value, a period by its start day, so an
//! expired anchor simply reads everything again.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_core::cardio::CardioActivity;
use myos_core::cycle::{CycleDayLog, Flow, Period, PeriodSource};
use myos_core::exercise::{Exercise, Modality};
use myos_core::import::ActivitySource;
use myos_core::session::SetRecord;
use myos_core::units::{Distance, HeartRate};
use myos_core::volume::DaySpan;
use myos_core::wellbeing::{CheckInSource, DailyCheckIn};
use myos_store::{ActivityOutcome, ExternalActivity, Store};

use crate::Core;
use crate::backend::Backend;
use crate::error::{AppError, PlatformError};
use crate::observe::Observable;

/// Device setting holding the change anchor of every kind.
pub(crate) const ANCHORS_KEY: &str = "health-anchors";
/// Changes read per page.
const PAGE: u32 = 500;
/// Pages read per kind in one import (the rest waits for the next one).
const MAX_PAGES: usize = 40;
/// Days of weigh-ins written back.
const EXPORT_DAYS: i64 = 30;

/// Which platform store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthPlatform {
    /// Apple `HealthKit`.
    HealthKit,
    /// Android Health Connect.
    HealthConnect,
}

/// Whether the store can be used (istmo-health `Availability`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthAvailability {
    /// Ready.
    Available,
    /// The provider app must be installed (Health Connect).
    NotInstalled,
    /// The provider app must be updated.
    UpdateRequired,
    /// No health store on this device (desktop, web).
    Unsupported,
    /// Blocked by device policy or parental controls.
    Restricted,
}

/// Record kinds the app reads (istmo-health `RecordKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HealthKind {
    /// Workouts.
    Workout,
    /// Body weight.
    BodyMass,
    /// Body fat.
    BodyFat,
    /// Sleep sessions.
    Sleep,
    /// Menstrual flow samples.
    MenstrualFlow,
    /// Menstrual periods.
    MenstrualPeriod,
}

impl HealthKind {
    /// Every kind read, in import order.
    pub const ALL: [Self; 6] = [
        Self::Workout,
        Self::BodyMass,
        Self::BodyFat,
        Self::Sleep,
        Self::MenstrualFlow,
        Self::MenstrualPeriod,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::Workout => "workout",
            Self::BodyMass => "mass",
            Self::BodyFat => "fat",
            Self::Sleep => "sleep",
            Self::MenstrualFlow => "flow",
            Self::MenstrualPeriod => "period",
        }
    }

    const fn is_cycle(self) -> bool {
        matches!(self, Self::MenstrualFlow | Self::MenstrualPeriod)
    }
}

/// A workout's sport (istmo-health `ActivityType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Activity {
    /// Running.
    Running,
    /// Walking.
    Walking,
    /// Hiking.
    Hiking,
    /// Cycling.
    Cycling,
    /// Pool swimming.
    PoolSwimming,
    /// Open-water swimming.
    OpenWaterSwimming,
    /// Rowing.
    Rowing,
    /// Elliptical.
    Elliptical,
    /// Stairs.
    StairClimbing,
    /// Strength, weightlifting, calisthenics, HIIT, yoga, other: no sets
    /// to log.
    Other,
}

/// How heavy a flow sample was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowLevel {
    /// Not stated.
    Unspecified,
    /// Light.
    Light,
    /// Medium.
    Medium,
    /// Heavy.
    Heavy,
}

/// What a record holds. Units as istmo-health: grams, millimeters,
/// joules, basis points, Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthData {
    /// A workout.
    Workout {
        /// Sport.
        activity: Activity,
        /// Start.
        start_ms: i64,
        /// End.
        end_ms: i64,
        /// Distance, millimeters.
        distance_mm: Option<u64>,
        /// Average heart rate.
        average_bpm: Option<u16>,
        /// Highest heart rate.
        max_bpm: Option<u16>,
    },
    /// A weigh-in.
    BodyMass {
        /// When.
        at_ms: i64,
        /// Grams.
        grams: u64,
    },
    /// Body fat.
    BodyFat {
        /// When.
        at_ms: i64,
        /// Basis points of body mass.
        basis_points: u16,
    },
    /// A sleep session.
    Sleep {
        /// Start.
        start_ms: i64,
        /// End (wake-up).
        end_ms: i64,
        /// Time asleep (stages that are sleep); `None` without stages.
        asleep_ms: Option<i64>,
    },
    /// A flow sample.
    MenstrualFlow {
        /// When.
        at_ms: i64,
        /// Level.
        level: FlowLevel,
    },
    /// A period.
    MenstrualPeriod {
        /// First day's start.
        start_ms: i64,
        /// Last day's end.
        end_ms: i64,
    },
}

/// A record read from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthRecord {
    /// The platform's id.
    pub id: String,
    /// Written by this app (skipped on import).
    pub own: bool,
    /// The record's UTC offset, seconds, when known.
    pub zone_offset_seconds: Option<i32>,
    /// Contents.
    pub data: HealthData,
}

/// One change of the feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthChange {
    /// Added or changed.
    Upserted(HealthRecord),
    /// Deleted in the store; the user's log keeps its copy.
    Deleted,
}

/// A page of changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangesPage {
    /// Changes, oldest first.
    pub changes: Vec<HealthChange>,
    /// Where the next read resumes.
    pub anchor: Vec<u8>,
    /// More changes wait.
    pub has_more: bool,
}

/// Why the store failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HealthError {
    /// The anchor expired: read from the start.
    #[error("change anchor expired")]
    AnchorExpired,
    /// Read or write permission missing.
    #[error("permission denied")]
    Denied,
    /// No store.
    #[error("health store unavailable")]
    Unavailable,
    /// Anything else.
    #[error("health store failed: {0}")]
    Failed(String),
}

impl From<HealthError> for AppError {
    fn from(error: HealthError) -> Self {
        Self::Platform(match error {
            HealthError::Denied => PlatformError::Denied { service: "health" },
            HealthError::Unavailable => PlatformError::Unavailable { service: "health" },
            HealthError::AnchorExpired | HealthError::Failed(_) => PlatformError::Failed {
                service: "health",
                message: error.to_string(),
            },
        })
    }
}

/// A weigh-in to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthWrite {
    /// Stable id under this app (writing again replaces it).
    pub client_id: String,
    /// When.
    pub at_ms: i64,
    /// Grams.
    pub grams: u64,
    /// The user's UTC offset, seconds.
    pub zone_offset_seconds: i32,
}

/// The platform health store (istmo-health). Blocking.
pub trait HealthSource: Send + Sync {
    /// Which store; `None` on desktop and web.
    fn platform(&self) -> Option<HealthPlatform>;
    /// Whether it can be used.
    fn availability(&self) -> HealthAvailability;
    /// Open the store's app page when it is missing or out of date, its own
    /// settings otherwise.
    fn open_provider(&self) -> Result<(), HealthError>;
    /// Ask to read `kinds` and write weigh-ins; the kinds granted.
    fn request_access(&self, kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError>;
    /// Those of `kinds` the app may read now, without asking.
    fn granted(&self, kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError>;
    /// Changes of `kind` after `anchor` (`None`: from the start).
    fn changes(
        &self,
        kind: HealthKind,
        anchor: Option<&[u8]>,
        limit: u32,
    ) -> Result<ChangesPage, HealthError>;
    /// Write weigh-ins.
    fn write_weights(&self, records: &[HealthWrite]) -> Result<(), HealthError>;
}

/// The store on desktop and web.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoHealth;

impl HealthSource for NoHealth {
    fn platform(&self) -> Option<HealthPlatform> {
        None
    }
    fn availability(&self) -> HealthAvailability {
        HealthAvailability::Unsupported
    }
    fn open_provider(&self) -> Result<(), HealthError> {
        Err(HealthError::Unavailable)
    }
    fn request_access(&self, _kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError> {
        Err(HealthError::Unavailable)
    }
    fn granted(&self, _kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError> {
        Ok(Vec::new())
    }
    fn changes(
        &self,
        _kind: HealthKind,
        _anchor: Option<&[u8]>,
        _limit: u32,
    ) -> Result<ChangesPage, HealthError> {
        Err(HealthError::Unavailable)
    }
    fn write_weights(&self, _records: &[HealthWrite]) -> Result<(), HealthError> {
        Err(HealthError::Unavailable)
    }
}

/// What an import did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImportSummary {
    /// Workouts logged as new sessions.
    pub sessions: u32,
    /// Measurements recorded.
    pub measurements: u32,
    /// Nights whose sleep filled a check-in.
    pub nights: u32,
    /// Periods and flow days recorded.
    pub cycle_days: u32,
    /// Records already known (other copies, earlier imports).
    pub duplicates: u32,
    /// Records with nothing to log (strength workouts, no matching
    /// exercise, cycle tracking off, written by this app).
    pub skipped: u32,
}

/// Health use cases.
#[derive(Debug)]
pub struct Health<B> {
    core: Arc<Core<B>>,
}

fn decode_anchors(text: &str) -> BTreeMap<String, Vec<u8>> {
    text.split(';')
        .filter_map(|part| part.split_once('='))
        .filter_map(|(key, hex)| {
            if hex.len() % 2 != 0 || !hex.is_ascii() {
                return None;
            }
            let bytes: Option<Vec<u8>> = hex
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| {
                    std::str::from_utf8(pair)
                        .ok()
                        .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                })
                .collect();
            bytes.map(|bytes| (key.to_owned(), bytes))
        })
        .collect()
}

fn encode_anchors(anchors: &BTreeMap<String, Vec<u8>>) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for (key, bytes) in anchors {
        if !text.is_empty() {
            text.push(';');
        }
        text.push_str(key);
        text.push('=');
        for byte in bytes {
            let _infallible = write!(text, "{byte:02x}");
        }
    }
    text
}

/// The catalog exercise a workout is logged as.
fn exercise_for<'a>(
    activity: Activity,
    catalog: impl IntoIterator<Item = &'a Exercise>,
) -> Option<&'a Exercise> {
    let (modality, cardio) = match activity {
        Activity::Running => (Modality::Cardio, Some(CardioActivity::Running)),
        Activity::Walking => (Modality::Cardio, Some(CardioActivity::Walking)),
        Activity::Hiking => (Modality::Cardio, Some(CardioActivity::Hiking)),
        Activity::Cycling => (Modality::Cardio, Some(CardioActivity::Cycling)),
        Activity::Rowing => (Modality::Cardio, Some(CardioActivity::Rowing)),
        Activity::Elliptical => (Modality::Cardio, Some(CardioActivity::Elliptical)),
        Activity::StairClimbing => (Modality::Cardio, Some(CardioActivity::StairClimbing)),
        Activity::PoolSwimming | Activity::OpenWaterSwimming => (Modality::Swimming, None),
        Activity::Other => return None,
    };
    catalog
        .into_iter()
        .filter(|exercise| {
            exercise.modality == modality && (cardio.is_none() || exercise.activity == cardio)
        })
        .min_by_key(|exercise| exercise.id.uuid())
}

/// The record's day and offset (minutes), from its own offset or the
/// user's.
fn local_day(at_ms: i64, record_offset: Option<i32>, user_offset_min: i16) -> Option<(Date, i16)> {
    let offset_min = record_offset
        .and_then(|seconds| i16::try_from(seconds / 60).ok())
        .unwrap_or(user_offset_min);
    let offset = jiff::tz::Offset::from_seconds(i32::from(offset_min) * 60).ok()?;
    let instant = Timestamp::from_millisecond(at_ms).ok()?;
    Some((offset.to_datetime(instant).date(), offset_min))
}

const fn flow(level: FlowLevel) -> Option<Flow> {
    match level {
        FlowLevel::Light => Some(Flow::Light),
        FlowLevel::Medium => Some(Flow::Medium),
        FlowLevel::Heavy => Some(Flow::Heavy),
        FlowLevel::Unspecified => None,
    }
}

/// Importing one record into the store.
pub(crate) struct Importer<'a> {
    pub(crate) store: &'a mut Store,
    pub(crate) catalog: &'a myos_store::catalog::Catalog,
    pub(crate) source: ActivitySource,
    pub(crate) measurement_source: MeasurementSource,
    pub(crate) user_offset_min: i16,
    pub(crate) cycle: bool,
    pub(crate) summary: &'a mut ImportSummary,
}

impl Importer<'_> {
    pub(crate) fn record(&mut self, record: &HealthRecord) -> Result<(), myos_store::Error> {
        if record.own {
            self.summary.skipped += 1;
            return Ok(());
        }
        let zone = record.zone_offset_seconds;
        match &record.data {
            HealthData::Workout {
                activity,
                start_ms,
                end_ms,
                distance_mm,
                average_bpm,
                max_bpm,
            } => self.workout(
                &record.id,
                *activity,
                (*start_ms, *end_ms),
                *distance_mm,
                (*average_bpm, *max_bpm),
                zone,
            ),
            HealthData::BodyMass { at_ms, grams } => {
                let value = i64::try_from(*grams).unwrap_or(i64::MAX);
                self.measurement(
                    MeasurementKind::Weight,
                    MeasurementMethod::Scale,
                    *at_ms,
                    value,
                    zone,
                )
            }
            HealthData::BodyFat {
                at_ms,
                basis_points,
            } => self.measurement(
                MeasurementKind::BodyFat,
                MeasurementMethod::Bioimpedance,
                *at_ms,
                i64::from(*basis_points),
                zone,
            ),
            HealthData::Sleep {
                start_ms,
                end_ms,
                asleep_ms,
            } => self.sleep(*end_ms, asleep_ms.unwrap_or(end_ms - start_ms), zone),
            HealthData::MenstrualFlow { at_ms, level } => self.flow(*at_ms, *level, zone),
            HealthData::MenstrualPeriod { start_ms, end_ms } => {
                self.period(&record.id, *start_ms, *end_ms, zone)
            }
        }
    }

    fn workout(
        &mut self,
        id: &str,
        activity: Activity,
        (start_ms, end_ms): (i64, i64),
        distance_mm: Option<u64>,
        (average, max): (Option<u16>, Option<u16>),
        zone: Option<i32>,
    ) -> Result<(), myos_store::Error> {
        let Some(exercise) = exercise_for(activity, self.catalog.active()) else {
            self.summary.skipped += 1;
            return Ok(());
        };
        let (Some((day, offset)), Ok(started_at), Ok(ended_at)) = (
            local_day(start_ms, zone, self.user_offset_min),
            Timestamp::from_millisecond(start_ms),
            Timestamp::from_millisecond(end_ms),
        ) else {
            self.summary.skipped += 1;
            return Ok(());
        };
        let seconds = u64::try_from((end_ms - start_ms) / 1000).unwrap_or(0);
        let mut set = SetRecord::new(exercise.id).with_duration(Duration::from_secs(seconds));
        if let Some(meters) = distance_mm.and_then(|mm| u32::try_from(mm / 1000).ok()) {
            set = set.with_distance(Distance::from_meters(meters));
        }
        if let Some(rate) = average.and_then(HeartRate::from_bpm) {
            set = set.with_heart_rate(rate);
        }
        set.max_heart_rate = max.and_then(HeartRate::from_bpm);
        let outcome = self.store.record_external_activity(&ExternalActivity {
            source: self.source,
            external_id: id.to_owned(),
            started_at,
            ended_at,
            day,
            tz_offset_min: offset,
            sets: vec![set],
        })?;
        match outcome {
            ActivityOutcome::Created(_) => self.summary.sessions += 1,
            ActivityOutcome::AlreadyRecorded(_) | ActivityOutcome::SameAs(_) => {
                self.summary.duplicates += 1;
            }
        }
        Ok(())
    }

    fn measurement(
        &mut self,
        kind: MeasurementKind,
        method: MeasurementMethod,
        at_ms: i64,
        value: i64,
        zone: Option<i32>,
    ) -> Result<(), myos_store::Error> {
        let (Some((day, offset)), Ok(measured_at)) = (
            local_day(at_ms, zone, self.user_offset_min),
            Timestamp::from_millisecond(at_ms),
        ) else {
            self.summary.skipped += 1;
            return Ok(());
        };
        let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
        let known = self
            .store
            .measurements(kind, span)?
            .measurements
            .iter()
            .any(|(_, existing)| existing.measured_at == measured_at && existing.value == value);
        if known {
            self.summary.duplicates += 1;
            return Ok(());
        }
        let measurement = BodyMeasurement {
            kind,
            side: None,
            method,
            value,
            measured_at,
            day,
            source: self.measurement_source,
            note: None,
        };
        if measurement.validate().is_err() {
            self.summary.skipped += 1;
            return Ok(());
        }
        self.store.record_measurement(&measurement, offset)?;
        self.summary.measurements += 1;
        Ok(())
    }

    fn sleep(
        &mut self,
        end_ms: i64,
        asleep_ms: i64,
        zone: Option<i32>,
    ) -> Result<(), myos_store::Error> {
        let Some((day, _)) = local_day(end_ms, zone, self.user_offset_min) else {
            self.summary.skipped += 1;
            return Ok(());
        };
        let asleep = Duration::from_millis(u64::try_from(asleep_ms).unwrap_or(0));
        let mut check_in = self.store.check_in(day)?.unwrap_or(DailyCheckIn {
            day,
            energy: None,
            mood: None,
            stress: None,
            soreness: None,
            sleep_quality: None,
            sleep: None,
            source: CheckInSource::Wearable,
            note: None,
        });
        if check_in.sleep.is_some() {
            self.summary.duplicates += 1;
            return Ok(());
        }
        check_in.sleep = Some(asleep);
        self.store.set_check_in(&check_in)?;
        self.summary.nights += 1;
        Ok(())
    }

    fn flow(
        &mut self,
        at_ms: i64,
        level: FlowLevel,
        zone: Option<i32>,
    ) -> Result<(), myos_store::Error> {
        let (Some((day, _)), Some(flow), true) = (
            local_day(at_ms, zone, self.user_offset_min),
            flow(level),
            self.cycle,
        ) else {
            self.summary.skipped += 1;
            return Ok(());
        };
        let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
        let mut log = self
            .store
            .cycle_days(span)?
            .rows
            .into_iter()
            .next()
            .unwrap_or_else(|| CycleDayLog::new(day));
        if log.flow.is_some() {
            self.summary.duplicates += 1;
            return Ok(());
        }
        log.flow = Some(flow);
        self.store.set_cycle_day(&log)?;
        self.summary.cycle_days += 1;
        Ok(())
    }

    fn period(
        &mut self,
        id: &str,
        start_ms: i64,
        end_ms: i64,
        zone: Option<i32>,
    ) -> Result<(), myos_store::Error> {
        let (Some((start, _)), Some((end, _)), true) = (
            local_day(start_ms, zone, self.user_offset_min),
            local_day(end_ms, zone, self.user_offset_min),
            self.cycle,
        ) else {
            self.summary.skipped += 1;
            return Ok(());
        };
        if self
            .store
            .periods()?
            .rows
            .iter()
            .any(|period| period.start == start)
        {
            self.summary.duplicates += 1;
            return Ok(());
        }
        let period = Period {
            start,
            end: Some(end.max(start)),
            source: PeriodSource::Import,
            external_ref: Some(id.chars().take(120).collect()),
            note: None,
        };
        if period.validate().is_err() {
            self.summary.skipped += 1;
            return Ok(());
        }
        self.store.record_period(&period)?;
        self.summary.cycle_days += 1;
        Ok(())
    }
}

impl<B: Backend> Health<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Whether the store can be used.
    #[must_use]
    pub fn availability(&self) -> HealthAvailability {
        self.core.platform.health.availability()
    }

    /// Open where the store is installed or updated, or its settings when
    /// it is there.
    pub fn open_provider(&self) -> Result<(), AppError> {
        Ok(self.core.platform.health.open_provider()?)
    }

    /// Ask for access and import what is there. Granting part of it is
    /// enough; granting nothing is [`PlatformError::Denied`].
    pub fn connect(&self) -> Result<ImportSummary, AppError> {
        let granted = self
            .core
            .platform
            .health
            .request_access(&self.wanted_kinds()?)?;
        if granted.is_empty() {
            return Err(HealthError::Denied.into());
        }
        self.import()
    }

    /// Whether the store was imported from on this device and still lets
    /// the app read something. Asks the store: call it off the UI thread.
    pub fn connected(&self) -> Result<bool, AppError> {
        let imported = self
            .core
            .platform
            .settings
            .get(ANCHORS_KEY)?
            .is_some_and(|anchors| !anchors.is_empty());
        if !imported || self.availability() != HealthAvailability::Available {
            return Ok(false);
        }
        let kinds = self.wanted_kinds()?;
        Ok(!self.core.platform.health.granted(&kinds)?.is_empty())
    }

    /// Look at [`Self::connected`] on a worker thread and put it in `slot`.
    /// A store that cannot be read counts as not connected. Needs no
    /// account.
    pub fn check_connected(&self, slot: &Observable<bool>) {
        let slot = slot.clone();
        self.core.spawn("myos-health", move |core| {
            let connected = Self::new(Arc::clone(core)).connected();
            slot.set(connected.unwrap_or_else(|err| {
                log::warn!("health connection not read: {err}");
                false
            }));
        });
    }

    /// What the app reads (cycle kinds only when cycle tracking is on).
    fn wanted_kinds(&self) -> Result<Vec<HealthKind>, AppError> {
        let cycle = self.cycle_on()?;
        Ok(HealthKind::ALL
            .into_iter()
            .filter(|kind| cycle || !kind.is_cycle())
            .collect())
    }

    fn cycle_on(&self) -> Result<bool, AppError> {
        Ok(self
            .core
            .db
            .read("read cycle availability", Store::cycle_unavailable)?
            .is_none())
    }

    /// Read what changed since the last import and log it.
    pub fn import(&self) -> Result<ImportSummary, AppError> {
        let health = &self.core.platform.health;
        let Some(platform) = health.platform() else {
            return Err(PlatformError::Unavailable { service: "health" }.into());
        };
        let (source, measurement_source) = match platform {
            HealthPlatform::HealthKit => (ActivitySource::HealthKit, MeasurementSource::HealthKit),
            HealthPlatform::HealthConnect => (
                ActivitySource::HealthConnect,
                MeasurementSource::HealthConnect,
            ),
        };
        let settings = &self.core.platform.settings;
        let mut anchors = decode_anchors(&settings.get(ANCHORS_KEY)?.unwrap_or_default());
        let cycle = self.cycle_on()?;
        let user_offset_min = self.core.clock().offset_min();
        let mut summary = ImportSummary::default();
        for kind in HealthKind::ALL {
            if kind.is_cycle() && !cycle {
                continue;
            }
            for _ in 0..MAX_PAGES {
                let anchor = anchors.get(kind.key()).cloned();
                let page = match health.changes(kind, anchor.as_deref(), PAGE) {
                    Ok(page) => page,
                    Err(HealthError::AnchorExpired) if anchor.is_some() => {
                        anchors.remove(kind.key());
                        continue;
                    }
                    Err(HealthError::Denied) => break,
                    Err(error) => return Err(error.into()),
                };
                self.core.db.write("import health data", |store| {
                    let catalog = store.catalog()?;
                    let mut importer = Importer {
                        store,
                        catalog: &catalog,
                        source,
                        measurement_source,
                        user_offset_min,
                        cycle,
                        summary: &mut summary,
                    };
                    for change in &page.changes {
                        match change {
                            HealthChange::Upserted(record) => importer.record(record)?,
                            HealthChange::Deleted => importer.summary.skipped += 1,
                        }
                    }
                    Ok(())
                })?;
                anchors.insert(kind.key().to_owned(), page.anchor);
                settings.set(ANCHORS_KEY, &encode_anchors(&anchors))?;
                if !page.has_more {
                    break;
                }
            }
        }
        Ok(summary)
    }

    /// Write the weigh-ins logged by hand in the last 30 days (idempotent:
    /// each keeps its id under the app).
    pub fn export_weights(&self) -> Result<u32, AppError> {
        let today = self.core.clock().today();
        let first = today
            .checked_sub(jiff::Span::new().days(EXPORT_DAYS))
            .unwrap_or(today);
        let offset = i32::from(self.core.clock().offset_min()) * 60;
        let records: Vec<HealthWrite> = self.core.db.read("read weigh-ins", |store| {
            let span = DaySpan::new(first, today).ok_or(myos_store::Error::OutOfRange("span"))?;
            Ok(store
                .measurements(MeasurementKind::Weight, span)?
                .measurements
                .into_iter()
                .filter(|(_, measurement)| measurement.source == MeasurementSource::Manual)
                .filter_map(|(id, measurement)| {
                    Some(HealthWrite {
                        client_id: format!("myos-weight-{}", id.uuid()),
                        at_ms: measurement.measured_at.as_millisecond(),
                        grams: u64::try_from(measurement.value).ok()?,
                        zone_offset_seconds: offset,
                    })
                })
                .collect())
        })?;
        if !records.is_empty() {
            self.core.platform.health.write_weights(&records)?;
        }
        Ok(u32::try_from(records.len()).unwrap_or(u32::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_round_trip() {
        let mut anchors = BTreeMap::new();
        anchors.insert("workout".to_owned(), vec![0, 255, 16]);
        anchors.insert("mass".to_owned(), Vec::new());
        let text = encode_anchors(&anchors);
        assert_eq!(decode_anchors(&text), anchors);
        assert!(decode_anchors("bad=zz").is_empty());
    }

    #[test]
    fn days_follow_the_record_offset() {
        // 2027-01-01T23:30Z is already the 2nd at UTC+1.
        let at = 1_798_846_200_000;
        assert_eq!(
            local_day(at, Some(3600), 0).map(|(day, _)| day),
            Some(jiff::civil::date(2027, 1, 2))
        );
        assert_eq!(
            local_day(at, None, 0),
            Some((jiff::civil::date(2027, 1, 1), 0))
        );
    }
}
