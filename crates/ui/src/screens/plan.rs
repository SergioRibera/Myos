//! Mi plan (P1, DB6): today's phase, the timeline of phases and events,
//! the phases proposed for an event, and the sheets that add or change a
//! phase and explain a taper.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::plan::{CurrentPhase, EventRow, PhaseRow, PhaseTime, PlanOverview, Proposal};
use myos_core::plan::{
    Event, EventKind, EventPriority, Multiplier, Phase, PhaseId, PhaseKind, proposed_taper_days,
};
use myos_core::ranges::PhaseSource;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::{Route, Sheet};
use crate::platform::Haptic;

/// The plan screen.
#[derive(Clone, PartialEq)]
pub struct PlanScreen;

/// The name of a phase kind.
#[must_use]
pub fn phase_name(kind: PhaseKind) -> String {
    common::t(match kind {
        PhaseKind::Calibration => "plan-phase-calibration",
        PhaseKind::Accumulation => "plan-phase-accumulation",
        PhaseKind::Deload => "plan-phase-deload",
        PhaseKind::Intensification => "plan-phase-intensification",
        PhaseKind::Taper => "plan-phase-taper",
        PhaseKind::Maintenance => "plan-phase-maintenance",
    })
}

/// A share of ordinary volume as a whole percent (`50 %`).
#[must_use]
pub fn volume_percent(volume: Multiplier) -> String {
    crate::format::percent(f64::from(volume.basis_points()) / 10_000.0)
}

/// What a phase does to training, in a few words ("volumen 50 %, mismo
/// peso").
#[must_use]
pub fn phase_effect(kind: PhaseKind, volume: Option<Multiplier>) -> String {
    let percent = volume.map_or_else(String::new, volume_percent);
    match kind {
        PhaseKind::Calibration => common::t("plan-effect-calibration"),
        PhaseKind::Accumulation => t!("plan-effect-accumulation", volume = percent),
        PhaseKind::Deload => t!("plan-effect-deload", volume = percent),
        PhaseKind::Intensification => common::t("plan-effect-intensification"),
        PhaseKind::Taper => t!("plan-effect-taper", volume = percent),
        PhaseKind::Maintenance => common::t("plan-effect-maintenance"),
    }
}

/// How hard the phase goes, for the "Ahora" card.
#[must_use]
pub fn phase_intensity(kind: PhaseKind) -> String {
    common::t(match kind {
        PhaseKind::Calibration => "plan-intensity-calibration",
        PhaseKind::Accumulation => "plan-intensity-accumulation",
        PhaseKind::Deload => "plan-intensity-deload",
        PhaseKind::Intensification => "plan-intensity-intensification",
        PhaseKind::Taper => "plan-intensity-taper",
        PhaseKind::Maintenance => "plan-intensity-maintenance",
    })
}

/// The color a phase is drawn in on the timeline.
#[must_use]
pub const fn phase_color(kind: PhaseKind, palette: &ui::Palette) -> Color {
    match kind {
        PhaseKind::Calibration | PhaseKind::Maintenance => palette.ink_muted,
        PhaseKind::Accumulation => palette.accent,
        PhaseKind::Deload => palette.deficit,
        PhaseKind::Intensification => palette.ink,
        PhaseKind::Taper => palette.excess,
    }
}

/// The name of an event kind.
#[must_use]
pub fn event_kind_name(kind: EventKind) -> String {
    common::t(match kind {
        EventKind::Fight => "plan-event-fight",
        EventKind::Race => "plan-event-race",
        EventKind::Competition => "plan-event-competition",
        EventKind::Match => "plan-event-match",
        EventKind::Test => "plan-event-test",
        EventKind::Travel => "plan-event-travel",
        EventKind::Other => "plan-event-other",
    })
}

/// The name of a priority.
#[must_use]
pub fn priority_name(priority: EventPriority) -> String {
    common::t(match priority {
        EventPriority::High => "plan-priority-high",
        EventPriority::Medium => "plan-priority-medium",
        EventPriority::Low => "plan-priority-low",
    })
}

/// The icon of an event.
#[must_use]
pub const fn event_icon(kind: EventKind) -> IconName {
    match kind {
        EventKind::Fight | EventKind::Race | EventKind::Competition | EventKind::Match => {
            IconName::Trophy
        }
        EventKind::Test | EventKind::Travel | EventKind::Other => IconName::Calendar,
    }
}

/// The days of an event (`20 ene`, `27 – 31 dic`).
#[must_use]
pub fn event_days(event: &Event) -> String {
    if event.last_day() > event.on {
        crate::format::day_span(event.on, event.last_day())
    } else {
        crate::format::day_month(event.on)
    }
}

/// The days and the priority of an event ("20 ene · principal").
#[must_use]
pub fn event_line(event: &Event) -> String {
    t!(
        "plan-event-line",
        days = event_days(event),
        priority = priority_name(event.priority)
    )
}

/// "Acumulación · semana 3 de 4", or the phase alone when it has no end.
#[must_use]
pub fn current_title(current: &CurrentPhase) -> String {
    let name = match current.source {
        PhaseSource::Default => common::t("plan-current-default"),
        PhaseSource::Plan | PhaseSource::Event => phase_name(current.kind),
    };
    match current.weeks {
        Some(weeks) if current.source != PhaseSource::Default => t!(
            "plan-current-week",
            phase = name,
            week = i64::from(current.week.min(weeks)),
            weeks = i64::from(weeks)
        ),
        Some(_) | None => name,
    }
}

/// "Volumen al 100 % · intensidad moderada".
#[must_use]
pub fn current_detail(current: &CurrentPhase) -> String {
    let volume = current.volume.map_or_else(
        || common::t("plan-volume-floor"),
        |volume| t!("plan-volume-at", volume = volume_percent(volume)),
    );
    t!(
        "plan-current-detail",
        volume = volume,
        intensity = phase_intensity(current.kind)
    )
}

