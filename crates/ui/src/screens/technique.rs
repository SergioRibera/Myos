//! How an exercise is done: the steps of the "Cómo se hace" tab (R4) and
//! the technique sheet opened from the live session (R7).

use freya::prelude::*;
use myos_app::Screen as Read;
use myos_app::quantity::Units;
use myos_app::training::{ExerciseDetail, Technique};
use myos_core::exercise::ExerciseId;
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::session::SetRecord;
use myos_store::catalog::StepOrigin;
use myos_uikit::{self as ui, IconName, MuscleMapState, RegionState};

use super::common::{self, region};
use super::movement;
use crate::context::{use_data, use_nav};
use crate::nav::{Nav, Route, Sheet};

/// How the steps are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Numbered badges and running text (R4).
    Numbered,
    /// Accent dots and shorter lines (R7).
    Dotted,
}

/// Muscles `detail` works in `role`.
#[must_use]
pub fn muscles_of(detail: &ExerciseDetail, role: MuscleRole) -> Vec<Muscle> {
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

/// Front and back figures with the main muscles in the accent and the
/// secondary ones in the first load level.
#[must_use]
pub fn figures(detail: &ExerciseDetail, width: f32, height: f32) -> Element {
    let palette = ui::use_theme().palette;
    let state: MuscleMapState = muscles_of(detail, MuscleRole::Primary)
        .into_iter()
        .map(|muscle| (region(muscle), RegionState::Custom(palette.accent)))
        .chain(
            muscles_of(detail, MuscleRole::Secondary)
                .into_iter()
                .map(|muscle| (region(muscle), RegionState::Load(1))),
        )
        .collect();
    let figure = |view: ui::BodyView| {
        ui::MuscleMap::new(view)
            .state(state)
            .width(Size::px(width))
            .height(Size::px(height))
    };
    rect()
        .width(Size::fill())
        .horizontal()
        .main_align(Alignment::Center)
        .spacing(ui::Space::LG)
        .child(figure(ui::BodyView::Front))
        .child(figure(ui::BodyView::Back))
        .into_element()
}

fn number(position: usize) -> Element {
    let palette = ui::use_theme().palette;
    // Grows with the text so a larger number still fits the circle.
    let side = 28. * ui::use_environment().clamped_text_scale().max(1.);
    rect()
        .width(Size::px(side))
        .height(Size::px(side))
        .corner_radius(side / 2.)
        .background(palette.surface_raised)
        .main_align(Alignment::Center)
        .cross_align(Alignment::Center)
        .child(
            ui::Text::new(position.to_string())
                .role(ui::TextRole::Tag)
                .width(Size::fill())
                .align(TextAlign::Center),
        )
        .into_element()
}

fn dot() -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .padding((7., 0., 0., 0.))
        .child(
            rect()
                .width(Size::px(8.))
                .height(Size::px(8.))
                .corner_radius(4.)
                .background(palette.accent),
        )
        .into_element()
}

fn step_row(marker: Element, text: &str, role: ui::TextRole) -> Element {
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .spacing(ui::Space::MD)
        .child(marker)
        .child(
            rect().width(Size::flex(1.)).child(
                ui::Text::new(text.to_owned())
                    .role(role)
                    .tone(ui::Tone::Muted),
            ),
        )
        .into_element()
}

