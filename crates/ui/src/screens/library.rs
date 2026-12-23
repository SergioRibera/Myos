//! Biblioteca de ejercicios (R3) and its empty search (E6): search, filter
//! by muscle, equipment and kind; browse into an exercise or pick several
//! for the live session.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::training::{LibraryEntry, LibraryFilter};
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::muscle::Muscle;
use myos_uikit::{self as ui, IconName, MuscleMapState, RegionState};

use super::common::{self, failed, nav_bar, page, region};
use crate::context::{use_nav, use_revision, use_shell};
use crate::nav::{LibraryPurpose, Route};
use crate::platform::Haptic;

/// The library, opened for `LibraryPurpose`.
#[derive(Clone, PartialEq)]
pub struct Library(pub LibraryPurpose);

/// Rows drawn per page of results.
const SHOWN: usize = 60;

fn preview(entry: &LibraryEntry) -> Element {
    let palette = ui::use_theme().palette;
    let state: MuscleMapState = entry
        .primary
        .iter()
        .map(|muscle| (region(*muscle), RegionState::Custom(palette.accent)))
        .chain(
            entry
                .secondary
                .iter()
                .map(|muscle| (region(*muscle), RegionState::Load(1))),
        )
        .collect();
    let back = entry
        .primary
        .first()
        .is_some_and(|muscle| super::muscle::best_view(*muscle) == ui::BodyView::Back);
    // Smaller with the compact panel density.
    let density = ui::use_row_density();
    rect()
        .width(Size::px(density.pick(56., 44.)))
        .height(Size::px(density.pick(56., 44.)))
        .corner_radius(12.)
        .background(palette.ground)
        .center()
        .child(
            ui::MuscleMap::new(if back {
                ui::BodyView::Back
            } else {
                ui::BodyView::Front
            })
            .state(state)
            .width(Size::px(density.pick(26., 21.)))
            .height(Size::px(density.pick(50., 40.))),
        )
        .into_element()
}

pub(crate) fn subtitle(entry: &LibraryEntry) -> String {
    let muscles: Vec<String> = entry
        .primary
        .iter()
        .chain(entry.secondary.iter())
        .take(3)
        .map(|muscle| crate::format::muscle(*muscle))
        .collect();
    format!(
        "{} \u{00b7} {}",
        muscles.join(", "),
        crate::format::equipment_set(entry.equipment)
    )
}

