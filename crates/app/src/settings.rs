//! Profile, goal, preferences (theme, units, effort scale, diet mode,
//! locale, gym mode), equipment, and onboarding progress.

use std::sync::Arc;

use myos_core::equipment::{EquipmentProfile, EquipmentProfileId};
use myos_core::profile::{GoalPeriod, Preferences, Profile};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::quantity::Units;
use crate::state::Screen;

/// Device setting holding the onboarding steps already passed.
pub(crate) const ONBOARDING_KEY: &str = "onboarding";

/// The settings screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsView {
    /// Body profile.
    pub profile: Profile,
    /// Preferences.
    pub preferences: Preferences,
    /// Display units derived from the preferences.
    pub units: Units,
    /// Goal in force today.
    pub goal: Option<GoalPeriod>,
    /// Equipment profiles, default first.
    pub equipment: Vec<(EquipmentProfileId, EquipmentProfile)>,
}

/// Onboarding steps, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OnboardingStep {
    /// What the app does, sign-in for those who have an account.
    Welcome,
    /// Goal (the volume ranges follow it).
    Goal,
    /// What the user trains, how often, at which level.
    Training,
    /// Where the user starts from: continuous training, a break, never,
    /// back from an injury (a calibration phase for all but the first).
    StartingPoint,
    /// Equipment available.
    Equipment,
    /// Optional body profile (weight, height, birth year, sex).
    Body,
    /// Optional health import and reminders, each explained before the
    /// system asks.
    Connect,
}

impl OnboardingStep {
    /// Every step, in order.
    pub const ALL: [Self; 7] = [
        Self::Welcome,
        Self::Goal,
        Self::Training,
        Self::StartingPoint,
        Self::Equipment,
        Self::Body,
        Self::Connect,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Goal => "goal",
            Self::Training => "training",
            Self::StartingPoint => "start",
            Self::Equipment => "equipment",
            Self::Body => "body",
            Self::Connect => "connect",
        }
    }

    /// The step before this one.
    #[must_use]
    pub fn previous(self) -> Option<Self> {
        let at = Self::ALL.iter().position(|step| *step == self)?;
        at.checked_sub(1).and_then(|at| Self::ALL.get(at).copied())
    }
}

/// Device setting holding what the user trains and how often.
pub(crate) const HABITS_KEY: &str = "training-habits";
/// Device setting holding where the user started from.
pub(crate) const START_KEY: &str = "starting-point";
/// Length of the calibration phase a restart opens.
const CALIBRATION_DAYS: i64 = 14;

/// What the user trains and how often (onboarding, settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrainingHabits {
    /// Kinds of training done.
    pub modalities: myos_core::code::CodeSet<myos_core::exercise::Modality>,
    /// Training days per week, 1 to 7.
    pub days_per_week: u8,
}

impl Default for TrainingHabits {
    fn default() -> Self {
        Self {
            modalities: myos_core::code::CodeSet::default()
                .with(myos_core::exercise::Modality::Strength),
            days_per_week: 3,
        }
    }
}

/// Where the user starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartingPoint {
    /// Three months or more without stopping.
    Continuous,
    /// Months without training.
    Returning,
    /// Never trained.
    Beginner,
    /// Back from an injury.
    Injury,
}

impl StartingPoint {
    /// Every option, in display order.
    pub const ALL: [Self; 4] = [
        Self::Continuous,
        Self::Returning,
        Self::Beginner,
        Self::Injury,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::Continuous => "continuous",
            Self::Returning => "returning",
            Self::Beginner => "beginner",
            Self::Injury => "injury",
        }
    }

    /// Whether starting here opens a calibration phase (guided tests,
    /// no deficits marked meanwhile).
    #[must_use]
    pub const fn calibrates(self) -> bool {
        !matches!(self, Self::Continuous)
    }
}

/// Where onboarding stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardingView {
    /// The step to show; `None` once every step was passed (cold start is
    /// over).
    pub next: Option<OnboardingStep>,
    /// Steps passed (done or skipped).
    pub passed: Vec<OnboardingStep>,
}