/// Part of the phase gone by today, `None` without an end.
fn progress(current: &CurrentPhase, today: Date) -> Option<f32> {
    let days = current.days?;
    let total = (days.last() - days.first()).get_days() + 1;
    let gone = (today - days.first()).get_days() + 1;
    (total > 0).then(|| (gone as f32 / total as f32).clamp(0.0, 1.0))
}

/// The "Ahora" card: today's phase, its week and how far it went.
fn now_card(view: &PlanOverview) -> Element {
    let palette = ui::use_theme().palette;
    let current = &view.current;
    rect()
        .width(Size::fill())
        .padding(ui::Space::XL)
        .spacing(ui::Space::XS)
        .corner_radius(ui::Radius::CARD)
        .background(palette.surface)
        .border(
            Border::new()
                .fill(palette.accent)
                .width(ui::Stroke::REGULAR)
                .alignment(BorderAlignment::Inner),
        )
        .child(
            ui::Text::new(common::t("plan-now").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Accent),
        )
        .child(ui::Text::new(current_title(current)).role(ui::TextRole::Title2))
        .child(
            ui::Text::new(current_detail(current))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .maybe_child(progress(current, view.today).map(|done| {
            rect()
                .width(Size::fill())
                .padding((ui::Space::SM, 0., 0., 0.))
                .child(ui::ProgressBar::new(done))
        }))
        .into_element()
}

/// One entry of the timeline: a phase or an event, by day.
#[derive(Clone)]
enum Entry {
    Phase(PhaseRow),
    Event(EventRow),
}

impl Entry {
    const fn day(&self) -> Date {
        match self {
            Self::Phase(row) => row.phase.starts_on,
            Self::Event(row) => row.event.on,
        }
    }
}

fn entries(view: &PlanOverview) -> Vec<Entry> {
    let mut entries: Vec<Entry> = view
        .phases
        .iter()
        .copied()
        .map(Entry::Phase)
        .chain(view.events.iter().cloned().map(Entry::Event))
        .collect();
    // Events after the phase that starts on their day.
    entries.sort_by_key(|entry| (entry.day(), matches!(entry, Entry::Event(_))));
    entries
}

/// The milestone circle of a timeline row.
fn milestone(color: Color, done: bool, icon: Option<IconName>) -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .width(Size::px(24.))
        .height(Size::px(24.))
        .corner_radius(12.)
        .center()
        .background(if done { palette.line } else { palette.ground })
        .maybe(!done, |circle| {
            circle.border(
                Border::new()
                    .fill(color)
                    .width(ui::Stroke::STRONG)
                    .alignment(BorderAlignment::Inner),
            )
        })
        .maybe_child(done.then(|| {
            ui::Icon::new(IconName::Check)
                .size(16.)
                .color(palette.ink_muted)
        }))
        .maybe_child(icon.map(|icon| ui::Icon::new(icon).size(16.).color(color)))
        .into_element()
}

/// Height of a bar row of the DB6 timeline.
const ROW_HEIGHT: f32 = 30.;
/// Gap between timeline rows.
const ROW_GAP: f32 = 10.;
/// Milestone circle below the top of its block.
const MILESTONE_TOP: f32 = 6.;

/// A row of the timeline: the milestone, the line down to the next one
/// (as long as the block is tall, measured), and the block.
#[derive(Clone)]
struct TimelineRow {
    entry: Entry,
    last: bool,
}

impl PartialEq for TimelineRow {
    fn eq(&self, other: &Self) -> bool {
        self.last == other.last
            && match (&self.entry, &other.entry) {
                (Entry::Phase(a), Entry::Phase(b)) => a == b,
                (Entry::Event(a), Entry::Event(b)) => a == b,
                (Entry::Phase(_), Entry::Event(_)) | (Entry::Event(_), Entry::Phase(_)) => false,
            }
    }
}

impl Component for TimelineRow {
    fn render(&self) -> impl IntoElement {
        timeline_row(&self.entry, self.last)
    }
}

