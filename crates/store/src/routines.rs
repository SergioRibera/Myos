//! Routines: a head row plus immutable content versions.

use std::collections::HashSet;

use myos_core::code::Code;
use myos_core::id::Id;
use myos_core::routine::{FollowMode, RoutineContent, RoutineDayId, RoutineId, RoutineVersionId};
use rusqlite::{OptionalExtension, Transaction, params};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::content::{decode_routine, encode_routine};
use crate::sync::{self, Entity, Op};
use crate::{CachedRow as _, Error, Stamp, Store};

/// A routine with its current content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRoutine {
    /// Head id.
    pub id: RoutineId,
    /// Name.
    pub name: String,
    /// Relation to where it came from.
    pub follow: FollowMode,
    /// Routine it was copied from.
    pub upstream: Option<RoutineId>,
    /// Upstream version this routine last took (`Follow` routines and
    /// received shares).
    pub followed_version: Option<RoutineVersionId>,
    /// Current version.
    pub version: RoutineVersionId,
    /// Version number (1 = first save).
    pub number: u32,
    /// Content of the current version.
    pub content: RoutineContent,
}

/// A routine in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineSummary {
    /// Head id.
    pub id: RoutineId,
    /// Name.
    pub name: String,
    /// Relation to where it came from; `None` for a code this build does not
    /// know.
    pub follow: Option<FollowMode>,
    /// A professional sent it (a delivery the user accepted).
    pub from_professional: bool,
    /// The professional's name when the user accepted it, if known.
    pub owner_name: Option<String>,
}

/// How a routine has been trained: what the routine list shows as active
/// and which day comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutineActivity {
    /// The routine.
    pub routine: RoutineId,
    /// Day of its first session.
    pub first_day: jiff::civil::Date,
    /// Day of its latest session.
    pub last_day: jiff::civil::Date,
    /// When its latest session started.
    pub last_started_at: jiff::Timestamp,
    /// The version that session followed.
    pub last_version: RoutineVersionId,
    /// The routine day that session followed, when it said.
    pub last_routine_day: Option<RoutineDayId>,
    /// Sessions that followed it.
    pub sessions: u32,
}

const MAX_NAME: usize = myos_core::routine::MAX_NAME_CHARS;

fn check_name(name: &str) -> Result<(), Error> {
    if !name.trim().is_empty() && name.chars().count() <= MAX_NAME {
        Ok(())
    } else {
        Err(Error::OutOfRange("routine name"))
    }
}

fn check_content(content: &RoutineContent) -> Result<(), Error> {
    let mut days = HashSet::new();
    for day in &content.days {
        if !days.insert(day.id) {
            return Err(Error::OutOfRange("duplicate routine day id"));
        }
    }
    let mut seen = HashSet::new();
    for item in content.items() {
        if !seen.insert(item.id) {
            return Err(Error::OutOfRange("duplicate routine item id"));
        }
        if item.sets == 0 {
            return Err(Error::OutOfRange("routine item sets"));
        }
        if let Some((min, max)) = item.reps
            && min > max
        {
            return Err(Error::OutOfRange("routine item reps"));
        }
        if item
            .note
            .as_deref()
            .is_some_and(|note| note.chars().count() > myos_core::routine::MAX_NOTE_CHARS)
        {
            return Err(Error::OutOfRange("routine item note"));
        }
    }
    for day in &content.days {
        if day.name.chars().count() > MAX_NAME {
            return Err(Error::OutOfRange("routine day name"));
        }
    }
    Ok(())
}

/// Insert version `number` of `routine` and return its id.
fn insert_version(
    tx: &Transaction<'_>,
    routine: Uuid,
    number: u32,
    content: &[u8],
    stamp: Stamp,
) -> Result<Uuid, Error> {
    let id = Uuid::now_v7();
    tx.execute(
        "INSERT INTO routine_version (id, routine_id, n, created_at, content, hlc, node, local_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id.as_bytes().as_slice(),
            routine.as_bytes().as_slice(),
            number,
            stamp.now_millis,
            content,
            sync::sql_hlc(stamp.hlc)?,
            stamp.node,
            stamp.local_seq,
        ],
    )?;
    sync::enqueue(tx, Entity::RoutineVersion, id, Op::Upsert, stamp)?;
    Ok(id)
}

