//! The weekly analysis over stored history: range overrides, findings,
//! the suggestion lifecycle and exercise candidates.
//!
//! **Dedupe.** A finding becomes a suggestion unless the latest live
//! suggestion with the same rule and subject still covers it:
//!
//! - none, or one with another goal, level, phase, rule version or range
//!   model numbers ([`RangeModel::numbers`]: a model that only adds a goal
//!   counts as its predecessor): suggest;
//! - unanswered: wait while it is from the same week or at most
//!   [`OPEN_DAYS`] before; an older unanswered one has expired;
//! - accepted: wait [`ACCEPTED_DAYS`] after the answer;
//! - ignored: wait [`IGNORED_DAYS`] after the answer, unless the finding's
//!   band rose;
//! - not applicable: wait until goal, level, phase, rule version or range
//!   model change;
//! - snoozed: wait until the snooze ends.
//!
//! Everything it reads is synced, so every device of the user reaches the
//! same decision.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ToSpan};
use myos_core::analysis::{
    Analysis, AnalysisInput, CapacityOutcome, Explanation, Finding, Input, InputKey, Rule, Status,
    Subject, Template, adjust_for_capacity, analyze, capacity_outcome,
};
use myos_core::code::Code;
use myos_core::exercise::{Exercise, ExerciseLookup};
use myos_core::load::LoadModel;
use myos_core::muscle::Muscle;
use myos_core::plan::{Answer, Response, Suggestion, SuggestionId};
use myos_core::profile::{Goal, Level};
use myos_core::ranges::{
    ActivePhase, Basis, Confidence, OverrideAuthor, RangeModel, RangeOverride, RangeSource,
    VolumeRange,
};
use myos_core::suggest::{self, Candidate, Request, Situation};
use myos_core::volume::{DaySpan, MuscleVolume, VolumeReport};
use myos_core::wellbeing::DayAvailability;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::convert::{day_from_number, day_number};
use crate::derived::Layered;
use crate::plan::subject_key;
use crate::profile::{upsert_op, user_key};
use crate::sync::{self, Entity, Op};
use crate::tlv::Tlv;
use crate::{CachedRow as _, Error, Store, ids};

/// Days an unanswered suggestion stays open: findings of the next two
/// weeks are already covered by it.
pub const OPEN_DAYS: i64 = 14;
/// Days after an accept before the same finding is suggested again.
pub const ACCEPTED_DAYS: i64 = 14;
/// Days after an ignore before the same finding is suggested again (unless
/// it got worse).
pub const IGNORED_DAYS: i64 = 28;

/// `suggestion.inputs` tags: template, basis, confidence, then
/// `INPUT_TAG + InputKey` code for every number.
const TAG_TEMPLATE: u16 = 1;
const TAG_BASIS: u16 = 2;
const TAG_CONFIDENCE: u16 = 3;
const INPUT_TAG: u16 = 100;

/// `suggestion_response.context` tags.
const CONTEXT_WEEK: u16 = 1;
const CONTEXT_GOAL: u16 = 2;
const CONTEXT_LEVEL: u16 = 3;
const CONTEXT_PHASE: u16 = 4;
const CONTEXT_VOLUME: u16 = 5;

/// Encode what a finding carries besides its columns: template, basis,
/// confidence and inputs.
#[must_use]
pub fn encode_inputs(finding: &Finding) -> Vec<u8> {
    let mut record = Tlv::default();
    record.put_uint(
        TAG_TEMPLATE,
        u64::from(finding.explanation.template().code()),
    );
    record.put_uint(TAG_BASIS, u64::from(finding.basis.code()));
    record.put_uint(TAG_CONFIDENCE, u64::from(finding.confidence.code()));
    for input in &finding.inputs {
        record.put_int(INPUT_TAG + input.key.code(), input.value);
    }
    record.encode()
}

/// Decoded `suggestion.inputs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredInputs {
    /// Explanation template, when this build knows it.
    pub template: Option<Template>,
    /// Basis.
    pub basis: Option<Basis>,
    /// Confidence.
    pub confidence: Option<Confidence>,
    /// Inputs with keys this build knows.
    pub inputs: Vec<Input>,
}

/// Decode `suggestion.inputs`.
///
/// # Errors
///
/// A malformed record.
pub fn decode_inputs(bytes: &[u8]) -> Result<StoredInputs, Error> {
    let record = Tlv::decode(bytes, Tlv::DEFAULT_LIMIT)?;
    let code = |tag| -> Result<Option<u16>, Error> {
        Ok(record
            .uint(tag)?
            .and_then(|value| u16::try_from(value).ok()))
    };
    let mut inputs = Vec::new();
    for tag in record.tags().filter(|tag| *tag > INPUT_TAG) {
        if let (Some(key), Some(value)) = (InputKey::from_code(tag - INPUT_TAG), record.int(tag)?) {
            inputs.push(Input { key, value });
        }
    }
    Ok(StoredInputs {
        template: code(TAG_TEMPLATE)?.and_then(Template::from_code),
        basis: code(TAG_BASIS)?.and_then(Basis::from_code),
        confidence: code(TAG_CONFIDENCE)?.and_then(Confidence::from_code),
        inputs,
    })
}

/// What [`Store::record_findings`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordedFindings {
    /// New suggestions, in finding order.
    pub created: Vec<SuggestionId>,
    /// Findings an earlier suggestion still covers.
    pub covered: u32,
}

