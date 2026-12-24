//! Training log: sessions and sets.

use std::collections::HashMap;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use myos_core::code::Code;
use myos_core::exercise::ExerciseId;
use myos_core::id::Id;
use myos_core::session::{
    Effort, Feeling, HeartRateZones, Rir, Rpe, Session, SessionId, SessionOrigin, SetId, SetKind,
    SetRecord, Side, Stroke,
};
use myos_core::units::{Distance, HeartRate, Mass};
use myos_core::volume::DaySpan;
use rusqlite::{OptionalExtension as _, Row, Transaction, params};
use uuid::Uuid;

use crate::convert::{day_from_number, day_number, duration, millis};
use crate::sync::{self, Entity, Op};
use crate::tlv::Tlv;
use crate::{CachedRow as _, Error, Store};

/// A session about to be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionDraft {
    /// Start instant.
    pub started_at: Timestamp,
    /// Training day on the user's clock.
    pub day: Date,
    /// Offset of the user's clock from UTC, in minutes.
    pub tz_offset_min: i16,
    /// How the session was created.
    pub origin: SessionOrigin,
}

/// A logged set with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSet {
    /// Set id.
    pub id: SetId,
    /// What was logged.
    pub record: SetRecord,
}

/// Sets of one session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetsRead {
    /// Live sets, in order.
    pub sets: Vec<StoredSet>,
    /// Sets written by a newer app version with values this build does not
    /// know; left out of `sets`.
    pub undecodable: u32,
}

/// Sessions read for a span of days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsRead {
    /// Live sessions, oldest first, with their live sets in order.
    pub sessions: Vec<Session>,
    /// Sets left out because this build cannot decode them.
    pub undecodable_sets: u32,
    /// Sessions with values this build cannot read; left out with their sets.
    pub undecodable_sessions: u32,
    /// How each session felt, for those answered with a code this build
    /// knows.
    pub feelings: HashMap<SessionId, Feeling>,
}

/// A session still being logged: started, not ended, not imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveSession {
    /// The session.
    pub id: SessionId,
    /// Training day.
    pub day: Date,
    /// Start.
    pub started_at: Timestamp,
    /// The routine version it follows, if any.
    pub routine_version: Option<myos_core::routine::RoutineVersionId>,
    /// The day of that routine it follows, when it said.
    pub routine_day: Option<myos_core::routine::RoutineDayId>,
}

/// When a session started and ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTimes {
    /// Start.
    pub started_at: Timestamp,
    /// End, once set.
    pub ended_at: Option<Timestamp>,
}

/// Exercise source recorded in `exercise_ref`, from the id's UUID version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExerciseSource {
    /// Bundled catalog (UUID v5 from the slug).
    Catalog,
    /// User or organization exercise (UUID v7).
    Custom,
    /// Any other version: kept, resolved later.
    Unresolved,
}

impl ExerciseSource {
    const fn of(id: Uuid) -> Self {
        match id.get_version_num() {
            5 => Self::Catalog,
            7 => Self::Custom,
            _ => Self::Unresolved,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Unresolved => 0,
            Self::Catalog => 1,
            Self::Custom => 2,
        }
    }
}

/// Columns of a set, in the order [`decode_set`] reads them.
pub(crate) const SET_COLUMNS: &str =
    "s.exercise_id, s.kind, s.side, s.load_g, s.reps, s.rir, s.rpe_half,
     s.duration_ms, s.distance_m, s.hr_avg_bpm, s.superset, s.assist_g, s.bodyweight_g,
     s.hr_max_bpm, s.stroke, s.rest_ms, s.hr_zones";

