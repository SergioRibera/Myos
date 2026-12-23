//! Suggestions and their "why?": deficits, excesses, imbalances, deloads,
//! each with the template, numbers and evidence behind it, and the answer
//! the user gives (accept, ignore, not applicable, snooze).

use std::sync::Arc;

use jiff::Timestamp;
use myos_core::analysis::{Explanation, Input, Subject};
use myos_core::exercise::ExerciseId;
use myos_core::plan::{Answer, Response, ResponseReason, Suggestion, SuggestionId};
use myos_core::ranges::Basis;

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};
use crate::training::NamedExercise;

/// Exercises proposed under a suggestion.
const CANDIDATES: usize = 3;

/// A suggestion card with everything its "why?" sheet shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SuggestionCard {
    /// Id, for answering.
    pub id: SuggestionId,
    /// The stored suggestion (kind, muscle, confidence, model).
    pub suggestion: Suggestion,
    /// A snooze that ended, if any.
    pub previous_answer: Option<Answer>,
    /// Why: message template and parameters; `None` when a newer app wrote
    /// it.
    pub explanation: Option<Explanation>,
    /// Evidence behind the rule (literature, derived, heuristic).
    pub basis: Option<Basis>,
    /// Every number that produced it.
    pub inputs: Vec<Input>,
    /// Exercises that address it with the user's equipment.
    pub exercises: Vec<NamedExercise>,
}

/// A suggestion the user answered (the history under the open ones).
#[derive(Debug, Clone, PartialEq)]
pub struct AnsweredCard {
    /// Id.
    pub id: SuggestionId,
    /// The stored suggestion.
    pub suggestion: Suggestion,
    /// The latest answer (a snooze still running included).
    pub answer: Answer,
    /// Why; `None` when a newer app wrote it.
    pub explanation: Option<Explanation>,
    /// Evidence behind the rule.
    pub basis: Option<Basis>,
    /// Every number that produced it.
    pub inputs: Vec<Input>,
}

/// Days of answered suggestions kept in the history.
pub const ANSWERED_DAYS: i64 = 56;

/// What evaluating the week produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Evaluated {
    /// New suggestions.
    pub created: u32,
    /// New suggestions allowed to raise a notification.
    pub notify: u32,
}

/// How the user answers a suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Will do it.
    Accept,
    /// Not now; with a reason when given.
    Ignore(Option<ResponseReason>),
    /// Does not apply (injury, trained elsewhere).
    NotApplicable(Option<ResponseReason>),
    /// Ask again after `until`.
    Snooze {
        /// When it comes back.
        until: Timestamp,
    },
    /// Ask again from the start of `day` on the user's clock.
    SnoozeUntilDay(jiff::civil::Date),
}

