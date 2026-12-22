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
    /// What the app does (and that it is not medical advice).
    Welcome,
    /// Birth year, sex, height.
    Profile,
    /// Goal and level.
    Goal,
    /// Equipment available.
    Equipment,
    /// Units and effort scale.
    Units,
    /// Optional account (sync, professionals).
    Account,
}

impl OnboardingStep {
    /// Every step, in order.
    pub const ALL: [Self; 6] = [
        Self::Welcome,
        Self::Profile,
        Self::Goal,
        Self::Equipment,
        Self::Units,
        Self::Account,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Profile => "profile",
            Self::Goal => "goal",
            Self::Equipment => "equipment",
            Self::Units => "units",
            Self::Account => "account",
        }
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
