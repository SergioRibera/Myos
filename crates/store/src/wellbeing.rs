//! Daily check-in and menstrual cycle tracking.
//!
//! Check-ins are for every user. Cycle tables are written only while the
//! profile's sex is female and `cycle_settings.tracking` is on
//! ([`Error::CycleUnavailable`] otherwise); reads work regardless, so data
//! synced from another device stays visible until the user deletes it.
//! Every row is keyed by its day (natural-key ids), so the same day logged
//! on two devices merges into one row.

use std::time::Duration;

use jiff::civil::Date;
use myos_core::code::Code;
use myos_core::cycle::{
    Contraception, CycleContext, CycleDayLog, CycleRules, CycleSettings, CycleStatus, DayInCycle,
    DayState, Flow, LifeStage, Outlook, Period, PeriodSource, Regularity, Symptom, Toggle,
};
use myos_core::profile::Sex;
use myos_core::volume::DaySpan;
use myos_core::wellbeing::{
    AvailabilityModel, Capacity, CheckInSource, DailyCheckIn, DayAvailability, Score,
};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

use crate::convert::{day_from_number, day_number};
use crate::profile::{upsert_op, user_key};
use crate::sync::{self, Entity, Op};
use crate::tlv::Tlv;
use crate::{CachedRow as _, Error, Stamp, Store, ids};

/// Why a cycle write is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleUnavailable {
    /// Cycle tracking exists only for a female profile.
    NotFemale,
    /// Tracking is not turned on.
    TrackingOff,
}

impl std::fmt::Display for CycleUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotFemale => "cycle tracking needs a female profile",
            Self::TrackingOff => "cycle tracking is off",
        })
    }
}

impl std::error::Error for CycleUnavailable {}

/// Rows read with how many could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows<T> {
    /// Decoded rows, oldest first.
    pub rows: Vec<T>,
    /// Rows with values this build does not understand.
    pub undecodable: u32,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            undecodable: 0,
        }
    }
}

/// Size limit of a stored symptom list.
const SYMPTOMS_LIMIT: usize = 256;
/// Days ahead [`Store::publish_cycle_status`] writes at most.
pub const MAX_STATUS_DAYS: u16 = 45;

const fn blob(id: Uuid) -> [u8; 16] {
    *id.as_bytes()
}

fn natural_day(tx: &Transaction<'_>, entity: Entity, day: i64) -> Result<Uuid, Error> {
    let key = user_key(tx)?;
    Ok(ids::natural(&key, entity, &[&day.to_be_bytes()]))
}

/// A stored optional code: `Ok(None)` for NULL or 0, `Err(())` for a code
/// this build does not know.
fn optional_code<T: Code>(raw: Option<i64>) -> Result<Option<T>, ()> {
    match raw {
        None | Some(0) => Ok(None),
        Some(raw) => u16::try_from(raw)
            .ok()
            .and_then(T::from_code)
            .map(Some)
            .ok_or(()),
    }
}

fn score(raw: Option<i64>) -> Result<Option<Score>, ()> {
    raw.map(|raw| u8::try_from(raw).ok().and_then(Score::new).ok_or(()))
        .transpose()
}

fn encode_symptoms(log: &CycleDayLog) -> Option<Vec<u8>> {
    let mut codes: Vec<u16> = log
        .symptoms
        .iter()
        .map(|symptom| symptom.code())
        .chain(log.unknown_symptoms.iter().copied())
        .collect();
    codes.sort_unstable();
    codes.dedup();
    if codes.is_empty() {
        return None;
    }
    let mut record = Tlv::default();
    for (tag, code) in (1_u16..).zip(codes) {
        record.put_uint(tag, u64::from(code));
    }
    Some(record.encode())
}

fn decode_symptoms(bytes: &[u8]) -> Option<(Vec<Symptom>, Vec<u16>)> {
    let record = Tlv::decode(bytes, SYMPTOMS_LIMIT).ok()?;
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for tag in record.tags() {
        let code = u16::try_from(record.uint(tag).ok()??).ok()?;
        match Symptom::from_code(code) {
            Some(symptom) => known.push(symptom),
            None => unknown.push(code),
        }
    }
    Some((known, unknown))
}

