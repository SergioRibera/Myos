//! Body-weight trend and projection.
//!
//! The trend smooths daily weigh-ins with an exponentially weighted moving
//! average (10 % per day, decayed across gaps). The rate of change comes
//! from a least-squares line over the recent weigh-ins, with a 95 %
//! interval. The projection does not extend that line forever: body weight
//! approaches a new steady state when intake stays the same, with a
//! half-time of about a year (Hall et al. 2011), so the rate decays
//! exponentially. Everything is an estimate; every number is cited in
//! `docs/science/weight-projection.md`.
//!
//! Too few weigh-ins, an old last weigh-in, a goal in the other direction
//! or out of reach are typed outcomes, not errors.

#![expect(
    clippy::suboptimal_flops,
    reason = "plain formulas read like the cited ones; the precision gain is far below the estimate's uncertainty"
)]

use jiff::ToSpan;
use jiff::civil::Date;

use crate::ranges::Confidence;

/// Version of the trend and projection rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TrendModel {
    /// EWMA 0.1 per day, 42-day regression window, exponential approach
    /// with a one-year half-time.
    EwmaV1,
    /// v1 with Student's t up to 60 degrees of freedom (v1 used 1.96 past
    /// 30, so windows of 33 to 42 weigh-ins got a band slightly too narrow),
    /// and an intake mean that skips days a logged food lacks energy for.
    #[default]
    EwmaV2,
}

crate::codes!(TrendModel {
    EwmaV1 = 1,
    EwmaV2 = 2,
});

/// One weigh-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightSample {
    /// Day on the user's clock.
    pub day: Date,
    /// Body weight in grams.
    pub grams: u32,
}

/// A point of the smoothed trend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrendPoint {
    /// Day with a weigh-in.
    pub day: Date,
    /// Mean of that day's weigh-ins, kg.
    pub weight_kg: f64,
    /// Smoothed weight, kg.
    pub trend_kg: f64,
}

/// A value with its 95 % interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// Central estimate.
    pub mid: f64,
    /// Lower bound.
    pub low: f64,
    /// Upper bound.
    pub high: f64,
}

/// Average energy logged per day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Intake {
    /// Mean kcal per day over the days with complete detailed logs.
    pub kcal_per_day: f64,
    /// Days averaged.
    pub days: u16,
}

/// The weight target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeightTarget {
    /// Target, kg.
    pub kg: f64,
    /// Day the user wants to reach it by.
    pub by: Option<Date>,
}

/// Projected weight on a day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedPoint {
    /// Day.
    pub day: Date,
    /// Weight, kg.
    pub kg: Band,
}

/// Where the goal stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalOutlook {
    /// No weight goal.
    NoGoal,
    /// The fitted weight of today (the regression's level, not the EWMA
    /// trend) is within [`TrendModel::REACHED_KG`] of the target.
    Reached,
    /// The rate's interval includes zero: no direction yet.
    Stalled,
    /// Weight is moving away from the target.
    WrongDirection,
    /// At the current pace weight levels off before the target.
    OutOfReach,
    /// Expected to reach it.
    Eta {
        /// Central estimate.
        day: Date,
        /// With the faster end of the rate's interval.
        earliest: Date,
        /// With the slower end; `None` when that end never reaches it.
        latest: Option<Date>,
        /// Whether the central estimate is on or before the goal's date.
        on_time: Option<bool>,
    },
}

/// Energy balance implied by the trend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnergyBalance {
    /// Change of daily intake from the steady state of today's weight
    /// (negative = deficit), kcal per day.
    pub imbalance_kcal_per_day: Band,
    /// Logged intake, when there is enough.
    pub intake: Option<Intake>,
    /// Intake minus the imbalance: an estimate of expenditure.
    pub expenditure_kcal_per_day: Option<Band>,
}

/// The projection.
#[derive(Debug, Clone, PartialEq)]
pub struct Projection {
    /// Rules used.
    pub model: TrendModel,
    /// Last day with a weigh-in.
    pub as_of: Date,
    /// Smoothed weight on that day, kg.
    pub trend_kg: f64,
    /// Fitted weight on that day (start of the projection), kg.
    pub level_kg: Band,
    /// Rate of change, kg per week.
    pub rate_kg_per_week: Band,
    /// Days with weigh-ins in the window.
    pub points: u16,
    /// Days between the first and last weigh-in of the window.
    pub span_days: u16,
    /// How far to trust it.
    pub confidence: Confidence,
    /// Projected weight 4, 8, 12 and 26 weeks ahead.
    pub horizon: Vec<ProjectedPoint>,
    /// Goal.
    pub goal: GoalOutlook,
    /// Energy balance behind the rate.
    pub energy: EnergyBalance,
}