/// A suggestion waiting for the user.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenSuggestion {
    /// Id.
    pub id: SuggestionId,
    /// The stored suggestion.
    pub suggestion: Suggestion,
    /// Its latest answer (a snooze that ended), if any.
    pub answer: Option<Answer>,
    /// Why, rebuilt from what was stored; `None` when written by a newer
    /// build.
    pub explanation: Option<Explanation>,
    /// Evidence behind it.
    pub basis: Option<Basis>,
    /// Its numbers.
    pub inputs: Vec<Input>,
}

/// The latest suggestion for a rule and subject, with what dedupe reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Previous {
    week_day: i64,
    fingerprint: (Option<i64>, Option<i64>, Option<i64>, i64, Option<i64>),
    band: Option<i64>,
    answer: Option<(Option<Response>, Timestamp, Option<Timestamp>)>,
}

/// Whether a finding of week `week_day` with `fingerprint` and `band` is
/// suggested again given `previous` (see the module docs).
fn should_suggest(
    previous: Option<&Previous>,
    week_day: i64,
    fingerprint: (Option<i64>, Option<i64>, Option<i64>, i64, Option<i64>),
    band: i64,
    now: Timestamp,
) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    if previous.fingerprint != fingerprint {
        return true;
    }
    let after = |at: Timestamp, days: i64| {
        at.checked_add(SignedDuration::from_hours(days * 24))
            .is_ok_and(|due| now >= due)
    };
    match previous.answer {
        None => week_day - previous.week_day > OPEN_DAYS,
        Some((Some(Response::Accepted), at, _)) => after(at, ACCEPTED_DAYS),
        Some((Some(Response::Ignored), at, _)) => {
            after(at, IGNORED_DAYS) || previous.band.is_some_and(|previous| band > previous)
        }
        Some((Some(Response::Snoozed), at, until)) => {
            until.map_or_else(|| after(at, 1), |until| now >= until)
        }
        // Not applicable waits for a new context; an answer from a newer
        // build is left alone.
        Some((Some(Response::NotApplicable) | None, _, _)) => false,
    }
}

/// A stored range model code as the model whose numbers it uses (see
/// [`RangeModel::numbers`]); a code from a newer build stays as it is.
fn same_numbers(code: i64) -> i64 {
    u16::try_from(code)
        .ok()
        .and_then(RangeModel::from_code)
        .map_or(code, |model| i64::from(model.numbers().code()))
}

fn empty_report(span: DaySpan) -> VolumeReport {
    VolumeReport {
        span,
        model: LoadModel::default(),
        volume: MuscleVolume::default(),
        estimated: MuscleVolume::default(),
        counted_sets: 0,
        estimated_sets: 0,
        effort_assumed_sets: 0,
        intensity_unknown_sets: 0,
        pace_assumed_sets: 0,
        stroke_assumed_sets: 0,
        heart_rate_max_assumed_sets: 0,
        skipped: BTreeMap::new(),
    }
}

fn weeks_back(span: DaySpan, weeks: i64) -> Result<DaySpan, Error> {
    let first = span
        .first()
        .checked_sub((weeks * 7).days())
        .map_err(|_| Error::OutOfRange("week"))?;
    Ok(DaySpan::week_of(first, span.first().weekday()))
}

/// UTC day of `at`.
/// Day of `at` on a clock `tz_offset_min` minutes from UTC.
fn local_day(at: Timestamp, tz_offset_min: i16) -> Result<Date, Error> {
    if !(-840..=840).contains(&tz_offset_min) {
        return Err(Error::OutOfRange("tz_offset_min"));
    }
    let offset = jiff::tz::Offset::from_seconds(i32::from(tz_offset_min) * 60)
        .map_err(|_| Error::OutOfRange("tz_offset_min"))?;
    Ok(offset.to_datetime(at).date())
}

