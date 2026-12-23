//! View models of the diet screens: the day (N1), the plan (N4) and the
//! quick-log estimate (N3).

use jiff::civil::Date;
use myos_core::diet::{
    Meal, MealContent, MealId, MealItem, MealSlot, Nutrient, Nutrients, QuickEstimate,
};
use myos_core::guidance::{GuidanceModel, NutritionGuidance, ProteinRange};
use myos_core::nutrition::{
    DayAdherence, DayKind, DayTargets, MealOutcome, NutritionPlanId, PlannedFood, PlannedMeal,
    PlannedMealId,
};
use myos_core::profile::Goal;
use myos_store::{Store, StoredPlan};

use super::foods;

/// Who wrote a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanOwner {
    /// The user.
    Own,
    /// A professional, with the name they had when the plan was accepted.
    Professional {
        /// Name, when known.
        name: Option<String>,
    },
}

impl PlanOwner {
    fn of(plan: &StoredPlan) -> Self {
        plan.owner.map_or(Self::Own, |_| Self::Professional {
            name: plan.owner_name.clone(),
        })
    }
}

/// What the day added up to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayTotals {
    /// Energy, kcal (quick logs with their estimate).
    pub kcal: u32,
    /// Protein, g.
    pub protein_g: u32,
    /// Carbohydrates, g.
    pub carbohydrate_g: u32,
    /// Fat, g.
    pub fat_g: u32,
    /// Part of it is an estimate: a quick log, or a food without a value.
    pub estimated: bool,
}

/// How a logged meal is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MealTitle {
    /// After the planned meal it was logged against.
    Planned(String),
    /// After its slot.
    Slot(MealSlot),
    /// Neither: "Comida".
    Meal,
}

/// A meal the user logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedMeal {
    /// Its id.
    pub id: MealId,
    /// The meal.
    pub meal: Meal,
    /// Minutes after midnight it was eaten, on the user's clock.
    pub minute: u16,
    /// Its name.
    pub title: MealTitle,
    /// Food names, in order (empty for quick logs).
    pub foods: Vec<String>,
    /// Energy, kcal: the foods' when known, a quick log's estimate.
    pub kcal: Option<u32>,
    /// Protein, g, when every food knows it.
    pub protein_g: Option<u32>,
    /// The energy is an estimate (quick log).
    pub estimated: bool,
    /// What it did to the planned meal it was logged against.
    pub outcome: Option<MealOutcome>,
}

/// One food of a planned meal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFoodLine {
    /// Name.
    pub name: String,
    /// Amount, milligrams.
    pub grams_mg: u32,
}

/// A meal of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedRow {
    /// Its id.
    pub id: PlannedMealId,
    /// Name.
    pub name: String,
    /// Slot.
    pub slot: Option<MealSlot>,
    /// Planned time, minutes after midnight.
    pub time: Option<u16>,
    /// Foods.
    pub foods: Vec<PlannedFoodLine>,
    /// Energy, kcal, when every food is known now.
    pub kcal: Option<u32>,
    /// Protein, g, likewise.
    pub protein_g: Option<u32>,
}

/// A row of the day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MealRow {
    /// Logged.
    Logged(LoggedMeal),
    /// Planned and not logged yet ("Lo comí").
    Planned(PlannedRow),
}

/// The plan in force, as the day names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanSummary {
    /// Its id.
    pub id: NutritionPlanId,
    /// Name.
    pub name: String,
    /// Who wrote it.
    pub owner: PlanOwner,
}

/// N1: one day of eating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DietDayView {
    /// The day.
    pub day: Date,
    /// The plan in force.
    pub plan: Option<PlanSummary>,
    /// The day type of the plan that applies (training or rest).
    pub kind: Option<DayKind>,
    /// That day type's targets.
    pub targets: Option<DayTargets>,
    /// What the logged meals add up to.
    pub totals: DayTotals,
    /// Logged and planned meals, by time.
    pub rows: Vec<MealRow>,
    /// How the day keeps to the plan.
    pub adherence: Option<DayAdherence>,
    /// Meals a newer app wrote, not shown.
    pub hidden: u32,
}

