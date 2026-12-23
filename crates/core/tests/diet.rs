//! Nutrient scaling and meal totals.

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::diet::{
    FoodRef, JOULES_PER_KCAL, Meal, MealContent, MealItem, Nutrient, Nutrients, PortionSize,
    ProteinLevel,
};
use myos_core::id::Id;

fn rice() -> MealItem {
    MealItem {
        food: FoodRef::Catalog(Id::generate()),
        grams_mg: 150_000,
        name: "Arroz blanco cocido".into(),
        brand: None,
        portion: None,
        density: Nutrients::default()
            .with(Nutrient::Energy, 130 * JOULES_PER_KCAL)
            .with(Nutrient::Protein, 2_700)
            .with(Nutrient::Carbohydrate, 28_200),
    }
}

#[test]
fn totals_scale_density_by_grams() {
    let totals = rice().totals();
    assert_eq!(totals.get(Nutrient::Energy), Some(195 * JOULES_PER_KCAL));
    assert_eq!(totals.get(Nutrient::Protein), Some(4_050));
    assert_eq!(totals.get(Nutrient::Fat), None);
}

#[test]
fn scaling_rounds_to_nearest() {
    let density = Nutrients::default().with(Nutrient::Sodium, 3);
    // 3 mg/100 g × 50 g = 1.5 mg → 2.
    assert_eq!(density.scaled(50_000).get(Nutrient::Sodium), Some(2));
    assert_eq!(density.scaled(0).get(Nutrient::Sodium), Some(0));
    let huge = Nutrients::default().with(Nutrient::Energy, u64::MAX);
    assert_eq!(huge.scaled(u32::MAX).get(Nutrient::Energy), Some(u64::MAX));
}

#[test]
fn meal_totals_sum_items_and_skip_quick_meals() {
    let mut chicken = rice();
    chicken.density = Nutrients::default().with(Nutrient::Protein, 31_000);
    chicken.grams_mg = 100_000;
    let meal = Meal {
        eaten_at: Timestamp::UNIX_EPOCH,
        day: date(2026, 11, 20),
        slot: None,
        plan_meal: None,
        content: MealContent::Detailed(vec![rice(), chicken]),
        note: None,
    };
    assert_eq!(
        meal.totals().unwrap_or_default().get(Nutrient::Protein),
        Some(35_050)
    );
    let quick = Meal {
        content: MealContent::Quick {
            size: PortionSize::Medium,
            protein: ProteinLevel::High,
        },
        ..meal
    };
    assert_eq!(quick.totals(), None);
}

#[test]
fn a_nutrient_one_food_lacks_is_unknown_not_zero() {
    use myos_core::diet::RecipeContent;
    use myos_core::nutrition::{DayAdherence, DayKind, DayPlan, DayTargets, PlanContent};
    let mut chicken = rice();
    // A food whose label gives protein only.
    chicken.density = Nutrients::default().with(Nutrient::Protein, 31_000);
    let meal = Meal {
        eaten_at: Timestamp::UNIX_EPOCH,
        day: date(2026, 11, 20),
        slot: None,
        plan_meal: None,
        content: MealContent::Detailed(vec![rice(), chicken.clone()]),
        note: None,
    };
    let totals = meal.totals().unwrap_or_default();
    assert_eq!(totals.get(Nutrient::Energy), None);
    assert_eq!(totals.get(Nutrient::Carbohydrate), None);
    assert_eq!(totals.get(Nutrient::Protein), Some(4_050 + 46_500));

    // The day's energy target is not judged (v1 read it as far under).
    let plan = DayPlan {
        kind: DayKind::Any,
        targets: DayTargets {
            energy_kcal: Some(2_000),
            protein_g: Some(50),
            carbohydrate_g: None,
            fat_g: None,
        },
        meals: Vec::new(),
    };
    let content = PlanContent {
        days: vec![plan.clone()],
        schedule: None,
        swaps: Vec::new(),
    };
    let day = DayAdherence::compare(&content, &plan, &[(None, &meal)]);
    assert!(day.totals_known);
    let judged: Vec<Nutrient> = day.targets.iter().map(|target| target.nutrient).collect();
    assert_eq!(judged, [Nutrient::Protein]);

    // A recipe with that ingredient has no energy density either.
    let recipe = RecipeContent {
        name: "Arroz con pollo".into(),
        yield_mg: 300_000,
        items: vec![rice(), chicken],
    };
    assert_eq!(recipe.density().get(Nutrient::Energy), None);
    assert!(recipe.density().get(Nutrient::Protein).is_some());
    assert_eq!(Nutrients::sum_known(&[]), Nutrients::default());
}

#[test]
fn a_week_schedule_picks_the_day_type_by_weekday() {
    use myos_core::nutrition::{
        DayKind, DayPlan, DayTargets, PlanContent, PlanError, PlannedDay, WeekSchedule,
    };
    let day = |kind| DayPlan {
        kind,
        targets: DayTargets::default(),
        meals: Vec::new(),
    };
    let mut content = PlanContent {
        days: vec![day(DayKind::Training), day(DayKind::Rest)],
        schedule: None,
        swaps: Vec::new(),
    };
    // 2026-12-21 is a Monday, 2026-12-26 a Saturday.
    let monday = jiff::civil::date(2026, 12, 21);
    let saturday = jiff::civil::date(2026, 12, 26);
    assert_eq!(
        content.day_on(monday, false).plan().map(|plan| plan.kind),
        Some(DayKind::Rest),
        "without a schedule the day follows whether a session was logged"
    );
    content.schedule = Some(WeekSchedule([
        Some(DayKind::Training),
        Some(DayKind::Rest),
        Some(DayKind::Training),
        Some(DayKind::Rest),
        Some(DayKind::Training),
        None,
        Some(DayKind::Rest),
    ]));
    assert!(content.validate().is_ok());
    assert_eq!(
        content.day_on(monday, false).plan().map(|plan| plan.kind),
        Some(DayKind::Training),
        "the weekday decides"
    );
    assert_eq!(content.day_on(saturday, true), PlannedDay::Free);
    content.days.truncate(1);
    assert_eq!(content.validate(), Err(PlanError::Schedule));
}
