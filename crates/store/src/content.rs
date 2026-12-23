//! TLV layouts of structured columns. Tags are append-only per layout.
//!
//! - Nutrients: tag = `Nutrient` code, value = amount (joules / mg).
//! - Lists: a record whose tag `n` (from 1) holds element `n`.
//! - Routine content: `1 days[]`; day `1 name, 2 blocks[], 3 id`; block
//!   `1 kind, 2 rest_ms, 3 items[]`; item `1 id, 2 exercise, 3 sets,
//!   4 reps_min, 5 reps_max, 6 rir, 7 rpe_half, 8 rest_ms, 9 load_g,
//!   10 progression, 11 step_g, 12 note`. A day without an id (content
//!   saved before days had one) reads with [`legacy_day_id`].

use std::time::Duration;

use myos_core::code::Code;
use myos_core::diet::{FoodRef, MealSlot, Nutrient, Nutrients};
use myos_core::id::Id;
use myos_core::nutrition::{
    DayKind, DayPlan, DayTargets, PlanContent, PlannedFood, PlannedMeal, SwapGroup, WeekSchedule,
};
use myos_core::routine::{
    BlockKind, EffortTarget, RoutineBlock, RoutineContent, RoutineDay, RoutineItem, Weekdays,
};
use myos_core::session::{Rir, Rpe};
use myos_core::units::Mass;
use uuid::Uuid;

use crate::Error;
use crate::tlv::{Tlv, TlvError};

/// Size limit of a nutrient record.
pub(crate) const NUTRIENTS_LIMIT: usize = 4 * 1024;
/// Size limit of a routine content record.
pub(crate) const ROUTINE_LIMIT: usize = 256 * 1024;

/// Encode per-100 g amounts.
pub(crate) fn encode_nutrients(nutrients: &Nutrients) -> Vec<u8> {
    let mut record = Tlv::default();
    for (nutrient, amount) in nutrients.iter() {
        record.put_uint(nutrient.code(), amount);
    }
    record.encode()
}

/// Decode per-100 g amounts. A nutrient this build does not know fails the
/// decode: the row reads as undecodable instead of losing that nutrient when
/// it is rewritten.
pub(crate) fn decode_nutrients(bytes: &[u8]) -> Result<Nutrients, TlvError> {
    let record = Tlv::decode(bytes, NUTRIENTS_LIMIT)?;
    let mut nutrients = Nutrients::default();
    for tag in record.tags() {
        let nutrient = Nutrient::from_code(tag).ok_or(TlvError::Malformed { tag })?;
        if let Some(amount) = record.uint(tag)? {
            nutrients = nutrients.with(nutrient, amount);
        }
    }
    Ok(nutrients)
}

fn put_list(record: &mut Tlv, tag: u16, items: impl IntoIterator<Item = Tlv>) -> Result<(), Error> {
    let mut list = Tlv::default();
    for (index, item) in items.into_iter().enumerate() {
        let position = u16::try_from(index + 1).map_err(|_| Error::OutOfRange("list length"))?;
        list.put_record(position, &item);
    }
    record.put_record(tag, &list);
    Ok(())
}

/// Fail on a tag outside `known`: a routine written by a newer build is shown
/// whole or not at all, never silently stripped when saved again.
fn known_tags(record: &Tlv, known: &[u16]) -> Result<(), TlvError> {
    record
        .tags()
        .find(|tag| !known.contains(tag))
        .map_or(Ok(()), |tag| Err(TlvError::Malformed { tag }))
}
fn list(record: &Tlv, tag: u16) -> Result<Vec<Tlv>, TlvError> {
    let Some(list) = record.record(tag, ROUTINE_LIMIT)? else {
        return Ok(Vec::new());
    };
    // Positions are 1..=n with no gaps.
    if list
        .tags()
        .zip(1_u16..)
        .any(|(position, expected)| position != expected)
    {
        return Err(TlvError::Malformed { tag });
    }
    list.tags()
        .map(|position| {
            list.record(position, ROUTINE_LIMIT)?
                .ok_or(TlvError::Malformed { tag: position })
        })
        .collect()
}

fn millis(duration: Duration) -> Result<u64, Error> {
    u64::try_from(duration.as_millis()).map_err(|_| Error::OutOfRange("duration"))
}

