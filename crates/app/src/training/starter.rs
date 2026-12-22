//! The starter routine of the first day (E1 "Para empezar"): a preview
//! built from the goal, level, training habits and default equipment, saved
//! once as an ordinary routine.

use std::collections::HashMap;

use myos_core::equipment::EquipmentSet;
use myos_core::exercise::ExerciseId;
use myos_core::profile::{Goal, Level};
use myos_core::ranges::age_on;
use myos_core::routine::{RoutineId, RoutineVersionId};
use myos_core::starter::{
    StarterDay, StarterError, StarterInputs, StarterModel, StarterPlan, routine_minutes,
};
use myos_store::{StarterRoutine, Store};

use super::Training;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// What the first day offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StarterView {
    /// Not made yet: the plan to preview and save.
    Offer(StarterOffer),
    /// Made: the saved routine.
    Created(StarterCreated),
    /// Made and deleted by the user: not offered again.
    Dismissed,
    /// No exercise of the catalog fits the equipment and kinds trained.
    NothingFits,
}

/// A starter routine before it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarterOffer {
    /// The plan.
    pub plan: StarterPlan,
    /// Goal it was built for.
    pub goal: Goal,
    /// Level it was built for.
    pub level: Level,
    /// Equipment it was built for; `None` when the user did not say.
    pub equipment: Option<EquipmentSet>,
    /// Names of its exercises in the interface language.
    pub names: HashMap<ExerciseId, String>,
}

/// The saved starter routine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarterCreated {
    /// The routine.
    pub routine: RoutineId,
    /// Its name.
    pub name: String,
    /// Its current version (what a session follows).
    pub version: RoutineVersionId,
    /// Days: name and exercises, in order.
    pub days: Vec<(String, Vec<ExerciseId>)>,
    /// Names of its exercises in the interface language.
    pub names: HashMap<ExerciseId, String>,
    /// Average session length, minutes [estimate].
    pub minutes: u16,
}

impl StarterCreated {
    /// Exercises of the longest day.
    #[must_use]
    pub fn exercises_per_session(&self) -> usize {
        self.days
            .iter()
            .map(|(_, exercises)| exercises.len())
            .max()
            .unwrap_or(0)
    }
}

impl<B: Backend> Training<B> {
    /// The starter routine: offered, saved, dismissed or impossible. Empty
    /// without a catalog or a goal.
    #[must_use]
    pub fn starter(&self) -> Screen<StarterView> {
        let catalog = match self.refresh_derived() {
            Ok(catalog) => catalog,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        let today = self.core.clock().today();
        let result = self.core.db.read("read starter routine", |store| {
            match store.starter_routine()? {
                StarterRoutine::Live(routine) => {
                    let stored = store.routine(routine)?;
                    let ids: Vec<ExerciseId> =
                        stored.content.items().map(|item| item.exercise).collect();
                    let names = self.names(store, &ids)?;
                    return Ok(Some(StarterView::Created(StarterCreated {
                        routine,
                        name: stored.name.clone(),
                        version: stored.version,
                        minutes: routine_minutes(&stored.content),
                        days: stored
                            .content
                            .days
                            .iter()
                            .map(|day| {
                                (
                                    day.name.clone(),
                                    day.blocks
                                        .iter()
                                        .flat_map(|block| &block.items)
                                        .map(|item| item.exercise)
                                        .collect(),
                                )
                            })
                            .collect(),
                        names,
                    })));
                }
                StarterRoutine::Deleted => return Ok(Some(StarterView::Dismissed)),
                StarterRoutine::Absent => {}
            }
            if catalog.is_empty() {
                return Ok(None);
            }
            let Some(inputs) = inputs(store, today)? else {
                return Ok(None);
            };
            match StarterModel::default().plan(&inputs, catalog.active()) {
                Ok(plan) => {
                    let ids: Vec<ExerciseId> = plan
                        .days
                        .iter()
                        .flat_map(|day| day.items.iter().map(|item| item.exercise))
                        .collect();
                    let names = self.names(store, &ids)?;
                    Ok(Some(StarterView::Offer(StarterOffer {
                        plan,
                        goal: inputs.goal,
                        level: inputs.level,
                        equipment: inputs.equipment,
                        names,
                    })))
                }
                Err(StarterError::NoExercises) => Ok(Some(StarterView::NothingFits)),
            }
        });
        match result {
            Ok(Some(view)) => Screen::Ready(view),
            Ok(None) if catalog.is_empty() => Screen::Empty(Empty::NoCatalog),
            Ok(None) => Screen::Empty(Empty::NoGoal),
            Err(error) => Screen::Failed(error.user_error()),
        }
    }

    /// Save the starter routine as `name`, each day named by `day_name`.
    /// Once per user: a routine already made (here or on another device)
    /// is returned as it is.
    ///
    /// # Errors
    ///
    /// No catalog, no goal or no exercise that fits ([`AppError`] from the
    /// store's not-found), a starter routine the user deleted, or the
    /// write.
    pub fn create_starter(
        &self,
        name: &str,
        day_name: &dyn Fn(&StarterDay) -> String,
    ) -> Result<RoutineId, AppError> {
        let catalog = self.refresh_derived()?;
        let today = self.core.clock().today();
        self.core.db.write("create starter routine", |store| {
            if let StarterRoutine::Live(routine) = store.starter_routine()? {
                return Ok(routine);
            }
            let inputs = inputs(store, today)?.ok_or(myos_store::Error::NotFound("goal"))?;
            let plan = StarterModel::default()
                .plan(&inputs, catalog.active())
                .map_err(|_| myos_store::Error::NotFound("starter exercises"))?;
            store.create_starter_routine(name, &plan.content(day_name))
        })
    }
}

/// What the plan is built from; `None` without a goal.
fn inputs(
    store: &Store,
    today: jiff::civil::Date,
) -> Result<Option<StarterInputs>, myos_store::Error> {
    let Some(goal) = store.goal_on(today)? else {
        return Ok(None);
    };
    let preferences = store.preferences()?;
    let profile = store.profile()?;
    Ok(Some(StarterInputs {
        goal: goal.goal,
        level: goal.level,
        habits: preferences.habits,
        equipment: store.default_equipment()?,
        age: age_on(profile.birth_year, today),
    }))
}
