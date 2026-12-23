//! Words of a suggestion: its title, its explanation, the evidence the
//! "¿por qué?" sheet lists, and the reasons it can be dismissed with.

use istmo_i18n::t;
use myos_app::insights::{AnsweredCard, SuggestionCard};
use myos_core::analysis::{AsymmetryMeasure, BalancePair, Explanation};
use myos_core::plan::{Answer, PhaseKind, Response, ResponseReason, Suggestion, SuggestionKind};
use myos_core::profile::Goal;
use myos_core::ranges::Basis;

use crate::format::{muscle, sets};

/// The name of a goal.
#[must_use]
pub fn goal_name(goal: Goal) -> String {
    crate::CATALOG.text(match goal {
        Goal::Hypertrophy => "goal-hypertrophy",
        Goal::Strength => "goal-strength",
        Goal::Endurance => "goal-endurance",
        Goal::FatLoss => "goal-fat-loss",
        Goal::Health => "goal-health",
        Goal::Performance => "goal-performance",
        Goal::Recomposition => "goal-recomposition",
    })
}

/// Energy and protein guidance of `goal` in one sentence (estimates), for
/// the goals the guidance model covers.
#[must_use]
pub fn goal_guidance(goal: Goal) -> Option<String> {
    let guidance = myos_core::guidance::GuidanceModel::default().nutrition(goal)?;
    let per_kg = |tenths: u16| crate::format::decimal(f64::from(tenths) / 10.0);
    Some(t!(
        "goal-recomposition-guidance",
        deficit = crate::format::integer(i64::from(guidance.max_deficit_kcal)),
        loss = crate::format::decimal(f64::from(guidance.max_weekly_loss_permille) / 10.0),
        protein_min = per_kg(guidance.protein_min_dg_per_kg),
        protein_high = per_kg(guidance.protein_high_dg_per_kg)
    ))
}

fn phase_name(phase: PhaseKind) -> String {
    crate::CATALOG.text(match phase {
        PhaseKind::Calibration => "phase-calibration",
        PhaseKind::Accumulation => "phase-accumulation",
        PhaseKind::Deload => "phase-deload",
        PhaseKind::Intensification => "phase-intensification",
        PhaseKind::Taper => "phase-taper",
        PhaseKind::Maintenance => "phase-maintenance",
    })
}

fn pair_name(pair: BalancePair) -> String {
    crate::CATALOG.text(match pair {
        BalancePair::HorizontalPushPull => "pair-horizontal",
        BalancePair::Deltoids => "pair-deltoids",
        BalancePair::VerticalPushPull => "pair-vertical",
        BalancePair::QuadsHamstrings => "pair-quads-hamstrings",
        BalancePair::Trunk => "pair-trunk",
    })
}

