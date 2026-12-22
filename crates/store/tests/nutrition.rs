//! Nutrition plans, recipes and daily adherence.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use jiff::Timestamp;
use jiff::civil::{Date, date};
use myos_core::diet::{
    FoodRef, Meal, MealContent, MealItem, MealSlot, Nutrient, Nutrients, RecipeContent,
};
use myos_core::id::Id;
use myos_core::nutrition::{
    DayKind, DayPlan, DayTargets, MealOutcome, PlanContent, PlanHeader, PlannedFood, PlannedMeal,
    SwapGroup,
};
use myos_core::session::{SessionOrigin, SetRecord};
use myos_core::units::Mass;
use myos_store::{DatabaseKey, Error, SessionDraft, Store};

const DAY: Date = date(2026, 12, 2);

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

fn density(kcal: u64, protein_g: u64) -> Nutrients {
    Nutrients::default()
        .with(Nutrient::Energy, kcal * 4_184)
        .with(Nutrient::Protein, protein_g * 1_000)
}

fn item(food: FoodRef, grams: u32, density: Nutrients) -> MealItem {
    MealItem {
        food,
        grams_mg: grams * 1_000,
        name: "x".to_owned(),
        brand: None,
        density,
    }
}

#[test]
fn recipes_round_trip_and_compute_their_density() {
    let mut store = store();
    let recipe = RecipeContent {
        name: "Milanesa".to_owned(),
        yield_mg: 400_000,
        items: vec![
            item(FoodRef::Catalog(Id::generate()), 300, density(200, 20)),
            item(
                FoodRef::OpenFoodFacts("779".to_owned()),
                100,
                density(400, 10),
            ),
        ],
    };
    let id = store.create_recipe(&recipe).unwrap();
    assert_eq!(store.recipe(id).unwrap(), recipe);
    // (600 + 400) kcal over 400 g = 250 kcal per 100 g.
    assert_eq!(recipe.density().get(Nutrient::Energy), Some(250 * 4_184));
    let mut edited = recipe.clone();
    edited.yield_mg = 350_000;
    store.update_recipe(id, &edited).unwrap();
    assert_eq!(store.recipe(id).unwrap(), edited);
    store.delete_recipe(id).unwrap();
    assert!(matches!(store.recipe(id), Err(Error::NotFound(_))));
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn plans_version_and_measure_the_day() {
    let mut store = store();
    let oats = FoodRef::Catalog(Id::generate());
    let rice = FoodRef::Catalog(Id::generate());
    let quinoa = FoodRef::Catalog(Id::generate());
    let breakfast = PlannedMeal {
        id: Id::generate(),
        slot: Some(MealSlot::Breakfast),
        name: "Desayuno".to_owned(),
        foods: vec![PlannedFood {
            food: oats.clone(),
            grams_mg: 50_000,
            name: "Avena".to_owned(),
        }],
    };
    let lunch = PlannedMeal {
        id: Id::generate(),
        slot: Some(MealSlot::Lunch),
        name: "Almuerzo".to_owned(),
        foods: vec![PlannedFood {
            food: rice.clone(),
            grams_mg: 150_000,
            name: "Arroz".to_owned(),
        }],
    };
    let dinner = PlannedMeal {
        id: Id::generate(),
        slot: Some(MealSlot::Dinner),
        name: "Cena".to_owned(),
        foods: Vec::new(),
    };
    let content = PlanContent {
        days: vec![
            DayPlan {
                kind: DayKind::Rest,
                targets: DayTargets {
                    energy_kcal: Some(1_000),
                    protein_g: Some(60),
                    ..DayTargets::default()
                },
                meals: vec![breakfast.clone(), lunch.clone(), dinner.clone()],
            },
            DayPlan {
                kind: DayKind::Training,
                targets: DayTargets::default(),
                meals: Vec::new(),
            },
        ],
        swaps: vec![SwapGroup {
            name: "Cereales".to_owned(),
            foods: vec![rice, quinoa.clone()],
        }],
    };
    let header = PlanHeader {
        name: "Plan".to_owned(),
        starts_on: Some(date(2026, 12, 1)),
        ends_on: None,
        default_mode: None,
    };
    let plan = store
        .create_nutrition_plan(&header, None, &content)
        .unwrap();
    let stored = store.nutrition_plan_on(DAY).unwrap().unwrap();
    assert_eq!((stored.id, stored.number), (plan, 1));
    assert_eq!(store.nutrition_plan_on(date(2026, 11, 30)).unwrap(), None);

    let meal = |planned: Option<&PlannedMeal>, items: Vec<MealItem>| Meal {
        eaten_at: Timestamp::from_second(1_796_000_000).unwrap(),
        day: DAY,
        slot: None,
        plan_meal: planned.map(|meal| meal.id),
        content: MealContent::Detailed(items),
        note: None,
    };
    store
        .log_meal(
            &meal(Some(&breakfast), vec![item(oats, 100, density(380, 13))]),
            0,
        )
        .unwrap();
    store
        .log_meal(
            &meal(Some(&lunch), vec![item(quinoa, 150, density(120, 4))]),
            0,
        )
        .unwrap();
    store
        .log_meal(
            &meal(
                None,
                vec![item(FoodRef::Custom(Id::generate()), 100, density(250, 40))],
            ),
            0,
        )
        .unwrap();
    let adherence = store.diet_adherence(DAY).unwrap().unwrap();
    assert_eq!(adherence.kind, DayKind::Rest);
    assert_eq!(
        adherence.meals,
        [
            (breakfast.id, MealOutcome::Followed),
            (lunch.id, MealOutcome::Swapped),
            (dinner.id, MealOutcome::Missed),
        ]
    );
    assert_eq!(adherence.unplanned_meals, 1);
    // 380 + 180 + 250 = 810 kcal against 1000: outside ±10 %. Protein 13 +
    // 6 + 40 = 59 g against 60: met.
    let energy = adherence
        .targets
        .iter()
        .find(|t| t.nutrient == Nutrient::Energy)
        .unwrap();
    assert_eq!((energy.actual, energy.met), (810, false));
    let protein = adherence
        .targets
        .iter()
        .find(|t| t.nutrient == Nutrient::Protein)
        .unwrap();
    assert_eq!((protein.actual, protein.met), (59, true));

    // A training day reads the training-day plan.
    let session = store
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_796_000_000).unwrap(),
            day: DAY,
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap();
    store
        .log_set(
            session,
            &SetRecord::new(Id::generate()).with_lift(Mass::from_kg(50.0).unwrap(), 5),
        )
        .unwrap();
    assert_eq!(
        store.diet_adherence(DAY).unwrap().unwrap().kind,
        DayKind::Training
    );

    // New version keeps planned meal ids; the head points at it.
    let mut next = content.clone();
    next.days[0].targets.energy_kcal = Some(900);
    store.save_nutrition_plan_version(plan, &next).unwrap();
    let stored = store.nutrition_plan_on(DAY).unwrap().unwrap();
    assert_eq!((stored.number, stored.content), (2, next));
    // Two day plans of one kind are refused.
    let mut bad = content.clone();
    bad.days[1].kind = DayKind::Rest;
    assert!(matches!(
        store.save_nutrition_plan_version(plan, &bad),
        Err(Error::Plan(_))
    ));
    store.delete_nutrition_plan(plan).unwrap();
    assert_eq!(store.diet_adherence(DAY).unwrap(), None);
}