/// Largest stored load (`set_entry.load_g` check).
const MAX_LOAD_G: u32 = 4_000_000;
/// Largest assistance or body weight (`assist_g`, `bodyweight_g` checks).
const MAX_BODY_G: u32 = 400_000;
/// Largest rep count.
const MAX_REPS: u16 = 10_000;
/// Longest set.
const MAX_DURATION: Duration = Duration::from_secs(7 * 24 * 3600);
/// Longest rest.
const MAX_REST: Duration = Duration::from_secs(24 * 3600);
/// Size limit of a stored zones record.
const ZONES_LIMIT: usize = 128;

const fn blob(id: Uuid) -> [u8; 16] {
    *id.as_bytes()
}

fn id_from<T>(bytes: [u8; 16]) -> Id<T> {
    Id::from(Uuid::from_bytes(bytes))
}

/// A set as stored columns, validated against the table's checks.
pub(crate) struct SetColumns {
    exercise: [u8; 16],
    kind: u16,
    side: u16,
    load_g: Option<u32>,
    reps: Option<u16>,
    rir: Option<u8>,
    rpe_half: Option<u8>,
    duration_ms: Option<i64>,
    distance_m: Option<u32>,
    hr_avg_bpm: Option<u16>,
    superset: Option<u16>,
    assist_g: Option<u32>,
    bodyweight_g: Option<u32>,
    hr_max_bpm: Option<u16>,
    stroke: Option<u16>,
    rest_ms: Option<i64>,
    hr_zones: Option<Vec<u8>>,
}

impl SetColumns {
    pub(crate) fn new(set: &SetRecord) -> Result<Self, Error> {
        let grams = |mass: Option<Mass>, max: u32, what| match mass.map(Mass::grams) {
            Some(grams) if grams > max => Err(Error::OutOfRange(what)),
            grams => Ok(grams),
        };
        let bounded = |value: Option<Duration>, max: Duration, what| match value {
            Some(value) if value > max => Err(Error::OutOfRange(what)),
            value => value.map(millis).transpose(),
        };
        if set.reps.is_some_and(|reps| reps > MAX_REPS) {
            return Err(Error::OutOfRange("reps"));
        }
        if let (Some(avg), Some(max)) = (set.heart_rate, set.max_heart_rate)
            && max < avg
        {
            return Err(Error::OutOfRange("max_heart_rate"));
        }
        let (rir, rpe_half) = match set.effort {
            None => (None, None),
            Some(Effort::Rir(rir)) => (Some(rir.get()), None),
            Some(Effort::Rpe(rpe)) => (None, Some(rpe.half_points())),
        };
        if let Some(zones) = set.zones {
            let total = zones
                .0
                .iter()
                .try_fold(Duration::ZERO, |total, zone| total.checked_add(*zone))
                .ok_or(Error::OutOfRange("zones"))?;
            if total > set.duration.unwrap_or(MAX_DURATION) {
                return Err(Error::OutOfRange("zones"));
            }
        }
        let hr_zones = set.zones.map(encode_zones).transpose()?;
        Ok(Self {
            exercise: blob(set.exercise.uuid()),
            kind: set.kind.code(),
            side: set.side.code(),
            load_g: grams(set.load, MAX_LOAD_G, "load")?,
            reps: set.reps,
            rir,
            rpe_half,
            duration_ms: bounded(set.duration, MAX_DURATION, "duration")?,
            distance_m: set.distance.map(Distance::meters),
            hr_avg_bpm: set.heart_rate.map(HeartRate::bpm),
            superset: set.superset,
            assist_g: grams(set.assist, MAX_BODY_G, "assist")?,
            bodyweight_g: grams(set.bodyweight, MAX_BODY_G, "bodyweight")?,
            hr_max_bpm: set.max_heart_rate.map(HeartRate::bpm),
            stroke: set.stroke.map(Stroke::code),
            rest_ms: bounded(set.rest, MAX_REST, "rest")?,
            hr_zones,
        })
    }
}

