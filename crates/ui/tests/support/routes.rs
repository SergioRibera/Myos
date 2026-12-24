//! The screens a layout check walks through, by name.

use freya_testing::TestingRunner;
use myos_core::muscle::Muscle;
use myos_core::profile::Theme;
use myos_ui::nav::{LibraryPurpose, MealDraft, MealMode, Nav, Route, Section, Sheet, Tab};

use super::cut::cut_texts;
use super::{Harness, Seed, exercise};

/// Phone sizes: the smallest Android width, and a common one.
pub const PHONES: [(f32, f32); 2] = [(320., 640.), (360., 740.)];

pub fn settle(test: &mut TestingRunner) {
    test.sync_and_update();
    test.poll_n(std::time::Duration::from_millis(16), 20);
    test.sync_and_update();
}

/// The screens over the trained weeks, by name.
pub fn trained(harness: &Harness) -> Vec<(&'static str, Route)> {
    let week = harness
        .core
        .training()
        .history(myos_core::volume::DaySpan::iso_week(super::today()));
    let mut screens = vec![
        ("muscle", Route::Muscle(Muscle::Chest)),
        ("missing", Route::Missing),
        ("exercise", Route::Exercise(exercise(super::RDL))),
        ("library", Route::Library(LibraryPurpose::Browse)),
        (
            "library-picking",
            Route::Library(LibraryPurpose::AddToSession(None)),
        ),
        ("history", Route::History),
        ("routines", Route::Routines),
        ("routine-editor", Route::RoutineEditor(None)),
        ("plan", Route::Plan),
        ("event", Route::Event(None)),
        ("projection", Route::Projection),
        ("cycle", Route::Cycle),
        ("import", Route::Import),
        ("settings", Route::Settings(None)),
    ];
    if let myos_app::Screen::Ready(cards) = week
        && let Some(card) = cards.first()
    {
        screens.push(("session", Route::Session(card.id, card.day)));
    }
    for (name, section) in [
        ("settings-account", Section::Account),
        ("settings-appearance", Section::Appearance),
        ("settings-units", Section::Units),
        ("settings-goal", Section::Goal),
        ("settings-body", Section::Body),
        ("settings-equipment", Section::Equipment),
        ("settings-ranges", Section::Ranges),
        ("settings-cycle", Section::Cycle),
        ("settings-export", Section::Export),
        ("settings-about", Section::About),
    ] {
        screens.push((name, Route::Settings(Some(section))));
    }
    screens
}

/// The screens over a followed nutrition plan.
pub fn eating() -> Vec<(&'static str, Route)> {
    vec![
        ("diet", Route::Diet(None)),
        ("nutrition-plan", Route::NutritionPlan),
        ("nutrition-editor", Route::NutritionPlanEditor),
    ]
}

/// The roots of the tabs, by name.
pub fn tabs() -> Vec<(&'static str, Nav)> {
    [
        ("tab-today", Tab::Today),
        ("tab-map", Tab::Map),
        ("tab-progress", Tab::Progress),
        ("tab-me", Tab::Me),
    ]
    .into_iter()
    .map(|(name, tab)| {
        let mut nav = Nav::default();
        nav.select(tab);
        (name, nav)
    })
    .collect()
}

/// An exercise's guide over the list it is chosen from.
pub fn guide() -> Nav {
    let mut nav = at(&Route::Library(LibraryPurpose::AddToSession(None)));
    nav.open(Sheet::Guide(exercise(super::RDL), None));
    nav
}

/// A detailed meal with foods, and the sheet of one of them.
pub fn meal(harness: &Harness) -> Vec<(&'static str, Nav)> {
    let mut draft = MealDraft::new(super::today(), 17 * 60, MealMode::Detailed);
    for food in [super::EGG, super::TOAST] {
        let choice = harness.core.diet().choice(&super::food(food));
        draft.add(choice.expect("read").expect("food"));
    }
    let item = draft.items[0].clone();
    let mut nav = at(&Route::Diet(None));
    nav.log_meal(draft);
    let mut amount = nav.clone();
    amount.open(Sheet::FoodAmount(Box::new(item)));
    vec![("meal", nav), ("food-amount", amount)]
}

pub fn at(route: &Route) -> Nav {
    let mut nav = Nav::default();
    if matches!(route, Route::RoutineEditor(_)) {
        nav.push(Route::Routines);
    }
    nav.push(route.clone());
    nav
}

pub fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = super::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

/// Fails with every text of `language` that is cut on a phone of `size` at
/// text `scale`.
pub fn no_text_is_cut(language: &str, size: (f32, f32), scale: f32) {
    super::interface_language(language);
    let run = format!("cut-{language}-{}-{scale}", size.0);
    let weeks = super::start(&run, Seed::Trained, Theme::Dark);
    let plan = super::start(&format!("{run}-diet"), Seed::Diet, Theme::Dark);
    let screens = trained(&weeks)
        .into_iter()
        .map(|(name, route)| (&weeks, name, at(&route)))
        .chain(tabs().into_iter().map(|(name, nav)| (&weeks, name, nav)))
        .chain([(&weeks, "guide", guide())])
        .chain(
            eating()
                .into_iter()
                .map(|(name, route)| (&plan, name, at(&route))),
        )
        .chain(
            meal(&plan)
                .into_iter()
                .map(|(name, nav)| (&plan, name, nav)),
        );
    let mut cut = Vec::new();
    for (harness, name, nav) in screens {
        let mut test = super::window(harness, nav, super::phone(scale), size);
        settle(&mut test);
        let label = format!("{name}-{language}-{}-{scale}", size.0);
        snap(&mut test, &label);
        cut.extend(
            cut_texts(&test)
                .into_iter()
                .map(|text| format!("{label}: {text}")),
        );
    }
    assert!(cut.is_empty(), "{} cut:\n{}", cut.len(), cut.join("\n"));
}