/// What a quick log stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickGuess {
    /// From the user's detailed meals of the slot.
    pub estimate: Option<QuickEstimate>,
    /// The planned meal of the slot, when the plan has one with known foods.
    pub plan_kcal: Option<u32>,
}

/// The goal's energy and protein guidance (`myos_core::guidance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoalGuidance {
    /// The goal.
    pub goal: Goal,
    /// Its numbers.
    pub guidance: NutritionGuidance,
    /// Daily protein for the latest weigh-in, when there is one.
    pub protein: Option<ProteinRange>,
}

/// A day type of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekDayPlan {
    /// Which days.
    pub kind: DayKind,
    /// Targets.
    pub targets: DayTargets,
    /// Meals, in plan order.
    pub meals: Vec<PlannedRow>,
}

/// N4: the plan in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanView {
    /// The plan.
    pub plan: PlanSummary,
    /// Its stored form (the editor starts from it).
    pub stored: StoredPlan,
    /// Day types, training first.
    pub days: Vec<WeekDayPlan>,
    /// The day type of today (`None` on a free day of the schedule or
    /// when the plan has no day type for today).
    pub today: Option<DayKind>,
    /// The weekday each day type falls on, when the plan sets one (N4's
    /// weekday pills; else the pills are the day types).
    pub schedule: Option<myos_core::nutrition::WeekSchedule>,
    /// Today, for the schedule's pill of today.
    pub today_day: Date,
    /// Swap groups by name with their foods' names.
    pub swaps: Vec<(String, Vec<String>)>,
    /// The current goal.
    pub goal: Option<Goal>,
    /// The goal's cited guidance, where the guidance model has some.
    pub guidance: Option<GoalGuidance>,
}

/// Inputs of [`day`].
pub(crate) struct DayInput<'a> {
    pub day: Date,
    pub meals: Vec<(MealId, Meal)>,
    pub hidden: u32,
    pub history: &'a [(MealId, Meal)],
    pub plan: Option<StoredPlan>,
    pub adherence: Option<DayAdherence>,
    pub trained: bool,
    pub offset_min: i16,
}

fn minute_of_day(meal: &Meal, offset_min: i16) -> u16 {
    let local = meal
        .eaten_at
        .checked_add(jiff::SignedDuration::from_mins(i64::from(offset_min)))
        .unwrap_or(meal.eaten_at);
    let seconds = local.as_second().rem_euclid(86_400);
    u16::try_from(seconds / 60).unwrap_or(0)
}

fn grams_of(totals: &Nutrients, nutrient: Nutrient) -> Option<u32> {
    totals.get(nutrient).map(myos_core::diet::grams)
}

/// Energy and protein of planned `foods` as known now; `None` when a food
/// is unknown or lacks the value.
fn planned_totals(
    store: &Store,
    language: &str,
    foods: &[PlannedFood],
) -> Result<Option<Nutrients>, myos_store::Error> {
    if foods.is_empty() {
        return Ok(None);
    }
    let mut totals = Vec::with_capacity(foods.len());
    for food in foods {
        let Some(choice) = foods::resolve(store, language, &food.food)? else {
            return Ok(None);
        };
        totals.push(choice.item(food.grams_mg, None).totals());
    }
    Ok(Some(Nutrients::sum_known(&totals)))
}

pub(crate) fn planned_kcal(
    store: &Store,
    language: &str,
    foods: &[PlannedFood],
) -> Result<Option<u32>, myos_store::Error> {
    Ok(planned_totals(store, language, foods)?
        .and_then(|totals| totals.get(Nutrient::Energy).map(myos_core::diet::kcal)))
}

fn planned_row(
    store: &Store,
    language: &str,
    meal: &PlannedMeal,
) -> Result<PlannedRow, myos_store::Error> {
    let totals = planned_totals(store, language, &meal.foods)?;
    Ok(PlannedRow {
        id: meal.id,
        name: meal.name.clone(),
        slot: meal.slot,
        time: meal.time,
        foods: meal
            .foods
            .iter()
            .map(|food| PlannedFoodLine {
                name: food.name.clone(),
                grams_mg: food.grams_mg,
            })
            .collect(),
        kcal: totals
            .as_ref()
            .and_then(|totals| totals.get(Nutrient::Energy).map(myos_core::diet::kcal)),
        protein_g: totals
            .as_ref()
            .and_then(|totals| grams_of(totals, Nutrient::Protein)),
    })
}

