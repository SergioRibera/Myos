//! Menstrual cycle tracking: settings, context, periods, daily logs and the
//! forecast of the next period.
//!
//! Tracking exists only for a female profile that turned it on; the storage
//! layer refuses writes otherwise. The forecast is a window, never a date,
//! and never a fertility or ovulation prediction: Myos is not a
//! contraception or fertility tool. Cycle phase alone does not change
//! training (the evidence shows at most a trivial effect, `docs/science/
//! cycle.md`): only symptoms the user reports, and only when she asked
//! training to account for them, lower a day's capacity.
//!
//! The rules are versioned ([`CycleRules`]); every number is derived and
//! cited in `docs/science/cycle.md`.

use jiff::civil::Date;
use jiff::{Span, ToSpan};

use crate::ranges::Confidence;
use crate::wellbeing::{Capacity, Score};

/// A switch the user set; `None` (unset) behaves as off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Toggle {
    /// On.
    On,
    /// Off.
    Off,
}

crate::codes!(Toggle { On = 1, Off = 2 });

/// Cycle tracking settings (one per user).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CycleSettings {
    /// Whether tracking is on; `None` until the user answers.
    pub tracking: Option<Toggle>,
    /// Typical cycle length declared at setup (seeds the forecast).
    pub typical_cycle_days: Option<u8>,
    /// Typical period length declared at setup.
    pub typical_period_days: Option<u8>,
    /// Days before the expected period to remind; `None` = no reminder.
    pub notify_lead_days: Option<u8>,
    /// Whether reported symptoms should lower the day's training capacity.
    pub adjust_training: Option<Toggle>,
}

/// Why cycle settings are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CycleError {
    /// Typical cycle outside 10 ..= 120 days.
    CycleLength,
    /// Typical period outside 1 ..= 30 days.
    PeriodLength,
    /// Reminder lead outside 0 ..= 14 days.
    NotifyLead,
    /// A period ends before it starts or lasts more than 60 days.
    PeriodEnd,
    /// Pain outside 1 ..= 5, or more than [`CycleDayLog::MAX_SYMPTOMS`]
    /// symptoms.
    DayLog,
    /// Note or external reference too long.
    Text,
}

impl std::fmt::Display for CycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CycleLength => "typical cycle length is not plausible",
            Self::PeriodLength => "typical period length is not plausible",
            Self::NotifyLead => "reminder lead is not plausible",
            Self::PeriodEnd => "period end is not plausible",
            Self::DayLog => "cycle day log is not plausible",
            Self::Text => "cycle note is too long",
        })
    }
}

impl std::error::Error for CycleError {}

impl CycleSettings {
    /// Whether tracking is on.
    #[must_use]
    pub const fn is_tracking(&self) -> bool {
        matches!(self.tracking, Some(Toggle::On))
    }

    /// Whether symptoms should lower training capacity.
    #[must_use]
    pub const fn adjusts_training(&self) -> bool {
        matches!(self.adjust_training, Some(Toggle::On))
    }

    /// Check the declared numbers.
    pub fn validate(&self) -> Result<(), CycleError> {
        if self
            .typical_cycle_days
            .is_some_and(|days| !(10..=120).contains(&days))
        {
            return Err(CycleError::CycleLength);
        }
        if self
            .typical_period_days
            .is_some_and(|days| !(1..=30).contains(&days))
        {
            return Err(CycleError::PeriodLength);
        }
        if self.notify_lead_days.is_some_and(|days| days > 14) {
            return Err(CycleError::NotifyLead);
        }
        Ok(())
    }
}

/// Contraception in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Contraception {
    /// None, or a non-hormonal barrier method.
    NonHormonal,
    /// Combined pill.
    CombinedPill,
    /// Progestin-only pill.
    ProgestinPill,
    /// Hormonal IUD.
    HormonalIud,
    /// Copper IUD.
    CopperIud,
    /// Implant.
    Implant,
    /// Injection.
    Injection,
    /// Vaginal ring.
    Ring,
    /// Patch.
    Patch,
    /// Another method.
    Other,
}

