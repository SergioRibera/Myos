//! Progreso (M7, DB5, E4), the session history and one logged session
//! with its sets editable.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::quantity::Units;
use myos_app::training::{ExerciseSets, SessionCard};
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::profile::EffortScale;
use myos_core::records::RecordKind;
use myos_core::session::{SessionId, SetId, SetRecord};
use myos_core::volume::DaySpan;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use super::live::{Draft, draft_of, record, set_line};
use crate::context::{use_data, use_nav, use_revision, use_shell};
use crate::nav::{Route, Sheet};
use crate::platform::Haptic;

/// Days of history the progress tab and the history list read.
const HISTORY_DAYS: i64 = 365;
/// Exercises offered as chips.
const CHIPS: usize = 6;

fn history_span(today: Date) -> DaySpan {
    let first = today
        .checked_sub(jiff::Span::new().days(HISTORY_DAYS))
        .unwrap_or(today);
    DaySpan::new(first, today).unwrap_or_else(|| DaySpan::iso_week(today))
}

/// The exercises logged most often, most often first.
#[must_use]
pub fn frequent(sessions: &[SessionCard]) -> Vec<(ExerciseId, String)> {
    let mut counts: Vec<(ExerciseId, String, usize)> = Vec::new();
    for exercise in sessions.iter().flat_map(|session| &session.exercises) {
        match counts.iter_mut().find(|(id, _, _)| *id == exercise.id) {
            Some(entry) => entry.2 += 1,
            None => counts.push((
                exercise.id,
                exercise
                    .name
                    .clone()
                    .unwrap_or_else(|| common::t("exercise-unnamed")),
                1,
            )),
        }
    }
    counts.sort_by_key(|entry| std::cmp::Reverse(entry.2));
    counts
        .into_iter()
        .take(CHIPS)
        .map(|(id, name, _)| (id, name))
        .collect()
}

pub(super) fn session_row(card: &SessionCard, today: Date) -> Element {
    let mut nav = use_nav();
    let (id, day) = (card.id, card.day);
    let names: Vec<String> = card
        .exercises
        .iter()
        .take(3)
        .map(|exercise| {
            exercise
                .name
                .clone()
                .unwrap_or_else(|| common::t("exercise-unnamed"))
        })
        .collect();
    let mut subtitle = names.join(" \u{00b7} ");
    if let Some(feeling) = card.feeling {
        let feeling = t!("session-feeling", feeling = crate::format::feeling(feeling));
        subtitle = if subtitle.is_empty() {
            feeling
        } else {
            format!("{subtitle} \u{00b7} {feeling}")
        };
    }
    ui::ListRow::new(crate::format::relative_day_title(card.day, today))
        .subtitle(subtitle)
        .value(t!("sets-count", count = i64::from(card.sets)))
        .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
        .trailing(ui::Trailing::Chevron)
        .on_press(move || nav.write().push(Route::Session(id, day)))
        .into_element()
}

/// The Progreso tab root.
#[derive(Clone, PartialEq)]
pub struct Progress;

