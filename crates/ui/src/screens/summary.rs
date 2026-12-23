//! Resumen de sesión (M4): what the session added per muscle, duration,
//! sets, tonnage and the records it set.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::quantity::Units;
use myos_app::training::{MuscleLoad, RangeStatus, RecordLine, SessionCard, SessionSummary};
use myos_core::records::{Record, RecordKind};
use myos_core::session::{Feeling, SessionId};
use myos_core::units::{Distance, Mass};
use myos_uikit::{self as ui, IconName, MuscleMapState};

use super::common::{self, failed, region};
use crate::context::{Shell, use_data, use_nav, use_revision, use_shell};
use crate::nav::Route;
use crate::platform::Haptic;

/// The summary of one session.
#[derive(Clone, PartialEq)]
pub struct Summary(pub SessionId, pub Date);

fn grams(value: i64) -> Option<Mass> {
    Mass::from_kg(value as f64 / 1_000.0)
}

/// Title and value of a record (`Mejor 1RM estimado`, `100 kg`).
#[must_use]
pub fn record_text(record: &Record, units: Units) -> (String, String) {
    let load = |grams_value: i64| {
        grams(grams_value).map_or_else(String::new, |mass| crate::format::load(units, mass))
    };
    match record.key.kind {
        RecordKind::OneRepMax => (common::t("record-one-rep-max"), load(record.value)),
        RecordKind::HeaviestForReps => (
            t!("record-heaviest-for-reps", count = record.key.key),
            load(record.value),
        ),
        RecordKind::MostRepsAtLoad => (
            t!("record-most-reps-at", load = load(record.key.key)),
            t!("set-reps-only", count = record.value),
        ),
        RecordKind::SessionVolume => (
            common::t("record-session-volume"),
            crate::format::tonnage(units, record.value as f64 / 1_000.0),
        ),
        RecordKind::MostReps => (
            common::t("record-most-reps"),
            t!("set-reps-only", count = record.value),
        ),
        RecordKind::LongestHold => (
            common::t("record-longest-hold"),
            crate::format::duration(u64::try_from(record.value / 1_000).unwrap_or(0)),
        ),
        RecordKind::LongestDistance => (
            common::t("record-longest-distance"),
            super::live::set_line(
                &myos_core::session::SetRecord::new(record.key.exercise).with_distance(
                    Distance::from_meters(u32::try_from(record.value).unwrap_or(0)),
                ),
                units,
            ),
        ),
        RecordKind::LongestDuration => (
            common::t("record-longest-duration"),
            crate::format::duration(u64::try_from(record.value / 1_000).unwrap_or(0)),
        ),
        RecordKind::FastestPace => (
            common::t("record-fastest-pace"),
            crate::format::clock(u64::try_from(record.value / 1_000).unwrap_or(0)),
        ),
    }
}

/// The record shown in full: value with its reps, what it beat.
fn best_record(line: &RecordLine, name: &str, units: Units, today: Date) -> Element {
    let palette = ui::use_theme().palette;
    let (title, value) = record_text(&line.record, units);
    let value = match line.record.key.kind {
        RecordKind::HeaviestForReps => format!("{value} \u{00d7} {}", line.record.key.key),
        _ => value,
    };
    let detail = line.previous.map_or(title, |previous| {
        t!(
            "summary-record-delta",
            delta = record_delta(&line.record, &previous, units),
            when = crate::format::relative_day(previous.day, today)
        )
    });
    let trophy = rect()
        .width(Size::px(44.))
        .height(Size::px(44.))
        .center()
        .corner_radius(16.)
        .background(palette.ground)
        .child(
            ui::Icon::new(IconName::Trophy)
                .size(24.)
                .color(palette.accent),
        );
    rect()
        .width(Size::fill())
        .padding(ui::Space::LG)
        .corner_radius(22.)
        .background(palette.surface)
        .border(
            Border::new()
                .fill(palette.accent)
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
        .horizontal()
        .cross_align(Alignment::Center)
        .content(Content::flex())
        .spacing(ui::Space::MD)
        .child(trophy)
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(2.)
                .child(
                    ui::Text::new(common::t("summary-new-record").to_uppercase())
                        .role(ui::TextRole::Label)
                        .tone(ui::Tone::Accent),
                )
                .child(
                    ui::Text::new(format!("{name} \u{00b7} {value}"))
                        .role(ui::TextRole::BodyStrong),
                )
                .child(
                    ui::Text::new(detail)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                ),
        )
        .a11y_role(AccessibilityRole::Group)
        .into_element()
}