impl Store {
    /// Set the range of one muscle for a goal and level, by the user or a
    /// professional. One row per muscle, goal and level on every device.
    pub fn set_range_override(&mut self, entry: &RangeOverride) -> Result<(), Error> {
        let (min, target, upper) = entry.range.milli();
        let author = match entry.author {
            OverrideAuthor::User => None,
            OverrideAuthor::Professional(account) => Some(*account.as_bytes()),
        };
        let parts = override_key(entry.muscle, entry.goal, entry.level);
        self.write(|tx, stamp| {
            let key = user_key(tx)?;
            let id = ids::natural(
                &key,
                Entity::VolumeRangeOverride,
                &[&parts[0], &parts[1], &parts[2]],
            );
            let op = upsert_op(tx, "volume_range_override", id)?;
            tx.execute(
                "INSERT INTO volume_range_override
                   (id, muscle, goal, level, min_milli, max_milli, target_milli,
                    set_by_user_id, set_at, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT (id) DO UPDATE SET
                   min_milli = excluded.min_milli, max_milli = excluded.max_milli,
                   target_milli = excluded.target_milli,
                   set_by_user_id = excluded.set_by_user_id, set_at = excluded.set_at,
                   hlc = excluded.hlc, node = excluded.node, local_seq = excluded.local_seq,
                   deleted_at = NULL",
                params![
                    id.as_bytes().as_slice(),
                    entry.muscle.code(),
                    entry.goal.code(),
                    entry.level.code(),
                    min,
                    upper,
                    target,
                    author.as_ref().map(<[u8; 16]>::as_slice),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::VolumeRangeOverride, id, op, stamp)
        })
    }

    /// Remove the override of one muscle, goal and level.
    pub fn delete_range_override(
        &mut self,
        muscle: Muscle,
        goal: Goal,
        level: Level,
    ) -> Result<(), Error> {
        let parts = override_key(muscle, goal, level);
        self.write(|tx, stamp| {
            let key = user_key(tx)?;
            let id = ids::natural(
                &key,
                Entity::VolumeRangeOverride,
                &[&parts[0], &parts[1], &parts[2]],
            );
            let changed = tx.execute(
                "UPDATE volume_range_override
                 SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("range override"));
            }
            sync::enqueue(tx, Entity::VolumeRangeOverride, id, Op::Delete, stamp)
        })
    }

    /// Live range overrides; when two devices wrote one for the same key
    /// before sharing an account key, the newest by clock. Rows with codes
    /// or bounds this build does not accept are left out.
    pub fn range_overrides(&self) -> Result<Vec<RangeOverride>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT muscle, goal, level, min_milli, target_milli, max_milli, set_by_user_id
             FROM volume_range_override WHERE deleted_at IS NULL
             ORDER BY hlc DESC, node DESC",
        )?;
        let mut rows = statement.query([])?;
        let mut seen = HashSet::new();
        let mut overrides = Vec::new();
        while let Some(row) = rows.next()? {
            let code = |at| -> Result<Option<u16>, Error> {
                Ok(u16::try_from(row.get::<_, i64>(at)?).ok())
            };
            let (Some(muscle), Some(goal), Some(level)) = (
                code(0)?.and_then(Muscle::from_code),
                code(1)?.and_then(Goal::from_code),
                code(2)?.and_then(Level::from_code),
            ) else {
                continue;
            };
            if !seen.insert((muscle, goal, level)) {
                continue;
            }
            let bound = |raw: i64| u32::try_from(raw).ok();
            let min = bound(row.get(3)?);
            let upper = bound(row.get(5)?);
            let target = row.get::<_, Option<i64>>(4)?.map_or_else(
                || min.zip(upper).map(|(min, upper)| min.midpoint(upper)),
                bound,
            );
            let range = match (min, target, upper) {
                (Some(min), Some(target), Some(upper)) => {
                    VolumeRange::from_milli(min, target, upper)
                }
                _ => None,
            };
            let author = row
                .get::<_, Option<[u8; 16]>>(6)?
                .map_or(OverrideAuthor::User, |account| {
                    OverrideAuthor::Professional(Uuid::from_bytes(account))
                });
            if let Some(range) = range {
                overrides.push(RangeOverride {
                    muscle,
                    goal,
                    level,
                    range,
                    author,
                });
            }
        }
        Ok(overrides)
    }

    /// Analyze the ISO week holding `day` against the cached volume (call
    /// [`Store::refresh_derived`] first), the sessions of that week and the
    /// four before, the goal, the plan and the overrides. `today` tells a
    /// finished week from one in progress.
    pub fn analyze_week(
        &self,
        day: Date,
        today: Date,
        catalog: &(impl ExerciseLookup + ?Sized),
    ) -> Result<Analysis, Error> {
        let span = self.week_of(day)?;
        let week = self
            .cached_week(span.first())?
            .unwrap_or_else(|| empty_report(span));
        let mut previous = Vec::new();
        for back in 1..=4 {
            let earlier = weeks_back(span, back)?;
            previous.push(
                self.cached_week(earlier.first())?
                    .unwrap_or_else(|| empty_report(earlier)),
            );
        }
        let first = weeks_back(span, 4)?.first();
        let history = DaySpan::new(first, span.last()).ok_or(Error::OutOfRange("week"))?;
        let sessions = self.sessions_in(history)?.sessions;
        let exercises = Layered {
            catalog,
            custom: self
                .custom_exercises(true)?
                .into_iter()
                .map(|custom| (custom.exercise.id, custom.exercise))
                .collect(),
        };
        // Phases and events reach two weeks past the week: an event ahead
        // tapers it.
        let plan_last = span
            .last()
            .checked_add(ActivePhase::HIGH_PRIORITY_TAPER_DAYS.days())
            .map_err(|_| Error::OutOfRange("week"))?;
        let plan = DaySpan::new(first, plan_last).ok_or(Error::OutOfRange("week"))?;
        let phases: Vec<_> = self
            .phases_in(plan)?
            .rows
            .into_iter()
            .map(|(_, phase)| phase)
            .collect();
        let events: Vec<_> = self
            .events_in(plan)?
            .rows
            .into_iter()
            .map(|(_, event)| event)
            .collect();
        let profile = self.profile()?;
        let overrides = self.range_overrides()?;
        // Findings are stored and synced as training data: only check-ins
        // soften them here; the cycle part is applied on this device
        // ([`Store::device_findings`], [`Store::open_suggestions`]).
        let availability = self.check_in_availability(span)?;
        Ok(analyze(&AnalysisInput {
            week: &week,
            previous: &previous,
            sessions: &sessions,
            exercises: &exercises,
            goal: self
                .goal_on(span.last())?
                .map(|period| (period.goal, period.level)),
            birth_year: profile.birth_year,
            sex: profile.sex,
            phases: &phases,
            events: &events,
            overrides: &overrides,
            model: RangeModel::default(),
            today,
            availability: &availability,
            effort_deload: self.preferences()?.effort_deload,
        }))
    }

    /// Keep the range of every muscle in force during a complete analysed
    /// week, with the volume reached (from the cache): the outcome next to
    /// the range that applied. Unchanged rows are left alone; nothing is
    /// written for a running week or without a goal. Returns the rows
    /// written.
    #[expect(clippy::too_many_lines, reason = "one upsert with every column")]
    pub fn record_week_ranges(&mut self, analysis: &Analysis) -> Result<u32, Error> {
        let Some((goal, level)) = analysis.goal else {
            return Ok(0);
        };
        if !analysis.complete || analysis.ranges.is_empty() {
            return Ok(0);
        }
        let week_day = day_number(analysis.week.first())?;
        let report = self.cached_week(analysis.week.first())?;
        let rows: Vec<_> = analysis
            .ranges
            .iter()
            .map(|range| {
                let (min, target, upper) = range.range.milli();
                let (volume, estimated) = report.as_ref().map_or((0, 0), |report| {
                    (
                        report.volume.get(range.muscle).total().to_milli(),
                        report.estimated.get(range.muscle).total().to_milli(),
                    )
                });
                let (source, author) = match range.source {
                    RangeSource::Reference(_) => (0_i64, None),
                    RangeSource::Override(OverrideAuthor::User) => (1, None),
                    RangeSource::Override(OverrideAuthor::Professional(id)) => (2, Some(id)),
                };
                (
                    range.muscle,
                    source,
                    author,
                    min,
                    target,
                    upper,
                    volume,
                    estimated,
                )
            })
            .collect();
        // Only a first day the user chose is shared by every device: one
        // that follows the region may differ between them, and replacing
        // there would have each device tombstone the other's weeks.
        let chosen = self.preferences()?.week_start.is_some();
        self.write(|tx, stamp| {
            let key = crate::profile::user_key(tx)?;
            let mut written = 0;
            // Weeks of another first day overlapping this one (the user
            // chose another week start): their records would count the same
            // days twice. The week recorded now replaces them.
            let overlapping: Vec<[u8; 16]> = if chosen {
                tx.prepare_cached(
                    "SELECT id FROM week_range
                     WHERE week_day BETWEEN ?1 - 6 AND ?1 + 6 AND week_day <> ?1
                       AND deleted_at IS NULL",
                )?
                .query_map([week_day], |row| row.get(0))?
                .collect::<Result<_, _>>()?
            } else {
                Vec::new()
            };
            for id in overlapping {
                tx.execute(
                    "UPDATE week_range SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                     WHERE id = ?1",
                    params![
                        id.as_slice(),
                        stamp.now_millis,
                        sync::sql_hlc(stamp.hlc)?,
                        stamp.node,
                        stamp.local_seq
                    ],
                )?;
                sync::enqueue(
                    tx,
                    Entity::WeekRange,
                    Uuid::from_bytes(id),
                    Op::Delete,
                    stamp,
                )?;
                written += 1;
            }
            for (muscle, source, author, min, target, upper, volume, estimated) in &rows {
                let id = crate::ids::natural(
                    &key,
                    Entity::WeekRange,
                    &[&week_day.to_be_bytes(), &muscle.code().to_be_bytes()],
                );
                let op = crate::profile::upsert_op(tx, "week_range", id)?;
                let changed = tx.execute(
                    "INSERT INTO week_range
                       (id, week_day, muscle, range_model, load_model, goal, level, phase, source,
                        set_by_user_id, min_milli, target_milli, upper_milli, volume_milli,
                        est_milli, hlc, node, local_seq)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                             ?16, ?17, ?18)
                     ON CONFLICT (id) DO UPDATE SET
                       range_model = excluded.range_model, load_model = excluded.load_model,
                       goal = excluded.goal, level = excluded.level, phase = excluded.phase,
                       source = excluded.source, set_by_user_id = excluded.set_by_user_id,
                       min_milli = excluded.min_milli, target_milli = excluded.target_milli,
                       upper_milli = excluded.upper_milli, volume_milli = excluded.volume_milli,
                       est_milli = excluded.est_milli, hlc = excluded.hlc, node = excluded.node,
                       local_seq = excluded.local_seq, deleted_at = NULL
                     WHERE week_range.deleted_at IS NOT NULL
                       OR (week_range.range_model, week_range.load_model, week_range.goal,
                           week_range.level, week_range.phase, week_range.source,
                           week_range.min_milli, week_range.target_milli,
                           week_range.upper_milli, week_range.volume_milli,
                           week_range.est_milli)
                          IS NOT (excluded.range_model, excluded.load_model, excluded.goal,
                           excluded.level, excluded.phase, excluded.source,
                           excluded.min_milli, excluded.target_milli, excluded.upper_milli,
                           excluded.volume_milli, excluded.est_milli)
                       OR week_range.set_by_user_id IS NOT excluded.set_by_user_id",
                    params![
                        id.as_bytes().as_slice(),
                        week_day,
                        muscle.code(),
                        analysis.ranges_model.code(),
                        analysis.model.code(),
                        goal.code(),
                        level.code(),
                        analysis.phase.kind.code(),
                        source,
                        author.map(|author| *author.as_bytes()),
                        min,
                        target,
                        upper,
                        volume.max(&0),
                        estimated.max(&0),
                        sync::sql_hlc(stamp.hlc)?,
                        stamp.node,
                        stamp.local_seq,
                    ],
                )?;
                if changed == 0 {
                    continue;
                }
                sync::enqueue(tx, Entity::WeekRange, id, op, stamp)?;
                written += 1;
            }
            Ok(written)
        })
    }

    /// Turn the findings of `analysis` into suggestions, skipping those an
    /// earlier suggestion still covers (module docs). Nothing is recorded
    /// unless the analysis ran.
    pub fn record_findings(
        &mut self,
        analysis: &Analysis,
        now: Timestamp,
    ) -> Result<RecordedFindings, Error> {
        let mut recorded = RecordedFindings::default();
        if analysis.status != Status::Ready {
            return Ok(recorded);
        }
        let Some((goal, level)) = analysis.goal else {
            return Ok(recorded);
        };
        let week_day = day_number(analysis.week.first())?;
        for finding in &analysis.findings {
            let fingerprint = (
                Some(i64::from(goal.code())),
                Some(i64::from(level.code())),
                Some(i64::from(analysis.phase.kind.code())),
                i64::from(finding.rule_version),
                Some(i64::from(analysis.ranges_model.numbers().code())),
            );
            let previous = self.previous_suggestion(finding)?;
            if !should_suggest(
                previous.as_ref(),
                week_day,
                fingerprint,
                i64::from(finding.band),
                now,
            ) {
                recorded.covered += 1;
                continue;
            }
            let Some(suggestion) =
                Suggestion::from_finding(analysis, finding, now, encode_inputs(finding))
            else {
                continue;
            };
            recorded.created.push(self.record_suggestion(&suggestion)?);
        }
        Ok(recorded)
    }

    fn previous_suggestion(&self, finding: &Finding) -> Result<Option<Previous>, Error> {
        type Row = (
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            i64,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
        );
        let row: Option<Row> = self
            .conn()
            .cached_row(
                "SELECT s.week_day, s.goal, s.level, s.phase, s.rule_version, s.range_model,
                        s.band, r.response, r.at, r.snooze_until
                 FROM suggestion s
                 LEFT JOIN suggestion_response r ON r.id = (
                   SELECT id FROM suggestion_response
                   WHERE suggestion_id = s.id AND deleted_at IS NULL
                   ORDER BY at DESC, hlc DESC, id DESC LIMIT 1)
                 WHERE s.deleted_at IS NULL AND s.rule = ?1 AND s.subject = ?2
                 ORDER BY s.created_at DESC, s.id DESC LIMIT 1",
                params![finding.rule.code(), subject_key(finding.subject)],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                        row.get(9)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(week_day, goal, level, phase, rule_version, ranges, band, response, at, until)| {
                let instant =
                    |raw: Option<i64>| raw.and_then(|raw| Timestamp::from_millisecond(raw).ok());
                Previous {
                    week_day: week_day.unwrap_or(i64::MIN / 2),
                    fingerprint: (goal, level, phase, rule_version, ranges.map(same_numbers)),
                    band,
                    answer: response.zip(instant(at)).map(|(response, at)| {
                        (
                            u16::try_from(response).ok().and_then(Response::from_code),
                            at,
                            instant(until),
                        )
                    }),
                }
            },
        ))
    }

    /// The findings of `analysis` as this device shows them: on top of the
    /// check-ins it was made with, cycle-derived capacity softens or drops
    /// deficit and frequency findings (never stored or synced).
    pub fn device_findings(&self, analysis: &Analysis) -> Result<Vec<Finding>, Error> {
        Ok(adjust_for_capacity(
            analysis.findings.clone(),
            analysis.week,
            &self.availability(analysis.week)?,
        ))
    }

    /// Suggestions waiting for the user on `today`: the newest of each rule
    /// and subject, unanswered or with a snooze that ended by `now`, for a
    /// week at most [`OPEN_DAYS`] before the current one; an earlier deload
    /// for rising effort only while the user keeps it on. Newest first.
    pub fn open_suggestions(
        &self,
        now: Timestamp,
        today: Date,
    ) -> Result<Vec<OpenSuggestion>, Error> {
        let current = day_number(self.week_of(today)?.first())?;
        let since = now
            .checked_sub(SignedDuration::from_hours((OPEN_DAYS + 21) * 24))
            .unwrap_or(Timestamp::UNIX_EPOCH);
        let read = self.suggestions_since(since)?;
        // Turned off after it was raised: the earlier deload stops waiting.
        let effort_deload = self.preferences()?.effort_deload;
        let mut seen = BTreeSet::new();
        let mut open = Vec::new();
        let mut capacity: BTreeMap<Date, Vec<DayAvailability>> = BTreeMap::new();
        for (id, suggestion, answer) in read.rows {
            let Some(context) = suggestion.context else {
                continue;
            };
            if !seen.insert((suggestion.rule, subject_key(context.subject))) {
                continue;
            }
            if current - day_number(context.week)? > OPEN_DAYS {
                continue;
            }
            if !effort_deload && suggestion.rule == Rule::EffortRising.code() {
                continue;
            }
            let waiting = match answer {
                None => true,
                Some(Answer {
                    response: Response::Snoozed,
                    snooze_until,
                    ..
                }) => snooze_until.is_none_or(|until| now >= until),
                Some(_) => false,
            };
            if !waiting {
                continue;
            }
            let mut stored = decode_inputs(&suggestion.inputs)?;
            // Cycle-derived capacity never reaches stored rows: it applies
            // here, on the device, over what the check-ins did.
            if Rule::from_code(suggestion.rule).is_some_and(Rule::counts_capacity) {
                // The week as it was evaluated (its start day then).
                let span = DaySpan::week_of(context.week, context.week.weekday());
                let days = match capacity.entry(span.first()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(self.availability(span)?)
                    }
                };
                match capacity_outcome(span, days) {
                    CapacityOutcome::Usual => {}
                    CapacityOutcome::Skipped => continue,
                    CapacityOutcome::Softened { low, reduced } => {
                        stored.inputs.retain(|input| {
                            !matches!(
                                input.key,
                                InputKey::LowCapacityDays | InputKey::ReducedCapacityDays
                            )
                        });
                        stored.inputs.extend([
                            Input {
                                key: InputKey::LowCapacityDays,
                                value: i64::from(low),
                            },
                            Input {
                                key: InputKey::ReducedCapacityDays,
                                value: i64::from(reduced),
                            },
                        ]);
                        stored.inputs.sort_by_key(|input| input.key);
                    }
                }
            }
            let explanation = stored.template.and_then(|template| {
                Explanation::from_parts(template, context.subject, &stored.inputs)
            });
            open.push(OpenSuggestion {
                id,
                suggestion,
                answer,
                explanation,
                basis: stored.basis,
                inputs: stored.inputs,
            });
        }
        Ok(open)
    }

    /// Suggestions the user answered, created at or after `since`, newest
    /// first: the latest of each rule and subject whose latest answer is
    /// not a snooze that ended by `now` (those are open again). A snooze
    /// still running is listed with its date.
    pub fn answered_suggestions(
        &self,
        now: Timestamp,
        since: Timestamp,
    ) -> Result<Vec<OpenSuggestion>, Error> {
        let read = self.suggestions_since(since)?;
        let mut seen = BTreeSet::new();
        let mut answered = Vec::new();
        for (id, suggestion, answer) in read.rows {
            let Some(context) = suggestion.context else {
                continue;
            };
            if !seen.insert((suggestion.rule, subject_key(context.subject))) {
                continue;
            }
            let Some(answer) = answer else {
                continue;
            };
            if answer.response == Response::Snoozed
                && answer.snooze_until.is_none_or(|until| now >= until)
            {
                continue;
            }
            let stored = decode_inputs(&suggestion.inputs)?;
            let explanation = stored.template.and_then(|template| {
                Explanation::from_parts(template, context.subject, &stored.inputs)
            });
            answered.push(OpenSuggestion {
                id,
                suggestion,
                answer: Some(answer),
                explanation,
                basis: stored.basis,
                inputs: stored.inputs,
            });
        }
        Ok(answered)
    }

    /// Exercises to try for `finding` of `analysis`, from `catalog` (pass
    /// [`Catalog::active`](crate::catalog::Catalog::active)) and the user's live exercises: the short side,
    /// sparing muscles above their upper bound that week, filtered by the
    /// default equipment profile and the level, favouring exercises done in
    /// the four weeks of the analysis. Empty for findings an exercise does
    /// not answer.
    pub fn exercise_candidates<'a>(
        &self,
        analysis: &Analysis,
        finding: &Finding,
        catalog: impl IntoIterator<Item = &'a Exercise>,
        limit: usize,
    ) -> Result<Vec<Candidate>, Error> {
        let Some(mut request) = Request::for_finding(finding) else {
            return Ok(Vec::new());
        };
        for other in &analysis.findings {
            if let (myos_core::plan::SuggestionKind::Excess, Subject::Muscle(muscle)) =
                (other.kind, other.subject)
                && !request.avoid.contains(&muscle)
            {
                request.avoid.push(muscle);
            }
        }
        let window = DaySpan::new(weeks_back(analysis.week, 3)?.first(), analysis.week.last())
            .ok_or(Error::OutOfRange("week"))?;
        let mut familiar: BTreeMap<_, u32> = BTreeMap::new();
        for session in self.sessions_in(window)?.sessions {
            let exercises: BTreeSet<_> = session.sets.iter().map(|set| set.exercise).collect();
            for exercise in exercises {
                *familiar.entry(exercise).or_default() += 1;
            }
        }
        let situation = Situation {
            equipment: self.default_equipment()?,
            level: analysis.goal.map_or(Level::Beginner, |(_, level)| level),
            familiar,
        };
        let custom: Vec<Exercise> = self
            .custom_exercises(false)?
            .into_iter()
            .map(|custom| custom.exercise)
            .collect();
        let mut pool: Vec<&Exercise> = catalog.into_iter().collect();
        pool.extend(custom.iter());
        Ok(suggest::rank(pool, &request, &situation, limit))
    }

    /// Exercises that can replace `original` with the equipment of
    /// `profile` (the default profile when `None`), at the level in force
    /// on `today`, from `catalog` and the user's live exercises, favouring
    /// those done in the last four weeks.
    pub fn substitutes_for<'a>(
        &self,
        original: &Exercise,
        profile: Option<myos_core::equipment::EquipmentSet>,
        catalog: impl IntoIterator<Item = &'a Exercise>,
        today: jiff::civil::Date,
        limit: usize,
    ) -> Result<Vec<Candidate>, Error> {
        let first = today
            .checked_sub(27.days())
            .map_err(|_| Error::OutOfRange("day"))?;
        let window = DaySpan::new(first, today).ok_or(Error::OutOfRange("day"))?;
        let mut familiar: BTreeMap<_, u32> = BTreeMap::new();
        for session in self.sessions_in(window)?.sessions {
            let exercises: BTreeSet<_> = session.sets.iter().map(|set| set.exercise).collect();
            for exercise in exercises {
                *familiar.entry(exercise).or_default() += 1;
            }
        }
        let situation = Situation {
            equipment: match profile {
                Some(set) => Some(set),
                None => self.default_equipment()?,
            },
            level: self
                .goal_on(today)?
                .map_or(Level::Beginner, |period| period.level),
            familiar,
        };
        let custom: Vec<Exercise> = self
            .custom_exercises(false)?
            .into_iter()
            .map(|custom| custom.exercise)
            .collect();
        let mut pool: Vec<&Exercise> = catalog.into_iter().collect();
        pool.extend(custom.iter());
        Ok(suggest::substitutes(original, pool, &situation, limit))
    }

    /// Alerts for a professional's view of this client on `today`: days
    /// since the last session, the analysis of the last complete week, the
    /// weight outlook and the plan adherence of the seven days before today.
    /// Call [`Store::refresh_derived`] first (the analysis reads the cache).
    pub fn client_alerts(
        &self,
        today: jiff::civil::Date,
        catalog: &(impl ExerciseLookup + ?Sized),
    ) -> Result<Vec<myos_core::alerts::Alert>, Error> {
        let last: Option<i64> = self.conn().cached_row(
            "SELECT max(day) FROM workout_session WHERE deleted_at IS NULL AND day <= ?1",
            [day_number(today)?],
            |row| row.get(0),
        )?;
        let last_session = last.map(crate::convert::day_from_number).transpose()?;
        let previous_week = today
            .checked_sub(7.days())
            .map_err(|_| Error::OutOfRange("day"))?;
        let analysis = self.analyze_week(previous_week, today, catalog)?;
        let weight = self.weight_outlook(today)?;
        let mut diet = Vec::new();
        for back in 1..=7 {
            let day = today
                .checked_sub(back.days())
                .map_err(|_| Error::OutOfRange("day"))?;
            if let Some(adherence) = self.diet_adherence(day)? {
                diet.push(adherence);
            }
        }
        Ok(
            myos_core::alerts::AlertModel::default().alerts(&myos_core::alerts::AlertInput {
                today,
                last_session,
                analysis: Some(&analysis),
                weight: Some(&weight),
                diet: &diet,
            }),
        )
    }

    /// What was true when a suggestion is answered at `at` on a clock
    /// `tz_offset_min` minutes from UTC: week, goal, level, phase and, for a
    /// muscle, its cached volume that week (all on the user's day). Kept
    /// with the answer for the dataset.
    pub(crate) fn answer_context(
        &self,
        muscle: Option<Muscle>,
        at: Timestamp,
        tz_offset_min: i16,
    ) -> Result<Vec<u8>, Error> {
        let day = local_day(at, tz_offset_min)?;
        let span = self.week_of(day)?;
        let mut record = Tlv::default();
        record.put_int(CONTEXT_WEEK, day_number(span.first())?);
        if let Some(period) = self.goal_on(day)? {
            record.put_uint(CONTEXT_GOAL, u64::from(period.goal.code()));
            record.put_uint(CONTEXT_LEVEL, u64::from(period.level.code()));
        }
        let plan_last = span
            .last()
            .checked_add(ActivePhase::HIGH_PRIORITY_TAPER_DAYS.days())
            .map_err(|_| Error::OutOfRange("week"))?;
        let plan = DaySpan::new(span.first(), plan_last).ok_or(Error::OutOfRange("week"))?;
        let phases: Vec<_> = self
            .phases_in(plan)?
            .rows
            .into_iter()
            .map(|(_, p)| p)
            .collect();
        let events: Vec<_> = self
            .events_in(plan)?
            .rows
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let phase = ActivePhase::on(day, &phases, &events);
        record.put_uint(CONTEXT_PHASE, u64::from(phase.kind.code()));
        if let Some(muscle) = muscle
            && let Some(report) = self.cached_week(day)?
        {
            record.put_int(CONTEXT_VOLUME, report.volume.get(muscle).total().to_milli());
        }
        Ok(record.encode())
    }
}