/// Settings use cases.
#[derive(Debug)]
pub struct Settings<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Settings<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// The settings screen.
    #[must_use]
    pub fn view(&self) -> Screen<SettingsView> {
        let today = self.core.clock().today();
        Screen::from_result(self.core.db.read("read settings", |store| {
            let preferences = store.preferences()?;
            Ok(SettingsView {
                profile: store.profile()?,
                units: Units::from(&preferences),
                preferences,
                goal: store.goal_on(today)?,
                equipment: store.equipment_profiles()?,
            })
        }))
    }

    /// The user's units (for formatting anywhere).
    pub fn units(&self) -> Result<Units, AppError> {
        self.core.db.read("read preferences", |store| {
            Ok(Units::from(&store.preferences()?))
        })
    }

    /// Save the body profile.
    pub fn set_profile(&self, profile: &Profile) -> Result<(), AppError> {
        let today = self.core.clock().today();
        profile
            .validate(today)
            .map_err(|_| AppError::Invalid { field: "profile" })?;
        self.core
            .db
            .write("save profile", |store| store.set_profile(profile, today))
    }

    /// Save the preferences; the app language follows `locale` when set.
    pub fn set_preferences(&self, preferences: &Preferences) -> Result<(), AppError> {
        self.core.db.write("save preferences", |store| {
            store.set_preferences(preferences)
        })
    }

    /// Set the goal from a day on.
    pub fn set_goal(&self, goal: GoalPeriod) -> Result<(), AppError> {
        self.core
            .db
            .write("save goal", |store| store.set_goal(goal))
    }

    /// Add an equipment profile.
    pub fn add_equipment(
        &self,
        profile: &EquipmentProfile,
    ) -> Result<EquipmentProfileId, AppError> {
        self.core.db.write("add equipment", |store| {
            store.create_equipment_profile(profile)
        })
    }

    /// Change an equipment profile.
    pub fn update_equipment(
        &self,
        id: EquipmentProfileId,
        profile: &EquipmentProfile,
    ) -> Result<(), AppError> {
        self.core.db.write("edit equipment", |store| {
            store.update_equipment_profile(id, profile)
        })
    }

    /// Delete an equipment profile.
    pub fn delete_equipment(&self, id: EquipmentProfileId) -> Result<(), AppError> {
        self.core.db.write("delete equipment", |store| {
            store.delete_equipment_profile(id)
        })
    }

    /// Where onboarding stands.
    pub fn onboarding(&self) -> Result<OnboardingView, AppError> {
        let passed_keys = self
            .core
            .platform
            .settings
            .get(ONBOARDING_KEY)?
            .unwrap_or_default();
        let passed: Vec<OnboardingStep> = OnboardingStep::ALL
            .into_iter()
            .filter(|step| passed_keys.split(',').any(|key| key == step.key()))
            .collect();
        let next = OnboardingStep::ALL
            .into_iter()
            .find(|step| !passed.contains(step));
        Ok(OnboardingView { next, passed })
    }

    /// What the user trains and how often; the default before onboarding.
    pub fn habits(&self) -> Result<TrainingHabits, AppError> {
        let stored = self.core.platform.settings.get(HABITS_KEY)?;
        Ok(stored
            .and_then(|text| {
                let (bits, days) = text.split_once(';')?;
                let modalities = myos_core::code::CodeSet::from_bits(bits.parse().ok()?);
                let days_per_week: u8 = days.parse().ok()?;
                (1..=7).contains(&days_per_week).then_some(TrainingHabits {
                    modalities,
                    days_per_week,
                })
            })
            .unwrap_or_default())
    }

    /// Keep what the user trains and how often.
    pub fn set_habits(&self, habits: TrainingHabits) -> Result<(), AppError> {
        if !(1..=7).contains(&habits.days_per_week) {
            return Err(AppError::Invalid {
                field: "days_per_week",
            });
        }
        self.core.platform.settings.set(
            HABITS_KEY,
            &format!("{};{}", habits.modalities.bits(), habits.days_per_week),
        )?;
        Ok(())
    }

    /// Where the user said they start from.
    pub fn starting_point(&self) -> Result<Option<StartingPoint>, AppError> {
        let stored = self.core.platform.settings.get(START_KEY)?;
        Ok(stored.and_then(|key| {
            StartingPoint::ALL
                .into_iter()
                .find(|point| point.key() == key)
        }))
    }

    /// Keep where the user starts from; a restart opens a calibration
    /// phase from today (once: choosing again does not add another).
    pub fn set_starting_point(&self, point: StartingPoint) -> Result<(), AppError> {
        let before = self.starting_point()?;
        self.core.platform.settings.set(START_KEY, point.key())?;
        if point.calibrates() && !before.is_some_and(StartingPoint::calibrates) {
            let today = self.core.clock().today();
            let ends_on = today
                .checked_add(jiff::Span::new().days(CALIBRATION_DAYS - 1))
                .map_err(|_| AppError::Invalid { field: "phase_end" })?;
            let phase = myos_core::plan::Phase {
                starts_on: today,
                ends_on,
                kind: myos_core::plan::PhaseKind::Calibration,
                volume: myos_core::plan::Multiplier::NEUTRAL,
                intensity: myos_core::plan::Multiplier::NEUTRAL,
            };
            self.core
                .db
                .write("add calibration", |store| store.add_phase(phase))?;
        }
        Ok(())
    }

    /// Mark `step` passed (done or skipped).
    pub fn pass_step(&self, step: OnboardingStep) -> Result<OnboardingView, AppError> {
        let mut view = self.onboarding()?;
        if !view.passed.contains(&step) {
            view.passed.push(step);
        }
        let keys: Vec<&str> = view.passed.iter().map(|step| step.key()).collect();
        self.core
            .platform
            .settings
            .set(ONBOARDING_KEY, &keys.join(","))?;
        self.onboarding()
    }
}
