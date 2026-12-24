//! Plan phases, events, calibration results and suggestions.

use std::time::Duration;

use jiff::Timestamp;
use myos_core::analysis::{BalancePair, Subject};
use myos_core::code::Code;
use myos_core::id::Id;
use myos_core::load::LoadModel;
use myos_core::muscle::{Muscle, Share};
use myos_core::plan::{
    Answer, CalibrationId, CalibrationMeasure, CalibrationProtocol, CalibrationResult, Event,
    EventId, EventKind, EventPriority, FindingContext, Multiplier, Phase, PhaseId, PhaseKind,
    Response, ResponseReason, Suggestion, SuggestionId, SuggestionKind,
};
use myos_core::profile::{Goal, Level};
use myos_core::ranges::RangeModel;
use myos_core::session::Rir;
use myos_core::units::{Distance, Mass};
use myos_core::volume::DaySpan;
use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

use crate::convert::{day_from_number, day_number};
use crate::sync::{self, Entity, Op};
use crate::{CachedRow as _, Error, Store};

/// Rows read with how many could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read<T> {
    /// Decoded rows.
    pub rows: Vec<T>,
    /// Rows with values this build does not understand.
    pub undecodable: u32,
}

impl<T> Default for Read<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            undecodable: 0,
        }
    }
}

const MAX_NAME: usize = 120;
const MAX_INPUTS: usize = 64 * 1024;

/// Calibration value units (`calibration_result.unit`).
const UNIT_GRAMS: u8 = 1;
const UNIT_REPS: u8 = 2;
const UNIT_MILLIS: u8 = 3;
const UNIT_METERS: u8 = 4;

fn code<T: Code>(raw: i64) -> Option<T> {
    u16::try_from(raw).ok().and_then(T::from_code)
}

/// `Ok(None)` for NULL, `Err(())` for a code this build does not know.
fn optional_code<T: Code>(raw: Option<i64>) -> Result<Option<T>, ()> {
    raw.map_or(Ok(None), |raw| code::<T>(raw).map(Some).ok_or(()))
}

fn measure_columns(measure: CalibrationMeasure) -> Result<(i64, u8), Error> {
    Ok(match measure {
        CalibrationMeasure::Load(mass) => (i64::from(mass.grams()), UNIT_GRAMS),
        CalibrationMeasure::Reps(reps) => (i64::from(reps), UNIT_REPS),
        CalibrationMeasure::Time(time) => (
            i64::try_from(time.as_millis()).map_err(|_| Error::OutOfRange("calibration time"))?,
            UNIT_MILLIS,
        ),
        CalibrationMeasure::Distance(distance) => (i64::from(distance.meters()), UNIT_METERS),
    })
}

fn measure_from(value: i64, unit: i64) -> Option<CalibrationMeasure> {
    match u8::try_from(unit).ok()? {
        UNIT_GRAMS => u32::try_from(value)
            .ok()
            .map(|grams| CalibrationMeasure::Load(Mass::from_grams(grams))),
        UNIT_REPS => u16::try_from(value).ok().map(CalibrationMeasure::Reps),
        UNIT_MILLIS => u64::try_from(value)
            .ok()
            .map(|ms| CalibrationMeasure::Time(Duration::from_millis(ms))),
        UNIT_METERS => u32::try_from(value)
            .ok()
            .map(|meters| CalibrationMeasure::Distance(Distance::from_meters(meters))),
        _ => None,
    }
}

/// Bytes of a finding subject (`suggestion.subject`): a kind byte, then
/// the muscle or pair code (u16 BE), the exercise id, or nothing.
pub(crate) fn subject_key(subject: Subject) -> Vec<u8> {
    match subject {
        Subject::Muscle(muscle) => [&[1_u8][..], &muscle.code().to_be_bytes()].concat(),
        Subject::Pair(pair) => [&[2_u8][..], &pair.code().to_be_bytes()].concat(),
        Subject::Exercise(exercise) => [&[3_u8][..], exercise.uuid().as_bytes()].concat(),
        Subject::Week => vec![4],
    }
}

/// Inverse of [`subject_key`]; `None` for unknown kinds or codes.
pub(crate) fn subject_from(bytes: &[u8]) -> Option<Subject> {
    let (&kind, rest) = bytes.split_first()?;
    let code = || <[u8; 2]>::try_from(rest).ok().map(u16::from_be_bytes);
    match kind {
        1 => code().and_then(Muscle::from_code).map(Subject::Muscle),
        2 => code().and_then(BalancePair::from_code).map(Subject::Pair),
        3 => <[u8; 16]>::try_from(rest)
            .ok()
            .map(|id| Subject::Exercise(Id::from(Uuid::from_bytes(id)))),
        4 if rest.is_empty() => Some(Subject::Week),
        _ => None,
    }
}