/// Trend and projection, or why there is none.
#[derive(Debug, Clone, PartialEq)]
pub enum WeightOutlook {
    /// No weigh-in at all.
    NoData,
    /// Not enough weigh-ins in the window.
    TooFewPoints {
        /// Days with weigh-ins in the window.
        have: u16,
        /// Days needed.
        need: u16,
        /// Days spanned.
        span_days: u16,
        /// Span needed.
        need_span: u16,
    },
    /// The last weigh-in is too old to project from.
    Stale {
        /// Last day with a weigh-in.
        last: Date,
    },
    /// A projection.
    Projected(Projection),
}

/// Two-sided 95 % Student t (0.975 quantile) for 1 ..= 60 degrees of
/// freedom, to three decimals (standard tables; the 42-day window gives at
/// most 41).
const T95: [f64; 60] = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160,
    2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056,
    2.052, 2.048, 2.045, 2.042, 2.040, 2.037, 2.035, 2.032, 2.030, 2.028, 2.026, 2.024, 2.023,
    2.021, 2.020, 2.018, 2.017, 2.015, 2.014, 2.013, 2.012, 2.011, 2.010, 2.009, 2.008, 2.007,
    2.006, 2.005, 2.004, 2.003, 2.002, 2.002, 2.001, 2.000,
];

/// The 0.975 quantile of the normal distribution.
const Z975: f64 = 1.959_964;

/// Student t for `df` degrees of freedom: the table, then the
/// Cornish-Fisher expansion `z + (z³ + z) / 4ν + (5z⁵ + 16z³ + 3z) / 96ν²`
/// (within 0.001 of the exact value past 60).
fn t95(df: usize) -> f64 {
    if let Some(value) = df.checked_sub(1).and_then(|at| T95.get(at)) {
        return *value;
    }
    #[expect(clippy::cast_precision_loss, reason = "degrees of freedom are small")]
    let nu = df.max(1) as f64;
    let z = Z975;
    z + (z.powi(3) + z) / (4.0 * nu)
        + (5.0 * z.powi(5) + 16.0 * z.powi(3) + 3.0 * z) / (96.0 * nu * nu)
}

fn days_between(from: Date, to: Date) -> i64 {
    from.until(to).map_or(0, |span| i64::from(span.get_days()))
}

fn add_days(day: Date, days: i64) -> Option<Date> {
    day.checked_add(days.days()).ok()
}

