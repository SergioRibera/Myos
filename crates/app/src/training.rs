//! Training: the home body map, logging a session (gym mode), history,
//! exercise detail and routines.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use jiff::civil::Date;
use myos_core::analysis::Analysis;
use myos_core::exercise::{Exercise, ExerciseId, ExerciseLookup};
use myos_core::muscle::Muscle;
use myos_core::records::Record;
use myos_core::routine::{
    FollowMode, RoutineContent, RoutineId, RoutineItem, RoutineItemId, RoutineVersionId,
};
use myos_core::session::{SessionId, SessionOrigin, SetId, SetRecord};
use myos_core::strength::OneRepMax;
use myos_core::volume::{DaySpan, VolumeReport};
use myos_store::{RoutineSummary, SessionDraft, Store, StoredRoutine};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// Days of history read for "last session" on the home screen.
const RECENT_DAYS: i64 = 90;

/// An exercise with its display name (the catalog's, in the app
/// language; `None` for an exercise this device does not know).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedExercise {
    /// Id.
    pub id: ExerciseId,
    /// Name.
    pub name: Option<String>,
}

/// How a muscle's weekly volume stands against its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeStatus {
    /// No range (no goal set).
    NoRange,
    /// Below the minimum. In a week still running it is progress, not a
    /// deficit: the UI shows a deficit only when `week_complete`.
    Below,
    /// Within the range.
    Within,
    /// Above the upper bound (excess).
    Above,
}

/// One muscle on the body map.
#[derive(Debug, Clone, PartialEq)]
pub struct MuscleLoad {
    /// Which.
    pub muscle: Muscle,
    /// Weekly volume, set equivalents (mean of both sides).
    pub volume: f64,
    /// Part of `volume` that is an estimate (cardio, swimming): "≈".
    pub estimated: f64,
    /// Left and right volume, for asymmetry views.
    pub sides: (f64, f64),
    /// Range in set equivalents: minimum, target, upper.
    pub range: Option<(f64, f64, f64)>,
    /// Status against the range.
    pub status: RangeStatus,
}

/// A logged session in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCard {
    /// Id.
    pub id: SessionId,
    /// Day on the user's clock.
    pub day: Date,
    /// Start.
    pub started_at: jiff::Timestamp,
    /// Sets logged.
    pub sets: u32,
    /// Exercises, in the order first logged.
    pub exercises: Vec<NamedExercise>,
}

/// The home screen.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeView {
    /// The ISO week shown.
    pub week: DaySpan,
    /// The week has ended (deficits are final).
    pub week_complete: bool,
    /// The body map, in [`Muscle::ALL`] order.
    pub muscles: Vec<MuscleLoad>,
    /// Sets counted this week.
    pub counted_sets: u32,
    /// Sets this week whose load is an estimate.
    pub estimated_sets: u32,
    /// Sessions logged this week.
    pub sessions_this_week: u32,
    /// The latest session in the last 90 days.
    pub last_session: Option<SessionCard>,
    /// Suggestions waiting for an answer.
    pub open_suggestions: u32,
    /// What the screen should point out, in display order.
    pub notices: Vec<HomeNotice>,
}

/// Something the home screen points out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HomeNotice {
    /// The catalog is not installed: nothing maps to muscles yet.
    NoCatalog,
    /// No goal is set: there are no ranges to compare with.
    NoGoal,
    /// Nothing logged in the last 90 days: invite a first (or comeback)
    /// session.
    NothingRecent,
}

/// One exercise's sets in a session.
#[derive(Debug, Clone, PartialEq)]
pub struct ExerciseSets {
    /// The exercise.
    pub exercise: NamedExercise,
    /// Its sets, in logging order.
    pub sets: Vec<(SetId, SetRecord)>,
    /// Best estimated 1RM before (for load hints), if known.
    pub best: Option<OneRepMax>,
}

/// A routine day being followed in a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedDay {
    /// Routine version followed.
    pub version: RoutineVersionId,
    /// Day index in the routine.
    pub day: usize,
    /// The day's name.
    pub name: String,
    /// Items with the sets done today.
    pub items: Vec<PlannedItem>,
}

/// A routine item and its progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedItem {
    /// The item (sets, reps, effort, load target).
    pub item: RoutineItem,
    /// The exercise's name.
    pub name: Option<String>,
    /// Sets logged for it today.
    pub done: u16,
}

/// A session being logged or reviewed.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionView {
    /// The session.
    pub card: SessionCard,
    /// Sets grouped by exercise.
    pub groups: Vec<ExerciseSets>,
    /// Records set in this session.
    pub records: Vec<Record>,
    /// The routine day being followed, if any.
    pub plan: Option<PlannedDay>,
}