fn timeline_row(entry: &Entry, last: bool) -> Element {
    let palette = ui::use_theme().palette;
    let mut nav = use_nav();
    let mut height = use_state(|| 60.0_f32);
    // Large text: the days go under the name.
    let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    let (color, done, icon, title, detail, days, current, route, phase): (
        Color,
        bool,
        Option<IconName>,
        String,
        String,
        String,
        bool,
        Route,
        Option<PhaseId>,
    ) = match entry {
        Entry::Phase(row) => {
            let id = row.id;
            (
                phase_color(row.phase.kind, palette),
                row.time == PhaseTime::Past,
                None,
                phase_name(row.phase.kind),
                t!(
                    "plan-phase-weeks",
                    weeks = i64::from(row.weeks),
                    effect = phase_effect(row.phase.kind, row.volume)
                ),
                crate::format::day_span(row.phase.starts_on, row.phase.ends_on),
                row.time == PhaseTime::Current,
                Route::Plan,
                Some(id),
            )
        }
        Entry::Event(row) => {
            let id = row.id;
            (
                if row.past {
                    palette.ink_muted
                } else {
                    palette.accent
                },
                row.past,
                (!row.past).then_some(event_icon(row.event.kind)),
                row.event.name.clone(),
                t!(
                    "plan-event-detail",
                    days = event_days(&row.event),
                    kind = event_kind_name(row.event.kind)
                ),
                String::new(),
                false,
                Route::Event(Some(id)),
                None,
            )
        }
    };
    let tone = if done {
        ui::Tone::Muted
    } else {
        ui::Tone::Primary
    };
    rect()
        .width(Size::fill())
        .horizontal()
        .spacing(ui::Space::MD)
        .content(Content::flex())
        .child(
            rect()
                .width(Size::px(24.))
                .padding((MILESTONE_TOP, 0., 0., 0.))
                .cross_align(Alignment::Center)
                .child(milestone(color, done, icon))
                .maybe_child((!last).then(|| {
                    rect()
                        .width(Size::px(2.))
                        .height(Size::px((height() + ROW_GAP - 24. - MILESTONE_TOP).max(0.)))
                        .background(palette.line)
                })),
        )
        .child(
            rect()
                .width(Size::flex(1.))
                .on_sized(move |e: freya::prelude::Event<SizedEventData>| {
                    height.set_if_modified(e.area.height());
                })
                .child(
                    ui::Card::new()
                        .width(Size::fill())
                        .padding((ui::Space::MD, 14.))
                        .spacing(ui::Space::XS)
                        .on_press(move || match phase {
                            Some(id) => nav.write().open(Sheet::Phase(Some(id))),
                            None => nav.write().push(route.clone()),
                        })
                        .maybe(current, ui::Card::outlined)
                        .child(
                            rect()
                                .width(Size::fill())
                                .spacing(ui::Space::XS)
                                .maybe(!stack, |row| {
                                    row.horizontal()
                                        .content(Content::flex())
                                        .spacing(ui::Space::SM)
                                })
                                .child(
                                    rect()
                                        .width(if stack { Size::fill() } else { Size::flex(1.) })
                                        .child(
                                            ui::Text::new(title)
                                                .role(ui::TextRole::BodyStrong)
                                                .tone(tone)
                                                .max_lines(2),
                                        ),
                                )
                                .maybe_child((!days.is_empty()).then(|| {
                                    ui::Text::new(days)
                                        .role(ui::TextRole::Caption)
                                        .tone(ui::Tone::Muted)
                                })),
                        )
                        .child(
                            ui::Text::new(detail)
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                        ),
                ),
        )
        .into_element()
}

/// The title and body of a proposal card.
#[must_use]
pub fn proposal_text(proposal: &Proposal) -> (String, String) {
    let Some(key) = proposal.key_phase() else {
        return (String::new(), String::new());
    };
    let event = proposal.for_event.name.clone();
    if key.kind == PhaseKind::Maintenance {
        return (
            t!("plan-proposal-trip-title", event = event),
            common::t("plan-proposal-trip-body"),
        );
    }
    let days = (key.ends_on - key.starts_on).get_days();
    let weeks = i64::from(days.max(1) + 6) / 7;
    (
        t!("plan-proposal-taper-title", weeks = weeks, event = event),
        t!(
            "plan-proposal-taper-body",
            volume = myos_core::ranges::phase_volume(PhaseKind::Taper)
                .map_or_else(String::new, volume_percent),
            phases = i64::try_from(proposal.phases.len()).unwrap_or(0)
        ),
    )
}

