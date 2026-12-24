//! Ficha de ejercicio (R4, DB3).
//!
//! How it is done step by step, the muscles it works on the body map, what
//! it needs, the user's history with it and variants for their equipment.
//! Phones and tablets show them as tabs; the desktop (DB3) as one grid.

use freya::prelude::*;
use myos_app::Screen as Read;
use myos_app::training::ExerciseDetail;
use myos_core::exercise::ExerciseId;
use myos_core::muscle::MuscleRole;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use super::movement;
use super::technique::{self, Layout};
use crate::context::{use_data, use_nav, use_revision, use_shell};
use crate::nav::{Route, Sheet};

/// One exercise.
#[derive(Clone, PartialEq)]
pub struct ExerciseScreen(pub ExerciseId);

fn hero(detail: &ExerciseDetail, covered: bool) -> Element {
    ui::Card::new()
        .width(Size::fill())
        .child(movement::figure(detail, 280., covered, || {
            technique::figures(detail, 110., 210.)
        }))
        .into_element()
}

fn muscles_tab(detail: &ExerciseDetail) -> Vec<Element> {
    let mut children = Vec::new();
    for (role, id) in [
        (MuscleRole::Primary, "exercise-primary"),
        (MuscleRole::Secondary, "exercise-secondary"),
    ] {
        let muscles = technique::muscles_of(detail, role);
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

/// What a muscle does in the exercise and the share of a set it gets
/// ("principal · 100 %").
fn role_text(target: myos_core::muscle::MuscleTarget) -> String {
    let share = target
        .weight
        .unwrap_or_else(|| target.role.default_weight());
    istmo_i18n::t!(
        "exercise-role-share",
        role = common::t(match target.role {
            MuscleRole::Primary => "exercise-role-primary",
            MuscleRole::Secondary => "exercise-role-secondary",
            MuscleRole::Stabilizer => "exercise-role-stabilizer",
        }),
        share = crate::format::percent(f64::from(share.basis_points()) / 10_000.0)
    )
}

/// DB3's muscles card: each muscle with its role and share of a set.
fn muscles_card(detail: &ExerciseDetail) -> Element {
    let palette = ui::use_theme().palette;
    let Some(definition) = &detail.definition else {
        return ui::Card::new()
            .width(Size::fill())
            .child(ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("exercise-unknown"),
            ))
            .into_element();
    };
    let mut targets: Vec<_> = definition.targets.iter().collect();
    targets.sort_by_key(|target| match target.role {
        MuscleRole::Primary => 0,
        MuscleRole::Secondary => 1,
        MuscleRole::Stabilizer => 2,
    });
    let rows = targets.into_iter().map(|target| {
        let dot = match target.role {
            MuscleRole::Primary => palette.accent,
            MuscleRole::Secondary => palette.accent.with_a(150),
            MuscleRole::Stabilizer => palette.ink_subtle,
        };
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .padding((ui::Space::SM, 0.))
            .child(
                rect()
                    .width(Size::px(10.))
                    .height(Size::px(10.))
                    .corner_radius(5.)
                    .background(dot),
            )
            .child(rect().width(Size::flex(1.)).child(
                ui::Text::new(crate::format::muscle(target.muscle)).role(ui::TextRole::BodyStrong),
            ))
            .child(
                ui::Text::new(role_text(*target))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
            .into_element()
    });
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("exercise-tab-muscles")).role(ui::TextRole::CardTitle))
        .children(rows)
        .child(
            ui::Text::new(istmo_i18n::t!(
                "exercise-needs",
                equipment = crate::format::equipment_set(definition.equipment),
                kind = crate::format::modality(definition.modality)
            ))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// DB3's subtitle: the main muscles, the equipment and the level.
fn subtitle(detail: &ExerciseDetail) -> Option<String> {
    let definition = detail.definition.as_ref()?;
    let mut parts: Vec<String> = technique::muscles_of(detail, MuscleRole::Primary)
        .into_iter()
        .chain(technique::muscles_of(detail, MuscleRole::Secondary))
        .map(crate::format::muscle)
        .collect();
    parts.push(crate::format::equipment_set(definition.equipment));
    if let Some(level) = definition.level {
        parts.push(crate::format::level(level));
    }
    Some(parts.join(" \u{00b7} "))
}

/// DB3: title, what it works and the main action on top; the body map
/// and the steps on the left, the muscles and the history on the right.
fn desktop(
    detail: &ExerciseDetail,
    units: myos_app::quantity::Units,
    action: Element,
    covered: bool,
) -> (Element, Vec<Element>) {
    let mut nav = use_nav();
    let trend = super::progress::strength_trend(detail, units);
    let history = if trend.is_empty() {
        vec![
            ui::EmptyState::new(
                common::t("exercise-history-empty-title"),
                common::t("exercise-history-empty-body"),
            )
            .art(ui::EmptyArt::Icon(IconName::Progress))
            .into_element(),
        ]
    } else {
        trend
    };
    let variants = (!detail.substitutes.is_empty()).then(|| {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(ui::SectionHeader::new(common::t("exercise-variants")))
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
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
                    })),
            )
    });
    let title = detail
        .exercise
        .name
        .clone()
        .unwrap_or_else(|| common::t("exercise-unnamed"));
    let header = rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::Center)
        .spacing(ui::Space::LG)
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(ui::Space::XS)
                .child(nav_bar(title))
                .maybe_child(subtitle(detail).map(|text| {
                    rect().padding((0., 0., 0., 56.)).child(
                        ui::Text::new(text)
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                    )
                })),
        )
        .child(action)
        .into_element();
    let body =
        vec![
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(
                    rect()
                        .width(Size::flex(1.6))
                        .spacing(ui::Space::LG)
                        .child(ui::Card::new().width(Size::fill()).center().child(
                            movement::figure(detail, 380., covered, || {
                                technique::figures(detail, 150., 290.)
                            }),
                        ))
                        .child(
                            ui::Card::new()
                                .width(Size::fill())
                                .child(
                                    ui::Text::new(common::t("exercise-tab-how"))
                                        .role(ui::TextRole::CardTitle),
                                )
                                .children(technique::steps(
                                    &detail.technique,
                                    detail.definition.is_some(),
                                    Layout::Numbered,
                                )),
                        ),
                )
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(ui::Space::LG)
                        .child(muscles_card(detail))
                        .child(
                            ui::Card::new()
                                .width(Size::fill())
                                .child(
                                    ui::Text::new(common::t("exercise-tab-history"))
                                        .role(ui::TextRole::CardTitle),
                                )
                                .children(history)
                                .maybe_child(variants),
                        ),
                )
                .into_element(),
        ];
    (header, body)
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
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let id = self.0;
        let covered = nav.read().sheet().is_some();
        let mut top = Vec::new();
        let mut children = Vec::new();
        let mut begin = None;
        match &*detail.read() {
            Read::Ready(detail) if wide => {
                let label = if live().is_some() {
                    common::t("exercise-add-to-session")
                } else {
                    common::t("exercise-start-with")
                };
                let action = rect()
                    .horizontal()
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Button::secondary(label)
                            .size(ui::ButtonSize::Medium)
                            .on_press(move || super::register::begin(&start, nav, &[id], None)),
                    )
                    .child(
                        ui::Button::primary(common::t("exercise-add-to-routine"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Plus)
                            .on_press(move || nav.write().open(Sheet::AddToRoutine(id))),
                    )
                    .into_element();
                let (header, body) = desktop(detail, units(), action, covered);
                return page_with(common::GRID_WIDTH, vec![header], body).into_element();
            }
            Read::Ready(detail) => {
                top.push(
                    nav_bar(
                        detail
                            .exercise
                            .name
                            .clone()
                            .unwrap_or_else(|| common::t("exercise-unnamed")),
                    )
                    .into_element(),
                );
                children.push(hero(detail, covered));
                top.push(
                    ui::SegmentedControl::new(
                        vec![
                            common::t("exercise-tab-how").into(),
                            common::t("exercise-tab-muscles").into(),
                            common::t("exercise-tab-history").into(),
                        ],
                        tab(),
                    )
                    .on_select(move |index: usize| tab.set(index))
                    .into_element(),
                );
                if tab() == 0 {
                    children.extend(technique::steps(
                        &detail.technique,
                        detail.definition.is_some(),
                        Layout::Numbered,
                    ));
                } else if tab() == 1 {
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
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::wrap_spacing(ui::Space::SM))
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
                begin = Some(
                    ui::Button::primary(label)
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .icon(IconName::Plus)
                        .on_press(move || super::register::begin(&start, nav, &[id], None)),
                );
            }
            Read::Empty(_) => {
                top.push(nav_bar(common::t("exercise-unnamed")).into_element());
                children.push(
                    ui::EmptyState::new(
                        common::t("exercise-gone-title"),
                        common::t("exercise-gone-body"),
                    )
                    .into_element(),
                );
            }
            Read::Failed(error) => {
                top.push(nav_bar(common::t("exercise-unnamed")).into_element());
                children.push(failed(error, None));
            }
        }
        page_with(common::PAGE_WIDTH, top, children)
            .maybe_bottom(begin)
            .into_element()
    }
}