/// An exercise's detail screen.
#[derive(Debug, Clone, PartialEq)]
pub struct ExerciseDetail {
    /// Name.
    pub exercise: NamedExercise,
    /// How the engine sees it (muscles, equipment), when known.
    pub definition: Option<Exercise>,
    /// Best estimated 1RM.
    pub best: Option<OneRepMax>,
    /// Current personal records.
    pub records: Vec<Record>,
    /// Every record over time, for the progress chart.
    pub progress: Vec<Record>,
    /// Alternatives with the user's equipment.
    pub substitutes: Vec<NamedExercise>,
}

/// A routine with names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineView {
    /// The routine.
    pub routine: StoredRoutine,
    /// Names of its exercises.
    pub names: HashMap<ExerciseId, String>,
}

/// Training use cases.
#[derive(Debug)]
pub struct Training<B> {
    core: Arc<Core<B>>,
}

fn named(names: &HashMap<ExerciseId, String>, id: ExerciseId) -> NamedExercise {
    NamedExercise {
        id,
        name: names.get(&id).cloned(),
    }
}

pub(crate) fn card(
    session: &myos_core::session::Session,
    names: &HashMap<ExerciseId, String>,
) -> SessionCard {
    let mut seen = Vec::new();
    for set in &session.sets {
        if !seen.contains(&set.exercise) {
            seen.push(set.exercise);
        }
    }
    SessionCard {
        id: session.id,
        day: session.day,
        started_at: session.started_at,
        sets: u32::try_from(session.sets.len()).unwrap_or(u32::MAX),
        exercises: seen.into_iter().map(|id| named(names, id)).collect(),
    }
}

/// Body map rows from a week's volume and its analysis.
pub(crate) fn muscle_loads(report: Option<&VolumeReport>, analysis: &Analysis) -> Vec<MuscleLoad> {
    Muscle::ALL
        .into_iter()
        .map(|muscle| {
            let (volume, estimated, sides) = report.map_or((0.0, 0.0, (0.0, 0.0)), |report| {
                let side = report.volume.get(muscle);
                (
                    side.total().get(),
                    report.estimated.get(muscle).total().get(),
                    (side.left.get(), side.right.get()),
                )
            });
            let range = analysis
                .ranges
                .iter()
                .find(|resolved| resolved.muscle == muscle)
                .map(|resolved| {
                    (
                        resolved.range.min().get(),
                        resolved.range.target().get(),
                        resolved.range.upper().get(),
                    )
                });
            let status = match range {
                None => RangeStatus::NoRange,
                Some((min, _, _)) if volume < min => RangeStatus::Below,
                Some((_, _, upper)) if volume > upper => RangeStatus::Above,
                Some(_) => RangeStatus::Within,
            };
            MuscleLoad {
                muscle,
                volume,
                estimated,
                sides,
                range,
                status,
            }
        })
        .collect()
}