/// A proposal for an event: accept adds its phases, adjust opens the
/// event, why explains the taper.
fn proposal_card(proposal: &Proposal) -> Element {
    let shell = use_shell();
    let mut nav = use_nav();
    let (title, body) = proposal_text(proposal);
    let accepted = proposal.clone();
    let event = proposal.event;
    ui::SuggestionCard::new(title, body)
        .labels(ui::SuggestionLabels {
            tag: common::t("plan-proposal-tag").into(),
            accept: common::t("plan-proposal-accept").into(),
            explain: common::t("plan-proposal-adjust").into(),
            dismiss: common::t("plan-proposal-why").into(),
            undo: common::t("plan-proposal-undo").into(),
        })
        .on_accept(
            move || match shell.core().plan().accept_proposal(&accepted) {
                Ok(_) => shell.haptic(Haptic::Success),
                Err(err) => {
                    log::warn!("cannot add the proposed phases: {err}");
                    shell.haptic(Haptic::Warning);
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            },
        )
        .on_explain(move || nav.write().push(Route::Event(event)))
        .on_dismiss(move || nav.write().open(Sheet::TaperWhy))
        .into_element()
}

/// The empty plan: what a plan is and the way to start one.
fn empty_card() -> Element {
    let mut nav = use_nav();
    ui::Card::new()
        .child(
            ui::EmptyState::new(common::t("plan-empty-title"), common::t("plan-empty-body"))
                .art(ui::EmptyArt::Icon(IconName::Calendar))
                .action(
                    common::t("plan-add-event"),
                    Some(IconName::Calendar),
                    move || {
                        nav.write().push(Route::Event(None));
                    },
                )
                .secondary(common::t("plan-add-phase"), move || {
                    nav.write().open(Sheet::Phase(None));
                }),
        )
        .into_element()
}

fn add_event_button(wide: bool) -> Element {
    let mut nav = use_nav();
    ui::Button::secondary(common::t(if wide {
        "plan-add-event-short"
    } else {
        "plan-add-event"
    }))
    .icon(IconName::Calendar)
    .size(if wide {
        ui::ButtonSize::Medium
    } else {
        ui::ButtonSize::Large
    })
    .on_press(move || nav.write().push(Route::Event(None)))
    .into_element()
}

/// P1: the phone (and tablet) column.
fn column(view: &PlanOverview) -> Vec<Element> {
    let entries = entries(view);
    let mut children = vec![now_card(view)];
    if view.hidden > 0 {
        children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("plan-hidden"),
            )
            .into_element(),
        );
    }
    let count = entries.len();
    children.push(
        rect()
            .width(Size::fill())
            .spacing(ROW_GAP)
            .children(entries.iter().enumerate().map(|(index, entry)| {
                TimelineRow {
                    entry: entry.clone(),
                    last: index + 1 == count,
                }
                .into_element()
            }))
            .into_element(),
    );
    children.extend(view.proposals.iter().map(proposal_card));
    if view.events.iter().all(|row| row.past) {
        children.push(
            ui::Text::new(common::t("plan-no-events"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
    }
    children.push(add_event_button(false));
    children.push(EffortDeload.into_element());
    children
}

/// DB6's "Adelantar descarga" switch: whether sets getting harder at the
/// same weights propose an earlier deload (`Preferences::effort_deload`,
/// synced).
#[derive(Clone, PartialEq)]
struct EffortDeload;

impl Component for EffortDeload {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let on = use_data(|core| {
            core.settings()
                .view()
                .data()
                .is_none_or(|view| view.preferences.effort_deload)
        });
        let palette = ui::use_theme().palette;
        rect()
            .width(Size::fill())
            .padding((ui::Space::SM + 2., 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(ui::Space::MD)
            .corner_radius(ui::Radius::ROW)
            .border(
                Border::new()
                    .fill(palette.line)
                    .width(1.)
                    .alignment(BorderAlignment::Inner),
            )
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(ui::Space::XS)
                    .child(
                        ui::Text::new(common::t("plan-effort-deload"))
                            .role(ui::TextRole::BodyStrong),
                    )
                    .child(
                        ui::Text::new(common::t("plan-effort-deload-detail"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Muted),
                    ),
            )
            .child(ui::Switch::new(on()).on_toggle(move || {
                // Read when pressed: the handler outlives the render.
                super::settings_general::change_preferences(&shell, |preferences| {
                    preferences.effort_deload = !preferences.effort_deload;
                });
            }))
            .into_element()
    }
}

/// The span the DB6 timeline covers: from two weeks before today (or the
/// first phase shown) to a week after the last phase or event, whole weeks
/// of the user's (from `start`).
fn timeline_span(view: &PlanOverview, start: jiff::civil::Weekday) -> (Date, Date) {
    let back = view
        .today
        .checked_sub(jiff::Span::new().weeks(2))
        .unwrap_or(view.today);
    let first = view
        .phases
        .iter()
        .map(|row| row.phase.starts_on)
        .filter(|day| *day >= back)
        .chain(std::iter::once(back))
        .min()
        .unwrap_or(back);
    let last = view
        .phases
        .iter()
        .map(|row| row.phase.ends_on)
        .chain(view.events.iter().map(|row| row.event.last_day()))
        .chain(std::iter::once(view.today))
        .max()
        .unwrap_or(view.today);
    let first = myos_core::volume::DaySpan::week_of(first, start).first();
    let last = last.checked_add(jiff::Span::new().weeks(1)).unwrap_or(last);
    let last = myos_core::volume::DaySpan::week_of(last, start).last();
    (first, last)
}

/// DB6: the phases as bars over the weeks, the events as flags, the
/// planned volume as a dashed step line and today's mark.
fn gantt(view: &PlanOverview, start: jiff::civil::Weekday) -> Element {
    let palette = ui::use_theme().palette;
    let (first, last) = timeline_span(view, start);
    let total = f32::from(i16::try_from((last - first).get_days() + 1).unwrap_or(i16::MAX));
    let at = |day: Date| {
        let offset = f32::from(i16::try_from((day - first).get_days()).unwrap_or(0));
        (offset / total * 100.0).clamp(0.0, 100.0)
    };
    let mut weeks = Vec::new();
    let mut week = first;
    while week <= last {
        weeks.push(week);
        match week.checked_add(jiff::Span::new().weeks(1)) {
            Ok(next) => week = next,
            Err(_) => break,
        }
    }
    let header = rect()
        .width(Size::fill())
        .horizontal()
        .children(weeks.iter().map(|week_first| {
            let this_week =
                myos_core::volume::DaySpan::week_of(*week_first, start).contains(view.today);
            rect()
                .width(Size::percent(100.0 / weeks.len().max(1) as f32))
                .center()
                .child(
                    ui::Text::new(if week_first.day() <= 7 {
                        crate::format::day_month(*week_first)
                    } else {
                        crate::format::integer(i64::from(week_first.day()))
                    })
                    .role(ui::TextRole::Caption)
                    .tone(if this_week {
                        ui::Tone::Primary
                    } else {
                        ui::Tone::Muted
                    }),
                )
                .into_element()
        }));
    let bar = |left: f32, width: f32, color: Color, text: String, filled: bool| {
        let width = width.max(1.5);
        let inside = width >= 14.0;
        // Near the right edge a label outside the bar goes before it.
        let label_before = !inside && left + width > 70.0;
        let pill = rect()
            .width(Size::percent(width))
            .height(Size::px(28.))
            .corner_radius(14.)
            .padding((0., ui::Space::MD))
            .main_align(Alignment::Center)
            // DB6: every phase tinted with its color, the current one
            // stronger.
            .background(color.with_a(if filled { 72 } else { 40 }))
            .border(
                Border::new()
                    .fill(color)
                    .width(if filled {
                        ui::Stroke::STRONG
                    } else {
                        ui::Stroke::REGULAR
                    })
                    .alignment(BorderAlignment::Inner),
            )
            .maybe_child(inside.then(|| {
                ui::Text::new(text.clone())
                    .role(ui::TextRole::Caption)
                    .max_lines(1)
            }));
        let outside = || {
            rect().padding((0., ui::Space::SM)).child(
                ui::Text::new(text.clone())
                    .role(ui::TextRole::Caption)
                    .max_lines(1),
            )
        };
        if label_before {
            return rect()
                .width(Size::fill())
                .height(Size::px(ROW_HEIGHT))
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .main_align(Alignment::End)
                        .horizontal()
                        .child(outside()),
                )
                .child(pill)
                .child(rect().width(Size::percent((100.0 - left - width).max(0.0))))
                .into_element();
        }
        rect()
            .width(Size::fill())
            .height(Size::px(ROW_HEIGHT))
            .horizontal()
            .cross_align(Alignment::Center)
            .child(rect().width(Size::percent(left)))
            .child(pill)
            .maybe_child((!inside).then(outside))
            .into_element()
    };
    let mut rows: Vec<Element> = Vec::new();
    for row in &view.phases {
        let left = at(row.phase.starts_on.max(first));
        let right = at(row.phase.ends_on.min(last)) + 100.0 / total;
        let text = match row.phase.kind {
            PhaseKind::Calibration | PhaseKind::Intensification | PhaseKind::Maintenance => {
                t!(
                    "plan-bar",
                    phase = phase_name(row.phase.kind),
                    effect = phase_effect(row.phase.kind, row.volume)
                )
            }
            PhaseKind::Accumulation | PhaseKind::Deload | PhaseKind::Taper => t!(
                "plan-bar",
                phase = phase_name(row.phase.kind),
                effect = row.volume.map_or_else(String::new, |volume| t!(
                    "plan-volume-short",
                    volume = volume_percent(volume)
                ))
            ),
        };
        rows.push(bar(
            left,
            (right - left).max(0.0),
            phase_color(row.phase.kind, palette),
            text,
            row.time == PhaseTime::Current,
        ));
    }
    for row in view
        .events
        .iter()
        .filter(|row| row.event.last_day() >= first)
    {
        let left = at(row.event.on.max(first));
        let right = at(row.event.last_day().min(last)) + 100.0 / total;
        rows.push(bar(
            left,
            (right - left).max(4.0),
            if row.past {
                palette.ink_muted
            } else {
                palette.accent
            },
            t!(
                "plan-bar",
                phase = row.event.name.clone(),
                effect = event_days(&row.event)
            ),
            false,
        ));
    }
    // Planned volume: one dash per week at the height of its share.
    let line_height = 60.0_f32;
    let volume_line = rect()
        .width(Size::fill())
        .height(Size::px(line_height))
        .child(
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .child(
                    ui::Text::new(common::t("plan-volume-planned"))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted),
                ),
        )
        .child(
            rect()
                .width(Size::fill())
                .height(Size::fill())
                .padding((16., 0., 0., 0.))
                .horizontal()
                .children(weeks.iter().map(|week_first| {
                    let phase = view
                        .phases
                        .iter()
                        .filter(|row| {
                            row.phase.starts_on <= *week_first && *week_first <= row.phase.ends_on
                        })
                        .max_by_key(|row| row.phase.starts_on);
                    let share = phase
                        .and_then(|row| row.volume)
                        .map_or(1.0, |volume| f32::from(volume.basis_points()) / 10_000.0)
                        .clamp(0.0, 1.2);
                    rect()
                        .width(Size::percent(100.0 / weeks.len().max(1) as f32))
                        .height(Size::fill())
                        .padding(((1.0 - share / 1.2) * (line_height - 20.0), 2., 0., 2.))
                        .child(
                            rect()
                                .width(Size::fill())
                                .height(Size::px(2.))
                                .background(palette.ink_muted),
                        )
                        .into_element()
                })),
        );
    let today_at = at(view.today);
    // The rows and the volume line have a known height, so today's mark
    // (absolute over them) spans exactly them.
    let chart_height = (ROW_HEIGHT + ui::Space::XS).mul_add(rows.len() as f32, line_height);
    let marker = rect()
        .position(Position::new_absolute())
        .width(Size::percent(100.))
        .height(Size::percent(100.))
        .horizontal()
        .child(rect().width(Size::percent(today_at)))
        .child(
            rect()
                .width(Size::px(2.))
                .height(Size::fill())
                .background(palette.ink.with_a(160)),
        );
    ui::Card::new()
        .width(Size::fill())
        .child(header)
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(chart_height))
                .spacing(ui::Space::XS)
                .child(marker)
                .children(rows)
                .child(volume_line),
        )
        .child(
            // DB6's "hoy" chip at the foot of today's line.
            rect()
                .width(Size::fill())
                .horizontal()
                .child(rect().width(Size::percent(today_at)))
                .child(
                    rect()
                        .padding((3., ui::Space::MD))
                        .corner_radius(11.)
                        .background(palette.ink)
                        .a11y_role(AccessibilityRole::Label)
                        .child(
                            label()
                                .text(common::t("plan-today-chip"))
                                .font_size(11.)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .color(palette.ground),
                        ),
                ),
        )
        .into_element()
}

