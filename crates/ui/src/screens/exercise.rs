//! Ficha de ejercicio (R4): the muscles it works on the body map, what it
//! needs, the user's history with it and variants for their equipment.

use freya::prelude::*;
use myos_app::Screen as Read;
use myos_app::training::ExerciseDetail;
use myos_core::exercise::ExerciseId;
use myos_core::muscle::MuscleRole;
use myos_uikit::{self as ui, IconName, MuscleMapState, RegionState};

use super::common::{self, failed, nav_bar, page, region};
use crate::context::{use_data, use_nav, use_revision, use_shell};
use crate::nav::Route;

/// One exercise.
#[derive(Clone, PartialEq)]
pub struct ExerciseScreen(pub ExerciseId);

fn muscles_of(detail: &ExerciseDetail, role: MuscleRole) -> Vec<myos_core::muscle::Muscle> {
    detail
        .definition
        .as_ref()
        .map(|definition| {
            definition
                .targets
                .iter()
                .filter(|target| target.role == role)
                .map(|target| target.muscle)
                .collect()
        })
        .unwrap_or_default()
}

fn hero(detail: &ExerciseDetail) -> Element {
    let palette = ui::use_theme().palette;
    let primary = muscles_of(detail, MuscleRole::Primary);
    let secondary = muscles_of(detail, MuscleRole::Secondary);
    let state: MuscleMapState = primary
        .iter()
        .map(|muscle| (region(*muscle), RegionState::Custom(palette.accent)))
        .chain(
            secondary
                .iter()
                .map(|muscle| (region(*muscle), RegionState::Load(1))),
        )
        .collect();
    let figure = |view: ui::BodyView| {
        ui::MuscleMap::new(view)
            .state(state)
            .width(Size::px(110.))
            .height(Size::px(210.))
    };
    ui::Card::new()
        .width(Size::fill())
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .main_align(Alignment::Center)
                .spacing(ui::Space::LG)
                .child(figure(ui::BodyView::Front))
                .child(figure(ui::BodyView::Back)),
        )
        .into_element()
}

fn muscles_tab(detail: &ExerciseDetail) -> Vec<Element> {
    let mut children = Vec::new();
    for (role, id) in [
        (MuscleRole::Primary, "exercise-primary"),
        (MuscleRole::Secondary, "exercise-secondary"),
    ] {
        let muscles = muscles_of(detail, role);
        if muscles.is_empty() {
            continue;
        }
        children.push(ui::SectionHeader::new(common::t(id)).into_element());
        children.push(
            rect()
                .horizontal()
                .spacing(ui::Space::SM)
                .children(muscles.into_iter().map(|muscle| {
                    ui::Chip::new(crate::format::muscle(muscle))
                        .kind(if role == MuscleRole::Primary {
                            ui::ChipKind::Status(ui::Status::InRange)
                        } else {
                            ui::ChipKind::Neutral
                        })
                        .into_element()
                }))
                .into_element(),
        );
    }
    if let Some(definition) = &detail.definition {
        let mut group = ui::ListGroup::new()
            .row(
                ui::ListRow::new(common::t("exercise-kind"))
                    .leading(ui::Leading::Icon(IconName::Dumbbell))
                    .value(crate::format::modality(definition.modality)),
            )
            .row(
                ui::ListRow::new(common::t("exercise-equipment"))
                    .leading(ui::Leading::Icon(IconName::Settings))
                    .value(crate::format::equipment_set(definition.equipment)),
            );
        if let Some(level) = definition.level {
            group = group.row(
                ui::ListRow::new(common::t("exercise-level"))
                    .leading(ui::Leading::Icon(IconName::Bolt))
                    .value(crate::format::level(level)),
            );
        }
        children.push(group.into_element());
    } else {
        children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("exercise-unknown"),
            )
            .into_element(),
        );
    }
    children
}

impl Component for ExerciseScreen {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        let start = shell.clone();
        let target = use_reactive(&self.0);
        let detail = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().exercise(*target.read())
        });
        let live = use_data(|core| core.training().live_session().ok().flatten());
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let mut tab = use_state(|| 0_usize);
        let id = self.0;
        let mut children = Vec::new();
        match &*detail.read() {
            Read::Ready(detail) => {
                children.push(
                    nav_bar(
                        detail
                            .exercise
                            .name
                            .clone()
                            .unwrap_or_else(|| common::t("exercise-unnamed")),
                    )
                    .into_element(),
                );
                children.push(hero(detail));
                children.push(
                    ui::SegmentedControl::new(
                        vec![
                            common::t("exercise-tab-muscles").into(),
                            common::t("exercise-tab-history").into(),
                        ],
                        tab(),
                    )
                    .on_select(move |index: usize| tab.set(index))
                    .into_element(),
                );
                if tab() == 0 {
                    children.extend(muscles_tab(detail));
                } else {
                    let trend = super::progress::strength_trend(detail, units());
                    if trend.is_empty() {
                        children.push(
                            ui::Card::new()
                                .child(
                                    ui::EmptyState::new(
                                        common::t("exercise-history-empty-title"),
                                        common::t("exercise-history-empty-body"),
                                    )
                                    .art(ui::EmptyArt::Icon(IconName::Progress)),
                                )
                                .into_element(),
                        );
                    } else {
                        children.extend(trend);
                    }
                }
                if !detail.substitutes.is_empty() {
                    children.push(
                        ui::SectionHeader::new(common::t("exercise-variants")).into_element(),
                    );
                    children.push(
                        rect()
                            .horizontal()
                            .spacing(ui::Space::SM)
                            .children(detail.substitutes.iter().map(|substitute| {
                                let other = substitute.id;
                                ui::Chip::new(
                                    substitute
                                        .name
                                        .clone()
                                        .unwrap_or_else(|| common::t("exercise-unnamed")),
                                )
                                .on_press(move || nav.write().push(Route::Exercise(other)))
                                .into_element()
                            }))
                            .into_element(),
                    );
                }
                let label = if live().is_some() {
                    common::t("exercise-add-to-session")
                } else {
                    common::t("exercise-start-with")
                };
                children.push(
                    ui::Button::primary(label)
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .icon(IconName::Plus)
                        .on_press(move || super::register::begin(&start, nav, &[id], None))
                        .into_element(),
                );
            }
            Read::Empty(_) => {
                children.push(nav_bar(common::t("exercise-unnamed")).into_element());
                children.push(
                    ui::EmptyState::new(
                        common::t("exercise-gone-title"),
                        common::t("exercise-gone-body"),
                    )
                    .into_element(),
                );
            }
            Read::Failed(error) => {
                children.push(nav_bar(common::t("exercise-unnamed")).into_element());
                children.push(failed(error, None));
            }
        }
        page(children)
    }
}
