//! Diet: the day's meals and the nutrition plan in force.
//!
//! Quick or detailed logging, how the day keeps to the plan, foods to log
//! (catalog, Open Food Facts by barcode, the user's own foods and saved
//! meals), custom foods and recipes.

mod foods;
mod view;

use std::sync::Arc;

use jiff::civil::Date;
use myos_core::diet::{CustomFood, Meal, MealContent, MealId, MealItem, MealSlot, RecipeContent};
use myos_core::nutrition::{NutritionPlanId, NutritionPlanVersionId, PlanContent, PlanHeader};
use myos_core::volume::DaySpan;
use myos_store::catalog::{CatalogFood, FoodFactsInfo};
use myos_store::{FoodId, RecipeId, StoredPlan};

pub use foods::{
    BarcodeLookup, FoodChoice, FoodSource, FrequentMeal, FrequentSource, RecentFood, valid_barcode,
};
pub use view::{
    DayTotals, DietDayView, GoalGuidance, LoggedMeal, MealRow, MealTitle, PlanOwner, PlanSummary,
    PlanView, PlannedFoodLine, PlannedRow, QuickGuess, WeekDayPlan,
};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// Days of meals read for recent foods and frequent meals.
pub const HISTORY_DAYS: i64 = 60;
/// Days of meals read for the quick-log estimate.
pub const QUICK_DAYS: i64 = 28;

/// One day of eating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DietDay {
    /// The day.
    pub day: Date,
    /// Meals, by time.
    pub meals: Vec<(MealId, Meal)>,
    /// The plan in force, if any.
    pub plan: Option<StoredPlan>,
    /// How the day keeps to the plan (`None` without a plan).
    pub adherence: Option<myos_core::nutrition::DayAdherence>,
    /// Meals a newer app wrote, not shown.
    pub hidden: u32,
}

/// Diet use cases.
#[derive(Debug)]
pub struct Diet<B> {
    core: Arc<Core<B>>,
}

fn days_back(day: Date, days: i64) -> Result<DaySpan, myos_store::Error> {
    let first = day.checked_sub(jiff::Span::new().days(days)).unwrap_or(day);
    DaySpan::new(first, day).ok_or(myos_store::Error::OutOfRange("span"))
}

