//! Diet: the day's meals (quick or detailed logging), the nutrition plan in
//! force and how the day keeps to it, custom foods and recipes.

use std::sync::Arc;

use jiff::civil::Date;
use myos_core::diet::{CustomFood, Meal, MealId, RecipeContent};
use myos_core::nutrition::{
    DayAdherence, NutritionPlanId, NutritionPlanVersionId, PlanContent, PlanHeader,
};
use myos_core::volume::DaySpan;
use myos_store::catalog::CatalogFood;
use myos_store::{FoodId, RecipeId, StoredPlan};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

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
    pub adherence: Option<DayAdherence>,
    /// Meals a newer app wrote, not shown.
    pub hidden: u32,
}

/// Diet use cases.
#[derive(Debug)]
pub struct Diet<B> {
    core: Arc<Core<B>>,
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

    /// A catalog food with its portions in the app language.
    pub fn food(&self, id: FoodId) -> Result<Option<CatalogFood>, AppError> {
        let language = self.core.language();
        self.core
            .db
            .read("read food", |store| store.catalog_food(id, &language))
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
