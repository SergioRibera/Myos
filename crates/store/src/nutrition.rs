//! Recipes, nutrition plans (head plus immutable versions) and the daily
//! adherence to the plan in force.

use jiff::civil::Date;
use myos_core::code::Code;
use myos_core::diet::{Recipe, RecipeContent};
use myos_core::id::Id;
use myos_core::nutrition::{
    DayAdherence, NutritionPlanId, NutritionPlanVersionId, PlanContent, PlanHeader, PlannedMealId,
};
use myos_core::profile::DietMode;
use myos_core::volume::DaySpan;
use rusqlite::{OptionalExtension, Transaction, params};
use uuid::Uuid;

use crate::content::{decode_nutrients, decode_plan, encode_nutrients, encode_plan};
use crate::convert::{day_from_number, day_number};
use crate::sync::{self, Entity, Op};
use crate::{CachedRow as _, Error, Stamp, Store};

/// A plan with its current content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPlan {
    /// Head id.
    pub id: NutritionPlanId,
    /// Professional who owns it; `None` for the user's own plan.
    pub owner: Option<Uuid>,
    /// The professional's name when the plan was accepted, if known.
    pub owner_name: Option<String>,
    /// Header.
    pub header: PlanHeader,
    /// Current version.
    pub version: NutritionPlanVersionId,
    /// Version number (1 = first save).
    pub number: u32,
    /// Content of the current version.
    pub content: PlanContent,
}

/// Identifier of a stored recipe.
pub type RecipeId = Id<Recipe>;

const MAX_NAME: usize = 120;

fn check_header(header: &PlanHeader) -> Result<(), Error> {
    if header.name.is_empty() || header.name.chars().count() > MAX_NAME {
        return Err(Error::OutOfRange("plan name"));
    }
    if let (Some(start), Some(end)) = (header.starts_on, header.ends_on)
        && end < start
    {
        return Err(Error::OutOfRange("plan dates"));
    }
    Ok(())
}

fn insert_version(
    tx: &Transaction<'_>,
    plan: Uuid,
    number: u32,
    content: &[u8],
    stamp: Stamp,
) -> Result<Uuid, Error> {
    let id = Uuid::now_v7();
    tx.execute(
        "INSERT INTO nutrition_plan_version (id, plan_id, n, created_at, content, hlc, node,
                                             local_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id.as_bytes().as_slice(),
            plan.as_bytes().as_slice(),
            number,
            stamp.now_millis,
            content,
            sync::sql_hlc(stamp.hlc)?,
            stamp.node,
            stamp.local_seq,
        ],
    )?;
    sync::enqueue(tx, Entity::NutritionPlanVersion, id, Op::Upsert, stamp)?;
    Ok(id)
}

impl Store {
    /// Create a nutrition plan. `owner` is the professional who wrote it
    /// with their name when known (`None`: the user's own).
    pub fn create_nutrition_plan(
        &mut self,
        header: &PlanHeader,
        owner: Option<(Uuid, Option<&str>)>,
        content: &PlanContent,
    ) -> Result<NutritionPlanId, Error> {
        check_header(header)?;
        let owner_name = owner
            .and_then(|(_, name)| name)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| name.chars().take(MAX_NAME).collect::<String>());
        let owner = owner.map(|(owner, _)| owner);
        content.validate()?;
        let bytes = encode_plan(content)?;
        let starts = header.starts_on.map(day_number).transpose()?;
        let ends = header.ends_on.map(day_number).transpose()?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            let version = insert_version(tx, id, 1, &bytes, stamp)?;
            tx.execute(
                "INSERT INTO nutrition_plan
                   (id, owner_user_id, name, current_version_id, starts_on, ends_on,
                    default_mode, hlc, node, local_seq, owner_name)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id.as_bytes().as_slice(),
                    owner.map(|owner| *owner.as_bytes()),
                    header.name,
                    version.as_bytes().as_slice(),
                    starts,
                    ends,
                    header.default_mode.map(DietMode::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                    owner_name,
                ],
            )?;
            // After its version: receivers never see a head without content.
            sync::enqueue(tx, Entity::NutritionPlan, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Save new content as the plan's next version.
    pub fn save_nutrition_plan_version(
        &mut self,
        plan: NutritionPlanId,
        content: &PlanContent,
    ) -> Result<NutritionPlanVersionId, Error> {
        content.validate()?;
        let bytes = encode_plan(content)?;
        let plan = plan.uuid();
        let version = self.write(|tx, stamp| {
            let latest: Option<u32> = tx
                .query_row(
                    "SELECT (SELECT max(v.n) FROM nutrition_plan_version v WHERE v.plan_id = p.id)
                     FROM nutrition_plan p WHERE p.id = ?1 AND p.deleted_at IS NULL",
                    [plan.as_bytes().as_slice()],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound("live nutrition plan"))?;
            let number = latest
                .unwrap_or(0)
                .checked_add(1)
                .ok_or(Error::OutOfRange("plan versions"))?;
            let version = insert_version(tx, plan, number, &bytes, stamp)?;
            tx.execute(
                "UPDATE nutrition_plan SET current_version_id = ?2, hlc = ?3, node = ?4,
                   local_seq = ?5 WHERE id = ?1",
                params![
                    plan.as_bytes().as_slice(),
                    version.as_bytes().as_slice(),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            sync::enqueue(tx, Entity::NutritionPlan, plan, Op::Upsert, stamp)?;
            Ok(version)
        })?;
        Ok(Id::from(version))
    }

    /// Change the plan's name, dates and logging mode.
    pub fn update_nutrition_plan(
        &mut self,
        plan: NutritionPlanId,
        header: &PlanHeader,
    ) -> Result<(), Error> {
        check_header(header)?;
        let starts = header.starts_on.map(day_number).transpose()?;
        let ends = header.ends_on.map(day_number).transpose()?;
        let plan = plan.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE nutrition_plan SET name = ?2, starts_on = ?3, ends_on = ?4,
                   default_mode = ?5, hlc = ?6, node = ?7, local_seq = ?8
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    plan.as_bytes().as_slice(),
                    header.name,
                    starts,
                    ends,
                    header.default_mode.map(DietMode::code),
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live nutrition plan"));
            }
            sync::enqueue(tx, Entity::NutritionPlan, plan, Op::Upsert, stamp)
        })
    }

