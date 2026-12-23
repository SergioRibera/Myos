//! Training: the home body map, logging a session (gym mode), history,
//! exercise detail and routines.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use jiff::civil::Date;
use myos_core::analysis::Analysis;
use myos_core::exercise::{Exercise, ExerciseId, ExerciseLookup};
use myos_core::load::SetEquivalents;
use myos_core::muscle::{Muscle, MuscleGroup, MuscleRole};
use myos_core::records::Record;
use myos_core::routine::{
    BlockKind, FollowMode, RoutineContent, RoutineDayId, RoutineId, RoutineItem, RoutineItemId,
    RoutineVersionId,
};
use myos_core::session::{Feeling, SessionId, SessionOrigin, SetId, SetRecord};
use myos_core::strength::OneRepMax;
use myos_core::volume::{DaySpan, VolumeReport};
use myos_store::{RoutineSummary, SessionDraft, Store, StoredRoutine};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

mod routines;
mod starter;

pub use routines::{
    ActiveRoutine, DayHead, ExerciseHead, RoutineCard, RoutineOrigin, RoutinesView,
};
pub use starter::{StarterCreated, StarterOffer, StarterView};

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

/// One week of D1's stacked chart: set equivalents per
/// [`MuscleGroup`] (`myos_core::muscle`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupWeek {
    /// The user's week.
    pub week: DaySpan,
    /// Push muscles.
    pub push: f64,
    /// Pull muscles.
    pub pull: f64,
    /// Legs.
    pub legs: f64,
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
    /// How the session felt, once answered.
    pub feeling: Option<Feeling>,
}

/// The home screen.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeView {
    /// The week shown (the user's).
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
    /// The day's id.
    pub day_id: RoutineDayId,
    /// Days in the routine.
    pub days: usize,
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
    /// Superset it belongs to (1, 2, … in the day's order), when its block
    /// pairs it with other exercises.
    pub superset: Option<u16>,
    /// Rest after each set: the item's, else its block's.
    pub rest: Option<std::time::Duration>,
    /// Sets the routine asks for when the session asks for fewer (a deload,
    /// a taper or a lighter day: `item.sets` holds the reduced count).
    pub full_sets: Option<u16>,
}

/// How much of a planned item was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemProgress {
    /// No set.
    Untouched,
    /// Some of its sets.
    Partial,
    /// Every planned set.
    Finished,
}

impl PlannedItem {
    /// How much of it was done.
    #[must_use]
    pub const fn progress(&self) -> ItemProgress {
        if self.done == 0 {
            ItemProgress::Untouched
        } else if self.done < self.item.sets {
            ItemProgress::Partial
        } else {
            ItemProgress::Finished
        }
    }
}

impl PlannedDay {
    /// Sets planned over the day.
    #[must_use]
    pub fn planned_sets(&self) -> u32 {
        self.items
            .iter()
            .map(|item| u32::from(item.item.sets))
            .sum()
    }

    /// Planned sets done (extra sets on one item do not count for
    /// another).
    #[must_use]
    pub fn done_sets(&self) -> u32 {
        self.items
            .iter()
            .map(|item| u32::from(item.done.min(item.item.sets)))
            .sum()
    }

    /// Items with every planned set done.
    #[must_use]
    pub fn finished_items(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.progress() == ItemProgress::Finished)
            .count()
    }

    /// The item a set of `exercise` fulfils next: the first of its items
    /// with sets left, else its last item.
    #[must_use]
    pub fn item_for(&self, exercise: ExerciseId) -> Option<&PlannedItem> {
        let mut of_exercise = self
            .items
            .iter()
            .filter(|planned| planned.item.exercise == exercise);
        let first = of_exercise
            .clone()
            .find(|planned| planned.done < planned.item.sets);
        first.or_else(|| of_exercise.next_back())
    }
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

/// How an exercise is done, for its "Cómo se hace" tab and the technique
/// sheet of the live session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Technique {
    /// The installed catalog predates step-by-step instructions, or none is
    /// installed: an update brings them.
    CatalogWithoutSteps,
    /// The catalog has no steps for this exercise (the user's own exercises
    /// included).
    NoSteps,
    /// Steps in order, in the interface language or, when it has none for
    /// this exercise, in English.
    Steps {
        /// What to do, step by step.
        steps: Vec<myos_store::catalog::Step>,
        /// The steps are the English ones: the interface language has none.
        in_english: bool,
    },
}