fn uuid_at(record: &Tlv, tag: u16) -> Result<Uuid, TlvError> {
    record
        .bytes(tag)
        .and_then(|bytes| Uuid::from_slice(bytes).ok())
        .ok_or(TlvError::Malformed { tag })
}

fn narrow<T: TryFrom<u64>>(record: &Tlv, tag: u16) -> Result<Option<T>, TlvError> {
    record
        .uint(tag)?
        .map(|value| T::try_from(value).map_err(|_| TlvError::Malformed { tag }))
        .transpose()
}

fn code_at<T: Code>(record: &Tlv, tag: u16) -> Result<Option<T>, TlvError> {
    narrow::<u16>(record, tag)?
        .map(|code| T::from_code(code).ok_or(TlvError::Malformed { tag }))
        .transpose()
}

fn encode_item(item: &RoutineItem) -> Tlv {
    let mut record = Tlv::default();
    record
        .put_bytes(1, item.id.uuid().as_bytes())
        .put_bytes(2, item.exercise.uuid().as_bytes())
        .put_uint(3, u64::from(item.sets))
        .put_opt_uint(4, item.reps.map(|(min, _)| u64::from(min)))
        .put_opt_uint(5, item.reps.map(|(_, max)| u64::from(max)))
        .put_opt_uint(
            6,
            match item.effort {
                Some(EffortTarget::Rir(rir)) => Some(u64::from(rir.get())),
                _ => None,
            },
        )
        .put_opt_uint(
            7,
            match item.effort {
                Some(EffortTarget::Rpe(rpe)) => Some(u64::from(rpe.half_points())),
                _ => None,
            },
        )
        .put_opt_uint(9, item.load.map(|load| u64::from(load.grams())))
        .put_uint(10, u64::from(item.progression.code()))
        .put_opt_uint(11, item.step.map(|step| u64::from(step.grams())));
    if let Some(note) = &item.note {
        record.put_text(12, note);
    }
    record
}

fn decode_item(record: &Tlv) -> Result<RoutineItem, TlvError> {
    known_tags(record, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])?;
    let reps = match (narrow::<u16>(record, 4)?, narrow::<u16>(record, 5)?) {
        (Some(min), Some(max)) if min <= max => Some((min, max)),
        (None, None) => None,
        _ => return Err(TlvError::Malformed { tag: 4 }),
    };
    let effort = match (narrow::<u8>(record, 6)?, narrow::<u8>(record, 7)?) {
        (None, None) => None,
        (Some(rir), None) => Some(EffortTarget::Rir(
            Rir::new(rir).ok_or(TlvError::Malformed { tag: 6 })?,
        )),
        (None, Some(half)) => Some(EffortTarget::Rpe(
            Rpe::from_half_points(half).ok_or(TlvError::Malformed { tag: 7 })?,
        )),
        (Some(_), Some(_)) => return Err(TlvError::Malformed { tag: 6 }),
    };
    Ok(RoutineItem {
        id: Id::from(uuid_at(record, 1)?),
        exercise: Id::from(uuid_at(record, 2)?),
        sets: narrow(record, 3)?.ok_or(TlvError::Malformed { tag: 3 })?,
        reps,
        effort,
        rest: record.uint(8)?.map(Duration::from_millis),
        load: narrow::<u32>(record, 9)?.map(Mass::from_grams),
        progression: code_at(record, 10)?.unwrap_or_default(),
        step: narrow::<u32>(record, 11)?.map(Mass::from_grams),
        note: record.text(12)?.map(str::to_owned),
    })
}

/// Id of the day at `index` of content saved before days had ids: the
/// same on every read and every device, unique inside one routine.
#[must_use]
pub(crate) fn legacy_day_id(index: usize) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("myos-routine-day-{index}").as_bytes(),
    )
}