/// The analysis context of a suggestion row (columns 13 to 21): `Ok(None)`
/// for rows written without one, `Err(())` for one this build cannot read.
fn context_from(row: &Row<'_>) -> Result<Result<Option<FindingContext>, ()>, Error> {
    let subject: Option<Vec<u8>> = row.get(13)?;
    let Some(subject) = subject else {
        return Ok(Ok(None));
    };
    let decoded = (
        subject_from(&subject),
        row.get::<_, Option<i64>>(14)?
            .and_then(|day| day_from_number(day).ok()),
        optional_code::<Goal>(row.get(15)?).ok().flatten(),
        optional_code::<Level>(row.get(16)?).ok().flatten(),
        optional_code::<PhaseKind>(row.get(17)?).ok().flatten(),
        row.get::<_, Option<i64>>(18)?
            .and_then(|band| u8::try_from(band).ok()),
        optional_code::<RangeModel>(row.get(19)?).ok().flatten(),
    );
    let (Some(subject), Some(week), Some(goal), Some(level), Some(phase), Some(band), Some(ranges)) =
        decoded
    else {
        return Ok(Err(()));
    };
    Ok(Ok(Some(FindingContext {
        week,
        subject,
        goal,
        level,
        phase,
        band,
        ranges,
        notify: row.get(20)?,
        estimated: row.get(21)?,
    })))
}

fn decode_phase(row: &Row<'_>) -> Result<Option<(PhaseId, Phase)>, Error> {
    let (Ok(starts_on), Ok(ends_on), Some(kind), Some(volume), Some(intensity)) = (
        day_from_number(row.get(1)?),
        day_from_number(row.get(2)?),
        code::<PhaseKind>(row.get(3)?),
        u16::try_from(row.get::<_, i64>(4)?)
            .ok()
            .and_then(Multiplier::from_basis_points),
        u16::try_from(row.get::<_, i64>(5)?)
            .ok()
            .and_then(Multiplier::from_basis_points),
    ) else {
        return Ok(None);
    };
    Ok(Some((
        Id::from(Uuid::from_bytes(row.get(0)?)),
        Phase {
            starts_on,
            ends_on,
            kind,
            volume,
            intensity,
        },
    )))
}

/// Day columns of an event (`on_day`, `ends_on`), checking its name and
/// that it does not end before it starts.
fn event_columns(event: &Event) -> Result<(i64, Option<i64>), Error> {
    if event.name.trim().is_empty() || event.name.chars().count() > MAX_NAME {
        return Err(Error::OutOfRange("event name"));
    }
    if event.ends_on.is_some_and(|end| end < event.on) {
        return Err(Error::OutOfRange("event days"));
    }
    let day = day_number(event.on)?;
    let ends_on = event
        .ends_on
        .filter(|end| *end > event.on)
        .map(day_number)
        .transpose()?;
    Ok((day, ends_on))
}

fn decode_event(row: &Row<'_>) -> Result<Option<(EventId, Event)>, Error> {
    let ends_on = row
        .get::<_, Option<i64>>(5)?
        .map(day_from_number)
        .transpose();
    let decoded = (
        day_from_number(row.get(1)?),
        code::<EventKind>(row.get(2)?),
        code::<EventPriority>(row.get(3)?),
        ends_on,
    );
    let (Ok(on), Some(kind), Some(priority), Ok(ends_on)) = decoded else {
        return Ok(None);
    };
    Ok(Some((
        Id::from(Uuid::from_bytes(row.get(0)?)),
        Event {
            on,
            ends_on,
            kind,
            priority,
            name: row.get(4)?,
        },
    )))
}