/// DB3's "Agregar a rutina": the days of the user's own routines (and
/// copies saved from links); a day adds the exercise at its end with the
/// usual targets, as the routine's next version.
#[derive(Clone, PartialEq)]
pub struct AddToRoutineSheet(pub ExerciseId);

impl Component for AddToRoutineSheet {
    fn render(&self) -> impl IntoElement {
        use myos_app::training::RoutineOrigin;
        let shell = use_shell();
        let mut nav = use_nav();
        let exercise = self.0;
        let list = use_data(|core| core.training().routine_list());
        let name = use_data(move |core| match core.training().exercise(exercise) {
            Read::Ready(detail) => detail.exercise.name,
            Read::Empty(_) | Read::Failed(_) => None,
        });
        let mut body: Vec<Element> = Vec::new();
        let editable: Vec<myos_app::training::RoutineCard> = match &*list.read() {
            Read::Ready(view) => view
                .cards
                .iter()
                .filter(|card| {
                    matches!(
                        card.origin,
                        RoutineOrigin::Own | RoutineOrigin::Saved { follows: false }
                    )
                })
                .cloned()
                .collect(),
            Read::Empty(_) => Vec::new(),
            Read::Failed(error) => {
                body.push(failed(error, None));
                Vec::new()
            }
        };
        if editable.is_empty() && body.is_empty() {
            let create = shell.clone();
            body.push(
                ui::EmptyState::new(
                    common::t("exercise-add-to-routine-none-title"),
                    common::t("exercise-add-to-routine-none-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Dumbbell))
                .into_element(),
            );
            body.push(
                ui::Button::primary(common::t("exercise-add-to-routine-new"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .on_press(move || {
                        if let Some(mut draft) = super::routines::draft_for(&create, None) {
                            if let Some(day) = draft.content.days.first_mut() {
                                day.blocks.push(myos_core::routine::RoutineBlock {
                                    items: vec![super::routines::new_item(exercise)],
                                    ..myos_core::routine::RoutineBlock::default()
                                });
                            }
                            let mut nav = nav.write();
                            nav.close();
                            nav.edit(draft);
                        }
                    })
                    .into_element(),
            );
        }
        for card in editable {
            let mut group = ui::ListGroup::new();
            for (index, day) in card.days.iter().enumerate() {
                let shell = shell.clone();
                let routine = card.id;
                let routine_name = card.name.clone();
                let chip = super::routines::day_chip(index, &day.name);
                let added = chip.clone();
                group = group.row(
                    ui::ListRow::new(chip)
                        .trailing(ui::Trailing::Element(
                            ui::Icon::new(IconName::Plus).size(20.).into_element(),
                        ))
                        .on_press(move || {
                            let item = super::routines::new_item(exercise);
                            match shell.core().training().add_to_routine(routine, index, item) {
                                Ok(_) => {
                                    shell.haptic(crate::platform::Haptic::Success);
                                    common::done(istmo_i18n::t!(
                                        "exercise-added-to-routine",
                                        day = added.clone(),
                                        routine = routine_name.clone()
                                    ));
                                    nav.write().close();
                                }
                                Err(err) => {
                                    log::warn!("the exercise was not added: {err}");
                                    shell.haptic(crate::platform::Haptic::Warning);
                                    common::toast(crate::messages::error_text(&err.user_error()));
                                }
                            }
                        }),
                );
            }
            body.push(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(ui::SectionHeader::new(card.name.to_uppercase()))
                    .child(group)
                    .into_element(),
            );
        }
        let mut sheet = ui::Sheet::new()
            .title(common::t("exercise-add-to-routine"))
            .on_dismiss(move || nav.write().close());
        if let Some(name) = name.read().clone() {
            sheet = sheet.subtitle(istmo_i18n::t!(
                "exercise-add-to-routine-subtitle",
                name = name
            ));
        }
        sheet.children(body).into_element()
    }
}