fn decode_check_in(row: &Row<'_>) -> Result<Option<DailyCheckIn>, Error> {
    let Ok(day) = day_from_number(row.get(0)?) else {
        return Ok(None);
    };
    let scores = (1..=5)
        .map(|at| row.get::<_, Option<i64>>(at).map(score))
        .collect::<Result<Vec<_>, _>>()?;
    let [
        Ok(energy),
        Ok(mood),
        Ok(stress),
        Ok(soreness),
        Ok(sleep_quality),
    ] = scores[..]
    else {
        return Ok(None);
    };
    let sleep = row
        .get::<_, Option<i64>>(6)?
        .map(|minutes| u64::try_from(minutes).map(|minutes| Duration::from_secs(minutes * 60)));
    let Ok(sleep) = sleep.transpose() else {
        return Ok(None);
    };
    let source = match optional_code::<CheckInSource>(row.get(7)?) {
        Ok(source) => source.unwrap_or_default(),
        Err(()) => return Ok(None),
    };
    Ok(Some(DailyCheckIn {
        day,
        energy,
        mood,
        stress,
        soreness,
        sleep_quality,
        sleep,
        source,
        note: row.get(8)?,
    }))
}

fn decode_period(row: &Row<'_>) -> Result<Option<Period>, Error> {
    let (Ok(start), end) = (day_from_number(row.get(0)?), row.get::<_, Option<i64>>(1)?) else {
        return Ok(None);
    };
    let Ok(end) = end.map(day_from_number).transpose() else {
        return Ok(None);
    };
    let Ok(source) = optional_code::<PeriodSource>(row.get(2)?) else {
        return Ok(None);
    };
    Ok(Some(Period {
        start,
        end,
        source: source.unwrap_or_default(),
        external_ref: row.get(3)?,
        note: row.get(4)?,
    }))
}

fn decode_day_log(row: &Row<'_>) -> Result<Option<CycleDayLog>, Error> {
    let Ok(day) = day_from_number(row.get(0)?) else {
        return Ok(None);
    };
    let (Ok(flow), Ok(pain)) = (optional_code::<Flow>(row.get(1)?), score(row.get(2)?)) else {
        return Ok(None);
    };
    let (symptoms, unknown_symptoms) = match row.get::<_, Option<Vec<u8>>>(3)? {
        None => (Vec::new(), Vec::new()),
        Some(bytes) => match decode_symptoms(&bytes) {
            Some(decoded) => decoded,
            None => return Ok(None),
        },
    };
    Ok(Some(CycleDayLog {
        day,
        flow,
        pain,
        symptoms,
        unknown_symptoms,
        note: row.get(4)?,
    }))
}

/// Tombstone the live row `id` of `table`; `false` when there is none.
fn tombstone(
    tx: &Transaction<'_>,
    table: &'static str,
    entity: Entity,
    id: Uuid,
    stamp: Stamp,
) -> Result<bool, Error> {
    let changed = tx.execute(
        &format!(
            "UPDATE {table} SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
             WHERE id = ?1 AND deleted_at IS NULL"
        ),
        params![
            blob(id),
            stamp.now_millis,
            sync::sql_hlc(stamp.hlc)?,
            stamp.node,
            stamp.local_seq,
        ],
    )?;
    if changed > 0 {
        sync::enqueue(tx, entity, id, Op::Delete, stamp)?;
    }
    Ok(changed > 0)
}

