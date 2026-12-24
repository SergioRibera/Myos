//! What Hoy leads with besides the ordinary week (`TodayFocus`).
//!
//! The calibration week and today's tests (P3), a week of reduced volume
//! with today's sets (P5), the day of a professional's routine (P6), and
//! the check-in's sheet.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::plan::{CalibrationWeek, DayItem, DayPlan, ReducedWeek};
use myos_core::plan::{CalibrationProtocol, PhaseKind};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::plan::volume_percent;
use crate::context::use_nav;
use crate::nav::{LibraryPurpose, Route};

/// `4 × 6–8`, `2 × 8 (antes 3)`.
#[must_use]
pub fn item_target(item: &DayItem) -> String {
    let target = match item.reps {
        Some((min, max)) if min != max => t!(
            "starter-sets-reps",
            sets = i64::from(item.sets),
            min = i64::from(min),
            max = i64::from(max)
        ),
        Some((reps, _)) => t!(
            "starter-sets-reps-fixed",
            sets = i64::from(item.sets),
            reps = i64::from(reps)
        ),
        None => t!("sets-count", count = i64::from(item.sets)),
    };
    match item.full_sets {
        Some(full) => t!("today-reduced-was", target = target, sets = i64::from(full)),
        None => target,
    }
}

/// The overline of a calibration or reduced week (blue, like the board).
fn overline(text: &str) -> Element {
    ui::Text::new(text.to_uppercase())
        .role(ui::TextRole::Tag)
        .tone(ui::Tone::Deficit)
        .into_element()
}

/// A count tile of the calibration card ("Fuerza · 3 de 6").
fn tile(name: String, value: String) -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .width(Size::flex(1.))
        .padding((ui::Space::SM, ui::Space::MD))
        .spacing(2.)
        .corner_radius(14.)
        .background(palette.ground)
        .child(
            ui::Text::new(name)
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted)
                .max_lines(1),
        )
        .child(ui::Text::new(value).role(ui::TextRole::BodyStrong))
        .into_element()
}

/// P3: the calibration card and today's tests.
#[must_use]
pub fn calibration(week: &CalibrationWeek) -> Vec<Element> {
    let mut nav = use_nav();
    let count = |protocol: CalibrationProtocol| {
        let of: Vec<_> = week
            .tests
            .iter()
            .filter(|test| test.protocol == protocol)
            .collect();
        (
            of.iter().filter(|test| test.done_on.is_some()).count(),
            of.len(),
        )
    };
    let mut tiles = Vec::new();
    for (protocol, id) in [
        (
            CalibrationProtocol::WorkingLoad,
            "today-calibration-strength",
        ),
        (
            CalibrationProtocol::RepsTest,
            "today-calibration-bodyweight",
        ),
    ] {
        let (done, total) = count(protocol);
        if total > 0 {
            tiles.push(tile(
                common::t(id),
                t!(
                    "today-calibration-count",
                    done = i64::try_from(done).unwrap_or(0),
                    total = i64::try_from(total).unwrap_or(0)
                ),
            ));
        }
    }
    let weeks = week.weeks;
    let card = ui::Card::new()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(overline(&t!(
            "today-calibration-week",
            week = i64::from(week.week.min(weeks)),
            weeks = i64::from(weeks)
        )))
        .child(ui::Text::new(common::t("today-calibration-title")).role(ui::TextRole::Title2))
        .child(
            ui::Text::new(t!("today-calibration-body", weeks = i64::from(weeks)))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .maybe_child((!tiles.is_empty()).then(|| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::SM)
                .children(tiles)
        }))
        .into_element();
    let pending: Vec<_> = week
        .today
        .iter()
        .filter(|test| test.done_on.is_none())
        .collect();
    let palette = ui::use_theme().palette;
    let tests = if week.tests.is_empty() {
        ui::Card::new()
            .width(Size::fill())
            .child(
                ui::EmptyState::new(
                    common::t("today-calibration-none-title"),
                    common::t("today-calibration-none-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Calibration))
                .action(
                    common::t("today-calibration-pick"),
                    Some(IconName::Search),
                    move || {
                        nav.write().push(Route::Library(LibraryPurpose::Calibrate));
                    },
                ),
            )
            .into_element()
    } else if pending.is_empty() {
        ui::Card::new()
            .width(Size::fill())
            .child(
                ui::Text::new(common::t("today-calibration-tag").to_uppercase())
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Accent),
            )
            .child(
                ui::Text::new(common::t("today-calibration-done-title")).role(ui::TextRole::Title2),
            )
            .child(
                ui::Text::new(common::t("today-calibration-done-body"))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
            .into_element()
    } else {
        ui::Card::new()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(
                ui::Text::new(common::t("today-calibration-tag").to_uppercase())
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Accent),
            )
            .child(
                ui::Text::new(common::t("today-calibration-test-title")).role(ui::TextRole::Title2),
            )
            .child(
                ui::Text::new(t!(
                    "today-calibration-test-body",
                    count = i64::try_from(pending.len()).unwrap_or(0)
                ))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
            )
            .children(pending.iter().map(|test| {
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::MD)
                    .child(
                        rect()
                            .width(Size::px(6.))
                            .height(Size::px(6.))
                            .corner_radius(3.)
                            .background(palette.accent),
                    )
                    .child(
                        ui::Text::new(
                            test.exercise
                                .name
                                .clone()
                                .unwrap_or_else(|| common::t("exercise-unnamed")),
                        )
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                    )
                    .into_element()
            }))
            .into_element()
    };
    vec![card, tests]
}