fn slot_estimate(history: &[(MealId, Meal)], slot: Option<MealSlot>) -> Option<QuickEstimate> {
    let kcal: Vec<u32> = history
        .iter()
        .filter(|(_, meal)| meal.slot == slot)
        .filter_map(|(_, meal)| match &meal.content {
            MealContent::Detailed(items) => foods::items_kcal(items),
            MealContent::Quick { .. } => None,
        })
        .collect();
    QuickEstimate::from_meals(&kcal)
}

pub(crate) fn quick_guess(
    store: &Store,
    language: &str,
    history: &[(MealId, Meal)],
    plan: Option<&StoredPlan>,
    slot: Option<MealSlot>,
) -> QuickGuess {
    let plan_kcal = slot.and(plan).and_then(|plan| {
        plan.content
            .days
            .iter()
            .flat_map(|day| &day.meals)
            .find(|meal| meal.slot == slot)
            .and_then(|meal| planned_kcal(store, language, &meal.foods).ok().flatten())
    });
    QuickGuess {
        estimate: slot_estimate(history, slot),
        plan_kcal,
    }
}

/// A logged meal of the day, its nutrients added to `totals`.
fn logged_meal(
    store: &Store,
    language: &str,
    input: &DayInput<'_>,
    day_plan: Option<&myos_core::nutrition::DayPlan>,
    id: MealId,
    meal: &Meal,
    totals: &mut DayTotals,
) -> LoggedMeal {
    let planned = meal
        .plan_meal
        .and_then(|id| day_plan.and_then(|plan| plan.meals.iter().find(|meal| meal.id == id)));
    let title = match (planned, meal.slot) {
        (Some(planned), _) => MealTitle::Planned(planned.name.clone()),
        (None, Some(slot)) => MealTitle::Slot(slot),
        (None, None) => MealTitle::Meal,
    };
    let outcome = meal.plan_meal.and_then(|planned| {
        input.adherence.as_ref().and_then(|adherence| {
            adherence
                .meals
                .iter()
                .find_map(|(id, outcome)| (*id == planned).then_some(*outcome))
        })
    });
    let (foods, kcal, protein_g, estimated) = match &meal.content {
        MealContent::Detailed(items) => {
            let sum = meal.totals().unwrap_or_default();
            for (nutrient, slot) in [
                (Nutrient::Energy, &mut totals.kcal),
                (Nutrient::Protein, &mut totals.protein_g),
                (Nutrient::Carbohydrate, &mut totals.carbohydrate_g),
                (Nutrient::Fat, &mut totals.fat_g),
            ] {
                match sum.get(nutrient) {
                    Some(amount) => {
                        let amount = if nutrient == Nutrient::Energy {
                            myos_core::diet::kcal(amount)
                        } else {
                            myos_core::diet::grams(amount)
                        };
                        *slot = slot.saturating_add(amount);
                    }
                    None => totals.estimated = true,
                }
            }
            (
                items
                    .iter()
                    .map(|item: &MealItem| item.name.clone())
                    .collect(),
                sum.get(Nutrient::Energy).map(myos_core::diet::kcal),
                grams_of(&sum, Nutrient::Protein),
                false,
            )
        }
        MealContent::Quick { size, .. } => {
            totals.estimated = true;
            let guess = quick_guess(
                store,
                language,
                input.history,
                input.plan.as_ref(),
                meal.slot,
            );
            let kcal = guess
                .estimate
                .map(|estimate| estimate.for_size(*size))
                .or(guess.plan_kcal);
            if let Some(kcal) = kcal {
                totals.kcal = totals.kcal.saturating_add(kcal);
            }
            (Vec::new(), kcal, None, true)
        }
    };
    LoggedMeal {
        id,
        meal: meal.clone(),
        minute: minute_of_day(meal, input.offset_min),
        title,
        foods,
        kcal,
        protein_g,
        estimated,
        outcome,
    }
}