impl Component for Progress {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let today = crate::context::today();
        let history = use_data(move |core| core.training().history(history_span(today)));
        let mut chosen = use_state(|| None::<ExerciseId>);
        let window = use_state(|| Window::Weeks8);
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let weight = use_data(|core| core.body().weight());
        let summary = use_data(|core| core.body().summary());
        let goal = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.goal.map(|period| period.goal))
        });
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let mut top = vec![
            ui::LargeTitle::new(common::t("progress-title"))
                .trailing(
                    ui::IconButton::new(IconName::Search, common::t("library-title")).on_press(
                        move || {
                            nav.write()
                                .push(Route::Library(crate::nav::LibraryPurpose::Browse));
                        },
                    ),
                )
                .into_element(),
        ];
        let mut children = Vec::new();
        let sessions = match &*history.read() {
            Read::Ready(sessions) => sessions.clone(),
            Read::Empty(_) => Vec::new(),
            Read::Failed(error) => {
                children.push(failed(error, None));
                return page_with(common::PAGE_WIDTH, top, children).into_element();
            }
        };
        if sessions.is_empty() {
            // E4: nothing logged yet.
            children.push(
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("progress-empty-title"),
                            common::t("progress-empty-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Progress))
                        .action(
                            common::t("today-first-session"),
                            Some(IconName::Play),
                            move || {
                                nav.write().open(Sheet::Register);
                            },
                        )
                        .note(common::t("progress-empty-note")),
                    )
                    .into_element(),
            );
            return page_with(common::PAGE_WIDTH, top, children).into_element();
        }
        let chips = frequent(&sessions);
        let current = chosen().or_else(|| chips.first().map(|(id, _)| *id));
        if wide {
            // DB5: the exercises on the left, the chosen one's trend over
            // the window, its records and the body beside them.
            let trend = match &*weight.read() {
                Read::Ready(view) => view.trend.clone(),
                Read::Empty(_) | Read::Failed(_) => Vec::new(),
            };
            let summary = summary.read().data().cloned();
            let body = super::me::body_card(&trend, summary.as_ref(), goal(), units());
            let list = ui::Card::new()
                .width(Size::fill())
                .child(ui::Text::new(common::t("progress-exercises")).role(ui::TextRole::CardTitle))
                .children(chips.iter().map(|(id, name)| {
                    let id = *id;
                    rect()
                        .width(Size::fill())
                        .key(id.uuid().to_string())
                        .child(ExerciseRow {
                            id,
                            name: name.clone(),
                            selected: Some(id) == current,
                            window: window(),
                            chosen,
                        })
                        .into_element()
                }));
            return page_with(
                common::GRID_WIDTH,
                vec![
                    ui::LargeTitle::new(common::t("progress-title"))
                        .subtitle(common::t("progress-subtitle"))
                        .trailing(
                            ui::IconButton::new(IconName::Search, common::t("library-title"))
                                .on_press(move || {
                                    nav.write()
                                        .push(Route::Library(crate::nav::LibraryPurpose::Browse));
                                }),
                        )
                        .into_element(),
                ],
                vec![
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .spacing(ui::Space::LG)
                        .child(rect().width(Size::px(280.)).child(list))
                        .child(
                            rect()
                                .width(Size::flex(1.))
                                .spacing(ui::Space::LG)
                                .maybe_child(current.map(|exercise| {
                                    DeskTrend {
                                        id: exercise,
                                        name: chips
                                            .iter()
                                            .find(|(id, _)| *id == exercise)
                                            .map(|(_, name)| name.clone())
                                            .unwrap_or_default(),
                                        window,
                                        body: body.clone(),
                                    }
                                }))
                                .child(
                                    ui::SectionHeader::new(common::t("progress-sessions")).action(
                                        common::t("action-see-all"),
                                        move || {
                                            nav.write().push(Route::History);
                                        },
                                    ),
                                )
                                .children(
                                    sessions.iter().take(3).map(|card| session_row(card, today)),
                                ),
                        )
                        .into_element(),
                ],
            )
            .into_element();
        }
        top.push(
            ScrollView::new()
                .direction(Direction::Horizontal)
                .width(Size::fill())
                .height(Size::auto())
                .child(
                    rect()
                        .horizontal()
                        .spacing(ui::Space::SM)
                        .children(chips.iter().map(|(id, name)| {
                            let id = *id;
                            ui::Chip::new(name.clone())
                                .kind(if Some(id) == current {
                                    ui::ChipKind::Selected
                                } else {
                                    ui::ChipKind::Neutral
                                })
                                .on_press(move || chosen.set(Some(id)))
                                .into_element()
                        })),
                )
                .into_element(),
        );
        if let Some(exercise) = current {
            children.push(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .child(ExerciseTrend(exercise))
                    .into_element(),
            );
        }
        children.push(
            ui::SectionHeader::new(common::t("progress-sessions"))
                .action(common::t("action-see-all"), move || {
                    nav.write().push(Route::History);
                })
                .into_element(),
        );
        children.extend(sessions.iter().take(3).map(|card| session_row(card, today)));
        page_with(common::PAGE_WIDTH, top, children)
            .showing(current)
            .into_element()
    }
}

/// How far back DB5's trend looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// The last eight weeks.
    Weeks8,
    /// The last six months.
    Months6,
    /// Everything logged.
    All,
}

