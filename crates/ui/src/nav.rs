//! Navigation: four tab roots, a back stack per tab, one sheet at a time
//! on top, and the links the app is opened with.
//!
//! The same [`Nav`] drives every width: phones show the top of the current
//! stack with the floating tab bar, wider windows the rail or the sidebar
//! with the same stacks. [`Nav::encode`] / [`Nav::decode`] keep it across a
//! process restart (Android may kill the app in the background).

use jiff::civil::Date;
use myos_app::diet::FoodChoice;
use myos_app::links::LinkKind;
use myos_core::code::Code as _;
use myos_core::diet::{FoodRef, MealId, MealItem, MealSlot, PortionSize, ProteinLevel};
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::muscle::Muscle;
use myos_core::nutrition::PlannedMealId;
use myos_core::plan::{EventId, PhaseId, SuggestionId};
use myos_core::routine::{RoutineContent, RoutineDayId, RoutineId, RoutineItemId};
use myos_core::session::SessionId;

/// A tab root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tab {
    /// Hoy: the week, the body map, today's suggestion.
    #[default]
    Today,
    /// Mapa: the body map over a period, volume against ranges.
    Map,
    /// Progreso: strength over time, records, history.
    Progress,
    /// Yo: body, diet, professionals.
    Me,
}

impl Tab {
    /// Every tab, in tab bar order.
    pub const ALL: [Self; 4] = [Self::Today, Self::Map, Self::Progress, Self::Me];

    const fn index(self) -> usize {
        match self {
            Self::Today => 0,
            Self::Map => 1,
            Self::Progress => 2,
            Self::Me => 3,
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Map => "map",
            Self::Progress => "progress",
            Self::Me => "me",
        }
    }
}

/// Why the exercise library is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryPurpose {
    /// Browse; a row opens the exercise.
    Browse,
    /// Pick exercises for the live session, from one kind of training
    /// when given.
    AddToSession(Option<Modality>),
    /// Exercises that train a muscle (from its detail or a deficit).
    ForMuscle(Muscle),
    /// Pick exercises for the day open in the routine editor.
    PickForRoutine,
    /// Pick an exercise to test in the calibration phase.
    Calibrate,
    /// Pick the exercise a name of the file being imported is
    /// ([`ImportDraft::picking`]).
    MatchImport,
}

/// A part of the settings (M9's rows, A1–A11, DB7's index).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// Sign-in, ways to sign in, devices, sync, sign out.
    Account,
    /// A1: theme, text size, motion, vibration.
    Appearance,
    /// The interface language.
    Language,
    /// A2: units.
    Units,
    /// A3: reminders and notices.
    Notifications,
    /// A4: goal, level, what is trained and how often.
    Goal,
    /// Birth year, sex, height.
    Body,
    /// A5: equipment profiles.
    Equipment,
    /// A6: weekly volume ranges.
    Ranges,
    /// Cycle tracking settings (female profiles).
    Cycle,
    /// A7: the health store.
    Health,
    /// A8, A11: professionals, what they see, deliveries, organizations.
    Professionals,
    /// A9: exporting the user's data.
    Export,
    /// A10: deleting the account.
    DeleteAccount,
    /// Version, licenses, data sources.
    About,
}

impl Section {
    /// Every section, in the index's order.
    pub const ALL: [Self; 15] = [
        Self::Account,
        Self::Appearance,
        Self::Language,
        Self::Units,
        Self::Notifications,
        Self::Goal,
        Self::Body,
        Self::Equipment,
        Self::Ranges,
        Self::Cycle,
        Self::Health,
        Self::Professionals,
        Self::Export,
        Self::DeleteAccount,
        Self::About,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Appearance => "appearance",
            Self::Language => "language",
            Self::Units => "units",
            Self::Notifications => "notifications",
            Self::Goal => "goal",
            Self::Body => "body",
            Self::Equipment => "equipment",
            Self::Ranges => "ranges",
            Self::Cycle => "cycle",
            Self::Health => "health",
            Self::Professionals => "professionals",
            Self::Export => "export",
            Self::DeleteAccount => "delete",
            Self::About => "about",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.key() == key)
    }
}

/// A screen pushed on a tab's stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// MD1: one muscle.
    Muscle(Muscle),
    /// M6: what the week is missing.
    Missing,
    /// R4: one exercise.
    Exercise(ExerciseId),
    /// R3: the exercise library.
    Library(LibraryPurpose),
    /// Every logged session, newest first.
    History,
    /// One logged session, its sets editable.
    Session(SessionId, Date),
    /// M3: the session being logged (gym mode, no tab bar).
    Live,
    /// M4: what a finished session did.
    Summary(SessionId, Date),
    /// A link the app was opened with: a shared routine or an invitation.
    Link(LinkKind, String),
    /// R1: the routines.
    Routines,
    /// R2: the routine editor, for a new routine when `None`.
    RoutineEditor(Option<RoutineId>),
    /// R5: share a routine.
    RoutineShare(RoutineId),
    /// P1, DB6: the plan.
    Plan,
    /// P2: an event, a new one when `None`.
    Event(Option<EventId>),
    /// P4: the calibration test of an exercise (no tab bar).
    Calibration(ExerciseId),
    /// N1, DB4: a day of eating (`None`: today).
    Diet(Option<Date>),
    /// N2 / N3: the meal being logged or edited (the draft lives in
    /// [`Nav::meal`]).
    Meal,
    /// N4: the nutrition plan in force.
    NutritionPlan,
    /// The user's own nutrition plan being written (a new one when there
    /// is none in force, else the one in force when it is the user's).
    NutritionPlanEditor,
    /// N5: where body weight is heading.
    Projection,
    /// M9, DB7: the settings; one section, or the index when `None`
    /// (wide windows show the index beside the section).
    Settings(Option<Section>),
    /// The cycle: today, the forecast and the logged periods.
    Cycle,
    /// Earlier check-ins and today's.
    CheckIns,
    /// Workout history from another app's file (the file in
    /// [`Nav::import`]).
    Import,
    /// A professional's report the user received.
    Report(uuid::Uuid),
}

impl Route {
    /// Whether the screen takes the whole window (no tab bar, rail or
    /// sidebar): logging (a session, a meal) and its summary.
    #[must_use]
    pub const fn immersive(&self) -> bool {
        matches!(
            self,
            Self::Live | Self::Summary(..) | Self::Calibration(_) | Self::Meal
        )
    }