/// How much `record` beat `previous`, in the record's unit (`+5 kg`,
/// `+2 reps`, `−0:08` for a pace).
fn record_delta(record: &Record, previous: &Record, units: Units) -> String {
    let gain = record.value - previous.value;
    let signed = |text: String, negative: bool| {
        if negative {
            format!("\u{2212}{text}")
        } else {
            format!("+{text}")
        }
    };
    match record.key.kind {
        RecordKind::OneRepMax | RecordKind::HeaviestForReps => signed(
            grams(gain.abs()).map_or_else(String::new, |mass| crate::format::load(units, mass)),
            gain < 0,
        ),
        RecordKind::MostRepsAtLoad | RecordKind::MostReps => {
            signed(t!("set-reps-only", count = gain.abs()), gain < 0)
        }
        RecordKind::SessionVolume => signed(
            crate::format::tonnage(units, gain.abs() as f64 / 1_000.0),
            gain < 0,
        ),
        RecordKind::LongestHold | RecordKind::LongestDuration => signed(
            crate::format::duration(u64::try_from(gain.abs() / 1_000).unwrap_or(0)),
            gain < 0,
        ),
        RecordKind::LongestDistance => signed(
            super::live::set_line(
                &myos_core::session::SetRecord::new(record.key.exercise).with_distance(
                    Distance::from_meters(u32::try_from(gain.abs()).unwrap_or(0)),
                ),
                units,
            ),
            gain < 0,
        ),
        // Faster = a smaller time.
        RecordKind::FastestPace => signed(
            crate::format::clock(u64::try_from(gain.abs() / 1_000).unwrap_or(0)),
            gain < 0,
        ),
    }
}

