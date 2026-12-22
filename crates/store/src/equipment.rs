//! Equipment profiles: what the user has at each place they train.

use myos_core::code::Code;
use myos_core::equipment::{
    Equipment, EquipmentItem, EquipmentProfile, EquipmentProfileId, EquipmentSet,
};
use myos_core::id::Id;
use myos_core::units::Mass;
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::sync::{self, Entity, Op};
use crate::{Error, Stamp, Store};

const MAX_NAME: usize = 80;
/// Heaviest load a profile item may declare (the `max_load_g` range).
const MAX_LOAD_GRAMS: u32 = 4_000_000;

fn check(profile: &EquipmentProfile) -> Result<(), Error> {
    if profile.name.is_empty() || profile.name.chars().count() > MAX_NAME {
        return Err(Error::OutOfRange("equipment profile name"));
    }
    let mut seen = EquipmentSet::EMPTY;
    for item in &profile.items {
        if seen.contains(item.equipment) {
            return Err(Error::OutOfRange("duplicate equipment"));
        }
        seen.insert(item.equipment);
        if item
            .max_load
            .is_some_and(|load| load.grams() > MAX_LOAD_GRAMS)
        {
            return Err(Error::OutOfRange("equipment max load"));
        }
    }
    Ok(())
}

fn write_items(tx: &Transaction<'_>, id: Uuid, items: &[EquipmentItem]) -> Result<(), Error> {
    tx.execute(
        "DELETE FROM equipment_profile_item WHERE profile_id = ?1",
        [id.as_bytes().as_slice()],
    )?;
    for item in items {
        tx.execute(
            "INSERT INTO equipment_profile_item (profile_id, equipment, max_load_g)
             VALUES (?1, ?2, ?3)",
            params![
                id.as_bytes().as_slice(),
                item.equipment.code(),
                item.max_load.map(Mass::grams),
            ],
        )?;
    }
    Ok(())
}

/// Clear the default flag of every other live profile (one default at a
/// time on this device; concurrent defaults from two devices read as the
/// newest by clock).
fn clear_other_defaults(tx: &Transaction<'_>, keep: Uuid, stamp: Stamp) -> Result<(), Error> {
    let others: Vec<[u8; 16]> = {
        let mut statement = tx.prepare_cached(
            "SELECT id FROM equipment_profile
             WHERE is_default = 1 AND deleted_at IS NULL AND id <> ?1",
        )?;
        let rows = statement.query_map([keep.as_bytes().as_slice()], |row| row.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for other in others {
        tx.execute(
            "UPDATE equipment_profile SET is_default = 0, hlc = ?2, node = ?3, local_seq = ?4
             WHERE id = ?1",
            params![
                other.as_slice(),
                sync::sql_hlc(stamp.hlc)?,
                stamp.node,
                stamp.local_seq,
            ],
        )?;
        sync::enqueue(
            tx,
            Entity::EquipmentProfile,
            Uuid::from_bytes(other),
            Op::Upsert,
            stamp,
        )?;
    }
    Ok(())
}

impl Store {
    /// Save a new equipment profile. Making it the default clears the flag
    /// on the others.
    pub fn create_equipment_profile(
        &mut self,
        profile: &EquipmentProfile,
    ) -> Result<EquipmentProfileId, Error> {
        check(profile)?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO equipment_profile (id, name, is_default, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id.as_bytes().as_slice(),
                    profile.name,
                    profile.is_default,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            write_items(tx, id, &profile.items)?;
            if profile.is_default {
                clear_other_defaults(tx, id, stamp)?;
            }
            sync::enqueue(tx, Entity::EquipmentProfile, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Replace a live equipment profile.
    pub fn update_equipment_profile(
        &mut self,
        id: EquipmentProfileId,
        profile: &EquipmentProfile,
    ) -> Result<(), Error> {
        check(profile)?;
        let id = id.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE equipment_profile SET name = ?2, is_default = ?3,
                   hlc = ?4, node = ?5, local_seq = ?6
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    profile.name,
                    profile.is_default,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live equipment profile"));
            }
            write_items(tx, id, &profile.items)?;
            if profile.is_default {
                clear_other_defaults(tx, id, stamp)?;
            }
            sync::enqueue(tx, Entity::EquipmentProfile, id, Op::Upsert, stamp)
        })
    }

    /// Tombstone an equipment profile.
    pub fn delete_equipment_profile(&mut self, id: EquipmentProfileId) -> Result<(), Error> {
        let id = id.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE equipment_profile SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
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
                return Err(Error::NotFound("live equipment profile"));
            }
            sync::enqueue(tx, Entity::EquipmentProfile, id, Op::Delete, stamp)
        })
    }

    /// Live equipment profiles, the default first (the newest by clock when
    /// two devices each set one), then by name. Items with equipment codes
    /// this build does not know are left out of the profile.
    pub fn equipment_profiles(&self) -> Result<Vec<(EquipmentProfileId, EquipmentProfile)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, name, is_default FROM equipment_profile WHERE deleted_at IS NULL
             ORDER BY is_default DESC, hlc DESC, node DESC, name COLLATE NOCASE, id",
        )?;
        let heads: Vec<([u8; 16], String, bool)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut items = self.conn().prepare_cached(
            "SELECT equipment, max_load_g FROM equipment_profile_item WHERE profile_id = ?1
             ORDER BY equipment",
        )?;
        let mut profiles = Vec::with_capacity(heads.len());
        let mut default_seen = false;
        for (id, name, is_default) in heads {
            let rows = items.query_map([id.as_slice()], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<u32>>(1)?))
            })?;
            let mut list = Vec::new();
            for row in rows {
                let (code, max_load) = row?;
                if let Some(equipment) = u16::try_from(code).ok().and_then(Equipment::from_code) {
                    list.push(EquipmentItem {
                        equipment,
                        max_load: max_load.map(Mass::from_grams),
                    });
                }
            }
            // Only the first default counts.
            let is_default = is_default && !default_seen;
            default_seen |= is_default;
            profiles.push((
                Id::from(Uuid::from_bytes(id)),
                EquipmentProfile {
                    name,
                    is_default,
                    items: list,
                },
            ));
        }
        Ok(profiles)
    }

    /// Equipment of the default profile; `None` when the user has not said
    /// what they have (suggestions then do not filter by equipment).
    pub fn default_equipment(&self) -> Result<Option<EquipmentSet>, Error> {
        Ok(self
            .equipment_profiles()?
            .into_iter()
            .find(|(_, profile)| profile.is_default)
            .map(|(_, profile)| profile.available()))
    }
}