/// A row of the DB6 "Ahora" card.
fn fact(name: String, value: String) -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .width(Size::fill())
        .padding((ui::Space::MD, 14.))
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::Center)
        .spacing(ui::Space::SM)
        .corner_radius(ui::Radius::ROW)
        .background(palette.ground)
        .child(
            rect().width(Size::flex(1.)).child(
                ui::Text::new(name)
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            ),
        )
        .child(ui::Text::new(value).role(ui::TextRole::BodyStrong))
        .into_element()
}

fn ranges_fact(kind: PhaseKind, volume: Option<Multiplier>) -> String {
    match kind {
        PhaseKind::Calibration => common::t("plan-ranges-paused"),
        PhaseKind::Accumulation => common::t("plan-ranges-normal"),
        PhaseKind::Maintenance => common::t("plan-ranges-floor"),
        PhaseKind::Intensification | PhaseKind::Deload | PhaseKind::Taper => t!(
            "plan-ranges-scaled",
            volume = volume.map_or_else(String::new, volume_percent)
        ),
    }
}

fn alerts_fact(kind: PhaseKind) -> String {
    common::t(match kind {
        PhaseKind::Calibration => "plan-alerts-paused",
        PhaseKind::Accumulation | PhaseKind::Intensification => "plan-alerts-on",
        PhaseKind::Deload | PhaseKind::Taper => "plan-alerts-excess",
        PhaseKind::Maintenance => "plan-alerts-floor",
    })
}