impl Store {
    /// Add a plan phase.
    pub fn add_phase(&mut self, phase: Phase) -> Result<PhaseId, Error> {
        let starts_on = day_number(phase.starts_on)?;
        let ends_on = day_number(phase.ends_on)?;
        if ends_on < starts_on {
            return Err(Error::OutOfRange("phase dates"));
        }
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO plan_phase
                   (id, starts_on, ends_on, kind, volume_mult_bp, intensity_mult_bp,
                    hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id.as_bytes().as_slice(),
                    starts_on,
                    ends_on,
                    phase.kind.code(),
                    phase.volume.basis_points(),
                    phase.intensity.basis_points(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::PlanPhase, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Live phases overlapping `span`, by start day.
    pub fn phases_in(&self, span: DaySpan) -> Result<Read<(PhaseId, Phase)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, starts_on, ends_on, kind, volume_mult_bp, intensity_mult_bp
             FROM plan_phase
             WHERE deleted_at IS NULL AND starts_on <= ?2 AND ends_on >= ?1
             ORDER BY starts_on, id",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut read = Read::default();
        while let Some(row) = rows.next()? {
            match decode_phase(row)? {
                Some(phase) => read.rows.push(phase),
                None => read.undecodable += 1,
            }
        }
        Ok(read)
    }

    /// Tombstone a phase.
    pub fn delete_phase(&mut self, phase: PhaseId) -> Result<(), Error> {
        self.tombstone_plan_row("plan_phase", Entity::PlanPhase, phase.uuid(), "live phase")
    }

    /// Change a live phase.
    pub fn update_phase(&mut self, id: PhaseId, phase: Phase) -> Result<(), Error> {
        let starts_on = day_number(phase.starts_on)?;
        let ends_on = day_number(phase.ends_on)?;
        if ends_on < starts_on {
            return Err(Error::OutOfRange("phase dates"));
        }
        let uuid = id.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE plan_phase
                 SET starts_on = ?2, ends_on = ?3, kind = ?4, volume_mult_bp = ?5,
                     intensity_mult_bp = ?6, hlc = ?7, node = ?8, local_seq = ?9
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    uuid.as_bytes().as_slice(),
                    starts_on,
                    ends_on,
                    phase.kind.code(),
                    phase.volume.basis_points(),
                    phase.intensity.basis_points(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live phase"));
            }
            sync::enqueue(tx, Entity::PlanPhase, uuid, Op::Upsert, stamp)
        })
    }