crate::codes!(Contraception {
    NonHormonal = 1,
    CombinedPill = 2,
    ProgestinPill = 3,
    HormonalIud = 4,
    CopperIud = 5,
    Implant = 6,
    Injection = 7,
    Ring = 8,
    Patch = 9,
    Other = 10,
});

impl Contraception {
    /// Whether the method is hormonal: bleeds are then withdrawal or
    /// breakthrough bleeds, not a natural cycle, and are not forecast.
    #[must_use]
    pub const fn is_hormonal(self) -> bool {
        match self {
            Self::NonHormonal | Self::CopperIud => false,
            // An unknown method (`Other`) does not assume a natural cycle.
            Self::Other
            | Self::CombinedPill
            | Self::ProgestinPill
            | Self::HormonalIud
            | Self::Implant
            | Self::Injection
            | Self::Ring
            | Self::Patch => true,
        }
    }
}

/// How regular the user says her cycles are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Regularity {
    /// Regular.
    Regular,
    /// Irregular.
    Irregular,
    /// No periods.
    Absent,
}

crate::codes!(Regularity {
    Regular = 1,
    Irregular = 2,
    Absent = 3,
});

/// Life stage that changes what a cycle means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LifeStage {
    /// Regular menstruating years.
    Menstruating,
    /// Pregnant.
    Pregnant,
    /// After giving birth.
    Postpartum,
    /// Breastfeeding.
    Breastfeeding,
    /// Perimenopause.
    Perimenopause,
    /// Menopause.
    Menopause,
}

crate::codes!(LifeStage {
    Menstruating = 1,
    Pregnant = 2,
    Postpartum = 3,
    Breastfeeding = 4,
    Perimenopause = 5,
    Menopause = 6,
});

/// Context of the cycles from a day on (a time series: each cycle is read
/// with the context that applied to it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleContext {
    /// First day it applies.
    pub from: Date,
    /// Contraception; `None` = not said.
    pub contraception: Option<Contraception>,
    /// Regularity; `None` = not said.
    pub regularity: Option<Regularity>,
    /// Life stage; `None` = not said.
    pub life_stage: Option<LifeStage>,
}

/// Where a period entry came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PeriodSource {
    /// Logged on the day.
    #[default]
    Manual,
    /// Entered from memory at setup.
    Backfill,
    /// Imported from a health platform.
    Import,
}

crate::codes!(PeriodSource {
    Manual = 1,
    Backfill = 2,
    Import = 3,
});

/// One bleed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    /// First day.
    pub start: Date,
    /// Last day; `None` while ongoing.
    pub end: Option<Date>,
    /// Origin.
    pub source: PeriodSource,
    /// Id in the platform it was imported from.
    pub external_ref: Option<String>,
    /// Free note.
    pub note: Option<String>,
}

impl Period {
    /// Longest period accepted.
    pub const MAX_DAYS: i32 = 60;

    /// A period starting on `start`, still ongoing.
    #[must_use]
    pub const fn starting(start: Date) -> Self {
        Self {
            start,
            end: None,
            source: PeriodSource::Manual,
            external_ref: None,
            note: None,
        }
    }

    /// Check the end and the texts.
    pub fn validate(&self) -> Result<(), CycleError> {
        if let Some(end) = self.end {
            let days = days_between(self.start, end);
            if !(0..=Self::MAX_DAYS).contains(&days) {
                return Err(CycleError::PeriodEnd);
            }
        }
        if self
            .note
            .as_ref()
            .is_some_and(|note| note.chars().count() > 500)
            || self
                .external_ref
                .as_ref()
                .is_some_and(|external| external.len() > 200)
        {
            return Err(CycleError::Text);
        }
        Ok(())
    }

    /// Length in days, if it ended.
    #[must_use]
    pub fn days(&self) -> Option<i32> {
        self.end.map(|end| days_between(self.start, end) + 1)
    }
}

/// Bleeding on a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Flow {
    /// No bleeding.
    Dry,
    /// Spotting.
    Spotting,
    /// Light.
    Light,
    /// Medium.
    Medium,
    /// Heavy.
    Heavy,
}