fn count(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

#[expect(clippy::cast_precision_loss, reason = "day counts are small")]
const fn as_f64(value: i64) -> f64 {
    value as f64
}

/// One kg of eventual weight change per 100 kJ/day of intake change
/// (Hall et al. 2011), in kcal per day per kg.
const KCAL_PER_DAY_PER_KG: f64 = 100.0 / 4.184;

impl TrendModel {
    /// Smoothing per day.
    pub const ALPHA: f64 = 0.1;
    /// Days of weigh-ins the rate is fitted on.
    pub const WINDOW_DAYS: i64 = 42;
    /// Days with weigh-ins the fit needs.
    pub const MIN_POINTS: u16 = 8;
    /// Days the weigh-ins must span.
    pub const MIN_SPAN_DAYS: u16 = 14;
    /// A last weigh-in older than this is stale.
    pub const STALE_DAYS: i64 = 14;
    /// Distance to the target counted as reached, kg (below daily
    /// fluctuation).
    pub const REACHED_KG: f64 = 0.3;
    /// Half-time of the approach to a new steady state, days.
    pub const HALF_TIME_DAYS: f64 = 365.25;
    /// Furthest goal date projected, days.
    pub const MAX_ETA_DAYS: i64 = 5 * 365;

    /// Time constant of the approach, days.
    #[must_use]
    pub fn tau_days(self) -> f64 {
        Self::HALF_TIME_DAYS / std::f64::consts::LN_2
    }

    /// Smoothed trend of `samples` (any order; several on a day are
    /// averaged). Over a gap of `g` days the smoothing is `1 − 0.9^g`.
    #[must_use]
    pub fn trend(self, samples: &[WeightSample]) -> Vec<TrendPoint> {
        let days = daily_means(samples);
        let mut out: Vec<TrendPoint> = Vec::with_capacity(days.len());
        for (day, kg) in days {
            let trend_kg = out.last().map_or(kg, |previous| {
                let gap = days_between(previous.day, day).max(1);
                let alpha = 1.0 - (1.0 - Self::ALPHA).powi(i32::try_from(gap).unwrap_or(i32::MAX));
                previous.trend_kg + alpha * (kg - previous.trend_kg)
            });
            out.push(TrendPoint {
                day,
                weight_kg: kg,
                trend_kg,
            });
        }
        out
    }

    /// Trend, rate and projection on `today`.
    #[must_use]
    pub fn outlook(
        self,
        samples: &[WeightSample],
        target: Option<WeightTarget>,
        intake: Option<Intake>,
        today: Date,
    ) -> WeightOutlook {
        let trend = self.trend(
            &samples
                .iter()
                .copied()
                .filter(|sample| sample.day <= today)
                .collect::<Vec<_>>(),
        );
        let Some(last) = trend.last() else {
            return WeightOutlook::NoData;
        };
        if days_between(last.day, today) > Self::STALE_DAYS {
            return WeightOutlook::Stale { last: last.day };
        }
        let window: Vec<&TrendPoint> = trend
            .iter()
            .filter(|point| days_between(point.day, last.day) < Self::WINDOW_DAYS)
            .collect();
        let span = window
            .first()
            .map_or(0, |first| days_between(first.day, last.day));
        let (have, span_days) = (count(window.len()), u16::try_from(span).unwrap_or(u16::MAX));
        if have < Self::MIN_POINTS || span_days < Self::MIN_SPAN_DAYS {
            return WeightOutlook::TooFewPoints {
                have,
                need: Self::MIN_POINTS,
                span_days,
                need_span: Self::MIN_SPAN_DAYS,
            };
        }
        let Some(fit) = Fit::new(self, &window, last.day) else {
            return WeightOutlook::TooFewPoints {
                have,
                need: Self::MIN_POINTS,
                span_days,
                need_span: Self::MIN_SPAN_DAYS,
            };
        };
        let confidence = if have >= 20 && span_days >= 28 {
            Confidence::High
        } else if have >= 12 {
            Confidence::Moderate
        } else {
            Confidence::Low
        };
        let tau = self.tau_days();
        let rate = fit.rate;
        let horizon = [28, 56, 84, 182]
            .into_iter()
            .filter_map(|days| {
                let day = add_days(last.day, days)?;
                let reach = tau * (1.0 - (-as_f64(days) / tau).exp());
                let ends = [
                    fit.level.low + rate.low * reach,
                    fit.level.high + rate.low * reach,
                    fit.level.low + rate.high * reach,
                    fit.level.high + rate.high * reach,
                ];
                Some(ProjectedPoint {
                    day,
                    kg: Band {
                        mid: fit.level.mid + rate.mid * reach,
                        low: ends.iter().copied().fold(f64::INFINITY, f64::min),
                        high: ends.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    },
                })
            })
            .collect();
        let imbalance = Band {
            mid: KCAL_PER_DAY_PER_KG * rate.mid * tau,
            low: KCAL_PER_DAY_PER_KG * rate.low * tau,
            high: KCAL_PER_DAY_PER_KG * rate.high * tau,
        };
        let expenditure = intake.map(|intake| Band {
            mid: intake.kcal_per_day - imbalance.mid,
            low: intake.kcal_per_day - imbalance.high,
            high: intake.kcal_per_day - imbalance.low,
        });
        WeightOutlook::Projected(Projection {
            model: self,
            as_of: last.day,
            trend_kg: last.trend_kg,
            level_kg: fit.level,
            rate_kg_per_week: Band {
                mid: rate.mid * 7.0,
                low: rate.low * 7.0,
                high: rate.high * 7.0,
            },
            points: have,
            span_days,
            confidence,
            horizon,
            goal: self.goal(last.day, fit.level.mid, rate, target),
            energy: EnergyBalance {
                imbalance_kcal_per_day: imbalance,
                intake,
                expenditure_kcal_per_day: expenditure,
            },
        })
    }

    /// Days until `distance` kg is covered at `rate` kg/day under the
    /// exponential approach; `None` when weight levels off first.
    fn days_to(self, distance: f64, rate: f64) -> Option<i64> {
        let tau = self.tau_days();
        if rate == 0.0 || distance / rate <= 0.0 {
            return None;
        }
        let fraction = distance / (rate * tau);
        if fraction >= 1.0 {
            return None;
        }
        let days = (-tau * (1.0 - fraction).ln()).ceil();
        #[expect(clippy::cast_possible_truncation, reason = "bounded below")]
        let days = days as i64;
        (days <= Self::MAX_ETA_DAYS).then_some(days)
    }

    fn goal(
        self,
        as_of: Date,
        level: f64,
        rate: Band,
        target: Option<WeightTarget>,
    ) -> GoalOutlook {
        let Some(target) = target else {
            return GoalOutlook::NoGoal;
        };
        let distance = target.kg - level;
        if distance.abs() <= Self::REACHED_KG {
            return GoalOutlook::Reached;
        }
        if rate.low <= 0.0 && rate.high >= 0.0 {
            return GoalOutlook::Stalled;
        }
        if distance.signum() != rate.mid.signum() {
            return GoalOutlook::WrongDirection;
        }
        let (fast, slow) = if rate.mid > 0.0 {
            (rate.high, rate.low)
        } else {
            (rate.low, rate.high)
        };
        let Some(days) = self.days_to(distance, rate.mid) else {
            return GoalOutlook::OutOfReach;
        };
        let (Some(day), Some(earliest)) = (
            add_days(as_of, days),
            self.days_to(distance, fast)
                .and_then(|days| add_days(as_of, days)),
        ) else {
            return GoalOutlook::OutOfReach;
        };
        let latest = self
            .days_to(distance, slow)
            .and_then(|days| add_days(as_of, days));
        GoalOutlook::Eta {
            day,
            earliest,
            latest,
            on_time: target.by.map(|by| day <= by),
        }
    }
}

/// Daily means of the samples, oldest first.
fn daily_means(samples: &[WeightSample]) -> Vec<(Date, f64)> {
    let mut days: std::collections::BTreeMap<Date, (f64, u32)> = std::collections::BTreeMap::new();
    for sample in samples {
        let entry = days.entry(sample.day).or_default();
        entry.0 += f64::from(sample.grams) / 1_000.0;
        entry.1 += 1;
    }
    days.into_iter()
        .map(|(day, (sum, n))| (day, sum / f64::from(n)))
        .collect()
}

/// Least-squares line of weight over days, evaluated at the last day.
struct Fit {
    /// Fitted weight on the last day, kg.
    level: Band,
    /// Slope, kg per day.
    rate: Band,
}

impl Fit {
    fn new(model: TrendModel, points: &[&TrendPoint], last: Date) -> Option<Self> {
        let n = points.len();
        if n < 3 {
            return None;
        }
        let xs: Vec<f64> = points
            .iter()
            .map(|point| as_f64(days_between(last, point.day)))
            .collect();
        let ys: Vec<f64> = points.iter().map(|point| point.weight_kg).collect();
        let nf = as_f64(i64::try_from(n).ok()?);
        let mean_x = xs.iter().sum::<f64>() / nf;
        let mean_y = ys.iter().sum::<f64>() / nf;
        let sxx: f64 = xs.iter().map(|x| (x - mean_x).powi(2)).sum();
        if sxx <= 0.0 {
            return None;
        }
        let sxy: f64 = xs
            .iter()
            .zip(&ys)
            .map(|(x, y)| (x - mean_x) * (y - mean_y))
            .sum();
        let slope = sxy / sxx;
        let intercept = mean_y - slope * mean_x;
        let sse: f64 = xs
            .iter()
            .zip(&ys)
            .map(|(x, y)| (y - intercept - slope * x).powi(2))
            .sum();
        let s2 = sse / (nf - 2.0);
        let t = match model {
            // v1 read the table up to 30 degrees of freedom, 1.96 after.
            TrendModel::EwmaV1 if n - 2 > 30 => 1.96,
            TrendModel::EwmaV1 | TrendModel::EwmaV2 => t95(n - 2),
        };
        let se_slope = (s2 / sxx).sqrt();
        // x = 0 is the last day.
        let se_level = (s2 * (1.0 / nf + mean_x * mean_x / sxx)).sqrt();
        Some(Self {
            level: Band {
                mid: intercept,
                low: intercept - t * se_level,
                high: intercept + t * se_level,
            },
            rate: Band {
                mid: slope,
                low: slope - t * se_slope,
                high: slope + t * se_slope,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::t95;

    #[test]
    fn student_t_covers_the_whole_window() {
        assert!((t95(1) - 12.706).abs() < 1e-9);
        assert!((t95(30) - 2.042).abs() < 1e-9);
        // 40 weigh-ins over the 42-day window: no longer 1.96.
        assert!((t95(38) - 2.024).abs() < 1e-9);
        assert!((t95(60) - 2.000).abs() < 1e-9);
        // Past the table the expansion joins it smoothly.
        assert!((t95(61) - 2.000).abs() < 0.001);
        assert!((t95(120) - 1.980).abs() < 0.001);
        assert!(t95(10_000) > 1.96);
    }
}