/// The exercise of the next test to run today.
#[must_use]
pub fn next_test(week: &CalibrationWeek) -> Option<myos_core::exercise::ExerciseId> {
    week.today
        .iter()
        .find(|test| test.done_on.is_none())
        .map(|test| test.exercise.id)
}

/// A 32 px body map with the prime movers lit (P6's rows).
fn small_thumbnail(muscles: &[myos_core::muscle::Muscle]) -> Element {
    let palette = ui::use_theme().palette;
    let state: ui::MuscleMapState = muscles
        .iter()
        .take(4)
        .map(|muscle| {
            (
                common::region(*muscle),
                ui::RegionState::Custom(palette.accent),
            )
        })
        .collect();
    let back = muscles
        .first()
        .is_some_and(|muscle| super::muscle::best_view(*muscle) == ui::BodyView::Back);
    rect()
        .width(Size::px(32.))
        .height(Size::px(32.))
        .corner_radius(14.)
        .background(palette.ground)
        .center()
        .child(
            ui::MuscleMap::new(if back {
                ui::BodyView::Back
            } else {
                ui::BodyView::Front
            })
            .state(state)
            .width(Size::px(12.))
            .height(Size::px(24.)),
        )
        .into_element()
}

/// The rows of a routine day (name and target, with the thumbnail on a
/// professional's day).
fn day_rows(day: &DayPlan, thumbnails: bool) -> Vec<Element> {
    // Large text: the target goes under the name.
    let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    day.items
        .iter()
        .map(|item| {
            let target = ui::Text::new(item_target(item))
                .role(ui::TextRole::Detail)
                .tone(if item.full_sets.is_some() {
                    ui::Tone::Primary
                } else {
                    ui::Tone::Muted
                });
            let (under, beside) = if stack {
                (Some(target), None)
            } else {
                (None, Some(target))
            };
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(ui::Space::MD)
                .maybe_child(thumbnails.then(|| small_thumbnail(&item.muscles)))
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .child(
                            ui::Text::new(
                                item.exercise
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| common::t("exercise-unnamed")),
                            )
                            .role(ui::TextRole::BodyStrong)
                            .max_lines(3),
                        )
                        .maybe_child(under),
                )
                .maybe_child(beside)
                .into_element()
        })
        .collect()
}