    fn encode(&self) -> Option<String> {
        Some(match self {
            Self::Muscle(muscle) => format!("muscle:{}", muscle.code()),
            Self::Missing => "missing".to_owned(),
            Self::Exercise(id) => format!("exercise:{}", id.uuid()),
            Self::Library(LibraryPurpose::Browse) => "library".to_owned(),
            Self::Library(LibraryPurpose::AddToSession(None)) => "library-add".to_owned(),
            Self::Library(LibraryPurpose::AddToSession(Some(modality))) => {
                format!("library-add:{}", modality.code())
            }
            Self::Library(LibraryPurpose::ForMuscle(muscle)) => {
                format!("library-muscle:{}", muscle.code())
            }
            Self::Library(LibraryPurpose::PickForRoutine) => "libraryroutine".to_owned(),
            Self::Library(LibraryPurpose::Calibrate) => "librarycalibrate".to_owned(),
            Self::Plan => "plan".to_owned(),
            Self::Event(None) => "event:new".to_owned(),
            Self::Event(Some(id)) => format!("event:{}", id.uuid()),
            Self::Calibration(id) => format!("calibration:{}", id.uuid()),
            Self::Diet(None) => "diet".to_owned(),
            Self::Diet(Some(day)) => format!("diet:{day}"),
            Self::NutritionPlan => "nutritionplan".to_owned(),
            Self::NutritionPlanEditor => "nutritionplaneditor".to_owned(),
            Self::Projection => "projection".to_owned(),
            Self::Settings(None) => "settings".to_owned(),
            Self::Settings(Some(section)) => format!("settings:{}", section.key()),
            Self::Cycle => "cycle".to_owned(),
            Self::CheckIns => "checkins".to_owned(),
            Self::Import => "import".to_owned(),
            Self::Report(id) => format!("report:{id}"),

            Self::Routines => "routines".to_owned(),
            Self::RoutineEditor(None) => "routine:new".to_owned(),
            Self::RoutineEditor(Some(id)) => format!("routine:{}", id.uuid()),
            Self::RoutineShare(id) => format!("routineshare:{}", id.uuid()),
            Self::History => "history".to_owned(),
            Self::Session(id, day) => format!("session:{}:{day}", id.uuid()),
            Self::Live => "live".to_owned(),
            Self::Summary(id, day) => format!("summary:{}:{day}", id.uuid()),
            // Tokens are secrets: never written down; the meal draft is not
            // kept either (a restart drops a meal not saved), nor the file
            // being imported (so neither is its library).
            Self::Link(..) | Self::Meal | Self::Library(LibraryPurpose::MatchImport) => {
                return None;
            }
        })
    }

    fn decode(text: &str) -> Option<Self> {
        let (name, rest) = text.split_once(':').unwrap_or((text, ""));
        let muscle = |code: &str| Muscle::from_code(code.parse().ok()?);
        let session = |rest: &str| -> Option<(SessionId, Date)> {
            let (id, day) = rest.split_once(':')?;
            Some((
                SessionId::from(id.parse::<uuid::Uuid>().ok()?),
                day.parse().ok()?,
            ))
        };
        Some(match name {
            "muscle" => Self::Muscle(muscle(rest)?),
            "missing" => Self::Missing,
            "exercise" => Self::Exercise(ExerciseId::from(rest.parse::<uuid::Uuid>().ok()?)),
            "library" => Self::Library(LibraryPurpose::Browse),
            "library-add" => Self::Library(LibraryPurpose::AddToSession(Modality::from_code(
                rest.parse().unwrap_or(0),
            ))),
            "library-muscle" => Self::Library(LibraryPurpose::ForMuscle(muscle(rest)?)),
            "libraryroutine" => Self::Library(LibraryPurpose::PickForRoutine),
            "librarycalibrate" => Self::Library(LibraryPurpose::Calibrate),
            "plan" => Self::Plan,
            "event" if rest == "new" => Self::Event(None),
            "event" => Self::Event(Some(EventId::from(rest.parse::<uuid::Uuid>().ok()?))),
            "calibration" => Self::Calibration(ExerciseId::from(rest.parse::<uuid::Uuid>().ok()?)),
            "diet" if rest.is_empty() => Self::Diet(None),
            "diet" => Self::Diet(Some(rest.parse().ok()?)),
            "nutritionplan" => Self::NutritionPlan,
            "nutritionplaneditor" => Self::NutritionPlanEditor,
            "projection" => Self::Projection,
            "settings" if rest.is_empty() => Self::Settings(None),
            "settings" => Self::Settings(Some(Section::from_key(rest)?)),
            "cycle" => Self::Cycle,
            "checkins" => Self::CheckIns,
            "import" => Self::Import,
            "report" => Self::Report(rest.parse().ok()?),
            "routines" => Self::Routines,
            "routine" if rest == "new" => Self::RoutineEditor(None),
            "routine" => {
                Self::RoutineEditor(Some(RoutineId::from(rest.parse::<uuid::Uuid>().ok()?)))
            }
            "routineshare" => Self::RoutineShare(RoutineId::from(rest.parse::<uuid::Uuid>().ok()?)),
            "history" => Self::History,
            "session" => {
                let (id, day) = session(rest)?;
                Self::Session(id, day)
            }
            "live" => Self::Live,
            "summary" => {
                let (id, day) = session(rest)?;
                Self::Summary(id, day)
            }
            _ => return None,
        })
    }
}

