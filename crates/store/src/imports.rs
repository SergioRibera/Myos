//! Writing reviewed CSV imports and wearable activities.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::Offset;
use myos_core::code::Code;
use myos_core::exercise::ExerciseId;
use myos_core::id::Id;
use myos_core::import::{ActivitySource, ImportPreview, ImportSource, ImportStatus, overlaps};
use myos_core::session::{SessionId, SessionOrigin, SetRecord};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::profile::user_key;
use crate::sync::{self, Entity, Op};
use crate::training::{SessionDraft, SetColumns, insert_session, insert_set};
use crate::{Error, Store, ids};

/// Marker for import batch ids.
#[derive(Debug, Clone, Copy)]
pub struct ImportBatchMarker(std::convert::Infallible);

/// Identifier of an import batch.
pub type ImportBatchId = Id<ImportBatchMarker>;

/// What an import wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// Batch, to revert it.
    pub batch: ImportBatchId,
    /// Sessions created.
    pub sessions: u32,
    /// Sets created.
    pub sets: u32,
    /// Workouts skipped because a session already starts at the same
    /// instant (imported before, or logged by hand).
    pub duplicates: u32,
    /// Sets left out because their exercise was not matched.
    pub unmatched_sets: u32,
    /// Lines of the file whose set a session cannot hold (a value out of
    /// range, a time outside the calendar): left out, the rest imported.
    pub invalid_lines: Vec<usize>,
}

/// An activity from a wearable or health platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalActivity {
    /// Platform.
    pub source: ActivitySource,
    /// The platform's id of the activity.
    pub external_id: String,
    /// Start.
    pub started_at: Timestamp,
    /// End.
    pub ended_at: Timestamp,
    /// Day on the user's clock.
    pub day: jiff::civil::Date,
    /// Offset of that clock from UTC, minutes.
    pub tz_offset_min: i16,
    /// What it recorded (usually one cardio set).
    pub sets: Vec<SetRecord>,
}

/// What recording an activity did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityOutcome {
    /// A new session.
    Created(SessionId),
    /// The same platform id was recorded before.
    AlreadyRecorded(SessionId),
    /// Another platform's copy of the same activity exists: linked to it,
    /// nothing duplicated.
    SameAs(SessionId),
}

fn activity_id(key: &[u8; 32], source: ActivitySource, external_id: &str) -> Uuid {
    ids::natural(
        key,
        Entity::ExternalActivity,
        &[&source.code().to_be_bytes(), external_id.as_bytes()],
    )
}

