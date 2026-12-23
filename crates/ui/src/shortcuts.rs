//! Desktop keyboard shortcuts (DB7's "Atajos de teclado") and the places
//! the sidebar, the shortcuts and the search reach.
//!
//! | Keys | What it does |
//! | --- | --- |
//! | `1` – `9` | the sidebar's destinations, in its order |
//! | `N` | Registrar (M2: a session, a meal, the weight) |
//! | `⌘K` / `Ctrl+K` | the search over screens, exercises and routines |
//! | `⌘,` / `Ctrl+,` | the settings |
//!
//! None of them fires while a text field is being typed in, while a sheet
//! or a question is open, or on a full-window screen (logging).

use freya::prelude::{Key, Modifiers};
use myos_uikit::{IconName, ShortcutKeys};

use crate::nav::{Nav, Section, Tab};

/// A destination of the sidebar (and of the rail and the tab bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// Hoy.
    Today,
    /// Mapa muscular.
    Map,
    /// Rutinas (DB2).
    Routines,
    /// Alimentación (DB4).
    Diet,
    /// Progreso.
    Progress,
    /// Mi plan (DB6).
    Plan,
    /// Yo.
    Me,
    /// Mis profesionales.
    Professionals,
    /// Ajustes (DB7).
    Settings,
}

impl Place {
    /// Every destination, in the sidebar's order (the number keys follow
    /// it).
    pub const ALL: [Self; 9] = [
        Self::Today,
        Self::Map,
        Self::Routines,
        Self::Diet,
        Self::Progress,
        Self::Plan,
        Self::Me,
        Self::Professionals,
        Self::Settings,
    ];

    /// The icon of its destination.
    #[must_use]
    pub const fn icon(self) -> IconName {
        match self {
            Self::Today => IconName::Home,
            Self::Map => IconName::Body,
            Self::Routines => IconName::Dumbbell,
            Self::Diet => IconName::Apple,
            Self::Progress => IconName::Progress,
            Self::Plan => IconName::Calendar,
            Self::Me => IconName::Profile,
            Self::Professionals => IconName::Users,
            Self::Settings => IconName::Settings,
        }
    }

    /// The message id of its name.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Today => "nav-today",
            Self::Map => "nav-map",
            Self::Routines => "nav-routines",
            Self::Diet => "nav-diet",
            Self::Progress => "nav-progress",
            Self::Plan => "nav-plan",
            Self::Me => "nav-me",
            Self::Professionals => "nav-professionals",
            Self::Settings => "settings-title",
        }
    }

    /// The tab whose root it is, for the destinations that are tabs.
    #[must_use]
    pub const fn tab(self) -> Option<Tab> {
        match self {
            Self::Today => Some(Tab::Today),
            Self::Map => Some(Tab::Map),
            Self::Progress => Some(Tab::Progress),
            Self::Me => Some(Tab::Me),
            Self::Routines | Self::Diet | Self::Plan | Self::Professionals | Self::Settings => None,
        }
    }

    /// Its number key, `1` to `9`.
    #[must_use]
    pub fn number(self) -> usize {
        Self::ALL
            .iter()
            .position(|place| *place == self)
            .map_or(0, |at| at + 1)
    }

    /// Go there, as pressing its destination does.
    pub fn open(self, nav: &mut Nav) {
        match self {
            Self::Today | Self::Map | Self::Progress | Self::Me => {
                if let Some(tab) = self.tab() {
                    nav.select(tab);
                }
            }
            Self::Routines => nav.open_routines(),
            Self::Diet => nav.open_diet(),
            Self::Plan => nav.open_plan(),
            Self::Professionals => nav.open_settings(Some(Section::Professionals)),
            Self::Settings => nav.open_settings(None),
        }
    }
}

/// What a key press asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shortcut {
    /// A number key: go to a destination.
    Go(Place),
    /// `N`: open Registrar.
    Register,
    /// `⌘K` / `Ctrl+K`: open the search.
    Search,
    /// `⌘,` / `Ctrl+,`: open the settings.
    Settings,
}

