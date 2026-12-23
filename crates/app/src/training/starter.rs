//! The starter routine of the first day (E1 "Para empezar"): a preview
//! built from the goal, level, training habits and default equipment, saved
//! once as an ordinary routine.

use std::collections::HashMap;

use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, ExerciseId};
use myos_core::profile::{Goal, Level};
use myos_core::plan::PhaseKind;
use myos_core::ranges::age_on;
use myos_core::routine::{RoutineContent, RoutineId, RoutineVersionId};
use myos_core::starter::{
    Stage, StarterDay, StarterError, StarterInputs, StarterModel, StarterPlan, routine_minutes,
};
use myos_core::volume::DaySpan;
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
    /// Whether it is the short one of the first sessions.
    pub easing: bool,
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
    /// Its current content (days, exercises, targets).
    pub content: RoutineContent,
    /// Names of its exercises in the interface language.
    pub names: HashMap<ExerciseId, String>,
    /// Average session length, minutes [estimate].
    pub minutes: u16,
    /// The routine that suits the user now, when it is not this one and
    /// the user never edited this one.
    pub update: Option<StarterOffer>,
}

/// Days back whose sessions count for the user's stage.
const STAGE_DAYS: i64 = 56;

/// Whether `content` asks for exactly what `plan` does (ids and names
/// aside).
fn same_work(content: &RoutineContent, plan: &StarterPlan) -> bool {
    let days = |content: &RoutineContent| -> Vec<Vec<_>> {
        content
            .days
            .iter()
            .map(|day| {
                day.blocks
                    .iter()
                    .flat_map(|block| &block.items)
                    .map(|item| {
                        (
                            item.exercise,
                            item.sets,
                            item.reps,
                            item.rest,
                            item.effort,
                            item.load.is_some(),
                            item.note.is_some(),
                        )
                    })
                    .collect()
            })
            .collect()
    };
    days(content) == days(&plan.content(|_| String::new()))
}

/// Whether `content` is what the generator makes for `inputs` in some
/// version and stage: a routine the user never edited.
fn is_generated(content: &RoutineContent, inputs: &StarterInputs, catalog: &[&Exercise]) -> bool {
    [StarterModel::V1, StarterModel::V2]
        .into_iter()
        .flat_map(|model| {
            [Stage::Easing, Stage::Building, Stage::Usual]
                .into_iter()
                .map(move |stage| (model, stage))
        })
        .any(|(model, stage)| {
            model
                .plan(&StarterInputs { stage, ..*inputs }, catalog.iter().copied())
                .is_ok_and(|plan| same_work(content, &plan))
        })
}

impl StarterCreated {
    /// Exercises of the longest day.
    #[must_use]
    pub fn exercises_per_session(&self) -> usize {
        self.content
            .days
            .iter()
            .map(|day| day.blocks.iter().map(|block| block.items.len()).sum())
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
                    let update = match inputs(store, today)? {
                        Some(inputs) if !catalog.is_empty() => {
                            let active: Vec<&Exercise> = catalog.active().collect();
                            // The first save is always the generator's.
                            let untouched = stored.number == 1
                                || is_generated(&stored.content, &inputs, &active);
                            match StarterModel::default().plan(&inputs, active) {
                                Ok(plan) if untouched && !same_work(&stored.content, &plan) => {
                                    Some(self.offer(store, plan, &inputs)?)
                                }
                                Ok(_) | Err(StarterError::NoExercises) => None,
                            }
                        }
                        _ => None,
                    };
                    return Ok(Some(StarterView::Created(StarterCreated {
                        routine,
                        name: stored.name.clone(),
                        version: stored.version,
                        minutes: routine_minutes(&stored.content),
                        content: stored.content.clone(),
                        names,
                        update,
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
                Ok(plan) => Ok(Some(StarterView::Offer(self.offer(store, plan, &inputs)?))),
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

    fn offer(
        &self,
        store: &Store,
        plan: StarterPlan,
        inputs: &StarterInputs,
    ) -> Result<StarterOffer, myos_store::Error> {
        let ids: Vec<ExerciseId> = plan
            .days
            .iter()
            .flat_map(|day| day.items.iter().map(|item| item.exercise))
            .collect();
        Ok(StarterOffer {
            names: self.names(store, &ids)?,
            plan,
            goal: inputs.goal,
            level: inputs.level,
            easing: inputs.stage == Stage::Easing,
            equipment: inputs.equipment,
        })
    }

    /// Save the routine that suits the user now as the starter routine's
    /// next version, renamed `name`. The previous version stays in its
    /// history and in the sessions that followed it.
    ///
    /// # Errors
    ///
    /// No starter routine, no goal or no exercise that fits, or the write.
    pub fn update_starter(
        &self,
        name: &str,
        day_name: &dyn Fn(&StarterDay) -> String,
    ) -> Result<RoutineId, AppError> {
        let catalog = self.refresh_derived()?;
        let today = self.core.clock().today();
        self.core.db.write("update starter routine", |store| {
            let StarterRoutine::Live(routine) = store.starter_routine()? else {
                return Err(myos_store::Error::NotFound("starter routine"));
            };
            let inputs = inputs(store, today)?.ok_or(myos_store::Error::NotFound("goal"))?;
            let plan = StarterModel::default()
                .plan(&inputs, catalog.active())
                .map_err(|_| myos_store::Error::NotFound("starter exercises"))?;
            let stored = store.routine(routine)?;
            if !same_work(&stored.content, &plan) {
                store.save_routine_version(routine, &plan.content(day_name))?;
            }
            if stored.name != name {
                store.rename_routine(routine, name)?;
            }
            Ok(routine)
        })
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
    let first = today
        .checked_sub(jiff::Span::new().days(STAGE_DAYS))
        .map_err(|_| myos_store::Error::OutOfRange("day"))?;
    let span = DaySpan::new(first, today).ok_or(myos_store::Error::OutOfRange("span"))?;
    let sessions = store
        .sessions_in(span)?
        .sessions
        .iter()
        .filter(|session| !session.sets.is_empty())
        .count();
    let calibrating = crate::plan::phase_on(store, today)?.0.kind == PhaseKind::Calibration;
    Ok(Some(StarterInputs {
        goal: goal.goal,
        level: goal.level,
        habits: preferences.habits,
        equipment: store.default_equipment()?,
        age: age_on(profile.birth_year, today),
        stage: Stage::of(goal.level, calibrating, sessions),
    }))
}