impl Store {
    /// Write a reviewed import: every workout becomes a session (origin
    /// import) with the sets whose exercise is in `matches`. `file` is the
    /// imported file (its SHA-256 refuses the same file twice) and
    /// `tz_offset_min` the clock the times in it were written on.
    pub fn import_workouts(
        &mut self,
        preview: &ImportPreview,
        matches: &HashMap<String, ExerciseId>,
        source: ImportSource,
        file: &[u8],
        tz_offset_min: i16,
    ) -> Result<ImportReport, Error> {
        let hash: [u8; 32] = Sha256::digest(file).into();
        let offset = Offset::from_seconds(i32::from(tz_offset_min) * 60)
            .map_err(|_| Error::OutOfRange("tz_offset_min"))?;
        // Validate everything before the transaction.
        let mut workouts = Vec::new();
        let mut unmatched_sets = 0_u32;
        let mut invalid_lines = Vec::new();
        for workout in &preview.workouts {
            let Ok(started_at) = offset.to_timestamp(workout.start) else {
                invalid_lines.extend(workout.sets.iter().map(|set| set.line));
                continue;
            };
            let ended_at = workout
                .end
                .and_then(|end| offset.to_timestamp(end).ok())
                .filter(|end| *end >= started_at);
            let mut sets = Vec::new();
            for set in &workout.sets {
                match matches.get(&set.exercise) {
                    Some(&exercise) => match SetColumns::new(&set.record(exercise)) {
                        Ok(columns) => sets.push(columns),
                        Err(_) => invalid_lines.push(set.line),
                    },
                    None => unmatched_sets += 1,
                }
            }
            if !sets.is_empty() {
                workouts.push((workout.start.date(), started_at, ended_at, sets));
            }
        }
        let batch = Uuid::now_v7();
        let rows = u32::try_from(preview.workouts.iter().map(|w| w.sets.len()).sum::<usize>())
            .unwrap_or(u32::MAX);
        let (sessions, sets, duplicates) = self.write(|tx, stamp| {
            let already: bool = tx.query_row(
                "SELECT count(*) > 0 FROM import_batch
                 WHERE file_sha256 = ?1 AND status = ?2 AND deleted_at IS NULL",
                params![hash.as_slice(), ImportStatus::Committed.code()],
                |row| row.get(0),
            )?;
            if already {
                return Err(Error::AlreadyImported);
            }
            tx.execute(
                "INSERT INTO import_batch (id, source, file_sha256, started_at, rows, status,
                                           hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    batch.as_bytes().as_slice(),
                    source.code(),
                    hash.as_slice(),
                    stamp.now_millis,
                    rows,
                    ImportStatus::Committed.code(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            let (mut sessions, mut sets, mut duplicates) = (0_u32, 0_u32, 0_u32);
            for (day, started_at, ended_at, columns) in &workouts {
                let taken: bool = tx.query_row(
                    "SELECT count(*) > 0 FROM workout_session
                     WHERE started_at = ?1 AND deleted_at IS NULL",
                    [started_at.as_millisecond()],
                    |row| row.get(0),
                )?;
                if taken {
                    duplicates += 1;
                    continue;
                }
                let session = insert_session(
                    tx,
                    SessionDraft {
                        started_at: *started_at,
                        day: *day,
                        tz_offset_min,
                        origin: SessionOrigin::Import,
                    },
                    *ended_at,
                    Some(batch),
                    stamp,
                )?;
                for set in columns {
                    insert_set(tx, session, set, stamp)?;
                    sets += 1;
                }
                sessions += 1;
            }
            sync::enqueue(tx, Entity::ImportBatch, batch, Op::Upsert, stamp)?;
            Ok((sessions, sets, duplicates))
        })?;
        Ok(ImportReport {
            batch: Id::from(batch),
            sessions,
            sets,
            duplicates,
            unmatched_sets,
            invalid_lines,
        })
    }

    /// Undo an import: its sessions are deleted and the batch marked
    /// reverted (the same file may then be imported again).
    pub fn revert_import(&mut self, batch: ImportBatchId) -> Result<u32, Error> {
        let id = batch.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE import_batch SET status = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND status = ?6 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    ImportStatus::Reverted.code(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                    ImportStatus::Committed.code(),
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("committed import"));
            }
            sync::enqueue(tx, Entity::ImportBatch, id, Op::Upsert, stamp)?;
            let sessions: Vec<[u8; 16]> = tx
                .prepare(
                    "UPDATE workout_session SET deleted_at = ?2, hlc = ?3, node = ?4,
                       local_seq = ?5
                     WHERE import_batch_id = ?1 AND deleted_at IS NULL RETURNING id",
                )?
                .query_map(
                    params![
                        id.as_bytes().as_slice(),
                        stamp.now_millis,
                        sync::sql_hlc(stamp.hlc)?,
                        stamp.node,
                        stamp.local_seq,
                    ],
                    |row| row.get(0),
                )?
                .collect::<Result<_, _>>()?;
            for session in &sessions {
                sync::enqueue(
                    tx,
                    Entity::WorkoutSession,
                    Uuid::from_bytes(*session),
                    Op::Delete,
                    stamp,
                )?;
            }
            Ok(u32::try_from(sessions.len()).unwrap_or(u32::MAX))
        })
    }

    /// Record an activity from a wearable, once: the same platform id again
    /// returns its session, and another platform's copy of the same
    /// activity (time ranges overlapping by half of the shorter one) is
    /// linked to the session already there.
    pub fn record_external_activity(
        &mut self,
        activity: &ExternalActivity,
    ) -> Result<ActivityOutcome, Error> {
        if activity.external_id.is_empty() || activity.external_id.len() > 200 {
            return Err(Error::OutOfRange("external id"));
        }
        if activity.ended_at < activity.started_at {
            return Err(Error::OutOfRange("activity end"));
        }
        let columns = activity
            .sets
            .iter()
            .map(SetColumns::new)
            .collect::<Result<Vec<_>, _>>()?;
        let outcome = self.write(|tx, stamp| {
            let key = user_key(tx)?;
            let id = activity_id(&key, activity.source, &activity.external_id);
            let existing: Option<[u8; 16]> = tx
                .query_row(
                    "SELECT session_id FROM external_activity WHERE id = ?1 AND deleted_at IS NULL",
                    [id.as_bytes().as_slice()],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(session) = existing {
                return Ok(ActivityOutcome::AlreadyRecorded(Id::from(
                    Uuid::from_bytes(session),
                )));
            }
            // Sessions from wearables around the same time.
            let window = 24 * 3_600 * 1_000;
            let candidates: Vec<([u8; 16], i64, Option<i64>)> = tx
                .prepare(
                    "SELECT id, started_at, ended_at FROM workout_session
                     WHERE deleted_at IS NULL AND origin = ?1
                       AND started_at BETWEEN ?2 AND ?3",
                )?
                .query_map(
                    params![
                        SessionOrigin::Wearable.code(),
                        activity.started_at.as_millisecond() - window,
                        activity.ended_at.as_millisecond() + window,
                    ],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
                .collect::<Result<_, _>>()?;
            let same = candidates.into_iter().find_map(|(session, start, end)| {
                let start = Timestamp::from_millisecond(start).ok()?;
                let end = Timestamp::from_millisecond(end?).ok()?;
                overlaps((start, end), (activity.started_at, activity.ended_at)).then_some(session)
            });
            let (session, outcome) = if let Some(session) = same {
                let session = Uuid::from_bytes(session);
                (session, ActivityOutcome::SameAs(Id::from(session)))
            } else {
                {
                    let session = insert_session(
                        tx,
                        SessionDraft {
                            started_at: activity.started_at,
                            day: activity.day,
                            tz_offset_min: activity.tz_offset_min,
                            origin: SessionOrigin::Wearable,
                        },
                        Some(activity.ended_at),
                        None,
                        stamp,
                    )?;
                    for set in &columns {
                        insert_set(tx, session, set, stamp)?;
                    }
                    (session, ActivityOutcome::Created(Id::from(session)))
                }
            };
            let op = crate::profile::upsert_op(tx, "external_activity", id)?;
            tx.execute(
                "INSERT INTO external_activity (id, source, external_id, session_id, imported_at,
                                                hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (id) DO UPDATE SET session_id = excluded.session_id,
                   imported_at = excluded.imported_at, hlc = excluded.hlc,
                   node = excluded.node, local_seq = excluded.local_seq, deleted_at = NULL",
                params![
                    id.as_bytes().as_slice(),
                    activity.source.code(),
                    activity.external_id,
                    session.as_bytes().as_slice(),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            // After the session it points at.
            sync::enqueue(tx, Entity::ExternalActivity, id, op, stamp)?;
            Ok(outcome)
        })?;
        Ok(outcome)
    }
}

impl Store {
    /// Candidate Myos exercises for each imported name, for the review
    /// step: the user's own exercises with the same name first (case
    /// ignored), then catalog matches (best first, up to `limit`) of the
    /// name and of the name without its qualifiers in parentheses
    /// (Strong's and Hevy's "Bench Press (Barbell)"), in `lang` and in
    /// English (the language those apps export in). Names without any
    /// candidate map to an empty list.
    pub fn exercise_candidates_for(
        &self,
        names: &std::collections::BTreeSet<String>,
        lang: &str,
        limit: u32,
    ) -> Result<std::collections::BTreeMap<String, Vec<ExerciseId>>, Error> {
        let custom = self.custom_exercises(false)?;
        let catalog_attached = self.has_catalog()?;
        let mut out = std::collections::BTreeMap::new();
        for name in names {
            let mut candidates: Vec<ExerciseId> = custom
                .iter()
                .filter(|exercise| exercise.name.to_lowercase() == name.to_lowercase())
                .map(|exercise| exercise.exercise.id)
                .collect();
            if catalog_attached {
                let bare = import_search_name(name);
                let mut terms = vec![name.as_str()];
                if !bare.is_empty() && bare != *name {
                    terms.push(bare.as_str());
                }
                let mut langs = vec![lang];
                if lang != "en" {
                    langs.push("en");
                }
                let found = candidates.len();
                for term in terms {
                    for lang in &langs {
                        for hit in self.search_exercises(term, lang, limit)? {
                            if candidates.len() - found >= limit as usize {
                                break;
                            }
                            if !candidates.contains(&hit.id) {
                                candidates.push(hit.id);
                            }
                        }
                    }
                }
            }
            out.insert(name.clone(), candidates);
        }
        Ok(out)
    }
}

/// An imported exercise name without its qualifiers in parentheses
/// ("Bench Press (Barbell)" is searched as "Bench Press").
#[must_use]
pub fn import_search_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut depth = 0_u32;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn qualifiers_in_parentheses_are_left_out_of_the_search() {
        assert_eq!(
            super::import_search_name("Bench Press (Barbell)"),
            "Bench Press"
        );
        assert_eq!(super::import_search_name("Curl [EZ] (Cable) "), "Curl");
        assert_eq!(super::import_search_name("Squat"), "Squat");
    }
}
