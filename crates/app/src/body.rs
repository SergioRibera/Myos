//! Body: weigh-ins and measurements, the weight trend, the projection
//! toward the body goal.

use std::sync::Arc;

use jiff::civil::Date;
use myos_core::body::{BodyGoal, BodyMeasurement, MeasurementId, MeasurementKind};
use myos_core::projection::TrendPoint;
use myos_core::projection::WeightOutlook;
use myos_core::session::Side;
use myos_core::volume::DaySpan;

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// Days of weight shown by default.
pub const WEIGHT_DAYS: i64 = 90;

/// The weight screen.
#[derive(Debug, Clone, PartialEq)]
pub struct WeightView {
    /// Weigh-ins with the smoothed trend, oldest first.
    pub trend: Vec<TrendPoint>,
    /// Where the trend leads and when the goal is reached.
    pub outlook: WeightOutlook,
    /// The weight goal in force.
    pub goal: Option<BodyGoal>,
}

/// Days searched for the latest measurement of each kind.
pub const MEASUREMENT_DAYS: i64 = 365;
/// Days the weight change on Yo spans.
pub const CHANGE_DAYS: i64 = 30;

/// Yo's body card: the latest of each measurement and the weight change.
#[derive(Debug, Clone, PartialEq)]
pub struct BodySummary {
    /// Latest measurement of each kind and side, newest first.
    pub latest: Vec<BodyMeasurement>,
    /// Change of the smoothed weight over the last [`CHANGE_DAYS`], kg
    /// (from the first trend point inside them); `None` with fewer than two
    /// weigh-ins there.
    pub weight_change_kg: Option<f64>,
}

impl BodySummary {
    /// The latest measurement of `kind` (either side for lateral kinds).
    #[must_use]
    pub fn latest(&self, kind: MeasurementKind) -> Option<&BodyMeasurement> {
        self.latest
            .iter()
            .find(|measurement| measurement.kind == kind)
    }
}

/// Body use cases.
#[derive(Debug)]
pub struct Body<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Body<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Weight over the last 90 days, the trend and the projection.
    #[must_use]
    pub fn weight(&self) -> Screen<WeightView> {
        if let Err(error) = self.core.refresh_derived() {
            return Screen::Failed(error.user_error());
        }
        let today = self.core.clock().today();
        let first = today
            .checked_sub(jiff::Span::new().days(WEIGHT_DAYS))
            .unwrap_or(today);
        let result = self.core.db.read("read weight", |store| {
            let span = DaySpan::new(first, today).ok_or(myos_store::Error::OutOfRange("span"))?;
            Ok(WeightView {
                trend: store.weight_trend(span)?,
                outlook: store.weight_outlook(today)?,
                goal: store.body_goal_on(MeasurementKind::Weight, today)?,
            })
        });
        Screen::from_result_or_empty(result, |view: &WeightView| {
            view.trend.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Measurements of `kind` in `span`, oldest first.
    #[must_use]
    pub fn measurements(
        &self,
        kind: MeasurementKind,
        span: DaySpan,
    ) -> Screen<Vec<(MeasurementId, BodyMeasurement)>> {
        let result = self.core.db.read("read measurements", |store| {
            let mut rows = store.measurements(kind, span)?.measurements;
            rows.sort_by_key(|(_, measurement)| measurement.measured_at);
            Ok(rows)
        });
        Screen::from_result_or_empty(result, |rows: &Vec<_>| {
            rows.is_empty().then_some(Empty::NothingInPeriod)
        })
    }

    /// The latest of each measurement over the last
    /// [`MEASUREMENT_DAYS`] and the weight change over [`CHANGE_DAYS`].
    #[must_use]
    pub fn summary(&self) -> Screen<BodySummary> {
        if let Err(error) = self.core.refresh_derived() {
            return Screen::Failed(error.user_error());
        }
        let today = self.core.clock().today();
        let back = |days: i64| {
            today
                .checked_sub(jiff::Span::new().days(days))
                .unwrap_or(today)
        };
        let result = self.core.db.read("read body summary", |store| {
            let span = DaySpan::new(back(MEASUREMENT_DAYS), today)
                .ok_or(myos_store::Error::OutOfRange("span"))?;
            let mut latest: Vec<BodyMeasurement> = Vec::new();
            for kind in MeasurementKind::ALL {
                let rows = store.measurements(kind, span)?.measurements;
                for side in [None, Some(Side::Left), Some(Side::Right)] {
                    if let Some((_, newest)) = rows
                        .iter()
                        .filter(|(_, measurement)| measurement.side == side)
                        .max_by_key(|(_, measurement)| measurement.measured_at)
                    {
                        latest.push(newest.clone());
                    }
                }
            }
            latest.sort_by_key(|measurement| std::cmp::Reverse(measurement.measured_at));
            let recent = DaySpan::new(back(CHANGE_DAYS), today)
                .ok_or(myos_store::Error::OutOfRange("span"))?;
            let trend = store.weight_trend(recent)?;
            let weight_change_kg = match (trend.first(), trend.last()) {
                (Some(first), Some(last)) if trend.len() >= 2 => {
                    Some(last.trend_kg - first.trend_kg)
                }
                _ => None,
            };
            Ok(BodySummary {
                latest,
                weight_change_kg,
            })
        });
        Screen::from_result_or_empty(result, |summary: &BodySummary| {
            summary.latest.is_empty().then_some(Empty::NothingYet)
        })
    }

    /// Record several measurements taken together (a weigh-in with tape
    /// measurements): each is checked first, so none is saved when one is
    /// refused.
    pub fn record_all(&self, measurements: &[BodyMeasurement]) -> Result<(), AppError> {
        for measurement in measurements {
            measurement.validate().map_err(|_| AppError::Invalid {
                field: "measurement",
            })?;
        }
        let offset = self.core.clock().offset_min();
        self.core.db.write("record measurements", |store| {
            for measurement in measurements {
                store.record_measurement(measurement, offset)?;
            }
            Ok(())
        })
    }

    /// Record a measurement.
    pub fn record(&self, measurement: &BodyMeasurement) -> Result<MeasurementId, AppError> {
        measurement.validate().map_err(|_| AppError::Invalid {
            field: "measurement",
        })?;
        let offset = self.core.clock().offset_min();
        self.core.db.write("record measurement", |store| {
            store.record_measurement(measurement, offset)
        })
    }

    /// Delete a measurement.
    pub fn delete(&self, id: MeasurementId) -> Result<(), AppError> {
        self.core
            .db
            .write("delete measurement", |store| store.delete_measurement(id))
    }

    /// Set a body goal.
    pub fn set_goal(&self, goal: &BodyGoal) -> Result<(), AppError> {
        self.core
            .db
            .write("set body goal", |store| store.set_body_goal(goal))
    }

    /// End the goal of `kind` that starts on `from`.
    pub fn delete_goal(&self, kind: MeasurementKind, from: Date) -> Result<(), AppError> {
        self.core.db.write("delete body goal", |store| {
            store.delete_body_goal(kind, from)
        })
    }
}