/// Zones as a TLV record: tag `n` (1..=5) holds milliseconds in zone `n`.
fn encode_zones(zones: HeartRateZones) -> Result<Vec<u8>, Error> {
    let mut record = Tlv::default();
    for (tag, time) in (1_u16..).zip(zones.0) {
        let ms = u64::try_from(time.as_millis()).map_err(|_| Error::OutOfRange("zones"))?;
        record.put_uint(tag, ms);
    }
    Ok(record.encode())
}

fn decode_zones(bytes: &[u8]) -> Option<HeartRateZones> {
    let record = Tlv::decode(bytes, ZONES_LIMIT).ok()?;
    let mut zones = HeartRateZones::default();
    for (tag, slot) in (1_u16..).zip(zones.0.iter_mut()) {
        *slot = Duration::from_millis(record.uint(tag).ok()?.unwrap_or(0));
    }
    Some(zones)
}

/// An integer column narrowed to `T`; `Err(())` when the stored value does
/// not fit (written by a newer app version).
fn narrow<T: TryFrom<i64>>(row: &Row<'_>, at: usize) -> Result<Result<Option<T>, ()>, Error> {
    Ok(row
        .get::<_, Option<i64>>(at)?
        .map(T::try_from)
        .transpose()
        .map_err(|_| ()))
}

/// Decode a set row starting at column `at`; `None` when a code or value is
/// outside what this build understands.
pub(crate) fn decode_set(row: &Row<'_>, at: usize) -> Result<Option<SetRecord>, Error> {
    // Early-return `Ok(None)` on a value this build cannot represent.
    macro_rules! field {
        ($ty:ty, $offset:expr) => {
            match narrow::<$ty>(row, at + $offset)? {
                Ok(value) => value,
                Err(()) => return Ok(None),
            }
        };
    }
    macro_rules! known {
        ($value:expr) => {
            match $value {
                Some(value) => value,
                None => return Ok(None),
            }
        };
    }
    macro_rules! optional {
        ($value:expr, $decode:expr) => {
            match $value {
                Some(raw) => Some(known!($decode(raw))),
                None => None,
            }
        };
    }
    let exercise: ExerciseId = id_from(row.get(at)?);
    let kind = known!(field!(u16, 1).and_then(SetKind::from_code));
    let side = known!(field!(u16, 2).and_then(Side::from_code));
    let effort = match (field!(u8, 5), field!(u8, 6)) {
        (None, None) => None,
        (Some(rir), None) => Some(Effort::Rir(known!(Rir::new(rir)))),
        (None, Some(half)) => Some(Effort::Rpe(known!(Rpe::from_half_points(half)))),
        (Some(_), Some(_)) => return Ok(None),
    };
    let heart_rate = optional!(field!(u16, 9), HeartRate::from_bpm);
    let max_heart_rate = optional!(field!(u16, 13), HeartRate::from_bpm);
    let stroke = optional!(field!(u16, 14), Stroke::from_code);
    let zones = optional!(row.get::<_, Option<Vec<u8>>>(at + 16)?, |bytes: Vec<u8>| {
        decode_zones(&bytes)
    });
    let duration_of = |value: Option<i64>| value.map(duration).transpose();
    Ok(Some(SetRecord {
        exercise,
        kind,
        side,
        load: field!(u32, 3).map(Mass::from_grams),
        reps: field!(u16, 4),
        effort,
        duration: duration_of(field!(i64, 7))?,
        distance: field!(u32, 8).map(Distance::from_meters),
        heart_rate,
        superset: field!(u16, 10),
        assist: field!(u32, 11).map(Mass::from_grams),
        bodyweight: field!(u32, 12).map(Mass::from_grams),
        max_heart_rate,
        stroke,
        rest: duration_of(field!(i64, 15))?,
        zones,
    }))
}

/// Record that `exercise` is referenced (local index, not synced).
fn reference_exercise(tx: &Transaction<'_>, exercise: [u8; 16]) -> Result<(), Error> {
    let source = ExerciseSource::of(Uuid::from_bytes(exercise));
    tx.execute(
        "INSERT INTO exercise_ref (id, src) VALUES (?1, ?2) ON CONFLICT (id) DO NOTHING",
        params![exercise, source.code()],
    )?;
    Ok(())
}

