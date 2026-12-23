//! Nutrition plans (from the user or a nutritionist) and how a day's meals
//! compare with them.
//!
//! A plan is a head plus immutable content versions, like a routine. The
//! content holds day types (training day, rest day, any day) with energy and
//! macro targets and planned meals, and groups of foods that may replace
//! each other. [`DayAdherence`] compares a day's logged meals with the day
//! type that applies (thresholds in `docs/science/nutrition-adherence.md`).

use std::collections::BTreeSet;

use crate::code::Code as _;
use crate::diet::{FoodRef, Meal, MealContent, MealSlot, Nutrient, Nutrients};
use crate::id::Id;
use crate::profile::DietMode;

/// Marker for nutrition plan ids.
#[derive(Debug, Clone, Copy)]
pub struct NutritionPlan(std::convert::Infallible);

/// Identifier of a nutrition plan (head).
pub type NutritionPlanId = Id<NutritionPlan>;

/// Marker for plan version ids.
#[derive(Debug, Clone, Copy)]
pub struct NutritionPlanVersion(std::convert::Infallible);

/// Identifier of a plan version.
pub type NutritionPlanVersionId = Id<NutritionPlanVersion>;

/// Marker for planned meal ids.
#[derive(Debug, Clone, Copy)]
pub struct PlannedMealMarker(std::convert::Infallible);

/// Identifier of a planned meal, stable across versions so logged meals
/// keep pointing at it.
pub type PlannedMealId = Id<PlannedMealMarker>;

/// Which days a day plan applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayKind {
    /// Days with a training session.
    Training,
    /// Days without one.
    Rest,
    /// Every day (used when no more specific day type exists).
    Any,
}

crate::codes!(DayKind {
    Training = 1,
    Rest = 2,
    Any = 3,
});

/// Daily targets; `None` = no target for that value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayTargets {
    /// Energy, kcal.
    pub energy_kcal: Option<u32>,
    /// Protein, grams.
    pub protein_g: Option<u32>,
    /// Carbohydrates, grams.
    pub carbohydrate_g: Option<u32>,
    /// Fat, grams.
    pub fat_g: Option<u32>,
}

/// One food of a planned meal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFood {
    /// Food.
    pub food: FoodRef,
    /// Amount, milligrams.
    pub grams_mg: u32,
    /// Name when the plan was written.
    pub name: String,
}

/// A meal of a day plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedMeal {
    /// Stable id.
    pub id: PlannedMealId,
    /// Slot.
    pub slot: Option<MealSlot>,
    /// Name ("Desayuno").
    pub name: String,
    /// Planned time of day, minutes after midnight.
    pub time: Option<u16>,
    /// Foods.
    pub foods: Vec<PlannedFood>,
}

/// Targets and meals of one day type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayPlan {
    /// Days it applies to.
    pub kind: DayKind,
    /// Targets.
    pub targets: DayTargets,
    /// Planned meals, in order.
    pub meals: Vec<PlannedMeal>,
}

/// Foods that may replace each other ("intercambios").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapGroup {
    /// Name of the group ("Cereales").
    pub name: String,
    /// Foods of the group.
    pub foods: Vec<FoodRef>,
}

/// Which day type each weekday follows, Monday first; `None` is a free
/// day (no plan that day: "libre").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WeekSchedule(pub [Option<DayKind>; 7]);

impl WeekSchedule {
    /// The day type of `weekday` (`None`: free).
    #[must_use]
    pub fn kind_on(&self, weekday: jiff::civil::Weekday) -> Option<DayKind> {
        let index = usize::try_from(weekday.to_monday_zero_offset()).unwrap_or(0);
        self.0.get(index).copied().flatten()
    }
}

/// Content of one plan version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanContent {
    /// Day plans; at most one per [`DayKind`].
    pub days: Vec<DayPlan>,
    /// Allowed swaps.
    pub swaps: Vec<SwapGroup>,
    /// The weekday each day type falls on; `None` when a day's type
    /// follows whether a session was logged that day.
    pub schedule: Option<WeekSchedule>,
}

/// What a plan asks for on a given day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannedDay<'a> {
    /// This day type's targets and meals.
    Plan(&'a DayPlan),
    /// The schedule leaves the weekday free.
    Free,
    /// The plan has no day type for it.
    Missing,
}

impl<'a> PlannedDay<'a> {
    /// The day plan, if one applies.
    #[must_use]
    pub const fn plan(self) -> Option<&'a DayPlan> {
        match self {
            Self::Plan(plan) => Some(plan),
            Self::Free | Self::Missing => None,
        }
    }
}

