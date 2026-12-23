//! Detalle de músculo (MD1): this week against the range, the last eight
//! weeks and the exercises behind it.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::training::{MuscleDetail, RangeStatus};
use myos_core::muscle::Muscle;
use myos_uikit::{self as ui, IconName, RegionState};

use super::common::{self, failed, nav_bar, page_with, region};
use crate::context::{use_data, use_nav, use_revision, use_shell};
use crate::nav::{LibraryPurpose, Route};

/// One muscle.
#[derive(Clone, PartialEq)]
pub struct MuscleScreen(pub Muscle);

/// The view a muscle is seen best from.
#[must_use]
pub const fn best_view(muscle: Muscle) -> ui::BodyView {
    match muscle {
        Muscle::Trapezius
        | Muscle::RearDeltoids
        | Muscle::Triceps
        | Muscle::UpperBack
        | Muscle::LowerBack
        | Muscle::Glutes
        | Muscle::Hamstrings
        | Muscle::Calves
        | Muscle::Soleus => ui::BodyView::Back,
        Muscle::Neck
        | Muscle::FrontDeltoids
        | Muscle::LateralDeltoids
        | Muscle::Chest
        | Muscle::Biceps
        | Muscle::Forearms
        | Muscle::Abs
        | Muscle::Obliques
        | Muscle::Abductors
        | Muscle::Adductors
        | Muscle::Quadriceps => ui::BodyView::Front,
    }
}

fn status_tag(detail: &MuscleDetail) -> ui::Tag {
    let load = &detail.load;
    match (load.status, load.range) {
        (RangeStatus::Above, _) => common::tag(
            t!(
                "muscle-status-excess",
                diff = common::status_text(load, true)
            ),
            ui::Signal::Excess,
        ),
        (RangeStatus::Below, Some(_)) if detail.week_complete => common::tag(
            t!(
                "muscle-status-deficit",
                diff = common::status_text(load, true)
            ),
            ui::Signal::Deficit,
        ),
        (RangeStatus::Below, Some(_)) => {
            common::tag(common::to_go(&detail.load), ui::Signal::Neutral)
        }
        (RangeStatus::Within, _) => common::tag(common::t("range-within"), ui::Signal::Positive),
        (RangeStatus::Below | RangeStatus::NoRange, _) => {
            common::tag(common::t("range-none"), ui::Signal::Neutral)
        }
    }
}

