//! `derived.db`: caches recomputed from `user.db`, never synced.
//!
//! The file is attached with the same key (explicit `KEY`, its own salt). A
//! cache that cannot be opened or has another schema is dropped and rebuilt:
//! nothing in it is a source of truth. Refresh is incremental on
//! `user.db`'s `local_seq` watermark and fully rebuilds when the load model
//! or the catalog version changes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use jiff::civil::Date;
use myos_core::cardio::HeartRateReference;
use myos_core::code::Code;
use myos_core::cycle::{CycleRules, context_on};
use myos_core::exercise::{Exercise, ExerciseId, ExerciseLookup};
use myos_core::id::Id;
use myos_core::load::{LoadModel, SetEquivalents, Skipped};
use myos_core::muscle::Muscle;
use myos_core::profile::Sex;
use myos_core::projection::{TrendModel, TrendPoint, WeightSample};
use myos_core::records::{Record, RecordKey, RecordKind, RecordModel, RecordSet, current};
use myos_core::session::{Session, SessionId, SetId, SetRecord, Side};
use myos_core::strength::{OneRepMax, OneRepMaxFormula};
use myos_core::volume::{
    DaySpan, MuscleVolume, ReferenceLookup, SideVolume, SkipReason, VolumeReport, WithHeartRate,
};
use myos_core::wellbeing::{AvailabilityModel, Capacity, DayAvailability};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use uuid::Uuid;

use crate::convert::{day_from_number, day_number};
use crate::{CachedRow as _, Error, KeySource, Store};

/// Bump when the cache layout changes: the cache is then rebuilt.
const SCHEMA: i64 = 4;

const SCHEMA_SQL: &str = "
CREATE TABLE derived.derived_meta (
  key   TEXT PRIMARY KEY,
  value INTEGER NOT NULL
) STRICT;
CREATE TABLE derived.e1rm (
  exercise_id BLOB NOT NULL,
  day         INTEGER NOT NULL,
  formula     INTEGER NOT NULL,
  value_g     INTEGER NOT NULL,
  session_id  BLOB NOT NULL,      -- session that produced the best estimate
  flags       INTEGER NOT NULL,
  PRIMARY KEY (exercise_id, day, formula)
) STRICT, WITHOUT ROWID;
CREATE INDEX derived.e1rm_day ON e1rm (day);
CREATE TABLE derived.week_volume (
  week_day    INTEGER NOT NULL,
  model       INTEGER NOT NULL,
  muscle      INTEGER NOT NULL,
  left_milli  INTEGER NOT NULL,
  right_milli INTEGER NOT NULL,
  est_left_milli  INTEGER NOT NULL,  -- estimated part (cardio, swimming)
  est_right_milli INTEGER NOT NULL,
  PRIMARY KEY (week_day, model, muscle)
) STRICT, WITHOUT ROWID;
CREATE TABLE derived.week_summary (
  week_day          INTEGER NOT NULL,
  model             INTEGER NOT NULL,
  counted           INTEGER NOT NULL,
  estimated         INTEGER NOT NULL,
  effort_assumed    INTEGER NOT NULL,
  intensity_unknown INTEGER NOT NULL,
  pace_assumed      INTEGER NOT NULL,
  stroke_assumed    INTEGER NOT NULL,
  hr_max_assumed    INTEGER NOT NULL,  -- intensity from an age-predicted HRmax
  skipped_warmup    INTEGER NOT NULL,
  skipped_cardio    INTEGER NOT NULL,
  skipped_swimming  INTEGER NOT NULL,
  skipped_no_volume INTEGER NOT NULL,
  unknown_exercise  INTEGER NOT NULL,
  PRIMARY KEY (week_day, model)
) STRICT, WITHOUT ROWID;
CREATE TABLE derived.record_progress (   -- every improvement, in training order
  exercise_id BLOB NOT NULL,
  kind        INTEGER NOT NULL,         -- RecordKind
  side        INTEGER NOT NULL,         -- Side
  key         INTEGER NOT NULL,         -- reps, grams or band by kind; 0 none
  model       INTEGER NOT NULL,         -- RecordModel
  value       INTEGER NOT NULL,
  set_id      BLOB NOT NULL,
  session_id  BLOB NOT NULL,
  day         INTEGER NOT NULL,
  estimated   INTEGER NOT NULL,
  PRIMARY KEY (exercise_id, kind, side, key, model, day, set_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX derived.record_progress_session ON record_progress (session_id);
CREATE TABLE derived.personal_record (   -- current record per key
  exercise_id BLOB NOT NULL,
  kind        INTEGER NOT NULL,
  side        INTEGER NOT NULL,
  key         INTEGER NOT NULL,
  model       INTEGER NOT NULL,
  value       INTEGER NOT NULL,
  set_id      BLOB NOT NULL,
  session_id  BLOB NOT NULL,
  day         INTEGER NOT NULL,
  estimated   INTEGER NOT NULL,
  PRIMARY KEY (exercise_id, kind, side, key, model)
) STRICT, WITHOUT ROWID;
CREATE TABLE derived.day_availability (
  day      INTEGER PRIMARY KEY,
  model    INTEGER NOT NULL,             -- AvailabilityModel
  capacity INTEGER NOT NULL,             -- Capacity
  reasons  INTEGER NOT NULL              -- CapacityReason bits (code - 1)
) STRICT, WITHOUT ROWID;
CREATE TABLE derived.cycle_index (
  day          INTEGER PRIMARY KEY,
  start_day    INTEGER NOT NULL,         -- start of the period opening the cycle
  cycle_day    INTEGER NOT NULL,         -- 1 = first day of that period
  context_from INTEGER                   -- from_day of the context in force
) STRICT, WITHOUT ROWID;
CREATE TABLE derived.weight_trend (
  day      INTEGER PRIMARY KEY,
  model    INTEGER NOT NULL,             -- TrendModel
  weight_g INTEGER NOT NULL,             -- mean of the day's weigh-ins
  trend_g  INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
";

const TABLES: [&str; 9] = [
    "week_summary",
    "week_volume",
    "e1rm",
    "record_progress",
    "personal_record",
    "day_availability",
    "cycle_index",
    "weight_trend",
    "derived_meta",
];

/// Days after the last period start the cycle index covers.
const CYCLE_INDEX_AHEAD: i64 = 60;

/// 1RM formula behind cached estimates; another one rebuilds the cache.
const FORMULA: OneRepMaxFormula = OneRepMaxFormula::EpleyRirV1;

/// `e1rm.flags` bit: no effort rating, RIR 0 assumed.
const FLAG_EFFORT_ASSUMED: i64 = 1;

/// What a refresh did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RefreshStats {
    /// Everything was recomputed (first run, model or catalog change).
    pub full: bool,
    /// Days whose 1RM estimates were recomputed.
    pub days: u32,
    /// Weeks whose volume was recomputed.
    pub weeks: u32,
}

/// Attach (creating or rebuilding) the derived cache.
pub(crate) fn attach(conn: &Connection, path: &Path, key: KeySource<'_>) -> Result<(), Error> {
    let location = path.to_str().ok_or(Error::OutOfRange("derived path"))?;
    if attach_once(conn, location, key)? {
        return Ok(());
    }
    // Unreadable (lost key, corruption): the cache is disposable.
    if location != ":memory:" {
        for suffix in ["", "-wal", "-shm"] {
            match std::fs::remove_file(format!("{location}{suffix}")) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(Error::OutOfRange("derived cache file")),
            }
        }
    }
    if attach_once(conn, location, key)? {
        Ok(())
    } else {
        Err(Error::DerivedUnreadable)
    }
}

/// Attach and prepare the schema; `false` when the file cannot be read with
/// `key`.
fn attach_once(conn: &Connection, location: &str, key: KeySource<'_>) -> Result<bool, Error> {
    // Path and key are bound: no key text in the SQL statement.
    let secret = key.attach_value();
    match conn.execute(
        "ATTACH DATABASE ?1 AS derived KEY ?2",
        [location, secret.as_str()],
    ) {
        Ok(_) => {}
        // Garbage in the file can fail the attach itself.
        Err(err) if err.sqlite_error_code() == Some(ErrorCode::NotADatabase) => return Ok(false),
        Err(err) => return Err(err.into()),
    }
    let tables = conn.query_row("SELECT count(*) FROM derived.sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    });
    let tables = match tables {
        Ok(tables) => tables,
        Err(err) if err.sqlite_error_code() == Some(ErrorCode::NotADatabase) => {
            conn.execute_batch("DETACH DATABASE derived")?;
            return Ok(false);
        }
        Err(err) => return Err(err.into()),
    };
    if location != ":memory:" {
        conn.query_row("PRAGMA derived.journal_mode = WAL", [], |row| {
            row.get::<_, String>(0)
        })?;
    }
    let schema: Option<i64> = if tables == 0 {
        None
    } else {
        conn.query_row(
            "SELECT value FROM derived.derived_meta WHERE key = 'schema'",
            [],
            |row| row.get(0),
        )
        .optional()
        .unwrap_or(None)
    };
    if schema != Some(SCHEMA) {
        for table in TABLES {
            conn.execute_batch(&format!("DROP TABLE IF EXISTS derived.{table}"))?;
        }
        conn.execute_batch(SCHEMA_SQL)?;
        conn.execute(
            "INSERT INTO derived.derived_meta (key, value) VALUES ('schema', ?1)",
            [SCHEMA],
        )?;
    }
    Ok(true)
}

/// Catalog first, then the user's exercises (deleted ones too: history still
/// points at them).
pub(crate) struct Layered<'a, C: ?Sized> {
    pub(crate) catalog: &'a C,
    pub(crate) custom: HashMap<ExerciseId, Exercise>,
}

impl<C: ExerciseLookup + ?Sized> ExerciseLookup for Layered<'_, C> {
    fn exercise(&self, id: ExerciseId) -> Option<&Exercise> {
        self.custom.get(&id).or_else(|| self.catalog.exercise(id))
    }
}

