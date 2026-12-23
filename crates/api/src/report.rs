//! A progress report a professional sends a client (`DeliveryKind::Report`,
//! DP4).
//!
//! Built on the professional's device from the client's shared data; each
//! section belongs to one consent category and the server refuses a report
//! with a section whose category the professional holds no live grant of.
//! The professional's own comments need no grant. Sent as JSON.

use serde::{Deserialize, Serialize};

use crate::common::{ErrorCode, GrantCategory, check, valid_text};
use crate::summary::MapCell;

/// Version of the report layout.
pub const REPORT_VERSION: u16 = 1;
/// Most lifts in the strength section.
pub const LIFTS_MAX: usize = 12;
/// Most comments.
pub const COMMENTS_MAX: usize = 4;
/// Longest heading of a comment or name of a lift.
pub const HEADING_MAX: usize = 80;
/// Longest comment body.
pub const COMMENT_BODY_MAX: usize = 2000;
/// Longest period of a report, in days.
pub const PERIOD_MAX_DAYS: i32 = 366;

/// The report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Layout version ([`REPORT_VERSION`]).
    pub version: u16,
    /// First day of the period (days since 1970-01-01).
    pub first_day: i32,
    /// Last day of the period, included.
    pub last_day: i32,
    /// Who wrote it, as the professional's profile names them.
    pub professional_name: String,
    /// Their organization, if the link belongs to one.
    #[serde(default)]
    pub org_name: Option<String>,
    /// How the professional names the client on the link.
    #[serde(default)]
    pub client_name: Option<String>,
    /// Sections, in the order chosen.
    pub sections: Vec<ReportSection>,
    /// The professional's comments ("Lo que vimos", "Próximo mes").
    pub comments: Vec<ReportComment>,
}

/// One part of a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReportSection {
    /// The body map of the period (training).
    Map {
        /// Muscles and their level, as in summaries.
        cells: Vec<MapCell>,
    },
    /// Estimated one-rep maximum of the main lifts, start and end of the
    /// period (training).
    Strength {
        /// Lifts.
        lifts: Vec<LiftChange>,
    },
    /// Routine adherence of the period (training).
    Adherence {
        /// Sessions logged.
        sessions: u32,
        /// Days the followed routine planned, when it plans weekdays.
        planned_days: Option<u32>,
        /// Done sets over planned sets, basis points.
        sets_bp: Option<u32>,
    },
    /// Body weight trend (body).
    Body {
        /// Trend at the start, grams.
        start_g: Option<u32>,
        /// Trend at the end, grams.
        end_g: Option<u32>,
    },
    /// Food logging against the plan (diet).
    Diet {
        /// Days with meals logged.
        days_logged: u32,
        /// Mean energy of those days, kcal.
        mean_kcal: Option<u32>,
        /// Energy target of the plan in force, kcal.
        target_kcal: Option<u32>,
        /// Days within the plan's energy target over days judged, basis
        /// points.
        on_plan_bp: Option<u32>,
    },
}

impl ReportSection {
    /// The category whose grant the section needs.
    #[must_use]
    pub const fn category(&self) -> GrantCategory {
        match self {
            Self::Map { .. } | Self::Strength { .. } | Self::Adherence { .. } => {
                GrantCategory::Training
            }
            Self::Body { .. } => GrantCategory::Body,
            Self::Diet { .. } => GrantCategory::Diet,
        }
    }

    /// Position of the kind, to find repeats.
    const fn order(&self) -> u8 {
        match self {
            Self::Map { .. } => 0,
            Self::Strength { .. } => 1,
            Self::Adherence { .. } => 2,
            Self::Body { .. } => 3,
            Self::Diet { .. } => 4,
        }
    }

    fn valid(&self) -> bool {
        match self {
            Self::Map { cells } => {
                cells.len() <= crate::summary::MAP_MAX && cells.iter().all(|cell| cell.level <= 4)
            }
            Self::Strength { lifts } => {
                lifts.len() <= LIFTS_MAX
                    && lifts.iter().all(|lift| {
                        valid_text(&lift.name, HEADING_MAX)
                            && lift.start_g.is_none_or(|g| g <= 1_000_000)
                            && lift.end_g.is_none_or(|g| g <= 1_000_000)
                    })
            }
            Self::Adherence {
                sets_bp,
                sessions,
                planned_days,
            } => {
                sets_bp.is_none_or(|bp| bp <= 10_000)
                    && *sessions <= 2_000
                    && planned_days.is_none_or(|days| days <= 2_000)
            }
            Self::Body { start_g, end_g } => {
                start_g.is_none_or(|g| g <= 700_000) && end_g.is_none_or(|g| g <= 700_000)
            }
            Self::Diet {
                days_logged,
                mean_kcal,
                target_kcal,
                on_plan_bp,
            } => {
                *days_logged <= 400
                    && mean_kcal.is_none_or(|kcal| kcal <= 20_000)
                    && target_kcal.is_none_or(|kcal| kcal <= 20_000)
                    && on_plan_bp.is_none_or(|bp| bp <= 10_000)
            }
        }
    }
}