/// Insert a validated set at the end of a live session, in `tx`.
pub(crate) fn insert_set(
    tx: &Transaction<'_>,
    session_id: Uuid,
    columns: &SetColumns,
    stamp: crate::Stamp,
) -> Result<Uuid, Error> {
    let id = Uuid::now_v7();

    let (day, position): (i64, i64) = tx
        .query_row(
            "SELECT w.day, coalesce(
               (SELECT max(position) + 1 FROM set_entry WHERE session_id = w.id), 0)
             FROM workout_session w WHERE w.id = ?1 AND w.deleted_at IS NULL",
            [blob(session_id)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Error::NotFound("live session"),
            other => Error::Sqlite(other),
        })?;
    tx.execute(
        "INSERT INTO set_entry
           (id, session_id, day, position, exercise_id, kind, side, load_g, reps,
            rir, rpe_half, duration_ms, distance_m, hr_avg_bpm, superset, assist_g,
            bodyweight_g, hr_max_bpm, stroke, rest_ms, hr_zones, completed_at,
            hlc, node, local_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
            ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        params![
            blob(id),
            blob(session_id),
            day,
            position,
            columns.exercise,
            columns.kind,
            columns.side,
            columns.load_g,
            columns.reps,
            columns.rir,
            columns.rpe_half,
            columns.duration_ms,
            columns.distance_m,
            columns.hr_avg_bpm,
            columns.superset,
            columns.assist_g,
            columns.bodyweight_g,
            columns.hr_max_bpm,
            columns.stroke,
            columns.rest_ms,
            columns.hr_zones,
            stamp.now_millis,
            sync::sql_hlc(stamp.hlc)?,
            stamp.node,
            stamp.local_seq,
        ],
    )?;
    reference_exercise(tx, columns.exercise)?;
    sync::enqueue(tx, Entity::SetEntry, id, Op::Upsert, stamp)?;
    Ok(id)
}

/// Insert a session in `tx` (origin, optional end and import batch).
pub(crate) fn insert_session(
    tx: &Transaction<'_>,
    draft: SessionDraft,
    ended_at: Option<Timestamp>,
    import_batch: Option<Uuid>,
    stamp: crate::Stamp,
) -> Result<Uuid, Error> {
    let id = Uuid::now_v7();
    let day = day_number(draft.day)?;
    if !(-840..=840).contains(&draft.tz_offset_min) {
        return Err(Error::OutOfRange("tz_offset_min"));
    }
    tx.execute(
        "INSERT INTO workout_session
           (id, started_at, ended_at, day, tz_offset_min, origin, import_batch_id, hlc, node,
            local_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            blob(id),
            draft.started_at.as_millisecond(),
            ended_at.map(Timestamp::as_millisecond),
            day,
            draft.tz_offset_min,
            draft.origin.code(),
            import_batch.map(blob),
            sync::sql_hlc(stamp.hlc)?,
            stamp.node,
            stamp.local_seq,
        ],
    )?;
    sync::enqueue(tx, Entity::WorkoutSession, id, Op::Upsert, stamp)?;
    Ok(id)
}

impl Store {
    /// Start a session.
    pub fn start_session(&mut self, draft: SessionDraft) -> Result<SessionId, Error> {
        let id = self.write(|tx, stamp| insert_session(tx, draft, None, None, stamp))?;
        Ok(Id::from(id))
    }