/// The DB6 "Ahora" card: today's phase in facts and the next one.
fn now_facts(view: &PlanOverview) -> Element {
    let current = &view.current;
    let volume = current.volume.map_or_else(
        || common::t("plan-volume-floor"),
        |volume| t!("plan-volume-of-ranges", volume = volume_percent(volume)),
    );
    let next = view.next.map(|row| {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::XS)
            .child(
                ui::Text::new(
                    t!(
                        "plan-next",
                        phase = phase_name(row.phase.kind),
                        days = crate::format::day_span(row.phase.starts_on, row.phase.ends_on)
                    )
                    .to_uppercase(),
                )
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Deficit),
            )
            .child(
                ui::Text::new(phase_explanation(row.phase.kind, row.volume))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
    });
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::Text::new(common::t("plan-now").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Accent),
        )
        .child(ui::Text::new(current_title(current)).role(ui::TextRole::Title2))
        .child(fact(common::t("plan-fact-volume"), volume))
        .child(fact(
            common::t("plan-fact-intensity"),
            phase_intensity(current.kind),
        ))
        .child(fact(
            common::t("plan-fact-ranges"),
            ranges_fact(current.kind, current.volume),
        ))
        .child(fact(
            common::t("plan-fact-alerts"),
            alerts_fact(current.kind),
        ))
        .maybe_child(next)
        .child(EffortDeload)
        .into_element()
}

/// What a phase means for the map and the alerts, in a sentence.
#[must_use]
pub fn phase_explanation(kind: PhaseKind, volume: Option<Multiplier>) -> String {
    let percent = volume.map_or_else(String::new, volume_percent);
    match kind {
        PhaseKind::Calibration => common::t("plan-explain-calibration"),
        PhaseKind::Accumulation => common::t("plan-explain-accumulation"),
        PhaseKind::Deload => t!("plan-explain-deload", volume = percent),
        PhaseKind::Intensification => t!("plan-explain-intensification", volume = percent),
        PhaseKind::Taper => t!("plan-explain-taper", volume = percent),
        PhaseKind::Maintenance => common::t("plan-explain-maintenance"),
    }
}

/// The DB6 events card.
fn events_card(view: &PlanOverview) -> Element {
    let mut nav = use_nav();
    let mut list = ui::ListGroup::new();
    let upcoming: Vec<&EventRow> = view.events.iter().filter(|row| !row.past).collect();
    for row in &upcoming {
        let id = row.id;
        list = list.row(
            ui::ListRow::new(row.event.name.clone())
                .subtitle(event_line(&row.event))
                .leading(ui::Leading::Icon(event_icon(row.event.kind)))
                .trailing(ui::Trailing::Chevron)
                .on_press(move || nav.write().push(Route::Event(Some(id)))),
        );
    }
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("plan-events")).role(ui::TextRole::CardTitle))
        .maybe_child((!upcoming.is_empty()).then_some(list))
        .maybe_child(upcoming.is_empty().then(|| {
            ui::Text::new(common::t("plan-no-events"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
        }))
        .children(view.proposals.iter().map(proposal_card))
        .into_element()
}

/// DB6: the header, the timeline, today's facts beside the events.
fn desk(view: &PlanOverview) -> (Vec<Element>, Vec<Element>) {
    let subtitle = view.target.as_ref().map_or_else(
        || common::t("plan-subtitle-none"),
        |row| {
            t!(
                "plan-subtitle",
                event = row.event.name.clone(),
                day = crate::format::day_month(row.event.on)
            )
        },
    );
    let top = vec![
        ui::LargeTitle::new(common::t("plan-title"))
            .subtitle(subtitle)
            .trailing(add_event_button(true))
            .into_element(),
    ];
    let mut children = Vec::new();
    if view.hidden > 0 {
        children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("plan-hidden"),
            )
            .into_element(),
        );
    }
    children.push(gantt(
        view,
        crate::context::use_shell()
            .core()
            .week_start()
            .unwrap_or(jiff::civil::Weekday::Monday),
    ));
    children.push(
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::XXL)
            .child(rect().width(Size::flex(1.)).child(now_facts(view)))
            .child(rect().width(Size::flex(1.)).child(events_card(view)))
            .into_element(),
    );
    (top, children)
}

impl Component for PlanScreen {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let overview = use_data(|core| core.plan().overview());
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let bar = nav_bar(common::t("plan-title"))
            .trailing(
                ui::IconButton::new(IconName::Settings, common::t("plan-actions"))
                    .on_press(move || nav.write().open(Sheet::PlanActions)),
            )
            .into_element();
        let read = overview.read().clone();
        match &read {
            Read::Ready(view) if wide => {
                let (top, children) = desk(view);
                page_with(common::GRID_WIDTH, top, children)
            }
            Read::Ready(view) => page_with(common::PAGE_WIDTH, vec![bar], column(view)),
            Read::Empty(_) => page_with(
                common::PAGE_WIDTH,
                vec![bar],
                vec![empty_card(), EffortDeload.into_element()],
            ),
            Read::Failed(error) => {
                page_with(common::PAGE_WIDTH, vec![bar], vec![failed(error, None)])
            }
        }
    }
}

/// Add a phase or an event; skip the calibration in force.
#[derive(Clone, PartialEq)]
pub struct PlanActions;

