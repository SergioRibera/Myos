//! The search over screens, exercises and routines (`⌘K` / `Ctrl+K`), and
//! DB7's list of keyboard shortcuts.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::training::LibraryFilter;
use myos_core::exercise::ExerciseId;
use myos_core::muscle::Muscle;
use myos_core::routine::RoutineId;
use myos_uikit::{self as ui, IconName, ShortcutKeys};

use super::common;
use crate::context::{Shell, use_nav, use_revision, use_shell};
use crate::nav::{Nav, Route, Section, Sheet};
use crate::shortcuts::{Place, matches};

/// Results shown per kind.
const SHOWN: usize = 5;

/// One result of the search.
#[derive(Debug, Clone, PartialEq)]
enum Hit {
    /// A destination of the sidebar.
    Place(Place),
    /// A part of the settings.
    Section(Section),
    /// An exercise of the library.
    Exercise {
        id: ExerciseId,
        name: String,
        detail: String,
        muscles: Vec<Muscle>,
    },
    /// One of the user's routines.
    Routine {
        id: RoutineId,
        name: String,
        detail: String,
        muscles: Vec<Muscle>,
    },
}

/// The results of `query`, by kind: screens (destinations, then settings
/// sections), exercises, routines. With nothing typed, the destinations.
fn search(shell: &Shell, query: &str) -> (Vec<Hit>, Vec<Hit>, Vec<Hit>) {
    let query = query.trim();
    if query.is_empty() {
        return (
            Place::ALL.into_iter().map(Hit::Place).collect(),
            Vec::new(),
            Vec::new(),
        );
    }
    let screens = Place::ALL
        .into_iter()
        .filter(|place| matches(&common::t(place.label_id()), query))
        .map(Hit::Place)
        .chain(
            Section::ALL
                .into_iter()
                .filter(|section| matches(&super::settings::title(*section), query))
                .map(Hit::Section),
        )
        .take(SHOWN)
        .collect();
    let exercises = match shell.core().training().library(&LibraryFilter {
        query: query.to_owned(),
        ..LibraryFilter::default()
    }) {
        Read::Ready(entries) => entries
            .iter()
            .take(SHOWN)
            .map(|entry| Hit::Exercise {
                id: entry.exercise.id,
                name: entry
                    .exercise
                    .name
                    .clone()
                    .unwrap_or_else(|| common::t("exercise-unnamed")),
                detail: super::library::subtitle(entry),
                muscles: entry.primary.clone(),
            })
            .collect(),
        Read::Empty(_) | Read::Failed(_) => Vec::new(),
    };
    let routines = match shell.core().training().routine_list() {
        Read::Ready(view) => view
            .cards
            .iter()
            .filter(|card| matches(&card.name, query))
            .take(SHOWN)
            .map(|card| Hit::Routine {
                id: card.id,
                name: card.name.clone(),
                detail: super::routines::card_subtitle(card),
                muscles: card.muscles.clone(),
            })
            .collect(),
        Read::Empty(_) | Read::Failed(_) => Vec::new(),
    };
    (screens, exercises, routines)
}

/// Go where `hit` is, closing the search.
fn open(shell: &Shell, mut nav: State<Nav>, hit: &Hit, wide: bool) {
    nav.write().close();
    match hit {
        Hit::Place(place) => place.open(&mut nav.write()),
        Hit::Section(section) => nav.write().open_settings(Some(*section)),
        Hit::Exercise { id, .. } => nav.write().push(Route::Exercise(*id)),
        Hit::Routine { id, .. } => {
            nav.write().open_routines();
            if wide {
                // DB2: the routine beside the list, as choosing its row.
                super::routine_editor::select(shell, nav, Some(*id));
            } else {
                nav.write().open(Sheet::RoutineActions(*id));
            }
        }
    }
}

/// How the number key of a destination is written ("3").
fn place_key(place: Place) -> String {
    place.number().to_string()
}

/// The search sheet: a field that takes the focus, results by kind, the
/// arrow keys to move and Enter to open.
#[derive(Clone, PartialEq)]
pub struct SearchSheet;