/// A sheet over the current screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sheet {
    /// M2: what to log.
    Register,
    /// S1: why a suggestion.
    Why(SuggestionId),
    /// Sign-in methods and the mailed code.
    SignIn,
    /// A weigh-in.
    WeighIn,
    /// R7: how the exercise being logged is done.
    Technique(ExerciseId),
    /// How an exercise is done, looked up while choosing exercises or, with
    /// the item it was opened from, while editing a routine.
    Guide(ExerciseId, Option<RoutineItemId>),
    /// E1: the starter routine's preview.
    Starter,
    /// R1: what to do with a routine (start a day, edit, duplicate,
    /// rename, share, delete).
    RoutineActions(RoutineId),
    /// R2: one exercise's targets in the routine being edited.
    RoutineItem(RoutineItemId),
    /// R2: a day of the routine being edited (rename, remove).
    RoutineDay(RoutineDayId),
    /// R1: open a routine link someone sent.
    RoutineLink,
    /// P1: add a phase or an event, skip the calibration.
    PlanActions,
    /// P1: a phase of the plan, a new one when `None`.
    Phase(Option<PhaseId>),
    /// P2, DB6: why a taper before an event.
    TaperWhy,
    /// How the user arrives on a day: the check-in of that day.
    CheckIn(Date),
    /// N1: pick the day to show.
    DietDay(Date),
    /// N2: scan or type a product barcode for the meal being logged.
    Barcode,
    /// N2: create a food (from a barcode nobody knows, when given).
    CustomFood(Option<String>),
    /// How much of a food goes in the meal being logged.
    FoodAmount(Box<DraftItem>),
    /// N2: when the meal was eaten.
    MealTime,
    /// N5: the weight goal.
    WeightGoal,
    /// A3: a reminder, a new one when `None`.
    Reminder(Option<myos_store::ReminderId>),
    /// A6: one muscle's weekly range.
    Range(Muscle),
    /// A5: a new equipment profile's name.
    NewEquipment,
    /// "Tengo un código": a professional's invitation, an organization's
    /// or a shared routine, typed, pasted or scanned.
    Code,
    /// Account: add an email address as a way to sign in.
    LinkEmail,
    /// The cycle log of a day: bleeding, pain, symptoms, a note.
    CycleDay(Date),
    /// A period (its first day when saved), a new one when `None`.
    Period(Option<Date>),
    /// Contraception, regularity and life stage behind the forecast.
    CycleContext,
    /// When a suggestion comes back ("Más tarde").
    Snooze(SuggestionId),
    /// Why a suggestion does not apply ("No aplica").
    NotApplicable(SuggestionId),
    /// What a name of the file being imported is (its candidates, the
    /// library, or leave it out).
    ImportMatch(String),
    /// DB7: how tightly desktop panels draw their rows.
    Density,
    /// DB7: the keyboard shortcuts.
    Shortcuts,
    /// The search over screens, exercises and routines (`⌘K` / `Ctrl+K`).
    Search,
    /// DB3: the routine day an exercise is added to.
    AddToRoutine(ExerciseId),
}

/// The routine to show beside the list once unsaved changes are discarded
/// (`None`: a new one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwitchTo(pub Option<RoutineId>);

/// The routine being edited: what the editor shows, kept here so it
/// survives picking exercises in the library and switching tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorDraft {
    /// The routine, `None` until a new one is saved.
    pub routine: Option<RoutineId>,
    /// Name being edited.
    pub name: String,
    /// Content being edited.
    pub content: RoutineContent,
    /// Index of the day shown.
    pub day: usize,
    /// Saving was tried with problems: show them inline.
    pub show_problems: bool,
    saved_name: String,
    saved_content: RoutineContent,
}

impl EditorDraft {
    /// A draft of `routine` as saved (`None`: a new routine).
    #[must_use]
    pub fn new(routine: Option<RoutineId>, name: String, content: RoutineContent) -> Self {
        Self {
            routine,
            saved_name: name.clone(),
            saved_content: content.clone(),
            name,
            content,
            day: 0,
            show_problems: false,
        }
    }

    /// Whether it differs from what is saved.
    #[must_use]
    pub fn dirty(&self) -> bool {
        self.name != self.saved_name || self.content != self.saved_content
    }

    /// The day shown, clamped to the days there are.
    #[must_use]
    pub fn day_index(&self) -> usize {
        self.day.min(self.content.days.len().saturating_sub(1))
    }

    /// The day shown, to change it.
    pub fn day_mut(&mut self) -> Option<&mut myos_core::routine::RoutineDay> {
        let index = self.day_index();
        self.content.days.get_mut(index)
    }

    /// The day holding `item`, to change it.
    pub fn day_of_mut(
        &mut self,
        item: RoutineItemId,
    ) -> Option<&mut myos_core::routine::RoutineDay> {
        self.content
            .days
            .iter_mut()
            .find(|day| day.place(item).is_some())
    }

    /// One line of text [`EditorDraft::decode`] reads back: the routine (or
    /// `new`), the day shown, whether problems show, then the name and the
    /// content being edited and as saved, in hex (the stored routine
    /// encoding). `None` when the content cannot be encoded.
    fn encode(&self) -> Option<String> {
        let content = myos_store::transfer::routine_to_bytes(&self.content).ok()?;
        let saved = myos_store::transfer::routine_to_bytes(&self.saved_content).ok()?;
        Some(
            [
                self.routine
                    .map_or_else(|| "new".to_owned(), |id| id.uuid().to_string()),
                self.day.to_string(),
                u8::from(self.show_problems).to_string(),
                hex(self.name.as_bytes()),
                hex(self.saved_name.as_bytes()),
                hex(&content),
                hex(&saved),
            ]
            .join("|"),
        )
    }

    /// The draft [`EditorDraft::encode`] wrote; `None` when unreadable.
    fn decode(line: &str) -> Option<Self> {
        let mut parts = line.split('|');
        let routine = match parts.next()? {
            "new" => None,
            id => Some(RoutineId::from(id.parse::<uuid::Uuid>().ok()?)),
        };
        let day = parts.next()?.parse().ok()?;
        let show_problems = parts.next()? == "1";
        let name = String::from_utf8(unhex(parts.next()?)?).ok()?;
        let saved_name = String::from_utf8(unhex(parts.next()?)?).ok()?;
        let content = myos_store::transfer::routine_from_bytes(&unhex(parts.next()?)?).ok()?;
        let saved_content =
            myos_store::transfer::routine_from_bytes(&unhex(parts.next()?)?).ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            routine,
            name,
            content,
            day,
            show_problems,
            saved_name,
            saved_content,
        })
    }

    /// Record that it was saved as `routine`.
    pub fn saved(&mut self, routine: RoutineId) {
        self.routine = Some(routine);
        self.saved_name.clone_from(&self.name);
        self.saved_content = self.content.clone();
        self.show_problems = false;
    }
}

/// How a meal is being logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MealMode {
    /// N3: plate size and protein, no amounts.
    Quick,
    /// N2: foods and amounts.
    Detailed,
}

/// A food of the meal being logged, with its amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftItem {
    /// The food.
    pub choice: FoodChoice,
    /// Portion the amount is counted in, when it has one.
    pub portion: Option<String>,
    /// Amount, milligrams.
    pub grams_mg: u32,
}

impl DraftItem {
    /// `choice` with its default amount.
    #[must_use]
    pub fn new(choice: FoodChoice) -> Self {
        let (portion, grams_mg) = choice.default_amount();
        let portion = portion.map(|portion| portion.label.clone());
        Self {
            choice,
            portion,
            grams_mg,
        }
    }

    /// The meal item it becomes.
    #[must_use]
    pub fn item(&self) -> MealItem {
        self.choice.item(self.grams_mg, self.portion.as_deref())
    }