fn muscle_line(load: &MuscleLoad, added: f64) -> Element {
    let status = match load.status {
        RangeStatus::Within => common::tag(common::t("range-within"), ui::Signal::Positive),
        RangeStatus::Above => common::tag(common::status_text(load, true), ui::Signal::Excess),
        RangeStatus::Below => common::tag(common::to_go(load), ui::Signal::Deficit),
        RangeStatus::NoRange => common::tag(common::t("range-none"), ui::Signal::Neutral),
    };
    rect()
        .spacing(ui::Space::XS)
        .child(
            ui::Text::new(crate::format::muscle(load.muscle))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::End)
                .spacing(ui::Space::XS)
                .child(
                    ui::Text::new(format!("+{}", crate::format::sets(added)))
                        .role(ui::TextRole::Title1),
                )
                .child(
                    ui::Text::new(common::t("unit-sets"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                ),
        )
        .child(status)
        .into_element()
}

/// "¿Cómo te sentiste?" (Penpot `sensacion / …`): the four answers; the
/// chosen one again clears it. Also on the session detail, to answer or
/// change it later.
#[must_use]
pub fn feeling(shell: &Shell, card: &SessionCard) -> Element {
    let selected = card
        .feeling
        .and_then(|answer| Feeling::ALL.iter().position(|option| *option == answer));
    let options = Feeling::ALL
        .map(|option| crate::format::feeling(option).into())
        .to_vec();
    let (shell, session, current) = (shell.clone(), card.id, card.feeling);
    rect()
        .width(Size::fill())
        .spacing(ui::Space::MD)
        .child(ui::Text::new(common::t("summary-feeling")).role(ui::TextRole::BodyStrong))
        .child(
            ui::ScaleSelector::new(common::t("summary-feeling"), options)
                .selected(selected)
                .on_select(move |index: usize| {
                    let chosen = Feeling::ALL.get(index).copied();
                    let answer = if chosen == current { None } else { chosen };
                    if let Err(err) = shell.core().training().set_feeling(session, answer) {
                        log::warn!("cannot save how the session felt: {err}");
                        shell.haptic(Haptic::Warning);
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }),
        )
        .into_element()
}

/// The headline: which muscle the session brought back, or how many sets.
fn headline(summary: &SessionSummary) -> String {
    summary
        .muscles
        .iter()
        .find(|(load, _)| load.status == RangeStatus::Within)
        .map_or_else(
            || {
                t!(
                    "summary-headline-sets",
                    count = i64::from(summary.session.card.sets)
                )
            },
            |(load, _)| {
                t!(
                    "summary-headline-in-range",
                    muscle = crate::format::muscle(load.muscle)
                )
            },
        )
}

impl Component for Summary {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let write_shell = shell.clone();
        let mut nav = use_nav();
        let revision = use_revision();
        let key = use_reactive(&(self.0, self.1));
        let summary = use_memo(move || {
            let _seen = *revision.read();
            let (session, day) = *key.read();
            shell.core().training().summary(session, day)
        });
        let settings = use_data(|core| core.settings().units().unwrap_or_default());
        let units = settings();
        let mut children: Vec<Element> = Vec::new();
        match &*summary.read() {
            Read::Ready(summary) => {
                children.push(
                    ui::Text::new(common::t("summary-overline").to_uppercase())
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Accent)
                        .into_element(),
                );
                children.push(
                    ui::Text::new(headline(summary))
                        .role(ui::TextRole::Display)
                        .into_element(),
                );
                if !summary.muscles.is_empty() {
                    let map: MuscleMapState = summary
                        .muscles
                        .iter()
                        .map(|(load, added)| {
                            (
                                region(load.muscle),
                                ui::RegionState::Load(common::level(*added, load.range).max(1)),
                            )
                        })
                        .collect();
                    let back = summary.muscles.first().is_some_and(|(load, _)| {
                        super::muscle::best_view(load.muscle) == ui::BodyView::Back
                    });
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .child(
                                rect()
                                    .width(Size::fill())
                                    .horizontal()
                                    .content(Content::flex())
                                    .spacing(ui::Space::LG)
                                    .child(
                                        ui::MuscleMap::new(if back {
                                            ui::BodyView::Back
                                        } else {
                                            ui::BodyView::Front
                                        })
                                        .state(map)
                                        .width(Size::px(140.))
                                        .height(Size::px(268.)),
                                    )
                                    .child(
                                        rect()
                                            .width(Size::flex(1.))
                                            .spacing(ui::Space::MD)
                                            .children(
                                                summary
                                                    .muscles
                                                    .iter()
                                                    .take(3)
                                                    .map(|(load, added)| muscle_line(load, *added)),
                                            ),
                                    ),
                            )
                            .into_element(),
                    );
                }
                let seconds = summary.ended_at.map_or(0, |end| {
                    end.duration_since(summary.session.card.started_at)
                        .unsigned_abs()
                        .as_secs()
                });
                let stat = |label: &str, value: String| {
                    rect()
                        .width(Size::flex(1.))
                        .child(ui::StatCard::new(common::t(label), value).size(ui::StatSize::Small))
                        .into_element()
                };
                children.push(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .spacing(ui::Space::SM)
                        .child(stat("summary-duration", crate::format::duration(seconds)))
                        .child(stat("summary-sets", summary.session.card.sets.to_string()))
                        .child(stat(
                            "summary-volume",
                            crate::format::tonnage(units, summary.tonnage_kg),
                        ))
                        .into_element(),
                );
                // The routine day it followed: planned sets done.
                if let Some(plan) = &summary.session.plan {
                    let planned = plan.planned_sets();
                    let done = plan.done_sets();
                    #[expect(clippy::cast_precision_loss, reason = "set counts are small")]
                    let fraction = if planned == 0 {
                        0.
                    } else {
                        done as f32 / planned as f32
                    };
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .child(ui::ProgressBar::new(fraction).labels(
                                t!(
                                    "summary-routine-day",
                                    day = super::routines::day_chip(plan.day, &plan.name)
                                ),
                                t!(
                                    "summary-routine-sets",
                                    done = i64::from(done),
                                    planned = i64::from(planned)
                                ),
                            ))
                            .into_element(),
                    );
                }
                // Penpot M4: one highlighted record above how it felt;
                // the rest follow the feeling, so it stays in view.
                let name_of = |record: &Record| {
                    summary
                        .session
                        .groups
                        .iter()
                        .find(|group| group.exercise.id == record.key.exercise)
                        .and_then(|group| group.exercise.name.clone())
                        .unwrap_or_else(|| common::t("exercise-unnamed"))
                };
                let today = crate::context::today();
                if let Some(best) = summary.records.first() {
                    children.push(best_record(best, &name_of(&best.record), units, today));
                }
                children.push(feeling(&write_shell, &summary.session.card));
                if summary.records.len() > 1 {
                    let mut group = ui::ListGroup::new();
                    for line in summary.records.iter().skip(1) {
                        let (title, value) = record_text(&line.record, units);
                        group = group.row(
                            ui::ListRow::new(format!("{} \u{00b7} {value}", name_of(&line.record)))
                                .subtitle(title)
                                .leading(ui::Leading::Tile(IconName::Trophy, ui::Signal::Positive)),
                        );
                    }
                    children.push(
                        rect()
                            .width(Size::fill())
                            .spacing(ui::Space::SM)
                            .child(ui::SectionHeader::new(t!(
                                "summary-more-records",
                                count =
                                    i64::try_from(summary.records.len() - 1).unwrap_or(i64::MAX)
                            )))
                            .child(group)
                            .into_element(),
                    );
                }
            }
            Read::Empty(_) => children.push(
                ui::EmptyState::new(
                    common::t("summary-empty-title"),
                    common::t("summary-empty-body"),
                )
                .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        let (session, day) = (self.0, self.1);
        children.push(
            ui::Button::primary(common::t("summary-done"))
                .size(ui::ButtonSize::Large)
                .expanded()
                .on_press(move || {
                    nav.write().back();
                })
                .into_element(),
        );
        children.push(
            rect()
                .width(Size::fill())
                .center()
                .child(
                    ui::Button::plain(common::t("summary-see-sets"))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || nav.write().replace(Route::Session(session, day))),
                )
                .into_element(),
        );
        common::page(children)
    }
}

/// Up to four records as a list (latest progress, DB3, DB5), `None`
/// without records.
#[must_use]
pub fn record_rows(
    records: &[myos_core::records::Record],
    units: myos_app::quantity::Units,
    today: jiff::civil::Date,
) -> Option<Element> {
    (!records.is_empty()).then(|| {
        records
            .iter()
            .take(4)
            .fold(ui::ListGroup::new(), |group, record| {
                let (title, value) = record_text(record, units);
                group.row(
                    ui::ListRow::new(value)
                        .subtitle(title)
                        .leading(ui::Leading::Tile(IconName::Trophy, ui::Signal::Positive))
                        .value(crate::format::relative_day(record.day, today)),
                )
            })
            .into_element()
    })
}