/// The steps of `technique`, or the state that says why there are none.
/// `known` is whether this device knows the exercise at all.
#[must_use]
pub fn steps(technique: &Technique, known: bool, layout: Layout) -> Vec<Element> {
    if !known {
        return vec![
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("exercise-unknown"),
            )
            .into_element(),
        ];
    }
    let empty = |title: &str, body: &str, icon: IconName| {
        let state =
            ui::EmptyState::new(common::t(title), common::t(body)).art(ui::EmptyArt::Icon(icon));
        match layout {
            Layout::Numbered => ui::Card::new().child(state).into_element(),
            Layout::Dotted => state.into_element(),
        }
    };
    match technique {
        Technique::CatalogWithoutSteps => vec![empty(
            "technique-update-title",
            "technique-update-body",
            IconName::Info,
        )],
        Technique::NoSteps => vec![empty(
            "technique-none-title",
            "technique-none-body",
            IconName::Dumbbell,
        )],
        Technique::Steps { steps, in_english } => {
            let mut children = Vec::new();
            if *in_english {
                children.push(
                    ui::Banner::new(
                        ui::Signal::Neutral,
                        IconName::Info,
                        common::t("technique-in-english"),
                    )
                    .into_element(),
                );
            }
            let rows = steps.iter().enumerate().map(|(index, step)| match layout {
                Layout::Numbered => step_row(number(index + 1), &step.text, ui::TextRole::Detail),
                Layout::Dotted => step_row(dot(), &step.text, ui::TextRole::Detail),
            });
            children.push(
                rect()
                    .width(Size::fill())
                    .spacing(match layout {
                        Layout::Numbered => ui::Space::LG,
                        Layout::Dotted => ui::Space::MD,
                    })
                    .children(rows)
                    .into_element(),
            );
            let translated = steps.iter().any(|step| step.origin != StepOrigin::Source);
            children.push(
                ui::Text::new(common::t(if translated {
                    "technique-source-translated"
                } else {
                    "technique-source"
                }))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Subtle)
                .into_element(),
            );
            children
        }
    }
}