    /// Grams of one portion of it, when counted in portions.
    #[must_use]
    pub fn portion_grams(&self) -> Option<u32> {
        self.portion
            .as_deref()
            .and_then(|label| self.choice.portion(label))
            .map(|portion| portion.grams_mg)
    }
}

/// The meal being logged or edited (N2 / N3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MealDraft {
    /// The meal edited; `None` for a new one.
    pub meal: Option<MealId>,
    /// Day it belongs to.
    pub day: Date,
    /// Slot.
    pub slot: Option<MealSlot>,
    /// Planned meal it is logged against.
    pub plan_meal: Option<PlannedMealId>,
    /// Its name on the screen (the planned meal's or the slot's).
    pub title: Option<String>,
    /// Minutes after midnight it was eaten, on the user's clock.
    pub minute: u16,
    /// Quick or detailed.
    pub mode: MealMode,
    /// Foods (detailed).
    pub items: Vec<DraftItem>,
    /// Plate size (quick).
    pub size: PortionSize,
    /// Protein level (quick).
    pub protein: Option<ProteinLevel>,
    /// Saving was tried with nothing to save.
    pub show_problems: bool,
}

impl MealDraft {
    /// A new meal of `day` at `minute`, in `mode`.
    #[must_use]
    pub const fn new(day: Date, minute: u16, mode: MealMode) -> Self {
        Self {
            meal: None,
            day,
            slot: Some(slot_at(minute)),
            plan_meal: None,
            title: None,
            minute,
            mode,
            items: Vec::new(),
            size: PortionSize::Medium,
            protein: None,
            show_problems: false,
        }
    }

    /// Add `choice` with its default amount, unless the meal has it.
    pub fn add(&mut self, choice: FoodChoice) {
        if self.position(&choice.food).is_none() {
            self.put(DraftItem::new(choice));
        }
    }

    /// Where `food` is in the meal.
    #[must_use]
    pub fn position(&self, food: &FoodRef) -> Option<usize> {
        self.items.iter().position(|item| item.choice.food == *food)
    }

    /// Put `item` in the meal: a food already in it takes the new amount.
    pub fn put(&mut self, item: DraftItem) {
        match self.position(&item.choice.food) {
            Some(at) => self.items[at] = item,
            None => self.items.push(item),
        }
        self.show_problems = false;
    }

    /// Drop `food`.
    pub fn remove(&mut self, food: &FoodRef) {
        self.items.retain(|item| item.choice.food != *food);
    }

    /// The meal items.
    #[must_use]
    pub fn meal_items(&self) -> Vec<MealItem> {
        self.items.iter().map(DraftItem::item).collect()
    }

    /// Whether both would log the same meal: the same foods and amounts (a
    /// detailed log) or plate and protein (a quick one), at the same time
    /// and slot. The mode shown does not count.
    #[must_use]
    pub fn same_meal(&self, other: &Self) -> bool {
        self.minute == other.minute
            && self.slot == other.slot
            && self.items == other.items
            && (self.mode == MealMode::Detailed
                || (self.size == other.size && self.protein == other.protein))
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _infallible = write!(text, "{byte:02x}");
        text
    })
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// A file being imported: what it holds, what each exercise name was
/// matched to, and once written, what the import did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportDraft {
    /// What the file holds.
    pub review: myos_app::imports::ImportReview,
    /// The exercise each name imports as; names left out are not imported.
    pub matches: std::collections::BTreeMap<String, NamedChoice>,
    /// The name being matched in the library.
    pub picking: Option<String>,
    /// What writing it did.
    pub report: Option<myos_store::ImportReport>,
}

/// The exercise a name of an imported file is matched to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedChoice {
    /// The exercise.
    pub id: ExerciseId,
    /// Its name.
    pub name: Option<String>,
}

impl ImportDraft {
    /// A draft of `review` with each name matched to its first candidate.
    #[must_use]
    pub fn new(review: myos_app::imports::ImportReview) -> Self {
        let matches = review
            .names
            .iter()
            .filter_map(|name| {
                name.candidates.first().map(|first| {
                    (
                        name.name.clone(),
                        NamedChoice {
                            id: first.id,
                            name: first.name.clone(),
                        },
                    )
                })
            })
            .collect();
        Self {
            review,
            matches,
            picking: None,
            report: None,
        }
    }

    /// The matches as the import writes them.
    #[must_use]
    pub fn chosen(&self) -> std::collections::HashMap<String, ExerciseId> {
        self.matches
            .iter()
            .map(|(name, choice)| (name.clone(), choice.id))
            .collect()
    }

    /// Workouts with at least one set whose exercise is matched.
    #[must_use]
    pub fn importable_workouts(&self) -> usize {
        self.review
            .preview
            .workouts
            .iter()
            .filter(|workout| {
                workout
                    .sets
                    .iter()
                    .any(|set| self.matches.contains_key(&set.exercise))
            })
            .count()
    }
}

/// The usual slot of a meal eaten at `minute` (the draft's default; the
/// user changes it).
#[must_use]
pub const fn slot_at(minute: u16) -> MealSlot {
    match minute {
        0..630 => MealSlot::Breakfast,
        630..930 => MealSlot::Lunch,
        930..1170 => MealSlot::Snack,
        _ => MealSlot::Dinner,
    }
}

/// Where the user is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nav {
    tab: Tab,
    stacks: [Vec<Route>; 4],
    sheet: Option<Sheet>,
    /// Exercises added to the live session that have no set yet, in order.
    planned: Vec<ExerciseId>,
    /// The routine being edited.
    editor: Option<EditorDraft>,
    /// Back was asked while the editor had unsaved changes.
    confirm_discard: bool,
    /// Another routine was chosen beside the editor while it had unsaved
    /// changes: opened once they are discarded.
    switch_to: Option<SwitchTo>,
    /// The meal being logged.
    meal: Option<MealDraft>,
    /// The file being imported (shared: the preview can be large).
    import: Option<std::rc::Rc<ImportDraft>>,
    /// The meal as it was when the editor opened, to tell unsaved changes.
    meal_opened: Option<MealDraft>,
    /// Back was asked while the meal had unsaved changes.
    confirm_meal_discard: bool,
    /// A client's card the professional panel opens next (a pushed alert
    /// tapped).
    pro_client: Option<uuid::Uuid>,
    /// A pushed message that arrived while the app was on screen, shown
    /// as a notice.
    notice: Option<crate::context::PushNotice>,
}

