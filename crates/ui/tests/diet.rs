//! Diet and body logging end to end over a real database: a quick meal, a
//! detailed meal found by search with its portion, a barcode scanned and
//! found or unknown (a fake scanner), a weigh-in with a tape measurement,
//! and a routine's QR code opening its link.

mod support;

use std::time::Duration;

use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_app::Screen;
use myos_app::diet::MealRow;
use myos_core::body::MeasurementKind;
use myos_core::diet::{FoodRef, MealContent, ProteinLevel};
use myos_core::profile::Theme;
use myos_ui::nav::{MealDraft, MealMode, Nav, Sheet};
use myos_ui::platform::{Recorded, ScanKind, ScanOutcome};
use support::{Harness, Seed, start, today};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn press(test: &mut TestingRunner, label: &str) {
    let texts = test.find_many(|node, _| node.text());
    let at = test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen: {texts:?}"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

/// Fail with what is on screen unless `label` is.
fn expect(test: &TestingRunner, label: &str, why: &str) {
    if !shows(test, label) {
        let texts = test.find_many(|node, _| node.text());
        panic!("{why}: {label:?} is not on screen: {texts:?}");
    }
}

/// Write the window as `<name>.png` when `MYOS_UI_SNAPSHOT` is set.
fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

fn diet_nav() -> Nav {
    let mut nav = Nav::default();
    nav.open_diet();
    nav
}

/// A tall phone, so the controls under a long day or sheet are on screen
/// without scrolling.
fn phone(harness: &Harness, nav: Nav) -> TestingRunner {
    let mut environment = support::phone(1.);
    // Sheets settle at once instead of rising.
    environment.reduced_motion = true;
    support::window(harness, nav, environment, (390., 1600.))
}

fn press_last(test: &mut TestingRunner, label: &str) {
    let at = test.query(&find::text(label)).all().last().map_or_else(
        || panic!("{label:?} is on screen"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

fn logged(harness: &Harness) -> Vec<myos_app::diet::LoggedMeal> {
    let Screen::Ready(view) = harness.core.diet().day_view(today()) else {
        return Vec::new();
    };
    view.rows
        .into_iter()
        .filter_map(|row| match row {
            MealRow::Logged(meal) => Some(meal),
            MealRow::Planned(_) => None,
        })
        .collect()
}

#[test]
fn a_quick_meal_is_logged_and_counts_as_an_estimate() {
    let harness = start("diet-quick", Seed::Diet, Theme::Dark);
    let before = logged(&harness).len();
    let mut test = phone(&harness, diet_nav());
    press(&mut test, "Log another meal");
    expect(&test, "How much did you eat?", "quick logging by default");
    press(&mut test, "Done");
    expect(
        &test,
        "Choose how much protein it had.",
        "the protein level is asked for",
    );
    press(&mut test, "Large");
    press(&mut test, "Plenty");
    snap(&mut test, "flow-meal-quick");
    press(&mut test, "Done");
    let meals = logged(&harness);
    assert_eq!(meals.len(), before + 1, "one meal more");
    let quick = meals
        .iter()
        .find(|meal| meal.estimated)
        .expect("the quick meal");
    assert!(matches!(
        quick.meal.content,
        MealContent::Quick {
            size: myos_core::diet::PortionSize::Large,
            protein: ProteinLevel::High
        }
    ));
    let Screen::Ready(view) = harness.core.diet().day_view(today()) else {
        panic!("a day");
    };
    assert!(view.totals.estimated, "the day's total is an estimate now");
    expect(&test, "Nutrition", "back on the day");
}

#[test]
fn a_detailed_meal_is_logged_by_searching_with_its_portion() {
    let harness = start("diet-detailed", Seed::FirstDay, Theme::Dark);
    let mut test = phone(&harness, diet_nav());
    // The empty day offers both ways to log.
    expect(&test, "No meals logged", "expected");
    press(&mut test, "Detailed");
    press(&mut test, "Search foods");
    test.write_text("huevo");
    settle(&mut test);
    press(&mut test, "Huevo entero");
    // Pressing a food asks how much; cancelling adds nothing.
    expect(&test, "Add to the meal", "the amount sheet");
    snap(&mut test, "flow-food-amount");
    press(&mut test, "Cancel");
    expect(&test, "Huevo entero", "back on the results");
    assert!(!shows(&test, "This meal"), "nothing was added");
    press(&mut test, "Huevo entero");
    press(&mut test, "1");
    test.write_text("2");
    test.press_key(freya::prelude::Key::Named(freya::prelude::NamedKey::Enter));
    settle(&mut test);
    press(&mut test, "Add to the meal");
    expect(&test, "IN THIS MEAL", "the search ended and the meal shows");
    expect(&test, "2 u. \u{b7} 143 kcal", "two eggs");
    // Logging from a photo shows as coming and does nothing when pressed.
    expect(&test, "Photo \u{b7} soon", "the third way, not offered yet");
    press(&mut test, "Photo \u{b7} soon");
    expect(&test, "2 u. \u{b7} 143 kcal", "still the detailed meal");
    snap(&mut test, "flow-meal-detailed");
    press(&mut test, "Done");
    let meals = logged(&harness);
    let MealContent::Detailed(items) = &meals.first().expect("the meal").meal.content else {
        panic!("a detailed meal");
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Huevo entero");
    assert_eq!(items[0].portion.as_deref(), Some("unidad"));
    assert_eq!(items[0].grams_mg, 100_000);
    assert_eq!(meals[0].kcal, Some(143));
}

#[test]
fn a_food_in_the_meal_changes_or_leaves_from_its_sheet() {
    let harness = start("diet-change", Seed::FirstDay, Theme::Dark);
    let mut draft = MealDraft::new(today(), 17 * 60, MealMode::Detailed);
    draft.add(
        harness
            .core
            .diet()
            .choice(&support::food(support::EGG))
            .expect("read")
            .expect("food"),
    );
    let mut nav = diet_nav();
    nav.log_meal(draft);
    let mut test = phone(&harness, nav);
    press(&mut test, "Huevo entero");
    press(&mut test, "Grams");
    press(&mut test, "150 g");
    press(&mut test, "Cancel");
    assert!(!shows(&test, "150 g \u{b7} 215 kcal"), "cancelled");
    press(&mut test, "Huevo entero");
    press(&mut test, "Grams");
    press(&mut test, "150 g");
    press(&mut test, "Save changes");
    expect(&test, "150 g \u{b7} 215 kcal", "the new amount");
    press(&mut test, "Huevo entero");
    press(&mut test, "Remove food");
    assert!(!shows(&test, "IN THIS MEAL"), "the meal is empty again");
}

#[test]
fn the_food_search_stays_while_its_results_scroll() {
    let harness = start("diet-search-fixed", Seed::Diet, Theme::Dark);
    let mut nav = diet_nav();
    nav.log_meal(MealDraft::new(today(), 17 * 60, MealMode::Detailed));
    let mut test = support::window(&harness, nav, support::phone(1.), (360., 480.));
    settle(&mut test);
    let place = |test: &TestingRunner| {
        test.query(&find::text("Search foods"))
            .all()
            .first()
            .map(|node| node.layout().area)
    };
    let before = place(&test).expect("the search is on screen");
    for _ in 0..4 {
        test.scroll_at((180., 400.), (0., -300.));
        settle(&mut test);
    }
    snap(&mut test, "scrolled-meal-search");
    assert_eq!(place(&test), Some(before));
}

fn meal_with_sheet(sheet: Sheet) -> Nav {
    let mut nav = diet_nav();
    nav.log_meal(MealDraft::new(today(), 17 * 60, MealMode::Detailed));
    nav.open(sheet);
    nav
}

#[test]
fn a_scanned_product_is_found_and_added() {
    let harness = start("diet-scan", Seed::FirstDay, Theme::Dark);
    harness.attach_food_facts();
    harness
        .recorder
        .queue_scan(ScanOutcome::Code(support::PRODUCT_BARCODE.into()));
    let mut test = phone(&harness, meal_with_sheet(Sheet::Barcode));
    press(&mut test, "Scan barcode");
    assert!(
        harness
            .recorder
            .calls()
            .iter()
            .any(|call| matches!(call, Recorded::Scanned(ScanKind::Product, _))),
        "the camera scanner was asked for a product"
    );
    test.wait_until(Duration::from_secs(2), |test| shows(test, "Found"));
    expect(&test, "Yogur griego natural", "expected");
    snap(&mut test, "flow-barcode-found");
    press(&mut test, "Choose the amount");
    expect(&test, "Yogur griego natural", "how much of it");
    press(&mut test, "Add to the meal");
    expect(&test, "IN THIS MEAL", "in the meal");
    press(&mut test, "Done");
    let meals = logged(&harness);
    let MealContent::Detailed(items) = &meals.first().expect("the meal").meal.content else {
        panic!("a detailed meal");
    };
    assert_eq!(
        items[0].food,
        FoodRef::OpenFoodFacts(support::PRODUCT_BARCODE.into())
    );
    assert_eq!(items[0].brand.as_deref(), Some("La Serenísima"));
}

#[test]
fn an_unknown_barcode_becomes_a_food_of_the_user() {
    let harness = start("diet-unknown", Seed::FirstDay, Theme::Dark);
    harness.attach_food_facts();
    harness
        .recorder
        .queue_scan(ScanOutcome::Code("7790001000024".into()));
    let mut test = phone(&harness, meal_with_sheet(Sheet::Barcode));
    press(&mut test, "Scan barcode");
    test.wait_until(Duration::from_secs(2), |test| {
        shows(test, "We don't know this product")
    });
    snap(&mut test, "flow-barcode-not-found");
    press(&mut test, "Create food");
    expect(&test, "Copy the label: values per 100 g.", "expected");
    press(&mut test, "Save food");
    expect(&test, "Give the food a name.", "a name is required");
    press(&mut test, "e.g. Cereal bar");
    test.write_text("Barra de cereal");
    settle(&mut test);
    press(&mut test, "as on the label, e.g. 410");
    test.write_text("410");
    settle(&mut test);
    press(&mut test, "Save food");
    assert_eq!(
        own(&harness, "7790001000024"),
        "Barra de cereal",
        "the food was created with its barcode"
    );
    press(&mut test, "Add to the meal");
    expect(&test, "IN THIS MEAL", "added to the meal");
    expect(&test, "Barra de cereal", "with its name");
}

/// The name of the user's food with `barcode`.
fn own(harness: &Harness, barcode: &str) -> String {
    match harness.core.diet().barcode(barcode).expect("lookup") {
        myos_app::diet::BarcodeLookup::Own(choice) => choice.name,
        other => panic!("not one of the user's foods: {other:?}"),
    }
}

#[test]
fn the_scanner_refusals_and_no_products_are_explained() {
    let harness = start("diet-refused", Seed::FirstDay, Theme::Dark);
    harness.recorder.queue_scan(ScanOutcome::PermissionDenied);
    let mut test = phone(&harness, meal_with_sheet(Sheet::Barcode));
    press(&mut test, "Scan barcode");
    test.wait_until(Duration::from_secs(2), |test| {
        shows(
            test,
            "Myos can't use the camera. Allow it in the system settings, or type the number.",
        )
    });
    snap(&mut test, "flow-barcode-denied");
    // No products file for the region: typed codes still find own foods.
    press(&mut test, "8 to 14 digits under the bars");
    test.write_text("7790001000017");
    settle(&mut test);
    press(&mut test, "Look up");
    expect(&test, "No products for your region yet", "expected");
    snap(&mut test, "flow-barcode-no-products");

    // A desktop has no camera scanner: typing is offered instead.
    let desk = start("diet-desk-scan", Seed::FirstDay, Theme::Dark);
    desk.recorder.without_scanner();
    let test = phone(&desk, meal_with_sheet(Sheet::Barcode));
    assert!(!shows(&test, "Scan barcode"));
    assert!(shows(
        &test,
        "No camera scanner on this device: type the number under the bars."
    ));
}

#[test]
fn a_weigh_in_saves_a_tape_measurement_with_it() {
    let harness = start("diet-weigh", Seed::FirstDay, Theme::Dark);
    let mut nav = Nav::default();
    nav.select(myos_ui::nav::Tab::Me);
    nav.open(Sheet::WeighIn);
    let mut test = phone(&harness, nav);
    // The weigh-in sheet's chip, over Yo's own "Waist".
    press_last(&mut test, "Waist");
    expect(&test, "WAIST", "the waist stepper");
    snap(&mut test, "flow-weigh-in-measurement");
    press(&mut test, "Save");
    let Screen::Ready(summary) = harness.core.body().summary() else {
        panic!("measurements saved");
    };
    assert_eq!(
        summary.latest(MeasurementKind::Weight).map(|m| m.value),
        Some(70_000)
    );
    let waist = summary.latest(MeasurementKind::Waist).expect("waist");
    assert_eq!(waist.value, 850);
    assert_eq!(waist.method, myos_core::body::MeasurementMethod::Tape);
}

#[test]
fn a_scanned_qr_code_opens_the_routine_link() {
    let harness = start("diet-qr", Seed::Trained, Theme::Dark);
    harness.recorder.queue_scan(ScanOutcome::Code(
        "https://myos.example/r/AAAAAAAAAAAAAAAAAAAAAA".into(),
    ));
    let mut nav = Nav::default();
    nav.open_routines();
    nav.open(Sheet::RoutineLink);
    let mut test = phone(&harness, nav);
    press(&mut test, "Scan QR code");
    assert!(
        harness
            .recorder
            .calls()
            .iter()
            .any(|call| matches!(call, Recorded::Scanned(ScanKind::Qr, _))),
        "the camera scanner was asked for a QR code"
    );
    // The link opens on Hoy: the shared routine's screen, offline here.
    test.wait_until(Duration::from_secs(2), |test| shows(test, "Shared routine"));
    snap(&mut test, "flow-qr-link");
    expect(&test, "Shared routine", "the shared routine's screen");
    assert!(!shows(&test, "Open a routine link"), "the sheet closed");
}

#[test]
fn back_asks_before_a_meal_with_unsaved_foods_is_lost() {
    use freya::prelude::{Key, NamedKey};
    let harness = start("diet-discard", Seed::FirstDay, Theme::Dark);
    harness.attach_food_facts();
    harness
        .recorder
        .queue_scan(ScanOutcome::Code(support::PRODUCT_BARCODE.into()));
    let mut test = phone(&harness, meal_with_sheet(Sheet::Barcode));
    press(&mut test, "Scan barcode");
    test.wait_until(Duration::from_secs(2), |test| shows(test, "Found"));
    press(&mut test, "Choose the amount");
    press(&mut test, "Add to the meal");
    expect(&test, "Yogur griego natural", "in the meal");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    expect(&test, "Discard this meal?", "back asks first");
    snap(&mut test, "flow-meal-discard");
    press(&mut test, "Keep logging");
    expect(&test, "Yogur griego natural", "still logging");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    press(&mut test, "Discard");
    assert!(!shows(&test, "Yogur griego natural"), "left the meal");
    assert!(logged(&harness).is_empty(), "nothing was saved");
}

/// The top edge of the first node showing `label`.
fn top_of(test: &TestingRunner, label: &str) -> f32 {
    test.query(&find::text(label)).all().first().map_or_else(
        || panic!("{label:?} is on screen"),
        |node| node.layout().area.min_y(),
    )
}

#[test]
fn the_desktop_meal_card_saves_right_after_its_total() {
    let harness = start("diet-desk-save", Seed::FirstDay, Theme::Dark);
    let mut environment = support::desktop();
    environment.reduced_motion = true;
    let mut test = support::window(&harness, diet_nav(), environment, (1440., 1400.));
    settle(&mut test);
    press(&mut test, "Detailed");
    press(&mut test, "Search foods");
    test.write_text("huevo");
    settle(&mut test);
    press(&mut test, "Huevo entero");
    press(&mut test, "Add to the meal");
    let save = test
        .find_many(|node, _| node.text())
        .into_iter()
        .find(|text: &String| text.starts_with("Save ") && text != "Save as a frequent meal")
        .expect("the meal card's save button");
    let total = top_of(&test, "This meal");
    let saving = top_of(&test, &save);
    let frequent = top_of(&test, "Save as a frequent meal");
    assert!(
        total < saving && saving < frequent,
        "DB4: the total, then {save:?}, then the rest ({total} < {saving} < {frequent})"
    );
    assert_eq!(
        test.query(&find::text(&save)).count(),
        1,
        "one save button, after the total"
    );
    snap(&mut test, "flow-meal-desk-save");
    press(&mut test, &save);
    assert_eq!(logged(&harness).len(), 1, "the meal is saved");
}

#[test]
fn the_own_plan_is_planned_by_weekday_with_a_free_saturday() {
    use myos_core::nutrition::{DayKind, WeekSchedule};
    let harness = start("diet-weekdays", Seed::DietOwn, Theme::Dark);
    let mut nav = diet_nav();
    nav.push(myos_ui::nav::Route::NutritionPlan);
    nav.push(myos_ui::nav::Route::NutritionPlanEditor);
    let mut test = phone(&harness, nav);
    press(&mut test, "By weekday");
    // Saturday's "Free day" is the sixth.
    let saturday = test
        .query(&find::text("Free day"))
        .all()
        .get(5)
        .map(freya_testing::TestingNode::center)
        .expect("seven weekdays");
    test.click_at(saturday);
    settle(&mut test);
    snap(&mut test, "flow-plan-weekdays");
    press(&mut test, "Save");
    let view = harness
        .core
        .diet()
        .plan_view()
        .data()
        .cloned()
        .expect("the plan was saved");
    let mut week = [Some(DayKind::Any); 7];
    week[5] = None;
    assert_eq!(view.stored.content.schedule, Some(WeekSchedule(week)));
}