/// "22 kg × 10, 10, 9": the sets of the last session, the load once when
/// every set shares it.
#[must_use]
pub fn last_time(sets: &[SetRecord], units: Units) -> Option<String> {
    let first = sets.first()?;
    let same_load = first.load.is_some()
        && sets
            .iter()
            .all(|set| set.load == first.load && set.reps.is_some());
    Some(match (same_load, first.load) {
        (true, Some(load)) => format!(
            "{} {} \u{00d7} {}",
            crate::format::load_number(units, load),
            crate::format::mass_label(units),
            sets.iter()
                .filter_map(|set| set.reps)
                .map(|reps| reps.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => sets
            .iter()
            .map(|set| super::live::set_line(set, units))
            .collect::<Vec<_>>()
            .join(", "),
    })
}

/// The exercise's name, its movement or muscles, and its steps.
fn content(detail: &Read<ExerciseDetail>) -> (String, Vec<Element>) {
    match detail {
        Read::Ready(detail) => {
            let mut children = Vec::new();
            if detail.definition.is_some() {
                children.push(
                    rect()
                        .width(Size::fill())
                        .padding(ui::Space::MD)
                        .corner_radius(20.)
                        .background(ui::use_theme().palette.ground)
                        .child(movement::figure(detail, 230., false, || {
                            figures(detail, 64., 124.)
                        }))
                        .into_element(),
                );
            }
            if matches!(detail.technique, Technique::Steps { .. }) {
                children.push(
                    ui::Text::new(common::t("technique-steps").to_uppercase())
                        .role(ui::TextRole::Label)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
            }
            children.extend(steps(
                &detail.technique,
                detail.definition.is_some(),
                Layout::Dotted,
            ));
            (
                detail
                    .exercise
                    .name
                    .clone()
                    .unwrap_or_else(|| common::t("exercise-unnamed")),
                children,
            )
        }
        Read::Empty(_) => (
            common::t("exercise-unnamed"),
            vec![
                ui::EmptyState::new(
                    common::t("exercise-gone-title"),
                    common::t("exercise-gone-body"),
                )
                .into_element(),
            ],
        ),
        Read::Failed(error) => (
            common::t("exercise-unnamed"),
            vec![common::failed(error, None)],
        ),
    }
}

/// The small button of a row that chooses an exercise: it shows how the
/// exercise is done, over the list.
#[must_use]
pub fn guide_button(exercise: ExerciseId, mut nav: State<Nav>) -> Element {
    ui::IconButton::new(IconName::Info, common::t("technique-guide"))
        .kind(ui::IconButtonKind::Plain)
        .on_press(move || nav.write().open(Sheet::Guide(exercise, None)))
        .into_element()
}

/// How an exercise is done, over the list it is chosen from or the routine
/// it is in; closing it goes back there.
#[derive(Clone, PartialEq)]
pub struct GuideSheet(pub ExerciseId);

impl Component for GuideSheet {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let target = use_reactive(&self.0);
        let detail = use_data(move |core| core.training().exercise(*target.read()));
        let (title, children) = content(&detail.read());
        ui::Sheet::new()
            .title(title)
            .on_dismiss(move || nav.write().close())
            .children(children)
            .footer(
                ui::Button::secondary(common::t("action-done"))
                    .expanded()
                    .on_press(move || nav.write().close()),
            )
    }
}

/// R7: the technique of the exercise being logged, over the live session.
#[derive(Clone, PartialEq)]
pub struct TechniqueSheet(pub ExerciseId);

impl Component for TechniqueSheet {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let exercise = self.0;
        let target = use_reactive(&exercise);
        let detail = use_data(move |core| core.training().exercise(*target.read()));
        let previous = use_data(move |core| {
            let live = core.training().live_session().ok().flatten();
            live.map(|live| {
                core.training()
                    .previous_sets(*target.read(), live.id)
                    .unwrap_or_default()
            })
            .unwrap_or_default()
        });
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let mut swapping = use_state(|| false);
        let detail = detail.read().clone();
        let (title, mut children) = content(&detail);
        if let Some(line) = last_time(&previous.read(), units()) {
            children.push(
                rect()
                    .width(Size::fill())
                    .padding((ui::Space::MD, ui::Space::LG))
                    .corner_radius(16.)
                    .background(ui::use_theme().palette.ground)
                    .spacing(ui::Space::XS)
                    .child(
                        ui::Text::new(common::t("technique-last-time"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Muted),
                    )
                    .child(ui::Text::new(line).role(ui::TextRole::BodyStrong))
                    .into_element(),
            );
        }
        let substitutes = match &detail {
            Read::Ready(detail) => detail.substitutes.clone(),
            Read::Empty(_) | Read::Failed(_) => Vec::new(),
        };
        if swapping() {
            // Picking a variant replaces the technique in the sheet.
            children.clear();
            children.push(
                ui::Text::new(common::t("technique-swap-title").to_uppercase())
                    .role(ui::TextRole::Label)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
            if substitutes.is_empty() {
                children.push(
                    ui::Text::new(common::t("technique-swap-none"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
            } else {
                let mut list = ui::ListGroup::new();
                for substitute in substitutes {
                    let other = substitute.id;
                    list = list.row(
                        ui::ListRow::new(
                            substitute
                                .name
                                .unwrap_or_else(|| common::t("exercise-unnamed")),
                        )
                        .leading(ui::Leading::Icon(IconName::Swap))
                        .on_press(move || {
                            let mut nav = nav.write();
                            nav.swap_planned(exercise, other);
                            nav.close();
                        }),
                    );
                }
                children.push(list.into_element());
            }
        }
        let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
        let footer = rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .maybe(!stack, |row| row.horizontal().content(Content::flex()))
            .child(
                rect()
                    .width(if stack { Size::fill() } else { Size::flex(1.) })
                    .child(
                        ui::Button::ghost(if swapping() {
                            common::t("action-cancel")
                        } else {
                            common::t("technique-swap")
                        })
                        .size(ui::ButtonSize::Regular)
                        .expanded()
                        .maybe(!swapping(), |button| button.icon(IconName::Swap))
                        .on_press(move || swapping.set(!swapping())),
                    ),
            )
            .child(
                rect()
                    .width(if stack { Size::fill() } else { Size::flex(1.) })
                    .child(
                        ui::Button::secondary(common::t("technique-open-detail"))
                            .size(ui::ButtonSize::Regular)
                            .expanded()
                            .on_press(move || nav.write().push(Route::Exercise(exercise))),
                    ),
            );
        ui::Sheet::new()
            .title(title)
            .on_dismiss(move || nav.write().close())
            .children(children)
            .footer(footer)
            .into_element()
    }
}
