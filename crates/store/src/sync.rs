//! Sync outbox: which rows changed since the last push.

use myos_core::code::Code;
use rusqlite::{OptionalExtension, Transaction};
use uuid::Uuid;

use crate::{Error, Hlc, Stamp, Store};

/// A synced table. Codes travel in sync payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Entity {
    /// `workout_session`.
    WorkoutSession,
    /// `set_entry`.
    SetEntry,
    /// `profile`.
    Profile,
    /// `profile_goal`.
    ProfileGoal,
    /// `preferences`.
    Preferences,
    /// `custom_exercise` with its targets.
    CustomExercise,
    /// `import_batch`.
    ImportBatch,
    /// `external_activity`.
    ExternalActivity,
    /// `body_measurement`.
    BodyMeasurement,
    /// `custom_food` with its portions.
    CustomFood,
    /// `recipe` with its items.
    Recipe,
    /// `meal`.
    Meal,
    /// `meal_item`.
    MealItem,
    /// `routine` (head).
    Routine,
    /// `routine_version`.
    RoutineVersion,
    /// `nutrition_plan` (head).
    NutritionPlan,
    /// `nutrition_plan_version`.
    NutritionPlanVersion,
    /// `plan_phase`.
    PlanPhase,
    /// `plan_event`.
    PlanEvent,
    /// `calibration_result`.
    CalibrationResult,
    /// `volume_range_override`.
    VolumeRangeOverride,
    /// `suggestion`.
    Suggestion,
    /// `suggestion_response`.
    SuggestionResponse,
    /// `equipment_profile` with its items.
    EquipmentProfile,
    /// `daily_checkin`.
    DailyCheckIn,
    /// `cycle_settings`.
    CycleSettings,
    /// `cycle_context`.
    CycleContext,
    /// `cycle_period`.
    CyclePeriod,
    /// `cycle_day`.
    CycleDay,
    /// `cycle_status`.
    CycleStatus,
    /// `body_goal`.
    BodyGoal,
    /// `routine_share`.
    RoutineShare,
    /// `week_range`.
    WeekRange,
    /// `client_note`.
    ClientNote,
}

myos_core::codes!(Entity {
    WorkoutSession = 1,
    SetEntry = 2,
    Profile = 3,
    ProfileGoal = 4,
    Preferences = 5,
    CustomExercise = 6,
    ImportBatch = 7,
    ExternalActivity = 8,
    BodyMeasurement = 9,
    CustomFood = 10,
    Recipe = 11,
    Meal = 12,
    MealItem = 13,
    Routine = 14,
    RoutineVersion = 15,
    NutritionPlan = 16,
    NutritionPlanVersion = 17,
    PlanPhase = 18,
    PlanEvent = 19,
    CalibrationResult = 20,
    VolumeRangeOverride = 21,
    Suggestion = 22,
    SuggestionResponse = 23,
    EquipmentProfile = 24,
    DailyCheckIn = 25,
    CycleSettings = 26,
    CycleContext = 27,
    CyclePeriod = 28,
    CycleDay = 29,
    CycleStatus = 30,
    BodyGoal = 31,
    RoutineShare = 32,
    WeekRange = 33,
    ClientNote = 34,
});

impl Entity {
    /// Consent, export and deletion group of the entity.
    #[must_use]
    pub fn category(self) -> myos_sync_wire::category::Category {
        use myos_sync_wire::category::{Category, of_entity};
        // Every entity is in the shared table (pinned by a test); preferences
        // are the safest fallback since they are never shared.
        of_entity(self.code()).unwrap_or(Category::Settings)
    }
}

/// What happened to a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    /// Created or changed.
    Upsert,
    /// Tombstoned.
    Delete,
    /// Tombstone lifted on purpose (deletes otherwise win).
    Restore,
}

myos_core::codes!(Op {
    Upsert = 1,
    Delete = 2,
    Restore = 3,
});

/// A row waiting to be pushed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxEntry {
    /// Order of the first unpushed change.
    pub seq: i64,
    /// Idempotency key for the server.
    pub op_id: Uuid,
    /// Table, or `None` for a code this build does not know.
    pub entity: Option<Entity>,
    /// Row.
    pub row_id: Uuid,
    /// Latest operation.
    pub op: Option<Op>,
    /// Clock of the latest write.
    pub hlc: Hlc,
}

pub(crate) fn sql_hlc(hlc: Hlc) -> Result<i64, Error> {
    i64::try_from(hlc.get()).map_err(|_| Error::OutOfRange("hlc"))
}

/// A synced row that belongs to another one: deleting the parent deletes
/// it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Child {
    parent: Entity,
    entity: Entity,
    /// Child column holding the parent id.
    column: &'static str,
    /// SQL condition (on the child's table) of the children that stay: a
    /// routine version that logged sessions or a following routine still use
    /// outlives its head.
    keep: &'static str,
}

