//! Every screen and sheet, and which one a route shows.

pub mod common;
pub mod exercise;
pub mod library;
pub mod link;
pub mod live;
pub mod map;
pub mod me;
pub mod muscle;
pub mod onboarding;
pub mod progress;
pub mod register;
pub mod routine_editor;
pub mod routine_share;
pub mod routines;
pub mod sign_in;
pub mod starter;
pub mod suggestion;
pub mod summary;
pub mod technique;
pub mod today;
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
        Sheet::Appearance => me::Appearance.into_element(),
        Sheet::Technique(id) => technique::TechniqueSheet(*id).into_element(),
        Sheet::Starter => starter::StarterSheet.into_element(),
        Sheet::RoutineActions(id) => routines::RoutineActions(*id).into_element(),
        Sheet::RoutineItem(id) => routine_editor::ItemSheet(*id).into_element(),
        Sheet::RoutineDay(id) => routine_editor::DaySheet(*id).into_element(),
        Sheet::RoutineLink => routines::LinkSheet.into_element(),
    }
}
