//! The routine list (R1, DB2): the user's own routines, the ones a
//! professional sent and the ones saved from a link, which one is active
//! and which day comes next; and what the editor (R2) needs to name and
//! draw the exercises it adds.

use std::collections::HashMap;

use jiff::civil::Date;
use myos_core::exercise::{Exercise, ExerciseId, ExerciseLookup as _};
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::routine::{
    FollowMode, RoutineContent, RoutineDayId, RoutineId, RoutineVersionId, Weekdays,
};
use myos_store::{RoutineActivity, RoutineSummary};

use super::Training;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// Days since the last session after which a routine no longer counts as
/// the one being followed.
const ACTIVE_DAYS: i32 = 28;

/// Where a routine came from: the list's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoutineOrigin {
    /// Made (or duplicated) by the user ("Mías").
    Own,
    /// Sent by a professional and accepted ("Asignadas").
    Professional,
    /// Saved from a shared link ("Guardadas"); `follows` when new versions
    /// of the sender's routine arrive.
    Saved {
        /// Takes the sender's new versions.
        follows: bool,
    },
}

impl RoutineOrigin {
    pub(crate) const fn of(summary: &RoutineSummary) -> Self {
        if summary.from_professional {
            return Self::Professional;
        }
        match summary.follow {
            Some(FollowMode::Own) | None => Self::Own,
            Some(FollowMode::Copy) => Self::Saved { follows: false },
            Some(FollowMode::Follow) => Self::Saved { follows: true },
        }
    }
}

/// A day of a routine as lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayHead {
    /// The day.
    pub id: RoutineDayId,
    /// Its name (may be empty: lists show its letter).
    pub name: String,
    /// Weekdays it is planned for (empty: followed in order).
    pub weekdays: Weekdays,
}

/// A routine in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineCard {
    /// The routine.
    pub id: RoutineId,
    /// Its name.
    pub name: String,
    /// Where it came from.
    pub origin: RoutineOrigin,
    /// The professional's name when they sent it, if known.
    pub owner_name: Option<String>,
    /// Its current version (what a started day follows).
    pub version: RoutineVersionId,
    /// Its days, in order.
    pub days: Vec<DayHead>,
    /// Exercises over every day.
    pub exercises: u32,
    /// Prime movers of its exercises, most trained first, for the
    /// thumbnail.
    pub muscles: Vec<Muscle>,
    /// Sessions that followed it.
    pub sessions: u32,
    /// Day of its latest session.
    pub last_day: Option<Date>,
}

/// The routine being followed: the latest one trained in the last four
/// weeks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveRoutine {
    /// The routine.
    pub routine: RoutineId,
    /// Index of the day that comes next (the one after the day last
    /// trained, wrapping around).
    pub next_day: usize,
    /// Week of following it, from 1 (weeks since its first session).
    pub week: u32,
}

/// The routine list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutinesView {
    /// Every live routine, by name.
    pub cards: Vec<RoutineCard>,
    /// The one being followed, if any.
    pub active: Option<ActiveRoutine>,
}

impl RoutinesView {
    /// Weekdays the routine being followed plans, if one is.
    #[must_use]
    pub fn active_weekdays(&self) -> Weekdays {
        self.active
            .and_then(|active| self.card(active.routine))
            .map_or_else(Weekdays::default, |card| {
                card.days
                    .iter()
                    .fold(Weekdays::default(), |all, day| all.union(day.weekdays))
            })
    }

    /// The card of `routine`.
    #[must_use]
    pub fn card(&self, routine: RoutineId) -> Option<&RoutineCard> {
        self.cards.iter().find(|card| card.id == routine)
    }

    /// Cards whose origin matches `keep`.
    pub fn of(&self, keep: impl Fn(RoutineOrigin) -> bool) -> impl Iterator<Item = &RoutineCard> {
        self.cards.iter().filter(move |card| keep(card.origin))
    }
}

/// An exercise as the editor shows it: its name and what it trains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseHead {
    /// Name in the interface language (`None` when unknown here).
    pub name: Option<String>,
    /// How the engine sees it, when known.
    pub definition: Option<Exercise>,
}