/// Every parent → child link.
pub(crate) const CHILDREN: &[Child] = &[
    Child {
        parent: Entity::WorkoutSession,
        entity: Entity::SetEntry,
        column: "session_id",
        keep: "",
    },
    Child {
        parent: Entity::WorkoutSession,
        entity: Entity::ExternalActivity,
        column: "session_id",
        keep: "",
    },
    Child {
        parent: Entity::Meal,
        entity: Entity::MealItem,
        column: "meal_id",
        keep: "",
    },
    Child {
        parent: Entity::Routine,
        entity: Entity::RoutineVersion,
        column: "routine_id",
        keep: "EXISTS (SELECT 1 FROM workout_session s WHERE s.routine_version_id = \
               routine_version.id AND s.deleted_at IS NULL) \
               OR EXISTS (SELECT 1 FROM routine r WHERE r.followed_version_id = \
               routine_version.id AND r.deleted_at IS NULL)",
    },
    Child {
        parent: Entity::Routine,
        entity: Entity::RoutineShare,
        column: "routine_id",
        keep: "",
    },
    Child {
        parent: Entity::NutritionPlan,
        entity: Entity::NutritionPlanVersion,
        column: "plan_id",
        keep: "",
    },
    Child {
        parent: Entity::Suggestion,
        entity: Entity::SuggestionResponse,
        column: "suggestion_id",
        keep: "",
    },
];

/// Erase a tombstoned row's data, its attachments and its children.
fn erase(tx: &Transaction<'_>, entity: Entity, row_id: Uuid, stamp: Stamp) -> Result<(), Error> {
    if let Some(spec) = crate::spec::of(entity) {
        crate::payload::scrub_row(tx, spec, row_id)?;
    }
    crate::local::drop_attachments(tx, entity, row_id)?;
    for link in CHILDREN.iter().filter(|link| link.parent == entity) {
        let Some(spec) = crate::spec::of(link.entity) else {
            continue;
        };
        let keep = if link.keep.is_empty() {
            String::new()
        } else {
            format!(" AND NOT ({})", link.keep)
        };
        let children: Vec<[u8; 16]> = tx
            .prepare_cached(&format!(
                "UPDATE {table} SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE {column} = ?1 AND deleted_at IS NULL{keep} RETURNING id",
                table = spec.table,
                column = link.column,
            ))?
            .query_map(
                rusqlite::params![
                    row_id.as_bytes().as_slice(),
                    stamp.now_millis,
                    sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
                |row| row.get(0),
            )?
            .collect::<Result<_, _>>()?;
        for id in children {
            enqueue(tx, link.entity, Uuid::from_bytes(id), Op::Delete, stamp)?;
        }
    }
    Ok(())
}

/// Queue `row_id` for push. A pending entry for the same row is replaced by
/// one at the end of the queue, with a fresh `op_id` (the old one may already
/// have a server receipt from an attempt that timed out): pushing in queue
/// order then always sends a row after what it references (a routine head
/// after its new version). An explicit restore is not downgraded to a plain
/// upsert: deletes win unless restored.
///
/// A delete erases the row's data in place (the tombstone keeps its id,
/// natural key and clocks), drops its local attachments and tombstones the
/// live rows that belong to it ([`CHILDREN`]).
pub(crate) fn enqueue(
    tx: &Transaction<'_>,
    entity: Entity,
    row_id: Uuid,
    op: Op,
    stamp: Stamp,
) -> Result<(), Error> {
    if op == Op::Delete {
        erase(tx, entity, row_id, stamp)?;
    }
    if let Some(spec) = crate::spec::of(entity)
        && spec.per_field
    {
        restamp_fields(tx, spec, row_id, stamp)?;
    }
    let previous: Option<u16> = tx
        .query_row(
            "DELETE FROM sync_outbox WHERE entity = ?1 AND row_id = ?2 AND state = 0
             RETURNING op",
            (entity.code(), row_id.as_bytes().as_slice()),
            |row| row.get(0),
        )
        .optional()?;
    let op = match (previous.and_then(Op::from_code), op) {
        (Some(Op::Restore), Op::Upsert) => Op::Restore,
        (_, op) => op,
    };
    tx.execute(
        "INSERT INTO sync_outbox (op_id, entity, row_id, op, hlc, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            Uuid::now_v7().as_bytes().as_slice(),
            entity.code(),
            row_id.as_bytes().as_slice(),
            op.code(),
            sql_hlc(stamp.hlc)?,
            stamp.now_millis,
        ),
    )?;
    Ok(())
}

impl Store {
    /// The payload this device would push for a row now (`None` when the row
    /// is gone): a tombstone is only `deleted_at` and its field clocks.
    pub fn row_payload(&self, entity: Entity, row_id: Uuid) -> Result<Option<Vec<u8>>, Error> {
        crate::spec::of(entity).map_or(Ok(None), |spec| {
            crate::payload::build(self.conn(), spec, row_id)
        })
    }