/// P5: what the reduced week changes, and today's routine day.
#[must_use]
pub fn reduced(week: &ReducedWeek) -> Vec<Element> {
    let palette = ui::use_theme().palette;
    let percent = volume_percent(week.volume);
    let taper = week.kind == PhaseKind::Taper;
    let share = f32::from(week.volume.basis_points()) / 10_000.0;
    let bar = rect()
        .width(Size::fill())
        .spacing(ui::Space::XS)
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .child(rect().width(Size::flex(1.)))
                .child(
                    ui::Text::new(percent.clone())
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Deficit),
                ),
        )
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(6.))
                .corner_radius(3.)
                .background(palette.line)
                .child(
                    rect()
                        .width(Size::percent(share.clamp(0.0, 1.0) * 100.0))
                        .height(Size::fill())
                        .corner_radius(3.)
                        .background(palette.deficit),
                ),
        );
    let card = ui::Card::new()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(overline(&common::t(if taper {
            "today-taper-tag"
        } else {
            "today-deload-tag"
        })))
        .child(
            ui::Text::new(t!("today-reduced-title", volume = percent)).role(ui::TextRole::Title2),
        )
        .child(
            ui::Text::new(common::t(if taper {
                "today-taper-body"
            } else {
                "today-deload-body"
            }))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted),
        )
        .child(bar)
        .into_element();
    let mut children = vec![card];
    if let Some(day) = &week.day {
        children.push(
            ui::Card::new()
                .width(Size::fill())
                .spacing(ui::Space::MD)
                .child(
                    ui::Text::new(
                        t!(
                            "today-routine-day-tag",
                            day = super::routines::day_letter(day.index)
                        )
                        .to_uppercase(),
                    )
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Accent),
                )
                .child(
                    ui::Text::new(if taper {
                        t!("today-taper-day", day = day_title(day))
                    } else {
                        t!("today-deload-day", day = day_title(day))
                    })
                    .role(ui::TextRole::Title2),
                )
                .children(day_rows(day, false))
                .into_element(),
        );
    }
    children.push(super::check_in::CheckInCard(true).into_element());
    children
}

/// "Día B · Tirón", or "Día B" without a name.
#[must_use]
pub fn day_heading(day: &DayPlan) -> String {
    let letter = super::routines::day_letter(day.index);
    if day.name.trim().is_empty() {
        t!("routine-day-letter", letter = letter)
    } else {
        t!(
            "today-day-heading",
            letter = letter,
            name = day.name.clone()
        )
    }
}

/// The day's name for a title ("Tirón", or "Día B" without a name).
#[must_use]
pub fn day_title(day: &DayPlan) -> String {
    if day.name.trim().is_empty() {
        t!(
            "routine-day-letter",
            letter = super::routines::day_letter(day.index)
        )
    } else {
        day.name.clone()
    }
}

/// P6: the professional's routine day up front.
#[must_use]
pub fn professional(day: &DayPlan) -> Vec<Element> {
    let owner = day
        .owner_name
        .clone()
        .unwrap_or_else(|| common::t("routine-origin-pro"));
    day_card(day, Some(owner))
}

/// The day of the routine the user follows: P6's card without the
/// professional.
#[must_use]
pub fn own(day: &DayPlan) -> Vec<Element> {
    day_card(day, None)
}

fn day_card(day: &DayPlan, owner: Option<String>) -> Vec<Element> {
    vec![
        ui::Card::new()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .child(
                ui::Text::new(
                    t!("today-routine-tag", routine = day.routine_name.clone()).to_uppercase(),
                )
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Accent)
                .max_lines(3),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::SM)
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::Text::new(day_heading(day))
                                .role(ui::TextRole::Title2)
                                .max_lines(2),
                        ),
                    )
                    .maybe_child(owner.map(|owner| {
                        ui::Chip::new(owner)
                            .icon(IconName::Users)
                            .kind(ui::ChipKind::Neutral)
                    })),
            )
            .children(day_rows(day, true))
            .into_element(),
    ]
}

/// P3 as a component (its hooks stay in their own scope).
#[derive(Clone, PartialEq)]
pub struct CalibrationFocus(pub CalibrationWeek);

impl Component for CalibrationFocus {
    fn render(&self) -> impl IntoElement {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(calibration(&self.0))
    }
}

/// P5 as a component.
#[derive(Clone, PartialEq)]
pub struct ReducedFocus(pub ReducedWeek);

impl Component for ReducedFocus {
    fn render(&self) -> impl IntoElement {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(reduced(&self.0))
    }
}

/// P6 as a component.
#[derive(Clone, PartialEq)]
pub struct ProfessionalFocus(pub DayPlan);

impl Component for ProfessionalFocus {
    fn render(&self) -> impl IntoElement {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(professional(&self.0))
    }
}

/// The day of the user's own routine as a component.
#[derive(Clone, PartialEq)]
pub struct OwnFocus(pub DayPlan);

impl Component for OwnFocus {
    fn render(&self) -> impl IntoElement {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(own(&self.0))
    }
}
