//! User-created exercises.

use std::collections::HashMap;

use myos_core::cardio::CardioActivity;
use myos_core::code::Code;
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, ExerciseId, Modality};
use myos_core::id::Id;
use myos_core::movement::MovementSet;
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget, Share};
use myos_core::profile::Level;
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::sync::{self, Entity, Op};
use crate::{Error, Stamp, Store};

/// A user exercise with its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomExercise {
    /// What the load engine needs.
    pub exercise: Exercise,
    /// Name shown to the user.
    pub name: String,
}

/// What a user exercise is made of, before it has an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseDraft {
    /// Name shown to the user.
    pub name: String,
    /// How it is measured.
    pub modality: Modality,
    /// Cardio activity (cardio only); decides how its estimated load splits
    /// across muscles, `targets` do otherwise.
    pub activity: Option<CardioActivity>,
    /// Muscles it works.
    pub targets: Vec<MuscleTarget>,
    /// Movement patterns.
    pub movement: MovementSet,
    /// Equipment it needs (all of it).
    pub equipment: EquipmentSet,
    /// Skill level it suits.
    pub level: Option<Level>,
}

impl ExerciseDraft {
    /// A `modality` exercise named `name` with nothing else set.
    #[must_use]
    pub fn new(name: impl Into<String>, modality: Modality) -> Self {
        Self {
            name: name.into(),
            modality,
            activity: None,
            targets: Vec::new(),
            movement: MovementSet::EMPTY,
            equipment: EquipmentSet::EMPTY,
            level: None,
        }
    }

    /// Set the cardio activity.
    #[must_use]
    pub const fn with_activity(mut self, activity: CardioActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// Set the muscle targets.
    #[must_use]
    pub fn with_targets(mut self, targets: Vec<MuscleTarget>) -> Self {
        self.targets = targets;
        self
    }

    /// Set the movement patterns.
    #[must_use]
    pub const fn with_movement(mut self, movement: MovementSet) -> Self {
        self.movement = movement;
        self
    }

    /// Set the equipment it needs.
    #[must_use]
    pub const fn with_equipment(mut self, equipment: EquipmentSet) -> Self {
        self.equipment = equipment;
        self
    }

    /// Set the level.
    #[must_use]
    pub const fn with_level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    fn check(&self) -> Result<(), Error> {
        if self.name.is_empty() || self.name.chars().count() > MAX_NAME {
            return Err(Error::OutOfRange("exercise name"));
        }
        if self.activity.is_some() && self.modality != Modality::Cardio {
            return Err(Error::OutOfRange(
                "cardio activity on a non-cardio exercise",
            ));
        }
        let mut seen = std::collections::HashSet::new();
        if self
            .targets
            .iter()
            .any(|target| !seen.insert(target.muscle))
        {
            return Err(Error::OutOfRange("duplicate target muscle"));
        }
        Ok(())
    }
}

const MAX_NAME: usize = 120;

fn write_targets(tx: &Transaction<'_>, id: Uuid, targets: &[MuscleTarget]) -> Result<(), Error> {
    tx.execute(
        "DELETE FROM custom_exercise_target WHERE exercise_id = ?1",
        [id.as_bytes().as_slice()],
    )?;
    for target in targets {
        tx.execute(
            "INSERT INTO custom_exercise_target (exercise_id, muscle, role, weight_bp)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                id.as_bytes().as_slice(),
                target.muscle.code(),
                target.role.code(),
                target.weight.map(Share::basis_points),
            ],
        )?;
    }
    Ok(())
}

fn touch(tx: &Transaction<'_>, id: Uuid, stamp: Stamp) -> Result<(), Error> {
    tx.execute(
        "INSERT INTO exercise_ref (id, src) VALUES (?1, 2) ON CONFLICT (id) DO NOTHING",
        [id.as_bytes().as_slice()],
    )?;
    sync::enqueue(tx, Entity::CustomExercise, id, Op::Upsert, stamp)
}

