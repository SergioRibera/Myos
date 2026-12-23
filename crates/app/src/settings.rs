//! Profile, goal, preferences (theme, units, effort scale, diet mode,
//! locale, gym mode), equipment, and onboarding progress.

use std::sync::Arc;

use myos_core::equipment::{EquipmentProfile, EquipmentProfileId};
use myos_core::muscle::Muscle;
use myos_core::profile::{GoalPeriod, Preferences, Profile};
use myos_core::ranges::{
    ActivePhase, OverrideAuthor, RangeInputs, RangeModel, RangeOverride, RangeSource, VolumeRange,
    age_on,
};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::quantity::Units;
use crate::state::{Empty, Screen};

/// Device setting holding the onboarding steps already passed.
pub(crate) const ONBOARDING_KEY: &str = "onboarding";

/// What the first days ask for (DB9's "Para sacarle provecho"), each
/// done or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent steps, each done or not"
)]
pub struct GettingStarted {
    /// Year of birth and height set, or a weigh-in logged.
    pub body: bool,
    /// A routine of the user's own, a professional's or a saved one.
    pub routine: bool,
    /// The health store has been imported from.
    pub health: bool,
    /// A nutrition plan or a meal logged.
    pub diet: bool,
}

impl GettingStarted {
    /// Steps done, out of four.
    #[must_use]
    pub fn done(self) -> u8 {
        [self.body, self.routine, self.health, self.diet]
            .into_iter()
            .map(u8::from)
            .sum()
    }
}

/// Days back a logged meal or weigh-in counts for [`GettingStarted`].
const STARTED_DAYS: i64 = 365;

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

/// Device setting that held what the user trains and how often before it
/// moved to the synced preferences; read once to move it, then deleted.
pub(crate) const HABITS_KEY: &str = "training-habits";
/// Device setting holding where the user started from.
pub(crate) const START_KEY: &str = "starting-point";
/// Length of the calibration phase a restart opens.
const CALIBRATION_DAYS: i64 = 14;

/// A setting that belongs to this device, not the account: it is not
/// synced, each device keeps its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceToggle {
    /// Vibration on a logged set and on steppers (on by default).
    Haptics,
    /// The notification when the rest timer ends (on by default).
    RestAlarm,
    /// The question about a finished session left unanswered (on by
    /// default).
    FeelingReminder,
}

impl DeviceToggle {
    const fn key(self) -> &'static str {
        match self {
            Self::Haptics => "haptics",
            Self::RestAlarm => "rest-alarm",
            Self::FeelingReminder => "feeling-reminder",
        }
    }
}

/// How tightly desktop panels draw their rows ("Densidad del panel"). A
/// setting of this device: each screen and pointer keeps its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelDensity {
    /// The proposal's rows (the default).
    #[default]
    Comfortable,
    /// Tighter rows for long lists.
    Compact,
}

impl PanelDensity {
    /// Device setting holding the density.
    const KEY: &str = "panel-density";

    const fn code(self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Compact => "compact",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        [Self::Comfortable, Self::Compact]
            .into_iter()
            .find(|density| density.code() == code)
    }
}

/// Which side of the app the window shows.
///
/// The user's own training or the professional panel: a setting of this
/// device (a trainer may keep the panel on the gym's computer and their
/// training on the phone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelMode {
    /// "Mi entrenamiento" (the default).
    #[default]
    Personal,
    /// The professional panel (D2–D5, DP1–DP6).
    Professional,
}

impl PanelMode {
    /// Device setting holding the mode.
    const KEY: &str = "panel-mode";

    const fn code(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Professional => "professional",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        [Self::Personal, Self::Professional]
            .into_iter()
            .find(|mode| mode.code() == code)
    }
}

/// One muscle's weekly range on the ranges screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeRow {
    /// Muscle.
    pub muscle: myos_core::muscle::Muscle,
    /// The range in force for the goal and level, before any phase.
    pub range: VolumeRange,
    /// What the reference model says for the goal and level.
    pub reference: VolumeRange,
    /// Where `range` comes from (the model, the user, a professional).
    pub source: RangeSource,
    /// Explanations shown with it.
    pub notes: Vec<myos_core::ranges::RangeNote>,
}