/// Why plan content is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlanError {
    /// Two day plans of the same kind.
    DuplicateDay,
    /// Two planned meals with the same id.
    DuplicateMeal,
    /// A name is empty or longer than 120 characters.
    Name,
    /// A food amount is zero or above 100 kg.
    Amount,
    /// A planned time past the end of the day.
    Time,
    /// The week schedule names a day type the plan does not have.
    Schedule,
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DuplicateDay => "two day plans of the same kind",
            Self::DuplicateMeal => "two planned meals with the same id",
            Self::Name => "plan name is empty or too long",
            Self::Amount => "planned amount is not plausible",
            Self::Time => "planned time is past the end of the day",
            Self::Schedule => "the week schedule names a day type the plan does not have",
        })
    }
}

impl std::error::Error for PlanError {}

/// Minutes in a day.
pub const MINUTES_PER_DAY: u16 = 24 * 60;

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 120
}

impl PlanContent {
    /// Check uniqueness, names and amounts.
    pub fn validate(&self) -> Result<(), PlanError> {
        let mut kinds = BTreeSet::new();
        let mut meals = BTreeSet::new();
        for day in &self.days {
            if !kinds.insert(day.kind.code()) {
                return Err(PlanError::DuplicateDay);
            }
            for meal in &day.meals {
                if !meals.insert(meal.id) {
                    return Err(PlanError::DuplicateMeal);
                }
                if !name_ok(&meal.name) {
                    return Err(PlanError::Name);
                }
                if meal.time.is_some_and(|time| time >= MINUTES_PER_DAY) {
                    return Err(PlanError::Time);
                }
                for food in &meal.foods {
                    if !(1..=100_000_000).contains(&food.grams_mg) {
                        return Err(PlanError::Amount);
                    }
                    if !name_ok(&food.name) {
                        return Err(PlanError::Name);
                    }
                }
            }
        }
        if self.swaps.iter().any(|group| !name_ok(&group.name)) {
            return Err(PlanError::Name);
        }
        if let Some(schedule) = self.schedule
            && schedule
                .0
                .iter()
                .flatten()
                .any(|kind| !kinds.contains(&kind.code()))
        {
            return Err(PlanError::Schedule);
        }
        Ok(())
    }

    /// What the plan asks for on `day`: with a week schedule, the day type
    /// of its weekday (or a free day); without one, the training-day plan
    /// when `trained`, else the rest-day plan, else `Any`.
    #[must_use]
    pub fn day_on(&self, day: jiff::civil::Date, trained: bool) -> PlannedDay<'_> {
        let found = match self.schedule {
            Some(schedule) => match schedule.kind_on(day.weekday()) {
                Some(kind) => self.days.iter().find(|plan| plan.kind == kind),
                None => return PlannedDay::Free,
            },
            None => self.day(trained),
        };
        found.map_or(PlannedDay::Missing, PlannedDay::Plan)
    }

    /// The day plan for a day with or without training: the matching kind,
    /// else `Any`.
    #[must_use]
    pub fn day(&self, trained: bool) -> Option<&DayPlan> {
        let wanted = if trained {
            DayKind::Training
        } else {
            DayKind::Rest
        };
        self.days
            .iter()
            .find(|day| day.kind == wanted)
            .or_else(|| self.days.iter().find(|day| day.kind == DayKind::Any))
    }

    /// Whether `eaten` may replace `planned` (same food or same swap group).
    #[must_use]
    pub fn allows_swap(&self, planned: &FoodRef, eaten: &FoodRef) -> bool {
        planned == eaten
            || self
                .swaps
                .iter()
                .any(|group| group.foods.contains(planned) && group.foods.contains(eaten))
    }
}

/// A plan head as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanHeader {
    /// Name.
    pub name: String,
    /// First day it applies (`None` = from now on).
    pub starts_on: Option<jiff::civil::Date>,
    /// Last day it applies (`None` = open).
    pub ends_on: Option<jiff::civil::Date>,
    /// Logging mode the plan asks for.
    pub default_mode: Option<DietMode>,
}

/// How one target was met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetResult {
    /// Nutrient.
    pub nutrient: Nutrient,
    /// Target, kcal for energy, grams otherwise.
    pub target: u32,
    /// Logged, same unit.
    pub actual: u32,
    /// Within the tolerance of [`DayAdherence::TOLERANCE_BP`].
    pub met: bool,
}

/// What happened to one planned meal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MealOutcome {
    /// Logged against the plan meal with only planned foods.
    Followed,
    /// Logged against it with allowed swaps.
    Swapped,
    /// Logged against it with foods outside the plan and its swaps (or as a
    /// quick log).
    Changed,
    /// Not logged.
    Missed,
}