impl Store {
    /// Create a user exercise. `activity` (cardio only) decides how its
    /// estimated load splits across muscles; without one, `targets` do.
    pub fn create_custom_exercise(&mut self, draft: &ExerciseDraft) -> Result<ExerciseId, Error> {
        draft.check()?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO custom_exercise
                   (id, modality, cardio_activity, name, movement_mask, equipment_mask, level,
                    hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id.as_bytes().as_slice(),
                    draft.modality.code(),
                    draft.activity.map(CardioActivity::code),
                    draft.name,
                    draft.movement.bits().cast_signed(),
                    draft.equipment.bits().cast_signed(),
                    draft.level.map(Level::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            write_targets(tx, id, &draft.targets)?;
            touch(tx, id, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Replace a live user exercise. Weekly volume is recomputed for every
    /// week that used it on the next derived refresh.
    pub fn update_custom_exercise(
        &mut self,
        exercise: ExerciseId,
        draft: &ExerciseDraft,
    ) -> Result<(), Error> {
        draft.check()?;
        let id = exercise.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE custom_exercise SET name = ?2, modality = ?3, cardio_activity = ?4,
                   movement_mask = ?5, equipment_mask = ?6, level = ?7,
                   hlc = ?8, node = ?9, local_seq = ?10, archived_at = NULL
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    draft.name,
                    draft.modality.code(),
                    draft.activity.map(CardioActivity::code),
                    draft.movement.bits().cast_signed(),
                    draft.equipment.bits().cast_signed(),
                    draft.level.map(Level::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live custom exercise"));
            }
            write_targets(tx, id, &draft.targets)?;
            touch(tx, id, stamp)
        })
    }

    /// Remove a user exercise from the pickers. While live sets use it, it is
    /// archived (history keeps resolving its name and targets); otherwise it
    /// is tombstoned, which erases its data. Returns whether it was erased.
    pub fn delete_custom_exercise(&mut self, exercise: ExerciseId) -> Result<bool, Error> {
        let id = exercise.uuid();
        self.write(|tx, stamp| {
            let used: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM set_entry WHERE exercise_id = ?1
                                  AND deleted_at IS NULL)",
                [id.as_bytes().as_slice()],
                |row| row.get(0),
            )?;
            let sql = if used {
                "UPDATE custom_exercise SET archived_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL AND archived_at IS NULL"
            } else {
                "UPDATE custom_exercise SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL"
            };
            let changed = tx.execute(
                sql,
                params![
                    id.as_bytes().as_slice(),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live custom exercise"));
            }
            let op = if used { Op::Upsert } else { Op::Delete };
            sync::enqueue(tx, Entity::CustomExercise, id, op, stamp)?;
            Ok(!used)
        })
    }

    /// Live user exercises, archived ones included (`include_archived`) so
    /// history that used them still resolves. Rows with unknown codes are
    /// skipped.
    pub fn custom_exercises(&self, include_archived: bool) -> Result<Vec<CustomExercise>, Error> {
        let mut targets: HashMap<[u8; 16], Option<Vec<MuscleTarget>>> = HashMap::new();
        let mut statement = self.conn().prepare_cached(
            "SELECT exercise_id, muscle, role, weight_bp FROM custom_exercise_target
             ORDER BY exercise_id, muscle",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let id: [u8; 16] = row.get(0)?;
            let code = |at| -> Result<Option<u16>, Error> {
                Ok(u16::try_from(row.get::<_, i64>(at)?).ok())
            };
            // `Some(None)`: role default; `None`: a weight this build rejects.
            let weight = row.get::<_, Option<i64>>(3)?.map_or(Some(None), |raw| {
                u16::try_from(raw)
                    .ok()
                    .and_then(Share::from_basis_points)
                    .map(Some)
            });
            let target = match (
                code(1)?.and_then(Muscle::from_code),
                code(2)?.and_then(MuscleRole::from_code),
                weight,
            ) {
                (Some(muscle), Some(role), Some(weight)) => Some(MuscleTarget {
                    muscle,
                    role,
                    weight,
                }),
                _ => None,
            };
            let slot = targets.entry(id).or_insert_with(|| Some(Vec::new()));
            match (slot.as_mut(), target) {
                (Some(list), Some(target)) => list.push(target),
                _ => *slot = None,
            }
        }

        let mut statement = self.conn().prepare_cached(
            "SELECT id, modality, name, cardio_activity, movement_mask, equipment_mask, level
             FROM custom_exercise
             WHERE deleted_at IS NULL AND (?1 OR archived_at IS NULL)
             ORDER BY name COLLATE NOCASE, id",
        )?;
        let mut rows = statement.query([include_archived])?;
        let mut exercises = Vec::new();
        while let Some(row) = rows.next()? {
            let id: [u8; 16] = row.get(0)?;
            let modality = u16::try_from(row.get::<_, i64>(1)?)
                .ok()
                .and_then(Modality::from_code);
            let exercise_targets = targets.remove(&id).unwrap_or_else(|| Some(Vec::new()));
            if let (Some(modality), Some(targets)) = (modality, exercise_targets) {
                exercises.push(CustomExercise {
                    exercise: Exercise {
                        id: Id::from(Uuid::from_bytes(id)),
                        modality,
                        // A code from a newer build reads as none: the
                        // targets split the load.
                        activity: row
                            .get::<_, Option<i64>>(3)?
                            .and_then(|code| u16::try_from(code).ok())
                            .and_then(CardioActivity::from_code),
                        targets,
                        movement: MovementSet::from_bits(row.get::<_, i64>(4)?.cast_unsigned()),
                        equipment: EquipmentSet::from_bits(row.get::<_, i64>(5)?.cast_unsigned()),
                        // An unknown level reads as none.
                        level: row
                            .get::<_, Option<i64>>(6)?
                            .and_then(|code| u16::try_from(code).ok())
                            .and_then(Level::from_code),
                    },
                    name: row.get(2)?,
                });
            }
        }
        Ok(exercises)
    }
}