/// A lift's estimated one-rep maximum at the start and end of the period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiftChange {
    /// Name of the exercise, in the professional's language.
    pub name: String,
    /// Estimate at the start, grams.
    pub start_g: Option<u32>,
    /// Estimate at the end, grams.
    pub end_g: Option<u32>,
}

/// One comment of the professional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportComment {
    /// Heading.
    pub heading: String,
    /// Text.
    pub body: String,
}

impl Report {
    /// Categories the sections need, sorted, without repeats.
    #[must_use]
    pub fn categories(&self) -> Vec<GrantCategory> {
        let mut categories: Vec<GrantCategory> =
            self.sections.iter().map(ReportSection::category).collect();
        categories.sort_unstable();
        categories.dedup();
        categories
    }

    /// Check the limits: a known version, a period of at most a year, at
    /// most one section of each kind, plausible numbers and texts.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        let mut kinds: Vec<u8> = self.sections.iter().map(ReportSection::order).collect();
        let sections = kinds.len();
        kinds.sort_unstable();
        kinds.dedup();
        check(
            self.version == REPORT_VERSION
                && self.first_day >= 0
                && self.first_day <= self.last_day
                && self.last_day - self.first_day < PERIOD_MAX_DAYS
                && valid_text(&self.professional_name, HEADING_MAX)
                && self
                    .org_name
                    .as_deref()
                    .is_none_or(|name| valid_text(name, HEADING_MAX))
                && self
                    .client_name
                    .as_deref()
                    .is_none_or(|name| valid_text(name, crate::links::CLIENT_NAME_MAX))
                && kinds.len() == sections
                && !(self.sections.is_empty() && self.comments.is_empty())
                && self.sections.iter().all(ReportSection::valid)
                && self.comments.len() <= COMMENTS_MAX
                && self.comments.iter().all(|comment| {
                    valid_text(&comment.heading, HEADING_MAX)
                        && valid_text(&comment.body, COMMENT_BODY_MAX)
                }),
        )
    }

    /// Encode as the delivery content.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ErrorCode> {
        serde_json::to_vec(self).map_err(|_| ErrorCode::InvalidRequest)
    }

    /// Decode a delivery's content.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ErrorCode> {
        serde_json::from_slice(bytes).map_err(|_| ErrorCode::InvalidRequest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            version: REPORT_VERSION,
            first_day: 20_400,
            last_day: 20_430,
            professional_name: "Martina Ruiz".to_owned(),
            org_name: Some("FitBox".to_owned()),
            client_name: Some("Sofía".to_owned()),
            sections: vec![
                ReportSection::Body {
                    start_g: Some(64_000),
                    end_g: Some(63_200),
                },
                ReportSection::Adherence {
                    sessions: 12,
                    planned_days: Some(16),
                    sets_bp: Some(8_100),
                },
            ],
            comments: vec![ReportComment {
                heading: "Lo que vimos".to_owned(),
                body: "Fuerza en alza.".to_owned(),
            }],
        }
    }

    #[test]
    fn round_trip_and_categories() {
        let report = report();
        assert!(report.validate().is_ok());
        let bytes = report.to_bytes().expect("encodes");
        assert_eq!(Report::from_bytes(&bytes), Ok(report.clone()));
        assert_eq!(
            report.categories(),
            vec![GrantCategory::Training, GrantCategory::Body]
        );
    }

    #[test]
    fn limits_are_checked() {
        let mut twice = report();
        twice.sections.push(ReportSection::Body {
            start_g: None,
            end_g: None,
        });
        assert!(twice.validate().is_err());
        let mut long = report();
        long.last_day = long.first_day + PERIOD_MAX_DAYS;
        assert!(long.validate().is_err());
        let mut empty = report();
        empty.sections.clear();
        empty.comments.clear();
        assert!(empty.validate().is_err());
        let mut odd = report();
        odd.sections = vec![ReportSection::Adherence {
            sessions: 1,
            planned_days: None,
            sets_bp: Some(10_001),
        }];
        assert!(odd.validate().is_err());
        assert!(Report::from_bytes(b"{}").is_err());
    }
}
