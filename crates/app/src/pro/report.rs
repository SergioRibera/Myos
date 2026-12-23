//! DP4's report, composed from a client's copy: only the sections whose
//! category the client shares can be asked for (the server checks again).
//!
//! - Body map: each muscle's mean weekly volume over the period's ISO
//!   weeks against its range in the last of them.
//! - Strength: the estimated one-rep maximum of the most trained lifts at
//!   the start (the last estimate before the period, else the first in it)
//!   and at the end.
//! - Adherence: sessions, planned days of the followed routine and sets
//!   done over planned ([`super::grid`]).
//! - Body: the weight trend at the first and last weigh-in of the period.
//! - Diet: days with meals, mean energy of the days fully logged in
//!   detail, the plan's energy target and the share of judged days within
//!   it.

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use myos_api::GrantCategory;
use myos_api::report::{LiftChange, ReportSection};
use myos_api::summary::MapCell;
use myos_core::code::Code as _;
use myos_core::diet::Nutrient;
use myos_core::exercise::ExerciseId;
use myos_core::muscle::Muscle;
use myos_core::records::RecordKind;
use myos_core::session::SetKind;
use myos_core::volume::DaySpan;
use myos_store::Store;

use crate::training::{MuscleLoad, RangeStatus, muscle_loads};

/// Lifts in the strength section.
pub const LIFTS: usize = 5;

/// A part the professional can put in a report (D4's "Secciones").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReportPart {
    /// "Mapa muscular".
    Map,
    /// "Progresión de fuerza".
    Strength,
    /// "Cuerpo y medidas".
    Body,
    /// "Alimentación".
    Diet,
    /// "Cumplimiento del plan".
    Adherence,
}

impl ReportPart {
    /// Every part, in the board's order.
    pub const ALL: [Self; 5] = [
        Self::Map,
        Self::Strength,
        Self::Body,
        Self::Diet,
        Self::Adherence,
    ];

    /// The category the client must share for it.
    #[must_use]
    pub const fn category(self) -> GrantCategory {
        match self {
            Self::Map | Self::Strength | Self::Adherence => GrantCategory::Training,
            Self::Body => GrantCategory::Body,
            Self::Diet => GrantCategory::Diet,
        }
    }
}

/// A muscle's map level from its mean volume and range
/// (`myos_api::summary::MapCell::level`).
fn level(volume: f64, range: Option<(f64, f64, f64)>, status: RangeStatus) -> u8 {
    if volume <= 0.0 {
        return 0;
    }
    match (range, status) {
        (Some((min, _, _)), _) if volume < min / 2.0 => 1,
        (Some((min, _, _)), _) if volume < min => 2,
        (Some((_, _, upper)), _) if volume > upper => 4,
        (Some(_), _) | (None, RangeStatus::Within | RangeStatus::NoRange | RangeStatus::Below) => 3,
        (None, RangeStatus::Above) => 4,
    }
}

/// The weeks (the client's, starting on `start`) touching `period`, each
/// by a day in it.
fn weeks_of(period: DaySpan, start: jiff::civil::Weekday) -> Vec<Date> {
    let mut weeks = Vec::new();
    let mut day = period.first();
    while day <= period.last() {
        weeks.push(day);
        match DaySpan::week_of(day, start).last().tomorrow() {
            Ok(next) => day = next,
            Err(_) => break,
        }
    }
    weeks
}

fn map(store: &Store, period: DaySpan, today: Date) -> Result<ReportSection, myos_store::Error> {
    let catalog = store.catalog()?;
    let mut sums: BTreeMap<Muscle, f64> = BTreeMap::new();
    let mut last: Vec<MuscleLoad> = Vec::new();
    let weeks = weeks_of(period, store.week_start()?);
    for day in &weeks {
        let analysis = store.analyze_week(*day, today, &catalog)?;
        let report = store.cached_week(*day)?;
        let loads = muscle_loads(report.as_ref(), &analysis);
        for load in &loads {
            *sums.entry(load.muscle).or_default() += load.volume;
        }
        last = loads;
    }
    let count = f64::from(u32::try_from(weeks.len().max(1)).unwrap_or(u32::MAX));
    let cells = last
        .iter()
        .map(|load| MapCell {
            muscle: load.muscle.code(),
            level: level(
                sums.get(&load.muscle).copied().unwrap_or(0.0) / count,
                load.range,
                load.status,
            ),
        })
        .take(myos_api::summary::MAP_MAX)
        .collect();
    Ok(ReportSection::Map { cells })
}

fn strength(
    store: &Store,
    period: DaySpan,
    language: &str,
) -> Result<ReportSection, myos_store::Error> {
    let mut sets: HashMap<ExerciseId, u32> = HashMap::new();
    for session in store.sessions_in(period)?.sessions {
        for set in &session.sets {
            if set.kind != SetKind::Warmup && set.load.is_some() {
                *sets.entry(set.exercise).or_default() += 1;
            }
        }
    }
    let mut ranked: Vec<(ExerciseId, u32)> = sets.into_iter().collect();
    ranked.sort_by_key(|(exercise, count)| (std::cmp::Reverse(*count), exercise.uuid()));
    let ids: Vec<ExerciseId> = ranked.iter().map(|(exercise, _)| *exercise).collect();
    let names = store.exercise_names(&ids, language)?;
    let mut lifts = Vec::new();
    for exercise in ids {
        let estimates: Vec<(Date, i64)> = store
            .record_progress(exercise)?
            .into_iter()
            .filter(|record| record.key.kind == RecordKind::OneRepMax)
            .map(|record| (record.day, record.value))
            .collect();
        let before = estimates
            .iter()
            .filter(|(day, _)| *day < period.first())
            .max_by_key(|(day, value)| (*day, *value));
        let within: Vec<&(Date, i64)> = estimates
            .iter()
            .filter(|(day, _)| period.contains(*day))
            .collect();
        let start = before.or_else(|| within.first().copied());
        let end = within
            .iter()
            .max_by_key(|(day, _)| *day)
            .copied()
            .or(before);
        let grams =
            |value: Option<&(Date, i64)>| value.and_then(|(_, grams)| u32::try_from(*grams).ok());
        let (Some(name), Some(end_g)) = (names.get(&exercise).cloned(), grams(end)) else {
            continue;
        };
        lifts.push(LiftChange {
            name,
            start_g: grams(start),
            end_g: Some(end_g),
        });
        if lifts.len() == LIFTS {
            break;
        }
    }
    Ok(ReportSection::Strength { lifts })
}