impl Component for Library {
    fn render(&self) -> impl IntoElement {
        let purpose = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        // Matching an imported name starts from the name itself.
        let start_query = if purpose == LibraryPurpose::MatchImport {
            nav.peek()
                .import()
                .and_then(|draft| draft.picking.as_deref().map(myos_store::import_search_name))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let query = use_state(move || start_query);
        let initial_muscle = filter_muscle(purpose);
        let initial_modality = match purpose {
            LibraryPurpose::AddToSession(modality) => modality,
            LibraryPurpose::Calibrate => Some(Modality::Strength),
            LibraryPurpose::Browse
            | LibraryPurpose::ForMuscle(_)
            | LibraryPurpose::PickForRoutine
            | LibraryPurpose::MatchImport => None,
        };
        let mut muscle = use_state(move || initial_muscle);
        let mut modality = use_state(move || initial_modality);
        let mut mine = use_state(|| {
            !matches!(
                purpose,
                LibraryPurpose::Browse | LibraryPurpose::MatchImport
            )
        });
        let mut picked = use_state(Vec::<ExerciseId>::new);
        let list_shell = shell.clone();
        let entries = use_memo(move || {
            let _seen = *revision.read();
            list_shell.core().training().library(&LibraryFilter {
                query: query.read().clone(),
                muscle: *muscle.read(),
                my_equipment: *mine.read(),
                modality: *modality.read(),
            })
        });
        let picking = matches!(
            purpose,
            LibraryPurpose::AddToSession(_) | LibraryPurpose::PickForRoutine
        );
        let calibrating = purpose == LibraryPurpose::Calibrate;
        let matching = purpose == LibraryPurpose::MatchImport;
        let title = if matching {
            common::t("library-match-title")
        } else if calibrating {
            common::t("library-calibrate-title")
        } else if picking {
            common::t("library-add-title")
        } else {
            common::t("library-title")
        };
        let mut chips: Vec<Element> = Vec::new();
        if let Some(current) = muscle() {
            chips.push(
                ui::Chip::new(crate::format::muscle(current))
                    .kind(ui::ChipKind::Status(ui::Status::Deficit))
                    .icon(IconName::Close)
                    .on_press(move || muscle.set(None))
                    .into_element(),
            );
        }
        chips.push(
            ui::Chip::new(common::t("library-my-equipment"))
                .kind(if mine() {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || mine.toggle())
                .into_element(),
        );
        for kind in [
            Modality::Strength,
            Modality::Calisthenics,
            Modality::Cardio,
            Modality::Swimming,
        ] {
            let on = modality() == Some(kind);
            chips.push(
                ui::Chip::new(crate::format::modality(kind))
                    .kind(if on {
                        ui::ChipKind::Selected
                    } else {
                        ui::ChipKind::Neutral
                    })
                    .on_press(move || modality.set(if on { None } else { Some(kind) }))
                    .into_element(),
            );
        }
        let mut children = vec![
            nav_bar(title).into_element(),
            ui::SearchField::new(query, common::t("library-search")).into_element(),
            ScrollView::new()
                .direction(Direction::Horizontal)
                .width(Size::fill())
                .height(Size::auto())
                .child(rect().horizontal().spacing(ui::Space::SM).children(chips))
                .into_element(),
        ];
        match &*entries.read() {
            Read::Ready(entries) => {
                let heading = match muscle() {
                    Some(current) => t!(
                        "library-for-muscle",
                        muscle = crate::format::muscle(current)
                    ),
                    None => t!("library-count", count = entries.len() as i64),
                };
                children.push(ui::SectionHeader::new(heading).into_element());
                for entry in entries.iter().take(SHOWN) {
                    let id = entry.exercise.id;
                    let chosen = picked.read().contains(&id);
                    let row = ui::ListRow::new(
                        entry
                            .exercise
                            .name
                            .clone()
                            .unwrap_or_else(|| common::t("exercise-unnamed")),
                    )
                    .subtitle(subtitle(entry))
                    .leading(ui::Leading::Element(preview(entry)))
                    .selected(chosen);
                    let row = if matching {
                        let name = entry.exercise.name.clone();
                        row.trailing(ui::Trailing::Chevron).on_press(move || {
                            let mut nav = nav.write();
                            if let Some(draft) = nav.import_mut()
                                && let Some(picking) = draft.picking.take()
                            {
                                draft.matches.insert(
                                    picking,
                                    crate::nav::NamedChoice {
                                        id,
                                        name: name.clone(),
                                    },
                                );
                            }
                            nav.back();
                        })
                    } else if calibrating {
                        row.trailing(ui::Trailing::Chevron).on_press(move || {
                            nav.write().replace(Route::Calibration(id));
                        })
                    } else if picking {
                        row.trailing(ui::Trailing::Check(chosen)).on_press(move || {
                            let mut list = picked.write();
                            if let Some(at) = list.iter().position(|item| *item == id) {
                                list.remove(at);
                            } else {
                                list.push(id);
                            }
                        })
                    } else {
                        row.trailing(ui::Trailing::Chevron)
                            .on_press(move || nav.write().push(Route::Exercise(id)))
                    };
                    // Keyed: a filtered list keeps no row's handler for
                    // another exercise.
                    children.push(
                        rect()
                            .width(Size::fill())
                            .key(id.uuid().to_string())
                            .child(row)
                            .into_element(),
                    );
                }
                if entries.len() > SHOWN {
                    children.push(
                        ui::Text::new(t!("library-more", count = (entries.len() - SHOWN) as i64))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Subtle)
                            .into_element(),
                    );
                }
            }
            Read::Empty(myos_app::Empty::NoCatalog) => children.push(
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("empty-no-catalog"),
                            common::t("library-no-catalog-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Download)),
                    )
                    .into_element(),
            ),
            Read::Empty(_) => {
                // E6: nothing matches.
                let mut clear = query;
                children.push(
                    ui::Card::new()
                        .child(
                            ui::EmptyState::new(
                                common::t("library-none-title"),
                                common::t("library-none-body"),
                            )
                            .art(ui::EmptyArt::Icon(IconName::Search))
                            .secondary(
                                common::t("library-clear"),
                                move || {
                                    clear.set(String::new());
                                    muscle.set(None);
                                    modality.set(None);
                                    mine.set(false);
                                },
                            ),
                        )
                        .into_element(),
                );
            }
            Read::Failed(error) => children.push(failed(error, None)),
        }
        let count = picked.read().len();
        let footer = (picking && count > 0).then(|| {
            let add_shell = shell.clone();
            let class = ui::use_width_class();
            // As wide as the page's column above it.
            let max = if class == ui::WidthClass::Compact {
                f32::MAX
            } else {
                super::common::PAGE_WIDTH
            };
            rect()
                .width(Size::fill())
                .cross_align(Alignment::Center)
                .child(
                    rect()
                        .width(Size::fill())
                        .max_width(Size::px(max))
                        .padding((ui::Space::MD, class.gutter()))
                        .child(
                            ui::Button::primary(t!("library-add", count = count as i64))
                                .size(ui::ButtonSize::Large)
                                .expanded()
                                .on_press(move || {
                                    let chosen = picked.read().clone();
                                    let mut nav = nav.write();
                                    if purpose == LibraryPurpose::PickForRoutine {
                                        if let Some(day) = nav
                                            .editor_mut()
                                            .and_then(crate::nav::EditorDraft::day_mut)
                                        {
                                            day.push(
                                                chosen.into_iter().map(super::routines::new_item),
                                            );
                                        }
                                    } else {
                                        for exercise in chosen {
                                            nav.plan(exercise);
                                        }
                                    }
                                    nav.back();
                                    add_shell.haptic(Haptic::Success);
                                }),
                        ),
                )
                .into_element()
        });
        rect()
            .expanded()
            .content(Content::flex())
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(page(children)),
            )
            .maybe_child(footer)
            .into_element()
    }
}

/// The muscle a library opened for `purpose` starts filtered by.
#[must_use]
pub const fn filter_muscle(purpose: LibraryPurpose) -> Option<Muscle> {
    match purpose {
        LibraryPurpose::ForMuscle(muscle) => Some(muscle),
        LibraryPurpose::Browse
        | LibraryPurpose::AddToSession(_)
        | LibraryPurpose::PickForRoutine
        | LibraryPurpose::Calibrate
        | LibraryPurpose::MatchImport => None,
    }
}