    /// Tombstone a plan (its versions stay: meals point at its meal ids).
    pub fn delete_nutrition_plan(&mut self, plan: NutritionPlanId) -> Result<(), Error> {
        let plan = plan.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE nutrition_plan SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    plan.as_bytes().as_slice(),
                    stamp.now_millis,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live nutrition plan"));
            }
            sync::enqueue(tx, Entity::NutritionPlan, plan, Op::Delete, stamp)
        })
    }

    /// Live plans with their current content, newest start first. A plan
    /// whose current version has not synced yet reads its newest present
    /// version; one with content this build cannot read is left out.
    pub fn nutrition_plans(&self) -> Result<Vec<StoredPlan>, Error> {
        type Head = (
            [u8; 16],
            Option<[u8; 16]>,
            String,
            [u8; 16],
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
        );
        let heads: Vec<Head> = self
            .conn()
            .prepare_cached(
                "SELECT id, owner_user_id, name, current_version_id, starts_on, ends_on,
                        default_mode, owner_name
                 FROM nutrition_plan WHERE deleted_at IS NULL
                 ORDER BY starts_on DESC, id",
            )?
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for (id, owner, name, current, starts, ends, mode, owner_name) in heads {
            let version: Option<([u8; 16], u32, Vec<u8>)> = self
                .conn()
                .cached_row(
                    "SELECT id, n, content FROM nutrition_plan_version
                     WHERE plan_id = ?1 AND deleted_at IS NULL
                     ORDER BY id = ?2 DESC, n DESC, hlc DESC, node DESC LIMIT 1",
                    params![id.as_slice(), current.as_slice()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((version, number, bytes)) = version else {
                continue;
            };
            let Ok(content) = decode_plan(&bytes) else {
                continue;
            };
            out.push(StoredPlan {
                id: Id::from(Uuid::from_bytes(id)),
                owner: owner.map(Uuid::from_bytes),
                owner_name,
                header: PlanHeader {
                    name,
                    starts_on: starts.map(day_from_number).transpose()?,
                    ends_on: ends.map(day_from_number).transpose()?,
                    default_mode: mode
                        .and_then(|raw| u16::try_from(raw).ok())
                        .and_then(DietMode::from_code),
                },
                version: Id::from(Uuid::from_bytes(version)),
                number,
                content,
            });
        }
        Ok(out)
    }

    /// The plan in force on `day`: the live plan whose dates contain it,
    /// latest start first.
    pub fn nutrition_plan_on(&self, day: Date) -> Result<Option<StoredPlan>, Error> {
        Ok(self.nutrition_plans()?.into_iter().find(|plan| {
            plan.header.starts_on.is_none_or(|start| start <= day)
                && plan.header.ends_on.is_none_or(|end| day <= end)
        }))
    }

    /// The day's meals against the plan in force: the day type its week
    /// schedule gives the weekday, else the training-day plan when a
    /// session was logged that day, the rest-day plan otherwise. `None`
    /// without a plan, on a free day or without a matching day plan.
    pub fn diet_adherence(&self, day: Date) -> Result<Option<DayAdherence>, Error> {
        let Some(plan) = self.nutrition_plan_on(day)? else {
            return Ok(None);
        };
        let span = DaySpan::new(day, day).ok_or(Error::OutOfRange("day"))?;
        let trained = !self.sessions_in(span)?.sessions.is_empty();
        let Some(day_plan) = plan.content.day_on(day, trained).plan() else {
            return Ok(None);
        };
        let meals = self.meals_in(span)?.meals;
        let linked: Vec<(Option<PlannedMealId>, &myos_core::diet::Meal)> = meals
            .iter()
            .map(|(_, meal)| (meal.plan_meal, meal))
            .collect();
        Ok(Some(DayAdherence::compare(
            &plan.content,
            day_plan,
            &linked,
        )))
    }

    /// Create a recipe; its items keep their snapshots like meal items.
    pub fn create_recipe(&mut self, recipe: &RecipeContent) -> Result<RecipeId, Error> {
        crate::diet::check_recipe(recipe)?;
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO recipe (id, name, yield_mg, hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id.as_bytes().as_slice(),
                    recipe.name,
                    recipe.yield_mg,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            insert_recipe_items(tx, id, recipe)?;
            sync::enqueue(tx, Entity::Recipe, id, Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Replace a live recipe's name, yield and items.
    pub fn update_recipe(
        &mut self,
        recipe_id: RecipeId,
        recipe: &RecipeContent,
    ) -> Result<(), Error> {
        crate::diet::check_recipe(recipe)?;
        let id = recipe_id.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE recipe SET name = ?2, yield_mg = ?3, hlc = ?4, node = ?5, local_seq = ?6
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    recipe.name,
                    recipe.yield_mg,
                    sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live recipe"));
            }
            tx.execute(
                "DELETE FROM recipe_item WHERE recipe_id = ?1",
                [id.as_bytes().as_slice()],
            )?;
            insert_recipe_items(tx, id, recipe)?;
            sync::enqueue(tx, Entity::Recipe, id, Op::Upsert, stamp)
        })
    }

    /// A live recipe.
    pub fn recipe(&self, recipe: RecipeId) -> Result<RecipeContent, Error> {
        let id = recipe.uuid();
        let (name, yield_mg): (String, u32) = self
            .conn()
            .cached_row(
                "SELECT name, yield_mg FROM recipe WHERE id = ?1 AND deleted_at IS NULL",
                [id.as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("live recipe"))?;
        let mut statement = self.conn().prepare_cached(
            "SELECT food_src, food_id, barcode, grams_mg, name, nutrients FROM recipe_item
             WHERE recipe_id = ?1 ORDER BY position",
        )?;
        let mut rows = statement.query([id.as_bytes().as_slice()])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            let food = crate::diet::food_from(row.get(0)?, row.get(1)?, row.get(2)?)
                .ok_or(Error::OutOfRange("recipe item food"))?;
            items.push(myos_core::diet::MealItem {
                food,
                grams_mg: row.get(3)?,
                name: row.get(4)?,
                brand: None,
                portion: None,
                density: decode_nutrients(&row.get::<_, Vec<u8>>(5)?)?,
            });
        }
        Ok(RecipeContent {
            name,
            yield_mg,
            items,
        })
    }

    /// Live recipes, by name.
    pub fn recipes(&self) -> Result<Vec<(RecipeId, RecipeContent)>, Error> {
        let ids: Vec<[u8; 16]> = self
            .conn()
            .prepare_cached("SELECT id FROM recipe WHERE deleted_at IS NULL ORDER BY name, id")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        ids.into_iter()
            .map(|id| {
                let id = Id::from(Uuid::from_bytes(id));
                Ok((id, self.recipe(id)?))
            })
            .collect()
    }

    /// Tombstone a recipe (meals keep their snapshots).
    pub fn delete_recipe(&mut self, recipe: RecipeId) -> Result<(), Error> {
        let id = recipe.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE recipe SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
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
                return Err(Error::NotFound("live recipe"));
            }
            sync::enqueue(tx, Entity::Recipe, id, Op::Delete, stamp)
        })
    }
}

fn insert_recipe_items(
    tx: &Transaction<'_>,
    id: Uuid,
    recipe: &RecipeContent,
) -> Result<(), Error> {
    for (position, item) in recipe.items.iter().enumerate() {
        let (src, food_id, barcode) = crate::diet::food_columns(&item.food);
        tx.execute(
            "INSERT INTO recipe_item
               (recipe_id, position, food_src, food_id, barcode, grams_mg, name, nutrients)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.as_bytes().as_slice(),
                i64::try_from(position).map_err(|_| Error::OutOfRange("recipe items"))?,
                src,
                food_id,
                barcode,
                item.grams_mg,
                item.name,
                encode_nutrients(&item.density),
            ],
        )?;
    }
    Ok(())
}