/// Encode a routine version's content.
pub(crate) fn encode_routine(content: &RoutineContent) -> Result<Vec<u8>, Error> {
    let mut days = Vec::with_capacity(content.days.len());
    for day in &content.days {
        let mut blocks = Vec::with_capacity(day.blocks.len());
        for block in &day.blocks {
            let mut items = Vec::with_capacity(block.items.len());
            for item in &block.items {
                let mut record = encode_item(item);
                record.put_opt_uint(8, item.rest.map(millis).transpose()?);
                items.push(record);
            }
            let mut record = Tlv::default();
            record
                .put_uint(1, u64::from(block.kind.code()))
                .put_opt_uint(2, block.rest.map(millis).transpose()?);
            put_list(&mut record, 3, items)?;
            blocks.push(record);
        }
        let mut record = Tlv::default();
        record.put_text(1, &day.name);
        put_list(&mut record, 2, blocks)?;
        record.put_bytes(3, day.id.uuid().as_bytes());
        if !day.weekdays.is_empty() {
            record.put_uint(4, u64::from(day.weekdays.bits()));
        }
        days.push(record);
    }
    let mut record = Tlv::default();
    put_list(&mut record, 1, days)?;
    let bytes = record.encode();
    if bytes.len() > ROUTINE_LIMIT {
        return Err(Error::OutOfRange("routine size"));
    }
    Ok(bytes)
}