crate::codes!(Flow {
    Dry = 1,
    Spotting = 2,
    Light = 3,
    Medium = 4,
    Heavy = 5,
});

/// A symptom the user can log. New symptoms are appended; codes this build
/// does not know survive in [`CycleDayLog::unknown_symptoms`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Symptom {
    /// Cramps.
    Cramps,
    /// Headache.
    Headache,
    /// Bloating.
    Bloating,
    /// Breast tenderness.
    BreastTenderness,
    /// Fatigue.
    Fatigue,
    /// Acne.
    Acne,
    /// Back pain.
    BackPain,
    /// Nausea.
    Nausea,
    /// Mood changes.
    MoodChanges,
    /// Cravings.
    Cravings,
    /// Trouble sleeping.
    Insomnia,
    /// Dizziness.
    Dizziness,
}

crate::codes!(Symptom {
    Cramps = 1,
    Headache = 2,
    Bloating = 3,
    BreastTenderness = 4,
    Fatigue = 5,
    Acne = 6,
    BackPain = 7,
    Nausea = 8,
    MoodChanges = 9,
    Cravings = 10,
    Insomnia = 11,
    Dizziness = 12,
});

/// What the user logged about one day of her cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleDayLog {
    /// Day.
    pub day: Date,
    /// Bleeding.
    pub flow: Option<Flow>,
    /// Pain (5 = worst).
    pub pain: Option<Score>,
    /// Symptoms, in code order, no duplicates.
    pub symptoms: Vec<Symptom>,
    /// Symptom codes a newer build wrote; kept as they are.
    pub unknown_symptoms: Vec<u16>,
    /// Free note.
    pub note: Option<String>,
}

impl CycleDayLog {
    /// Most symptoms on one day.
    pub const MAX_SYMPTOMS: usize = 32;

    /// An empty log for `day`.
    #[must_use]
    pub const fn new(day: Date) -> Self {
        Self {
            day,
            flow: None,
            pain: None,
            symptoms: Vec::new(),
            unknown_symptoms: Vec::new(),
            note: None,
        }
    }

    /// Check sizes.
    pub fn validate(&self) -> Result<(), CycleError> {
        if self.symptoms.len() + self.unknown_symptoms.len() > Self::MAX_SYMPTOMS {
            return Err(CycleError::DayLog);
        }
        if self
            .note
            .as_ref()
            .is_some_and(|note| note.chars().count() > 500)
        {
            return Err(CycleError::Text);
        }
        Ok(())
    }

    /// Capacity the logged symptoms call for under `rules`, when the user
    /// asked training to account for them.
    #[must_use]
    pub fn capacity(&self, rules: CycleRules) -> Capacity {
        match rules {
            CycleRules::V1 | CycleRules::V2 => {
                let pain = self.pain.map_or(0, Score::get);
                if pain >= 4 {
                    Capacity::Low
                } else if pain == 3 || self.flow == Some(Flow::Heavy) {
                    Capacity::Reduced
                } else {
                    Capacity::Usual
                }
            }
        }
    }
}

/// State of a day as a professional with limited consent sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayState {
    /// Nothing cycle-related.
    Usual,
    /// A logged period.
    Period,
    /// Inside the window the next period is expected in.
    PeriodExpected,
}

crate::codes!(DayState {
    Usual = 1,
    Period = 2,
    PeriodExpected = 3,
});

/// The shareable status of one day: state and how much it weighs on
/// training, nothing about flow, symptoms or dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleStatus {
    /// Day.
    pub day: Date,
    /// State.
    pub state: DayState,
    /// Training capacity.
    pub capacity: Capacity,
    /// Rules that produced it.
    pub rules: CycleRules,
}

/// Version of the cycle rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CycleRules {
    /// Median of the recent cycle lengths of the current context, window
    /// from their spread (`docs/science/cycle.md` §3); symptom capacity
    /// from pain and heavy flow.
    V1,
    /// v1 with the spread computed once from exact values: deviations from
    /// the unrounded median, in half days, and `ceil(1.5 × MAD)` at the
    /// end (v1 rounded the median and the MAD first, so an even number of
    /// cycles could widen the window by a day).
    #[default]
    V2,
}

