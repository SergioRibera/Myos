//! Who trains: profile, goal and app preferences.

use jiff::civil::Date;

use crate::cardio::HeartRateReference;
use crate::units::{HeartRate, Length};

/// Minimum age to use the app.
pub const MIN_AGE: i16 = 16;

/// Sex, used only to pick reference ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sex {
    /// Female.
    Female,
    /// Male.
    Male,
    /// Other or prefers not to say.
    Other,
}

crate::codes!(Sex {
    Female = 1,
    Male = 2,
    Other = 3,
});

/// Body type the user identifies with (self-assessed, after Sheldon's
/// three components; not a Heath-Carter rating). Shown with the body
/// profile, never used by an engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Somatotype {
    /// Lean, light build.
    Ectomorph,
    /// Muscular build.
    Mesomorph,
    /// Rounder build that stores fat easily.
    Endomorph,
}

crate::codes!(Somatotype {
    Ectomorph = 1,
    Mesomorph = 2,
    Endomorph = 3,
});

/// What the user trains for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Goal {
    /// Muscle size.
    Hypertrophy,
    /// Maximal strength.
    Strength,
    /// Endurance.
    Endurance,
    /// Losing fat.
    FatLoss,
    /// General health.
    Health,
    /// Sport performance.
    Performance,
    /// Losing fat while building muscle (body recomposition).
    Recomposition,
}

crate::codes!(Goal {
    Hypertrophy = 1,
    Strength = 2,
    Endurance = 3,
    FatLoss = 4,
    Health = 5,
    Performance = 6,
    Recomposition = 7,
});

/// Training experience.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Less than about a year of consistent training.
    Beginner,
    /// One to a few years.
    Intermediate,
    /// Many years, close to genetic potential.
    Advanced,
}

crate::codes!(Level {
    Beginner = 1,
    Intermediate = 2,
    Advanced = 3,
});

/// Why a profile is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProfileError {
    /// Younger than [`MIN_AGE`] in the current year.
    TooYoung,
    /// Birth year in the future or implausibly old.
    BirthYear,
    /// Maximum heart rate below 100 bpm, resting rate above 120 bpm, or a
    /// resting rate not below the maximum.
    HeartRate,
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooYoung => write!(f, "users must be at least {MIN_AGE}"),
            Self::BirthYear => f.write_str("birth year is not plausible"),
            Self::HeartRate => f.write_str("heart rates are not plausible"),
        }
    }
}

impl std::error::Error for ProfileError {}

/// Body facts that rarely change. Only the birth year is kept, never the
/// full date.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Profile {
    /// Year of birth.
    pub birth_year: Option<i16>,
    /// Sex.
    pub sex: Option<Sex>,
    /// Height.
    pub height: Option<Length>,
    /// Maximum heart rate the user entered (from a test or a device).
    pub max_heart_rate: Option<HeartRate>,
    /// Resting heart rate the user entered.
    pub resting_heart_rate: Option<HeartRate>,
    /// Body type the user identifies with.
    pub somatotype: Option<Somatotype>,
}

impl Profile {
    /// Lowest maximum heart rate accepted (bpm).
    pub const MIN_MAX_HEART_RATE: u16 = 100;
    /// Highest resting heart rate accepted (bpm).
    pub const MAX_RESTING_HEART_RATE: u16 = 120;

    /// What the load engine needs to read average heart rates.
    #[must_use]
    pub const fn heart_rate(&self) -> HeartRateReference {
        HeartRateReference {
            birth_year: self.birth_year,
            max: self.max_heart_rate,
            rest: self.resting_heart_rate,
        }
    }

    /// Check the profile on `today`. Age counts by year: a user who turns
    /// [`MIN_AGE`] this year is accepted (onboarding also asks them to
    /// confirm their age).
    pub fn validate(&self, today: Date) -> Result<(), ProfileError> {
        let Some(year) = self.birth_year else {
            return self.validate_heart_rate();
        };
        let age = i32::from(today.year()) - i32::from(year);
        if age > 120 || year < 1900 {
            return Err(ProfileError::BirthYear);
        }
        if age < i32::from(MIN_AGE) {
            return Err(ProfileError::TooYoung);
        }
        self.validate_heart_rate()
    }
}

impl Profile {
    fn validate_heart_rate(&self) -> Result<(), ProfileError> {
        if self
            .max_heart_rate
            .is_some_and(|max| max.bpm() < Self::MIN_MAX_HEART_RATE)
            || self
                .resting_heart_rate
                .is_some_and(|rest| rest.bpm() > Self::MAX_RESTING_HEART_RATE)
        {
            return Err(ProfileError::HeartRate);
        }
        if let (Some(max), Some(rest)) = (self.max_heart_rate, self.resting_heart_rate)
            && rest >= max
        {
            return Err(ProfileError::HeartRate);
        }
        Ok(())
    }
}