impl<B: Backend> Training<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    fn names(
        &self,
        store: &Store,
        ids: &[ExerciseId],
    ) -> Result<HashMap<ExerciseId, String>, myos_store::Error> {
        store.exercise_names(ids, &self.core.language())
    }

    fn refresh_derived(&self) -> Result<myos_store::catalog::Catalog, AppError> {
        self.core.refresh_derived()
    }

    /// The home screen: this week's body map, last session, suggestions.
    #[must_use]
    pub fn home(&self) -> Screen<HomeView> {
        Screen::from_result(self.home_inner())
    }

    fn home_inner(&self) -> Result<HomeView, AppError> {
        let catalog = self.refresh_derived()?;
        let today = self.core.clock().today();
        let now = self.core.clock().now();
        self.core.db.read("read home", |store| {
            let analysis = store.analyze_week(today, today, &catalog)?;
            let report = store.cached_week(today)?;
            let week = DaySpan::iso_week(today);
            let recent_first = today
                .checked_sub(jiff::Span::new().days(RECENT_DAYS))
                .unwrap_or(today);
            let recent = DaySpan::new(recent_first, today).unwrap_or(week);
            let sessions = store.sessions_in(recent)?.sessions;
            let this_week = sessions
                .iter()
                .filter(|session| session.day >= week.first())
                .count();
            let last = sessions.iter().max_by_key(|session| session.started_at);
            let ids: Vec<ExerciseId> = last
                .map(|session| session.sets.iter().map(|set| set.exercise).collect())
                .unwrap_or_default();
            let names = self.names(store, &ids)?;
            let open = store.open_suggestions(now, today)?.len();
            Ok(HomeView {
                week,
                week_complete: analysis.complete,
                muscles: muscle_loads(report.as_ref(), &analysis),
                counted_sets: report.as_ref().map_or(0, |report| report.counted_sets),
                estimated_sets: report.as_ref().map_or(0, |report| report.estimated_sets),
                sessions_this_week: u32::try_from(this_week).unwrap_or(u32::MAX),
                last_session: last.map(|session| card(session, &names)),
                open_suggestions: u32::try_from(open).unwrap_or(u32::MAX),
                notices: [
                    (catalog.is_empty(), HomeNotice::NoCatalog),
                    (analysis.goal.is_none(), HomeNotice::NoGoal),
                    (sessions.is_empty(), HomeNotice::NothingRecent),
                ]
                .into_iter()
                .filter_map(|(shown, notice)| shown.then_some(notice))
                .collect(),
            })
        })
    }

    /// Sessions of `span`, newest first.
    #[must_use]
    pub fn history(&self, span: DaySpan) -> Screen<Vec<SessionCard>> {
        let result = self.core.db.read("read history", |store| {
            let mut sessions = store.sessions_in(span)?.sessions;
            sessions.sort_by_key(|session| std::cmp::Reverse(session.started_at));
            let ids: Vec<ExerciseId> = sessions
                .iter()
                .flat_map(|session| session.sets.iter().map(|set| set.exercise))
                .collect();
            let names = self.names(store, &ids)?;
            Ok(sessions
                .iter()
                .map(|session| card(session, &names))
                .collect())
        });
        Screen::from_result_or_empty(result, |sessions: &Vec<SessionCard>| {
            sessions.is_empty().then_some(Empty::NothingInPeriod)
        })
    }

    /// Start a session now; with `plan`, following that routine day.
    pub fn start_session(&self, plan: Option<RoutineVersionId>) -> Result<SessionId, AppError> {
        let clock = self.core.clock();
        let draft = SessionDraft {
            started_at: clock.now(),
            day: clock.today(),
            tz_offset_min: clock.offset_min(),
            origin: if plan.is_some() {
                SessionOrigin::Routine
            } else {
                SessionOrigin::Manual
            },
        };
        self.core.db.write("start session", |store| match plan {
            Some(version) => store.start_routine_session(draft, version),
            None => store.start_session(draft),
        })
    }

    /// Log a set; `item` ties it to the routine item it fulfils.
    pub fn log_set(
        &self,
        session: SessionId,
        set: &SetRecord,
        item: Option<RoutineItemId>,
    ) -> Result<SetId, AppError> {
        self.core.db.write("log set", |store| match item {
            Some(item) => store.log_routine_set(session, set, item),
            None => store.log_set(session, set),
        })
    }

    /// Correct a set.
    pub fn update_set(&self, set: SetId, record: &SetRecord) -> Result<(), AppError> {
        self.core
            .db
            .write("edit set", |store| store.update_set(set, record))
    }

    /// Delete a set.
    pub fn delete_set(&self, set: SetId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete set", |store| store.delete_set(set))
    }

    /// Finish a session now.
    pub fn end_session(&self, session: SessionId) -> Result<(), AppError> {
        let now = self.core.clock().now();
        self.core
            .db
            .write("end session", |store| store.end_session(session, now))
    }

    /// Delete a session and its sets.
    pub fn delete_session(&self, session: SessionId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete session", |store| store.delete_session(session))
    }

    /// A session with its sets grouped by exercise; with `plan`, the
    /// routine day followed and what is left of it.
    #[must_use]
    pub fn session(
        &self,
        session: SessionId,
        day: Date,
        plan: Option<(RoutineVersionId, usize)>,
    ) -> Screen<SessionView> {
        if let Err(error) = self.refresh_derived() {
            return Screen::Failed(error.user_error());
        }
        Screen::from_result(self.core.db.read("read session", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            let stored = store.sets_of(session)?.sets;
            let found = store
                .sessions_in(span)?
                .sessions
                .into_iter()
                .find(|candidate| candidate.id == session)
                .ok_or(myos_store::Error::NotFound("session"))?;
            let mut ids: Vec<ExerciseId> = stored.iter().map(|set| set.record.exercise).collect();
            let plan_content = match plan {
                Some((version, _)) => Some(store.routine_version(version)?),
                None => None,
            };
            if let Some(content) = &plan_content {
                ids.extend(content.items().map(|item| item.exercise));
            }
            let names = self.names(store, &ids)?;
            let mut groups: Vec<ExerciseSets> = Vec::new();
            for set in stored {
                let exercise = set.record.exercise;
                match groups
                    .iter_mut()
                    .find(|group| group.exercise.id == exercise)
                {
                    Some(group) => group.sets.push((set.id, set.record)),
                    None => groups.push(ExerciseSets {
                        exercise: named(&names, exercise),
                        sets: vec![(set.id, set.record)],
                        best: store.best_one_rep_max(exercise)?,
                    }),
                }
            }
            let planned = match (plan, plan_content) {
                (Some((version, day)), Some(content)) => {
                    let done = store.routine_sets_done(version, span)?;
                    planned_day(&content, version, day, &names, &done)
                }
                _ => None,
            };
            Ok(SessionView {
                card: card(&found, &names),
                groups,
                records: store.records_of_session(session)?,
                plan: planned,
            })
        }))
    }

    /// An exercise's detail.
    #[must_use]
    pub fn exercise(&self, id: ExerciseId) -> Screen<ExerciseDetail> {
        let catalog = match self.refresh_derived() {
            Ok(catalog) => catalog,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        let today = self.core.clock().today();
        Screen::from_result(self.core.db.read("read exercise", |store| {
            let definition = catalog.exercise(id).cloned();
            let equipment = store.default_equipment()?;
            let substitutes = match &definition {
                Some(original) => store
                    .substitutes_for(original, equipment, catalog.active(), today, 5)?
                    .into_iter()
                    .map(|candidate| candidate.exercise)
                    .collect(),
                None => Vec::new(),
            };
            let mut ids = substitutes.clone();
            ids.push(id);
            let names = self.names(store, &ids)?;
            Ok(ExerciseDetail {
                exercise: named(&names, id),
                definition,
                best: store.best_one_rep_max(id)?,
                records: store.personal_records(id)?,
                progress: store.record_progress(id)?,
                substitutes: substitutes
                    .into_iter()
                    .map(|id| named(&names, id))
                    .collect(),
            })
        }))
    }

    /// The user's routines, by name.
    #[must_use]
    pub fn routines(&self) -> Screen<Vec<RoutineSummary>> {
        let result = self.core.db.read("read routines", Store::routines);
        Screen::from_result_or_empty(result, |routines: &Vec<RoutineSummary>| {
            routines.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// One routine with exercise names.
    #[must_use]
    pub fn routine(&self, id: RoutineId) -> Screen<RoutineView> {
        Screen::from_result(self.core.db.read("read routine", |store| {
            let routine = store.routine(id)?;
            let ids: Vec<ExerciseId> = routine.content.items().map(|item| item.exercise).collect();
            let names = self.names(store, &ids)?;
            Ok(RoutineView { routine, names })
        }))
    }

    /// Create a routine.
    pub fn create_routine(
        &self,
        name: &str,
        content: &RoutineContent,
    ) -> Result<RoutineId, AppError> {
        self.core.db.write("create routine", |store| {
            store.create_routine(name, content)
        })
    }

    /// Save a routine's next version.
    pub fn save_routine(
        &self,
        id: RoutineId,
        content: &RoutineContent,
    ) -> Result<RoutineVersionId, AppError> {
        self.core.db.write("save routine", |store| {
            store.save_routine_version(id, content)
        })
    }

    /// Rename a routine.
    pub fn rename_routine(&self, id: RoutineId, name: &str) -> Result<(), AppError> {
        self.core
            .db
            .write("rename routine", |store| store.rename_routine(id, name))
    }

    /// Duplicate a routine as the user's own.
    pub fn duplicate_routine(&self, id: RoutineId, name: &str) -> Result<RoutineId, AppError> {
        self.core.db.write("copy routine", |store| {
            store.copy_routine(id, FollowMode::Own, name)
        })
    }

    /// Delete a routine.
    pub fn delete_routine(&self, id: RoutineId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete routine", |store| store.delete_routine(id))
    }
}

fn planned_day(
    content: &RoutineContent,
    version: RoutineVersionId,
    day: usize,
    names: &HashMap<ExerciseId, String>,
    done: &BTreeMap<RoutineItemId, u16>,
) -> Option<PlannedDay> {
    let routine_day = content.days.get(day)?;
    Some(PlannedDay {
        version,
        day,
        name: routine_day.name.clone(),
        items: routine_day
            .blocks
            .iter()
            .flat_map(|block| &block.items)
            .map(|item| PlannedItem {
                item: item.clone(),
                name: names.get(&item.exercise).cloned(),
                done: done.get(&item.id).copied().unwrap_or(0),
            })
            .collect(),
    })
}