fn override_key(muscle: Muscle, goal: Goal, level: Level) -> [[u8; 2]; 3] {
    [
        muscle.code().to_be_bytes(),
        goal.code().to_be_bytes(),
        level.code().to_be_bytes(),
    ]
}

impl Store {
    /// Every live answer to `suggestion`, oldest first, with the context
    /// kept at the time (`None` for answers without one).
    pub fn suggestion_answers(
        &self,
        suggestion: SuggestionId,
    ) -> Result<Vec<(Answer, Option<AnswerContext>)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT response, reason, at, snooze_until, context FROM suggestion_response
             WHERE suggestion_id = ?1 AND deleted_at IS NULL
             ORDER BY at, hlc, id",
        )?;
        let mut rows = statement.query([suggestion.uuid().as_bytes().as_slice()])?;
        let mut answers = Vec::new();
        while let Some(row) = rows.next()? {
            let code = |at| -> Result<Option<u16>, Error> {
                Ok(row
                    .get::<_, Option<i64>>(at)?
                    .and_then(|raw| u16::try_from(raw).ok()))
            };
            let Some(response) = code(0)?.and_then(Response::from_code) else {
                continue;
            };
            let Ok(at) = Timestamp::from_millisecond(row.get(2)?) else {
                continue;
            };
            let context = row
                .get::<_, Option<Vec<u8>>>(4)?
                .map(|bytes| decode_answer_context(&bytes))
                .transpose()?;
            answers.push((
                Answer {
                    response,
                    reason: code(1)?.and_then(myos_core::plan::ResponseReason::from_code),
                    at,
                    snooze_until: row
                        .get::<_, Option<i64>>(3)?
                        .and_then(|raw| Timestamp::from_millisecond(raw).ok()),
                },
                context,
            ));
        }
        Ok(answers)
    }
}