crate::codes!(CycleRules { V1 = 1, V2 = 2 });

/// Why there is no forecast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoForecast {
    /// Tracking is off.
    NotTracking,
    /// No period and no typical length declared yet.
    NotEnoughData,
    /// Hormonal contraception: bleeds do not follow a natural cycle.
    HormonalContraception,
    /// Pregnancy, postpartum or breastfeeding.
    LifeStage,
    /// Menopause, or periods marked absent.
    NoCycles,
}

/// Forecast of the next period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forecast {
    /// Rules used.
    pub rules: CycleRules,
    /// Cycle lengths it rests on (0 when seeded from the declared length).
    pub cycles: u16,
    /// Median cycle length, days.
    pub median_days: u16,
    /// Half-width of the window, days.
    pub spread_days: u16,
    /// Expected period length, days.
    pub period_days: u16,
    /// Start of the last period.
    pub last_start: Date,
    /// First day the next period may start.
    pub next_from: Date,
    /// Last day of the window.
    pub next_to: Date,
    /// How far to trust it.
    pub confidence: Confidence,
    /// Based on the length declared at setup, not on logged cycles.
    pub seeded: bool,
}

/// Forecast, or why there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outlook {
    /// A window for the next period.
    Forecast(Forecast),
    /// No forecast.
    None(NoForecast),
}

/// Where a day sits in the user's cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayInCycle {
    /// Day.
    pub day: Date,
    /// Start of the cycle the day belongs to.
    pub cycle_start: Option<Date>,
    /// Day of that cycle (1 = first day of the period).
    pub cycle_day: Option<u16>,
    /// State of the day.
    pub state: DayState,
    /// Days past the end of the forecast window with no period logged.
    pub late_days: Option<u16>,
}

/// Shortest and longest gap between period starts counted as one cycle:
/// shorter gaps are usually spotting logged as a period, longer ones a
/// missed log (FIGO's normal range is 24–38 days).
const CYCLE_DAYS: std::ops::RangeInclusive<i32> = 15..=90;
/// Most recent cycles used.
const RECENT_CYCLES: usize = 12;
/// Spread bounds, days.
const MIN_SPREAD: i32 = 2;
const MAX_SPREAD: i32 = 10;
/// Spread with fewer than three cycles, or seeded.
const FEW_CYCLES_SPREAD: i32 = 4;
/// Spread when the user says her cycles are irregular.
const IRREGULAR_SPREAD: i32 = 5;
/// Period length when nothing was logged or declared.
const DEFAULT_PERIOD_DAYS: i32 = 5;
/// Longest an ongoing period counts as period days.
const ONGOING_PERIOD_DAYS: i32 = 10;

fn days_between(from: Date, to: Date) -> i32 {
    from.until(to).map_or(0, |span: Span| span.get_days())
}

fn add_days(day: Date, days: i32) -> Option<Date> {
    day.checked_add(i64::from(days).days()).ok()
}

fn to_u16(value: i32) -> u16 {
    u16::try_from(value.max(0)).unwrap_or(u16::MAX)
}

/// Context in force on `day` (latest `from` on or before it).
#[must_use]
pub fn context_on(contexts: &[CycleContext], day: Date) -> Option<&CycleContext> {
    contexts
        .iter()
        .filter(|context| context.from <= day)
        .max_by_key(|context| context.from)
}

impl CycleRules {
    /// Forecast of the next period on `today` from the logged periods (any
    /// order), the context series and the settings.
    #[must_use]
    pub fn outlook(
        self,
        settings: &CycleSettings,
        contexts: &[CycleContext],
        periods: &[Period],
        today: Date,
    ) -> Outlook {
        match self {
            Self::V1 | Self::V2 => outlook_v1(self, *settings, contexts, periods, today),
        }
    }

