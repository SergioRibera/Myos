//! Daily check-in and the training availability of a day.
//!
//! The check-in is how the day feels, for every user: energy, mood, stress,
//! soreness, sleep. [`AvailabilityModel`] turns it (and, for a tracked
//! menstrual cycle, the reported symptoms) into a [`Capacity`] for the day.
//! The weekly analysis reads capacities so that a week with low-capacity
//! days is not reported as a deficit (`docs/science/wellbeing.md`).
//!
//! Thresholds are coaching conventions over self-reported wellness scales,
//! which track training stress at least as well as objective markers; they
//! are versioned so a stored suggestion keeps the rules it was made with.

use std::time::Duration;

use jiff::civil::Date;

/// A rating from 1 to 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Score(u8);

impl Score {
    /// Lowest rating.
    pub const MIN: Self = Self(1);
    /// Highest rating.
    pub const MAX: Self = Self(5);

    /// `None` outside 1 ..= 5.
    #[must_use]
    pub const fn new(value: u8) -> Option<Self> {
        if value >= 1 && value <= 5 {
            Some(Self(value))
        } else {
            None
        }
    }

    /// The rating.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Where a check-in came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CheckInSource {
    /// Entered by the user.
    #[default]
    Manual,
    /// Sleep or readiness from a wearable or health platform.
    Wearable,
    /// File import.
    Import,
}

crate::codes!(CheckInSource {
    Manual = 1,
    Wearable = 2,
    Import = 3,
});

/// How a day feels. Every rating is optional: the user answers what they
/// want to. For energy, mood and sleep quality 5 is best; for stress and
/// soreness 5 is the most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyCheckIn {
    /// Day on the user's clock (one check-in per day).
    pub day: Date,
    /// Energy (5 = full of energy).
    pub energy: Option<Score>,
    /// Mood (5 = very good).
    pub mood: Option<Score>,
    /// Stress (5 = very stressed).
    pub stress: Option<Score>,
    /// Muscle soreness (5 = very sore).
    pub soreness: Option<Score>,
    /// Sleep quality (5 = very good).
    pub sleep_quality: Option<Score>,
    /// Sleep the night before, whole minutes.
    pub sleep: Option<Duration>,
    /// Origin.
    pub source: CheckInSource,
    /// Free note.
    pub note: Option<String>,
}

/// Why a check-in is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CheckInError {
    /// More than 24 hours of sleep.
    Sleep,
    /// Note longer than [`DailyCheckIn::MAX_NOTE`] characters.
    Note,
}

impl std::fmt::Display for CheckInError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sleep => f.write_str("sleep is longer than a day"),
            Self::Note => f.write_str("check-in note is too long"),
        }
    }
}

impl std::error::Error for CheckInError {}

impl DailyCheckIn {
    /// Longest note, in characters.
    pub const MAX_NOTE: usize = 500;

    /// An empty check-in for `day`.
    #[must_use]
    pub const fn new(day: Date) -> Self {
        Self {
            day,
            energy: None,
            mood: None,
            stress: None,
            soreness: None,
            sleep_quality: None,
            sleep: None,
            source: CheckInSource::Manual,
            note: None,
        }
    }

    /// Check sleep and note.
    pub fn validate(&self) -> Result<(), CheckInError> {
        if self
            .sleep
            .is_some_and(|sleep| sleep > Duration::from_secs(24 * 3600))
        {
            return Err(CheckInError::Sleep);
        }
        if self
            .note
            .as_ref()
            .is_some_and(|note| note.chars().count() > Self::MAX_NOTE)
        {
            return Err(CheckInError::Note);
        }
        Ok(())
    }

    /// Whether nothing was answered (a note alone counts as an answer).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.energy.is_none()
            && self.mood.is_none()
            && self.stress.is_none()
            && self.soreness.is_none()
            && self.sleep_quality.is_none()
            && self.sleep.is_none()
            && self.note.is_none()
    }
}

/// How much training a day can take, as the user reported it. Stored in
/// `cycle_status.capacity` too, so the codes are shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capacity {
    /// Nothing reported against training.
    #[default]
    Usual,
    /// Some signals of a harder day.
    Reduced,
    /// A day to go light or rest.
    Low,
}

crate::codes!(Capacity {
    Usual = 1,
    Reduced = 2,
    Low = 3,
});