/// Decoded `suggestion_response.context`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerContext {
    /// Monday of the week the answer was given in.
    pub week: Option<Date>,
    /// Goal then.
    pub goal: Option<Goal>,
    /// Level then.
    pub level: Option<Level>,
    /// Phase kind code then.
    pub phase: Option<u16>,
    /// The suggestion's muscle volume that week (thousandths).
    pub volume_milli: Option<i64>,
}

/// Decode `suggestion_response.context`.
///
/// # Errors
///
/// A malformed record.
pub fn decode_answer_context(bytes: &[u8]) -> Result<AnswerContext, Error> {
    let record = Tlv::decode(bytes, Tlv::DEFAULT_LIMIT)?;
    let code = |tag| -> Result<Option<u16>, Error> {
        Ok(record
            .uint(tag)?
            .and_then(|value| u16::try_from(value).ok()))
    };
    Ok(AnswerContext {
        week: record
            .int(CONTEXT_WEEK)?
            .and_then(|day| day_from_number(day).ok()),
        goal: code(CONTEXT_GOAL)?.and_then(Goal::from_code),
        level: code(CONTEXT_LEVEL)?.and_then(Level::from_code),
        phase: code(CONTEXT_PHASE)?,
        volume_milli: record.int(CONTEXT_VOLUME)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINGERPRINT: (Option<i64>, Option<i64>, Option<i64>, i64, Option<i64>) =
        (Some(1), Some(2), Some(2), 1, Some(1));

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap_or(Timestamp::UNIX_EPOCH)
    }

    const DAY: i64 = 86_400;

    fn previous(answer: Option<(Option<Response>, Timestamp, Option<Timestamp>)>) -> Previous {
        Previous {
            week_day: 100,
            fingerprint: FINGERPRINT,
            band: Some(1),
            answer,
        }
    }

    #[test]
    fn a_model_that_only_adds_a_goal_is_the_same_context() {
        assert_eq!(same_numbers(1), 1);
        assert_eq!(same_numbers(2), 1);
        assert_eq!(same_numbers(99), 99, "a newer build's model stays apart");
    }

    #[test]
    fn nothing_before_or_another_context_suggests() {
        assert!(should_suggest(None, 100, FINGERPRINT, 0, at(0)));
        let mut other = FINGERPRINT;
        other.0 = Some(3);
        let declined = previous(Some((Some(Response::NotApplicable), at(0), None)));
        assert!(should_suggest(Some(&declined), 107, other, 0, at(0)));
        assert!(!should_suggest(
            Some(&declined),
            400,
            FINGERPRINT,
            3,
            at(999 * DAY)
        ));
        let mut newer_rule = FINGERPRINT;
        newer_rule.3 = 2;
        assert!(should_suggest(Some(&declined), 107, newer_rule, 0, at(0)));
    }

    #[test]
    fn open_suggestions_cover_two_weeks() {
        let open = previous(None);
        assert!(!should_suggest(Some(&open), 100, FINGERPRINT, 0, at(0)));
        assert!(!should_suggest(Some(&open), 114, FINGERPRINT, 0, at(0)));
        assert!(should_suggest(Some(&open), 121, FINGERPRINT, 0, at(0)));
    }

    #[test]
    fn answers_wait_their_time() {
        let answered = at(10 * DAY);
        let accepted = previous(Some((Some(Response::Accepted), answered, None)));
        assert!(!should_suggest(
            Some(&accepted),
            107,
            FINGERPRINT,
            0,
            at(23 * DAY)
        ));
        assert!(should_suggest(
            Some(&accepted),
            107,
            FINGERPRINT,
            0,
            at(24 * DAY)
        ));
        let ignored = previous(Some((Some(Response::Ignored), answered, None)));
        assert!(!should_suggest(
            Some(&ignored),
            107,
            FINGERPRINT,
            1,
            at(37 * DAY)
        ));
        assert!(should_suggest(
            Some(&ignored),
            107,
            FINGERPRINT,
            1,
            at(38 * DAY)
        ));
        assert!(
            should_suggest(Some(&ignored), 107, FINGERPRINT, 2, at(11 * DAY)),
            "worse"
        );
        let snoozed = previous(Some((
            Some(Response::Snoozed),
            answered,
            Some(at(15 * DAY)),
        )));
        assert!(!should_suggest(
            Some(&snoozed),
            107,
            FINGERPRINT,
            0,
            at(14 * DAY)
        ));
        assert!(should_suggest(
            Some(&snoozed),
            107,
            FINGERPRINT,
            0,
            at(15 * DAY)
        ));
        let unknown = previous(Some((None, answered, None)));
        assert!(!should_suggest(
            Some(&unknown),
            200,
            FINGERPRINT,
            3,
            at(999 * DAY)
        ));
    }
}