crate::codes!(MealOutcome {
    Followed = 1,
    Swapped = 2,
    Changed = 3,
    Missed = 4,
});

/// A day's meals against the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayAdherence {
    /// Day plan used.
    pub kind: DayKind,
    /// Targets with what was logged; only targets the plan sets, and only
    /// when every meal of the day was logged in detail.
    pub targets: Vec<TargetResult>,
    /// Every logged meal is detailed (totals are known).
    pub totals_known: bool,
    /// Outcome per planned meal, in plan order.
    pub meals: Vec<(PlannedMealId, MealOutcome)>,
    /// Logged meals not linked to a planned meal.
    pub unplanned_meals: u16,
}

impl DayAdherence {
    /// A target counts as met within ±10 %.
    pub const TOLERANCE_BP: u32 = 1_000;

    /// Compare the meals of one day (`meals`, each with the planned meal it
    /// was logged against) with `plan`.
    #[must_use]
    pub fn compare(
        content: &PlanContent,
        plan: &DayPlan,
        meals: &[(Option<PlannedMealId>, &Meal)],
    ) -> Self {
        let totals: Vec<Nutrients> = meals.iter().filter_map(|(_, meal)| meal.totals()).collect();
        let totals_known = totals.len() == meals.len();
        // A nutrient missing from any meal leaves its target unjudged.
        let sum = Nutrients::sum_known(&totals);
        let targets = if totals_known && !meals.is_empty() {
            targets(&plan.targets, &sum)
        } else {
            Vec::new()
        };
        let outcomes = plan
            .meals
            .iter()
            .map(|planned| {
                let logged: Vec<&Meal> = meals
                    .iter()
                    .filter(|(link, _)| *link == Some(planned.id))
                    .map(|(_, meal)| *meal)
                    .collect();
                (planned.id, meal_outcome(content, planned, &logged))
            })
            .collect();
        let known: BTreeSet<PlannedMealId> = plan.meals.iter().map(|meal| meal.id).collect();
        let unplanned = meals
            .iter()
            .filter(|(link, _)| link.is_none_or(|link| !known.contains(&link)))
            .count();
        Self {
            kind: plan.kind,
            targets,
            totals_known,
            meals: outcomes,
            unplanned_meals: u16::try_from(unplanned).unwrap_or(u16::MAX),
        }
    }
}

/// Targets the day's known totals can be judged against; a nutrient the
/// log does not know is left out (not counted as zero).
fn targets(targets: &DayTargets, sum: &Nutrients) -> Vec<TargetResult> {
    let grams = |nutrient| {
        sum.get(nutrient)
            .map(|amount| u32::try_from(amount.saturating_add(500) / 1_000).unwrap_or(u32::MAX))
    };
    let kcal = sum.get(Nutrient::Energy).map(|joules| {
        u32::try_from(
            joules.saturating_add(crate::diet::JOULES_PER_KCAL / 2) / crate::diet::JOULES_PER_KCAL,
        )
        .unwrap_or(u32::MAX)
    });
    [
        (Nutrient::Energy, targets.energy_kcal, kcal),
        (
            Nutrient::Protein,
            targets.protein_g,
            grams(Nutrient::Protein),
        ),
        (
            Nutrient::Carbohydrate,
            targets.carbohydrate_g,
            grams(Nutrient::Carbohydrate),
        ),
        (Nutrient::Fat, targets.fat_g, grams(Nutrient::Fat)),
    ]
    .into_iter()
    .filter_map(|(nutrient, target, actual)| {
        let target = target?;
        let actual = actual?;
        let tolerance = u64::from(target) * u64::from(DayAdherence::TOLERANCE_BP) / 10_000;
        let met = u64::from(actual.abs_diff(target)) <= tolerance;
        Some(TargetResult {
            nutrient,
            target,
            actual,
            met,
        })
    })
    .collect()
}

fn meal_outcome(content: &PlanContent, planned: &PlannedMeal, logged: &[&Meal]) -> MealOutcome {
    if logged.is_empty() {
        return MealOutcome::Missed;
    }
    let mut swapped = false;
    for meal in logged {
        let MealContent::Detailed(items) = &meal.content else {
            return MealOutcome::Changed;
        };
        for item in items {
            let exact = planned.foods.iter().any(|food| food.food == item.food);
            if exact {
                continue;
            }
            let allowed = planned
                .foods
                .iter()
                .any(|food| content.allows_swap(&food.food, &item.food));
            if !allowed {
                return MealOutcome::Changed;
            }
            swapped = true;
        }
    }
    if swapped {
        MealOutcome::Swapped
    } else {
        MealOutcome::Followed
    }
}