/// Prime movers of `content`, most items first.
fn primary_muscles(
    content: &RoutineContent,
    lookup: &HashMap<ExerciseId, Exercise>,
) -> Vec<Muscle> {
    let mut counts: Vec<(Muscle, u32)> = Vec::new();
    for item in content.items() {
        let Some(exercise) = lookup.get(&item.exercise) else {
            continue;
        };
        for target in exercise
            .targets
            .iter()
            .filter(|target| target.role == MuscleRole::Primary)
        {
            match counts
                .iter_mut()
                .find(|(muscle, _)| *muscle == target.muscle)
            {
                Some((_, count)) => *count += 1,
                None => counts.push((target.muscle, 1)),
            }
        }
    }
    counts.sort_by_key(|count| std::cmp::Reverse(count.1));
    counts.into_iter().map(|(muscle, _)| muscle).collect()
}

/// The routine being followed among `activity`, as of `today`.
fn active(
    activity: &[RoutineActivity],
    cards: &[RoutineCard],
    contents: &HashMap<RoutineId, RoutineContent>,
    today: Date,
) -> Option<ActiveRoutine> {
    let latest = activity
        .iter()
        .filter(|entry| (today - entry.last_day).get_days() <= ACTIVE_DAYS)
        .filter(|entry| cards.iter().any(|card| card.id == entry.routine))
        .max_by_key(|entry| entry.last_started_at)?;
    let content = contents.get(&latest.routine)?;
    let days = content.days.len().max(1);
    let in_order = latest
        .last_routine_day
        .and_then(|day| content.day_index(day))
        .map_or(0, |index| (index + 1) % days);
    // A day planned for today's weekday comes next, unless it was the one
    // trained today; other days follow the order.
    let planned_today = content
        .days
        .iter()
        .position(|day| day.weekdays.contains(today.weekday()))
        .filter(|index| {
            !(latest.last_day == today
                && latest.last_routine_day == content.days.get(*index).map(|day| day.id))
        });
    let next_day = planned_today.unwrap_or(in_order);
    let weeks = (today - latest.first_day).get_days().max(0) / 7;
    Some(ActiveRoutine {
        routine: latest.routine,
        next_day,
        week: u32::try_from(weeks + 1).unwrap_or(u32::MAX),
    })
}