impl Window {
    const ALL: [Self; 3] = [Self::Weeks8, Self::Months6, Self::All];

    /// First day inside the window.
    fn first(self, today: Date) -> Option<Date> {
        match self {
            Self::Weeks8 => today.checked_sub(jiff::Span::new().weeks(8)).ok(),
            Self::Months6 => today.checked_sub(jiff::Span::new().months(6)).ok(),
            Self::All => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Weeks8 => "progress-window-8w",
            Self::Months6 => "progress-window-6m",
            Self::All => "progress-window-all",
        }
    }
}

/// Estimated 1RMs over time (kilograms), oldest first.
fn one_rep_maxes(detail: &myos_app::training::ExerciseDetail) -> Vec<(Date, f64)> {
    let mut points: Vec<(Date, f64)> = detail
        .progress
        .iter()
        .filter(|record| record.key.kind == RecordKind::OneRepMax)
        .map(|record| (record.day, record.value as f64 / 1_000.0))
        .collect();
    points.sort_by_key(|(day, _)| *day);
    points
}

/// Change of the latest estimate against the one in force when `window`
/// starts (or its first inside it), as a ratio; `None` when the latest is
/// that same estimate (nothing to compare it with).
#[must_use]
pub fn change_in(points: &[(Date, f64)], window: Window, today: Date) -> Option<f64> {
    let (last_day, last) = points.last()?;
    let first = window.first(today);
    let base = match first {
        Some(first) => points
            .iter()
            .rev()
            .find(|(day, _)| *day <= first)
            .or_else(|| points.iter().find(|(day, _)| *day >= first))?,
        None => points.first()?,
    };
    (base.0 != *last_day && base.1 > 0.0).then(|| last / base.1 - 1.0)
}

/// A signed percent ("+6 %", "−2 %").
fn signed_percent(ratio: f64) -> String {
    let sign = if ratio < 0.0 { "\u{2212}" } else { "+" };
    format!("{sign}{}", crate::format::percent(ratio.abs()))
}

/// One exercise of DB5's list: its best estimate and the change over the
/// window.
#[derive(Clone, PartialEq)]
struct ExerciseRow {
    id: ExerciseId,
    name: String,
    selected: bool,
    window: Window,
    chosen: State<Option<ExerciseId>>,
}

impl Component for ExerciseRow {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let revision = use_revision();
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let target = use_reactive(&self.id);
        let detail = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().exercise(*target.read())
        });
        let today = crate::context::today();
        let (subtitle, change) = match &*detail.read() {
            Read::Ready(detail) => {
                let points = one_rep_maxes(detail);
                let best = detail
                    .best
                    .and_then(|best| myos_core::units::Mass::from_kg(best.kg))
                    .map(|mass| {
                        t!(
                            "progress-row-1rm",
                            value = crate::format::load(units(), mass)
                        )
                    });
                (
                    best,
                    change_in(&points, self.window, today).map(signed_percent),
                )
            }
            Read::Empty(_) | Read::Failed(_) => (None, None),
        };
        let id = self.id;
        let mut chosen = self.chosen;
        let mut row = ui::ListRow::new(self.name.clone())
            .selected(self.selected)
            .on_press(move || chosen.set(Some(id)));
        if let Some(subtitle) = subtitle {
            row = row.subtitle(subtitle);
        }
        if let Some(change) = change {
            row = row.value(change);
        }
        row
    }
}

/// DB5's trend card of the chosen exercise (best, change, the window and
/// the chart), then its records beside the body card.
#[derive(Clone, PartialEq)]
struct DeskTrend {
    id: ExerciseId,
    name: String,
    window: State<Window>,
    body: Element,
}