impl Store {
    /// Record (or replace) the check-in of its day.
    pub fn set_check_in(&mut self, check_in: &DailyCheckIn) -> Result<(), Error> {
        check_in.validate()?;
        let day = day_number(check_in.day)?;
        let sleep = check_in
            .sleep
            .map(|sleep| i64::try_from(sleep.as_secs() / 60))
            .transpose()
            .map_err(|_| Error::OutOfRange("sleep"))?;
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::DailyCheckIn, day)?;
            let op = upsert_op(tx, "daily_checkin", id)?;
            tx.execute(
                "INSERT INTO daily_checkin
                   (id, day, energy, mood, stress, soreness, sleep_quality, sleep_min, source,
                    note, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT (id) DO UPDATE SET
                   day = excluded.day, energy = excluded.energy, mood = excluded.mood,
                   stress = excluded.stress, soreness = excluded.soreness,
                   sleep_quality = excluded.sleep_quality, sleep_min = excluded.sleep_min,
                   source = excluded.source, note = excluded.note, hlc = excluded.hlc,
                   node = excluded.node, local_seq = excluded.local_seq, deleted_at = NULL",
                params![
                    blob(id),
                    day,
                    check_in.energy.map(Score::get),
                    check_in.mood.map(Score::get),
                    check_in.stress.map(Score::get),
                    check_in.soreness.map(Score::get),
                    check_in.sleep_quality.map(Score::get),
                    sleep,
                    check_in.source.code(),
                    check_in.note,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::DailyCheckIn, id, op, stamp)
        })
    }

    /// Check-ins of the days in `span`, one per day (newest write wins when
    /// two pre-login rows of the same day coexist).
    pub fn check_ins(&self, span: DaySpan) -> Result<Rows<DailyCheckIn>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, energy, mood, stress, soreness, sleep_quality, sleep_min, source, note
             FROM daily_checkin
             WHERE deleted_at IS NULL AND day BETWEEN ?1 AND ?2
             ORDER BY day, hlc DESC, node DESC",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut read = Rows::default();
        let mut last_day = None;
        while let Some(row) = rows.next()? {
            let day: i64 = row.get(0)?;
            if last_day == Some(day) {
                continue;
            }
            last_day = Some(day);
            match decode_check_in(row)? {
                Some(check_in) => read.rows.push(check_in),
                None => read.undecodable += 1,
            }
        }
        Ok(read)
    }

    /// Check-in of `day`.
    pub fn check_in(&self, day: Date) -> Result<Option<DailyCheckIn>, Error> {
        let span = DaySpan::new(day, day).ok_or(Error::OutOfRange("day"))?;
        Ok(self.check_ins(span)?.rows.pop())
    }

    /// Delete the check-in of `day`.
    pub fn delete_check_in(&mut self, day: Date) -> Result<(), Error> {
        let day = day_number(day)?;
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::DailyCheckIn, day)?;
            if tombstone(tx, "daily_checkin", Entity::DailyCheckIn, id, stamp)? {
                Ok(())
            } else {
                Err(Error::NotFound("check-in"))
            }
        })
    }

    /// Cycle settings; defaults (tracking unset) until written.
    pub fn cycle_settings(&self) -> Result<CycleSettings, Error> {
        type Columns = (Option<i64>, Option<u8>, Option<u8>, Option<u8>, Option<i64>);
        let read: Option<Columns> = self
            .conn()
            .cached_row(
                "SELECT tracking, typical_cycle_days, typical_period_days, notify_lead_days,
                        adjust_training
                 FROM cycle_settings WHERE id = ?1 AND deleted_at IS NULL",
                [ids::CYCLE_SETTINGS.as_bytes().as_slice()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()?;
        Ok(read.map_or_else(
            CycleSettings::default,
            |(tracking, cycle, period, lead, adjust)| CycleSettings {
                // A code from a newer build reads as unset (off).
                tracking: optional_code::<Toggle>(tracking).unwrap_or(None),
                typical_cycle_days: cycle,
                typical_period_days: period,
                notify_lead_days: lead,
                adjust_training: optional_code::<Toggle>(adjust).unwrap_or(None),
            },
        ))
    }

    /// Why cycle writes are refused, if they are.
    pub fn cycle_unavailable(&self) -> Result<Option<CycleUnavailable>, Error> {
        if self.profile()?.sex != Some(Sex::Female) {
            return Ok(Some(CycleUnavailable::NotFemale));
        }
        if !self.cycle_settings()?.is_tracking() {
            return Ok(Some(CycleUnavailable::TrackingOff));
        }
        Ok(None)
    }

    fn require_cycle(&self) -> Result<(), Error> {
        self.cycle_unavailable()?
            .map_or(Ok(()), |reason| Err(Error::CycleUnavailable(reason)))
    }

    /// Replace the cycle settings. Refused unless the profile is female;
    /// turning tracking off is the only way to stop forecasts without
    /// deleting the data.
    pub fn set_cycle_settings(&mut self, settings: &CycleSettings) -> Result<(), Error> {
        settings.validate()?;
        if self.profile()?.sex != Some(Sex::Female) {
            return Err(Error::CycleUnavailable(CycleUnavailable::NotFemale));
        }
        let id = ids::CYCLE_SETTINGS;
        self.write(|tx, stamp| {
            let op = upsert_op(tx, "cycle_settings", id)?;
            tx.execute(
                "INSERT INTO cycle_settings
                   (id, tracking, typical_cycle_days, typical_period_days, notify_lead_days,
                    adjust_training, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET
                   tracking = excluded.tracking,
                   typical_cycle_days = excluded.typical_cycle_days,
                   typical_period_days = excluded.typical_period_days,
                   notify_lead_days = excluded.notify_lead_days,
                   adjust_training = excluded.adjust_training, hlc = excluded.hlc,
                   node = excluded.node, local_seq = excluded.local_seq, deleted_at = NULL",
                params![
                    blob(id),
                    settings.tracking.map_or(0, Toggle::code),
                    settings.typical_cycle_days,
                    settings.typical_period_days,
                    settings.notify_lead_days,
                    settings.adjust_training.map_or(0, Toggle::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::CycleSettings, id, op, stamp)
        })
    }

    /// Set the cycle context from `context.from` on (replaces the entry of
    /// that day).
    pub fn set_cycle_context(&mut self, context: &CycleContext) -> Result<(), Error> {
        self.require_cycle()?;
        let from = day_number(context.from)?;
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::CycleContext, from)?;
            let op = upsert_op(tx, "cycle_context", id)?;
            tx.execute(
                "INSERT INTO cycle_context
                   (id, from_day, contraception, regularity, life_stage, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (id) DO UPDATE SET
                   contraception = excluded.contraception, regularity = excluded.regularity,
                   life_stage = excluded.life_stage, hlc = excluded.hlc, node = excluded.node,
                   local_seq = excluded.local_seq, deleted_at = NULL",
                params![
                    blob(id),
                    from,
                    context.contraception.map_or(0, Contraception::code),
                    context.regularity.map_or(0, Regularity::code),
                    context.life_stage.map_or(0, LifeStage::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::CycleContext, id, op, stamp)
        })
    }

    /// The context series, oldest first. An entry with a code this build
    /// does not know is counted and left out.
    pub fn cycle_contexts(&self) -> Result<Rows<CycleContext>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT from_day, contraception, regularity, life_stage FROM cycle_context
             WHERE deleted_at IS NULL ORDER BY from_day, hlc DESC, node DESC",
        )?;
        let mut rows = statement.query([])?;
        let mut read = Rows::default();
        let mut last = None;
        while let Some(row) = rows.next()? {
            let from_day: i64 = row.get(0)?;
            if last == Some(from_day) {
                continue;
            }
            last = Some(from_day);
            let (Ok(from), Ok(contraception), Ok(regularity), Ok(life_stage)) = (
                day_from_number(from_day),
                optional_code::<Contraception>(row.get(1)?),
                optional_code::<Regularity>(row.get(2)?),
                optional_code::<LifeStage>(row.get(3)?),
            ) else {
                read.undecodable += 1;
                continue;
            };
            read.rows.push(CycleContext {
                from,
                contraception,
                regularity,
                life_stage,
            });
        }
        Ok(read)
    }

    /// Record a period (replaces the one starting the same day).
    pub fn record_period(&mut self, period: &Period) -> Result<(), Error> {
        period.validate()?;
        self.require_cycle()?;
        let start = day_number(period.start)?;
        let end = period.end.map(day_number).transpose()?;
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::CyclePeriod, start)?;
            let op = upsert_op(tx, "cycle_period", id)?;
            tx.execute(
                "INSERT INTO cycle_period
                   (id, start_day, end_day, source, external_ref, note, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET
                   end_day = excluded.end_day, source = excluded.source,
                   external_ref = excluded.external_ref, note = excluded.note,
                   hlc = excluded.hlc, node = excluded.node, local_seq = excluded.local_seq,
                   deleted_at = NULL",
                params![
                    blob(id),
                    start,
                    end,
                    period.source.code(),
                    period.external_ref,
                    period.note,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::CyclePeriod, id, op, stamp)
        })
    }

    /// Delete the period starting on `start`.
    pub fn delete_period(&mut self, start: Date) -> Result<(), Error> {
        self.require_cycle()?;
        let start = day_number(start)?;
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::CyclePeriod, start)?;
            if tombstone(tx, "cycle_period", Entity::CyclePeriod, id, stamp)? {
                Ok(())
            } else {
                Err(Error::NotFound("period"))
            }
        })
    }

    /// Every logged period, oldest first.
    pub fn periods(&self) -> Result<Rows<Period>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT start_day, end_day, source, external_ref, note FROM cycle_period
             WHERE deleted_at IS NULL ORDER BY start_day, hlc DESC, node DESC",
        )?;
        let mut rows = statement.query([])?;
        let mut read = Rows::default();
        let mut last = None;
        while let Some(row) = rows.next()? {
            let start: i64 = row.get(0)?;
            if last == Some(start) {
                continue;
            }
            last = Some(start);
            match decode_period(row)? {
                Some(period) => read.rows.push(period),
                None => read.undecodable += 1,
            }
        }
        Ok(read)
    }

    /// Record (or replace) what the user logged about `log.day`.
    pub fn set_cycle_day(&mut self, log: &CycleDayLog) -> Result<(), Error> {
        log.validate()?;
        self.require_cycle()?;
        let day = day_number(log.day)?;
        let symptoms = encode_symptoms(log);
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::CycleDay, day)?;
            let op = upsert_op(tx, "cycle_day", id)?;
            tx.execute(
                "INSERT INTO cycle_day (id, day, flow, pain, symptoms, note, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET
                   flow = excluded.flow, pain = excluded.pain, symptoms = excluded.symptoms,
                   note = excluded.note, hlc = excluded.hlc, node = excluded.node,
                   local_seq = excluded.local_seq, deleted_at = NULL",
                params![
                    blob(id),
                    day,
                    log.flow.map(Flow::code),
                    log.pain.map(Score::get),
                    symptoms,
                    log.note,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::CycleDay, id, op, stamp)
        })
    }

    /// Delete the log of `day`.
    pub fn delete_cycle_day(&mut self, day: Date) -> Result<(), Error> {
        self.require_cycle()?;
        let day = day_number(day)?;
        self.write(|tx, stamp| {
            let id = natural_day(tx, Entity::CycleDay, day)?;
            if tombstone(tx, "cycle_day", Entity::CycleDay, id, stamp)? {
                Ok(())
            } else {
                Err(Error::NotFound("cycle day"))
            }
        })
    }

    /// Logs of the days in `span`.
    pub fn cycle_days(&self, span: DaySpan) -> Result<Rows<CycleDayLog>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, flow, pain, symptoms, note FROM cycle_day
             WHERE deleted_at IS NULL AND day BETWEEN ?1 AND ?2
             ORDER BY day, hlc DESC, node DESC",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut read = Rows::default();
        let mut last = None;
        while let Some(row) = rows.next()? {
            let day: i64 = row.get(0)?;
            if last == Some(day) {
                continue;
            }
            last = Some(day);
            match decode_day_log(row)? {
                Some(log) => read.rows.push(log),
                None => read.undecodable += 1,
            }
        }
        Ok(read)
    }

    /// Forecast of the next period on `today` under the current rules.
    pub fn cycle_outlook(&self, today: Date) -> Result<Outlook, Error> {
        let settings = self.cycle_settings()?;
        let tracking = self.profile()?.sex == Some(Sex::Female) && settings.is_tracking();
        if !tracking {
            return Ok(Outlook::None(myos_core::cycle::NoForecast::NotTracking));
        }
        Ok(CycleRules::default().outlook(
            &settings,
            &self.cycle_contexts()?.rows,
            &self.periods()?.rows,
            today,
        ))
    }

    /// Forecast of the next period on `today` from the cycle rows alone,
    /// for a copy of a client's data read under a full cycle grant (the
    /// copy holds every `cycle_*` table but not the profile, and the client
    /// only writes them while tracking).
    pub fn shared_cycle_outlook(&self, today: Date) -> Result<Outlook, Error> {
        Ok(CycleRules::default().outlook(
            &self.cycle_settings()?,
            &self.cycle_contexts()?.rows,
            &self.periods()?.rows,
            today,
        ))
    }

    /// Where `day` sits in the cycle, with the forecast made on `today`.
    pub fn day_in_cycle(&self, day: Date, today: Date) -> Result<DayInCycle, Error> {
        let outlook = self.cycle_outlook(today)?;
        Ok(CycleRules::default().day_in_cycle(&self.periods()?.rows, &outlook, day))
    }

    /// Statuses of `today` and the `days` after it, as a professional with
    /// limited consent would see them; nothing when tracking is off.
    pub fn cycle_statuses(&self, today: Date, days: u16) -> Result<Vec<CycleStatus>, Error> {
        let outlook = self.cycle_outlook(today)?;
        if matches!(
            outlook,
            Outlook::None(myos_core::cycle::NoForecast::NotTracking)
        ) {
            return Ok(Vec::new());
        }
        let settings = self.cycle_settings()?;
        let periods = self.periods()?.rows;
        let last = today
            .checked_add(jiff::Span::new().days(i64::from(days.min(MAX_STATUS_DAYS))))
            .map_err(|_| Error::OutOfRange("day"))?;
        let span = DaySpan::new(today, last).ok_or(Error::OutOfRange("day"))?;
        let logs = self.cycle_days(span)?.rows;
        let rules = CycleRules::default();
        let mut out = Vec::new();
        let mut day = today;
        while day <= last {
            let log = logs.iter().find(|log| log.day == day);
            out.push(rules.status(&settings, &periods, &outlook, log, day));
            day = day.tomorrow().map_err(|_| Error::OutOfRange("day"))?;
        }
        Ok(out)
    }

    /// Write the shareable status rows of `today` and the `days` after it
    /// (a cycle grant exists). Rows that did not change are left alone;
    /// rows before `today` stay as they were written. Returns the rows
    /// written.
    pub fn publish_cycle_status(&mut self, today: Date, days: u16) -> Result<u32, Error> {
        self.require_cycle()?;
        let statuses = self.cycle_statuses(today, days)?;
        let rules = CycleRules::default().code();
        self.write(|tx, stamp| {
            let mut written = 0;
            for status in &statuses {
                let day = day_number(status.day)?;
                let id = natural_day(tx, Entity::CycleStatus, day)?;
                let current: Option<(i64, i64, i64, bool)> = tx
                    .query_row(
                        "SELECT state, capacity, rule_version, deleted_at IS NOT NULL
                         FROM cycle_status WHERE id = ?1",
                        [blob(id)],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .optional()?;
                let wanted = (
                    i64::from(status.state.code()),
                    i64::from(status.capacity.code()),
                    i64::from(rules),
                    false,
                );
                if current == Some(wanted) {
                    continue;
                }
                let op = upsert_op(tx, "cycle_status", id)?;
                tx.execute(
                    "INSERT INTO cycle_status (id, day, state, capacity, rule_version, hlc, node,
                                               local_seq)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT (id) DO UPDATE SET
                       state = excluded.state, capacity = excluded.capacity,
                       rule_version = excluded.rule_version, hlc = excluded.hlc,
                       node = excluded.node, local_seq = excluded.local_seq, deleted_at = NULL",
                    params![
                        blob(id),
                        day,
                        status.state.code(),
                        status.capacity.code(),
                        rules,
                        sync::sql_hlc(stamp.hlc)?,
                        stamp.node,
                        stamp.local_seq,
                    ],
                )?;
                sync::enqueue(tx, Entity::CycleStatus, id, op, stamp)?;
                written += 1;
            }
            Ok(written)
        })
    }

    /// Tombstone every status row (the last cycle grant ended). Returns how
    /// many were withdrawn.
    pub fn withdraw_cycle_status(&mut self) -> Result<u32, Error> {
        self.write(|tx, stamp| tombstone_all(tx, "cycle_status", Entity::CycleStatus, stamp))
    }

    /// Published statuses of the days in `span`.
    pub fn published_cycle_status(&self, span: DaySpan) -> Result<Vec<CycleStatus>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT day, state, capacity, rule_version FROM cycle_status
             WHERE deleted_at IS NULL AND day BETWEEN ?1 AND ?2
             ORDER BY day, hlc DESC, node DESC",
        )?;
        let mut rows = statement.query([day_number(span.first())?, day_number(span.last())?])?;
        let mut out: Vec<CycleStatus> = Vec::new();
        while let Some(row) = rows.next()? {
            let (Ok(day), Some(state), Some(capacity), Some(rules)) = (
                day_from_number(row.get(0)?),
                u16::try_from(row.get::<_, i64>(1)?)
                    .ok()
                    .and_then(DayState::from_code),
                u16::try_from(row.get::<_, i64>(2)?)
                    .ok()
                    .and_then(Capacity::from_code),
                u16::try_from(row.get::<_, i64>(3)?)
                    .ok()
                    .and_then(CycleRules::from_code),
            ) else {
                continue;
            };
            if out.last().is_some_and(|last| last.day == day) {
                continue;
            }
            out.push(CycleStatus {
                day,
                state,
                capacity,
                rules,
            });
        }
        Ok(out)
    }

    /// Training availability of the days in `span` that have a check-in or
    /// cycle symptoms (others are usual). Cycle symptoms count only for a
    /// female profile tracking her cycle with "adjust training" on. For
    /// this device only: what is stored with training data uses
    /// [`Store::check_in_availability`].
    pub fn availability(&self, span: DaySpan) -> Result<Vec<DayAvailability>, Error> {
        self.availability_from(span, true)
    }

    /// Training availability of the days in `span` from check-ins only,
    /// without anything derived from the cycle.
    pub fn check_in_availability(&self, span: DaySpan) -> Result<Vec<DayAvailability>, Error> {
        self.availability_from(span, false)
    }

    fn availability_from(
        &self,
        span: DaySpan,
        with_cycle: bool,
    ) -> Result<Vec<DayAvailability>, Error> {
        let check_ins = self.check_ins(span)?.rows;
        let cycle_counts = with_cycle && {
            let settings = self.cycle_settings()?;
            self.profile()?.sex == Some(Sex::Female)
                && settings.is_tracking()
                && settings.adjusts_training()
        };
        let logs = if cycle_counts {
            self.cycle_days(span)?.rows
        } else {
            Vec::new()
        };
        let mut days: Vec<Date> = check_ins
            .iter()
            .map(|check_in| check_in.day)
            .chain(logs.iter().map(|log| log.day))
            .collect();
        days.sort_unstable();
        days.dedup();
        let model = AvailabilityModel::default();
        let rules = CycleRules::default();
        Ok(days
            .into_iter()
            .map(|day| {
                let check_in = check_ins.iter().find(|check_in| check_in.day == day);
                let cycle = logs
                    .iter()
                    .find(|log| log.day == day)
                    .map(|log| log.capacity(rules));
                model.assess(day, check_in, cycle)
            })
            .collect())
    }

    /// Delete every cycle row, settings included, and the cycle caches.
    /// Check-ins are not touched. Works whatever the profile says (data
    /// synced from another device can always be removed). Returns the rows
    /// tombstoned.
    pub fn delete_cycle_data(&mut self) -> Result<u32, Error> {
        let removed = self.delete_category(myos_sync_wire::category::Category::Cycle)?;
        self.clear_cycle_cache()?;
        Ok(removed)
    }
}

/// Tombstone every live row of `table`; returns how many.
pub(crate) fn tombstone_all(
    tx: &Transaction<'_>,
    table: &'static str,
    entity: Entity,
    stamp: Stamp,
) -> Result<u32, Error> {
    let ids: Vec<[u8; 16]> = tx
        .prepare(&format!(
            "UPDATE {table} SET deleted_at = ?1, hlc = ?2, node = ?3, local_seq = ?4
             WHERE deleted_at IS NULL RETURNING id"
        ))?
        .query_map(
            params![
                stamp.now_millis,
                sync::sql_hlc(stamp.hlc)?,
                stamp.node,
                stamp.local_seq
            ],
            |row| row.get(0),
        )?
        .collect::<Result<_, _>>()?;
    for id in &ids {
        sync::enqueue(tx, entity, Uuid::from_bytes(*id), Op::Delete, stamp)?;
    }
    Ok(u32::try_from(ids.len()).unwrap_or(u32::MAX))
}