    /// Start a session from a routine version, following `day` of it when
    /// given: sets logged with [`Store::log_routine_set`] then count toward
    /// its adherence.
    pub fn start_routine_session(
        &mut self,
        draft: SessionDraft,
        version: myos_core::routine::RoutineVersionId,
        day: Option<myos_core::routine::RoutineDayId>,
    ) -> Result<SessionId, Error> {
        let id = self.write(|tx, stamp| {
            let id = insert_session(
                tx,
                SessionDraft {
                    origin: SessionOrigin::Routine,
                    ..draft
                },
                None,
                None,
                stamp,
            )?;
            tx.execute(
                "UPDATE workout_session SET routine_version_id = ?2, routine_day_id = ?3
                 WHERE id = ?1",
                params![
                    blob(id),
                    blob(version.uuid()),
                    day.map(|day| *day.uuid().as_bytes())
                ],
            )?;
            // Queued again so the payload carries the routine.
            sync::enqueue(tx, Entity::WorkoutSession, id, Op::Upsert, stamp)?;
            Ok(id)
        })?;
        Ok(Id::from(id))
    }

    /// Append a set that fulfils `item` of the session's routine.
    pub fn log_routine_set(
        &mut self,
        session: SessionId,
        set: &SetRecord,
        item: myos_core::routine::RoutineItemId,
    ) -> Result<SetId, Error> {
        let columns = SetColumns::new(set)?;
        let id = self.write(|tx, stamp| {
            let id = insert_set(tx, session.uuid(), &columns, stamp)?;
            tx.execute(
                "UPDATE set_entry SET routine_item_id = ?2 WHERE id = ?1",
                params![blob(id), blob(item.uuid())],
            )?;
            sync::enqueue(tx, Entity::SetEntry, id, Op::Upsert, stamp)?;
            Ok(id)
        })?;
        Ok(Id::from(id))
    }