impl Shortcut {
    /// The shortcut `key` pressed with `modifiers` is, on a keyboard of
    /// `keys`' conventions; `None` for any other key.
    #[must_use]
    pub fn of(key: &Key, modifiers: Modifiers, keys: ShortcutKeys) -> Option<Self> {
        let Key::Character(text) = key else {
            return None;
        };
        let mut chars = text.chars();
        let (Some(character), None) = (chars.next(), chars.next()) else {
            return None;
        };
        if keys.command(modifiers) {
            return match character.to_ascii_lowercase() {
                'k' => Some(Self::Search),
                ',' => Some(Self::Settings),
                _ => None,
            };
        }
        if !ShortcutKeys::plain(modifiers) {
            return None;
        }
        match character {
            'n' | 'N' => Some(Self::Register),
            digit => digit
                .to_digit(10)
                .and_then(|number| usize::try_from(number).ok())
                .and_then(|number| number.checked_sub(1))
                .and_then(|at| Place::ALL.get(at).copied())
                .map(Self::Go),
        }
    }
}

/// `text` in lower case without the accents of Spanish and Portuguese
/// letters, so "alimentacion" finds "Alimentación".
#[must_use]
pub fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// Whether `name` matches what was typed: every word of `query` is inside
/// it, accents and case aside.
#[must_use]
pub fn matches(name: &str, query: &str) -> bool {
    let name = folded(name);
    folded(query)
        .split_whitespace()
        .all(|word| name.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(text: &str) -> Key {
        Key::Character(text.to_owned())
    }

    #[test]
    fn number_keys_follow_the_sidebar() {
        let keys = ShortcutKeys::Standard;
        assert_eq!(
            Shortcut::of(&character("1"), Modifiers::empty(), keys),
            Some(Shortcut::Go(Place::Today))
        );
        assert_eq!(
            Shortcut::of(&character("9"), Modifiers::empty(), keys),
            Some(Shortcut::Go(Place::Settings))
        );
        assert_eq!(
            Shortcut::of(&character("0"), Modifiers::empty(), keys),
            None
        );
        assert_eq!(
            Shortcut::of(&character("3"), Modifiers::CONTROL, keys),
            None,
            "a modifier makes it another key"
        );
        for (at, place) in Place::ALL.iter().enumerate() {
            assert_eq!(place.number(), at + 1);
        }
    }

    #[test]
    fn the_command_modifier_follows_the_keyboard() {
        let k = character("k");
        assert_eq!(
            Shortcut::of(&k, Modifiers::CONTROL, ShortcutKeys::Standard),
            Some(Shortcut::Search)
        );
        assert_eq!(
            Shortcut::of(&k, Modifiers::META, ShortcutKeys::Standard),
            None
        );
        assert_eq!(
            Shortcut::of(&k, Modifiers::META, ShortcutKeys::Apple),
            Some(Shortcut::Search)
        );
        assert_eq!(
            Shortcut::of(&k, Modifiers::CONTROL, ShortcutKeys::Apple),
            None,
            "Control is not Command on a Mac"
        );
        assert_eq!(
            Shortcut::of(&character(","), Modifiers::CONTROL, ShortcutKeys::Standard),
            Some(Shortcut::Settings)
        );
        assert_eq!(
            Shortcut::of(
                &character("K"),
                Modifiers::CONTROL | Modifiers::SHIFT,
                ShortcutKeys::Standard
            ),
            Some(Shortcut::Search),
            "Shift aside"
        );
        assert_eq!(
            Shortcut::of(
                &k,
                Modifiers::CONTROL | Modifiers::ALT,
                ShortcutKeys::Standard
            ),
            None
        );
        assert_eq!(
            Shortcut::of(&k, Modifiers::empty(), ShortcutKeys::Standard),
            None
        );
    }

    #[test]
    fn n_opens_registrar_and_other_keys_do_nothing() {
        let keys = ShortcutKeys::Standard;
        assert_eq!(
            Shortcut::of(&character("n"), Modifiers::empty(), keys),
            Some(Shortcut::Register)
        );
        assert_eq!(
            Shortcut::of(&character("N"), Modifiers::SHIFT, keys),
            Some(Shortcut::Register)
        );
        assert_eq!(
            Shortcut::of(&character("x"), Modifiers::empty(), keys),
            None
        );
        assert_eq!(
            Shortcut::of(
                &Key::Named(freya::prelude::NamedKey::Enter),
                Modifiers::empty(),
                keys
            ),
            None
        );
    }

    #[test]
    fn matching_ignores_case_and_accents() {
        assert!(matches("Alimentación", "alimentacion"));
        assert!(matches("Peso muerto rumano", "rumano peso"));
        assert!(!matches("Peso muerto rumano", "banca"));
        assert!(matches("Anything", "  "), "nothing typed matches all");
    }
}