impl Component for PlanActions {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let calibrating = use_data(|core| {
            core.plan()
                .overview()
                .data()
                .is_some_and(|view| view.current.kind == PhaseKind::Calibration)
        });
        let mut list = ui::ListGroup::new()
            .row(
                ui::ListRow::new(common::t("plan-add-phase"))
                    .leading(ui::Leading::Icon(IconName::Plus))
                    .on_press(move || nav.write().open(Sheet::Phase(None))),
            )
            .row(
                ui::ListRow::new(common::t("plan-add-event"))
                    .leading(ui::Leading::Icon(IconName::Calendar))
                    .on_press(move || {
                        let mut nav = nav.write();
                        nav.close();
                        nav.push(Route::Event(None));
                    }),
            );
        if calibrating() {
            list = list.row(
                ui::ListRow::new(common::t("calibration-skip"))
                    .leading(ui::Leading::Icon(IconName::Close))
                    .on_press(move || {
                        skip_calibration(&shell);
                        nav.write().close();
                    }),
            );
        }
        ui::Sheet::new()
            .title(common::t("plan-actions"))
            .on_dismiss(move || nav.write().close())
            .child(list)
            .into_element()
    }
}

/// End the calibration phase in force.
pub fn skip_calibration(shell: &crate::context::Shell) {
    match shell.core().plan().skip_calibration() {
        Ok(()) => shell.haptic(Haptic::Success),
        Err(err) => {
            log::warn!("cannot skip the calibration: {err}");
            shell.haptic(Haptic::Warning);
            common::toast(crate::messages::error_text(&err.user_error()));
        }
    }
}

/// Phase kinds a user picks, in plan order.
const KINDS: [PhaseKind; 6] = [
    PhaseKind::Calibration,
    PhaseKind::Accumulation,
    PhaseKind::Intensification,
    PhaseKind::Deload,
    PhaseKind::Taper,
    PhaseKind::Maintenance,
];

/// Which date of a phase the calendar changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Editing {
    Start,
    End,
}

/// Add or change a phase: kind, first and last day, volume; delete.
#[derive(Clone, PartialEq)]
pub struct PhaseSheet(pub Option<PhaseId>);