fn hero(muscle: Muscle, detail: &MuscleDetail, view: ui::BodyView) -> Element {
    let palette = ui::use_theme().palette;
    let load = &detail.load;
    let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    let state = match common::region_state(load, load.volume, detail.week_complete) {
        RegionState::Empty | RegionState::Load(0) => RegionState::Custom(palette.accent),
        other => other,
    };
    let map = ui::MuscleMapState::default().with(region(muscle), state);
    let range = load.range.map(|(min, _, upper)| {
        rect()
            .child(
                ui::Text::new(t!(
                    "muscle-range",
                    min = crate::format::sets(min),
                    upper = crate::format::sets(upper)
                ))
                .role(ui::TextRole::BodyStrong),
            )
            .child(
                ui::Text::new(common::t("muscle-range-source"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle),
            )
    });
    let estimated = (load.estimated > 0.0).then(|| {
        ui::Text::new(t!(
            "muscle-estimated",
            count = crate::format::sets(load.estimated)
        ))
        .role(ui::TextRole::Caption)
        .tone(ui::Tone::Subtle)
    });
    let sides = {
        let (left, right) = load.sides;
        ((left - right).abs() >= 0.5).then(|| {
            ui::Text::new(t!(
                "muscle-sides",
                left = crate::format::sets(left),
                right = crate::format::sets(right)
            ))
            .role(ui::TextRole::Caption)
            .tone(ui::Tone::Muted)
        })
    };
    ui::Card::new()
        .width(Size::fill())
        .child(
            rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .maybe(!stack, |row| row.horizontal().content(Content::flex()))
                .child(
                    rect()
                        .cross_align(Alignment::Center)
                        .spacing(ui::Space::SM)
                        .child(
                            ui::MuscleMap::new(view)
                                .state(map)
                                .width(Size::px(140.))
                                .height(Size::px(268.)),
                        )
                        .child(
                            ui::Text::new(
                                common::t(match view {
                                    ui::BodyView::Front => "map-front",
                                    ui::BodyView::Back => "map-back",
                                })
                                .to_uppercase(),
                            )
                            .role(ui::TextRole::Tag)
                            .tone(ui::Tone::Muted),
                        ),
                )
                .child(
                    rect()
                        .width(if stack { Size::fill() } else { Size::flex(1.) })
                        .spacing(ui::Space::MD)
                        .child(
                            ui::Text::new(crate::format::sets(load.volume))
                                .role(ui::TextRole::BigNumber),
                        )
                        .child(
                            ui::Text::new(common::t("muscle-this-week"))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                        )
                        .child(status_tag(detail))
                        .maybe_child(range)
                        .maybe_child(estimated)
                        .maybe_child(sides),
                ),
        )
        .into_element()
}

fn weeks_chart(detail: &MuscleDetail) -> Element {
    let signal = match detail.load.status {
        RangeStatus::Above => ui::Signal::Excess,
        RangeStatus::Below => ui::Signal::Deficit,
        RangeStatus::Within | RangeStatus::NoRange => ui::Signal::Positive,
    };
    let bars = detail
        .weeks
        .iter()
        .map(|(span, volume)| ui::Bar {
            value: *volume as f32,
            signal,
            label: crate::format::month_short(span.first()).into(),
        })
        .collect();
    let chart = ui::BarChart::new(bars, common::t("muscle-weeks-summary"));
    let chart = match detail.load.range {
        Some((min, _, upper)) => chart.band(min as f32, upper as f32),
        None => chart,
    };
    ui::Card::new()
        .width(Size::fill())
        .child(ui::SectionHeader::new(common::t("muscle-weeks")))
        .child(chart)
        .into_element()
}

fn sources(detail: &MuscleDetail) -> Element {
    let mut nav = use_nav();
    if detail.sources.is_empty() {
        return ui::Card::new()
            .child(
                ui::Text::new(common::t("muscle-no-sources"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .into_element();
    }
    let total: f64 = detail.sources.iter().map(|source| source.volume).sum();
    detail
        .sources
        .iter()
        .fold(ui::ListGroup::new(), |group, source| {
            let id = source.exercise.id;
            let share = if source.estimated > 0.0 {
                common::t("muscle-estimated-short")
            } else {
                crate::format::percent(source.volume / total.max(f64::EPSILON))
            };
            group.row(
                ui::ListRow::new(
                    source
                        .exercise
                        .name
                        .clone()
                        .unwrap_or_else(|| common::t("exercise-unnamed")),
                )
                .subtitle(share)
                .value(t!("sets-count", count = crate::format::sets(source.volume)))
                .on_press(move || nav.write().push(Route::Exercise(id))),
            )
        })
        .into_element()
}

impl Component for MuscleScreen {
    fn render(&self) -> impl IntoElement {
        let muscle = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        let target = use_reactive(&muscle);
        let detail = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().muscle(*target.read())
        });
        let open = use_data(move |core| match core.insights().suggestions() {
            Read::Ready(cards) => cards
                .into_iter()
                .find(|card| card.suggestion.muscle == Some(muscle)),
            Read::Empty(_) | Read::Failed(_) => None,
        });
        let mut flipped = use_state(|| false);
        let base = best_view(muscle);
        let view = match (base, flipped()) {
            (ui::BodyView::Front, true) => ui::BodyView::Back,
            (ui::BodyView::Back, true) => ui::BodyView::Front,
            (view, false) => view,
        };
        let top = vec![
            nav_bar(crate::format::muscle(muscle))
                .trailing(
                    ui::IconButton::new(IconName::Swap, common::t("map-flip"))
                        .on_press(move || flipped.toggle()),
                )
                .into_element(),
        ];
        let mut children = Vec::new();
        let mut action = None;
        match &*detail.read() {
            Read::Ready(detail) => {
                children.push(hero(muscle, detail, view));
                // This muscle's open suggestion, with its "¿por qué?".
                if let Some(card) = &*open.read() {
                    children.push(
                        rect()
                            .width(Size::fill())
                            .key(card.id.uuid().to_string())
                            .child(super::today::suggestion_card(card))
                            .into_element(),
                    );
                }
                children.push(weeks_chart(detail));
                children.push(ui::SectionHeader::new(common::t("muscle-sources")).into_element());
                children.push(sources(detail));
                action = Some(
                    ui::Button::primary(common::t("muscle-see-exercises"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .on_press(move || {
                            nav.write()
                                .push(Route::Library(LibraryPurpose::ForMuscle(muscle)));
                        }),
                );
            }
            Read::Empty(_) => children.push(
                ui::Card::new()
                    .child(ui::EmptyState::new(
                        common::t("muscle-empty-title"),
                        common::t("muscle-empty-body"),
                    ))
                    .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        page_with(common::PAGE_WIDTH, top, children).maybe_bottom(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_muscles_open_on_the_back() {
        assert_eq!(best_view(Muscle::Hamstrings), ui::BodyView::Back);
        assert_eq!(best_view(Muscle::Chest), ui::BodyView::Front);
    }
}