/// Decode a routine version's content. Unknown codes or shapes fail: a
/// routine is shown whole or not at all.
pub(crate) fn decode_routine(bytes: &[u8]) -> Result<RoutineContent, TlvError> {
    let record = Tlv::decode(bytes, ROUTINE_LIMIT)?;
    known_tags(&record, &[1])?;
    let mut content = RoutineContent::default();
    for (index, day) in list(&record, 1)?.into_iter().enumerate() {
        known_tags(&day, &[1, 2, 3, 4])?;
        let mut blocks = Vec::new();
        for block in list(&day, 2)? {
            known_tags(&block, &[1, 2, 3])?;
            let items = list(&block, 3)?
                .iter()
                .map(decode_item)
                .collect::<Result<_, _>>()?;
            blocks.push(RoutineBlock {
                kind: code_at::<BlockKind>(&block, 1)?.unwrap_or_default(),
                rest: block.uint(2)?.map(Duration::from_millis),
                items,
            });
        }
        let weekdays = match narrow::<u8>(&day, 4)? {
            None => Weekdays::default(),
            Some(bits) => Weekdays::from_bits(bits).ok_or(TlvError::Malformed { tag: 4 })?,
        };
        let id = match day.bytes(3) {
            Some(_) => uuid_at(&day, 3)?,
            None => legacy_day_id(index),
        };
        content.days.push(RoutineDay {
            id: Id::from(id),
            name: day.text(1)?.unwrap_or_default().to_owned(),
            weekdays,
            blocks,
        });
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use myos_core::routine::{Progression, RoutineItemId};

    use super::*;

    fn sample() -> RoutineContent {
        let item = |sets, effort| RoutineItem {
            id: RoutineItemId::generate(),
            exercise: Id::generate(),
            sets,
            reps: Some((8, 12)),
            effort,
            rest: Some(Duration::from_secs(120)),
            load: Mass::from_kg(60.0),
            progression: Progression::DoubleProgression,
            step: Mass::from_kg(2.5),
            note: Some("Pausa abajo".into()),
        };
        RoutineContent {
            days: vec![
                RoutineDay {
                    id: Id::generate(),
                    name: "Empuje".into(),
                    weekdays: [jiff::civil::Weekday::Monday, jiff::civil::Weekday::Thursday]
                        .into_iter()
                        .collect(),
                    blocks: vec![
                        RoutineBlock {
                            kind: BlockKind::Single,
                            rest: None,
                            items: vec![item(4, Rir::new(2).map(EffortTarget::Rir))],
                        },
                        RoutineBlock {
                            kind: BlockKind::Superset,
                            rest: Some(Duration::from_secs(90)),
                            items: vec![
                                item(3, Rpe::new(8.5).map(EffortTarget::Rpe)),
                                item(3, None),
                            ],
                        },
                    ],
                },
                RoutineDay {
                    id: Id::generate(),
                    name: "Piernas".into(),
                    weekdays: myos_core::routine::Weekdays::default(),
                    blocks: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn days_saved_without_an_id_read_with_a_stable_one() -> Result<(), Error> {
        let mut day = Tlv::default();
        day.put_text(1, "A");
        let mut root = Tlv::default();
        put_list(&mut root, 1, [day.clone(), day])?;
        let bytes = root.encode();
        let first = decode_routine(&bytes).map_err(Error::Payload)?;
        let again = decode_routine(&bytes).map_err(Error::Payload)?;
        assert_eq!(first, again);
        assert_ne!(first.days[0].id, first.days[1].id);
        assert_eq!(first.days[0].id.uuid(), legacy_day_id(0));
        Ok(())
    }

    #[test]
    fn weekdays_past_sunday_are_refused() -> Result<(), Error> {
        let mut day = Tlv::default();
        day.put_text(1, "A").put_uint(4, 0x80);
        let mut root = Tlv::default();
        put_list(&mut root, 1, [day])?;
        assert_eq!(
            decode_routine(&root.encode()),
            Err(TlvError::Malformed { tag: 4 })
        );
        Ok(())
    }

    #[test]
    fn server_load_stripping_matches_the_domain() -> Result<(), Error> {
        let content = sample();
        let stripped = myos_sync_wire::share::strip_loads(&encode_routine(&content)?)
            .map_err(Error::Payload)?;
        assert_eq!(
            decode_routine(&stripped).map_err(Error::Payload)?,
            content.without_loads()
        );
        let size = myos_sync_wire::share::content_size(&encode_routine(&content)?)
            .map_err(Error::Payload)?;
        assert_eq!((size.days, size.exercises), (2, 3));
        Ok(())
    }

    #[test]
    fn routine_content_round_trips() -> Result<(), Error> {
        let content = sample();
        let bytes = encode_routine(&content)?;
        assert_eq!(decode_routine(&bytes).map_err(Error::Payload)?, content);
        assert_eq!(
            decode_routine(&encode_routine(&RoutineContent::default())?).map_err(Error::Payload)?,
            RoutineContent::default()
        );
        Ok(())
    }

    #[test]
    fn nutrients_round_trip_and_reject_unknown_tags() -> Result<(), TlvError> {
        let nutrients = Nutrients::default()
            .with(Nutrient::Energy, 544_000)
            .with(Nutrient::Protein, 31_000);
        let mut record = Tlv::decode(&encode_nutrients(&nutrients), NUTRIENTS_LIMIT)?;
        assert_eq!(decode_nutrients(&record.encode())?, nutrients);
        record.put_uint(999, 5);
        assert_eq!(
            decode_nutrients(&record.encode()),
            Err(TlvError::Malformed { tag: 999 })
        );
        Ok(())
    }

    #[test]
    fn malformed_routines_are_rejected() {
        let mut item = Tlv::default();
        item.put_bytes(1, &[1, 2, 3]);
        let mut items = Tlv::default();
        items.put_record(1, &item);
        let mut block = Tlv::default();
        block.put_record(3, &items);
        let mut blocks = Tlv::default();
        blocks.put_record(1, &block);
        let mut day = Tlv::default();
        day.put_record(2, &blocks);
        let mut days = Tlv::default();
        days.put_record(1, &day);
        let mut root = Tlv::default();
        root.put_record(1, &days);
        assert!(decode_routine(&root.encode()).is_err());
    }

    #[test]
    fn routines_with_tags_from_a_newer_build_are_rejected() -> Result<(), Error> {
        let mut root = Tlv::decode(&encode_routine(&sample())?, ROUTINE_LIMIT)?;
        root.put_uint(9, 1);
        assert_eq!(
            decode_routine(&root.encode()),
            Err(TlvError::Malformed { tag: 9 })
        );
        Ok(())
    }
}

/// Size limit of a nutrition plan content record.
pub(crate) const PLAN_LIMIT: usize = 256 * 1024;

fn encode_food(record: &mut Tlv, kind_tag: u16, food: &FoodRef) {
    match food {
        FoodRef::Catalog(id) => record
            .put_uint(kind_tag, 1)
            .put_bytes(kind_tag + 1, id.uuid().as_bytes()),
        FoodRef::OpenFoodFacts(barcode) => {
            record.put_uint(kind_tag, 2).put_text(kind_tag + 2, barcode)
        }
        FoodRef::Custom(id) => record
            .put_uint(kind_tag, 3)
            .put_bytes(kind_tag + 1, id.uuid().as_bytes()),
        FoodRef::Recipe(id) => record
            .put_uint(kind_tag, 4)
            .put_bytes(kind_tag + 1, id.uuid().as_bytes()),
    };
}

fn decode_food(record: &Tlv, kind_tag: u16) -> Result<FoodRef, TlvError> {
    let id = || uuid_at(record, kind_tag + 1);
    match record.uint(kind_tag)? {
        Some(1) => Ok(FoodRef::Catalog(Id::from(id()?))),
        Some(2) => Ok(FoodRef::OpenFoodFacts(
            record
                .text(kind_tag + 2)?
                .ok_or(TlvError::Malformed { tag: kind_tag + 2 })?
                .to_owned(),
        )),
        Some(3) => Ok(FoodRef::Custom(Id::from(id()?))),
        Some(4) => Ok(FoodRef::Recipe(Id::from(id()?))),
        _ => Err(TlvError::Malformed { tag: kind_tag }),
    }
}

/// Encode nutrition plan content.
///
/// Layout: `1 days[], 2 swaps[]`; day `1 kind, 2 energy_kcal, 3 protein_g,
/// 4 carbohydrate_g, 5 fat_g, 6 meals[]`; meal `1 id, 2 slot, 3 name,
/// 4 foods[], 5 time (minutes after midnight)`; food `1 source (1 catalog, 2 barcode, 3 custom, 4 recipe),
/// 2 id, 3 barcode, 4 grams_mg, 5 name`; swap group `1 name, 2 foods[]`
/// (food layout without amount and name).
pub(crate) fn encode_plan(content: &PlanContent) -> Result<Vec<u8>, Error> {
    let mut days = Vec::new();
    for day in &content.days {
        let mut record = Tlv::default();
        record
            .put_uint(1, u64::from(day.kind.code()))
            .put_opt_uint(2, day.targets.energy_kcal.map(u64::from))
            .put_opt_uint(3, day.targets.protein_g.map(u64::from))
            .put_opt_uint(4, day.targets.carbohydrate_g.map(u64::from))
            .put_opt_uint(5, day.targets.fat_g.map(u64::from));
        let mut meals = Vec::new();
        for meal in &day.meals {
            let mut item = Tlv::default();
            item.put_bytes(1, meal.id.uuid().as_bytes())
                .put_opt_uint(2, meal.slot.map(|slot| u64::from(slot.code())))
                .put_text(3, &meal.name);
            let foods = meal.foods.iter().map(|food| {
                let mut record = Tlv::default();
                encode_food(&mut record, 1, &food.food);
                record
                    .put_uint(4, u64::from(food.grams_mg))
                    .put_text(5, &food.name);
                record
            });
            put_list(&mut item, 4, foods)?;
            item.put_opt_uint(5, meal.time.map(u64::from));
            meals.push(item);
        }
        put_list(&mut record, 6, meals)?;
        days.push(record);
    }
    let mut swaps = Vec::new();
    for group in &content.swaps {
        let mut record = Tlv::default();
        record.put_text(1, &group.name);
        let foods = group.foods.iter().map(|food| {
            let mut record = Tlv::default();
            encode_food(&mut record, 1, food);
            record
        });
        put_list(&mut record, 2, foods)?;
        swaps.push(record);
    }
    let mut record = Tlv::default();
    put_list(&mut record, 1, days)?;
    put_list(&mut record, 2, swaps)?;
    if let Some(schedule) = content.schedule {
        // One byte per weekday, Monday first: the day type's code, 0 free.
        let codes: Vec<u8> = schedule
            .0
            .iter()
            .map(|kind| kind.map_or(0, |kind| u8::try_from(kind.code()).unwrap_or(0)))
            .collect();
        record.put_bytes(3, &codes);
    }
    Ok(record.encode())
}

/// Decode nutrition plan content; unknown tags or codes fail the decode
/// (shown whole or not at all, like routines).
pub(crate) fn decode_plan(bytes: &[u8]) -> Result<PlanContent, TlvError> {
    let record = Tlv::decode(bytes, PLAN_LIMIT)?;
    known_tags(&record, &[1, 2, 3])?;
    let mut content = PlanContent::default();
    if let Some(codes) = record.bytes(3) {
        let mut schedule = WeekSchedule::default();
        if codes.len() != schedule.0.len() {
            return Err(TlvError::Malformed { tag: 3 });
        }
        for (slot, code) in schedule.0.iter_mut().zip(codes) {
            *slot = match code {
                0 => None,
                code => Some(
                    DayKind::from_code(u16::from(*code)).ok_or(TlvError::Malformed { tag: 3 })?,
                ),
            };
        }
        content.schedule = Some(schedule);
    }
    for day in list(&record, 1)? {
        known_tags(&day, &[1, 2, 3, 4, 5, 6])?;
        let kind = code_at::<DayKind>(&day, 1)?.ok_or(TlvError::Malformed { tag: 1 })?;
        let mut meals = Vec::new();
        for meal in list(&day, 6)? {
            known_tags(&meal, &[1, 2, 3, 4, 5])?;
            let mut foods = Vec::new();
            for food in list(&meal, 4)? {
                known_tags(&food, &[1, 2, 3, 4, 5])?;
                foods.push(PlannedFood {
                    food: decode_food(&food, 1)?,
                    grams_mg: narrow::<u32>(&food, 4)?.ok_or(TlvError::Malformed { tag: 4 })?,
                    name: food
                        .text(5)?
                        .ok_or(TlvError::Malformed { tag: 5 })?
                        .to_owned(),
                });
            }
            meals.push(PlannedMeal {
                id: Id::from(uuid_at(&meal, 1)?),
                slot: code_at::<MealSlot>(&meal, 2)?,
                name: meal
                    .text(3)?
                    .ok_or(TlvError::Malformed { tag: 3 })?
                    .to_owned(),
                time: narrow(&meal, 5)?,
                foods,
            });
        }
        content.days.push(DayPlan {
            kind,
            targets: DayTargets {
                energy_kcal: narrow(&day, 2)?,
                protein_g: narrow(&day, 3)?,
                carbohydrate_g: narrow(&day, 4)?,
                fat_g: narrow(&day, 5)?,
            },
            meals,
        });
    }
    for group in list(&record, 2)? {
        known_tags(&group, &[1, 2])?;
        let foods = list(&group, 2)?
            .iter()
            .map(|food| {
                known_tags(food, &[1, 2, 3])?;
                decode_food(food, 1)
            })
            .collect::<Result<_, _>>()?;
        content.swaps.push(SwapGroup {
            name: group
                .text(1)?
                .ok_or(TlvError::Malformed { tag: 1 })?
                .to_owned(),
            foods,
        });
    }
    Ok(content)
}

#[cfg(test)]
mod plan_tests {
    use myos_core::nutrition::DayTargets;

    use super::*;

    #[test]
    fn plan_content_round_trips_and_refuses_unknown_tags() -> Result<(), Error> {
        let content = PlanContent {
            days: vec![DayPlan {
                kind: DayKind::Training,
                targets: DayTargets {
                    energy_kcal: Some(2_400),
                    protein_g: Some(150),
                    carbohydrate_g: None,
                    fat_g: Some(70),
                },
                meals: vec![PlannedMeal {
                    id: Id::generate(),
                    slot: Some(MealSlot::Breakfast),
                    name: "Desayuno".to_owned(),
                    time: Some(8 * 60 + 10),
                    foods: vec![PlannedFood {
                        food: FoodRef::OpenFoodFacts("7790001".to_owned()),
                        grams_mg: 40_000,
                        name: "Avena".to_owned(),
                    }],
                }],
            }],
            schedule: Some(WeekSchedule([
                Some(DayKind::Training),
                None,
                Some(DayKind::Training),
                None,
                Some(DayKind::Training),
                None,
                None,
            ])),
            swaps: vec![SwapGroup {
                name: "Cereales".to_owned(),
                foods: vec![
                    FoodRef::Catalog(Id::generate()),
                    FoodRef::Custom(Id::generate()),
                ],
            }],
        };
        let bytes = encode_plan(&content)?;
        assert_eq!(decode_plan(&bytes)?, content);
        let mut record = Tlv::decode(&bytes, PLAN_LIMIT)?;
        record.put_uint(9, 1);
        assert!(decode_plan(&record.encode()).is_err());
        let plain = encode_plan(&PlanContent {
            schedule: None,
            ..content
        })?;
        let mut short = Tlv::decode(&plain, PLAN_LIMIT)?;
        short.put_bytes(3, &[1, 0, 1]);
        assert!(decode_plan(&short.encode()).is_err(), "seven weekdays");
        Ok(())
    }
}