    /// Local changes the server refused for good or that wait for an app
    /// update (counted up to `limit`): they are not on the server.
    pub fn failed_outbox(&self, limit: u32) -> Result<u32, Error> {
        let count: i64 = self.conn().query_row(
            "SELECT count(*) FROM (SELECT 1 FROM sync_outbox WHERE state = 2 LIMIT ?1)",
            [limit],
            |row| row.get(0),
        )?;
        Ok(u32::try_from(count).unwrap_or(limit))
    }

    /// Whether local changes wait because the account's storage on the
    /// server is full (the last answer for one of them).
    pub fn outbox_over_quota(&self) -> Result<bool, Error> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM sync_outbox WHERE state = 0 AND error_code = ?1)",
            [myos_sync_wire::protocol::reject::QUOTA],
            |row| row.get(0),
        )?)
    }

    /// Pending outbox entries, oldest first.
    pub fn pending_outbox(&self, limit: u32) -> Result<Vec<OutboxEntry>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT seq, op_id, entity, row_id, op, hlc FROM sync_outbox
             WHERE state = 0 ORDER BY seq LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, [u8; 16]>(1)?,
                row.get::<_, u16>(2)?,
                row.get::<_, [u8; 16]>(3)?,
                row.get::<_, u16>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;
        rows.map(|row| {
            let (seq, op_id, entity, row_id, op, hlc) = row?;
            Ok(OutboxEntry {
                seq,
                op_id: Uuid::from_bytes(op_id),
                entity: Entity::from_code(entity),
                row_id: Uuid::from_bytes(row_id),
                op: Op::from_code(op),
                hlc: Hlc::from_raw(u64::try_from(hlc).map_err(|_| Error::OutOfRange("hlc"))?),
            })
        })
        .collect()
    }
}

/// Field clocks of a row merged per field after a local write: fields whose
/// value changed get the write's clock, the rest keep theirs.
fn restamp_fields(
    tx: &Transaction<'_>,
    spec: &crate::spec::TableSpec,
    row_id: Uuid,
    stamp: Stamp,
) -> Result<(), Error> {
    let Some(record) = crate::payload::build_record(tx, spec, row_id)? else {
        return Ok(());
    };
    let previous = myos_sync_wire::merge::read_clocks(&record)?;
    // Every column of the table gets a clock, absent ones too: a cleared
    // field must beat an older value from another device.
    let known: Vec<u16> = std::iter::once(crate::spec::TAG_DELETED_AT)
        .chain((0..spec.columns.len()).map(crate::spec::TableSpec::tag))
        .collect();
    let clocks =
        myos_sync_wire::merge::restamp(&record, &previous, stamp.hlc.get(), stamp.node, &known);
    tx.execute(
        &format!("UPDATE {} SET field_hlc = ?2 WHERE id = ?1", spec.table),
        (
            row_id.as_bytes().as_slice(),
            myos_sync_wire::merge::write_clocks(&clocks).encode(),
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use jiff::civil::date;
    use myos_core::id::Id;
    use myos_core::session::{SessionOrigin, SetRecord};
    use myos_core::units::Mass;

    use crate::{DatabaseKey, SessionDraft, Store};

    #[test]
    fn a_deleted_row_keeps_no_data_on_the_device() {
        let mut store =
            Store::open_in_memory(&DatabaseKey::generate().expect("invariant: key generation"))
                .expect("invariant: memory store opens");
        let session = store
            .start_session(SessionDraft {
                started_at: Timestamp::from_second(1_795_000_000).expect("invariant: in range"),
                day: date(2026, 11, 18),
                tz_offset_min: 60,
                origin: SessionOrigin::Manual,
            })
            .expect("invariant: valid session");
        store
            .log_set(
                session,
                &SetRecord::new(Id::generate())
                    .with_lift(Mass::from_kg(80.0).expect("invariant: valid mass"), 8),
            )
            .expect("invariant: valid set");
        store
            .delete_session(session)
            .expect("invariant: live session");
        let (load, reps, set_day, live): (Option<i64>, Option<i64>, i64, i64) = store
            .conn()
            .query_row(
                "SELECT load_g, reps, day, deleted_at IS NULL FROM set_entry",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("invariant: the set row stays as a tombstone");
        assert_eq!((load, reps, set_day, live), (None, None, 0, 0));
        let (started, offset): (i64, i64) = store
            .conn()
            .query_row(
                "SELECT started_at, tz_offset_min FROM workout_session",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("invariant: the session row stays as a tombstone");
        assert_eq!((started, offset), (0, 0));
        let touched: Vec<i64> = store
            .conn()
            .prepare("SELECT day FROM derived_touched_day")
            .expect("invariant: table exists")
            .query_map([], |row| row.get(0))
            .expect("invariant: query runs")
            .collect::<Result<_, _>>()
            .expect("invariant: rows read");
        assert_eq!(touched.len(), 1, "the day the rows were on is recomputed");
    }
}
