//! Mapa (M5, D1, E2) and what the week is missing (M6, E3).

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::insights::SuggestionCard;
use myos_app::training::{MapView, MuscleLoad, RangeStatus};
use myos_core::plan::{Response, SuggestionKind};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, map_state, nav_bar, page, page_of};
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

/// D1's legend, one line per step of the ramp and the two states.
fn desk_legend() -> Element {
    let palette = ui::use_theme().palette;
    let line = |swatch: Element, text: String| {
        rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .child(swatch)
            .child(
                ui::Text::new(text)
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted),
            )
            .into_element()
    };
    let swatch = |color: Color| {
        rect()
            .width(Size::px(18.))
            .height(Size::px(10.))
            .corner_radius(5.)
            .background(color)
            .into_element()
    };
    let names = [
        "legend-level-0",
        "legend-level-1",
        "legend-level-2",
        "legend-level-3",
    ];
    rect()
        .spacing(ui::Space::SM)
        .child(
            ui::Text::new(common::t("legend-title").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted),
        )
        .children(
            palette
                .map_levels
                .iter()
                .zip(names)
                .map(|(color, name)| line(swatch(*color), common::t(name))),
        )
        .child(line(swatch(palette.excess), common::t("legend-excess")))
        .child(line(
            rect()
                .width(Size::px(18.))
                .height(Size::px(10.))
                .corner_radius(5.)
                .border(Border::new().fill(palette.deficit).width(1.5))
                .into_element(),
            common::t("legend-deficit"),
        ))
        .into_element()
}

/// D1's "Qué te falta": the open suggestions, each opening its "why?",
/// and the way to all of them.
#[derive(Clone, PartialEq)]
struct DeskMissing;

impl Component for DeskMissing {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let suggestions = use_data(|core| core.insights().suggestions());
        let cards = match &*suggestions.read() {
            Read::Ready(cards) => cards.clone(),
            Read::Empty(_) | Read::Failed(_) => Vec::new(),
        };
        let rows = cards.iter().take(3).map(|card| {
            let id = card.id;
            let signal = match card.suggestion.kind {
                SuggestionKind::Deficit => ui::Signal::Deficit,
                SuggestionKind::Excess | SuggestionKind::Spike | SuggestionKind::Imbalance => {
                    ui::Signal::Excess
                }
                SuggestionKind::Deload
                | SuggestionKind::Exercise
                | SuggestionKind::Frequency
                | SuggestionKind::Intensity => ui::Signal::Neutral,
            };
            rect()
                .width(Size::fill())
                .key(id.uuid().to_string())
                .child(
                    ui::ListRow::new(suggestion::title(card))
                        .subtitle(suggestion::body(card))
                        .leading(ui::Leading::Tile(IconName::Info, signal))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || nav.write().open(Sheet::Why(id))),
                )
                .into_element()
        });
        let count = cards.len();
        ui::Card::new()
            .width(Size::fill())
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .child(rect().width(Size::flex(1.)).child(
                        ui::Text::new(common::t("missing-title")).role(ui::TextRole::CardTitle),
                    ))
                    .maybe_child((count > 0).then(|| {
                        common::tag(t!("map-alerts", count = count as i64), ui::Signal::Excess)
                    })),
            )
            .children(rows)
            .maybe_child((count == 0).then(|| {
                ui::Text::new(common::t("map-nothing-missing"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
            }))
            .child(
                ui::Button::plain(common::t("map-see-missing"))
                    .size(ui::ButtonSize::Small)
                    .on_press(move || nav.write().push(Route::Missing)),
            )
            .into_element()
    }
}

/// D1's latest sessions.
#[derive(Clone, PartialEq)]
struct DeskSessions;

impl Component for DeskSessions {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let today = crate::context::today();
        let history = use_data(move |core| {
            let first = today
                .checked_sub(jiff::Span::new().days(60))
                .unwrap_or(today);
            core.training().history(
                myos_core::volume::DaySpan::new(first, today)
                    .unwrap_or_else(|| myos_core::volume::DaySpan::iso_week(today)),
            )
        });
        let rows: Vec<Element> = match &*history.read() {
            Read::Ready(sessions) => sessions
                .iter()
                .take(4)
                .map(|card| super::progress::session_row(card, today))
                .collect(),
            Read::Empty(_) | Read::Failed(_) => vec![
                ui::Text::new(common::t("map-no-sessions"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            ],
        };
        ui::Card::new()
            .width(Size::fill())
            .child(
                ui::SectionHeader::new(common::t("progress-sessions")).action(
                    common::t("action-see-all"),
                    move || {
                        nav.write().push(Route::History);
                    },
                ),
            )
            .children(rows)
            .into_element()
    }
}

/// D1: the title with the period and "Registrar sesión", both figures with
/// the legend beside what is missing, then the ranges and the latest
/// sessions.
fn desktop(view: &MapView, controls: Element) -> Vec<Element> {
    let mut nav = use_nav();
    let state = map_state(&view.muscles, view.week_complete || view.weeks > 1);
    let figure = |side: ui::BodyView| {
        ui::MuscleMap::new(side)
            .state(state)
            .width(Size::px(220.))
            .height(Size::px(420.))
            .on_region_press(move |hit: ui::MuscleHit| {
                if let Some(muscle) = common::muscle_of(hit.region) {
                    nav.write().push(Route::Muscle(muscle));
                }
            })
            .into_element()
    };
    let rows = range_rows(view);
    vec![
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(ui::Space::LG)
            .child(
                rect().width(Size::flex(1.)).child(
                    ui::LargeTitle::new(common::t("map-title"))
                        .subtitle(crate::format::day_span(view.span.first(), view.span.last())),
                ),
            )
            .child(controls)
            .into_element(),
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::LG)
            .child(
                rect().width(Size::flex(1.6)).child(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            ui::Text::new(common::t("map-desk-title"))
                                .role(ui::TextRole::CardTitle),
                        )
                        .child(
                            ui::Text::new(common::t("map-tap-hint"))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                        )
                        .child(
                            rect()
                                .width(Size::fill())
                                .horizontal()
                                .main_align(Alignment::SpaceEvenly)
                                .cross_align(Alignment::Center)
                                .child(figure(ui::BodyView::Front))
                                .child(figure(ui::BodyView::Back))
                                .child(desk_legend()),
                        ),
                ),
            )
            .child(rect().width(Size::flex(1.)).child(DeskMissing))
            .into_element(),
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::LG)
            .child(
                rect().width(Size::flex(1.6)).child(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(ui::Text::new(common::t("map-ranges")).role(ui::TextRole::CardTitle))
                        .maybe_child((!rows.is_empty()).then(|| ui::RangeBars::new(rows))),
                ),
            )
            .child(rect().width(Size::flex(1.)).child(DeskSessions))
            .into_element(),
    ]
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
            Read::Ready(view) if class == ui::WidthClass::Expanded => {
                let controls = rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::LG)
                    .child(
                        rect().width(Size::px(320.)).child(
                            ui::SegmentedControl::new(
                                vec![
                                    common::t("period-week").into(),
                                    common::t("period-month").into(),
                                    common::t("period-three-months").into(),
                                ],
                                period(),
                            )
                            .on_select(move |index: usize| period.set(index)),
                        ),
                    )
                    .child(
                        ui::Button::primary(common::t("map-log-session"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Plus)
                            .on_press(move || nav.write().open(Sheet::Register)),
                    )
                    .into_element();
                return page_of(common::GRID_WIDTH, desktop(view, controls));
            }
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