impl<B: Backend> Training<B> {
    /// The routine list: every live routine with its days, exercises and
    /// muscles, and the one being followed with the day that comes next.
    #[must_use]
    pub fn routine_list(&self) -> Screen<RoutinesView> {
        Screen::from_result_or_empty(self.routine_list_result(), |view: &RoutinesView| {
            view.cards.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// [`Training::routine_list`] as a result, empty lists included.
    pub(crate) fn routine_list_result(&self) -> Result<RoutinesView, AppError> {
        let catalog = self.refresh_derived()?;
        let today = self.core.clock().today();
        self.core.db.read("read routine list", |store| {
            let activity = store.routine_activity()?;
            let mut cards = Vec::new();
            let mut contents = HashMap::new();
            for summary in store.routines()? {
                let routine = store.routine(summary.id)?;
                let lookup: HashMap<ExerciseId, Exercise> = routine
                    .content
                    .items()
                    .filter_map(|item| catalog.exercise(item.exercise).cloned())
                    .map(|exercise| (exercise.id, exercise))
                    .collect();
                let trained = activity.iter().find(|entry| entry.routine == summary.id);
                cards.push(RoutineCard {
                    id: summary.id,
                    name: summary.name.clone(),
                    origin: RoutineOrigin::of(&summary),
                    owner_name: summary.owner_name.clone(),
                    version: routine.version,
                    days: routine
                        .content
                        .days
                        .iter()
                        .map(|day| DayHead {
                            id: day.id,
                            name: day.name.clone(),
                            weekdays: day.weekdays,
                        })
                        .collect(),
                    exercises: u32::try_from(routine.content.items().count()).unwrap_or(u32::MAX),
                    muscles: primary_muscles(&routine.content, &lookup),
                    sessions: trained.map_or(0, |entry| entry.sessions),
                    last_day: trained.map(|entry| entry.last_day),
                });
                contents.insert(summary.id, routine.content);
            }
            let active = active(&activity, &cards, &contents, today);
            Ok(RoutinesView { cards, active })
        })
    }

    /// Names and definitions of `ids` (exercises the editor shows, picked
    /// ones included).
    pub fn exercise_heads(
        &self,
        ids: &[ExerciseId],
    ) -> Result<HashMap<ExerciseId, ExerciseHead>, AppError> {
        let catalog = self.refresh_derived()?;
        self.core.db.read("read exercise names", |store| {
            let names = self.names(store, ids)?;
            Ok(ids
                .iter()
                .map(|id| {
                    (
                        *id,
                        ExerciseHead {
                            name: names.get(id).cloned(),
                            definition: catalog.exercise(*id).cloned(),
                        },
                    )
                })
                .collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use myos_core::id::Id;
    use myos_core::routine::RoutineDay;

    use super::*;

    #[test]
    fn the_latest_routine_trained_is_active_with_its_next_day() {
        let (a, b) = (RoutineDay::new("A"), RoutineDay::new("B"));
        let content = RoutineContent {
            days: vec![a, b.clone()],
        };
        let routine: RoutineId = Id::generate();
        let card = RoutineCard {
            id: routine,
            name: "AB".into(),
            origin: RoutineOrigin::Own,
            owner_name: None,
            version: Id::generate(),
            days: Vec::new(),
            exercises: 0,
            muscles: Vec::new(),
            sessions: 3,
            last_day: None,
        };
        let entry = RoutineActivity {
            routine,
            first_day: jiff::civil::date(2026, 11, 30),
            last_day: jiff::civil::date(2026, 12, 14),
            last_started_at: jiff::Timestamp::UNIX_EPOCH,
            last_version: Id::generate(),
            last_routine_day: Some(b.id),
            sessions: 3,
        };
        let contents = HashMap::from([(routine, content)]);
        let today = jiff::civil::date(2026, 12, 16);
        let found = active(&[entry], std::slice::from_ref(&card), &contents, today);
        assert_eq!(
            found,
            Some(ActiveRoutine {
                routine,
                next_day: 0,
                week: 3
            }),
            "after the last day comes the first again"
        );
        let later = jiff::civil::date(2027, 2, 1);
        assert_eq!(
            active(&[entry], &[card], &contents, later),
            None,
            "too long ago"
        );
    }
}

#[cfg(test)]
mod schedule_tests {
    use jiff::civil::{Weekday, date};
    use myos_core::id::Id;
    use myos_core::routine::RoutineDay;

    use super::*;

    #[test]
    fn a_day_planned_for_today_comes_next_unless_trained_today() {
        let mut a = RoutineDay::new("A");
        a.weekdays = myos_core::routine::Weekdays::default().with(Weekday::Monday);
        let mut b = RoutineDay::new("B");
        b.weekdays = myos_core::routine::Weekdays::default().with(Weekday::Wednesday);
        let content = RoutineContent {
            days: vec![a, b.clone()],
        };
        let routine: RoutineId = Id::generate();
        let card = RoutineCard {
            id: routine,
            name: "AB".into(),
            origin: RoutineOrigin::Own,
            owner_name: None,
            version: Id::generate(),
            days: Vec::new(),
            exercises: 0,
            muscles: Vec::new(),
            sessions: 1,
            last_day: None,
        };
        // Last trained B on Wednesday 9 Dec; Wednesday 16 Dec plans B again.
        let mut entry = RoutineActivity {
            routine,
            first_day: date(2026, 12, 9),
            last_day: date(2026, 12, 9),
            last_started_at: jiff::Timestamp::UNIX_EPOCH,
            last_version: Id::generate(),
            last_routine_day: Some(b.id),
            sessions: 1,
        };
        let contents = HashMap::from([(routine, content)]);
        let next = |entry: &RoutineActivity, today| {
            active(
                std::slice::from_ref(entry),
                std::slice::from_ref(&card),
                &contents,
                today,
            )
            .map(|active| active.next_day)
        };
        assert_eq!(
            next(&entry, date(2026, 12, 16)),
            Some(1),
            "Wednesday plans B"
        );
        assert_eq!(
            next(&entry, date(2026, 12, 15)),
            Some(0),
            "Tuesday: in order"
        );
        // B already trained today: the order goes on.
        entry.last_day = date(2026, 12, 16);
        assert_eq!(next(&entry, date(2026, 12, 16)), Some(0));
    }
}