    /// Where `day` sits, given the outlook computed on or after it.
    #[must_use]
    pub fn day_in_cycle(self, periods: &[Period], outlook: &Outlook, day: Date) -> DayInCycle {
        let mut starts: Vec<&Period> = periods
            .iter()
            .filter(|period| period.start <= day)
            .collect();
        starts.sort_by_key(|period| period.start);
        let current = starts.last().copied();
        let in_period = current.is_some_and(|period| {
            let last = period
                .end
                .or_else(|| add_days(period.start, ONGOING_PERIOD_DAYS - 1));
            last.is_some_and(|last| day <= last)
        });
        let (expected, late_days) = match outlook {
            Outlook::Forecast(forecast)
                if current.is_some_and(|p| p.start <= forecast.last_start) =>
            {
                let expected = forecast.next_from <= day && day <= forecast.next_to;
                let late =
                    (day > forecast.next_to).then(|| to_u16(days_between(forecast.next_to, day)));
                (expected, late)
            }
            Outlook::Forecast(_) | Outlook::None(_) => (false, None),
        };
        let state = if in_period {
            DayState::Period
        } else if expected {
            DayState::PeriodExpected
        } else {
            DayState::Usual
        };
        DayInCycle {
            day,
            cycle_start: current.map(|period| period.start),
            cycle_day: current.map(|period| to_u16(days_between(period.start, day) + 1)),
            state,
            late_days: if in_period { None } else { late_days },
        }
    }

    /// The shareable status of `day`.
    #[must_use]
    pub fn status(
        self,
        settings: &CycleSettings,
        periods: &[Period],
        outlook: &Outlook,
        log: Option<&CycleDayLog>,
        day: Date,
    ) -> CycleStatus {
        let place = self.day_in_cycle(periods, outlook, day);
        let capacity = match log {
            Some(log) if settings.adjusts_training() => log.capacity(self),
            Some(_) | None => Capacity::Usual,
        };
        CycleStatus {
            day,
            state: place.state,
            capacity,
            rules: self,
        }
    }
}

fn median(sorted: &[i32]) -> i32 {
    let mid = sorted.len() / 2;
    match (
        sorted.len() % 2,
        sorted.get(mid),
        mid.checked_sub(1).and_then(|at| sorted.get(at)),
    ) {
        (1, Some(&value), _) => value,
        (_, Some(&high), Some(&low)) => (high + low + 1) / 2,
        _ => 0,
    }
}

/// Twice the median of `sorted` (exact: half days).
fn median_twice(sorted: &[i32]) -> i32 {
    let mid = sorted.len() / 2;
    match (
        sorted.len() % 2,
        sorted.get(mid),
        mid.checked_sub(1).and_then(|at| sorted.get(at)),
    ) {
        (1, Some(&value), _) => value * 2,
        (_, Some(&high), Some(&low)) => high + low,
        _ => 0,
    }
}

/// `ceil(1.5 × MAD)` days of sorted cycle lengths, with the deviations
/// taken from the exact median and nothing rounded before the end.
fn exact_spread(sorted: &[i32]) -> i32 {
    let center = median_twice(sorted);
    // Deviations in half days.
    let mut deviations: Vec<i32> = sorted
        .iter()
        .map(|days| (days * 2 - center).abs())
        .collect();
    deviations.sort_unstable();
    // Twice the median of half days: the MAD in quarter days.
    let mad_quarters = median_twice(&deviations);
    // ceil(1.5 × mad_quarters / 4) = ceil(3 × mad_quarters / 8).
    (mad_quarters * 3 + 7) / 8
}

