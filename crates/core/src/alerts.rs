//! Alerts a professional sees on a client's card: no recent training, a
//! marked imbalance, weight moving away from the goal, effort rising at the
//! same loads, meals far from the plan.
//!
//! Computed on the client's device from what the client shares, from the
//! same engines the client sees (analysis, projection, plan adherence), so
//! an alert always has an explanation the client can read too. Thresholds
//! are coaching conventions (`docs/science/alerts.md`), versioned.

use jiff::civil::Date;

use crate::analysis::{Analysis, Rule};
use crate::nutrition::DayAdherence;
use crate::plan::SuggestionKind;
use crate::projection::{GoalOutlook, WeightOutlook};

/// Version of the alert rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AlertModel {
    /// `docs/science/alerts.md` v1.
    V1,
    /// v1 with plan adherence that leaves a nutrient unjudged when a logged
    /// food lacks it (v1 counted it as zero, so such days read as missed).
    /// Alerts are computed when shown, never stored: the rules in this
    /// build are v2's.
    #[default]
    V2,
}

crate::codes!(AlertModel { V1 = 1, V2 = 2 });

/// What an alert is about. Codes are stable (summary flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AlertKind {
    /// No session for [`AlertModel::NO_TRAINING_DAYS`] days or more.
    NoTraining,
    /// An imbalance finding of band 2 or more in the last complete week.
    Imbalance,
    /// Weight moves away from the goal, or will not reach it by its date.
    WeightOffTrack,
    /// Effort rising at the same loads (possible deload).
    EffortRising,
    /// Energy target missed on most days with a complete detailed log.
    DietOffPlan,
}

crate::codes!(AlertKind {
    NoTraining = 1,
    Imbalance = 2,
    WeightOffTrack = 3,
    EffortRising = 4,
    DietOffPlan = 5,
});

/// One alert with the number behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alert {
    /// Kind.
    pub kind: AlertKind,
    /// Days without training, imbalance band, days off plan; 0 when the
    /// kind has no number.
    pub value: i64,
    /// The rule behind an imbalance (the strongest finding); `None` for
    /// other kinds.
    pub rule: Option<Rule>,
}

/// What the alerts read.
#[derive(Debug, Clone, Copy)]
pub struct AlertInput<'a> {
    /// Today.
    pub today: Date,
    /// Day of the last live session, if any.
    pub last_session: Option<Date>,
    /// Analysis of the last complete week, if it ran.
    pub analysis: Option<&'a Analysis>,
    /// Weight outlook today.
    pub weight: Option<&'a WeightOutlook>,
    /// Plan adherence of the recent days that have a plan.
    pub diet: &'a [DayAdherence],
}

impl AlertModel {
    /// Days without a session before [`AlertKind::NoTraining`].
    pub const NO_TRAINING_DAYS: i32 = 7;
    /// Lowest imbalance band that alerts.
    pub const IMBALANCE_BAND: u8 = 2;
    /// Days with a complete log and the energy target missed, out of the
    /// recent ones, before [`AlertKind::DietOffPlan`].
    pub const DIET_MISSED_DAYS: usize = 4;

    /// The alerts in force, in kind order.
    #[must_use]
    pub fn alerts(self, input: &AlertInput<'_>) -> Vec<Alert> {
        let mut out = Vec::new();
        if let Some(last) = input.last_session
            && let Ok(span) = last.until(input.today)
        {
            let days = span.get_days();
            if days >= Self::NO_TRAINING_DAYS {
                out.push(Alert {
                    kind: AlertKind::NoTraining,
                    value: i64::from(days),
                    rule: None,
                });
            }
        }
        if let Some(analysis) = input.analysis {
            let strongest = analysis
                .findings
                .iter()
                .filter(|finding| finding.kind == SuggestionKind::Imbalance)
                .max_by_key(|finding| finding.band);
            if let Some(finding) = strongest.filter(|finding| finding.band >= Self::IMBALANCE_BAND)
            {
                out.push(Alert {
                    kind: AlertKind::Imbalance,
                    value: i64::from(finding.band),
                    rule: Some(finding.rule),
                });
            }
        }
        if let Some(WeightOutlook::Projected(projection)) = input.weight {
            let off = match projection.goal {
                GoalOutlook::WrongDirection | GoalOutlook::OutOfReach => true,
                GoalOutlook::Eta { on_time, .. } => on_time == Some(false),
                GoalOutlook::NoGoal | GoalOutlook::Reached | GoalOutlook::Stalled => false,
            };
            if off {
                out.push(Alert {
                    kind: AlertKind::WeightOffTrack,
                    value: 0,
                    rule: None,
                });
            }
        }
        if let Some(analysis) = input.analysis
            && analysis
                .findings
                .iter()
                .any(|finding| finding.rule == Rule::EffortRising)
        {
            out.push(Alert {
                kind: AlertKind::EffortRising,
                value: 0,
                rule: None,
            });
        }
        let missed = input
            .diet
            .iter()
            .filter(|day| {
                day.targets
                    .iter()
                    .any(|target| target.nutrient == crate::diet::Nutrient::Energy && !target.met)
            })
            .count();
        if missed >= Self::DIET_MISSED_DAYS {
            out.push(Alert {
                kind: AlertKind::DietOffPlan,
                value: i64::try_from(missed).unwrap_or(i64::MAX),
                rule: None,
            });
        }
        out
    }
}