/// Suggestion use cases.
#[derive(Debug)]
pub struct Insights<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Insights<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Evaluate the current week and record new suggestions (run after
    /// logging and on resume; repeated runs add nothing new).
    pub fn evaluate_week(&self) -> Result<Evaluated, AppError> {
        let clock = self.core.clock();
        let (today, now) = (clock.today(), clock.now());
        self.core.db.write("evaluate week", |store| {
            let catalog = store.catalog()?;
            store.refresh_derived(&catalog, catalog.version)?;
            let analysis = store.analyze_week(today, today, &catalog)?;
            store.record_week_ranges(&analysis)?;
            let recorded = store.record_findings(&analysis, now)?;
            let notify = analysis
                .findings
                .iter()
                .filter(|finding| finding.notify)
                .count();
            let created = u32::try_from(recorded.created.len()).unwrap_or(u32::MAX);
            Ok(Evaluated {
                created,
                notify: u32::try_from(notify).unwrap_or(u32::MAX).min(created),
            })
        })
    }

    /// Suggestions waiting for an answer, with their reasons.
    #[must_use]
    pub fn suggestions(&self) -> Screen<Vec<SuggestionCard>> {
        let clock = self.core.clock();
        let (today, now) = (clock.today(), clock.now());
        let language = self.core.language();
        let result = self.core.db.read("read suggestions", |store| {
            let open = store.open_suggestions(now, today)?;
            if open.is_empty() {
                return Ok(Vec::new());
            }
            let catalog = store.catalog()?;
            let analysis = store.analyze_week(today, today, &catalog)?;
            let mut cards = Vec::with_capacity(open.len());
            for open in open {
                let finding = analysis.findings.iter().find(|finding| {
                    finding.kind == open.suggestion.kind
                        && match finding.subject {
                            Subject::Muscle(muscle) => open.suggestion.muscle == Some(muscle),
                            Subject::Pair(_) | Subject::Exercise(_) | Subject::Week => {
                                open.suggestion.muscle.is_none()
                            }
                        }
                });
                let ids: Vec<ExerciseId> = match finding {
                    Some(finding) => store
                        .exercise_candidates(&analysis, finding, catalog.active(), CANDIDATES)?
                        .into_iter()
                        .map(|candidate| candidate.exercise)
                        .collect(),
                    None => Vec::new(),
                };
                let names = store.exercise_names(&ids, &language)?;
                cards.push(SuggestionCard {
                    id: open.id,
                    suggestion: open.suggestion,
                    previous_answer: open.answer,
                    explanation: open.explanation,
                    basis: open.basis,
                    inputs: open.inputs,
                    exercises: ids
                        .into_iter()
                        .map(|id| NamedExercise {
                            id,
                            name: names.get(&id).cloned(),
                        })
                        .collect(),
                });
            }
            Ok(cards)
        });
        Screen::from_result_or_empty(result, |cards: &Vec<SuggestionCard>| {
            cards.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Suggestions answered in the last [`ANSWERED_DAYS`] days, newest
    /// first; [`Empty::NothingYet`] when there are none.
    #[must_use]
    pub fn answered(&self) -> Screen<Vec<AnsweredCard>> {
        let now = self.core.clock().now();
        let since = now
            .checked_sub(jiff::SignedDuration::from_hours(ANSWERED_DAYS * 24))
            .unwrap_or(Timestamp::UNIX_EPOCH);
        let result = self.core.db.read("read answered suggestions", |store| {
            Ok(store
                .answered_suggestions(now, since)?
                .into_iter()
                .filter_map(|item| {
                    Some(AnsweredCard {
                        id: item.id,
                        suggestion: item.suggestion,
                        answer: item.answer?,
                        explanation: item.explanation,
                        basis: item.basis,
                        inputs: item.inputs,
                    })
                })
                .collect())
        });
        Screen::from_result_or_empty(result, |cards: &Vec<AnsweredCard>| {
            cards.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Answer a suggestion.
    pub fn answer(&self, id: SuggestionId, reply: Reply) -> Result<(), AppError> {
        let clock = self.core.clock();
        let at = clock.now();
        let offset = clock.offset_min();
        let reply = match reply {
            Reply::SnoozeUntilDay(day) => {
                let offset =
                    jiff::tz::Offset::from_seconds(i32::from(offset) * 60).map_err(|_| {
                        AppError::Invalid {
                            field: "snooze_until",
                        }
                    })?;
                let until = offset
                    .to_timestamp(day.to_datetime(jiff::civil::Time::midnight()))
                    .map_err(|_| AppError::Invalid {
                        field: "snooze_until",
                    })?;
                Reply::Snooze { until }
            }
            other => other,
        };
        let (response, reason, snooze_until) = match reply {
            Reply::Accept => (Response::Accepted, None, None),
            Reply::Ignore(reason) => (Response::Ignored, reason, None),
            Reply::NotApplicable(reason) => (Response::NotApplicable, reason, None),
            Reply::Snooze { until } => {
                if until <= at {
                    return Err(AppError::Invalid {
                        field: "snooze_until",
                    });
                }
                (Response::Snoozed, None, Some(until))
            }
            Reply::SnoozeUntilDay(_) => {
                return Err(AppError::Invalid {
                    field: "snooze_until",
                });
            }
        };
        let answer = Answer {
            response,
            reason,
            at,
            snooze_until,
        };
        self.core.db.write("answer suggestion", |store| {
            store.answer_suggestion(id, answer, offset)
        })
    }
}
