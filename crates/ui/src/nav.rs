//! Navigation: four tab roots, a back stack per tab, one sheet at a time
//! on top, and the links the app is opened with.
//!
//! The same [`Nav`] drives every width: phones show the top of the current
//! stack with the floating tab bar, wider windows the rail or the sidebar
//! with the same stacks. [`Nav::encode`] / [`Nav::decode`] keep it across a
//! process restart (Android may kill the app in the background).

use jiff::civil::Date;
use myos_app::links::LinkKind;
use myos_core::code::Code as _;
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::muscle::Muscle;
use myos_core::plan::SuggestionId;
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
}

impl Route {
    /// Whether the screen takes the whole window (no tab bar, rail or
    /// sidebar): logging and its summary.
    #[must_use]
    pub const fn immersive(&self) -> bool {
        matches!(self, Self::Live | Self::Summary(..))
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
            Self::History => "history".to_owned(),
            Self::Session(id, day) => format!("session:{}:{day}", id.uuid()),
            Self::Live => "live".to_owned(),
            Self::Summary(id, day) => format!("summary:{}:{day}", id.uuid()),
            // Tokens are secrets: never written down.
            Self::Link(..) => return None,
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
    /// Claro / Oscuro / Sistema.
    Appearance,
    /// R7: how the exercise being logged is done.
    Technique(ExerciseId),
    /// E1: the starter routine's preview.
    Starter,
}

/// Where the user is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nav {
    tab: Tab,
    stacks: [Vec<Route>; 4],
    sheet: Option<Sheet>,
    /// Exercises added to the live session that have no set yet, in order.
    planned: Vec<ExerciseId>,
}

impl Nav {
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

    /// Select `tab`; selecting the current tab again returns to its root.
    pub fn select(&mut self, tab: Tab) {
        self.sheet = None;
        if self.tab == tab {
            self.stacks[tab.index()].clear();
        }
        self.tab = tab;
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
    pub const fn open(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
    }

    /// Close the sheet.
    pub const fn close(&mut self) {
        self.sheet = None;
    }

    /// Back: close the sheet, else pop the current tab. `false` when there
    /// was nowhere to go.
    pub fn back(&mut self) -> bool {
        if self.sheet.take().is_some() {
            return true;
        }
        self.stacks[self.tab.index()].pop().is_some()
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

    /// Text that [`Nav::decode`] reads back: the tab and each stack. Sheets
    /// and links are not kept.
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
        nav.push(Route::Exercise(ExerciseId::from(uuid::Uuid::from_u128(9))));
        nav.plan(ExerciseId::from(uuid::Uuid::from_u128(11)));
        nav.select(Tab::Map);
        let restored = Nav::decode(&nav.encode());
        assert_eq!(restored, nav);
        assert_eq!(Nav::decode("garbage\nmap|nope|missing").stack(), []);
        let partial = Nav::decode("map\nmap|nope|missing");
        assert_eq!(partial.stack(), [Route::Missing]);
    }

    #[test]
    fn immersive_screens_hide_the_navigation() {
        let (id, day) = session();
        assert!(Route::Live.immersive());
        assert!(Route::Summary(id, day).immersive());
        assert!(!Route::History.immersive());
    }
}