/// Insert a routine head pointing at a fresh first version.
fn insert_routine(
    tx: &Transaction<'_>,
    name: &str,
    follow: FollowMode,
    upstream: Option<(Uuid, Option<Uuid>)>,
    content: &[u8],
    stamp: Stamp,
) -> Result<Uuid, Error> {
    insert_routine_as(tx, Uuid::now_v7(), name, follow, upstream, content, stamp)
}

/// [`insert_routine`] under a given id.
fn insert_routine_as(
    tx: &Transaction<'_>,
    id: Uuid,
    name: &str,
    follow: FollowMode,
    upstream: Option<(Uuid, Option<Uuid>)>,
    content: &[u8],
    stamp: Stamp,
) -> Result<Uuid, Error> {
    let version = insert_version(tx, id, 1, content, stamp)?;
    tx.execute(
        "INSERT INTO routine
           (id, name, current_version_id, upstream_id, follow_mode, followed_version_id,
            hlc, node, local_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id.as_bytes().as_slice(),
            name,
            version.as_bytes().as_slice(),
            upstream.map(|(routine, _)| *routine.as_bytes()),
            follow.code(),
            upstream
                .and_then(|(_, version)| version)
                .map(|version| *version.as_bytes()),
            sync::sql_hlc(stamp.hlc)?,
            stamp.node,
            stamp.local_seq,
        ],
    )?;
    sync::enqueue(tx, Entity::Routine, id, Op::Upsert, stamp)?;
    Ok(id)
}

/// Natural key of the starter routine: one per user, the same id on every
/// device of the account ([`crate::ids::natural`]).
pub(crate) const STARTER_KEY: &[u8] = b"starter";

/// Id of the starter routine under `key`.
pub(crate) fn starter_id(key: &[u8; 32]) -> Uuid {
    crate::ids::natural(key, Entity::Routine, &[STARTER_KEY])
}

/// Where the starter routine stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StarterRoutine {
    /// Never created.
    Absent,
    /// Created and live.
    Live(RoutineId),
    /// Created, then deleted by the user: never created again.
    Deleted,
}

