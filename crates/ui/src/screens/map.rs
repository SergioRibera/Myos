//! Mapa (M5, E2) and what the week is missing (M6, E3).

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::insights::SuggestionCard;
use myos_app::training::{MapView, MuscleLoad, RangeStatus};
use myos_core::plan::{Response, SuggestionKind};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, map_state, nav_bar, page};
use super::suggestion;
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::{LibraryPurpose, Route, Sheet};

/// The Mapa tab root.
#[derive(Clone, PartialEq)]
pub struct MapScreen;

/// Weeks each period of the segmented control covers.
const PERIODS: [u8; 3] = [1, 4, 13];

fn range_rows(view: &MapView) -> Vec<ui::RangeRow> {
    let mut rows: Vec<&MuscleLoad> = view
        .muscles
        .iter()
        .filter(|load| {
            load.range.is_some() && (load.volume > 0.0 || load.status == RangeStatus::Below)
        })
        .collect();
    rows.sort_by_key(|load| match load.status {
        RangeStatus::Above => 0,
        RangeStatus::Below => 1,
        RangeStatus::Within | RangeStatus::NoRange => 2,
    });
    rows.into_iter()
        .filter_map(|load| {
            let (min, _, upper) = load.range?;
            Some(ui::RangeRow {
                name: crate::format::muscle(load.muscle).into(),
                value: load.volume as f32,
                value_text: crate::format::sets(load.volume).into(),
                range: (min as f32, upper as f32),
                signal: common::signal(load.status, view.week_complete || view.weeks > 1),
                status: common::status_text(load, view.week_complete || view.weeks > 1).into(),
            })
        })
        .collect()
}