impl Nav {
    /// Open a client's card in the professional panel (the panel takes it
    /// with [`Nav::take_pro_client`]).
    pub fn open_pro_client(&mut self, client: uuid::Uuid) {
        self.sheet = None;
        self.pro_client = Some(client);
    }

    /// The client card asked for, once.
    pub const fn take_pro_client(&mut self) -> Option<uuid::Uuid> {
        self.pro_client.take()
    }

    /// The client card asked for, without taking it.
    #[must_use]
    pub const fn pro_client(&self) -> Option<uuid::Uuid> {
        self.pro_client
    }

    /// Show `notice` (replacing one not seen yet).
    pub fn show_notice(&mut self, notice: crate::context::PushNotice) {
        self.notice = Some(notice);
    }

    /// The notice to show, once.
    pub const fn take_notice(&mut self) -> Option<crate::context::PushNotice> {
        self.notice.take()
    }

    /// The notice waiting, without taking it.
    #[must_use]
    pub const fn notice(&self) -> Option<&crate::context::PushNotice> {
        self.notice.as_ref()
    }
    /// The selected tab.
    #[must_use]
    pub const fn tab(&self) -> Tab {
        self.tab
    }

    /// The selected tab's stack, root first (empty at the tab root).
    #[must_use]
    pub fn stack(&self) -> &[Route] {
        &self.stacks[self.tab.index()]
    }

    /// The screen on top of the selected tab, `None` at its root.
    #[must_use]
    pub fn top(&self) -> Option<&Route> {
        self.stack().last()
    }

    /// The open sheet.
    #[must_use]
    pub const fn sheet(&self) -> Option<&Sheet> {
        self.sheet.as_ref()
    }