#[expect(clippy::too_many_lines, reason = "one rule read top to bottom")]
fn outlook_v1(
    rules: CycleRules,
    settings: CycleSettings,
    contexts: &[CycleContext],
    periods: &[Period],
    today: Date,
) -> Outlook {
    if !settings.is_tracking() {
        return Outlook::None(NoForecast::NotTracking);
    }
    let context = context_on(contexts, today);
    if let Some(context) = context {
        match context.life_stage {
            Some(LifeStage::Pregnant | LifeStage::Postpartum | LifeStage::Breastfeeding) => {
                return Outlook::None(NoForecast::LifeStage);
            }
            Some(LifeStage::Menopause) => return Outlook::None(NoForecast::NoCycles),
            Some(LifeStage::Menstruating | LifeStage::Perimenopause) | None => {}
        }
        if context.regularity == Some(Regularity::Absent) {
            return Outlook::None(NoForecast::NoCycles);
        }
        if context
            .contraception
            .is_some_and(Contraception::is_hormonal)
        {
            return Outlook::None(NoForecast::HormonalContraception);
        }
    }
    let mut sorted: Vec<&Period> = periods
        .iter()
        .filter(|period| period.start <= today)
        .collect();
    sorted.sort_by_key(|period| period.start);
    sorted.dedup_by_key(|period| period.start);
    let Some(last) = sorted.last() else {
        return Outlook::None(NoForecast::NotEnoughData);
    };
    // Only cycles under the context in force today: a cycle on the pill is
    // never compared with one without it.
    let current = context.map(|context| context.from);
    let context_of = |day| context_on(contexts, day).map(|context| context.from);
    let mut lengths: Vec<i32> = sorted
        .windows(2)
        .filter_map(|pair| match pair {
            [a, b] if context_of(a.start) == current && context_of(b.start) == current => {
                let days = days_between(a.start, b.start);
                CYCLE_DAYS.contains(&days).then_some(days)
            }
            _ => None,
        })
        .collect();
    if lengths.len() > RECENT_CYCLES {
        lengths.drain(..lengths.len() - RECENT_CYCLES);
    }
    let irregular = context.is_some_and(|context| {
        matches!(context.regularity, Some(Regularity::Irregular))
            || matches!(context.life_stage, Some(LifeStage::Perimenopause))
    });
    let seeded = lengths.is_empty();
    let (median_days, mut spread) = if seeded {
        let Some(typical) = settings.typical_cycle_days else {
            return Outlook::None(NoForecast::NotEnoughData);
        };
        (i32::from(typical), FEW_CYCLES_SPREAD)
    } else {
        let mut ordered = lengths.clone();
        ordered.sort_unstable();
        let median_days = median(&ordered);
        let spread = match rules {
            CycleRules::V1 => {
                let mut deviations: Vec<i32> = ordered
                    .iter()
                    .map(|days| (days - median_days).abs())
                    .collect();
                deviations.sort_unstable();
                // 1.5 × the median absolute deviation, rounded up.
                let mad = median(&deviations);
                (mad * 3 + 1) / 2
            }
            CycleRules::V2 => exact_spread(&ordered),
        };
        let spread = if lengths.len() < 3 {
            spread.max(FEW_CYCLES_SPREAD)
        } else {
            spread
        };
        (median_days, spread)
    };
    if irregular {
        spread = spread.max(IRREGULAR_SPREAD);
    }
    let spread = spread.clamp(MIN_SPREAD, MAX_SPREAD);
    let confidence = match lengths.len() {
        _ if irregular || seeded => Confidence::Low,
        0..=2 => Confidence::Low,
        3..=5 => Confidence::Moderate,
        _ if spread <= 3 => Confidence::High,
        _ => Confidence::Moderate,
    };
    let mut logged: Vec<i32> = sorted.iter().filter_map(|period| period.days()).collect();
    logged.sort_unstable();
    let period_days = if logged.is_empty() {
        settings
            .typical_period_days
            .map_or(DEFAULT_PERIOD_DAYS, i32::from)
    } else {
        median(&logged)
    };
    let (Some(next_from), Some(next_to)) = (
        add_days(last.start, median_days - spread),
        add_days(last.start, median_days + spread),
    ) else {
        return Outlook::None(NoForecast::NotEnoughData);
    };
    Outlook::Forecast(Forecast {
        rules,
        cycles: to_u16(i32::try_from(lengths.len()).unwrap_or(i32::MAX)),
        median_days: to_u16(median_days),
        spread_days: to_u16(spread),
        period_days: to_u16(period_days),
        last_start: last.start,
        next_from,
        next_to,
        confidence,
        seeded,
    })
}
