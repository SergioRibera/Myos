//! The summary a client's device publishes for its professionals.
//!
//! The day of the last session, the week's routine adherence and the active alerts.
//! Computed on the device (`Store::client_alerts`, adherence); the server
//! only stores the latest one and shows each part to professionals whose
//! live grants cover its category.

use serde::{Deserialize, Serialize};

use crate::common::{ErrorCode, GrantCategory, check};

/// Most alerts in one summary.
pub const ALERTS_MAX: usize = 32;

/// Kind of alert (`myos_core::alerts::AlertKind`, same codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// No session for a while.
    NoTraining,
    /// Marked imbalance in the last complete week.
    Imbalance,
    /// Weight moves away from the goal.
    WeightOffTrack,
    /// Effort rising at the same loads.
    EffortRising,
    /// Energy target missed on most logged days.
    DietOffPlan,
}

impl AlertKind {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::NoTraining => 1,
            Self::Imbalance => 2,
            Self::WeightOffTrack => 3,
            Self::EffortRising => 4,
            Self::DietOffPlan => 5,
        }
    }

    /// Kind of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::NoTraining),
            2 => Some(Self::Imbalance),
            3 => Some(Self::WeightOffTrack),
            4 => Some(Self::EffortRising),
            5 => Some(Self::DietOffPlan),
            _ => None,
        }
    }

    /// The category whose grant shows it.
    #[must_use]
    pub const fn category(self) -> GrantCategory {
        match self {
            Self::NoTraining | Self::Imbalance | Self::EffortRising => GrantCategory::Training,
            Self::WeightOffTrack => GrantCategory::Body,
            Self::DietOffPlan => GrantCategory::Diet,
        }
    }
}

/// One active alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    /// Kind.
    pub kind: AlertKind,
    /// The number behind it (days, band); 0 when the kind has none.
    pub value: i64,
    /// What it is about, when the kind says more: for an imbalance, the
    /// `myos_core::analysis::Rule` code of the finding (push over pull,
    /// quadriceps over hamstrings…).
    #[serde(default)]
    pub detail: Option<u16>,
    /// When the server first saw it in a summary (set by the server on
    /// reads, ignored when published).
    #[serde(default)]
    pub since_ms: Option<i64>,
}

/// One muscle of the week's body map in a summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapCell {
    /// `myos_core::muscle::Muscle` code.
    pub muscle: u16,
    /// 0 untrained, 1 under half the minimum, 2 under the minimum,
    /// 3 within the range, 4 above it.
    pub level: u8,
}

/// Most weeks of adherence in a summary.
pub const WEEKS_MAX: usize = 8;

/// Most map cells in a summary.
pub const MAP_MAX: usize = 32;

/// `PUT /v1/summary`: the device's current summary (replaces the last).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishSummary {
    /// Day of the last live session.
    pub last_session_day: Option<i32>,
    /// Routine adherence of the current week, basis points.
    pub week_adherence_bp: Option<u32>,
    /// Active alerts.
    pub alerts: Vec<Alert>,
    /// `myos_core::profile::Goal` code in force (training grant).
    #[serde(default)]
    pub goal: Option<u16>,
    /// Routine adherence of the last [`WEEKS_MAX`] weeks (the client's,
    /// see [`PublishSummary::week_first_day`]), oldest first
    /// (the current one last), basis points; `None` for a week without a
    /// followed routine. Four or more weeks before allow comparing a
    /// period with the one before it.
    #[serde(default)]
    pub adherence_weeks: Vec<Option<u32>>,
    /// This week's body map.
    #[serde(default)]
    pub map: Vec<MapCell>,
    /// Kinds trained (`myos_core::exercise::Modality` codes).
    #[serde(default)]
    pub kinds: Vec<u16>,
    /// First day of the client's current week (days since 1970-01-01):
    /// weeks start on the day the client chose, and every weekly figure
    /// here is one of the client's weeks.
    #[serde(default)]
    pub week_first_day: Option<i32>,
}

impl PublishSummary {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        let mut kinds: Vec<i16> = self.alerts.iter().map(|alert| alert.kind.code()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        check(
            self.alerts.len() <= ALERTS_MAX
                && kinds.len() == self.alerts.len()
                && self
                    .last_session_day
                    .is_none_or(|day| (0..=73_000).contains(&day))
                && self.week_adherence_bp.is_none_or(|bp| bp <= 10_000)
                && self
                    .week_first_day
                    .is_none_or(|day| (0..=73_000).contains(&day))
                && self.adherence_weeks.len() <= WEEKS_MAX
                && self
                    .adherence_weeks
                    .iter()
                    .flatten()
                    .all(|bp| *bp <= 10_000)
                && self.map.len() <= MAP_MAX
                && self.map.iter().all(|cell| cell.level <= 4)
                && self.kinds.len() <= 8,
        )
    }
}

/// A client's summary as a professional sees it: parts outside the live
/// grants are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientSummary {
    /// The client.
    pub client_id: uuid::Uuid,
    /// Day of the last session (training grant).
    pub last_session_day: Option<i32>,
    /// Week adherence (training grant).
    pub week_adherence_bp: Option<u32>,
    /// Alerts whose category is granted.
    pub alerts: Vec<Alert>,
    /// Published at.
    pub updated_at_ms: i64,
    /// Goal (training grant).
    #[serde(default)]
    pub goal: Option<u16>,
    /// Weeks of adherence, oldest first (training grant).
    #[serde(default)]
    pub adherence_weeks: Vec<Option<u32>>,
    /// This week's body map (training grant).
    #[serde(default)]
    pub map: Vec<MapCell>,
    /// Kinds trained (training grant).
    #[serde(default)]
    pub kinds: Vec<u16>,
    /// First day of the client's current week (training grant): the weeks
    /// above are the client's.
    #[serde(default)]
    pub week_first_day: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_and_ranges_are_refused() {
        use myos_core::alerts::AlertKind as Domain;
        use myos_core::code::Code as _;

        let alert = Alert {
            kind: AlertKind::Imbalance,
            value: 2,
            detail: Some(6),
            since_ms: None,
        };
        let summary = |alerts, bp| PublishSummary {
            week_first_day: None,
            goal: None,
            adherence_weeks: Vec::new(),
            map: Vec::new(),
            kinds: Vec::new(),
            last_session_day: Some(20_000),
            week_adherence_bp: bp,
            alerts,
        };
        assert!(summary(vec![alert], Some(9_000)).validate().is_ok());
        assert!(summary(vec![alert, alert], None).validate().is_err());
        assert!(summary(vec![], Some(10_001)).validate().is_err());
        for domain in [
            Domain::NoTraining,
            Domain::Imbalance,
            Domain::WeightOffTrack,
            Domain::EffortRising,
            Domain::DietOffPlan,
        ] {
            let code = i16::try_from(domain.code()).expect("small code");
            assert_eq!(AlertKind::from_code(code).map(AlertKind::code), Some(code));
        }
    }
}