impl<B: Backend> Diet<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// The meals of `day` with the plan and adherence.
    #[must_use]
    pub fn day(&self, day: Date) -> Screen<DietDay> {
        let result = self.core.db.read("read diet day", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            let read = store.meals_in(span)?;
            let mut meals = read.meals;
            meals.sort_by_key(|(_, meal)| meal.eaten_at);
            Ok(DietDay {
                day,
                meals,
                plan: store.nutrition_plan_on(day)?,
                adherence: store.diet_adherence(day)?,
                hidden: read.undecodable,
            })
        });
        Screen::from_result_or_empty(result, |view: &DietDay| {
            (view.meals.is_empty() && view.plan.is_none()).then_some(Empty::NothingYet)
        })
    }

    /// N1: the day as the screen shows it: logged meals and the plan's
    /// meals still to eat, in time order, totals against the day's targets
    /// (quick logs counted with their estimate, marked so). Empty
    /// ([`Empty::NothingYet`]) with neither meals nor a plan.
    #[must_use]
    pub fn day_view(&self, day: Date) -> Screen<DietDayView> {
        let language = self.core.language();
        let offset_min = self.core.clock().offset_min();
        let result = self.core.db.read("read diet day", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            let read = store.meals_in(span)?;
            let history = store.meals_in(days_back(day, QUICK_DAYS)?)?.meals;
            let plan = store.nutrition_plan_on(day)?;
            let adherence = store.diet_adherence(day)?;
            let trained = !store.sessions_in(span)?.sessions.is_empty();
            Ok(view::day(
                store,
                &language,
                view::DayInput {
                    day,
                    meals: read.meals,
                    hidden: read.undecodable,
                    history: &history,
                    plan,
                    adherence,
                    trained,
                    offset_min,
                },
            ))
        });
        Screen::from_result_or_empty(result, |view: &DietDayView| {
            (view.rows.is_empty() && view.plan.is_none()).then_some(Empty::NothingYet)
        })
    }

    /// A logged meal, to edit it.
    pub fn meal(&self, id: MealId, day: Date) -> Result<Option<Meal>, AppError> {
        self.core.db.read("read meal", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            Ok(store
                .meals_in(span)?
                .meals
                .into_iter()
                .find_map(|(meal_id, meal)| (meal_id == id).then_some(meal)))
        })
    }

    /// Log a meal.
    pub fn log_meal(&self, meal: &Meal) -> Result<MealId, AppError> {
        let offset = self.core.clock().offset_min();
        self.core
            .db
            .write("log meal", |store| store.log_meal(meal, offset))
    }

    /// Replace a logged meal.
    pub fn edit_meal(&self, id: MealId, meal: &Meal) -> Result<(), AppError> {
        let offset = self.core.clock().offset_min();
        self.core
            .db
            .write("edit meal", |store| store.replace_meal(id, meal, offset))
    }

    /// Delete a meal.
    pub fn delete_meal(&self, id: MealId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete meal", |store| store.delete_meal(id))
    }

    /// "Lo comí": log a planned meal of `day` as planned, at `eaten_at`,
    /// with each food's nutrients as the catalog, the products file or the
    /// user's foods know them now (unknown nutrients stay unknown).
    pub fn eat_planned(
        &self,
        day: Date,
        planned: myos_core::nutrition::PlannedMealId,
        eaten_at: jiff::Timestamp,
    ) -> Result<MealId, AppError> {
        let language = self.core.language();
        let offset = self.core.clock().offset_min();
        self.core.db.write("log planned meal", |store| {
            let plan = store
                .nutrition_plan_on(day)?
                .ok_or(myos_store::Error::NotFound("nutrition plan"))?;
            let meal = plan
                .content
                .days
                .iter()
                .flat_map(|day| &day.meals)
                .find(|meal| meal.id == planned)
                .ok_or(myos_store::Error::NotFound("planned meal"))?;
            let items = meal
                .foods
                .iter()
                .map(|food| foods::planned_item(store, &language, food))
                .collect::<Result<Vec<_>, _>>()?;
            store.log_meal(
                &Meal {
                    eaten_at,
                    day,
                    slot: meal.slot,
                    plan_meal: Some(planned),
                    content: MealContent::Detailed(items),
                    note: None,
                },
                offset,
            )
        })
    }

    /// A catalog food with its portions in the app language.
    pub fn food(&self, id: FoodId) -> Result<Option<CatalogFood>, AppError> {
        let language = self.core.language();
        self.core
            .db
            .read("read food", |store| store.catalog_food(id, &language))
    }

    /// What `food` is now (name, nutrients, portions); `None` when it is gone.
    pub fn choice(&self, food: &myos_core::diet::FoodRef) -> Result<Option<FoodChoice>, AppError> {
        let language = self.core.language();
        self.core
            .db
            .read("read food", |store| foods::resolve(store, &language, food))
    }

    /// Foods matching `query`: the user's own foods and saved meals first,
    /// then the catalog, then Open Food Facts products by name. Empty for
    /// an empty query.
    pub fn search_foods(&self, query: &str) -> Result<Vec<FoodChoice>, AppError> {
        let language = self.core.language();
        self.core.db.read("search foods", |store| {
            foods::search(store, &language, query)
        })
    }

    /// Foods logged in the last [`HISTORY_DAYS`], most used first, with
    /// the amount they were last logged with.
    pub fn recent_foods(&self) -> Result<Vec<RecentFood>, AppError> {
        let today = self.core.clock().today();
        let language = self.core.language();
        self.core.db.read("read recent foods", |store| {
            let meals = store.meals_in(days_back(today, HISTORY_DAYS)?)?.meals;
            let mut recent = foods::recent(&meals);
            // The food's portions as it is now; what was eaten stays the
            // snapshot.
            for food in &mut recent {
                if let Some(now) = foods::resolve(store, &language, &food.choice.food)? {
                    food.choice.portions = now.portions;
                }
            }
            Ok(recent)
        })
    }

    /// The food behind `barcode`: one of the user's foods, else an Open
    /// Food Facts product of the region's file.
    pub fn barcode(&self, barcode: &str) -> Result<BarcodeLookup, AppError> {
        self.core
            .db
            .read("look up barcode", |store| foods::barcode(store, barcode))
    }

    /// The Open Food Facts file in use (country, license, attribution);
    /// `None` when the region has none.
    pub fn food_facts(&self) -> Result<Option<FoodFactsInfo>, AppError> {
        self.core
            .db
            .read("read food facts", myos_store::Store::food_facts_info)
    }

    /// What a quick log of a meal in `slot` on `day` stands for: quartiles
    /// of the user's detailed meals of that slot in the last
    /// [`QUICK_DAYS`], and the planned meal's energy when the plan has one
    /// for the slot.
    pub fn quick_guess(&self, day: Date, slot: Option<MealSlot>) -> Result<QuickGuess, AppError> {
        let language = self.core.language();
        self.core.db.read("estimate quick meal", |store| {
            let history = store.meals_in(days_back(day, QUICK_DAYS)?)?.meals;
            let plan = store.nutrition_plan_on(day)?;
            Ok(view::quick_guess(
                store,
                &language,
                &history,
                plan.as_ref(),
                slot,
            ))
        })
    }

    /// Meals to log again in one tap: saved meals first, then detailed meals
    /// logged at least twice in the last [`HISTORY_DAYS`] (most often first),
    /// those of `slot` before the rest.
    pub fn frequent_meals(&self, slot: Option<MealSlot>) -> Result<Vec<FrequentMeal>, AppError> {
        let today = self.core.clock().today();
        self.core.db.read("read frequent meals", |store| {
            let meals = store.meals_in(days_back(today, HISTORY_DAYS)?)?.meals;
            let saved = store.recipes()?;
            Ok(foods::frequent(&saved, &meals, slot))
        })
    }

    /// Keep `items` as a saved meal named `name` (a recipe whose yield is
    /// the sum of its amounts, so its density is the plain mix).
    pub fn save_meal(&self, name: &str, items: &[MealItem]) -> Result<RecipeId, AppError> {
        let recipe = foods::saved_meal(name, items).ok_or(AppError::Invalid { field: "meal" })?;
        self.create_recipe(&recipe)
    }

    /// Create a custom food.
    pub fn create_food(&self, food: &CustomFood) -> Result<FoodId, AppError> {
        self.core
            .db
            .write("create food", |store| store.create_custom_food(food))
    }

    /// Nutrition plans.
    #[must_use]
    pub fn plans(&self) -> Screen<Vec<StoredPlan>> {
        let result = self
            .core
            .db
            .read("read nutrition plans", myos_store::Store::nutrition_plans);
        Screen::from_result_or_empty(result, |plans: &Vec<StoredPlan>| {
            plans.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// N4: the plan in force today with each planned meal's foods and
    /// energy, the day type of today and the goal's cited guidance when it
    /// has some. Empty without a plan.
    #[must_use]
    pub fn plan_view(&self) -> Screen<PlanView> {
        let language = self.core.language();
        let today = self.core.clock().today();
        let result = self.core.db.read("read nutrition plan", |store| {
            let Some(plan) = store.nutrition_plan_on(today)? else {
                return Ok(None);
            };
            let span = DaySpan::new(today, today).ok_or(myos_store::Error::OutOfRange("day"))?;
            let trained = !store.sessions_in(span)?.sessions.is_empty();
            Ok(Some(view::plan(store, &language, &plan, today, trained)?))
        });
        match result {
            Ok(Some(view)) => Screen::Ready(view),
            Ok(None) => Screen::Empty(Empty::NothingYet),
            Err(error) => Screen::Failed(error.user_error()),
        }
    }

    /// Energy and macros of `foods` as the catalog, the products file and
    /// the user's foods know them now (the plan editor's per-meal energy).
    pub fn planned_energy(
        &self,
        foods: &[myos_core::nutrition::PlannedFood],
    ) -> Result<Option<u32>, AppError> {
        let language = self.core.language();
        self.core.db.read("read planned energy", |store| {
            view::planned_kcal(store, &language, foods)
        })
    }

    /// Create a nutrition plan of the user's own.
    pub fn create_plan(
        &self,
        header: &PlanHeader,
        content: &PlanContent,
    ) -> Result<NutritionPlanId, AppError> {
        self.core.db.write("create nutrition plan", |store| {
            store.create_nutrition_plan(header, None, content)
        })
    }

    /// Save a plan's next version.
    pub fn save_plan(
        &self,
        id: NutritionPlanId,
        content: &PlanContent,
    ) -> Result<NutritionPlanVersionId, AppError> {
        self.core.db.write("save nutrition plan", |store| {
            store.save_nutrition_plan_version(id, content)
        })
    }

    /// Change a plan's name and dates.
    pub fn update_plan(&self, id: NutritionPlanId, header: &PlanHeader) -> Result<(), AppError> {
        self.core.db.write("edit nutrition plan", |store| {
            store.update_nutrition_plan(id, header)
        })
    }

    /// Delete a plan.
    pub fn delete_plan(&self, id: NutritionPlanId) -> Result<(), AppError> {
        self.core.db.write("delete nutrition plan", |store| {
            store.delete_nutrition_plan(id)
        })
    }

    /// Create a recipe.
    pub fn create_recipe(&self, recipe: &RecipeContent) -> Result<RecipeId, AppError> {
        self.core
            .db
            .write("create recipe", |store| store.create_recipe(recipe))
    }

    /// A recipe.
    pub fn recipe(&self, id: RecipeId) -> Result<RecipeContent, AppError> {
        self.core.db.read("read recipe", |store| store.recipe(id))
    }
}