fn legend() -> Element {
    let palette = ui::use_theme().palette;
    let swatch = |color| {
        rect()
            .width(Size::px(14.))
            .height(Size::px(8.))
            .corner_radius(4.)
            .background(color)
    };
    rect()
        .width(Size::fill())
        .padding((ui::Space::SM, ui::Space::LG))
        .corner_radius(16.)
        .background(palette.surface)
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(ui::Space::SM)
        .children(
            palette
                .map_levels
                .iter()
                .map(|color| swatch(*color).into_element()),
        )
        .child(
            ui::Text::new(common::t("legend-volume"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted),
        )
        .child(swatch(palette.excess))
        .child(
            ui::Text::new(common::t("legend-excess"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted),
        )
        .child(
            rect()
                .width(Size::px(14.))
                .height(Size::px(8.))
                .corner_radius(4.)
                .border(Border::new().fill(palette.deficit).width(1.5)),
        )
        .child(
            ui::Text::new(common::t("legend-deficit"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

impl Component for MapScreen {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let mut period = use_state(|| 0_usize);
        let mut back_view = use_state(|| false);
        let weeks = use_reactive(&PERIODS[period().min(2)]);
        let shell = use_shell();
        let revision = crate::context::use_revision();
        let map = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().map(*weeks.read())
        });
        let class = ui::use_width_class();
        let mut children = vec![
            ui::LargeTitle::new(common::t("map-title")).into_element(),
            ui::SegmentedControl::new(
                vec![
                    common::t("period-week").into(),
                    common::t("period-month").into(),
                    common::t("period-three-months").into(),
                ],
                period(),
            )
            .on_select(move |index: usize| period.set(index))
            .into_element(),
        ];
        match &*map.read() {
            Read::Ready(view) => {
                let state = map_state(&view.muscles, view.week_complete || view.weeks > 1);
                let (main, other) = if back_view() {
                    (ui::BodyView::Back, ui::BodyView::Front)
                } else {
                    (ui::BodyView::Front, ui::BodyView::Back)
                };
                let (main_w, main_h) = if class == ui::WidthClass::Compact {
                    (220., 420.)
                } else {
                    (300., 572.)
                };
                let deficits = view
                    .muscles
                    .iter()
                    .filter(|load| {
                        load.status == RangeStatus::Below && (view.week_complete || view.weeks > 1)
                    })
                    .count();
                children.push(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .child(
                            rect().width(Size::flex(1.)).child(
                                ui::Text::new(crate::format::day_span(
                                    view.span.first(),
                                    view.span.last(),
                                ))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                            ),
                        )
                        .child(
                            ui::Text::new(common::t("map-tap-hint"))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Subtle),
                        )
                        .into_element(),
                );
                let flip_label = common::t("map-flip");
                children.push(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .main_align(Alignment::Center)
                        .spacing(ui::Space::LG)
                        .child(
                            rect()
                                .cross_align(Alignment::Center)
                                .spacing(ui::Space::SM)
                                .child(
                                    ui::MuscleMap::new(main)
                                        .state(state)
                                        .width(Size::px(main_w))
                                        .height(Size::px(main_h))
                                        .on_region_press(move |hit: ui::MuscleHit| {
                                            if let Some(muscle) = common::muscle_of(hit.region) {
                                                nav.write().push(Route::Muscle(muscle));
                                            }
                                        }),
                                )
                                .child(
                                    ui::Text::new(
                                        common::t(if back_view() {
                                            "map-back"
                                        } else {
                                            "map-front"
                                        })
                                        .to_uppercase(),
                                    )
                                    .role(ui::TextRole::Tag)
                                    .tone(ui::Tone::Muted),
                                ),
                        )
                        .child(
                            rect()
                                .spacing(ui::Space::MD)
                                .cross_align(Alignment::Center)
                                .child(
                                    ui::Card::new()
                                        .outlined()
                                        .child(
                                            ui::MuscleMap::new(other)
                                                .state(state)
                                                .width(Size::px(52.))
                                                .height(Size::px(100.)),
                                        )
                                        .child(
                                            ui::Button::plain(flip_label)
                                                .icon(IconName::Swap)
                                                .size(ui::ButtonSize::Small)
                                                .on_press(move || back_view.toggle()),
                                        ),
                                )
                                .maybe_child((deficits > 0).then(|| {
                                    ui::Chip::new(t!("map-deficits", count = deficits as i64))
                                        .kind(ui::ChipKind::Status(ui::Status::Deficit))
                                        .on_press(move || nav.write().push(Route::Missing))
                                })),
                        )
                        .into_element(),
                );
                children.push(legend());
                let rows = range_rows(view);
                if !rows.is_empty() {
                    children.push(ui::SectionHeader::new(common::t("map-ranges")).into_element());
                    children.push(ui::RangeBars::new(rows).into_element());
                }
                children.push(
                    ui::Button::plain(common::t("map-see-missing"))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || nav.write().push(Route::Missing))
                        .into_element(),
                );
            }
            Read::Empty(_) => {
                // E2: nothing logged in the period yet.
                children.push(
                    ui::Card::new()
                        .child(
                            ui::EmptyState::new(
                                common::t("map-empty-title"),
                                common::t("map-empty-body"),
                            )
                            .art(ui::EmptyArt::Element(
                                ui::MuscleMap::new(ui::BodyView::Front)
                                    .width(Size::px(110.))
                                    .height(Size::px(210.))
                                    .into_element(),
                            ))
                            .action(
                                common::t("map-empty-action"),
                                Some(IconName::Plus),
                                move || {
                                    nav.write().open(Sheet::Register);
                                },
                            ),
                        )
                        .into_element(),
                );
                children.push(legend());
            }
            Read::Failed(error) => children.push(failed(error, None)),
        }
        page(children)
    }
}

/// What the week is missing (M6), or why there is nothing yet (E3).
#[derive(Clone, PartialEq)]
pub struct Missing;

fn kind_tag(card: &SuggestionCard) -> ui::Tag {
    let (signal, id) = match card.suggestion.kind {
        SuggestionKind::Deficit => (ui::Signal::Deficit, "tag-deficit"),
        SuggestionKind::Excess | SuggestionKind::Spike => (ui::Signal::Excess, "tag-excess"),
        SuggestionKind::Imbalance => (ui::Signal::Excess, "tag-imbalance"),
        SuggestionKind::Deload => (ui::Signal::Neutral, "tag-deload"),
        SuggestionKind::Exercise => (ui::Signal::Positive, "tag-exercise"),
        SuggestionKind::Frequency => (ui::Signal::Neutral, "tag-frequency"),
        SuggestionKind::Intensity => (ui::Signal::Neutral, "tag-intensity"),
    };
    common::tag(common::t(id), signal)
}

/// One suggestion on M6, with its own hooks.
#[derive(Clone, PartialEq)]
struct MissingCard(SuggestionCard);

impl Component for MissingCard {
    fn render(&self) -> impl IntoElement {
        missing_card(&self.0)
    }
}

fn missing_card(card: &SuggestionCard) -> Element {
    let shell = use_shell();
    let mut nav = use_nav();
    let id = card.id;
    let muscle = card.suggestion.muscle;
    let exercises = card
        .exercises
        .iter()
        .map(|exercise| {
            let target = exercise.id;
            ui::ListRow::new(
                exercise
                    .name
                    .clone()
                    .unwrap_or_else(|| common::t("exercise-unnamed")),
            )
            .trailing(ui::Trailing::Chevron)
            .on_press(move || nav.write().push(Route::Exercise(target)))
            .into_element()
        })
        .collect::<Vec<_>>();
    ui::Card::new()
        .width(Size::fill())
        .child(kind_tag(card))
        .child(ui::Text::new(suggestion::title(card)).role(ui::TextRole::Title2))
        .child(
            ui::Text::new(suggestion::body(card))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted),
        )
        .maybe_child(
            (!exercises.is_empty()).then(|| ui::SectionHeader::new(common::t("missing-suggested"))),
        )
        .children(exercises)
        .child(super::answer::answers(&shell, nav, id))
        .maybe_child(muscle.map(|muscle| {
            ui::Button::plain(common::t("missing-exercises-for"))
                .size(ui::ButtonSize::Small)
                .on_press(move || {
                    nav.write()
                        .push(Route::Library(LibraryPurpose::ForMuscle(muscle)));
                })
        }))
        .into_element()
}