/// The weekly volume ranges (A6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangesView {
    /// Goal and level the ranges are for.
    pub goal: GoalPeriod,
    /// Version of the reference model.
    pub model: RangeModel,
    /// Every muscle, in the body's order.
    pub rows: Vec<RangeRow>,
}

impl RangesView {
    /// Muscles set by the user.
    #[must_use]
    pub fn set_by_user(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.source == RangeSource::Override(OverrideAuthor::User))
            .count()
    }

    /// Professionals who set ranges, each once, in muscle order.
    #[must_use]
    pub fn professionals(&self) -> Vec<uuid::Uuid> {
        let mut found = Vec::new();
        for row in &self.rows {
            if let RangeSource::Override(OverrideAuthor::Professional(account)) = row.source
                && !found.contains(&account)
            {
                found.push(account);
            }
        }
        found
    }
}

pub use myos_core::profile::TrainingHabits;

/// The habits a device setting held (`"<modality bits>;<days>"`).
fn parse_device_habits(text: &str) -> Option<TrainingHabits> {
    let (bits, days) = text.split_once(';')?;
    let habits = TrainingHabits {
        modalities: myos_core::code::CodeSet::from_bits(bits.parse().ok()?),
        days_per_week: days.parse().ok()?,
    };
    habits.is_valid().then_some(habits)
}