fn adherence(
    store: &Store,
    period: DaySpan,
    today: Date,
) -> Result<ReportSection, myos_store::Error> {
    let sessions = u32::try_from(store.sessions_in(period)?.sessions.len()).unwrap_or(u32::MAX);
    let Some(routine) = super::grid::followed_routine(store)? else {
        return Ok(ReportSection::Adherence {
            sessions,
            planned_days: None,
            sets_bp: None,
        });
    };
    let days = super::grid::plan_days(store, routine.id, &routine.content, period, today)?;
    let plans = !routine.content.planned_weekdays().is_empty();
    let planned = days
        .iter()
        .filter(|day| day.planned > 0 && day.day < today)
        .count();
    Ok(ReportSection::Adherence {
        sessions,
        planned_days: plans.then(|| u32::try_from(planned).unwrap_or(u32::MAX)),
        sets_bp: plans.then(|| super::grid::done_bp(&days, today)).flatten(),
    })
}

fn body(store: &Store, period: DaySpan) -> Result<ReportSection, myos_store::Error> {
    let trend = store.weight_trend(period)?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a finite weight between 0 and 700 kg, rounded to grams"
    )]
    let grams = |kg: f64| {
        let grams = (kg * 1_000.0).round();
        (grams.is_finite() && (0.0..=700_000.0).contains(&grams)).then_some(grams as u32)
    };
    Ok(ReportSection::Body {
        start_g: trend.first().and_then(|point| grams(point.trend_kg)),
        end_g: trend.last().and_then(|point| grams(point.trend_kg)),
    })
}

fn diet(store: &Store, period: DaySpan) -> Result<ReportSection, myos_store::Error> {
    let meals = store.meals_in(period)?.meals;
    let mut logged: Vec<Date> = meals.iter().map(|(_, meal)| meal.day).collect();
    logged.sort_unstable();
    logged.dedup();
    let (mut energy_sum, mut energy_days, mut judged, mut met) = (0_u64, 0_u64, 0_u32, 0_u32);
    let mut target = None;
    for day in &logged {
        let Some(adherence) = store.diet_adherence(*day)? else {
            continue;
        };
        let Some(energy) = adherence
            .targets
            .iter()
            .find(|result| result.nutrient == Nutrient::Energy)
        else {
            continue;
        };
        target = Some(energy.target);
        energy_sum += u64::from(energy.actual);
        energy_days += 1;
        judged += 1;
        met += u32::from(energy.met);
    }
    Ok(ReportSection::Diet {
        days_logged: u32::try_from(logged.len()).unwrap_or(u32::MAX),
        mean_kcal: energy_sum
            .checked_div(energy_days)
            .and_then(|kcal| u32::try_from(kcal).ok()),
        target_kcal: target,
        on_plan_bp: (judged > 0).then(|| met * 10_000 / judged),
    })
}

/// The sections of `parts` over `period`, read from a client's copy.
pub fn compose(
    store: &mut Store,
    parts: &[ReportPart],
    period: DaySpan,
    today: Date,
    language: &str,
) -> Result<Vec<ReportSection>, myos_store::Error> {
    let catalog = store.catalog()?;
    store.refresh_derived(&catalog, catalog.version)?;
    let mut sections = Vec::with_capacity(parts.len());
    for part in parts {
        sections.push(match part {
            ReportPart::Map => map(store, period, today)?,
            ReportPart::Strength => strength(store, period, language)?,
            ReportPart::Adherence => adherence(store, period, today)?,
            ReportPart::Body => body(store, period)?,
            ReportPart::Diet => diet(store, period)?,
        });
    }
    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_range() {
        let range = Some((10.0, 14.0, 20.0));
        assert_eq!(level(0.0, range, RangeStatus::Below), 0);
        assert_eq!(level(4.0, range, RangeStatus::Below), 1);
        assert_eq!(level(8.0, range, RangeStatus::Below), 2);
        assert_eq!(level(12.0, range, RangeStatus::Within), 3);
        assert_eq!(level(22.0, range, RangeStatus::Above), 4);
        assert_eq!(level(5.0, None, RangeStatus::NoRange), 3);
    }

    #[test]
    fn weeks_of_a_month() {
        let period = DaySpan::new(
            jiff::civil::date(2026, 11, 1),
            jiff::civil::date(2026, 11, 30),
        )
        .expect("span");
        let weeks = weeks_of(period, jiff::civil::Weekday::Monday);
        assert_eq!(weeks.len(), 6, "Sunday the 1st to Monday the 30th");
        assert_eq!(weeks[1], jiff::civil::date(2026, 11, 2));
        // Weeks from Sunday: the 1st starts one, the 29th the last.
        let weeks = weeks_of(period, jiff::civil::Weekday::Sunday);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[1], jiff::civil::date(2026, 11, 8));
    }
}