impl Component for PhaseSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let id = self.0;
        let stored = use_data(move |core| id.map(|id| core.plan().phase(id)));
        let today = crate::context::today();
        let initial = match &*stored.read() {
            Some(Read::Ready(phase)) => Some(*phase),
            _ => None,
        };
        let mut draft = use_state(move || {
            initial.unwrap_or_else(|| Phase {
                starts_on: today,
                ends_on: today
                    .checked_add(jiff::Span::new().days(27))
                    .unwrap_or(today),
                kind: PhaseKind::Accumulation,
                volume: Multiplier::NEUTRAL,
                intensity: Multiplier::NEUTRAL,
            })
        });
        let mut editing = use_state(|| None::<Editing>);
        let mut confirm_delete = use_state(|| false);
        if matches!(&*stored.read(), Some(Read::Failed(_) | Read::Empty(_))) {
            return ui::Sheet::new()
                .title(common::t("plan-phase-title"))
                .on_dismiss(move || nav.write().close())
                .child(
                    ui::Text::new(common::t("plan-phase-gone"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .into_element();
        }
        let phase = draft();
        let invalid = phase.ends_on < phase.starts_on;
        let kinds = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(ui::Space::SM))
            .spacing(ui::Space::SM)
            .children(KINDS.iter().map(|kind| {
                let kind = *kind;
                ui::Chip::new(phase_name(kind))
                    .selected(phase.kind == kind)
                    .on_press(move || draft.write().kind = kind)
                    .into_element()
            }));
        let picker = editing().and_then(|which| {
            let selected = match which {
                Editing::Start => phase.starts_on,
                Editing::End => phase.ends_on,
            };
            let picker =
                ui::DatePicker::new(crate::format::cldr(selected), crate::format::cldr(today)?)
                    .first_day(crate::format::calendar_first_day());
            Some(picker.on_select(move |picked: istmo_i18n::Date| {
                let Some(day) = crate::format::civil(picked) else {
                    return;
                };
                let mut phase = draft.write();
                match which {
                    Editing::Start => {
                        let length = phase.ends_on - phase.starts_on;
                        phase.starts_on = day;
                        phase.ends_on = day.checked_add(length).unwrap_or(day);
                    }
                    Editing::End => phase.ends_on = day,
                }
                editing.set(None);
            }))
        });
        let volume = phase.volume.basis_points();
        let save_shell = shell.clone();
        let save = move || {
            let phase = draft();
            let result = match id {
                Some(id) => save_shell.core().plan().update_phase(id, phase),
                None => save_shell.core().plan().add_phase(phase).map(drop),
            };
            match result {
                Ok(()) => {
                    save_shell.haptic(Haptic::Success);
                    nav.write().close();
                }
                Err(err) => {
                    log::warn!("cannot save the phase: {err}");
                    save_shell.haptic(Haptic::Warning);
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        let delete_shell = shell;
        let dialog = (confirm_delete() && id.is_some()).then(|| {
            ui::Dialog::new(
                common::t("plan-phase-delete-title"),
                t!("plan-phase-delete-body", phase = phase_name(phase.kind)),
                common::t("plan-delete"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm_delete.set(false);
                let Some(id) = id else {
                    return;
                };
                match delete_shell.core().plan().delete_phase(id) {
                    Ok(()) => {
                        delete_shell.haptic(Haptic::Success);
                        nav.write().close();
                    }
                    Err(err) => {
                        log::warn!("cannot delete the phase: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || {
                confirm_delete.set(false);
            })
        });
        let mut footer = rect().width(Size::fill()).spacing(ui::Space::SM).child(
            ui::Button::primary(common::t("action-save"))
                .size(ui::ButtonSize::Large)
                .enabled(!invalid)
                .expanded()
                .on_press(save),
        );
        if id.is_some() {
            footer = footer.child(
                ui::Button::plain(common::t("plan-phase-delete"))
                    .size(ui::ButtonSize::Small)
                    .on_press(move || confirm_delete.set(true)),
            );
        }
        rect()
            .expanded()
            .child(
                ui::Sheet::new()
                    .title(common::t(if id.is_some() {
                        "plan-phase-title"
                    } else {
                        "plan-phase-new"
                    }))
                    .subtitle(phase_explanation(
                        phase.kind,
                        myos_core::ranges::phase_volume(phase.kind),
                    ))
                    .on_dismiss(move || nav.write().close())
                    .child(
                        rect()
                            .width(Size::fill())
                            .spacing(ui::Space::LG)
                            .child(
                                ui::Text::new(common::t("plan-phase-kind").to_uppercase())
                                    .role(ui::TextRole::Tag)
                                    .tone(ui::Tone::Muted),
                            )
                            .child(kinds)
                            .child(
                                ui::PickerField::new(
                                    IconName::Calendar,
                                    t!(
                                        "plan-phase-from",
                                        day = crate::format::day_month(phase.starts_on)
                                    ),
                                )
                                .on_press(move || editing.set(Some(Editing::Start))),
                            )
                            .child(
                                ui::PickerField::new(
                                    IconName::Calendar,
                                    t!(
                                        "plan-phase-to",
                                        day = crate::format::day_month(phase.ends_on)
                                    ),
                                )
                                .hint(t!(
                                    "plan-phase-length",
                                    weeks = i64::from(
                                        ((phase.ends_on - phase.starts_on).get_days().max(0) + 7)
                                            / 7
                                    )
                                ))
                                .on_press(move || editing.set(Some(Editing::End))),
                            )
                            .maybe_child(picker)
                            .maybe_child(invalid.then(|| {
                                ui::Text::new(common::t("plan-phase-ends-before"))
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Excess)
                            }))
                            .child(
                                ui::NumberStepper::new(
                                    common::t("plan-phase-volume"),
                                    volume_percent(phase.volume),
                                    String::new(),
                                )
                                .at_min(volume <= 5_000)
                                .at_max(volume >= 15_000)
                                .on_decrement(move || {
                                    let next = draft().volume.basis_points().saturating_sub(500);
                                    if let Some(volume) =
                                        Multiplier::from_basis_points(next.max(5_000))
                                    {
                                        draft.write().volume = volume;
                                    }
                                })
                                .on_increment(move || {
                                    let next = draft().volume.basis_points().saturating_add(500);
                                    if let Some(volume) =
                                        Multiplier::from_basis_points(next.min(15_000))
                                    {
                                        draft.write().volume = volume;
                                    }
                                }),
                            ),
                    )
                    .footer(footer),
            )
            .maybe_child(dialog)
            .into_element()
    }
}

/// Why a taper before an event, with its source.
#[derive(Clone, PartialEq)]
pub struct TaperWhy;

impl Component for TaperWhy {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let high = proposed_taper_days(EventPriority::High);
        let medium = proposed_taper_days(EventPriority::Medium);
        ui::Sheet::new()
            .title(common::t("plan-why-title"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .child(
                        ui::Text::new(t!("plan-why-body", high = high, medium = medium))
                            .role(ui::TextRole::Body),
                    )
                    .child(
                        ui::Text::new(common::t("plan-why-trip"))
                            .role(ui::TextRole::Body)
                            .tone(ui::Tone::Muted),
                    )
                    .child(
                        ui::Text::new(common::t("plan-why-source"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Subtle),
                    ),
            )
            .into_element()
    }
}

/// The phase's message id prefix is used in tests: every kind has a name.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_sort_after_the_phase_starting_their_day() {
        let day = jiff::civil::date(2026, 11, 18);
        let view = PlanOverview {
            today: day,
            phases: vec![PhaseRow {
                id: PhaseId::generate(),
                phase: Phase {
                    starts_on: day,
                    ends_on: day,
                    kind: PhaseKind::Taper,
                    volume: Multiplier::NEUTRAL,
                    intensity: Multiplier::NEUTRAL,
                },
                volume: None,
                weeks: 1,
                time: PhaseTime::Current,
            }],
            events: vec![EventRow {
                id: myos_core::plan::EventId::generate(),
                event: Event {
                    on: day,
                    ends_on: None,
                    kind: EventKind::Fight,
                    priority: EventPriority::High,
                    name: "Pelea".into(),
                },
                days_until: 0,
                past: false,
            }],
            current: CurrentPhase {
                kind: PhaseKind::Taper,
                source: PhaseSource::Plan,
                id: None,
                days: None,
                week: 1,
                weeks: None,
                volume: None,
            },
            next: None,
            target: None,
            proposals: Vec::new(),
            hidden: 0,
        };
        let order = entries(&view);
        assert!(matches!(
            order.as_slice(),
            [Entry::Phase(_), Entry::Event(_)]
        ));
        let (first, last) = timeline_span(&view, jiff::civil::Weekday::Monday);
        assert_eq!(first.weekday(), jiff::civil::Weekday::Monday);
        assert_eq!(last.weekday(), jiff::civil::Weekday::Sunday);
        let (first, last) = timeline_span(&view, jiff::civil::Weekday::Sunday);
        assert_eq!(first.weekday(), jiff::civil::Weekday::Sunday);
        assert_eq!(last.weekday(), jiff::civil::Weekday::Saturday);
    }
}