impl Store {
    /// Where the starter routine stands.
    pub fn starter_routine(&self) -> Result<StarterRoutine, Error> {
        let key: Zeroizing<[u8; 32]> = Zeroizing::new(self.conn().cached_row(
            "SELECT user_key FROM sync_state WHERE k = 1",
            [],
            |row| row.get(0),
        )?);
        let id = starter_id(&key);
        let deleted: Option<Option<i64>> = self
            .conn()
            .cached_row(
                "SELECT deleted_at FROM routine WHERE id = ?1",
                [id.as_bytes().as_slice()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(match deleted {
            None => StarterRoutine::Absent,
            Some(None) => StarterRoutine::Live(Id::from(id)),
            Some(Some(_)) => StarterRoutine::Deleted,
        })
    }

    /// Create the starter routine once: a live one is returned as it is
    /// (another device may have made it), a deleted one stays deleted
    /// ([`Error::NotFound`]).
    pub fn create_starter_routine(
        &mut self,
        name: &str,
        content: &RoutineContent,
    ) -> Result<RoutineId, Error> {
        check_name(name)?;
        check_content(content)?;
        let bytes = encode_routine(content)?;
        let id = self.write(|tx, stamp| {
            let key = crate::profile::user_key(tx)?;
            let id = starter_id(&key);
            let deleted: Option<Option<i64>> = tx
                .query_row(
                    "SELECT deleted_at FROM routine WHERE id = ?1",
                    [id.as_bytes().as_slice()],
                    |row| row.get(0),
                )
                .optional()?;
            match deleted {
                Some(None) => Ok(id),
                Some(Some(_)) => Err(Error::NotFound("starter routine")),
                None => insert_routine_as(tx, id, name, FollowMode::Own, None, &bytes, stamp),
            }
        })?;
        Ok(Id::from(id))
    }

    /// Create one of the user's own routines.
    pub fn create_routine(
        &mut self,
        name: &str,
        content: &RoutineContent,
    ) -> Result<RoutineId, Error> {
        check_name(name)?;
        check_content(content)?;
        let bytes = encode_routine(content)?;
        let id =
            self.write(|tx, stamp| insert_routine(tx, name, FollowMode::Own, None, &bytes, stamp))?;
        Ok(Id::from(id))
    }

    /// Save new content for a live routine as its next version.
    pub fn save_routine_version(
        &mut self,
        routine: RoutineId,
        content: &RoutineContent,
    ) -> Result<RoutineVersionId, Error> {
        self.next_version(routine, content, None)
    }

    /// Next version of a live routine; `followed` records the upstream
    /// version it came from.
    fn next_version(
        &mut self,
        routine: RoutineId,
        content: &RoutineContent,
        followed: Option<RoutineVersionId>,
    ) -> Result<RoutineVersionId, Error> {
        let followed = followed.map(|version| *version.uuid().as_bytes());
        check_content(content)?;
        let bytes = encode_routine(content)?;
        let routine = routine.uuid();
        let version = self.write(|tx, stamp| {
            let latest: Option<u32> = tx
                .query_row(
                    "SELECT (SELECT max(v.n) FROM routine_version v WHERE v.routine_id = r.id)
                     FROM routine r WHERE r.id = ?1 AND r.deleted_at IS NULL",
                    [routine.as_bytes().as_slice()],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound("live routine"))?;
            let number = latest
                .unwrap_or(0)
                .checked_add(1)
                .ok_or(Error::OutOfRange("routine versions"))?;
            let version = insert_version(tx, routine, number, &bytes, stamp)?;
            tx.execute(
                "UPDATE routine SET current_version_id = ?2,
                   followed_version_id = coalesce(?6, followed_version_id),
                   hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1",
                params![
                    routine.as_bytes().as_slice(),
                    version.as_bytes().as_slice(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                    followed.as_ref().map(<[u8; 16]>::as_slice),
                ],
            )?;
            sync::enqueue(tx, Entity::Routine, routine, Op::Upsert, stamp)?;
            Ok(version)
        })?;
        Ok(Id::from(version))
    }

    /// Copy a live routine. `Follow` keeps the followed version so new
    /// upstream versions can be offered; `Copy` only records where it came
    /// from; `Own` is a plain duplicate.
    pub fn copy_routine(
        &mut self,
        source: RoutineId,
        follow: FollowMode,
        name: &str,
    ) -> Result<RoutineId, Error> {
        check_name(name)?;
        let source = source.uuid();
        let id = self.write(|tx, stamp| {
            let (version, content): ([u8; 16], Vec<u8>) = tx
                .query_row(
                    "SELECT v.id, v.content FROM routine r
                     JOIN routine_version v ON v.id = r.current_version_id
                     WHERE r.id = ?1 AND r.deleted_at IS NULL",
                    [source.as_bytes().as_slice()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .ok_or(Error::NotFound("live routine"))?;
            let upstream = match follow {
                FollowMode::Own => None,
                FollowMode::Copy => Some((source, None)),
                FollowMode::Follow => Some((source, Some(Uuid::from_bytes(version)))),
            };
            insert_routine(tx, name, follow, upstream, &content, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Store a routine received through a share link or a professional's
    /// delivery: `content` is what the sender's version held,
    /// `followed_version` the sender's version id (a `Follow` routine takes
    /// newer versions by comparing it).
    pub fn receive_routine(
        &mut self,
        name: &str,
        follow: FollowMode,
        followed_version: RoutineVersionId,
        content: &RoutineContent,
    ) -> Result<RoutineId, Error> {
        self.receive(name, follow, followed_version, content, None, None)
    }

    /// Store a routine a professional sent: like [`Store::receive_routine`]
    /// as a copy, with `professional` as its owner, so lists can tell it
    /// from the user's own and from shared links, and the professional's
    /// name as it was then (`None` when unknown; blank or too long names
    /// are dropped).
    pub fn receive_delivered_routine(
        &mut self,
        name: &str,
        professional: Uuid,
        professional_name: Option<&str>,
        delivery: RoutineVersionId,
        content: &RoutineContent,
    ) -> Result<RoutineId, Error> {
        let owner_name = professional_name
            .map(str::trim)
            .filter(|name| !name.is_empty() && name.chars().count() <= MAX_NAME);
        self.receive(
            name,
            FollowMode::Copy,
            delivery,
            content,
            Some((professional, owner_name)),
            None,
        )
    }

    /// Receive a professional's routine sent with "follow my changes":
    /// the first delivery of `upstream` (the professional's routine) adds
    /// a `Follow` routine, later ones become its next versions.
    pub fn receive_followed_routine(
        &mut self,
        name: &str,
        professional: Uuid,
        professional_name: Option<&str>,
        delivery: RoutineVersionId,
        upstream: Uuid,
        content: &RoutineContent,
    ) -> Result<RoutineId, Error> {
        let existing: Option<[u8; 16]> = self
            .conn()
            .cached_row(
                "SELECT id FROM routine
                 WHERE upstream_id = ?1 AND owner_user_id = ?2 AND follow_mode = ?3
                   AND deleted_at IS NULL",
                params![
                    upstream.as_bytes().as_slice(),
                    professional.as_bytes().as_slice(),
                    FollowMode::Follow.code()
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            let routine = Id::from(Uuid::from_bytes(id));
            self.follow_routine_version(routine, delivery, content)?;
            return Ok(routine);
        }
        let owner_name = professional_name
            .map(str::trim)
            .filter(|name| !name.is_empty() && name.chars().count() <= MAX_NAME);
        self.receive(
            name,
            FollowMode::Follow,
            delivery,
            content,
            Some((professional, owner_name)),
            Some(upstream),
        )
    }

    /// The live routine following `upstream` of `professional`, if one
    /// was received.
    pub fn followed_routine_of(
        &self,
        professional: Uuid,
        upstream: Uuid,
    ) -> Result<Option<RoutineId>, Error> {
        Ok(self
            .conn()
            .cached_row(
                "SELECT id FROM routine
                 WHERE upstream_id = ?1 AND owner_user_id = ?2 AND follow_mode = ?3
                   AND deleted_at IS NULL",
                params![
                    upstream.as_bytes().as_slice(),
                    professional.as_bytes().as_slice(),
                    FollowMode::Follow.code()
                ],
                |row| row.get::<_, [u8; 16]>(0),
            )
            .optional()?
            .map(|id| Id::from(Uuid::from_bytes(id))))
    }

    fn receive(
        &mut self,
        name: &str,
        follow: FollowMode,
        followed_version: RoutineVersionId,
        content: &RoutineContent,
        owner: Option<(Uuid, Option<&str>)>,
        upstream: Option<Uuid>,
    ) -> Result<RoutineId, Error> {
        check_name(name)?;
        check_content(content)?;
        let bytes = encode_routine(content)?;
        let followed = followed_version.uuid();
        let id = self.write(|tx, stamp| {
            let id = insert_routine(
                tx,
                name,
                follow,
                upstream.map(|upstream| (upstream, None)),
                &bytes,
                stamp,
            )?;
            tx.execute(
                "UPDATE routine SET followed_version_id = ?2, owner_user_id = ?3, owner_name = ?4
                 WHERE id = ?1",
                params![
                    id.as_bytes().as_slice(),
                    followed.as_bytes().as_slice(),
                    owner.map(|(owner, _)| *owner.as_bytes()),
                    owner.and_then(|(_, name)| name),
                ],
            )?;
            Ok(id)
        })?;
        Ok(Id::from(id))
    }

    /// Take a newer upstream version into a received `Follow` routine: the
    /// content becomes its next version and `followed_version` is recorded.
    pub fn follow_routine_version(
        &mut self,
        routine: RoutineId,
        followed_version: RoutineVersionId,
        content: &RoutineContent,
    ) -> Result<RoutineVersionId, Error> {
        self.next_version(routine, content, Some(followed_version))
    }

    /// Rename a live routine.
    pub fn rename_routine(&mut self, routine: RoutineId, name: &str) -> Result<(), Error> {
        check_name(name)?;
        let id = routine.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE routine SET name = ?2, hlc = ?3, node = ?4,
                   local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    name,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live routine"));
            }
            sync::enqueue(tx, Entity::Routine, id, Op::Upsert, stamp)
        })
    }

    /// Tombstone a routine. Its versions stay, so logged sets keep resolving.
    pub fn delete_routine(&mut self, routine: RoutineId) -> Result<(), Error> {
        let id = routine.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE routine SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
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
                return Err(Error::NotFound("live routine"));
            }
            sync::enqueue(tx, Entity::Routine, id, Op::Delete, stamp)
        })
    }

    /// A live routine with its current content.
    pub fn routine(&self, routine: RoutineId) -> Result<StoredRoutine, Error> {
        type Head = (
            String,
            i64,
            Option<[u8; 16]>,
            [u8; 16],
            u32,
            Vec<u8>,
            Option<[u8; 16]>,
        );
        let id = routine.uuid();
        let (name, follow, upstream, version, number, content, followed): Head = self
            .conn()
            // The head may arrive before its current version: fall back to the
            // newest version present. Version numbers can repeat across
            // devices, so order by (n, hlc, node).
            .query_row(
                "SELECT r.name, r.follow_mode, r.upstream_id, v.id, v.n, v.content,
                   r.followed_version_id
                 FROM routine r JOIN routine_version v ON v.id = coalesce(
                   (SELECT id FROM routine_version WHERE id = r.current_version_id),
                   (SELECT id FROM routine_version WHERE routine_id = r.id
                    ORDER BY n DESC, hlc DESC, node DESC LIMIT 1))
                 WHERE r.id = ?1 AND r.deleted_at IS NULL",
                [id.as_bytes().as_slice()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get::<_, Option<[u8; 16]>>(6)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Error::NotFound("live routine"))?;
        let follow = u16::try_from(follow)
            .ok()
            .and_then(FollowMode::from_code)
            .ok_or(Error::OutOfRange("follow mode"))?;
        Ok(StoredRoutine {
            id: routine,
            name,
            follow,
            upstream: upstream.map(|bytes| Id::from(Uuid::from_bytes(bytes))),
            followed_version: followed.map(|bytes| Id::from(Uuid::from_bytes(bytes))),
            version: Id::from(Uuid::from_bytes(version)),
            number,
            content: decode_routine(&content)?,
        })
    }

    /// Content of any version (also of deleted routines), for sets that
    /// point at an older version.
    pub fn routine_version(&self, version: RoutineVersionId) -> Result<RoutineContent, Error> {
        let content: Vec<u8> = self
            .conn()
            .cached_row(
                "SELECT content FROM routine_version WHERE id = ?1",
                [version.uuid().as_bytes().as_slice()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound("routine version"))?;
        Ok(decode_routine(&content)?)
    }

    /// Live routines, by name.
    pub fn routines(&self) -> Result<Vec<RoutineSummary>, Error> {
        self.conn()
            .prepare_cached(
                "SELECT id, name, follow_mode, owner_user_id IS NOT NULL, owner_name FROM routine
                 WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE, id",
            )?
            .query_map([], |row| {
                Ok(RoutineSummary {
                    id: Id::from(Uuid::from_bytes(row.get(0)?)),
                    name: row.get(1)?,
                    follow: u16::try_from(row.get::<_, i64>(2)?)
                        .ok()
                        .and_then(FollowMode::from_code),
                    from_professional: row.get(3)?,
                    owner_name: row.get(4)?,
                })
            })?
            .collect::<Result<_, _>>()
            .map_err(Error::from)
    }

    /// How each live routine has been trained, for the routines that
    /// sessions followed: first and latest day, the latest session's
    /// version and routine day, and how many sessions.
    pub fn routine_activity(&self) -> Result<Vec<RoutineActivity>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT v.routine_id, min(w.day), count(*),
               (SELECT w2.id FROM workout_session w2
                JOIN routine_version v2 ON v2.id = w2.routine_version_id
                WHERE v2.routine_id = v.routine_id AND w2.deleted_at IS NULL
                ORDER BY w2.started_at DESC, w2.id DESC LIMIT 1)
             FROM workout_session w
             JOIN routine_version v ON v.id = w.routine_version_id
             JOIN routine r ON r.id = v.routine_id AND r.deleted_at IS NULL
             WHERE w.deleted_at IS NULL
             GROUP BY v.routine_id",
        )?;
        let heads = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, [u8; 16]>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, [u8; 16]>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::with_capacity(heads.len());
        for (routine, first_day, sessions, latest) in heads {
            let (last_day, started_at, version, day): (i64, i64, [u8; 16], Option<[u8; 16]>) =
                self.conn().cached_row(
                    "SELECT day, started_at, routine_version_id, routine_day_id
                     FROM workout_session WHERE id = ?1",
                    [latest.as_slice()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )?;
            out.push(RoutineActivity {
                routine: Id::from(Uuid::from_bytes(routine)),
                first_day: crate::convert::day_from_number(first_day)?,
                last_day: crate::convert::day_from_number(last_day)?,
                last_started_at: jiff::Timestamp::from_millisecond(started_at)
                    .map_err(|_| Error::OutOfRange("started_at"))?,
                last_version: Id::from(Uuid::from_bytes(version)),
                last_routine_day: day.map(|day| Id::from(Uuid::from_bytes(day))),
                sessions: u32::try_from(sessions).unwrap_or(u32::MAX),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DatabaseKey;

    #[test]
    fn a_head_ahead_of_its_version_reads_the_newest_present() -> Result<(), Error> {
        let mut store = Store::open_in_memory(&DatabaseKey::generate()?)?;
        let content = RoutineContent::default();
        let id = store.create_routine("PPL", &content)?;
        let second = store.save_routine_version(id, &content)?;
        // The head synced with a version that has not arrived yet.
        store.conn.execute(
            "UPDATE routine SET current_version_id = ?1",
            [Uuid::now_v7().as_bytes().as_slice()],
        )?;
        let stored = store.routine(id)?;
        assert_eq!((stored.version, stored.number), (second, 2));
        Ok(())
    }
}

/// The secret of a share link: shown once, only its SHA-256 is stored.
#[derive(Clone, PartialEq, Eq)]
pub struct ShareToken([u8; 16]);

impl ShareToken {
    /// The token bytes, for the link.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// SHA-256 of the token: what the store keeps and a server looks up.
    #[must_use]
    pub fn hash(&self) -> [u8; 32] {
        use sha2::Digest as _;
        sha2::Sha256::digest(self.0).into()
    }
}

// Manual: the token is a secret and never printed.
impl std::fmt::Debug for ShareToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ShareToken(..)")
    }
}

impl Store {
    /// How much of routine `version` was done in `span` (sets logged with
    /// `log_routine_set`).
    pub fn routine_adherence(
        &self,
        version: RoutineVersionId,
        span: myos_core::volume::DaySpan,
    ) -> Result<myos_core::routine::RoutineAdherence, Error> {
        let content = self.routine_version(version)?;
        let done = self.routine_sets_done(version, span)?;
        Ok(myos_core::routine::RoutineAdherence::compute(
            &content, &done,
        ))
    }

    /// Working sets logged against `routine` (any of its versions) per
    /// day of `span`: what D3's "Plan vs. realizado" compares with the
    /// routine's weekday plan.
    pub fn routine_sets_by_day(
        &self,
        routine: RoutineId,
        span: myos_core::volume::DaySpan,
    ) -> Result<std::collections::BTreeMap<jiff::civil::Date, u16>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT w.day, count(*) FROM set_entry s
             JOIN workout_session w ON w.id = s.session_id
             JOIN routine_version v ON v.id = w.routine_version_id
             WHERE s.deleted_at IS NULL AND w.deleted_at IS NULL
               AND v.routine_id = ?1 AND w.day BETWEEN ?2 AND ?3
               AND s.routine_item_id IS NOT NULL AND s.kind <> ?4
             GROUP BY w.day",
        )?;
        let rows = statement.query_map(
            params![
                routine.uuid().as_bytes().as_slice(),
                crate::convert::day_number(span.first())?,
                crate::convert::day_number(span.last())?,
                myos_core::session::SetKind::Warmup.code(),
            ],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )?;
        let mut out = std::collections::BTreeMap::new();
        for row in rows {
            let (day, sets) = row?;
            out.insert(
                crate::convert::day_from_number(day)?,
                u16::try_from(sets).unwrap_or(u16::MAX),
            );
        }
        Ok(out)
    }

    /// Create a share link for a live routine; the token is returned once.
    pub fn share_routine(
        &mut self,
        routine: RoutineId,
        mode: myos_core::routine::ShareMode,
        include_loads: bool,
        expires_at: Option<jiff::Timestamp>,
    ) -> Result<(myos_core::routine::RoutineShareId, ShareToken), Error> {
        let mut secret = [0_u8; 16];
        getrandom::fill(&mut secret).map_err(Error::Random)?;
        let token = ShareToken(secret);
        let hash = token.hash();
        let routine = routine.uuid();
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            let live: bool = tx.query_row(
                "SELECT count(*) > 0 FROM routine WHERE id = ?1 AND deleted_at IS NULL",
                [routine.as_bytes().as_slice()],
                |row| row.get(0),
            )?;
            if !live {
                return Err(Error::NotFound("live routine"));
            }
            if expires_at.is_some_and(|expires| expires.as_millisecond() <= stamp.now_millis) {
                return Err(Error::OutOfRange("share expiry"));
            }
            tx.execute(
                "INSERT INTO routine_share
                   (id, routine_id, mode, include_loads, token_hash, created_at, expires_at,
                    hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id.as_bytes().as_slice(),
                    routine.as_bytes().as_slice(),
                    mode.code(),
                    include_loads,
                    hash.as_slice(),
                    stamp.now_millis,
                    expires_at.map(jiff::Timestamp::as_millisecond),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::RoutineShare, id, Op::Upsert, stamp)
        })?;
        Ok((Id::from(id), token))
    }

    /// Revoke a share link at once.
    pub fn revoke_share(&mut self, share: myos_core::routine::RoutineShareId) -> Result<(), Error> {
        let id = share.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE routine_share SET revoked_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL AND revoked_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("active share"));
            }
            sync::enqueue(tx, Entity::RoutineShare, id, Op::Upsert, stamp)
        })
    }