impl Component for Missing {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let suggestions = use_data(|core| core.insights().suggestions());
        let answered = use_data(|core| core.insights().answered());
        let mut tab = use_state(|| 0_usize);
        let offset = use_shell().core().offset_min();
        let open_count = match &*suggestions.read() {
            Read::Ready(cards) => cards.len(),
            Read::Empty(_) | Read::Failed(_) => 0,
        };
        let mut children = vec![
            nav_bar(common::t("missing-title")).into_element(),
            ui::SegmentedControl::new(
                vec![
                    t!("missing-tab-open", count = open_count as i64).into(),
                    common::t("missing-tab-answered").into(),
                ],
                tab(),
            )
            .on_select(move |index: usize| tab.set(index))
            .into_element(),
        ];
        if tab() == 1 {
            match &*answered.read() {
                Read::Ready(cards) => {
                    children.push(
                        ui::Text::new(t!(
                            "missing-answered-subtitle",
                            days = myos_app::insights::ANSWERED_DAYS
                        ))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                    );
                    let rows = cards.iter().map(|card| {
                        let id = card.id;
                        ui::ListRow::new(suggestion::title(card))
                            .subtitle(suggestion::answer_text(&card.answer, offset))
                            .leading(ui::Leading::Tile(
                                match card.answer.response {
                                    Response::Accepted => IconName::Check,
                                    Response::Ignored => IconName::Close,
                                    Response::Snoozed => IconName::Clock,
                                    Response::NotApplicable => IconName::Info,
                                },
                                ui::Signal::Neutral,
                            ))
                            .trailing(ui::Trailing::Chevron)
                            .on_press(move || nav.write().open(Sheet::Why(id)))
                            .into_element()
                    });
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .children(rows)
                            .into_element(),
                    );
                }
                Read::Empty(_) => children.push(
                    ui::Card::new()
                        .child(
                            ui::EmptyState::new(
                                common::t("missing-answered-empty-title"),
                                common::t("missing-answered-empty-body"),
                            )
                            .art(ui::EmptyArt::Icon(IconName::Check)),
                        )
                        .into_element(),
                ),
                Read::Failed(error) => children.push(failed(error, None)),
            }
            return page(children);
        }
        match &*suggestions.read() {
            Read::Ready(cards) if !cards.is_empty() => {
                children.push(
                    ui::Text::new(t!("missing-subtitle", count = cards.len() as i64))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
                // Keyed by suggestion: a card that takes another's place
                // after an answer gets its own handlers.
                children.extend(cards.iter().map(|card| {
                    rect()
                        .width(Size::fill())
                        .key(card.id.uuid().to_string())
                        .child(MissingCard(card.clone()))
                        .into_element()
                }));
            }
            Read::Ready(_) | Read::Empty(_) if answered.read().data().is_some() => children.push(
                // Everything answered: nothing waits.
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("missing-all-answered-title"),
                            common::t("missing-all-answered-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Check))
                        .action(
                            common::t("missing-all-answered-action"),
                            None,
                            move || tab.set(1),
                        ),
                    )
                    .into_element(),
            ),
            Read::Ready(_) | Read::Empty(_) => children.push(
                // E3: nothing to compare yet.
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("missing-empty-title"),
                            common::t("missing-empty-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Calibration))
                        .action(
                            common::t("missing-empty-action"),
                            Some(IconName::Plus),
                            move || {
                                nav.write().open(Sheet::Register);
                            },
                        )
                        .note(common::t("missing-empty-note")),
                    )
                    .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        children.push(
            rect()
                .horizontal()
                .spacing(ui::Space::SM)
                .child(ui::Icon::new(IconName::Info).color(ui::use_theme().palette.ink_subtle))
                .child(
                    ui::Text::new(common::t("missing-disclaimer"))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Subtle),
                )
                .into_element(),
        );
        page(children)
    }
}