/// Move the habits an older build kept as a device setting into the synced
/// preferences, once: they are written only when the preferences hold none
/// (another device may have answered already), then the setting is deleted.
/// A failed write keeps the setting for the next start.
pub(crate) fn move_device_habits<B: crate::backend::Backend>(core: &crate::Core<B>) {
    let settings = &core.platform.settings;
    let stored = match settings.get(HABITS_KEY) {
        Ok(Some(stored)) => stored,
        Ok(None) => return,
        Err(error) => {
            log::warn!("cannot read the device's training habits: {error}");
            return;
        }
    };
    if !core.db.is_open() {
        return;
    }
    if let Some(habits) = parse_device_habits(&stored) {
        let moved = core.db.write("move training habits", |store| {
            let mut preferences = store.preferences()?;
            if preferences.habits.is_some() {
                return Ok(());
            }
            preferences.habits = Some(habits);
            store.set_preferences(&preferences)
        });
        if let Err(error) = moved {
            log::warn!("training habits not moved yet: {error}");
            return;
        }
    }
    if let Err(error) = settings.remove(HABITS_KEY) {
        log::warn!("cannot delete the moved training habits setting: {error}");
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
    /// The first-use steps and which are done.
    #[must_use]
    pub fn getting_started(&self) -> Screen<GettingStarted> {
        let today = self.core.clock().today();
        let health = self
            .core
            .platform
            .settings
            .get(crate::health::ANCHORS_KEY)
            .map(|anchors| anchors.is_some_and(|anchors| !anchors.is_empty()));
        let result = self.core.db.read("read first steps", |store| {
            let first = today
                .checked_sub(jiff::Span::new().days(STARTED_DAYS))
                .unwrap_or(today);
            let span = myos_core::volume::DaySpan::new(first, today)
                .ok_or(myos_store::Error::OutOfRange("span"))?;
            let profile = store.profile()?;
            let weighed = !store
                .measurements(myos_core::body::MeasurementKind::Weight, span)?
                .measurements
                .is_empty();
            Ok(GettingStarted {
                body: (profile.birth_year.is_some() && profile.height.is_some()) || weighed,
                routine: !store.routines()?.is_empty(),
                health: false,
                diet: !store.nutrition_plans()?.is_empty()
                    || !store.meals_in(span)?.meals.is_empty(),
            })
        });
        Screen::from_result(result.map(|steps| GettingStarted {
            health: health.unwrap_or(false),
            ..steps
        }))
    }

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
        let week_start = self.core.week_start()?;
        self.core.db.write("save preferences", |store| {
            store.set_preferences(preferences)
        })?;
        // The weekly notices move with the week's first day.
        if self.core.week_start()? != week_start
            && let Err(error) =
                crate::reminders::Reminders::new(Arc::clone(&self.core)).reschedule()
        {
            log::warn!("weekly notices not moved: {error}");
        }
        // The notification switches decide what the server pushes.
        crate::push::refresh(&self.core);
        Ok(())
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

    /// What the user trains and how often (synced with the preferences);
    /// the default before onboarding.
    pub fn habits(&self) -> Result<TrainingHabits, AppError> {
        self.core.db.read("read training habits", |store| {
            Ok(store.preferences()?.habits.unwrap_or_default())
        })
    }

    /// Keep what the user trains and how often, in the synced preferences.
    pub fn set_habits(&self, habits: TrainingHabits) -> Result<(), AppError> {
        if !habits.is_valid() {
            return Err(AppError::Invalid {
                field: "days_per_week",
            });
        }
        self.core.db.write("save training habits", |store| {
            let mut preferences = store.preferences()?;
            preferences.habits = Some(habits);
            store.set_preferences(&preferences)
        })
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

    /// Whether a device toggle is on.
    pub fn toggle(&self, toggle: DeviceToggle) -> Result<bool, AppError> {
        Ok(self
            .core
            .platform
            .settings
            .get(toggle.key())?
            .is_none_or(|value| value != "off"))
    }

    /// Turn a device toggle on or off.
    pub fn set_toggle(&self, toggle: DeviceToggle, on: bool) -> Result<(), AppError> {
        self.core
            .platform
            .settings
            .set(toggle.key(), if on { "on" } else { "off" })?;
        self.core.db.touched();
        Ok(())
    }

    /// The row density of desktop panels on this device; an unknown
    /// stored value reads as the default.
    pub fn panel_density(&self) -> Result<PanelDensity, AppError> {
        Ok(self
            .core
            .platform
            .settings
            .get(PanelDensity::KEY)?
            .and_then(|code| PanelDensity::from_code(&code))
            .unwrap_or_default())
    }

    /// Keep the row density of desktop panels on this device.
    pub fn set_panel_density(&self, density: PanelDensity) -> Result<(), AppError> {
        self.core
            .platform
            .settings
            .set(PanelDensity::KEY, density.code())?;
        self.core.db.touched();
        Ok(())
    }

    /// The side of the app this device shows.
    pub fn panel_mode(&self) -> Result<PanelMode, AppError> {
        Ok(self
            .core
            .platform
            .settings
            .get(PanelMode::KEY)?
            .and_then(|code| PanelMode::from_code(&code))
            .unwrap_or_default())
    }

    /// Show the professional panel or the user's own training.
    pub fn set_panel_mode(&self, mode: PanelMode) -> Result<(), AppError> {
        self.core
            .platform
            .settings
            .set(PanelMode::KEY, mode.code())?;
        self.core.db.touched();
        Ok(())
    }

    /// The weekly ranges for the goal and level in force (A6); empty
    /// without a goal.
    #[must_use]
    pub fn ranges(&self) -> Screen<RangesView> {
        let today = self.core.clock().today();
        let result = self.core.db.read("read ranges", |store| {
            let Some(goal) = store.goal_on(today)? else {
                return Ok(None);
            };
            let profile = store.profile()?;
            let overrides = store.range_overrides()?;
            let model = RangeModel::default();
            let inputs = RangeInputs {
                goal: goal.goal,
                level: goal.level,
                age: age_on(profile.birth_year, today),
                sex: profile.sex,
                phase: ActivePhase::DEFAULT,
            };
            let rows = Muscle::ALL
                .into_iter()
                .map(|muscle| {
                    let resolved = model.resolve(muscle, &inputs, &overrides);
                    RangeRow {
                        muscle,
                        range: resolved.base,
                        reference: model.resolve(muscle, &inputs, &[]).base,
                        source: resolved.source,
                        notes: resolved.notes,
                    }
                })
                .collect();
            Ok(Some(RangesView { goal, model, rows }))
        });
        match result {
            Ok(Some(view)) => Screen::Ready(view),
            Ok(None) => Screen::Empty(Empty::NoGoal),
            Err(error) => Screen::Failed(error.user_error()),
        }
    }

    /// Set `muscle`'s weekly range by hand for the goal and level in force
    /// (it replaces the reference, and a professional's, until reset).
    pub fn set_range(&self, muscle: Muscle, range: VolumeRange) -> Result<(), AppError> {
        let today = self.core.clock().today();
        self.core.db.write("set range", |store| {
            let goal = store
                .goal_on(today)?
                .ok_or(myos_store::Error::NotFound("goal"))?;
            store.set_range_override(&RangeOverride {
                muscle,
                goal: goal.goal,
                level: goal.level,
                range,
                author: OverrideAuthor::User,
            })
        })
    }

    /// Back to the reference for `muscle` (whoever set it).
    pub fn reset_range(&self, muscle: Muscle) -> Result<(), AppError> {
        let today = self.core.clock().today();
        self.core.db.write("reset range", |store| {
            let goal = store
                .goal_on(today)?
                .ok_or(myos_store::Error::NotFound("goal"))?;
            store.delete_range_override(muscle, goal.goal, goal.level)
        })
    }

    /// Back to the reference for every muscle the user set by hand
    /// (ranges a professional set stay).
    pub fn reset_ranges(&self) -> Result<u32, AppError> {
        let today = self.core.clock().today();
        self.core.db.write("reset ranges", |store| {
            let Some(goal) = store.goal_on(today)? else {
                return Ok(0);
            };
            let mine: Vec<Muscle> = store
                .range_overrides()?
                .into_iter()
                .filter(|entry| {
                    entry.author == OverrideAuthor::User
                        && entry.goal == goal.goal
                        && entry.level == goal.level
                })
                .map(|entry| entry.muscle)
                .collect();
            for muscle in &mine {
                store.delete_range_override(*muscle, goal.goal, goal.level)?;
            }
            Ok(u32::try_from(mine.len()).unwrap_or(u32::MAX))
        })
    }

    /// Open a two-week calibration phase from today (tests instead of
    /// targets), unless one is in force: `false` then.
    pub fn recalibrate(&self) -> Result<bool, AppError> {
        let today = self.core.clock().today();
        let ends_on = today
            .checked_add(jiff::Span::new().days(CALIBRATION_DAYS - 1))
            .map_err(|_| AppError::Invalid { field: "phase_end" })?;
        self.core.db.write("recalibrate", |store| {
            let span = myos_core::volume::DaySpan::new(today, today)
                .ok_or(myos_store::Error::OutOfRange("day"))?;
            let calibrating = store
                .phases_in(span)?
                .rows
                .iter()
                .any(|(_, phase)| phase.kind == myos_core::plan::PhaseKind::Calibration);
            if calibrating {
                return Ok(false);
            }
            store.add_phase(myos_core::plan::Phase {
                starts_on: today,
                ends_on,
                kind: myos_core::plan::PhaseKind::Calibration,
                volume: myos_core::plan::Multiplier::NEUTRAL,
                intensity: myos_core::plan::Multiplier::NEUTRAL,
            })?;
            Ok(true)
        })
    }

    /// An account that went through onboarding before (another device, a
    /// device erased and signed in again) brings its goal down with its
    /// data: onboarding is then done here too, instead of asking again.
    /// Returns whether it was finished now; nothing changes while signed
    /// out, without a goal yet (the first sync may still be on its way) or
    /// once onboarding is done.
    pub fn adopt_account_onboarding(&self) -> Result<bool, AppError> {
        if self.core.session.user().is_none() || self.onboarding()?.next.is_none() {
            return Ok(false);
        }
        let today = self.core.clock().today();
        let has_goal = self
            .core
            .db
            .read("read the goal", |store| Ok(store.goal_on(today)?.is_some()))?;
        if !has_goal {
            return Ok(false);
        }
        let keys: Vec<&str> = OnboardingStep::ALL.iter().map(|step| step.key()).collect();
        self.core
            .platform
            .settings
            .set(ONBOARDING_KEY, &keys.join(","))?;
        Ok(true)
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