    /// A live phase; `None` when deleted, missing or unreadable here.
    pub fn phase(&self, id: PhaseId) -> Result<Option<Phase>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, starts_on, ends_on, kind, volume_mult_bp, intensity_mult_bp
             FROM plan_phase WHERE id = ?1 AND deleted_at IS NULL",
        )?;
        let mut rows = statement.query([id.uuid().as_bytes().as_slice()])?;
        match rows.next()? {
            Some(row) => Ok(decode_phase(row)?.map(|(_, phase)| phase)),
            None => Ok(None),
        }
    }

    /// Add an event.
    pub fn add_event(&mut self, event: &Event) -> Result<EventId, Error> {
        let (day, ends_on) = event_columns(event)?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO plan_event
                   (id, on_day, kind, priority, name, ends_on, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id.as_bytes().as_slice(),
                    day,
                    event.kind.code(),
                    event.priority.code(),
                    event.name,
                    ends_on,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::PlanEvent, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Change a live event.
    pub fn update_event(&mut self, id: EventId, event: &Event) -> Result<(), Error> {
        let (day, ends_on) = event_columns(event)?;
        let uuid = id.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE plan_event
                 SET on_day = ?2, kind = ?3, priority = ?4, name = ?5, ends_on = ?6,
                     hlc = ?7, node = ?8, local_seq = ?9
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    uuid.as_bytes().as_slice(),
                    day,
                    event.kind.code(),
                    event.priority.code(),
                    event.name,
                    ends_on,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live event"));
            }
            sync::enqueue(tx, Entity::PlanEvent, uuid, Op::Upsert, stamp)
        })
    }

    /// Live events on a day in `span` (or lasting into it), by day.
    pub fn events_in(&self, span: DaySpan) -> Result<Read<(EventId, Event)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, on_day, kind, priority, name, ends_on FROM plan_event
             WHERE deleted_at IS NULL AND on_day <= ?2 AND max(on_day, coalesce(ends_on, on_day)) >= ?1
             ORDER BY on_day, id",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut read = Read::default();
        while let Some(row) = rows.next()? {
            match decode_event(row)? {
                Some(event) => read.rows.push(event),
                None => read.undecodable += 1,
            }
        }
        Ok(read)
    }

    /// A live event; `None` when deleted, missing or unreadable here.
    pub fn event(&self, id: EventId) -> Result<Option<Event>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, on_day, kind, priority, name, ends_on FROM plan_event
             WHERE id = ?1 AND deleted_at IS NULL",
        )?;
        let mut rows = statement.query([id.uuid().as_bytes().as_slice()])?;
        match rows.next()? {
            Some(row) => Ok(decode_event(row)?.map(|(_, event)| event)),
            None => Ok(None),
        }
    }

    /// Tombstone an event.
    pub fn delete_event(&mut self, event: EventId) -> Result<(), Error> {
        self.tombstone_plan_row("plan_event", Entity::PlanEvent, event.uuid(), "live event")
    }

    /// Record a calibration result.
    pub fn record_calibration(
        &mut self,
        result: &CalibrationResult,
    ) -> Result<CalibrationId, Error> {
        let day = day_number(result.day)?;
        let (value, unit) = measure_columns(result.measure)?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO calibration_result
                   (id, set_id, exercise_id, day, protocol, value, unit, rir_declared,
                    hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id.as_bytes().as_slice(),
                    result.set.map(|set| *set.uuid().as_bytes()),
                    result.exercise.uuid().as_bytes().as_slice(),
                    day,
                    result.protocol.code(),
                    value,
                    unit,
                    result.rir.map(Rir::get),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::CalibrationResult, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Live calibration results of an exercise, oldest first.
    pub fn calibrations_of(
        &self,
        exercise: myos_core::exercise::ExerciseId,
    ) -> Result<Read<(CalibrationId, CalibrationResult)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, set_id, day, protocol, value, unit, rir_declared
             FROM calibration_result
             WHERE deleted_at IS NULL AND exercise_id = ?1
             ORDER BY day, id",
        )?;
        let mut rows = statement.query([exercise.uuid().as_bytes().as_slice()])?;
        let mut read = Read::default();
        while let Some(row) = rows.next()? {
            let rir = row.get::<_, Option<i64>>(6)?.map_or(Some(None), |raw| {
                u8::try_from(raw).ok().and_then(Rir::new).map(Some)
            });
            let decoded = (
                day_from_number(row.get(2)?),
                code::<CalibrationProtocol>(row.get(3)?),
                measure_from(row.get(4)?, row.get(5)?),
                rir,
            );
            let (Ok(day), Some(protocol), Some(measure), Some(rir)) = decoded else {
                read.undecodable += 1;
                continue;
            };
            read.rows.push((
                Id::from(Uuid::from_bytes(row.get(0)?)),
                CalibrationResult {
                    exercise,
                    day,
                    protocol,
                    measure,
                    rir,
                    set: row
                        .get::<_, Option<[u8; 16]>>(1)?
                        .map(|bytes| Id::from(Uuid::from_bytes(bytes))),
                },
            ));
        }
        Ok(read)
    }

    /// Store a suggestion the engine produced.
    pub fn record_suggestion(&mut self, suggestion: &Suggestion) -> Result<SuggestionId, Error> {
        if suggestion.inputs.len() > MAX_INPUTS {
            return Err(Error::OutOfRange("suggestion inputs"));
        }
        let context = suggestion.context.as_ref();
        let week_day = context
            .map(|context| day_number(context.week))
            .transpose()?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO suggestion
                   (id, created_at, rule, rule_version, model, muscle, kind, confidence_bp,
                    inputs, subject, week_day, goal, level, phase, band, range_model, notify,
                    estimated, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                         ?17, ?18, ?19, ?20, ?21)",
                params![
                    id.as_bytes().as_slice(),
                    suggestion.created_at.as_millisecond(),
                    suggestion.rule,
                    suggestion.rule_version,
                    suggestion.model.code(),
                    suggestion.muscle.map(Muscle::code),
                    suggestion.kind.code(),
                    suggestion.confidence.basis_points(),
                    suggestion.inputs,
                    context.map(|context| subject_key(context.subject)),
                    week_day,
                    context.map(|context| context.goal.code()),
                    context.map(|context| context.level.code()),
                    context.map(|context| context.phase.code()),
                    context.map(|context| context.band),
                    context.map(|context| context.ranges.code()),
                    context.is_some_and(|context| context.notify),
                    context.is_some_and(|context| context.estimated),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::Suggestion, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Answer a suggestion. Answers are appended: the latest one is current
    /// and earlier ones stay as history. A snooze needs its end, other
    /// answers have none. The week, goal, level, phase and the muscle's
    /// volume at the time (on the user's clock, `tz_offset_min` minutes from
    /// UTC) are kept with the answer for the dataset.
    pub fn answer_suggestion(
        &mut self,
        suggestion: SuggestionId,
        answer: Answer,
        tz_offset_min: i16,
    ) -> Result<(), Error> {
        if (answer.response == Response::Snoozed) != answer.snooze_until.is_some() {
            return Err(Error::OutOfRange("snooze end"));
        }
        let suggestion_id = suggestion.uuid();
        let muscle: Option<Option<i64>> = self
            .conn()
            .cached_row(
                "SELECT muscle FROM suggestion WHERE id = ?1 AND deleted_at IS NULL",
                [suggestion_id.as_bytes().as_slice()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(muscle) = muscle else {
            return Err(Error::NotFound("live suggestion"));
        };
        let context = self.answer_context(
            muscle
                .and_then(|code| u16::try_from(code).ok())
                .and_then(Muscle::from_code),
            answer.at,
            tz_offset_min,
        )?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM suggestion WHERE id = ?1 AND deleted_at IS NULL",
                    [suggestion_id.as_bytes().as_slice()],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(Error::NotFound("live suggestion"));
            }
            tx.execute(
                "INSERT INTO suggestion_response
                   (id, suggestion_id, response, reason, at, snooze_until, context,
                    hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id.as_bytes().as_slice(),
                    suggestion_id.as_bytes().as_slice(),
                    answer.response.code(),
                    answer.reason.map(ResponseReason::code),
                    answer.at.as_millisecond(),
                    answer.snooze_until.map(Timestamp::as_millisecond),
                    context,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::SuggestionResponse, id, Op::Upsert, stamp)
        })
    }

    /// Live suggestions created at or after `since`, newest first, each with
    /// its latest answer.
    pub fn suggestions_since(
        &self,
        since: Timestamp,
    ) -> Result<Read<(SuggestionId, Suggestion, Option<Answer>)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT s.id, s.created_at, s.rule, s.rule_version, s.model, s.muscle, s.kind,
                    s.confidence_bp, s.inputs, r.response, r.reason, r.at, r.snooze_until,
                    s.subject, s.week_day, s.goal, s.level, s.phase, s.band, s.range_model,
                    s.notify, s.estimated
             FROM suggestion s
             LEFT JOIN suggestion_response r ON r.id = (
               SELECT id FROM suggestion_response
               WHERE suggestion_id = s.id AND deleted_at IS NULL
               ORDER BY at DESC, hlc DESC, id DESC LIMIT 1)
             WHERE s.deleted_at IS NULL AND s.created_at >= ?1
             ORDER BY s.created_at DESC, s.id DESC",
        )?;
        let mut rows = statement.query([since.as_millisecond()])?;
        let mut read = Read::default();
        while let Some(row) = rows.next()? {
            let muscle = optional_code::<Muscle>(row.get(5)?);
            let answer = match row.get::<_, Option<i64>>(9)? {
                None => Some(None),
                Some(raw) => {
                    let reason = optional_code::<ResponseReason>(row.get(10)?);
                    let at = Timestamp::from_millisecond(row.get(11)?).ok();
                    let snooze_until = row
                        .get::<_, Option<i64>>(12)?
                        .map(Timestamp::from_millisecond)
                        .transpose()
                        .ok();
                    match (code::<Response>(raw), reason, at, snooze_until) {
                        (Some(response), Ok(reason), Some(at), Some(snooze_until)) => {
                            Some(Some(Answer {
                                response,
                                reason,
                                at,
                                snooze_until,
                            }))
                        }
                        // An answer this build cannot read: shown as unanswered
                        // rather than hiding the suggestion.
                        _ => Some(None),
                    }
                }
            };
            let decoded = (
                Timestamp::from_millisecond(row.get(1)?),
                u16::try_from(row.get::<_, i64>(2)?),
                u16::try_from(row.get::<_, i64>(3)?),
                code::<LoadModel>(row.get(4)?),
                muscle,
                code::<SuggestionKind>(row.get(6)?),
                u16::try_from(row.get::<_, i64>(7)?)
                    .ok()
                    .and_then(Share::from_basis_points),
                answer,
                context_from(row)?,
            );
            let (
                Ok(created_at),
                Ok(rule),
                Ok(rule_version),
                Some(model),
                Ok(muscle),
                Some(kind),
                Some(confidence),
                Some(answer),
                Ok(context),
            ) = decoded
            else {
                read.undecodable += 1;
                continue;
            };
            read.rows.push((
                Id::from(Uuid::from_bytes(row.get(0)?)),
                Suggestion {
                    created_at,
                    rule,
                    rule_version,
                    model,
                    muscle,
                    kind,
                    confidence,
                    inputs: row.get(8)?,
                    context,
                },
                answer,
            ));
        }
        Ok(read)
    }

    fn tombstone_plan_row(
        &mut self,
        table: &'static str,
        entity: Entity,
        id: Uuid,
        what: &'static str,
    ) -> Result<(), Error> {
        // `table` is one of this module's literals, never user input.
        let sql = format!(
            "UPDATE {table} SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
             WHERE id = ?1 AND deleted_at IS NULL"
        );
        self.write(|tx, stamp| {
            let changed = tx.execute(
                &sql,
                params![
                    id.as_bytes().as_slice(),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound(what));
            }
            sync::enqueue(tx, entity, id, Op::Delete, stamp)
        })
    }
}