impl Technique {
    fn of(instructions: Option<myos_store::catalog::Instructions>, language: &str) -> Self {
        match instructions {
            None => Self::CatalogWithoutSteps,
            Some(instructions) if instructions.steps.is_empty() => Self::NoSteps,
            Some(instructions) => Self::Steps {
                in_english: instructions.lang != language,
                steps: instructions.steps,
            },
        }
    }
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
    /// How it is done.
    pub technique: Technique,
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
    feelings: &HashMap<SessionId, Feeling>,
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
        feeling: feelings.get(&session.id).copied(),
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
            let week = store.week_of(today)?;
            let recent_first = today
                .checked_sub(jiff::Span::new().days(RECENT_DAYS))
                .unwrap_or(today);
            let recent = DaySpan::new(recent_first, today).unwrap_or(week);
            let read = store.sessions_in(recent)?;
            let sessions = read.sessions;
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
                last_session: last.map(|session| card(session, &names, &read.feelings)),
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
            let read = store.sessions_in(span)?;
            let mut sessions = read.sessions;
            sessions.sort_by_key(|session| std::cmp::Reverse(session.started_at));
            let ids: Vec<ExerciseId> = sessions
                .iter()
                .flat_map(|session| session.sets.iter().map(|set| set.exercise))
                .collect();
            let names = self.names(store, &ids)?;
            Ok(sessions
                .iter()
                .map(|session| card(session, &names, &read.feelings))
                .collect())
        });
        Screen::from_result_or_empty(result, |sessions: &Vec<SessionCard>| {
            sessions.is_empty().then_some(Empty::NothingInPeriod)
        })
    }

    /// Start a session now.
    pub fn start_session(&self) -> Result<SessionId, AppError> {
        let draft = self.draft(SessionOrigin::Manual);
        let id = self
            .core
            .db
            .write("start session", |store| store.start_session(draft))?;
        self.session_changed();
        Ok(id)
    }

    /// A session started or ended: gym mode keeps notifications quiet while
    /// one is logged, so they are scheduled again. A failure leaves the
    /// previous schedule and is only logged: the session itself stands.
    fn session_changed(&self) {
        if let Err(err) = crate::reminders::Reminders::new(Arc::clone(&self.core)).reschedule() {
            log::warn!("notifications not rescheduled: {err}");
        }
    }

    /// Start a session now that follows `day` of routine `version` (from
    /// the routine list, the starter card, Hoy or a professional's
    /// routine): its items are planned in order with their targets, and
    /// sets logged against them count toward the routine.
    pub fn start_routine_day(
        &self,
        version: RoutineVersionId,
        day: RoutineDayId,
    ) -> Result<SessionId, AppError> {
        let draft = self.draft(SessionOrigin::Routine);
        let id = self.core.db.write("start routine day", |store| {
            let content = store.routine_version(version)?;
            if content.day_index(day).is_none() {
                return Err(myos_store::Error::NotFound("routine day"));
            }
            store.start_routine_session(draft, version, Some(day))
        })?;
        self.session_changed();
        Ok(id)
    }

    fn draft(&self, origin: SessionOrigin) -> SessionDraft {
        let clock = self.core.clock();
        SessionDraft {
            started_at: clock.now(),
            day: clock.today(),
            tz_offset_min: clock.offset_min(),
            origin,
        }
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
            .write("end session", |store| store.end_session(session, now))?;
        self.session_changed();
        Ok(())
    }

    /// Record how a session felt (the summary's "¿Cómo te sentiste?");
    /// `None` clears the answer. Synced; kept as history, no model reads it.
    pub fn set_feeling(
        &self,
        session: SessionId,
        feeling: Option<Feeling>,
    ) -> Result<(), AppError> {
        self.core.db.write("save how the session felt", |store| {
            store.set_session_feeling(session, feeling)
        })?;
        crate::reminders::Reminders::new(Arc::clone(&self.core))
            .feeling_changed(session, feeling.is_some());
        Ok(())
    }

    /// Delete a session and its sets.
    pub fn delete_session(&self, session: SessionId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete session", |store| store.delete_session(session))?;
        crate::reminders::Reminders::new(Arc::clone(&self.core)).feeling_changed(session, true);
        self.session_changed();
        Ok(())
    }

    /// A session with its sets grouped by exercise and, when it follows a
    /// routine day, that day and what is left of it.
    #[must_use]
    pub fn session(&self, session: SessionId, day: Date) -> Screen<SessionView> {
        if let Err(error) = self.refresh_derived() {
            return Screen::Failed(error.user_error());
        }
        let today = self.core.clock().today();
        let choices = match crate::day_load::Choices::read(self.core.platform.settings.as_ref()) {
            Ok(choices) => choices,
            Err(error) => return Screen::Failed(AppError::from(error).user_error()),
        };
        Screen::from_result(self.core.db.read("read session", |store| {
            let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
            let stored = store.sets_of(session)?.sets;
            let read = store.sessions_in(span)?;
            let found = read
                .sessions
                .iter()
                .find(|candidate| candidate.id == session)
                .ok_or(myos_store::Error::NotFound("session"))?;
            let mut ids: Vec<ExerciseId> = stored.iter().map(|set| set.record.exercise).collect();
            let plan = store.session_routine(session)?;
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
                (Some((version, Some(day_id))), Some(content)) => {
                    let done = store.routine_sets_done(version, span)?;
                    let share = crate::plan::session_share(store, &choices, day, today)?;
                    content.day_index(day_id).and_then(|index| {
                        planned_day(&content, version, index, &names, &done).map(|mut plan| {
                            if let Some(volume) = share {
                                for planned in &mut plan.items {
                                    let sets =
                                        myos_core::plan::reduced_sets(planned.item.sets, volume);
                                    if sets != planned.item.sets {
                                        planned.full_sets = Some(planned.item.sets);
                                        planned.item.sets = sets;
                                    }
                                }
                            }
                            plan
                        })
                    })
                }
                _ => None,
            };
            Ok(SessionView {
                card: card(found, &names, &read.feelings),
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
            let language = self.core.language();
            let technique = Technique::of(store.exercise_steps(id, &language)?, &language);
            Ok(ExerciseDetail {
                technique,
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

    /// Save the editor: a new routine, or for `routine` its name when it
    /// changed and its content as the next version when it changed.
    /// Content with [`RoutineContent::problems`] is refused.
    pub fn save_routine_edit(
        &self,
        routine: Option<RoutineId>,
        name: &str,
        content: &RoutineContent,
    ) -> Result<RoutineId, AppError> {
        if !content.problems(name).is_empty() {
            return Err(AppError::Invalid { field: "routine" });
        }
        let name = name.trim();
        let Some(id) = routine else {
            return self.create_routine(name, content);
        };
        self.core.db.write("save routine", |store| {
            let current = store.routine(id)?;
            if current.name != name {
                store.rename_routine(id, name)?;
            }
            if current.content != *content {
                store.save_routine_version(id, content)?;
            }
            Ok(id)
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

    /// Add `item` at the end of day `day` of `routine` as the routine's
    /// next version (DB3's "Agregar a rutina"). Refused for a routine
    /// whose new versions come from someone else (a professional's, or one
    /// followed from a link).
    pub fn add_to_routine(
        &self,
        routine: RoutineId,
        day: usize,
        item: myos_core::routine::RoutineItem,
    ) -> Result<RoutineVersionId, AppError> {
        let editable = self
            .core
            .db
            .read("read routines", myos_store::Store::routines)?
            .into_iter()
            .find(|summary| summary.id == routine)
            .is_some_and(|summary| {
                matches!(
                    RoutineOrigin::of(&summary),
                    RoutineOrigin::Own | RoutineOrigin::Saved { follows: false }
                )
            });
        if !editable {
            return Err(AppError::Invalid { field: "routine" });
        }
        self.core.db.write("add to routine", |store| {
            let mut content = store.routine(routine)?.content;
            let target = content
                .days
                .get_mut(day)
                .ok_or(myos_store::Error::NotFound("routine day"))?;
            target.blocks.push(myos_core::routine::RoutineBlock {
                items: vec![item],
                ..myos_core::routine::RoutineBlock::default()
            });
            store.save_routine_version(routine, &content)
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
    let mut superset = 0_u16;
    let mut items = Vec::new();
    for block in &routine_day.blocks {
        let group = (block.items.len() > 1 || block.kind != BlockKind::Single).then(|| {
            superset += 1;
            superset
        });
        items.extend(block.items.iter().map(|item| PlannedItem {
            item: item.clone(),
            name: names.get(&item.exercise).cloned(),
            done: done.get(&item.id).copied().unwrap_or(0),
            superset: group,
            rest: item.rest.or(block.rest),
            full_sets: None,
        }));
    }
    Some(PlannedDay {
        version,
        day,
        day_id: routine_day.id,
        days: content.days.len(),
        name: routine_day.name.clone(),
        items,
    })
}

/// How long a session without an end still counts as being logged.
const LIVE_WINDOW_HOURS: i64 = 12;
/// Weeks shown in a muscle's history.
const MUSCLE_WEEKS: i64 = 8;
/// Sessions searched back for an exercise's previous sets.
const PREVIOUS_DAYS: i64 = 180;

/// A session being logged now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveSessionView {
    /// The session.
    pub id: SessionId,
    /// Its training day.
    pub day: Date,
    /// Start.
    pub started_at: jiff::Timestamp,
    /// The routine version it follows.
    pub routine_version: Option<RoutineVersionId>,
    /// The day of that routine it follows.
    pub routine_day: Option<RoutineDayId>,
}

/// One exercise's part in a muscle's week.
#[derive(Debug, Clone, PartialEq)]
pub struct MuscleSource {
    /// The exercise.
    pub exercise: NamedExercise,
    /// Set equivalents it credited to the muscle (mean of both sides).
    pub volume: f64,
    /// Part of `volume` that is an estimate.
    pub estimated: f64,
}

/// A muscle's detail screen.
#[derive(Debug, Clone, PartialEq)]
pub struct MuscleDetail {
    /// This week.
    pub load: MuscleLoad,
    /// The week has ended (a deficit is final).
    pub week_complete: bool,
    /// Volume of the last weeks, oldest first, this week last.
    pub weeks: Vec<(DaySpan, f64)>,
    /// Exercises that loaded it this week, largest first.
    pub sources: Vec<MuscleSource>,
}

/// An exercise in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// Id and name.
    pub exercise: NamedExercise,
    /// Prime movers.
    pub primary: Vec<Muscle>,
    /// Assisting muscles.
    pub secondary: Vec<Muscle>,
    /// What it needs.
    pub equipment: myos_core::equipment::EquipmentSet,
    /// How it is measured.
    pub modality: myos_core::exercise::Modality,
    /// Level it suits.
    pub level: Option<myos_core::profile::Level>,
    /// Doable with the default equipment profile (always true without one).
    pub available: bool,
}

/// What the library lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryFilter {
    /// Text typed in the search field; empty lists everything.
    pub query: String,
    /// Exercises that train this muscle (primary or secondary).
    pub muscle: Option<Muscle>,
    /// Only exercises the default equipment profile allows.
    pub my_equipment: bool,
    /// Only exercises measured this way.
    pub modality: Option<myos_core::exercise::Modality>,
}

/// A muscle a session worked.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkedMuscle {
    /// The status its week is in now.
    pub load: MuscleLoad,
    /// Set equivalents the session added.
    pub added: f64,
    /// Whether an exercise of the session aims at it; otherwise it only
    /// helped.
    pub direct: bool,
}

/// What a finished (or reviewed) session did.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionSummary {
    /// The session with its sets.
    pub session: SessionView,
    /// Start and end (`None` while open).
    pub ended_at: Option<jiff::Timestamp>,
    /// The muscles it worked: the ones its exercises aim at first, then the
    /// ones that helped, each by the set equivalents added.
    pub muscles: Vec<WorkedMuscle>,
    /// Kilograms moved (load × reps of strength sets).
    pub tonnage_kg: f64,
    /// The session's records, the most notable first (an improvement over
    /// an earlier record before a first one, then loads before reps and
    /// session volume, then by how much it improved), each with the record
    /// it beat.
    pub records: Vec<RecordLine>,
}

/// A record of a session and the one it beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordLine {
    /// The new record.
    pub record: Record,
    /// The earlier record of the same kind, if any.
    pub previous: Option<Record>,
}

impl RecordLine {
    /// Improvement over the earlier record, thousandths (0 without one).
    /// Paces improve downward.
    #[must_use]
    pub const fn improvement_permille(&self) -> i64 {
        use myos_core::records::RecordKind as K;
        let Some(previous) = self.previous else {
            return 0;
        };
        if previous.value == 0 {
            return 0;
        }
        let gain = match self.record.key.kind {
            K::FastestPace => previous.value - self.record.value,
            K::OneRepMax
            | K::HeaviestForReps
            | K::MostRepsAtLoad
            | K::SessionVolume
            | K::MostReps
            | K::LongestHold
            | K::LongestDistance
            | K::LongestDuration => self.record.value - previous.value,
        };
        gain.saturating_mul(1_000) / previous.value.abs()
    }
}

/// How notable a kind of record is when several fall in one session.
const fn kind_rank(kind: myos_core::records::RecordKind) -> u8 {
    use myos_core::records::RecordKind as K;
    match kind {
        K::HeaviestForReps => 9,
        K::OneRepMax => 8,
        K::MostRepsAtLoad => 7,
        K::LongestDistance => 6,
        K::FastestPace => 5,
        K::LongestDuration => 4,
        K::LongestHold => 3,
        K::MostReps => 2,
        K::SessionVolume => 1,
    }
}

/// The session's records with what they beat, most notable first.
fn record_lines(store: &Store, records: &[Record]) -> Result<Vec<RecordLine>, myos_store::Error> {
    let mut progress: HashMap<ExerciseId, Vec<Record>> = HashMap::new();
    let mut lines = Vec::with_capacity(records.len());
    for record in records {
        let history = match progress.entry(record.key.exercise) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(store.record_progress(record.key.exercise)?)
            }
        };
        let previous = history
            .iter()
            .filter(|earlier| {
                earlier.key == record.key
                    && earlier.session != record.session
                    && earlier.day <= record.day
            })
            .max_by_key(|earlier| earlier.day)
            .copied();
        lines.push(RecordLine {
            record: *record,
            previous,
        });
    }
    lines.sort_by_key(|line| {
        std::cmp::Reverse((
            line.previous.is_some(),
            kind_rank(line.record.key.kind),
            line.improvement_permille(),
        ))
    });
    Ok(lines)
}

impl<B: Backend> Training<B> {
    /// The session being logged, if one started in the last hours and has
    /// no end.
    pub fn live_session(&self) -> Result<Option<LiveSessionView>, AppError> {
        let since = self
            .core
            .clock()
            .now()
            .checked_sub(jiff::SignedDuration::from_hours(LIVE_WINDOW_HOURS))
            .unwrap_or_else(|_| self.core.clock().now());
        self.core.db.read("read live session", |store| {
            Ok(store.live_session(since)?.map(|live| LiveSessionView {
                id: live.id,
                day: live.day,
                started_at: live.started_at,
                routine_version: live.routine_version,
                routine_day: live.routine_day,
            }))
        })
    }

    /// One muscle: this week against its range, the last weeks and the
    /// exercises behind it.
    #[must_use]
    pub fn muscle(&self, muscle: Muscle) -> Screen<MuscleDetail> {
        let catalog = match self.refresh_derived() {
            Ok(catalog) => catalog,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        let today = self.core.clock().today();
        Screen::from_result(self.core.db.read("read muscle", |store| {
            let analysis = store.analyze_week(today, today, &catalog)?;
            let report = store.cached_week(today)?;
            let load = muscle_loads(report.as_ref(), &analysis)
                .into_iter()
                .find(|load| load.muscle == muscle)
                .ok_or(myos_store::Error::NotFound("muscle"))?;
            let mut weeks = Vec::new();
            for back in (0..MUSCLE_WEEKS).rev() {
                let day = today
                    .checked_sub(jiff::Span::new().weeks(back))
                    .map_err(|_| myos_store::Error::OutOfRange("week"))?;
                let volume = store
                    .cached_week(day)?
                    .map_or(0.0, |week| week.volume.get(muscle).total().get());
                weeks.push((store.week_of(day)?, volume));
            }
            let parts = store.week_by_exercise(today, &catalog)?;
            let ids: Vec<ExerciseId> = parts.iter().map(|(id, _)| *id).collect();
            let names = self.names(store, &ids)?;
            let mut sources: Vec<MuscleSource> = parts
                .into_iter()
                .filter_map(|(id, part)| {
                    let volume = part.volume.get(muscle).total().get();
                    (volume > 0.0).then(|| MuscleSource {
                        exercise: named(&names, id),
                        volume,
                        estimated: part.estimated.get(muscle).total().get(),
                    })
                })
                .collect();
            sources.sort_by(|a, b| b.volume.total_cmp(&a.volume));
            Ok(MuscleDetail {
                load,
                week_complete: analysis.complete,
                weeks,
                sources,
            })
        }))
    }

    /// Set equivalents of each push / pull / legs group in each of the
    /// last `weeks` weeks (the user's), oldest first (D1's "Series por semana").
    #[must_use]
    pub fn group_weeks(&self, weeks: u8) -> Screen<Vec<GroupWeek>> {
        if let Err(error) = self.refresh_derived() {
            return Screen::Failed(error.user_error());
        }
        let today = self.core.clock().today();
        let result = self.core.db.read("read weekly groups", |store| {
            let mut out = Vec::new();
            for back in (0..i64::from(weeks)).rev() {
                let day = today
                    .checked_sub(jiff::Span::new().weeks(back))
                    .map_err(|_| myos_store::Error::OutOfRange("week"))?;
                let report = store.cached_week(day)?;
                let mut sets = [0.0; 3];
                for muscle in Muscle::ALL {
                    let Some(group) = MuscleGroup::of(muscle) else {
                        continue;
                    };
                    let volume = report
                        .as_ref()
                        .map_or(0.0, |week| week.volume.get(muscle).total().get());
                    if let Some(at) = MuscleGroup::ALL.iter().position(|item| *item == group)
                        && let Some(slot) = sets.get_mut(at)
                    {
                        *slot += volume;
                    }
                }
                out.push(GroupWeek {
                    week: store.week_of(day)?,
                    push: sets[0],
                    pull: sets[1],
                    legs: sets[2],
                });
            }
            Ok(out)
        });
        Screen::from_result_or_empty(result, |weeks: &Vec<GroupWeek>| {
            weeks
                .iter()
                .all(|week| week.push + week.pull + week.legs <= 0.0)
                .then_some(Empty::NothingInPeriod)
        })
    }

    /// The exercise library: catalog and custom exercises matching
    /// `filter`, by name.
    #[must_use]
    pub fn library(&self, filter: &LibraryFilter) -> Screen<Vec<LibraryEntry>> {
        let catalog = match self.refresh_derived() {
            Ok(catalog) => catalog,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        if catalog.is_empty() {
            return Screen::Empty(Empty::NoCatalog);
        }
        let language = self.core.language();
        let result = self.core.db.read("read library", |store| {
            let equipment = store.default_equipment()?;
            let query = filter.query.trim();
            let mut definitions: Vec<&myos_core::exercise::Exercise> = if query.is_empty() {
                catalog.active().collect()
            } else {
                store
                    .search_exercises(query, &language, LIBRARY_SEARCH_LIMIT)?
                    .into_iter()
                    .filter_map(|hit| catalog.exercise(hit.id))
                    .collect()
            };
            definitions.retain(|exercise| {
                let trains = filter.muscle.is_none_or(|muscle| {
                    exercise.targets.iter().any(|target| {
                        target.muscle == muscle
                            && target.role != myos_core::muscle::MuscleRole::Stabilizer
                    })
                });
                let fits = !filter.my_equipment
                    || equipment.is_none_or(|set| exercise.equipment.is_subset(set));
                let measured = filter
                    .modality
                    .is_none_or(|modality| exercise.modality == modality);
                trains && fits && measured
            });
            let ids: Vec<ExerciseId> = definitions.iter().map(|exercise| exercise.id).collect();
            let names = self.names(store, &ids)?;
            let mut entries: Vec<LibraryEntry> = definitions
                .into_iter()
                .map(|exercise| {
                    let role = |wanted| {
                        exercise
                            .targets
                            .iter()
                            .filter(|target| target.role == wanted)
                            .map(|target| target.muscle)
                            .collect()
                    };
                    LibraryEntry {
                        exercise: named(&names, exercise.id),
                        primary: role(myos_core::muscle::MuscleRole::Primary),
                        secondary: role(myos_core::muscle::MuscleRole::Secondary),
                        equipment: exercise.equipment,
                        modality: exercise.modality,
                        level: exercise.level,
                        available: equipment.is_none_or(|set| exercise.equipment.is_subset(set)),
                    }
                })
                .collect();
            if query.is_empty() {
                entries.sort_by(|a, b| a.exercise.name.cmp(&b.exercise.name));
            }
            Ok(entries)
        });
        Screen::from_result_or_empty(result, |entries: &Vec<LibraryEntry>| {
            entries.is_empty().then_some(Empty::NothingInPeriod)
        })
    }

    /// The sets of `exercise` in the latest session before `session`, for
    /// the "previous" column while logging.
    pub fn previous_sets(
        &self,
        exercise: ExerciseId,
        session: SessionId,
    ) -> Result<Vec<SetRecord>, AppError> {
        let today = self.core.clock().today();
        let first = today
            .checked_sub(jiff::Span::new().days(PREVIOUS_DAYS))
            .unwrap_or(today);
        let span = DaySpan::new(first, today).unwrap_or_else(|| DaySpan::iso_week(today));
        self.core.db.read("read previous sets", |store| {
            let sessions = store.sessions_in(span)?.sessions;
            Ok(sessions
                .iter()
                .rev()
                .filter(|candidate| candidate.id != session)
                .find(|candidate| candidate.sets.iter().any(|set| set.exercise == exercise))
                .map(|candidate| {
                    candidate
                        .sets
                        .iter()
                        .filter(|set| set.exercise == exercise)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default())
        })
    }

    /// A session's summary: what it added per muscle, its tonnage and
    /// records.
    #[must_use]
    pub fn summary(&self, session: SessionId, day: Date) -> Screen<SessionSummary> {
        let view = match self.session(session, day) {
            Screen::Ready(view) => view,
            Screen::Empty(empty) => return Screen::Empty(empty),
            Screen::Failed(error) => return Screen::Failed(error),
        };
        let catalog = match self.refresh_derived() {
            Ok(catalog) => catalog,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        let today = self.core.clock().today();
        Screen::from_result(self.core.db.read("read summary", |store| {
            let times = store.session_times(session)?;
            let part = store.session_volume(session, day, &catalog)?;
            let analysis = store.analyze_week(day, today, &catalog)?;
            let report = store.cached_week(day)?;
            let direct: std::collections::BTreeSet<Muscle> = view
                .groups
                .iter()
                .filter_map(|group| catalog.exercise(group.exercise.id))
                .flat_map(|exercise| &exercise.targets)
                .filter(|target| target.role == MuscleRole::Primary)
                .map(|target| target.muscle)
                .collect();
            let mut muscles: Vec<WorkedMuscle> = muscle_loads(report.as_ref(), &analysis)
                .into_iter()
                .filter_map(|load| {
                    let added = part.volume.get(load.muscle).total().get();
                    (added > 0.0).then_some(WorkedMuscle {
                        direct: direct.contains(&load.muscle),
                        load,
                        added,
                    })
                })
                .collect();
            muscles.sort_by(|a, b| {
                b.direct
                    .cmp(&a.direct)
                    .then_with(|| b.added.total_cmp(&a.added))
            });
            let tonnage_kg = view
                .groups
                .iter()
                .flat_map(|group| &group.sets)
                .filter_map(|(_, set)| Some(set.load?.kg() * f64::from(set.reps?)))
                .sum();
            let records = record_lines(store, &view.records)?;
            Ok(SessionSummary {
                session: view,
                ended_at: times.ended_at,
                muscles,
                tonnage_kg,
                records,
            })
        }))
    }
}

/// Exercises read per library search.
const LIBRARY_SEARCH_LIMIT: u32 = 200;

/// The body map over a period.
#[derive(Debug, Clone, PartialEq)]
pub struct MapView {
    /// The days covered (whole weeks of the user's, this one last).
    pub span: DaySpan,
    /// Weeks averaged.
    pub weeks: u8,
    /// Muscles in [`Muscle::ALL`] order: mean weekly volume against the
    /// weekly range.
    pub muscles: Vec<MuscleLoad>,
    /// The current week has ended.
    pub week_complete: bool,
    /// Sets counted over the period.
    pub counted_sets: u32,
}

impl<B: Backend> Training<B> {
    /// The body map of the last `weeks` weeks (1 = this week): mean
    /// weekly volume per muscle against the weekly ranges in force.
    #[must_use]
    pub fn map(&self, weeks: u8) -> Screen<MapView> {
        let weeks = weeks.max(1);
        let catalog = match self.refresh_derived() {
            Ok(catalog) => catalog,
            Err(error) => return Screen::Failed(error.user_error()),
        };
        let today = self.core.clock().today();
        let result = self.core.db.read("read map", |store| {
            let analysis = store.analyze_week(today, today, &catalog)?;
            // Thousandths per muscle and side, summed over the weeks.
            let mut sums: HashMap<Muscle, [i64; 4]> = HashMap::new();
            let mut counted = 0_u32;
            let mut first = today;
            for back in 0..i64::from(weeks) {
                let day = today
                    .checked_sub(jiff::Span::new().weeks(back))
                    .map_err(|_| myos_store::Error::OutOfRange("week"))?;
                first = store.week_of(day)?.first();
                if let Some(week) = store.cached_week(day)? {
                    counted += week.counted_sets;
                    for muscle in Muscle::ALL {
                        let all = week.volume.get(muscle);
                        let guess = week.estimated.get(muscle);
                        let entry = sums.entry(muscle).or_default();
                        entry[0] += all.left.to_milli();
                        entry[1] += all.right.to_milli();
                        entry[2] += guess.left.to_milli();
                        entry[3] += guess.right.to_milli();
                    }
                }
            }
            let mean = |sum: i64| SetEquivalents::from_milli(sum / i64::from(weeks));
            let mut volume = myos_core::volume::MuscleVolume::default();
            let mut estimate = myos_core::volume::MuscleVolume::default();
            for (muscle, [left, right, guess_left, guess_right]) in sums {
                volume.set(
                    muscle,
                    myos_core::volume::SideVolume {
                        left: mean(left),
                        right: mean(right),
                    },
                );
                estimate.set(
                    muscle,
                    myos_core::volume::SideVolume {
                        left: mean(guess_left),
                        right: mean(guess_right),
                    },
                );
            }
            let report = VolumeReport {
                volume,
                estimated: estimate,
                ..VolumeReport::compute(
                    store.week_of(today)?,
                    myos_core::load::LoadModel::default(),
                    std::iter::empty(),
                    &catalog,
                    &myos_core::volume::NoReferences,
                )
            };
            let span = DaySpan::new(first, store.week_of(today)?.last())
                .ok_or(myos_store::Error::OutOfRange("span"))?;
            Ok(MapView {
                span,
                weeks,
                muscles: muscle_loads(Some(&report), &analysis),
                week_complete: analysis.complete,
                counted_sets: counted,
            })
        });
        Screen::from_result_or_empty(result, |view: &MapView| {
            (view.counted_sets == 0).then_some(Empty::NothingInPeriod)
        })
    }
}

#[cfg(test)]
mod tests {
    use myos_store::catalog::{Instructions, Step, StepOrigin};

    use super::Technique;

    fn step(text: &str, origin: StepOrigin) -> Step {
        Step {
            text: text.to_owned(),
            origin,
        }
    }

    #[test]
    fn technique_tells_the_three_states_apart() {
        assert_eq!(Technique::of(None, "es"), Technique::CatalogWithoutSteps);
        let none = Instructions {
            lang: "en".to_owned(),
            steps: Vec::new(),
        };
        assert_eq!(Technique::of(Some(none), "es"), Technique::NoSteps);
        let english = Instructions {
            lang: "en".to_owned(),
            steps: vec![step("Stand.", StepOrigin::Source)],
        };
        assert_eq!(
            Technique::of(Some(english.clone()), "es"),
            Technique::Steps {
                steps: english.steps.clone(),
                in_english: true,
            }
        );
        assert_eq!(
            Technique::of(Some(english.clone()), "en"),
            Technique::Steps {
                steps: english.steps,
                in_english: false,
            }
        );
        let spanish = Instructions {
            lang: "es".to_owned(),
            steps: vec![step("Párate.", StepOrigin::Human)],
        };
        assert!(matches!(
            Technique::of(Some(spanish), "es"),
            Technique::Steps {
                in_english: false,
                ..
            }
        ));
    }
}