/// The explanation of a suggestion in one or two sentences.
#[must_use]
pub fn explanation(explanation: &Explanation) -> String {
    match *explanation {
        Explanation::BelowMin {
            muscle: m,
            goal,
            volume,
            min,
        } => t!(
            "why-below-min",
            muscle = muscle(m),
            goal = goal_name(goal),
            volume = sets(volume.get()),
            min = sets(min.get())
        ),
        Explanation::BelowMinIndirect {
            muscle: m, volume, ..
        } => t!(
            "why-below-min-indirect",
            muscle = muscle(m),
            volume = sets(volume.get())
        ),
        Explanation::AboveUpper {
            muscle: m,
            volume,
            upper,
        } => t!(
            "why-above-upper",
            muscle = muscle(m),
            volume = sets(volume.get()),
            upper = sets(upper.get())
        ),
        Explanation::StrengthAboveUpper {
            muscle: m,
            volume,
            upper,
        } => t!(
            "why-strength-above-upper",
            muscle = muscle(m),
            volume = sets(volume.get()),
            upper = sets(upper.get())
        ),
        Explanation::WellAboveUpper {
            muscle: m,
            volume,
            previous,
            ..
        } => t!(
            "why-well-above-upper",
            muscle = muscle(m),
            volume = sets(volume.get()),
            previous = sets(previous.get())
        ),
        Explanation::PhaseAboveUpper {
            muscle: m,
            phase,
            volume,
            upper,
        } => t!(
            "why-phase-above-upper",
            muscle = muscle(m),
            phase = phase_name(phase),
            volume = sets(volume.get()),
            upper = sets(upper.get())
        ),
        Explanation::Spike {
            muscle: m,
            volume,
            average,
        } => t!(
            "why-spike",
            muscle = muscle(m),
            volume = sets(volume.get()),
            average = sets(average.get())
        ),
        Explanation::Balance {
            pair,
            a_volume,
            b_volume,
        } => t!(
            "why-balance",
            pair = pair_name(pair),
            first = sets(a_volume.get()),
            second = sets(b_volume.get())
        ),
        Explanation::QuadsHamstrings {
            hamstrings,
            quadriceps,
        } => t!(
            "why-quads-hamstrings",
            hamstrings = sets(hamstrings.get()),
            quadriceps = sets(quadriceps.get())
        ),
        Explanation::LeftRight {
            measure,
            percent_bp,
        } => {
            let percent = crate::format::percent(f64::from(percent_bp) / 10_000.0);
            match measure {
                AsymmetryMeasure::Volume => t!("why-left-right-volume", percent = percent),
                AsymmetryMeasure::OneRepMax => t!("why-left-right-strength", percent = percent),
            }
        }
        Explanation::SessionCeiling { muscle: m, volume } => t!(
            "why-session-ceiling",
            muscle = muscle(m),
            volume = sets(volume.get())
        ),
        Explanation::StrengthSessionSets { sets } => {
            t!("why-strength-session-sets", count = i64::from(sets))
        }
        Explanation::StrengthFrequency { sessions } => {
            t!("why-strength-frequency", count = i64::from(sessions))
        }
        Explanation::HealthFrequency { days } => {
            t!("why-health-frequency", count = i64::from(days))
        }
        Explanation::SessionsForTarget {
            muscle: m,
            target,
            needed,
            sessions,
        } => t!(
            "why-sessions-for-target",
            muscle = muscle(m),
            target = sets(target.get()),
            needed = i64::from(needed),
            sessions = i64::from(sessions)
        ),
        Explanation::TaperIntensity { dropped, compared } => t!(
            "why-taper-intensity",
            dropped = i64::from(dropped),
            compared = i64::from(compared)
        ),
        Explanation::DeloadDue { weeks } => t!("why-deload-due", count = i64::from(weeks)),
        Explanation::EffortRising {
            rising, compared, ..
        } => t!(
            "why-effort-rising",
            rising = i64::from(rising),
            compared = i64::from(compared)
        ),
    }
}

/// A suggestion as the screens word it, open or answered.
pub trait Suggested {
    /// The stored suggestion.
    fn suggestion(&self) -> &Suggestion;
    /// Why, when this build can read it.
    fn explanation(&self) -> Option<&Explanation>;
}

impl Suggested for SuggestionCard {
    fn suggestion(&self) -> &Suggestion {
        &self.suggestion
    }

    fn explanation(&self) -> Option<&Explanation> {
        self.explanation.as_ref()
    }
}

impl Suggested for AnsweredCard {
    fn suggestion(&self) -> &Suggestion {
        &self.suggestion
    }

    fn explanation(&self) -> Option<&Explanation> {
        self.explanation.as_ref()
    }
}