/// Goal and level from a day on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoalPeriod {
    /// First day it applies.
    pub from: Date,
    /// Goal.
    pub goal: Goal,
    /// Level.
    pub level: Level,
}

/// Colour theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    /// Follow the system.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

crate::codes!(Theme {
    System = 1,
    Light = 2,
    Dark = 3,
});

/// Unit for masses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MassUnit {
    /// Kilograms.
    #[default]
    Kilogram,
    /// Pounds.
    Pound,
}

crate::codes!(MassUnit {
    Kilogram = 1,
    Pound = 2,
});

/// Unit for distances.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DistanceUnit {
    /// Kilometers.
    #[default]
    Kilometer,
    /// Miles.
    Mile,
}

crate::codes!(DistanceUnit {
    Kilometer = 1,
    Mile = 2,
});

/// Unit for body circumferences (waist, arm, thigh).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LengthUnit {
    /// Centimeters.
    #[default]
    Centimeter,
    /// Inches.
    Inch,
}

crate::codes!(LengthUnit {
    Centimeter = 1,
    Inch = 2,
});

/// Unit for swimming distances (pool lengths are counted in it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SwimUnit {
    /// Meters.
    #[default]
    Meter,
    /// Yards.
    Yard,
}

crate::codes!(SwimUnit {
    Meter = 1,
    Yard = 2,
});

/// Unit for food energy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum EnergyUnit {
    /// Kilocalories.
    #[default]
    Kilocalorie,
    /// Kilojoules.
    Kilojoule,
}

crate::codes!(EnergyUnit {
    Kilocalorie = 1,
    Kilojoule = 2,
});

/// Effort scale offered when logging sets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum EffortScale {
    /// Reps in reserve.
    #[default]
    Rir,
    /// Rate of perceived exertion.
    Rpe,
}

crate::codes!(EffortScale { Rir = 1, Rpe = 2 });

/// How meals are logged by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DietMode {
    /// Portion size and protein level.
    #[default]
    Quick,
    /// Foods and grams.
    Detailed,
}

crate::codes!(DietMode {
    Quick = 1,
    Detailed = 2,
});

/// App preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    /// Colour theme.
    pub theme: Theme,
    /// Mass unit.
    pub mass_unit: MassUnit,
    /// Distance unit.
    pub distance_unit: DistanceUnit,
    /// Energy unit.
    pub energy_unit: EnergyUnit,
    /// Body circumference unit.
    pub length_unit: LengthUnit,
    /// Swimming distance unit.
    pub swim_unit: SwimUnit,
    /// Effort scale.
    pub effort_scale: EffortScale,
    /// Default diet logging mode.
    pub diet_mode: DietMode,
    /// BCP 47 locale override; `None` follows the system.
    pub locale: Option<String>,
    /// Notifications the user allows (all by default).
    pub notifications: crate::reminder::NotificationSet,
    /// Gym mode: while a session is logged only the rest timer notifies.
    pub gym_mode: bool,
    /// What the user trains and how often; `None` until answered.
    pub habits: Option<TrainingHabits>,
    /// Whether sets getting harder at the same loads propose an earlier
    /// deload (the analysis rule `EffortRising`); on by default.
    pub effort_deload: bool,
    /// The day weeks start on; `None` follows the region's (CLDR). Weekly
    /// volume, ranges, suggestions, summaries, calendars and week strips
    /// all use it (`docs/science/week-start.md`).
    pub week_start: Option<jiff::civil::Weekday>,
}

/// What the user trains and how often (onboarding, settings). Synced with
/// the preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrainingHabits {
    /// Kinds of training done ([`crate::exercise::Modality`] codes as
    /// bits).
    pub modalities: crate::code::CodeSet<crate::exercise::Modality>,
    /// Training days per week, [`Self::DAYS`].
    pub days_per_week: u8,
}

impl TrainingHabits {
    /// Valid training days per week.
    pub const DAYS: std::ops::RangeInclusive<u8> = 1..=7;

    /// Whether the days per week are in [`Self::DAYS`].
    #[must_use]
    pub fn is_valid(&self) -> bool {
        Self::DAYS.contains(&self.days_per_week)
    }
}

/// Strength, three days a week: what onboarding shows before an answer.
impl Default for TrainingHabits {
    fn default() -> Self {
        Self {
            modalities: crate::code::CodeSet::default().with(crate::exercise::Modality::Strength),
            days_per_week: 3,
        }
    }
}

// Manual: every notification and the effort deload are on by default, which
// a derive cannot say.
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            mass_unit: MassUnit::default(),
            distance_unit: DistanceUnit::default(),
            energy_unit: EnergyUnit::default(),
            length_unit: LengthUnit::default(),
            swim_unit: SwimUnit::default(),
            effort_scale: EffortScale::default(),
            diet_mode: DietMode::default(),
            locale: None,
            notifications: crate::reminder::all_notifications(),
            gym_mode: false,
            habits: None,
            effort_deload: true,
            week_start: None,
        }
    }
}
