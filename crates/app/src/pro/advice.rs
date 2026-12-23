//! DP1's "Sugerencias para su plan": what the client's own analysis finds
//! (a deficit or an imbalance of the current week), turned into one
//! exercise added to a day of the routine the client follows.
//!
//! The exercise is the first candidate of the same ranking the client's
//! suggestions use (`Store::exercise_candidates`) that the routine does
//! not already have; it goes to the routine day with the fewest planned
//! sets, with the usual targets of an added exercise. Applying it sends
//! the changed routine as a delivery the client accepts or dismisses.

use myos_core::analysis::Subject;
use myos_core::exercise::ExerciseId;
use myos_core::muscle::Muscle;
use myos_core::plan::SuggestionKind;
use myos_core::routine::{RoutineContent, RoutineId, RoutineItem};
use myos_store::Store;

/// Suggestions shown at most.
pub const ADVICE_MAX: usize = 3;
/// Sets of an exercise a suggestion adds.
pub const ADDED_SETS: u16 = 3;
/// Its rep range.
pub const ADDED_REPS: (u16, u16) = (8, 12);
/// Its rest.
pub const ADDED_REST: std::time::Duration = std::time::Duration::from_secs(90);

/// One suggestion for the client's plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientAdvice {
    /// What the analysis found: a deficit or an imbalance.
    pub kind: SuggestionKind,
    /// The muscle that gets more, when the finding names one.
    pub muscle: Option<Muscle>,
    /// The exercise to add.
    pub exercise: ExerciseId,
    /// Its name in the professional's language.
    pub exercise_name: Option<String>,
    /// The routine it goes to.
    pub routine: RoutineId,
    /// Its name.
    pub routine_name: String,
    /// Index of the day it goes to.
    pub day: usize,
    /// That day's name.
    pub day_name: String,
    /// Sets added.
    pub sets: u16,
}

/// The item a suggestion adds.
#[must_use]
pub fn added_item(exercise: ExerciseId) -> RoutineItem {
    let mut item = RoutineItem::new(exercise, ADDED_SETS);
    item.reps = Some(ADDED_REPS);
    item.rest = Some(ADDED_REST);
    item
}

/// `content` with `advice`'s exercise added at the end of its day.
#[must_use]
pub fn applied(content: &RoutineContent, advice: &ClientAdvice) -> Option<RoutineContent> {
    let mut content = content.clone();
    let day = content.days.get_mut(advice.day)?;
    day.blocks.push(myos_core::routine::RoutineBlock {
        items: vec![added_item(advice.exercise)],
        ..myos_core::routine::RoutineBlock::default()
    });
    Some(content)
}

/// The day of `content` with the fewest planned sets (first on ties).
fn lightest_day(content: &RoutineContent) -> Option<usize> {
    content
        .days
        .iter()
        .enumerate()
        .min_by_key(|(at, day)| {
            let sets: u32 = day
                .blocks
                .iter()
                .flat_map(|block| &block.items)
                .map(|item| u32::from(item.sets))
                .sum();
            (sets, *at)
        })
        .map(|(at, _)| at)
}

/// Suggestions from the client's copy on `today`.
pub fn advice(
    store: &mut Store,
    today: jiff::civil::Date,
    language: &str,
) -> Result<Vec<ClientAdvice>, myos_store::Error> {
    let Some(routine) = super::grid::followed_routine(store)? else {
        return Ok(Vec::new());
    };
    let Some(day) = lightest_day(&routine.content) else {
        return Ok(Vec::new());
    };
    let catalog = store.catalog()?;
    store.refresh_derived(&catalog, catalog.version)?;
    let analysis = store.analyze_week(today, today, &catalog)?;
    let mut taken: Vec<ExerciseId> = routine
        .content
        .days
        .iter()
        .flat_map(|day| day.blocks.iter().flat_map(|block| &block.items))
        .map(|item| item.exercise)
        .collect();
    let mut out = Vec::new();
    for finding in &analysis.findings {
        if !matches!(
            finding.kind,
            SuggestionKind::Deficit | SuggestionKind::Imbalance
        ) {
            continue;
        }
        let candidates = store.exercise_candidates(&analysis, finding, catalog.active(), 8)?;
        let Some(pick) = candidates
            .into_iter()
            .map(|candidate| candidate.exercise)
            .find(|exercise| !taken.contains(exercise))
        else {
            continue;
        };
        taken.push(pick);
        let names = store.exercise_names(&[pick], language)?;
        out.push(ClientAdvice {
            kind: finding.kind,
            muscle: match finding.subject {
                Subject::Muscle(muscle) => Some(muscle),
                Subject::Pair(_) | Subject::Exercise(_) | Subject::Week => None,
            },
            exercise: pick,
            exercise_name: names.get(&pick).cloned(),
            routine: routine.id,
            routine_name: routine.name.clone(),
            day,
            day_name: routine
                .content
                .days
                .get(day)
                .map(|day| day.name.clone())
                .unwrap_or_default(),
            sets: ADDED_SETS,
        });
        if out.len() == ADVICE_MAX {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use myos_core::routine::{RoutineBlock, RoutineDay, Weekdays};

    fn day(name: &str, sets: &[u16]) -> RoutineDay {
        RoutineDay {
            id: myos_core::id::Id::from(uuid::Uuid::now_v7()),
            name: name.to_owned(),
            blocks: vec![RoutineBlock {
                items: sets
                    .iter()
                    .map(|sets| RoutineItem::new(ExerciseId::from(uuid::Uuid::now_v7()), *sets))
                    .collect(),
                ..RoutineBlock::default()
            }],
            weekdays: Weekdays::default(),
        }
    }

    #[test]
    fn the_lightest_day_gets_the_exercise() {
        let content = RoutineContent {
            days: vec![day("A", &[4, 3]), day("B", &[3]), day("C", &[3])],
        };
        assert_eq!(lightest_day(&content), Some(1));
        let advice = ClientAdvice {
            kind: SuggestionKind::Deficit,
            muscle: None,
            exercise: ExerciseId::from(uuid::Uuid::from_u128(5)),
            exercise_name: None,
            routine: RoutineId::from(uuid::Uuid::from_u128(6)),
            routine_name: "Fuerza".into(),
            day: 1,
            day_name: "B".into(),
            sets: ADDED_SETS,
        };
        let changed = applied(&content, &advice).expect("day exists");
        assert_eq!(changed.days[1].blocks.len(), 2);
        assert_eq!(changed.days[1].blocks[1].items[0].sets, ADDED_SETS);
        assert!(applied(&RoutineContent::default(), &advice).is_none());
    }
}