impl Component for DeskTrend {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let revision = use_revision();
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let target = use_reactive(&self.id);
        let detail = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().exercise(*target.read())
        });
        let today = crate::context::today();
        let mut window = self.window;
        let current = window();
        let detail = match &*detail.read() {
            Read::Ready(detail) => detail.clone(),
            Read::Empty(_) => return rect().into_element(),
            Read::Failed(error) => return failed(error, None),
        };
        let points = one_rep_maxes(&detail);
        let first = current.first(today);
        let shown: Vec<(Date, f64)> = points
            .iter()
            .copied()
            .filter(|(day, _)| first.is_none_or(|first| *day >= first))
            .collect();
        let value = detail
            .best
            .and_then(|best| myos_core::units::Mass::from_kg(best.kg))
            .map(|mass| crate::format::load(units(), mass));
        let change = change_in(&points, current, today);
        let chart = (shown.len() >= 2).then(|| {
            let last = shown.len() - 1;
            let labels = [0, last / 2, last]
                .into_iter()
                .filter_map(|index| {
                    shown
                        .get(index)
                        .map(|(day, _)| (index, crate::format::month_short(*day).into()))
                })
                .collect();
            ui::LineChart::new(
                shown
                    .iter()
                    .filter_map(|(_, kg)| myos_core::units::Mass::from_kg(*kg))
                    .map(|mass| units().mass(mass).value as f32)
                    .collect(),
                common::t("progress-chart"),
            )
            .x_labels(labels)
            .highlights(vec![last])
        });
        let records = super::summary::record_rows(&detail.records, units(), today);
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .child(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                            .child(
                                rect().width(Size::flex(1.)).child(
                                    ui::Text::new(t!(
                                        "progress-desk-title",
                                        exercise = self.name.clone()
                                    ))
                                    .role(ui::TextRole::CardTitle),
                                ),
                            )
                            .child(
                                rect().width(Size::px(300.)).child(
                                    ui::SegmentedControl::new(
                                        Window::ALL
                                            .iter()
                                            .map(|window| common::t(window.label()).into())
                                            .collect(),
                                        Window::ALL
                                            .iter()
                                            .position(|window| *window == current)
                                            .unwrap_or(0),
                                    )
                                    .on_select(
                                        move |index: usize| {
                                            if let Some(chosen) = Window::ALL.get(index) {
                                                window.set(*chosen);
                                            }
                                        },
                                    ),
                                ),
                            ),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .spacing(ui::Space::LG)
                            .child(
                                ui::Text::new(value.unwrap_or_else(|| "\u{2014}".to_owned()))
                                    .role(ui::TextRole::BigNumber),
                            )
                            .maybe_child(change.map(|change| {
                                common::tag(
                                    t!(
                                        "progress-change",
                                        change = signed_percent(change),
                                        window = common::t(current.label())
                                    ),
                                    if change >= 0.0 {
                                        ui::Signal::Positive
                                    } else {
                                        ui::Signal::Neutral
                                    },
                                )
                            })),
                    )
                    .maybe_child(chart)
                    .maybe_child((shown.len() < 2).then(|| {
                        ui::Text::new(common::t("progress-window-few"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted)
                    })),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::LG)
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::Card::new()
                                .width(Size::fill())
                                .child(
                                    ui::Text::new(common::t("progress-records"))
                                        .role(ui::TextRole::CardTitle),
                                )
                                .maybe_child(records),
                        ),
                    )
                    .child(rect().width(Size::flex(1.)).child(self.body.clone())),
            )
            .into_element()
    }
}

/// The strength trend of one exercise on the progress tab.
#[derive(Clone, PartialEq)]
struct ExerciseTrend(ExerciseId);

impl Component for ExerciseTrend {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let revision = use_revision();
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let target = use_reactive(&self.0);
        let detail = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().exercise(*target.read())
        });
        let children = match &*detail.read() {
            Read::Ready(detail) => strength_trend(detail, units()),
            Read::Empty(_) => Vec::new(),
            Read::Failed(error) => vec![failed(error, None)],
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(children)
    }
}

