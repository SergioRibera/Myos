//! Every screen and sheet, and which one a route shows.

pub mod answer;
pub mod calibration;
pub mod check_in;
pub mod common;
pub mod cycle;
pub mod day_load;
pub mod diet;
mod diet_desk;
pub mod exercise;
pub mod first_use;
pub mod food_amount;
pub mod health;
pub mod import;
pub mod library;
pub mod link;
pub mod live;
pub mod load_entry;
pub mod map;
pub mod me;
pub mod meal;
pub mod movement;
pub mod muscle;
pub mod nutrition_plan;
pub mod onboarding;
pub mod plan;
pub mod plan_event;
pub mod pro;
pub mod professionals;
pub mod progress;
pub mod projection;
pub mod push;
pub mod reauth;
pub mod register;
pub mod report;
pub mod routine_editor;
pub mod routine_share;
pub mod routines;
pub mod search;
pub mod settings;
pub mod settings_account;
pub mod settings_general;
pub mod settings_training;
pub mod sign_in;
pub mod starter;
pub mod strava;
pub mod suggestion;
pub mod summary;
pub mod technique;
pub mod today;
pub mod today_focus;
pub mod why;

use freya::prelude::*;

use crate::nav::{Route, Sheet, Tab};

/// The root screen of a tab.
#[must_use]
pub fn tab_root(tab: Tab) -> Element {
    match tab {
        Tab::Today => today::Today.into_element(),
        Tab::Map => map::MapScreen.into_element(),
        Tab::Progress => progress::Progress.into_element(),
        Tab::Me => me::Me.into_element(),
    }
}

/// The screen of a pushed route.
#[must_use]
pub fn route(route: &Route) -> Element {
    match route {
        Route::Muscle(muscle) => muscle::MuscleScreen(*muscle).into_element(),
        Route::Missing => map::Missing.into_element(),
        Route::Exercise(id) => exercise::ExerciseScreen(*id).into_element(),
        Route::Library(purpose) => library::Library(*purpose).into_element(),
        Route::History => progress::History.into_element(),
        Route::Session(id, day) => progress::SessionDetail(*id, *day).into_element(),
        Route::Live => live::Live.into_element(),
        Route::Summary(id, day) => summary::Summary(*id, *day).into_element(),
        Route::Link(kind, token) => link::LinkScreen(*kind, token.clone()).into_element(),
        Route::Routines => routines::RoutinesScreen.into_element(),
        Route::RoutineEditor(routine) => routine_editor::RoutineEditor(*routine).into_element(),
        Route::RoutineShare(routine) => routine_share::ShareScreen(*routine).into_element(),
        Route::Plan => plan::PlanScreen.into_element(),
        // Keyed: another event or exercise starts with a fresh form.
        Route::Event(id) => rect()
            .width(Size::fill())
            .height(Size::fill())
            .key(id.map_or_else(String::new, |id| id.uuid().to_string()))
            .child(plan_event::EventScreen(*id))
            .into_element(),
        // Keyed: another day reads its own day.
        Route::Diet(day) => rect()
            .width(Size::fill())
            .height(Size::fill())
            .key(day.map_or_else(String::new, |day| day.to_string()))
            .child(diet::DietScreen(*day))
            .into_element(),
        Route::Meal => meal::MealEditor { inline: false }.into_element(),
        Route::NutritionPlan => nutrition_plan::NutritionPlanScreen.into_element(),
        Route::NutritionPlanEditor => nutrition_plan::PlanEditor.into_element(),
        Route::Projection => projection::ProjectionScreen.into_element(),
        Route::Settings(section) => settings::SettingsScreen(*section).into_element(),
        Route::Cycle => cycle::CycleScreen.into_element(),
        Route::CheckIns => check_in::CheckInsScreen.into_element(),
        Route::Import => import::ImportScreen.into_element(),
        Route::Report(id) => report::ReportScreen(*id).into_element(),
        Route::Calibration(id) => rect()
            .width(Size::fill())
            .height(Size::fill())
            .key(id.uuid().to_string())
            .child(calibration::CalibrationScreen(*id))
            .into_element(),
    }
}

/// A sheet over the current screen.
#[must_use]
pub fn sheet(sheet: &Sheet) -> Element {
    match sheet {
        Sheet::Register => register::Register.into_element(),
        Sheet::Why(id) => why::Why(*id).into_element(),
        Sheet::SignIn => sign_in::SignIn.into_element(),
        Sheet::WeighIn => me::WeighIn.into_element(),
        Sheet::Technique(id) => technique::TechniqueSheet(*id).into_element(),
        Sheet::Guide(id, _) => technique::GuideSheet(*id).into_element(),
        Sheet::Starter => starter::StarterSheet.into_element(),
        Sheet::RoutineActions(id) => routines::RoutineActions(*id).into_element(),
        Sheet::RoutineItem(id) => routine_editor::ItemSheet(*id).into_element(),
        Sheet::RoutineDay(id) => routine_editor::DaySheet(*id).into_element(),
        Sheet::RoutineLink => routines::LinkSheet.into_element(),
        Sheet::PlanActions => plan::PlanActions.into_element(),
        Sheet::Phase(id) => plan::PhaseSheet(*id).into_element(),
        Sheet::TaperWhy => plan::TaperWhy.into_element(),
        // Keyed: another day starts from its own answers.
        Sheet::CheckIn(day) => rect()
            .width(Size::fill())
            .height(Size::fill())
            .key(day.to_string())
            .child(check_in::CheckInSheet(*day))
            .into_element(),
        Sheet::DietDay(day) => diet::DayPicker(*day).into_element(),
        Sheet::Barcode => meal::BarcodeSheet.into_element(),
        Sheet::CustomFood(barcode) => meal::CustomFoodSheet(barcode.clone()).into_element(),
        Sheet::FoodAmount(item) => {
            food_amount::FoodAmountSheet(item.as_ref().clone()).into_element()
        }
        Sheet::MealTime => meal::MealTimeSheet.into_element(),
        Sheet::WeightGoal => projection::WeightGoalSheet.into_element(),
        Sheet::Reminder(id) => settings_general::ReminderSheet(*id).into_element(),
        Sheet::Range(muscle) => settings_training::RangeSheet(*muscle).into_element(),
        Sheet::NewEquipment => settings_training::NewEquipmentSheet.into_element(),
        Sheet::Code => professionals::CodeSheet.into_element(),
        Sheet::LinkEmail => settings_account::LinkEmailSheet.into_element(),
        // Keyed: another day or period starts from its own record.
        Sheet::CycleDay(day) => rect()
            .width(Size::fill())
            .height(Size::fill())
            .key(day.to_string())
            .child(cycle::CycleDaySheet(*day))
            .into_element(),
        Sheet::Period(start) => rect()
            .width(Size::fill())
            .height(Size::fill())
            .key(start.map_or_else(String::new, |day| day.to_string()))
            .child(cycle::PeriodSheet(*start))
            .into_element(),
        Sheet::CycleContext => cycle::CycleContextSheet.into_element(),
        Sheet::Snooze(id) => answer::SnoozeSheet(*id).into_element(),
        Sheet::NotApplicable(id) => answer::NotApplicableSheet(*id).into_element(),
        Sheet::ImportMatch(name) => import::ImportMatchSheet(name.clone()).into_element(),
        Sheet::Density => settings_general::DensitySheet.into_element(),
        Sheet::Shortcuts => search::ShortcutsSheet.into_element(),
        Sheet::Search => search::SearchSheet.into_element(),
        Sheet::AddToRoutine(id) => exercise::AddToRoutineSheet(*id).into_element(),
    }
}