/// Why a day's capacity is below usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapacityReason {
    /// Energy rated 1 or 2.
    LowEnergy,
    /// Sleep quality rated 1 or 2.
    PoorSleep,
    /// Less than six hours of sleep.
    ShortSleep,
    /// Stress rated 4 or 5.
    HighStress,
    /// Soreness rated 4 or 5.
    Soreness,
    /// Mood rated 1.
    LowMood,
    /// Menstrual symptoms the user asked training to account for.
    CycleSymptoms,
}

crate::codes!(CapacityReason {
    LowEnergy = 1,
    PoorSleep = 2,
    ShortSleep = 3,
    HighStress = 4,
    Soreness = 5,
    LowMood = 6,
    CycleSymptoms = 7,
});

/// Capacity of one day and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayAvailability {
    /// Day.
    pub day: Date,
    /// Capacity.
    pub capacity: Capacity,
    /// Signals behind a capacity below usual, in code order.
    pub reasons: Vec<CapacityReason>,
}

/// Version of the availability rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AvailabilityModel {
    /// Check-in signals counted (`docs/science/wellbeing.md` §2): none =
    /// usual, one or two = reduced, three or more (or energy 1, soreness 5)
    /// = low; reported cycle symptoms add their own capacity.
    #[default]
    V1,
}

crate::codes!(AvailabilityModel { V1 = 1 });

impl AvailabilityModel {
    /// Sleep below which the night counts as short (convention: one hour
    /// under the 7 h consensus minimum for adults).
    pub const SHORT_SLEEP: Duration = Duration::from_secs(6 * 3600);

    /// Capacity of `day` from its check-in (if any) and the capacity of the
    /// day's reported cycle symptoms (if the user tracks them and asked
    /// training to account for them).
    #[must_use]
    pub fn assess(
        self,
        day: Date,
        check_in: Option<&DailyCheckIn>,
        cycle: Option<Capacity>,
    ) -> DayAvailability {
        match self {
            Self::V1 => assess_v1(day, check_in, cycle),
        }
    }
}

fn assess_v1(
    day: Date,
    check_in: Option<&DailyCheckIn>,
    cycle: Option<Capacity>,
) -> DayAvailability {
    let mut reasons = Vec::new();
    let severe = check_in.is_some_and(|check| {
        check.energy == Some(Score::MIN) || check.soreness == Some(Score::MAX)
    });
    if let Some(check) = check_in {
        let low = |score: Option<Score>| score.is_some_and(|score| score.get() <= 2);
        let high = |score: Option<Score>| score.is_some_and(|score| score.get() >= 4);
        if low(check.energy) {
            reasons.push(CapacityReason::LowEnergy);
        }
        if low(check.sleep_quality) {
            reasons.push(CapacityReason::PoorSleep);
        }
        if check
            .sleep
            .is_some_and(|sleep| sleep < AvailabilityModel::SHORT_SLEEP)
        {
            reasons.push(CapacityReason::ShortSleep);
        }
        if high(check.stress) {
            reasons.push(CapacityReason::HighStress);
        }
        if high(check.soreness) {
            reasons.push(CapacityReason::Soreness);
        }
        if check.mood.is_some_and(|mood| mood == Score::MIN) {
            reasons.push(CapacityReason::LowMood);
        }
    }
    let from_check_in = match reasons.len() {
        0 => Capacity::Usual,
        _ if severe => Capacity::Low,
        1 | 2 => Capacity::Reduced,
        _ => Capacity::Low,
    };
    let from_cycle = cycle.unwrap_or_default();
    if from_cycle > Capacity::Usual {
        reasons.push(CapacityReason::CycleSymptoms);
    }
    DayAvailability {
        day,
        capacity: from_check_in.max(from_cycle),
        reasons,
    }
}

/// Low and reduced days among `days`, counted once per date.
#[must_use]
pub fn capacity_days(days: &[DayAvailability]) -> (u16, u16) {
    let mut seen = std::collections::BTreeMap::new();
    for day in days {
        let entry = seen.entry(day.day).or_insert(Capacity::Usual);
        *entry = (*entry).max(day.capacity);
    }
    let count = |capacity| {
        u16::try_from(seen.values().filter(|&&value| value == capacity).count()).unwrap_or(u16::MAX)
    };
    (count(Capacity::Low), count(Capacity::Reduced))
}