    /// Share links of a routine, newest first.
    pub fn routine_shares(
        &self,
        routine: RoutineId,
    ) -> Result<
        Vec<(
            myos_core::routine::RoutineShareId,
            myos_core::routine::RoutineShare,
        )>,
        Error,
    > {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, mode, include_loads, created_at, expires_at, revoked_at
             FROM routine_share WHERE routine_id = ?1 AND deleted_at IS NULL
             ORDER BY created_at DESC, id DESC",
        )?;
        let mut rows = statement.query([routine.uuid().as_bytes().as_slice()])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let instant = |at: Option<i64>| at.map(jiff::Timestamp::from_millisecond).transpose();
            let (Some(mode), Ok(created_at), Ok(expires_at), Ok(revoked_at)) = (
                u16::try_from(row.get::<_, i64>(1)?)
                    .ok()
                    .and_then(myos_core::routine::ShareMode::from_code),
                jiff::Timestamp::from_millisecond(row.get(3)?),
                instant(row.get(4)?),
                instant(row.get(5)?),
            ) else {
                continue;
            };
            out.push((
                Id::from(Uuid::from_bytes(row.get(0)?)),
                myos_core::routine::RoutineShare {
                    routine,
                    mode,
                    include_loads: row.get(2)?,
                    created_at,
                    expires_at,
                    revoked_at,
                },
            ));
        }
        Ok(out)
    }

    /// What a share link hands out: the routine's current content, without
    /// loads unless the link includes them. Never history or body data.
    pub fn shared_content(
        &self,
        share: myos_core::routine::RoutineShareId,
        now: jiff::Timestamp,
    ) -> Result<RoutineContent, Error> {
        let (routine, include_loads): ([u8; 16], bool) = self
            .conn()
            .query_row(
                "SELECT routine_id, include_loads FROM routine_share
                 WHERE id = ?1 AND deleted_at IS NULL AND revoked_at IS NULL
                   AND (expires_at IS NULL OR expires_at > ?2)",
                params![share.uuid().as_bytes().as_slice(), now.as_millisecond()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("active share"))?;
        let content = self.routine(Id::from(Uuid::from_bytes(routine)))?.content;
        Ok(if include_loads {
            content
        } else {
            content.without_loads()
        })
    }
}