/// Best estimate per exercise seen so far.
#[derive(Default)]
struct RunningBest(HashMap<ExerciseId, OneRepMax>);

impl RunningBest {
    fn offer(&mut self, exercise: ExerciseId, mut estimate: OneRepMax) {
        // Same precision as cached estimates: incremental and full refreshes
        // agree at intensity thresholds.
        estimate.kg = kilograms(grams(estimate.kg));
        self.0
            .entry(exercise)
            .and_modify(|best| {
                if estimate.kg > best.kg {
                    *best = estimate;
                }
            })
            .or_insert(estimate);
    }
}

impl ReferenceLookup for RunningBest {
    fn reference(&self, exercise: ExerciseId) -> Option<OneRepMax> {
        self.0.get(&exercise).copied()
    }
}

/// One cached estimate: `(exercise, day, estimate, session)`.
type DayEstimate = (ExerciseId, i64, OneRepMax, Uuid);

fn grams(kg: f64) -> i64 {
    // Estimates stay far below i64::MAX grams.
    #[expect(clippy::cast_possible_truncation, reason = "bounded domain values")]
    let grams = (kg * 1_000.0).round() as i64;
    grams
}

fn kilograms(grams: i64) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "bounded domain values")]
    let kg = grams as f64 / 1_000.0;
    kg
}

/// One number for the inputs of the heart-rate reading: a change in any of
/// them rebuilds the cache.
fn heart_fingerprint(heart: HeartRateReference) -> i64 {
    let year = heart.birth_year.map_or(0, |year| i64::from(year) + 1);
    let bpm =
        |rate: Option<myos_core::units::HeartRate>| rate.map_or(0, |rate| i64::from(rate.bpm()));
    (year << 32) | (bpm(heart.max) << 16) | bpm(heart.rest)
}