    /// Working sets logged against the items of `version` in sessions of
    /// `span`, per item.
    pub fn routine_sets_done(
        &self,
        version: myos_core::routine::RoutineVersionId,
        span: DaySpan,
    ) -> Result<std::collections::BTreeMap<myos_core::routine::RoutineItemId, u16>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT s.routine_item_id, count(*) FROM set_entry s
             JOIN workout_session w ON w.id = s.session_id
             WHERE s.deleted_at IS NULL AND w.deleted_at IS NULL
               AND w.routine_version_id = ?1 AND w.day BETWEEN ?2 AND ?3
               AND s.routine_item_id IS NOT NULL AND s.kind <> ?4
             GROUP BY s.routine_item_id",
        )?;
        let rows = statement.query_map(
            params![
                blob(version.uuid()),
                day_number(span.first())?,
                day_number(span.last())?,
                SetKind::Warmup.code(),
            ],
            |row| Ok((row.get::<_, [u8; 16]>(0)?, row.get::<_, i64>(1)?)),
        )?;
        let mut out = std::collections::BTreeMap::new();
        for row in rows {
            let (item, count) = row?;
            out.insert(id_from(item), u16::try_from(count).unwrap_or(u16::MAX));
        }
        Ok(out)
    }

    /// Set (or correct) the end of a live session. Sets can still be added
    /// after it: users often finish logging once they leave the gym.
    pub fn end_session(&mut self, session: SessionId, ended_at: Timestamp) -> Result<(), Error> {
        let id = session.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE workout_session SET ended_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL AND ?2 >= started_at",
                params![
                    blob(id),
                    ended_at.as_millisecond(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live session started before ended_at"));
            }
            sync::enqueue(tx, Entity::WorkoutSession, id, Op::Upsert, stamp)
        })
    }

    /// Record how a session felt; `None` clears the answer. Synced per
    /// field (`workout_session.feel`).
    pub fn set_session_feeling(
        &mut self,
        session: SessionId,
        feeling: Option<Feeling>,
    ) -> Result<(), Error> {
        let id = session.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE workout_session SET feel = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    blob(id),
                    feeling.map(Code::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("session"));
            }
            sync::enqueue(tx, Entity::WorkoutSession, id, Op::Upsert, stamp)
        })
    }

    /// Tombstone a session; its sets stop counting with it.
    pub fn delete_session(&mut self, session: SessionId) -> Result<(), Error> {
        let id = session.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE workout_session SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    blob(id),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live session"));
            }
            sync::enqueue(tx, Entity::WorkoutSession, id, Op::Delete, stamp)
        })
    }

    /// Append a set to a live session.
    pub fn log_set(&mut self, session: SessionId, set: &SetRecord) -> Result<SetId, Error> {
        let columns = SetColumns::new(set)?;
        let id = self.write(|tx, stamp| insert_set(tx, session.uuid(), &columns, stamp))?;
        Ok(Id::from(id))
    }

    /// Replace what a live set of a live session records (typo fixes, late
    /// effort ratings).
    pub fn update_set(&mut self, set_id: SetId, set: &SetRecord) -> Result<(), Error> {
        let id = set_id.uuid();
        let columns = SetColumns::new(set)?;
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE set_entry SET exercise_id = ?2, kind = ?3, side = ?4, load_g = ?5,
                   reps = ?6, rir = ?7, rpe_half = ?8, duration_ms = ?9, distance_m = ?10,
                   hr_avg_bpm = ?11, superset = ?12, assist_g = ?13, bodyweight_g = ?14,
                   hr_max_bpm = ?15, stroke = ?16, rest_ms = ?17, hr_zones = ?18,
                   hlc = ?19, node = ?20, local_seq = ?21
                 WHERE id = ?1 AND deleted_at IS NULL AND EXISTS (
                   SELECT 1 FROM workout_session w
                   WHERE w.id = set_entry.session_id AND w.deleted_at IS NULL)",
                params![
                    blob(id),
                    columns.exercise,
                    columns.kind,
                    columns.side,
                    columns.load_g,
                    columns.reps,
                    columns.rir,
                    columns.rpe_half,
                    columns.duration_ms,
                    columns.distance_m,
                    columns.hr_avg_bpm,
                    columns.superset,
                    columns.assist_g,
                    columns.bodyweight_g,
                    columns.hr_max_bpm,
                    columns.stroke,
                    columns.rest_ms,
                    columns.hr_zones,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live set"));
            }
            reference_exercise(tx, columns.exercise)?;
            sync::enqueue(tx, Entity::SetEntry, id, Op::Upsert, stamp)
        })
    }

    /// Tombstone a live set of a live session.
    pub fn delete_set(&mut self, set_id: SetId) -> Result<(), Error> {
        let id = set_id.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE set_entry SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL AND EXISTS (
                   SELECT 1 FROM workout_session w
                   WHERE w.id = set_entry.session_id AND w.deleted_at IS NULL)",
                params![
                    blob(id),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live set"));
            }
            sync::enqueue(tx, Entity::SetEntry, id, Op::Delete, stamp)
        })
    }

    /// Live sets of a live session, in order.
    pub fn sets_of(&self, session: SessionId) -> Result<SetsRead, Error> {
        let mut statement = self.conn().prepare_cached(&format!(
            "SELECT s.id, {SET_COLUMNS}
             FROM set_entry s JOIN workout_session w ON w.id = s.session_id
             WHERE s.session_id = ?1 AND s.deleted_at IS NULL AND w.deleted_at IS NULL
             ORDER BY s.position, s.id"
        ))?;
        let mut rows = statement.query([blob(session.uuid())])?;
        let mut read = SetsRead::default();
        while let Some(row) = rows.next()? {
            match decode_set(row, 1)? {
                Some(record) => read.sets.push(StoredSet {
                    id: id_from(row.get(0)?),
                    record,
                }),
                None => read.undecodable += 1,
            }
        }
        Ok(read)
    }

    /// The latest session started at or after `since` that has no end yet
    /// (imports always have one).
    pub fn live_session(&self, since: Timestamp) -> Result<Option<LiveSession>, Error> {
        let row = self
            .conn()
            .cached_row(
                "SELECT id, day, started_at, routine_version_id, routine_day_id FROM workout_session
                 WHERE deleted_at IS NULL AND ended_at IS NULL AND import_batch_id IS NULL
                   AND started_at >= ?1
                 ORDER BY started_at DESC, id DESC LIMIT 1",
                [since.as_millisecond()],
                |row| {
                    Ok((
                        row.get::<_, [u8; 16]>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, Option<[u8; 16]>>(3)?,
                        row.get::<_, Option<[u8; 16]>>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, day, started_at, version, routine_day)) = row else {
            return Ok(None);
        };
        Ok(Some(LiveSession {
            id: id_from(id),
            day: day_from_number(day)?,
            started_at: Timestamp::from_millisecond(started_at)
                .map_err(|_| Error::OutOfRange("started_at"))?,
            routine_version: version.map(|version| Id::from(Uuid::from_bytes(version))),
            routine_day: routine_day.map(|day| Id::from(Uuid::from_bytes(day))),
        }))
    }

    /// The routine version and day a session follows (`None` for a session
    /// that follows none).
    pub fn session_routine(
        &self,
        session: SessionId,
    ) -> Result<
        Option<(
            myos_core::routine::RoutineVersionId,
            Option<myos_core::routine::RoutineDayId>,
        )>,
        Error,
    > {
        type Routine = (Option<[u8; 16]>, Option<[u8; 16]>);
        let row: Option<Routine> = self
            .conn()
            .cached_row(
                "SELECT routine_version_id, routine_day_id FROM workout_session
                 WHERE id = ?1 AND deleted_at IS NULL",
                [blob(session.uuid())],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let (version, day) = row.ok_or(Error::NotFound("session"))?;
        Ok(version.map(|version| {
            (
                Id::from(Uuid::from_bytes(version)),
                day.map(|day| Id::from(Uuid::from_bytes(day))),
            )
        }))
    }

    /// Start and end of a live session.
    pub fn session_times(&self, session: SessionId) -> Result<SessionTimes, Error> {
        let (started_at, ended_at) = self
            .conn()
            .cached_row(
                "SELECT started_at, ended_at FROM workout_session
                 WHERE id = ?1 AND deleted_at IS NULL",
                [blob(session.uuid())],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("session"))?;
        let stamp = |millis: i64| {
            Timestamp::from_millisecond(millis).map_err(|_| Error::OutOfRange("session time"))
        };
        Ok(SessionTimes {
            started_at: stamp(started_at)?,
            ended_at: ended_at.map(stamp).transpose()?,
        })
    }

    /// Live sessions whose training day falls in `span`, with their sets.
    pub fn sessions_in(&self, span: DaySpan) -> Result<SessionsRead, Error> {
        let first = day_number(span.first())?;
        let last = day_number(span.last())?;
        // One read transaction: sessions and sets from the same snapshot.
        let tx = self.conn().unchecked_transaction()?;

        let mut statement = tx.prepare_cached(
            "SELECT id, started_at, day, feel FROM workout_session
             WHERE deleted_at IS NULL AND day BETWEEN ?1 AND ?2
             ORDER BY started_at, id",
        )?;
        let mut rows = statement.query([first, last])?;
        let mut sessions = Vec::new();
        let mut index = HashMap::new();
        let mut undecodable_sessions = 0;
        let mut feelings = HashMap::new();
        while let Some(row) = rows.next()? {
            let id: [u8; 16] = row.get(0)?;
            let (Ok(started_at), Ok(day)) = (
                Timestamp::from_millisecond(row.get(1)?),
                day_from_number(row.get(2)?),
            ) else {
                undecodable_sessions += 1;
                continue;
            };
            index.insert(id, sessions.len());
            // A code from a newer build stays stored and reads as unanswered.
            if let Some(feeling) = row.get::<_, Option<u16>>(3)?.and_then(Feeling::from_code) {
                feelings.insert(id_from(id), feeling);
            }
            sessions.push(Session {
                id: id_from(id),
                started_at,
                day,
                sets: Vec::new(),
            });
        }

        let mut statement = tx.prepare_cached(&format!(
            "SELECT s.session_id, {SET_COLUMNS}
             FROM set_entry s JOIN workout_session w ON w.id = s.session_id
             WHERE s.deleted_at IS NULL AND w.deleted_at IS NULL AND w.day BETWEEN ?1 AND ?2
             ORDER BY s.session_id, s.position, s.id"
        ))?;
        let mut rows = statement.query([first, last])?;
        let mut undecodable_sets = 0;
        while let Some(row) = rows.next()? {
            let session: [u8; 16] = row.get(0)?;
            let Some(&at) = index.get(&session) else {
                continue;
            };
            match decode_set(row, 1)? {
                Some(record) => sessions[at].sets.push(record),
                None => undecodable_sets += 1,
            }
        }
        Ok(SessionsRead {
            sessions,
            undecodable_sets,
            undecodable_sessions,
            feelings,
        })
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use myos_core::session::{SessionOrigin, SetKind, SetRecord};

    use super::*;
    use crate::DatabaseKey;

    fn store_with_set() -> Result<(Store, SessionId), Error> {
        let mut store = Store::open_in_memory(&DatabaseKey::generate()?)?;
        let session = store.start_session(SessionDraft {
            started_at: Timestamp::UNIX_EPOCH,
            day: date(2026, 11, 18),
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })?;
        store.log_set(
            session,
            &SetRecord::new(Id::generate()).with_kind(SetKind::Working),
        )?;
        Ok((store, session))
    }

    #[test]
    fn a_feeling_a_newer_version_wrote_reads_as_unanswered() -> Result<(), Error> {
        let (mut store, session) = store_with_set()?;
        let span =
            DaySpan::new(date(2026, 11, 18), date(2026, 11, 18)).ok_or(Error::OutOfRange("day"))?;
        store.set_session_feeling(session, Some(Feeling::Good))?;
        assert_eq!(
            store.sessions_in(span)?.feelings.get(&session),
            Some(&Feeling::Good)
        );
        store
            .conn
            .execute("UPDATE workout_session SET feel = 5", [])?;
        let read = store.sessions_in(span)?;
        assert!(read.feelings.is_empty());
        assert_eq!(read.sessions.len(), 1, "the session itself still reads");
        Ok(())
    }

    #[test]
    fn values_a_newer_version_wrote_are_counted_not_fatal() -> Result<(), Error> {
        for (column, value) in [
            ("kind", 99_i64),
            ("side", 77),
            ("stroke", 200),
            ("distance_m", 4_294_967_295),
        ] {
            let (store, session) = store_with_set()?;
            let sql = format!("UPDATE set_entry SET {column} = ?1");
            store.conn.execute(&sql, [value])?;
            let read = store.sets_of(session)?;
            let decodable = column == "distance_m";
            assert_eq!(read.undecodable, u32::from(!decodable), "{column}");
            assert_eq!(read.sets.len(), usize::from(decodable), "{column}");
        }
        Ok(())
    }

    #[test]
    fn exercise_refs_follow_the_uuid_version() -> Result<(), Error> {
        let (store, _) = store_with_set()?;
        let src: i64 = store
            .conn
            .query_row("SELECT src FROM exercise_ref", [], |row| row.get(0))?;
        assert_eq!(src, 2, "v7 ids are user exercises");
        Ok(())
    }

    #[test]
    fn read_only_refuses_writes() -> Result<(), Error> {
        let (mut store, session) = store_with_set()?;
        store
            .conn
            .execute("UPDATE sync_state SET read_only = 1", [])?;
        assert!(matches!(
            store.delete_session(session),
            Err(Error::ReadOnly)
        ));
        Ok(())
    }
}