    /// Whether back has somewhere to go (a sheet to close, a screen to pop).
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.sheet.is_some() || !self.stack().is_empty()
    }

    /// Select `tab`; selecting the current tab again returns to its root
    /// (asking first when that would leave unsaved routine changes).
    pub fn select(&mut self, tab: Tab) {
        self.sheet = None;
        if self.tab == tab {
            if self.guards_editor() {
                self.confirm_discard = true;
                return;
            }
            if self.guards_meal() {
                self.confirm_meal_discard = true;
                return;
            }
            if self
                .stack()
                .iter()
                .any(|route| matches!(route, Route::RoutineEditor(_)))
            {
                self.editor = None;
            }
            self.stacks[tab.index()].clear();
        }
        self.tab = tab;
    }

    /// Open the routines on the Yo tab (from Yo's chip, the sidebar, Hoy).
    pub fn open_routines(&mut self) {
        self.sheet = None;
        self.tab = Tab::Me;
        let stack = &mut self.stacks[Tab::Me.index()];
        if stack.contains(&Route::Routines) {
            while stack.last() != Some(&Route::Routines) {
                stack.pop();
            }
        } else {
            stack.clear();
            stack.push(Route::Routines);
        }
    }

    /// Open the plan on the Yo tab (from Yo's chip, the sidebar).
    pub fn open_plan(&mut self) {
        self.sheet = None;
        self.tab = Tab::Me;
        let stack = &mut self.stacks[Tab::Me.index()];
        if stack.contains(&Route::Plan) {
            while stack.last() != Some(&Route::Plan) {
                stack.pop();
            }
        } else {
            stack.clear();
            stack.push(Route::Plan);
        }
    }

    /// Open the day's diet on the Yo tab (from Yo's chip and card, the
    /// sidebar).
    pub fn open_diet(&mut self) {
        self.open_on_me(Route::Diet(None));
    }

    /// Open the settings on Yo's stack: the index, then `section` over it
    /// when given (the rail and sidebar reach them too).
    pub fn open_settings(&mut self, section: Option<Section>) {
        self.open_on_me(Route::Settings(None));
        if let Some(section) = section {
            self.push(Route::Settings(Some(section)));
        }
    }

    /// The settings section on top of the stack, if the settings are open.
    #[must_use]
    pub fn settings_section(&self) -> Option<Option<Section>> {
        match self.top() {
            Some(Route::Settings(section)) => Some(*section),
            _ => None,
        }
    }

    fn open_on_me(&mut self, root: Route) {
        self.sheet = None;
        self.tab = Tab::Me;
        let stack = &mut self.stacks[Tab::Me.index()];
        if stack.contains(&root) {
            while stack.last() != Some(&root) {
                stack.pop();
            }
        } else {
            stack.clear();
            stack.push(root);
        }
    }

    /// Log or edit a meal: show the editor over the current screen (DB4
    /// keeps it beside the day with [`Nav::adopt_meal`]).
    pub fn log_meal(&mut self, draft: MealDraft) {
        self.meal_opened = Some(draft.clone());
        self.meal = Some(draft);
        self.confirm_meal_discard = false;
        self.push(Route::Meal);
    }

    /// Put `draft` in place without moving (the desktop day shows it
    /// beside the meals).
    pub fn adopt_meal(&mut self, draft: MealDraft) {
        self.meal_opened = Some(draft.clone());
        self.meal = Some(draft);
    }

    /// Whether the meal being logged differs from how it opened: foods,
    /// amounts, the plate and protein of a quick log, the time or the slot.
    #[must_use]
    pub fn meal_dirty(&self) -> bool {
        match (&self.meal, &self.meal_opened) {
            (Some(now), Some(opened)) => !now.same_meal(opened),
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// Back was asked with unsaved meal changes: the editor asks whether to
    /// discard them.
    #[must_use]
    pub const fn confirm_meal_discard(&self) -> bool {
        self.confirm_meal_discard
    }

    /// Keep logging the meal (the discard question was answered no).
    pub const fn keep_meal(&mut self) {
        self.confirm_meal_discard = false;
    }

    fn guards_meal(&self) -> bool {
        self.meal_dirty()
            && self
                .stack()
                .iter()
                .any(|route| matches!(route, Route::Meal))
    }

    /// The meal being logged.
    #[must_use]
    pub const fn meal(&self) -> Option<&MealDraft> {
        self.meal.as_ref()
    }

    /// The meal being logged, to change it.
    pub const fn meal_mut(&mut self) -> Option<&mut MealDraft> {
        self.meal.as_mut()
    }

    /// The meal was saved or dropped: leave the editor.
    pub fn close_meal(&mut self) {
        self.meal = None;
        self.meal_opened = None;
        self.confirm_meal_discard = false;
        self.sheet = None;
        self.remove(|route| matches!(route, Route::Meal));
    }

    /// The file being imported.
    #[must_use]
    pub fn import(&self) -> Option<&ImportDraft> {
        self.import.as_deref()
    }

    /// The file being imported, to change it.
    pub fn import_mut(&mut self) -> Option<&mut ImportDraft> {
        self.import.as_mut().map(std::rc::Rc::make_mut)
    }

    /// Hold `draft` as the file being imported.
    pub fn set_import(&mut self, draft: ImportDraft) {
        self.import = Some(std::rc::Rc::new(draft));
    }

    /// Open the import on Yo's stack (from R1 and the integrations).
    pub fn open_import(&mut self) {
        self.import = None;
        self.push(Route::Import);
    }

    /// Leave the import (done or dropped).
    pub fn close_import(&mut self) {
        self.import = None;
        self.sheet = None;
        self.remove(|route| {
            matches!(
                route,
                Route::Import | Route::Library(LibraryPurpose::MatchImport)
            )
        });
    }

    /// The routine being edited.
    #[must_use]
    pub const fn editor(&self) -> Option<&EditorDraft> {
        self.editor.as_ref()
    }

    /// The routine being edited, to change it.
    pub const fn editor_mut(&mut self) -> Option<&mut EditorDraft> {
        self.editor.as_mut()
    }

    /// Start editing `draft` and show the editor.
    pub fn edit(&mut self, draft: EditorDraft) {
        let route = Route::RoutineEditor(draft.routine);
        self.editor = Some(draft);
        self.confirm_discard = false;
        self.push(route);
    }

    /// Put `draft` in place without moving (the editor opened from a saved
    /// navigation, or the desktop detail pane).
    pub fn adopt(&mut self, draft: EditorDraft) {
        self.editor = Some(draft);
    }

    /// Back was asked with unsaved routine changes: the editor asks
    /// whether to discard them.
    #[must_use]
    pub const fn confirm_discard(&self) -> bool {
        self.confirm_discard
    }

    /// Keep editing (the discard question was answered no).
    pub const fn keep_editing(&mut self) {
        self.confirm_discard = false;
        self.switch_to = None;
    }

    /// Ask before leaving unsaved changes for `routine` (beside the editor,
    /// on wide windows).
    pub const fn ask_switch(&mut self, routine: Option<RoutineId>) {
        self.switch_to = Some(SwitchTo(routine));
        self.confirm_discard = true;
    }

    /// Leave the editor for the list: at once without unsaved changes,
    /// else the editor asks first.
    pub fn close_editor(&mut self) {
        if self.editor.as_ref().is_some_and(EditorDraft::dirty) {
            self.switch_to = None;
            self.confirm_discard = true;
        } else {
            self.discard_editor();
        }
    }

    /// The routine to open once the changes were discarded.
    pub const fn take_switch(&mut self) -> Option<SwitchTo> {
        self.switch_to.take()
    }

    /// Drop the routine changes and leave the editor.
    pub fn discard_editor(&mut self) {
        self.confirm_discard = false;
        self.editor = None;
        self.sheet = None;
        self.remove(|route| matches!(route, Route::RoutineEditor(_)));
    }

    fn guards_editor(&self) -> bool {
        self.editor.as_ref().is_some_and(EditorDraft::dirty)
            && self
                .stack()
                .iter()
                .any(|route| matches!(route, Route::RoutineEditor(_)))
    }

    /// Push `route` on the current tab; a route already on top is not
    /// pushed twice.
    pub fn push(&mut self, route: Route) {
        self.sheet = None;
        let stack = &mut self.stacks[self.tab.index()];
        if stack.last() != Some(&route) {
            stack.push(route);
        }
    }

    /// Replace the top of the current tab (the live session becomes its
    /// summary).
    pub fn replace(&mut self, route: Route) {
        let stack = &mut self.stacks[self.tab.index()];
        stack.pop();
        stack.push(route);
    }

    /// Pop every screen of the current tab whose route `drop` matches.
    pub fn remove(&mut self, drop: impl Fn(&Route) -> bool) {
        for stack in &mut self.stacks {
            stack.retain(|route| !drop(route));
        }
    }

    /// Open `sheet` over the current screen.
    pub fn open(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
    }

    /// Close the sheet; the guide of a routine's exercise goes back to the
    /// exercise's own sheet.
    pub fn close(&mut self) {
        self.sheet = match self.sheet.take() {
            Some(Sheet::Guide(_, Some(item))) => Some(Sheet::RoutineItem(item)),
            _ => None,
        };
    }

    /// Back: close the sheet, else pop the current tab. `false` when there
    /// was nowhere to go.
    pub fn back(&mut self) -> bool {
        if self.sheet.is_some() {
            self.close();
            return true;
        }
        if self.confirm_discard {
            self.keep_editing();
            return true;
        }
        if self.confirm_meal_discard {
            self.keep_meal();
            return true;
        }
        if matches!(self.top(), Some(Route::Meal)) && self.guards_meal() {
            self.confirm_meal_discard = true;
            return true;
        }
        let editing = matches!(self.top(), Some(Route::RoutineEditor(_)));
        if editing && self.guards_editor() {
            self.confirm_discard = true;
            return true;
        }
        let popped = self.stacks[self.tab.index()].pop();
        if editing {
            self.editor = None;
        }
        if popped == Some(Route::Meal) {
            self.meal = None;
            self.meal_opened = None;
        }
        if popped == Some(Route::Import) {
            self.import = None;
        }
        popped.is_some()
    }

    /// Exercises added to the live session without a set yet.
    #[must_use]
    pub fn planned(&self) -> &[ExerciseId] {
        &self.planned
    }

    /// Add `exercise` to the live session's plan (once).
    pub fn plan(&mut self, exercise: ExerciseId) {
        if !self.planned.contains(&exercise) {
            self.planned.push(exercise);
        }
    }

    /// Drop `exercise` from the plan.
    pub fn unplan(&mut self, exercise: ExerciseId) {
        self.planned.retain(|planned| *planned != exercise);
    }

    /// Put `with` in place of `exercise` in the live session's plan: at its
    /// place when it has no set yet, else next after the exercises with
    /// sets (its sets stay).
    pub fn swap_planned(&mut self, exercise: ExerciseId, with: ExerciseId) {
        if exercise == with {
            return;
        }
        self.planned.retain(|planned| *planned != with);
        match self.planned.iter().position(|planned| *planned == exercise) {
            Some(at) => self.planned[at] = with,
            None => self.planned.insert(0, with),
        }
    }

    /// Forget the plan (the session ended).
    pub fn clear_plan(&mut self) {
        self.planned.clear();
    }

    /// Open a link: on the Hoy tab, over whatever it showed.
    pub fn open_link(&mut self, kind: LinkKind, token: String) {
        self.tab = Tab::Today;
        self.push(Route::Link(kind, token));
    }

    /// Text that [`Nav::decode`] reads back: the tab, each stack, the live
    /// session's planned exercises and the routine being edited (unsaved
    /// changes included, so a killed app comes back to them). Sheets, links
    /// and the meal being logged are not kept.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut text = self.tab.key().to_owned();
        for tab in Tab::ALL {
            text.push('\n');
            text.push_str(tab.key());
            for route in &self.stacks[tab.index()] {
                if let Some(route) = route.encode() {
                    text.push('|');
                    text.push_str(&route);
                }
            }
        }
        text.push_str("\nplan");
        for exercise in &self.planned {
            text.push('|');
            text.push_str(&exercise.uuid().to_string());
        }
        if let Some(line) = self.editor.as_ref().and_then(EditorDraft::encode) {
            text.push_str("\neditor|");
            text.push_str(&line);
        }
        text
    }

    /// The navigation [`Nav::encode`] wrote; routes this build cannot read
    /// are left out.
    #[must_use]
    pub fn decode(text: &str) -> Self {
        let mut nav = Self::default();
        let tab_of = |key: &str| Tab::ALL.into_iter().find(|tab| tab.key() == key);
        let mut lines = text.lines();
        if let Some(tab) = lines.next().and_then(tab_of) {
            nav.tab = tab;
        }
        for line in lines {
            if let Some(editor) = line.strip_prefix("editor|") {
                nav.editor = EditorDraft::decode(editor);
                continue;
            }
            if let Some(planned) = line.strip_prefix("plan") {
                nav.planned = planned
                    .split('|')
                    .filter_map(|id| id.parse::<uuid::Uuid>().ok().map(ExerciseId::from))
                    .collect();
                continue;
            }
            let mut parts = line.split('|');
            let Some(tab) = parts.next().and_then(tab_of) else {
                continue;
            };
            nav.stacks[tab.index()] = parts.filter_map(Route::decode).collect();
        }
        nav
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> (SessionId, Date) {
        (
            SessionId::from(uuid::Uuid::from_u128(7)),
            jiff::civil::date(2026, 12, 22),
        )
    }

    #[test]
    fn each_tab_keeps_its_stack_and_back_pops_it() {
        let mut nav = Nav::default();
        assert!(!nav.can_go_back());
        nav.push(Route::Muscle(Muscle::Hamstrings));
        nav.push(Route::Muscle(Muscle::Hamstrings));
        assert_eq!(nav.stack().len(), 1, "the same route is not pushed twice");
        nav.select(Tab::Progress);
        nav.push(Route::History);
        nav.select(Tab::Today);
        assert_eq!(nav.top(), Some(&Route::Muscle(Muscle::Hamstrings)));
        nav.open(Sheet::Register);
        assert!(nav.back(), "the sheet closes first");
        assert_eq!(nav.sheet(), None);
        assert!(nav.back());
        assert!(!nav.back(), "nothing left at the root");
        nav.select(Tab::Progress);
        nav.select(Tab::Progress);
        assert_eq!(
            nav.top(),
            None,
            "selecting the tab again returns to its root"
        );
    }

    #[test]
    fn the_meal_draft_lives_while_its_editor_does() {
        let mut nav = Nav::default();
        nav.open_diet();
        assert_eq!((nav.tab(), nav.top()), (Tab::Me, Some(&Route::Diet(None))));
        nav.log_meal(MealDraft::new(
            jiff::civil::date(2026, 11, 18),
            17 * 60,
            MealMode::Quick,
        ));
        assert_eq!(nav.top(), Some(&Route::Meal));
        assert_eq!(nav.meal().and_then(|meal| meal.slot), Some(MealSlot::Snack));
        assert!(
            !nav.encode().contains("meal"),
            "an unsaved meal is not kept"
        );
        assert!(nav.back());
        assert_eq!(nav.meal(), None, "back drops the draft");
        nav.log_meal(MealDraft::new(
            jiff::civil::date(2026, 11, 18),
            8 * 60,
            MealMode::Detailed,
        ));
        nav.close_meal();
        assert_eq!((nav.top(), nav.meal()), (Some(&Route::Diet(None)), None));
        assert_eq!(slot_at(13 * 60), MealSlot::Lunch);
        assert_eq!(slot_at(21 * 60), MealSlot::Dinner);
    }

    #[test]
    fn a_swap_keeps_the_place_of_the_exercise() {
        let id = |n| ExerciseId::from(uuid::Uuid::from_u128(n));
        let mut nav = Nav::default();
        nav.plan(id(1));
        nav.plan(id(2));
        nav.swap_planned(id(1), id(3));
        assert_eq!(nav.planned(), [id(3), id(2)]);
        nav.swap_planned(id(2), id(3));
        assert_eq!(nav.planned(), [id(3)], "never planned twice");
        // An exercise with sets is not in the plan: the new one comes next.
        nav.swap_planned(id(9), id(4));
        assert_eq!(nav.planned(), [id(4), id(3)]);
        nav.swap_planned(id(4), id(4));
        assert_eq!(nav.planned(), [id(4), id(3)]);
    }

    #[test]
    fn links_open_on_today_and_are_never_saved() {
        let mut nav = Nav::default();
        nav.select(Tab::Map);
        nav.open_link(LinkKind::RoutineShare, "secret".into());
        assert_eq!(nav.tab(), Tab::Today);
        assert_eq!(
            nav.top(),
            Some(&Route::Link(LinkKind::RoutineShare, "secret".into()))
        );
        assert!(!nav.encode().contains("secret"));
    }

    #[test]
    fn the_navigation_survives_a_restart() {
        let (id, day) = session();
        let mut nav = Nav::default();
        nav.push(Route::Live);
        nav.select(Tab::Map);
        nav.push(Route::Muscle(Muscle::LateralDeltoids));
        nav.push(Route::Library(LibraryPurpose::ForMuscle(Muscle::Calves)));
        nav.push(Route::Library(LibraryPurpose::AddToSession(Some(
            Modality::Swimming,
        ))));
        nav.select(Tab::Progress);
        nav.push(Route::History);
        nav.push(Route::Session(id, day));
        nav.select(Tab::Me);
        nav.push(Route::Routines);
        nav.push(Route::RoutineEditor(None));
        nav.push(Route::RoutineEditor(Some(RoutineId::from(
            uuid::Uuid::from_u128(5),
        ))));
        nav.push(Route::Library(LibraryPurpose::PickForRoutine));
        nav.push(Route::RoutineShare(RoutineId::from(uuid::Uuid::from_u128(
            5,
        ))));
        nav.open_plan();
        nav.push(Route::Event(None));
        nav.push(Route::Event(Some(EventId::from(uuid::Uuid::from_u128(6)))));
        nav.push(Route::Library(LibraryPurpose::Calibrate));
        nav.select(Tab::Today);
        nav.push(Route::Calibration(ExerciseId::from(uuid::Uuid::from_u128(
            8,
        ))));
        nav.select(Tab::Progress);
        nav.push(Route::Exercise(ExerciseId::from(uuid::Uuid::from_u128(9))));
        nav.plan(ExerciseId::from(uuid::Uuid::from_u128(11)));
        nav.select(Tab::Map);
        let restored = Nav::decode(&nav.encode());
        assert_eq!(restored, nav);
        let mut diet = Nav::default();
        diet.open_diet();
        diet.push(Route::Diet(Some(jiff::civil::date(2026, 11, 17))));
        diet.push(Route::NutritionPlan);
        diet.push(Route::NutritionPlanEditor);
        diet.push(Route::Projection);
        diet.push(Route::CheckIns);
        diet.push(Route::Import);
        assert_eq!(Nav::decode(&diet.encode()), diet);
        for section in Section::ALL {
            let mut settings = Nav::default();
            settings.open_settings(Some(section));
            settings.push(Route::Cycle);
            assert_eq!(Nav::decode(&settings.encode()), settings);
            assert_eq!(
                settings.stack()[..2],
                [Route::Settings(None), Route::Settings(Some(section))]
            );
        }
        assert_eq!(Nav::decode("me\nme|settings:nope").stack(), []);
        assert_eq!(Nav::decode("garbage\nmap|nope|missing").stack(), []);
        let partial = Nav::decode("map\nmap|nope|missing");
        assert_eq!(partial.stack(), [Route::Missing]);
    }

    #[test]
    fn unsaved_routine_changes_are_asked_about_before_leaving() {
        use myos_core::routine::RoutineDay;
        let mut nav = Nav::default();
        nav.open_routines();
        assert_eq!((nav.tab(), nav.top()), (Tab::Me, Some(&Route::Routines)));
        nav.edit(EditorDraft::new(
            None,
            String::new(),
            RoutineContent::default(),
        ));
        assert!(nav.back(), "nothing changed: back leaves");
        assert_eq!(nav.top(), Some(&Route::Routines));
        assert_eq!(nav.editor(), None);

        nav.edit(EditorDraft::new(
            None,
            String::new(),
            RoutineContent::default(),
        ));
        if let Some(draft) = nav.editor_mut() {
            draft.content.days.push(RoutineDay::new("A"));
        }
        assert!(nav.back());
        assert!(nav.confirm_discard(), "asks instead of leaving");
        assert!(matches!(nav.top(), Some(Route::RoutineEditor(None))));
        assert!(nav.back(), "back again keeps editing");
        assert!(!nav.confirm_discard());
        nav.select(Tab::Me);
        assert!(nav.confirm_discard(), "the tab's root would lose it too");
        nav.discard_editor();
        assert_eq!(nav.top(), Some(&Route::Routines));
        assert_eq!(nav.editor(), None);
    }

    #[test]
    fn the_routine_being_edited_survives_a_restart_with_its_changes() {
        use myos_core::routine::{RoutineDay, RoutineItem};
        let mut nav = Nav::default();
        nav.open_routines();
        let routine = RoutineId::from(uuid::Uuid::from_u128(5));
        let mut saved = RoutineContent::default();
        saved.days.push(RoutineDay::new("Empuje"));
        nav.edit(EditorDraft::new(
            Some(routine),
            "PPL".to_owned(),
            saved.clone(),
        ));
        if let Some(draft) = nav.editor_mut() {
            draft.name = "PPL | nueva".to_owned();
            let mut day = RoutineDay::new("Tirón");
            day.weekdays =
                myos_core::routine::Weekdays::default().with(jiff::civil::Weekday::Wednesday);
            day.push([RoutineItem::new(
                ExerciseId::from(uuid::Uuid::from_u128(3)),
                4,
            )]);
            draft.content.days.push(day);
            draft.day = 1;
        }
        let restored = Nav::decode(&nav.encode());
        assert_eq!(restored, nav, "the draft and the stack come back");
        let draft = restored.editor().expect("draft kept");
        assert!(draft.dirty(), "still unsaved");
        assert_eq!(draft.saved_content, saved);
        assert_eq!(restored.top(), Some(&Route::RoutineEditor(Some(routine))));
        // A damaged line is dropped, the rest of the navigation stays.
        let damaged = nav.encode().replace("editor|", "editor|zz");
        let partial = Nav::decode(&damaged);
        assert_eq!(partial.editor(), None);
        assert_eq!(partial.top(), nav.top());
    }

    #[test]
    fn a_meal_with_unsaved_foods_asks_before_back_leaves_it() {
        let mut nav = Nav::default();
        let day = jiff::civil::date(2026, 11, 18);
        nav.log_meal(MealDraft::new(day, 12 * 60, MealMode::Detailed));
        assert!(!nav.meal_dirty());
        assert!(nav.back(), "nothing added: back leaves");
        assert_eq!(nav.meal(), None);

        nav.log_meal(MealDraft::new(day, 12 * 60, MealMode::Detailed));
        if let Some(draft) = nav.meal_mut() {
            draft.minute = 13 * 60;
        }
        assert!(nav.meal_dirty());
        assert!(nav.back());
        assert!(nav.confirm_meal_discard(), "asks instead of leaving");
        assert_eq!(nav.top(), Some(&Route::Meal));
        assert!(nav.back(), "back again keeps logging");
        assert!(!nav.confirm_meal_discard());
        assert!(nav.meal().is_some());
        nav.select(Tab::Today);
        assert!(
            nav.confirm_meal_discard(),
            "the tab's root would lose it too"
        );
        nav.close_meal();
        assert_eq!((nav.top(), nav.meal()), (None, None));
    }

    #[test]
    fn immersive_screens_hide_the_navigation() {
        let (id, day) = session();
        assert!(Route::Live.immersive());
        assert!(Route::Summary(id, day).immersive());
        assert!(Route::Calibration(ExerciseId::from(uuid::Uuid::from_u128(1))).immersive());
        assert!(!Route::History.immersive());
    }
}