/// One `week_summary` row.
fn insert_summary(
    tx: &rusqlite::Transaction<'_>,
    week_day: i64,
    model: LoadModel,
    report: &VolumeReport,
) -> Result<(), Error> {
    let skipped = |reason| report.skipped.get(&reason).copied().unwrap_or(0);
    tx.execute(
        "INSERT INTO derived.week_summary
               (week_day, model, counted, estimated, effort_assumed, intensity_unknown,
                pace_assumed, stroke_assumed, hr_max_assumed, skipped_warmup,
                skipped_cardio, skipped_swimming, skipped_no_volume, unknown_exercise)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            week_day,
            model.code(),
            report.counted_sets,
            report.estimated_sets,
            report.effort_assumed_sets,
            report.intensity_unknown_sets,
            report.pace_assumed_sets,
            report.stroke_assumed_sets,
            report.heart_rate_max_assumed_sets,
            skipped(SkipReason::Load(Skipped::Warmup)),
            skipped(SkipReason::Load(Skipped::Cardio)),
            skipped(SkipReason::Load(Skipped::Swimming)),
            skipped(SkipReason::Load(Skipped::NoVolume)),
            skipped(SkipReason::UnknownExercise),
        ],
    )?;
    Ok(())
}

/// Versions of the models behind the caches refreshed whole on every
/// change: a new version rebuilds everything.
fn model_versions() -> [(&'static str, i64); 4] {
    [
        ("records", i64::from(RecordModel::default().code())),
        (
            "availability",
            i64::from(AvailabilityModel::default().code()),
        ),
        ("cycle", i64::from(CycleRules::default().code())),
        ("trend", i64::from(TrendModel::default().code())),
    ]
}

/// `(day, start_day, cycle_day, context_from)`, stored day numbers.
type CycleIndexRow = (i64, i64, i64, Option<i64>);

/// Caches recomputed whole on every refresh (one row per day at most).
struct SideCaches {
    availability: Vec<DayAvailability>,
    cycle: Vec<CycleIndexRow>,
    trend: Vec<TrendPoint>,
}

fn meta(conn: &Connection, key: &str) -> Result<Option<i64>, Error> {
    Ok(conn
        .cached_row(
            "SELECT value FROM derived.derived_meta WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?)
}

impl Store {
    /// Bring the derived cache up to date with `user.db`. `catalog` resolves
    /// catalog exercises (the user's own come from the store) and
    /// `catalog_version` identifies it: a different version rebuilds
    /// everything.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] (`"catalog"`) when `catalog_version` is 0 (no
    /// catalog attached) while the cache was built with a catalog: a
    /// connection that lost its catalog would otherwise rebuild every week
    /// with unknown exercises.
    pub fn refresh_derived(
        &mut self,
        catalog: &(impl ExerciseLookup + ?Sized),
        catalog_version: u32,
    ) -> Result<RefreshStats, Error> {
        let model = LoadModel::default();
        let heart = self.profile()?.heart_rate();
        let week_start = self.week_start()?;
        let conn = self.conn();
        if catalog_version == 0 && meta(conn, "catalog")?.is_some_and(|built| built != 0) {
            return Err(Error::NotFound("catalog"));
        }
        let current: i64 =
            conn.cached_row("SELECT local_seq FROM sync_state WHERE k = 1", [], |row| {
                row.get(0)
            })?;
        let watermark = meta(conn, "watermark")?;
        let versions = model_versions();
        let mut full = watermark.is_none()
            || meta(conn, "model")? != Some(i64::from(model.code()))
            || meta(conn, "catalog")? != Some(i64::from(catalog_version))
            || meta(conn, "formula")? != Some(i64::from(FORMULA.code()))
            || meta(conn, "heart")? != Some(heart_fingerprint(heart))
            // Weeks are keyed by their first day: another start day rebuilds
            // every week.
            || meta(conn, "week_start")? != Some(i64::from(week_start.to_monday_one_offset()));
        for (key, version) in versions {
            full |= meta(conn, key)? != Some(version);
        }
        let since = if full { -1 } else { watermark.unwrap_or(-1) };
        if !full && since >= current {
            return Ok(RefreshStats::default());
        }

        let days = self.touched_days(since)?;
        let layered = Layered {
            catalog,
            custom: self
                .custom_exercises(true)?
                .into_iter()
                .map(|custom| (custom.exercise.id, custom.exercise))
                .collect(),
        };
        let estimates = self.day_estimates(&days)?;
        let weeks = match days.first() {
            Some(&earliest) => {
                self.recompute_weeks(earliest, &days, &estimates, &layered, model, heart)?
            }
            None => Vec::new(),
        };
        let stats = RefreshStats {
            full,
            days: u32::try_from(days.len()).unwrap_or(u32::MAX),
            weeks: u32::try_from(weeks.len()).unwrap_or(u32::MAX),
        };
        let mut meta = vec![
            ("watermark", current),
            ("model", i64::from(model.code())),
            ("catalog", i64::from(catalog_version)),
            ("formula", i64::from(FORMULA.code())),
            ("heart", heart_fingerprint(heart)),
            ("week_start", i64::from(week_start.to_monday_one_offset())),
        ];
        meta.extend(versions);
        let records = self.compute_records(&layered)?;
        let side = SideCaches {
            availability: self.compute_availability()?,
            cycle: self.compute_cycle_index()?,
            trend: self.compute_weight_trend()?,
        };
        self.write_cache(full, &days, &estimates, &weeks, model, &meta)?;
        self.write_side_caches(&records, &side)?;
        Ok(stats)
    }

    /// Days touched after `since`: changed sets and sessions, and every day
    /// using a user exercise that changed.
    fn touched_days(&self, since: i64) -> Result<BTreeSet<i64>, Error> {
        let mut days = BTreeSet::new();
        for sql in [
            // Tombstones hold no day: deleting a row records the day it
            // was on in `derived_touched_day`.
            "SELECT day FROM set_entry WHERE local_seq > ?1 AND deleted_at IS NULL",
            "SELECT day FROM workout_session WHERE local_seq > ?1 AND deleted_at IS NULL",
            "SELECT s.day FROM set_entry s JOIN custom_exercise c ON c.id = s.exercise_id
             WHERE c.local_seq > ?1 AND s.deleted_at IS NULL",
            // Days a synced row moved away from.
            "SELECT day FROM derived_touched_day WHERE ?1 = ?1",
        ] {
            let mut statement = self.conn().prepare_cached(sql)?;
            let rows = statement.query_map([since], |row| row.get::<_, i64>(0))?;
            for day in rows {
                days.insert(day?);
            }
        }
        Ok(days)
    }

    /// Best 1RM estimate per exercise on each of `days`.
    fn day_estimates(&self, days: &BTreeSet<i64>) -> Result<Vec<DayEstimate>, Error> {
        let mut estimates = Vec::new();
        for &day in days {
            let date = day_from_number(day)?;
            let read =
                self.sessions_in(DaySpan::new(date, date).ok_or(Error::OutOfRange("day"))?)?;
            let mut best: BTreeMap<ExerciseId, (OneRepMax, Uuid)> = BTreeMap::new();
            for session in &read.sessions {
                for set in &session.sets {
                    if let Some(estimate) = OneRepMax::estimate(set) {
                        let entry = best
                            .entry(set.exercise)
                            .or_insert_with(|| (estimate, session.id.uuid()));
                        if estimate.kg > entry.0.kg {
                            *entry = (estimate, session.id.uuid());
                        }
                    }
                }
            }
            estimates.extend(
                best.into_iter()
                    .map(|(exercise, (estimate, session))| (exercise, day, estimate, session)),
            );
        }
        Ok(estimates)
    }

    /// Best estimates logged before `first_week_day`, from the cache except
    /// days being recomputed, plus the fresh estimates of those days.
    fn references_before(
        &self,
        first_week_day: i64,
        days: &BTreeSet<i64>,
        estimates: &[DayEstimate],
    ) -> Result<RunningBest, Error> {
        let mut running = RunningBest::default();
        let mut statement = self.conn().prepare_cached(
            "SELECT exercise_id, day, formula, value_g, flags FROM derived.e1rm WHERE day < ?1",
        )?;
        let mut rows = statement.query([first_week_day])?;
        while let Some(row) = rows.next()? {
            if days.contains(&row.get(1)?) {
                continue;
            }
            if let Some(formula) = u16::try_from(row.get::<_, i64>(2)?)
                .ok()
                .and_then(OneRepMaxFormula::from_code)
            {
                running.offer(
                    Id::from(Uuid::from_bytes(row.get(0)?)),
                    OneRepMax {
                        kg: kilograms(row.get(3)?),
                        formula,
                        effort_assumed: row.get::<_, i64>(4)? & FLAG_EFFORT_ASSUMED != 0,
                    },
                );
            }
        }
        for (exercise, day, estimate, _) in estimates {
            if *day < first_week_day {
                running.offer(*exercise, *estimate);
            }
        }
        Ok(running)
    }

    /// Volume of every week from the one holding `earliest` to the last
    /// logged day: a changed estimate shifts the intensity reference of every
    /// later week.
    fn recompute_weeks(
        &self,
        earliest: i64,
        days: &BTreeSet<i64>,
        estimates: &[DayEstimate],
        exercises: &(impl ExerciseLookup + ?Sized),
        model: LoadModel,
        heart: HeartRateReference,
    ) -> Result<Vec<(DaySpan, VolumeReport)>, Error> {
        let last: Option<i64> = self.conn().cached_row(
            "SELECT max(day) FROM workout_session WHERE deleted_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        let last = last.unwrap_or(earliest).max(earliest);
        let mut week = self.week_of(day_from_number(earliest)?)?;
        let mut running = self.references_before(day_number(week.first())?, days, estimates)?;
        let mut weeks = Vec::new();
        loop {
            let read = self.sessions_in(week)?;
            let references = WithHeartRate {
                references: &running,
                heart,
            };
            let report = VolumeReport::compute(week, model, &read.sessions, exercises, &references);
            // This week's estimates count from the next week on.
            for session in &read.sessions {
                for set in &session.sets {
                    if let Some(estimate) = OneRepMax::estimate(set) {
                        running.offer(set.exercise, estimate);
                    }
                }
            }
            weeks.push((week, report));
            let next = week
                .last()
                .tomorrow()
                .map_err(|_| Error::OutOfRange("week"))?;
            if day_number(next)? > last {
                return Ok(weeks);
            }
            // `next` starts the following week.
            week = DaySpan::week_of(next, next.weekday());
        }
    }

    /// Replace the recomputed rows in one transaction on `derived.db`.
    fn write_cache(
        &mut self,
        full: bool,
        days: &BTreeSet<i64>,
        estimates: &[DayEstimate],
        weeks: &[(DaySpan, VolumeReport)],
        model: LoadModel,
        meta: &[(&str, i64)],
    ) -> Result<(), Error> {
        let tx = self.conn_mut().transaction()?;
        if full {
            tx.execute_batch(
                "DELETE FROM derived.e1rm; DELETE FROM derived.week_volume;
                 DELETE FROM derived.week_summary;",
            )?;
        }
        tx.execute("DELETE FROM main.derived_touched_day", [])?;
        let mut delete_day = tx.prepare_cached("DELETE FROM derived.e1rm WHERE day = ?1")?;
        for &day in days {
            delete_day.execute([day])?;
        }
        drop(delete_day);
        for (exercise, day, estimate, session) in estimates {
            tx.execute(
                "INSERT INTO derived.e1rm (exercise_id, day, formula, value_g, session_id, flags)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    exercise.uuid().as_bytes().as_slice(),
                    day,
                    estimate.formula.code(),
                    grams(estimate.kg),
                    session.as_bytes().as_slice(),
                    if estimate.effort_assumed {
                        FLAG_EFFORT_ASSUMED
                    } else {
                        0
                    },
                ],
            )?;
        }
        if let Some((first, _)) = weeks.first() {
            let from = day_number(first.first())?;
            tx.execute(
                "DELETE FROM derived.week_volume WHERE week_day >= ?1",
                [from],
            )?;
            tx.execute(
                "DELETE FROM derived.week_summary WHERE week_day >= ?1",
                [from],
            )?;
        }
        for (week, report) in weeks {
            let week_day = day_number(week.first())?;
            for ((muscle, volume), (_, estimated)) in
                report.volume.iter().zip(report.estimated.iter())
            {
                let (left, right) = (volume.left.to_milli(), volume.right.to_milli());
                if left == 0 && right == 0 {
                    continue;
                }
                tx.execute(
                    "INSERT INTO derived.week_volume
                       (week_day, model, muscle, left_milli, right_milli,
                        est_left_milli, est_right_milli)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        week_day,
                        model.code(),
                        muscle.code(),
                        left,
                        right,
                        estimated.left.to_milli(),
                        estimated.right.to_milli(),
                    ],
                )?;
            }
            insert_summary(&tx, week_day, model, report)?;
        }
        for (key, value) in meta {
            tx.execute(
                "INSERT INTO derived.derived_meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Volume of the ISO week containing `day`, split by exercise: each
    /// exercise's sets alone, with the same intensity references and heart
    /// reading the cached week used, so the parts add up to
    /// [`Store::cached_week`]. Exercises in the order first logged.
    pub fn week_by_exercise(
        &self,
        day: Date,
        catalog: &(impl ExerciseLookup + ?Sized),
    ) -> Result<Vec<(ExerciseId, VolumeReport)>, Error> {
        let sessions = self.sessions_in(self.week_of(day)?)?.sessions;
        let mut order: Vec<ExerciseId> = Vec::new();
        for set in sessions.iter().flat_map(|session| &session.sets) {
            if !order.contains(&set.exercise) {
                order.push(set.exercise);
            }
        }
        order
            .into_iter()
            .map(|exercise| {
                let report =
                    self.week_part(day, catalog, &sessions, |_, set| set.exercise == exercise)?;
                Ok((exercise, report))
            })
            .collect()
    }

    /// Volume one session added to its week, measured as the cached
    /// week measures it.
    pub fn session_volume(
        &self,
        session: SessionId,
        day: Date,
        catalog: &(impl ExerciseLookup + ?Sized),
    ) -> Result<VolumeReport, Error> {
        let sessions = self.sessions_in(self.week_of(day)?)?.sessions;
        self.week_part(day, catalog, &sessions, |candidate, _| {
            candidate.id == session
        })
    }

    /// Volume of the sets of `sessions` (one of the user's weeks) that `keep` keeps.
    fn week_part(
        &self,
        day: Date,
        catalog: &(impl ExerciseLookup + ?Sized),
        sessions: &[Session],
        keep: impl Fn(&Session, &SetRecord) -> bool,
    ) -> Result<VolumeReport, Error> {
        let span = self.week_of(day)?;
        let layered = Layered {
            catalog,
            custom: self
                .custom_exercises(true)?
                .into_iter()
                .map(|custom| (custom.exercise.id, custom.exercise))
                .collect(),
        };
        let running = self.references_before(day_number(span.first())?, &BTreeSet::new(), &[])?;
        let references = WithHeartRate {
            references: &running,
            heart: self.profile()?.heart_rate(),
        };
        let kept: Vec<Session> = sessions
            .iter()
            .map(|session| Session {
                sets: session
                    .sets
                    .iter()
                    .filter(|set| keep(session, set))
                    .cloned()
                    .collect(),
                ..session.clone()
            })
            .collect();
        Ok(VolumeReport::compute(
            span,
            LoadModel::default(),
            &kept,
            &layered,
            &references,
        ))
    }

    /// Cached volume of the user's week containing `day`; `None` when nothing
    /// was computed for it (no training logged up to then, or not refreshed).
    pub fn cached_week(&self, day: Date) -> Result<Option<VolumeReport>, Error> {
        let model = LoadModel::default();
        let span = self.week_of(day)?;
        let week_day = day_number(span.first())?;
        let summary = self
            .conn()
            .cached_row(
                "SELECT counted, estimated, effort_assumed, intensity_unknown, pace_assumed,
                        stroke_assumed, hr_max_assumed, skipped_warmup, skipped_cardio,
                        skipped_swimming, skipped_no_volume, unknown_exercise
                 FROM derived.week_summary WHERE week_day = ?1 AND model = ?2",
                params![week_day, model.code()],
                |row| {
                    let mut counts = [0_u32; 12];
                    for (at, count) in counts.iter_mut().enumerate() {
                        *count = row.get(at)?;
                    }
                    Ok(counts)
                },
            )
            .optional()?;
        let Some(
            [
                counted,
                estimated_sets,
                effort_assumed,
                intensity_unknown,
                pace_assumed,
                stroke_assumed,
                hr_max_assumed,
                warmup,
                cardio,
                swimming,
                no_volume,
                unknown_exercise,
            ],
        ) = summary
        else {
            return Ok(None);
        };
        let mut volume = MuscleVolume::default();
        let mut estimated = MuscleVolume::default();
        let mut statement = self.conn().prepare_cached(
            "SELECT muscle, left_milli, right_milli, est_left_milli, est_right_milli
             FROM derived.week_volume WHERE week_day = ?1 AND model = ?2",
        )?;
        let mut rows = statement.query(params![week_day, model.code()])?;
        while let Some(row) = rows.next()? {
            if let Some(muscle) = u16::try_from(row.get::<_, i64>(0)?)
                .ok()
                .and_then(Muscle::from_code)
            {
                volume.set(
                    muscle,
                    SideVolume {
                        left: SetEquivalents::from_milli(row.get(1)?),
                        right: SetEquivalents::from_milli(row.get(2)?),
                    },
                );
                estimated.set(
                    muscle,
                    SideVolume {
                        left: SetEquivalents::from_milli(row.get(3)?),
                        right: SetEquivalents::from_milli(row.get(4)?),
                    },
                );
            }
        }
        let skipped = [
            (SkipReason::Load(Skipped::Warmup), warmup),
            (SkipReason::Load(Skipped::Cardio), cardio),
            (SkipReason::Load(Skipped::Swimming), swimming),
            (SkipReason::Load(Skipped::NoVolume), no_volume),
            (SkipReason::UnknownExercise, unknown_exercise),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .collect();
        Ok(Some(VolumeReport {
            span,
            model,
            volume,
            estimated,
            counted_sets: counted,
            estimated_sets,
            effort_assumed_sets: effort_assumed,
            intensity_unknown_sets: intensity_unknown,
            pace_assumed_sets: pace_assumed,
            stroke_assumed_sets: stroke_assumed,
            heart_rate_max_assumed_sets: hr_max_assumed,
            skipped,
        }))
    }

    /// Best cached 1RM estimate of `exercise` over all history.
    pub fn best_one_rep_max(&self, exercise: ExerciseId) -> Result<Option<OneRepMax>, Error> {
        let row: Option<(i64, i64, i64)> = self
            .conn()
            .cached_row(
                "SELECT formula, value_g, flags FROM derived.e1rm WHERE exercise_id = ?1
                 ORDER BY value_g DESC LIMIT 1",
                [exercise.uuid().as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        Ok(row.and_then(|(formula, value, flags)| {
            Some(OneRepMax {
                kg: kilograms(value),
                formula: u16::try_from(formula)
                    .ok()
                    .and_then(OneRepMaxFormula::from_code)?,
                effort_assumed: flags & FLAG_EFFORT_ASSUMED != 0,
            })
        }))
    }
}

/// One set with what the record rules need: `(set, session, day, start,
/// position, record)`.
type HistorySet = (SetId, SessionId, Date, jiff::Timestamp, i64, SetRecord);

impl Store {
    /// Every improvement of every record over the whole history.
    fn compute_records(
        &self,
        exercises: &(impl ExerciseLookup + ?Sized),
    ) -> Result<Vec<Record>, Error> {
        let mut statement = self.conn().prepare_cached(&format!(
            "SELECT s.id, s.session_id, s.day, w.started_at, s.position, {}
             FROM set_entry s JOIN workout_session w ON w.id = s.session_id
             WHERE s.deleted_at IS NULL AND w.deleted_at IS NULL",
            crate::training::SET_COLUMNS
        ))?;
        let mut rows = statement.query([])?;
        let mut history: Vec<HistorySet> = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(record) = crate::training::decode_set(row, 5)? else {
                continue;
            };
            let (Ok(day), Ok(started_at)) = (
                day_from_number(row.get(2)?),
                jiff::Timestamp::from_millisecond(row.get(3)?),
            ) else {
                continue;
            };
            history.push((
                Id::from(Uuid::from_bytes(row.get(0)?)),
                Id::from(Uuid::from_bytes(row.get(1)?)),
                day,
                started_at,
                row.get(4)?,
                record,
            ));
        }
        let sets: Vec<RecordSet<'_>> = history
            .iter()
            .map(
                |(set, session, day, started_at, position, record)| RecordSet {
                    set: *set,
                    session: *session,
                    day: *day,
                    started_at: *started_at,
                    position: *position,
                    record,
                    modality: exercises
                        .exercise(record.exercise)
                        .map(|exercise| exercise.modality),
                },
            )
            .collect();
        Ok(RecordModel::default().progress(&sets))
    }

    /// Availability of every day with a check-in or cycle log.
    fn compute_availability(&self) -> Result<Vec<DayAvailability>, Error> {
        let bounds: (Option<i64>, Option<i64>) = self.conn().cached_row(
            "SELECT min(day), max(day) FROM (
               SELECT day FROM daily_checkin WHERE deleted_at IS NULL
               UNION ALL SELECT day FROM cycle_day WHERE deleted_at IS NULL)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let (Some(first), Some(last)) = bounds else {
            return Ok(Vec::new());
        };
        let span = DaySpan::new(day_from_number(first)?, day_from_number(last)?)
            .ok_or(Error::OutOfRange("day"))?;
        self.availability(span)
    }

    /// Cycle and cycle day of every day from the first logged period to
    /// [`CYCLE_INDEX_AHEAD`] days after the last one; empty unless a female
    /// profile tracks her cycle.
    fn compute_cycle_index(&self) -> Result<Vec<CycleIndexRow>, Error> {
        if self.profile()?.sex != Some(Sex::Female) || !self.cycle_settings()?.is_tracking() {
            return Ok(Vec::new());
        }
        let periods = self.periods()?.rows;
        let contexts = self.cycle_contexts()?.rows;
        let mut out = Vec::new();
        for (at, period) in periods.iter().enumerate() {
            let start = day_number(period.start)?;
            let end = match periods.get(at + 1) {
                Some(next) => day_number(next.start)?,
                None => (start + CYCLE_INDEX_AHEAD + 1).min(crate::convert::MAX_DAY + 1),
            };
            for day in start..end {
                let context = context_on(&contexts, day_from_number(day)?)
                    .map(|context| day_number(context.from))
                    .transpose()?;
                out.push((day, start, day - start + 1, context));
            }
        }
        Ok(out)
    }

    /// Smoothed weight of every day with a weigh-in.
    fn compute_weight_trend(&self) -> Result<Vec<TrendPoint>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, value FROM body_measurement
             WHERE deleted_at IS NULL AND kind = ?1 ORDER BY day",
        )?;
        let mut rows = statement.query([myos_core::body::MeasurementKind::Weight.code()])?;
        let mut samples = Vec::new();
        let (min, max) = myos_core::body::MeasurementKind::Weight.range();
        while let Some(row) = rows.next()? {
            let value: i64 = row.get(1)?;
            let (Ok(day), Ok(grams)) = (day_from_number(row.get(0)?), u32::try_from(value)) else {
                continue;
            };
            if (min..=max).contains(&value) {
                samples.push(WeightSample { day, grams });
            }
        }
        Ok(TrendModel::default().trend(&samples))
    }

    /// Replace the whole-refresh caches in one transaction.
    fn write_side_caches(&mut self, records: &[Record], side: &SideCaches) -> Result<(), Error> {
        let model = i64::from(RecordModel::default().code());
        let tx = self.conn_mut().transaction()?;
        tx.execute_batch(
            "DELETE FROM derived.record_progress; DELETE FROM derived.personal_record;
             DELETE FROM derived.day_availability; DELETE FROM derived.cycle_index;
             DELETE FROM derived.weight_trend;",
        )?;
        for (table, rows) in [
            ("record_progress", records.to_vec()),
            ("personal_record", current(records)),
        ] {
            let mut insert = tx.prepare(&format!(
                "INSERT INTO derived.{table}
                   (exercise_id, kind, side, key, model, value, set_id, session_id, day, estimated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
            ))?;
            for record in rows {
                insert.execute(params![
                    record.key.exercise.uuid().as_bytes().as_slice(),
                    record.key.kind.code(),
                    record.key.side.code(),
                    record.key.key,
                    model,
                    record.value,
                    record.set.uuid().as_bytes().as_slice(),
                    record.session.uuid().as_bytes().as_slice(),
                    day_number(record.day)?,
                    record.estimated,
                ])?;
            }
        }
        let availability = AvailabilityModel::default().code();
        for day in &side.availability {
            let reasons = day.reasons.iter().fold(0_i64, |bits, reason| {
                bits | (1_i64 << (reason.code().saturating_sub(1) % 63))
            });
            tx.execute(
                "INSERT INTO derived.day_availability (day, model, capacity, reasons)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    day_number(day.day)?,
                    availability,
                    day.capacity.code(),
                    reasons
                ],
            )?;
        }
        for (day, start, cycle_day, context) in &side.cycle {
            tx.execute(
                "INSERT INTO derived.cycle_index (day, start_day, cycle_day, context_from)
                 VALUES (?1, ?2, ?3, ?4)",
                params![day, start, cycle_day, context],
            )?;
        }
        let trend = TrendModel::default().code();
        for point in &side.trend {
            tx.execute(
                "INSERT INTO derived.weight_trend (day, model, weight_g, trend_g)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    day_number(point.day)?,
                    trend,
                    grams(point.weight_kg),
                    grams(point.trend_kg)
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drop the cycle caches now (cycle data deleted); the next refresh
    /// recomputes them from what is left.
    pub(crate) fn clear_cycle_cache(&self) -> Result<(), Error> {
        self.conn()
            .execute_batch("DELETE FROM derived.cycle_index;")?;
        Ok(())
    }

    fn read_records(&self, sql: &str, id: Uuid) -> Result<Vec<Record>, Error> {
        let mut statement = self.conn().prepare_cached(sql)?;
        let mut rows = statement.query(params![
            id.as_bytes().as_slice(),
            RecordModel::default().code()
        ])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let (Some(kind), Some(side), Ok(day)) = (
                u16::try_from(row.get::<_, i64>(1)?)
                    .ok()
                    .and_then(RecordKind::from_code),
                u16::try_from(row.get::<_, i64>(2)?)
                    .ok()
                    .and_then(Side::from_code),
                day_from_number(row.get(8)?),
            ) else {
                continue;
            };
            out.push(Record {
                key: RecordKey {
                    exercise: Id::from(Uuid::from_bytes(row.get(0)?)),
                    kind,
                    side,
                    key: row.get(3)?,
                },
                value: row.get(5)?,
                set: Id::from(Uuid::from_bytes(row.get(6)?)),
                session: Id::from(Uuid::from_bytes(row.get(7)?)),
                day,
                estimated: row.get(9)?,
            });
        }
        Ok(out)
    }

    /// Current records of `exercise` (refresh the cache first).
    pub fn personal_records(&self, exercise: ExerciseId) -> Result<Vec<Record>, Error> {
        self.read_records(
            "SELECT exercise_id, kind, side, key, model, value, set_id, session_id, day, estimated
             FROM derived.personal_record WHERE exercise_id = ?1 AND model = ?2
             ORDER BY kind, side, key",
            exercise.uuid(),
        )
    }

    /// Every improvement of the records of `exercise`, oldest first.
    pub fn record_progress(&self, exercise: ExerciseId) -> Result<Vec<Record>, Error> {
        self.read_records(
            "SELECT exercise_id, kind, side, key, model, value, set_id, session_id, day, estimated
             FROM derived.record_progress WHERE exercise_id = ?1 AND model = ?2
             ORDER BY day, kind, side, key",
            exercise.uuid(),
        )
    }

    /// Records set in `session` (the "new record" marks of a session).
    pub fn records_of_session(&self, session: SessionId) -> Result<Vec<Record>, Error> {
        self.read_records(
            "SELECT exercise_id, kind, side, key, model, value, set_id, session_id, day, estimated
             FROM derived.record_progress WHERE session_id = ?1 AND model = ?2
             ORDER BY exercise_id, kind, side, key",
            session.uuid(),
        )
    }

    /// Cached availability of the days in `span` that are not usual.
    pub fn cached_availability(&self, span: DaySpan) -> Result<Vec<(Date, Capacity)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, capacity FROM derived.day_availability
             WHERE day BETWEEN ?1 AND ?2 AND capacity > 1 ORDER BY day",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            if let (Ok(day), Some(capacity)) = (
                day_from_number(row.get(0)?),
                u16::try_from(row.get::<_, i64>(1)?)
                    .ok()
                    .and_then(Capacity::from_code),
            ) {
                out.push((day, capacity));
            }
        }
        Ok(out)
    }

    /// Cached cycle position of the days in `span`: `(day, cycle start,
    /// cycle day)`. Training performance by cycle day joins on `day`.
    pub fn cached_cycle_days(&self, span: DaySpan) -> Result<Vec<(Date, Date, u16)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, start_day, cycle_day FROM derived.cycle_index
             WHERE day BETWEEN ?1 AND ?2 ORDER BY day",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push((
                day_from_number(row.get(0)?)?,
                day_from_number(row.get(1)?)?,
                u16::try_from(row.get::<_, i64>(2)?).map_err(|_| Error::OutOfRange("cycle day"))?,
            ));
        }
        Ok(out)
    }

    /// Cached weight trend of the days in `span`: `(day, weight kg, trend kg)`.
    pub fn weight_trend(&self, span: DaySpan) -> Result<Vec<TrendPoint>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, weight_g, trend_g FROM derived.weight_trend
             WHERE day BETWEEN ?1 AND ?2 ORDER BY day",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(TrendPoint {
                day: day_from_number(row.get(0)?)?,
                weight_kg: kilograms(row.get(1)?),
                trend_kg: kilograms(row.get(2)?),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]
