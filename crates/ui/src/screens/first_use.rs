//! DB9, the first use on the desktop.
//!
//! The empty map at full height with the health import, and "Para sacarle
//! provecho", the steps that make the most of Myos (body, a routine,
//! the health store where one exists, the diet), each checked once done.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::settings::GettingStarted;
use myos_uikit::{self as ui, IconName};

use super::common;
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::Section;

/// DB9's map card: both figures empty, what lights them up, and the health
/// import where the device has a health store.
#[derive(Clone, PartialEq)]
pub struct EmptyMapCard;

impl Component for EmptyMapCard {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let health = use_data(|core| core.health().availability());
        let import = matches!(health(), myos_app::health::HealthAvailability::Available);
        let figure = |view: ui::BodyView| {
            ui::MuscleMap::new(view)
                .width(Size::px(230.))
                .height(Size::px(440.))
                .into_element()
        };
        ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("first-map-title")).role(ui::TextRole::Title2))
            .child(
                ui::Text::new(common::t("first-map-body"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .main_align(Alignment::SpaceEvenly)
                    .padding((ui::Space::LG, 0.))
                    .child(figure(ui::BodyView::Front))
                    .child(figure(ui::BodyView::Back)),
            )
            .maybe_child(import.then(|| {
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::LG)
                    .child(
                        ui::Button::secondary(common::t("first-map-import"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Sync)
                            .on_press(move || super::today::start_health_import(&shell)),
                    )
                    .child(
                        ui::Text::new(common::t("first-map-import-note"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                    )
            }))
            .into_element()
    }
}

/// One step of the checklist: its title, what it means, its icon and
/// whether it is done.
struct Step {
    done: bool,
    icon: IconName,
    title: &'static str,
    detail: &'static str,
}

/// Where a step of the checklist is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Body,
    Routines,
    Health,
    Diet,
}

/// "Para sacarle provecho": the steps this device can do (connecting a
/// health app only where one can be connected), each opening where it is done;
/// done ones checked and dimmed; how many are done.
#[derive(Clone, PartialEq)]
pub struct GettingStartedCard;

impl Component for GettingStartedCard {
    fn render(&self) -> impl IntoElement {
        let nav = use_nav();
        let health = use_data(|core| core.health().availability());
        let strava_offered = super::strava::use_strava_offered();
        // Connecting a health app only where one can be connected.
        let health_offered = strava_offered
            || matches!(
                health(),
                myos_app::health::HealthAvailability::Available
                    | myos_app::health::HealthAvailability::NotInstalled
                    | myos_app::health::HealthAvailability::UpdateRequired
            );
        let steps = use_data(|core| core.settings().getting_started());
        let steps = match &*steps.read() {
            Read::Ready(steps) => *steps,
            Read::Empty(_) | Read::Failed(_) => GettingStarted::default(),
        };
        let items = [
            Some((
                Place::Body,
                Step {
                    done: steps.body,
                    icon: IconName::Body,
                    title: "first-steps-body",
                    detail: "first-steps-body-detail",
                },
            )),
            Some((
                Place::Routines,
                Step {
                    done: steps.routine,
                    icon: IconName::Dumbbell,
                    title: "first-steps-routine",
                    detail: "first-steps-routine-detail",
                },
            )),
            health_offered.then_some((
                Place::Health,
                Step {
                    done: steps.health,
                    icon: IconName::Sync,
                    title: "first-steps-health",
                    detail: "first-steps-health-detail",
                },
            )),
            Some((
                Place::Diet,
                Step {
                    done: steps.diet,
                    icon: IconName::Apple,
                    title: "first-steps-diet",
                    detail: "first-steps-diet-detail",
                },
            )),
        ];
        let shown: Vec<(Place, Step)> = items.into_iter().flatten().collect();
        let total = i64::try_from(shown.len()).unwrap_or(i64::MAX);
        let done =
            i64::try_from(shown.iter().filter(|(_, step)| step.done).count()).unwrap_or(i64::MAX);
        let rows = shown.into_iter().map(|(place, step)| {
            let mut nav = nav;
            ui::ListRow::new(common::t(step.title))
                .subtitle(common::t(step.detail))
                .leading(ui::Leading::Tile(
                    step.icon,
                    if step.done {
                        ui::Signal::Positive
                    } else {
                        ui::Signal::Neutral
                    },
                ))
                .trailing(ui::Trailing::Check(step.done))
                .on_press(move || {
                    let mut nav = nav.write();
                    match place {
                        Place::Body => nav.open_settings(Some(Section::Body)),
                        Place::Routines => nav.open_routines(),
                        Place::Health => nav.open_settings(Some(Section::Health)),
                        Place::Diet => nav.open_diet(),
                    }
                })
                .into_element()
        });
        ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("first-steps-title")).role(ui::TextRole::CardTitle))
            .children(rows)
            .child(
                ui::Text::new(t!("first-steps-count", done = done, total = total))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle),
            )
            .into_element()
    }
}