/// 1RM headline, its chart and the current records of an exercise.
pub fn strength_trend(detail: &myos_app::training::ExerciseDetail, units: Units) -> Vec<Element> {
    let mut children = Vec::new();
    let points: Vec<(Date, f32)> = detail
        .progress
        .iter()
        .filter(|record| record.key.kind == RecordKind::OneRepMax)
        .map(|record| {
            let mass = myos_core::units::Mass::from_kg(record.value as f64 / 1_000.0);
            (
                record.day,
                mass.map_or(0.0, |mass| units.mass(mass).value as f32),
            )
        })
        .collect();
    if let Some(best) = detail.best {
        children.push(
            ui::Text::new(common::t("progress-one-rep-max").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
        let value = myos_core::units::Mass::from_kg(best.kg)
            .map_or_else(String::new, |mass| crate::format::load_number(units, mass));
        children.push(
            rect()
                .horizontal()
                .cross_align(Alignment::End)
                .spacing(ui::Space::SM)
                .child(ui::Text::new(value).role(ui::TextRole::BigNumber))
                .child(
                    ui::Text::new(crate::format::mass_label(units))
                        .role(ui::TextRole::Title2)
                        .tone(ui::Tone::Muted),
                )
                .into_element(),
        );
    }
    if points.len() >= 2 {
        let last = points.len() - 1;
        let labels = [0, last / 2, last]
            .into_iter()
            .filter_map(|index| {
                points
                    .get(index)
                    .map(|(day, _)| (index, crate::format::month_short(*day).into()))
            })
            .collect();
        children.push(
            ui::Card::new()
                .padding(0.)
                .child(
                    ui::LineChart::new(
                        points.iter().map(|(_, value)| *value).collect(),
                        common::t("progress-chart"),
                    )
                    .x_labels(labels)
                    .highlights(vec![last]),
                )
                .into_element(),
        );
    }
    let today = crate::context::today();
    if let Some(rows) = super::summary::record_rows(&detail.records, units, today) {
        children.push(ui::SectionHeader::new(common::t("progress-records")).into_element());
        children.push(rows);
    }
    children
}

/// Every logged session, newest first, by week.
#[derive(Clone, PartialEq)]
pub struct History;

impl Component for History {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let today = crate::context::today();
        let history = use_data(move |core| core.training().history(history_span(today)));
        // Grouped by the user's weeks.
        let shell = crate::context::use_shell();
        let top = vec![nav_bar(common::t("history-title")).into_element()];
        let mut children = Vec::new();
        match &*history.read() {
            Read::Ready(sessions) => {
                let mut week: Option<Date> = None;
                for card in sessions {
                    let span = shell.core().week_of(card.day);
                    let first = span.first();
                    if week != Some(first) {
                        week = Some(first);
                        children.push(
                            ui::SectionHeader::new(crate::format::day_span(
                                span.first(),
                                span.last(),
                            ))
                            .into_element(),
                        );
                    }
                    children.push(session_row(card, today));
                }
            }
            Read::Empty(_) => children.push(
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("progress-empty-title"),
                            common::t("progress-empty-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Calendar))
                        .action(
                            common::t("today-first-session"),
                            Some(IconName::Play),
                            move || {
                                nav.write().open(Sheet::Register);
                            },
                        ),
                    )
                    .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        page_with(common::PAGE_WIDTH, top, children)
    }
}

/// One logged session: its sets by exercise, each editable; the session
/// can be deleted.
#[derive(Clone, PartialEq)]
pub struct SessionDetail(pub SessionId, pub Date);

impl Component for SessionDetail {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        let key = use_reactive(&(self.0, self.1));
        let view_shell = shell.clone();
        let view = use_memo(move || {
            let _seen = *revision.read();
            let (session, day) = *key.read();
            view_shell.core().training().session(session, day)
        });
        let settings = use_data(|core| core.settings().view());
        let (units, scale) = match &*settings.read() {
            Read::Ready(view) => (view.units, view.preferences.effort_scale),
            Read::Empty(_) | Read::Failed(_) => (Units::default(), EffortScale::Rir),
        };
        let editing = use_state(|| None::<(SetId, SetRecord, Modality)>);
        use_provide_context(|| EditClose(editing));
        let mut confirm_delete = use_state(|| false);
        let today = crate::context::today();
        let session = self.0;
        let top = vec![nav_bar(crate::format::relative_day_title(self.1, today)).into_element()];
        let mut children = Vec::new();
        match &*view.read() {
            Read::Ready(view) => {
                children.push(
                    ui::Text::new(t!(
                        "session-detail-summary",
                        count = i64::from(view.card.sets)
                    ))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
                );
                children.push(super::summary::feeling(&shell, &view.card));
                for group in &view.groups {
                    children.push(group_card(group, units, move |set_id, set| {
                        let mut editing = editing;
                        editing.set(Some((set_id, set, Modality::Strength)));
                    }));
                }
                children.push(
                    ui::Button::destructive(common::t("session-delete"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .icon(IconName::Trash)
                        .on_press(move || confirm_delete.set(true))
                        .into_element(),
                );
            }
            Read::Empty(_) => children.push(
                ui::EmptyState::new(
                    common::t("session-gone-title"),
                    common::t("session-gone-body"),
                )
                .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        let delete_shell = shell;
        let dialog = confirm_delete().then(|| {
            ui::Dialog::new(
                common::t("session-delete-title"),
                common::t("session-delete-body"),
                common::t("session-delete"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm_delete.set(false);
                match delete_shell.core().training().delete_session(session) {
                    Ok(()) => {
                        delete_shell.haptic(Haptic::Success);
                        nav.write().back();
                    }
                    Err(err) => {
                        log::warn!("cannot delete the session: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || {
                confirm_delete.set(false);
            })
        });
        let sheet = editing.read().clone().map(|(set_id, set, _)| {
            EditSet {
                set_id,
                set,
                units,
                scale,
            }
            .into_element()
        });
        rect()
            .expanded()
            .child(page_with(common::PAGE_WIDTH, top, children))
            .maybe_child(dialog)
            .maybe_child(sheet)
            .into_element()
    }
}

fn group_card(
    group: &ExerciseSets,
    units: Units,
    on_edit: impl Fn(SetId, SetRecord) + Clone + 'static,
) -> Element {
    let mut nav = use_nav();
    let exercise = group.exercise.id;
    let rows: Vec<Element> = group
        .sets
        .iter()
        .enumerate()
        .map(|(index, (set_id, set))| {
            let (set_id, set) = (*set_id, set.clone());
            let edit = on_edit.clone();
            ui::ListRow::new(set_line(&set, units))
                .leading(ui::Leading::Element(
                    ui::Text::new((index + 1).to_string())
                        .role(ui::TextRole::BodyStrong)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                ))
                .trailing(ui::Trailing::Element(
                    ui::Icon::new(IconName::Edit)
                        .color(ui::use_theme().palette.ink_subtle)
                        .into_element(),
                ))
                .on_press(move || edit(set_id, set.clone()))
                .into_element()
        })
        .collect();
    rows.into_iter()
        .fold(
            ui::ListGroup::new().row(
                ui::ListRow::new(
                    group
                        .exercise
                        .name
                        .clone()
                        .unwrap_or_else(|| common::t("exercise-unnamed")),
                )
                .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
                .trailing(ui::Trailing::Chevron)
                .on_press(move || nav.write().push(Route::Exercise(exercise))),
            ),
            ui::ListGroup::row,
        )
        .into_element()
}

/// The sheet that edits one logged set.
#[derive(Clone, PartialEq)]
struct EditSet {
    set_id: SetId,
    set: SetRecord,
    units: Units,
    scale: EffortScale,
}

impl Component for EditSet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let set = self.set.clone();
        let set_id = self.set_id;
        let scale = self.scale;
        let units = self.units;
        let initial = set.clone();
        let mut draft = use_state(move || draft_of(&initial, scale));
        let modality = if set.load.is_some() || set.reps.is_some() {
            Modality::Strength
        } else if set.stroke.is_some() {
            Modality::Swimming
        } else {
            Modality::Cardio
        };
        let current: Draft = *draft.read();
        let close = use_consume::<EditClose>().0;
        let mut close_on_save = close;
        let mut close_on_delete = close;
        let mut close_on_dismiss = close;
        let save_shell = shell.clone();
        let delete_shell = shell;
        let preview = record(set.exercise, modality, &current, scale, set.superset);
        let strength = modality == Modality::Strength;
        let steppers = if strength {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::NumberStepper::new(
                            common::t("live-weight"),
                            current.load.map_or_else(
                                || "0".to_owned(),
                                |load| crate::format::load_number(units, load),
                            ),
                            crate::format::mass_label(units),
                        )
                        .at_min(current.load.is_none())
                        .on_decrement(move || {
                            let now = draft.read().load;
                            draft.write().load = super::live::step_load(units, now, false);
                        })
                        .on_increment(move || {
                            let now = draft.read().load;
                            draft.write().load = super::live::step_load(units, now, true);
                        }),
                    ),
                )
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::NumberStepper::new(
                            common::t("live-reps"),
                            current.reps.to_string(),
                            common::t("live-reps-unit"),
                        )
                        .at_min(current.reps <= 1)
                        .on_decrement(move || {
                            let reps = draft.read().reps;
                            draft.write().reps = reps.saturating_sub(1).max(1);
                        })
                        .on_increment(move || {
                            let reps = draft.read().reps;
                            draft.write().reps = reps.saturating_add(1);
                        }),
                    ),
                )
                .into_element()
        } else {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::NumberStepper::new(
                            common::t("live-time"),
                            (current.seconds / 60).to_string(),
                            common::t("unit-minutes"),
                        )
                        .at_min(current.seconds <= 60)
                        .on_decrement(move || {
                            let seconds = draft.read().seconds;
                            draft.write().seconds = seconds.saturating_sub(60).max(60);
                        })
                        .on_increment(move || {
                            let seconds = draft.read().seconds;
                            draft.write().seconds = seconds.saturating_add(60);
                        }),
                    ),
                )
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::NumberStepper::new(
                            common::t("live-distance"),
                            crate::format::integer(i64::from(current.meters)),
                            common::t("unit-meters"),
                        )
                        .at_min(current.meters <= 25)
                        .on_decrement(move || {
                            let meters = draft.read().meters;
                            draft.write().meters = meters.saturating_sub(25).max(25);
                        })
                        .on_increment(move || {
                            let meters = draft.read().meters;
                            draft.write().meters = meters.saturating_add(25);
                        }),
                    ),
                )
                .into_element()
        };
        let effort = strength.then(|| {
            ui::ScaleSelector::new(
                common::t(if scale == EffortScale::Rir {
                    "live-rir"
                } else {
                    "live-rpe"
                }),
                super::live::effort_options(scale)
                    .into_iter()
                    .map(Into::into)
                    .collect(),
            )
            .selected(current.effort)
            .on_select(move |index: usize| {
                let now = draft.read().effort;
                draft.write().effort = if now == Some(index) {
                    None
                } else {
                    Some(index)
                };
            })
        });
        ui::Sheet::new()
            .title(common::t("edit-set-title"))
            .subtitle(set_line(&preview, units))
            .on_dismiss(move || close_on_dismiss.set(None))
            .child(steppers)
            .maybe_child(effort)
            .footer(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::SM)
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::Button::destructive(common::t("live-delete-set"))
                                .icon(IconName::Trash)
                                .on_press(move || {
                                    if let Err(err) =
                                        delete_shell.core().training().delete_set(set_id)
                                    {
                                        log::warn!("cannot delete the set: {err}");
                                    }
                                    close_on_delete.set(None);
                                }),
                        ),
                    )
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::Button::primary(common::t("live-save-set"))
                                .icon(IconName::Check)
                                .on_press(move || {
                                    let record = record(
                                        set.exercise,
                                        modality,
                                        &draft.read(),
                                        scale,
                                        set.superset,
                                    );
                                    match save_shell.core().training().update_set(set_id, &record) {
                                        Ok(()) => save_shell.haptic(Haptic::Success),
                                        Err(err) => log::warn!("cannot save the set: {err}"),
                                    }
                                    close_on_save.set(None);
                                }),
                        ),
                    ),
            )
            .into_element()
    }
}

/// Closes the edit sheet.
#[derive(Clone, Copy, PartialEq)]
struct EditClose(State<Option<(SetId, SetRecord, Modality)>>);

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn one_estimate_has_no_change() {
        let today = date(2026, 12, 23);
        assert_eq!(change_in(&[(today, 83.3)], Window::Weeks8, today), None);
        assert_eq!(change_in(&[(today, 83.3)], Window::All, today), None);
    }

    #[test]
    fn a_later_estimate_changes_against_the_first() {
        let today = date(2026, 12, 23);
        let points = [(date(2026, 12, 1), 80.0), (today, 88.0)];
        let change = change_in(&points, Window::Weeks8, today).expect("two estimates");
        assert!((change - 0.1).abs() < 1e-9, "{change}");
    }
}