pub(crate) fn day(store: &Store, language: &str, input: DayInput<'_>) -> DietDayView {
    let day_plan = input
        .plan
        .as_ref()
        .and_then(|plan| plan.content.day_on(input.day, input.trained).plan());
    let mut totals = DayTotals::default();
    let mut rows: Vec<(u16, usize, MealRow)> = Vec::new();
    for (index, (id, meal)) in input.meals.iter().enumerate() {
        let logged = logged_meal(store, language, &input, day_plan, *id, meal, &mut totals);
        rows.push((logged.minute, index, MealRow::Logged(logged)));
    }
    if let Some(day_plan) = day_plan {
        let logged: Vec<PlannedMealId> = input
            .meals
            .iter()
            .filter_map(|(_, meal)| meal.plan_meal)
            .collect();
        for (index, planned) in day_plan.meals.iter().enumerate() {
            if logged.contains(&planned.id) {
                continue;
            }
            let Ok(row) = planned_row(store, language, planned) else {
                continue;
            };
            // Untimed planned meals keep plan order after the timed rows.
            let key = planned.time.unwrap_or(u16::MAX);
            rows.push((key, input.meals.len() + index, MealRow::Planned(row)));
        }
    }
    rows.sort_by_key(|(minute, index, _)| (*minute, *index));
    DietDayView {
        day: input.day,
        plan: input.plan.as_ref().map(|plan| PlanSummary {
            id: plan.id,
            name: plan.header.name.clone(),
            owner: PlanOwner::of(plan),
        }),
        kind: day_plan.map(|plan| plan.kind),
        targets: day_plan.map(|plan| plan.targets),
        totals,
        rows: rows.into_iter().map(|(_, _, row)| row).collect(),
        adherence: input.adherence,
        hidden: input.hidden,
    }
}

const fn kind_order(kind: DayKind) -> u8 {
    match kind {
        DayKind::Training => 0,
        DayKind::Rest => 1,
        DayKind::Any => 2,
    }
}

pub(crate) fn plan(
    store: &Store,
    language: &str,
    plan: &StoredPlan,
    today: Date,
    trained: bool,
) -> Result<PlanView, myos_store::Error> {
    let mut days = plan
        .content
        .days
        .iter()
        .map(|day| {
            Ok(WeekDayPlan {
                kind: day.kind,
                targets: day.targets,
                meals: day
                    .meals
                    .iter()
                    .map(|meal| planned_row(store, language, meal))
                    .collect::<Result<_, myos_store::Error>>()?,
            })
        })
        .collect::<Result<Vec<_>, myos_store::Error>>()?;
    days.sort_by_key(|day| kind_order(day.kind));
    let mut swaps = Vec::new();
    for group in &plan.content.swaps {
        let mut names = Vec::new();
        for food in &group.foods {
            if let Some(choice) = foods::resolve(store, language, food)? {
                names.push(choice.name);
            }
        }
        swaps.push((group.name.clone(), names));
    }
    let goal = store.goal_on(today)?.map(|period| period.goal);
    let guidance = goal.and_then(|goal| {
        GuidanceModel::default()
            .nutrition(goal)
            .map(|guidance| (goal, guidance))
    });
    let guidance = match guidance {
        Some((goal, guidance)) => {
            let first = today
                .checked_sub(jiff::Span::new().days(super::HISTORY_DAYS))
                .unwrap_or(today);
            let span = myos_core::volume::DaySpan::new(first, today)
                .ok_or(myos_store::Error::OutOfRange("span"))?;
            let weight = store
                .measurements(myos_core::body::MeasurementKind::Weight, span)?
                .measurements
                .into_iter()
                .max_by_key(|(_, measurement)| measurement.measured_at)
                .and_then(|(_, measurement)| u32::try_from(measurement.value).ok())
                .map(myos_core::units::Mass::from_grams);
            Some(GoalGuidance {
                goal,
                guidance,
                protein: weight.map(|weight| guidance.protein_for(weight)),
            })
        }
        None => None,
    };
    Ok(PlanView {
        plan: PlanSummary {
            id: plan.id,
            name: plan.header.name.clone(),
            owner: PlanOwner::of(plan),
        },
        stored: plan.clone(),
        days,
        today: plan
            .content
            .day_on(today, trained)
            .plan()
            .map(|day| day.kind),
        schedule: plan.content.schedule,
        today_day: today,
        swaps,
        goal,
        guidance,
    })
}