/// The title of a suggestion card.
#[must_use]
pub fn title(card: &impl Suggested) -> String {
    let suggestion = card.suggestion();
    let subject = suggestion.muscle.map(muscle);
    match (suggestion.kind, subject) {
        (SuggestionKind::Deficit, Some(name)) => t!("suggestion-deficit", muscle = name),
        (SuggestionKind::Excess, Some(name)) => t!("suggestion-excess", muscle = name),
        (SuggestionKind::Spike, Some(name)) => t!("suggestion-spike", muscle = name),
        (SuggestionKind::Frequency, Some(name)) => t!("suggestion-frequency-muscle", muscle = name),
        (SuggestionKind::Deficit | SuggestionKind::Excess | SuggestionKind::Spike, None) => {
            crate::CATALOG.text("suggestion-volume")
        }
        (SuggestionKind::Frequency, None) => crate::CATALOG.text("suggestion-frequency"),
        (SuggestionKind::Imbalance, _) => crate::CATALOG.text("suggestion-imbalance"),
        (SuggestionKind::Deload, _) => crate::CATALOG.text("suggestion-deload"),
        (SuggestionKind::Exercise, _) => crate::CATALOG.text("suggestion-exercise"),
        (SuggestionKind::Intensity, _) => crate::CATALOG.text("suggestion-intensity"),
    }
}

/// The card body: the explanation, or a line for a suggestion a newer
/// app wrote.
#[must_use]
pub fn body(card: &impl Suggested) -> String {
    card.explanation()
        .map_or_else(|| crate::CATALOG.text("suggestion-newer"), explanation)
}

/// Where the rule's numbers come from.
#[must_use]
pub fn basis(basis: Option<Basis>) -> String {
    crate::CATALOG.text(match basis {
        Some(Basis::Evidence) => "why-basis-evidence",
        Some(Basis::Derived) => "why-basis-derived",
        Some(Basis::Conventional) => "why-basis-conventional",
        None => "why-basis-unknown",
    })
}

/// How sure the suggestion is (the stored confidence, basis points).
#[must_use]
pub fn confidence(card: &impl Suggested) -> String {
    let share = f64::from(card.suggestion().confidence.basis_points()) / 10_000.0;
    let id = if share >= 0.75 {
        "why-confidence-high"
    } else if share >= 0.5 {
        "why-confidence-moderate"
    } else {
        "why-confidence-low"
    };
    crate::CATALOG.text(id)
}

/// The reasons a suggestion can be dismissed with, in display order.
pub const DISMISS_REASONS: [(ResponseReason, &str); 4] = [
    (ResponseReason::Injury, "why-dismiss-injury"),
    (ResponseReason::TrainedElsewhere, "why-dismiss-elsewhere"),
    (ResponseReason::NotMyGoal, "why-dismiss-not-goal"),
    (ResponseReason::Other, "why-dismiss-other"),
];

/// The words of a dismissal reason.
#[must_use]
pub fn reason_name(reason: ResponseReason) -> String {
    crate::CATALOG.text(match reason {
        ResponseReason::Injury => "why-dismiss-injury",
        ResponseReason::TrainedElsewhere => "why-dismiss-elsewhere",
        ResponseReason::NotMyGoal => "why-dismiss-not-goal",
        ResponseReason::Other => "why-dismiss-other",
    })
}

/// How a suggestion was answered and when ("Lo harás · 12 nov",
/// "Pospuesta hasta el 15 nov", "No aplica · tengo una lesión").
#[must_use]
pub fn answer_text(answer: &Answer, offset_min: i16) -> String {
    let day = |at: jiff::Timestamp| {
        let offset = jiff::tz::Offset::from_seconds(i32::from(offset_min) * 60)
            .unwrap_or(jiff::tz::Offset::UTC);
        crate::format::day_overline(offset.to_datetime(at).date())
    };
    match answer.response {
        Response::Accepted => t!("suggestion-answer-accepted", day = day(answer.at)),
        Response::Ignored => t!("suggestion-answer-ignored", day = day(answer.at)),
        Response::NotApplicable => match answer.reason {
            Some(reason) => t!(
                "suggestion-answer-not-applicable-reason",
                reason = reason_name(reason)
            ),
            None => t!("suggestion-answer-not-applicable", day = day(answer.at)),
        },
        Response::Snoozed => t!(
            "suggestion-answer-snoozed",
            day = day(answer.snooze_until.unwrap_or(answer.at))
        ),
    }
}