impl Component for SearchSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        let query = use_state(String::new);
        let mut selected = use_state(|| 0_usize);
        let wide = ui::use_width_class() != ui::WidthClass::Compact;
        let keys = ui::use_environment().shortcut_keys;
        let results = {
            let shell = shell.clone();
            use_memo(move || {
                let _seen = *revision.read();
                search(&shell, &query.read())
            })
        };
        use_side_effect(move || {
            let _typed = query.read();
            selected.set(0);
        });
        let (screens, exercises, routines) = results.read().clone();
        let all: Vec<Hit> = screens
            .iter()
            .chain(&exercises)
            .chain(&routines)
            .cloned()
            .collect();
        let count = all.len();
        let chosen = (*selected.read()).min(count.saturating_sub(1));
        let submit = {
            let shell = shell.clone();
            move |_: String| {
                let at = *selected.peek();
                if let Some(hit) = all.get(at.min(all.len().saturating_sub(1))) {
                    open(&shell, nav, hit, wide);
                }
            }
        };
        let mut index = 0_usize;
        let mut group = |header: &str, hits: &[Hit]| -> Option<Element> {
            if hits.is_empty() {
                return None;
            }
            let mut list = ui::ListGroup::new();
            for hit in hits {
                let at = index;
                index += 1;
                let shell = shell.clone();
                let target = hit.clone();
                let row = match hit {
                    Hit::Place(place) => ui::ListRow::new(common::t(place.label_id()))
                        .leading(ui::Leading::Icon(place.icon()))
                        .trailing(ui::Trailing::Element(
                            ui::KeyCap::new(place_key(*place)).into_element(),
                        )),
                    Hit::Section(section) => ui::ListRow::new(super::settings::title(*section))
                        .subtitle(common::t("settings-title"))
                        .leading(ui::Leading::Icon(IconName::Settings)),
                    Hit::Exercise {
                        name,
                        detail,
                        muscles,
                        ..
                    }
                    | Hit::Routine {
                        name,
                        detail,
                        muscles,
                        ..
                    } => ui::ListRow::new(name.clone())
                        .subtitle(detail.clone())
                        .leading(ui::Leading::Element(super::routines::thumbnail(muscles))),
                };
                list = list.row(
                    row.selected(at == chosen)
                        .on_press(move || open(&shell, nav, &target, wide)),
                );
            }
            Some(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(ui::SectionHeader::new(common::t(header)))
                    .child(list)
                    .into_element(),
            )
        };
        let mut body: Vec<Element> = [
            group("search-screens", &screens),
            group("search-exercises", &exercises),
            group("search-routines", &routines),
        ]
        .into_iter()
        .flatten()
        .collect();
        if body.is_empty() {
            body.push(
                ui::EmptyState::new(
                    common::t("search-none-title"),
                    common::t("search-none-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Search))
                .into_element(),
            );
        }
        let hint = t!(
            "search-hint",
            arrows = common::t("shortcuts-key-arrows"),
            enter = common::t("shortcuts-key-enter"),
            escape = common::t("shortcuts-key-escape")
        );
        ui::Sheet::new()
            .title(common::t("search-title"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .on_global_key_down(move |event: Event<KeyboardEventData>| {
                        let step = match event.key {
                            Key::Named(NamedKey::ArrowDown) => 1_isize,
                            Key::Named(NamedKey::ArrowUp) => -1,
                            _ => return,
                        };
                        if count == 0 {
                            return;
                        }
                        let now = (*selected.peek()).min(count - 1);
                        let next = now.saturating_add_signed(step).min(count - 1);
                        selected.set(next);
                    })
                    .child(
                        ui::SearchField::new(query, common::t("search-placeholder"))
                            .auto_focus()
                            .shortcut(keys.command_label("K"))
                            .on_submit(submit),
                    )
                    .children(body)
                    .child(
                        ui::Text::new(hint)
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Subtle),
                    ),
            )
            .into_element()
    }
}

/// One shortcut of the list: its keys and what they do.
fn shortcut_row(keys: String, what: String) -> ui::ListRow {
    ui::ListRow::new(what).trailing(ui::Trailing::Element(ui::KeyCap::new(keys).into_element()))
}

/// The shortcuts of the app, in the keyboard's conventions.
fn app_shortcuts(keys: ShortcutKeys) -> Vec<ui::ListRow> {
    vec![
        shortcut_row(places_keys(), common::t("shortcuts-places")),
        shortcut_row("N".to_owned(), common::t("shortcuts-register")),
        shortcut_row(keys.command_label("K"), common::t("shortcuts-search")),
        shortcut_row(keys.command_label(","), common::t("shortcuts-settings")),
        shortcut_row(
            common::t("shortcuts-key-escape"),
            common::t("shortcuts-back"),
        ),
    ]
}

/// "1 – 9": the number keys of the destinations.
fn places_keys() -> String {
    t!("shortcuts-places-keys", last = Place::ALL.len() as i64)
}

/// DB7's one-line summary under the details: "Atajos: 1 – 9 secciones · N
/// registrar · ⌘K buscar · ⌘, ajustes".
#[must_use]
pub fn summary(keys: ShortcutKeys) -> String {
    t!(
        "shortcuts-summary",
        places = places_keys(),
        search = keys.command_label("K"),
        settings = keys.command_label(",")
    )
}

/// DB7's "Atajos de teclado · Ver lista": every shortcut with its keys.
#[derive(Clone, PartialEq)]
pub struct ShortcutsSheet;

impl Component for ShortcutsSheet {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let keys = ui::use_environment().shortcut_keys;
        let mut app = ui::ListGroup::new();
        for row in app_shortcuts(keys) {
            app = app.row(row);
        }
        let in_search = ui::ListGroup::new()
            .row(shortcut_row(
                common::t("shortcuts-key-arrows"),
                common::t("shortcuts-search-move"),
            ))
            .row(shortcut_row(
                common::t("shortcuts-key-enter"),
                common::t("shortcuts-search-open"),
            ));
        ui::Sheet::new()
            .title(common::t("shortcuts-title"))
            .subtitle(common::t("shortcuts-sheet-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(ui::SectionHeader::new(common::t("shortcuts-group-app")))
                    .child(app)
                    .child(ui::SectionHeader::new(common::t("shortcuts-group-search")))
                    .child(in_search),
            )
            .into_element()
    }
}