mod tests {
    use std::collections::HashMap;

    use jiff::Timestamp;
    use jiff::civil::date;
    use myos_core::exercise::{Exercise, Modality};
    use myos_core::muscle::{MuscleRole, MuscleTarget};
    use myos_core::plan::{Answer, Response};
    use myos_core::session::{Effort, Rir, SessionOrigin};
    use myos_core::units::Mass;

    use super::*;
    use crate::{DatabaseKey, SessionDraft};

    /// Every table of the cache, as `(table, rows)` sorted, for comparing
    /// two refreshes.
    fn snapshot(store: &Store) -> Vec<(String, Vec<Vec<rusqlite::types::Value>>)> {
        let mut out = Vec::new();
        for table in TABLES {
            if table == "derived_meta" {
                continue;
            }
            let mut statement = store
                .conn()
                .prepare(&format!("SELECT * FROM derived.{table}"))
                .unwrap();
            let width = statement.column_count();
            let mut rows: Vec<Vec<rusqlite::types::Value>> = statement
                .query_map([], |row| {
                    (0..width).map(|at| row.get(at)).collect::<Result<_, _>>()
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
            out.push((table.to_owned(), rows));
        }
        out
    }

    #[test]
    #[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
    fn a_new_model_version_rebuilds_every_table_the_same_way() {
        let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
        let exercise = Exercise {
            id: Id::generate(),
            modality: Modality::Strength,
            activity: None,
            targets: vec![MuscleTarget::new(Muscle::Chest, MuscleRole::Primary)],
            movement: myos_core::movement::MovementSet::EMPTY,
            equipment: myos_core::equipment::EquipmentSet::EMPTY,
            level: None,
        };
        let catalog: HashMap<ExerciseId, Exercise> = [(exercise.id, exercise.clone())].into();
        for (day, kg) in [(date(2026, 11, 2), 80.0), (date(2026, 11, 9), 85.0)] {
            let session = store
                .start_session(SessionDraft {
                    started_at: Timestamp::from_second(1_790_000_000).unwrap(),
                    day,
                    tz_offset_min: 0,
                    origin: SessionOrigin::Manual,
                })
                .unwrap();
            store
                .log_set(
                    session,
                    &SetRecord::new(exercise.id)
                        .with_lift(Mass::from_kg(kg).unwrap(), 5)
                        .with_effort(Effort::Rir(Rir::new(1).unwrap())),
                )
                .unwrap();
        }
        let mut check = myos_core::wellbeing::DailyCheckIn::new(date(2026, 11, 9));
        check.energy = myos_core::wellbeing::Score::new(1);
        store.set_check_in(&check).unwrap();
        store
            .record_measurement(
                &myos_core::body::BodyMeasurement {
                    kind: myos_core::body::MeasurementKind::Weight,
                    side: None,
                    method: myos_core::body::MeasurementMethod::Scale,
                    value: 80_000,
                    measured_at: Timestamp::from_second(1_790_000_000).unwrap(),
                    day: date(2026, 11, 9),
                    source: myos_core::body::MeasurementSource::Manual,
                    note: None,
                },
                0,
            )
            .unwrap();
        // A suggestion made under the current versions, answered.
        let suggestion = store
            .record_suggestion(&myos_core::plan::Suggestion {
                created_at: Timestamp::from_second(1_790_000_000).unwrap(),
                rule: 1,
                rule_version: 1,
                model: LoadModel::WeightedV2,
                muscle: Some(Muscle::Chest),
                kind: myos_core::plan::SuggestionKind::Deficit,
                confidence: myos_core::muscle::Share::HALF,
                inputs: Vec::new(),
                context: None,
            })
            .unwrap();
        store
            .answer_suggestion(
                suggestion,
                Answer {
                    response: Response::Accepted,
                    reason: None,
                    at: Timestamp::from_second(1_790_000_100).unwrap(),
                    snooze_until: None,
                },
                0,
            )
            .unwrap();
        let first = store.refresh_derived(&catalog, 1).unwrap();
        assert!(first.full);
        let before = snapshot(&store);
        assert!(
            before
                .iter()
                .all(|(table, rows)| table == "cycle_index" || !rows.is_empty())
        );
        let suggestions_before = store.suggestions_since(Timestamp::UNIX_EPOCH).unwrap();

        // A cache written under any other version of any model rebuilds
        // whole and ends identical: everything comes from the raw rows.
        for key in [
            "model",
            "formula",
            "heart",
            "records",
            "availability",
            "cycle",
            "trend",
        ] {
            store
                .conn()
                .execute(
                    "UPDATE derived.derived_meta SET value = value + 1000 WHERE key = ?1",
                    [key],
                )
                .unwrap();
            store
                .conn()
                .execute_batch(
                    "DELETE FROM derived.personal_record; DELETE FROM derived.week_volume;",
                )
                .unwrap();
            let stats = store.refresh_derived(&catalog, 1).unwrap();
            assert!(stats.full, "{key}");
            assert_eq!(snapshot(&store), before, "{key}");
        }
        // Another cache schema drops and recreates the tables.
        store
            .conn()
            .execute(
                "UPDATE derived.derived_meta SET value = 1 WHERE key = 'schema'",
                [],
            )
            .unwrap();
        store
            .conn()
            .execute_batch("DETACH DATABASE derived")
            .unwrap();
        attach(
            store.conn(),
            Path::new(":memory:"),
            KeySource::Raw(&DatabaseKey::generate().unwrap()),
        )
        .unwrap();
        assert!(store.refresh_derived(&catalog, 1).unwrap().full);
        assert_eq!(snapshot(&store), before);
        // Suggestions live in user.db: they keep the versions they were
        // made with.
        assert_eq!(
            store.suggestions_since(Timestamp::UNIX_EPOCH).unwrap(),
            suggestions_before
        );
    }
}
