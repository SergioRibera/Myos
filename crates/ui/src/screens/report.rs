//! A professional's progress report (DP4's document): what the client sees
//! when a report arrives, and the preview the professional composes.
//!
//! The document follows DP4: the lockup, the title with the client, the
//! period with the organization and the professional, the body map beside
//! the key figures, the professional's comments and the closing note that
//! loads are estimates and the report is not medical advice. A client can
//! share it as text (istmo's share sheet) or save it as a CSV of its
//! figures; istmo has no printing, so there is no PDF.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::deliveries::{DeliveryInfo, DeliveryKind};
use myos_api::report::{Report, ReportSection};
use myos_app::quantity::Units;
use myos_app::state::Remote;
use myos_app::{Action, Observable};
use myos_core::code::Code as _;
use myos_core::muscle::Muscle;
use myos_core::units::Mass;
use myos_uikit::{self as ui, IconName, MuscleMapState, RegionState};
use uuid::Uuid;

use super::common;
use super::settings::remote_status;
use crate::context::{use_observable, use_shell};
use crate::platform::{Haptic, SaveOutcome};

/// A day of the API (days since 1970-01-01) as a date.
fn api_day(day: i32) -> Option<jiff::civil::Date> {
    jiff::civil::date(1970, 1, 1)
        .checked_add(jiff::Span::new().days(i64::from(day)))
        .ok()
}

/// "1 – 30 nov 2026".
fn period(report: &Report) -> String {
    match (api_day(report.first_day), api_day(report.last_day)) {
        (Some(first), Some(last)) => crate::format::day_span(first, last),
        _ => String::new(),
    }
}

/// The body map of a map section.
fn map_state(cells: &[myos_api::summary::MapCell]) -> MuscleMapState {
    cells
        .iter()
        .filter_map(|cell| {
            let muscle = Muscle::from_code(cell.muscle)?;
            let state = match cell.level {
                0 => RegionState::Empty,
                1 => RegionState::Load(1),
                2 => RegionState::Load(2),
                3 => RegionState::Load(3),
                _ => RegionState::Excess,
            };
            Some([
                (common::region(muscle), ui::Side::Left, state),
                (common::region(muscle), ui::Side::Right, state),
            ])
        })
        .flatten()
        .collect()
}

/// A change in percent of `start` ("+6 %").
fn change(start: u32, end: u32) -> Option<String> {
    let start = f64::from(start);
    (start > 0.0).then(|| {
        let ratio = (f64::from(end) - start) / start;
        let text = crate::format::percent(ratio.abs());
        if ratio >= 0.0 {
            format!("+{text}")
        } else {
            format!("\u{2212}{text}")
        }
    })
}

/// A mass of `grams` in the user's unit ("82,4 kg", "181.7 lb").
fn mass_text(units: Units, grams: u32) -> String {
    crate::format::load(units, Mass::from_grams(grams))
}

/// A weight change in the user's unit ("−0,8 kg").
fn weight_change(units: Units, start: u32, end: u32) -> String {
    let text = mass_text(units, start.abs_diff(end));
    if end >= start {
        format!("+{text}")
    } else {
        format!("\u{2212}{text}")
    }
}

/// The key figures of the report, as (label, value) pairs, in section
/// order: what the document lists and the text and CSV carry.
#[must_use]
pub fn figures(report: &Report, units: Units) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for section in &report.sections {
        match section {
            ReportSection::Map { .. } => {}
            ReportSection::Strength { lifts } => {
                for lift in lifts {
                    let value = match (lift.start_g, lift.end_g) {
                        (Some(start), Some(end)) => {
                            change(start, end).unwrap_or_else(|| mass_text(units, end))
                        }
                        (None, Some(end)) => mass_text(units, end),
                        (_, None) => "\u{2014}".to_owned(),
                    };
                    out.push((lift.name.clone(), value));
                }
            }
            ReportSection::Adherence {
                sessions,
                planned_days,
                sets_bp,
            } => {
                if let Some(bp) = sets_bp {
                    out.push((
                        common::t("report-adherence"),
                        crate::format::percent(f64::from(*bp) / 10_000.0),
                    ));
                }
                out.push((
                    common::t("report-sessions"),
                    match planned_days {
                        Some(planned) => t!(
                            "report-sessions-of",
                            done = i64::from(*sessions),
                            planned = i64::from(*planned)
                        ),
                        None => sessions.to_string(),
                    },
                ));
            }
            ReportSection::Body { start_g, end_g } => match (start_g, end_g) {
                (Some(start), Some(end)) => {
                    out.push((
                        common::t("report-weight"),
                        weight_change(units, *start, *end),
                    ));
                }
                (None, Some(end)) | (Some(end), None) => {
                    out.push((common::t("report-weight"), mass_text(units, *end)));
                }
                (None, None) => {
                    out.push((common::t("report-weight"), common::t("report-no-weigh-ins")));
                }
            },
            ReportSection::Diet {
                days_logged,
                mean_kcal,
                target_kcal,
                on_plan_bp,
            } => {
                out.push((common::t("report-diet-days"), days_logged.to_string()));
                if let Some(kcal) = mean_kcal {
                    out.push((
                        common::t("report-diet-energy"),
                        match target_kcal {
                            Some(target) => t!(
                                "report-diet-energy-of",
                                kcal = i64::from(*kcal),
                                target = i64::from(*target)
                            ),
                            None => t!("report-diet-energy-value", kcal = i64::from(*kcal)),
                        },
                    ));
                }
                if let Some(bp) = on_plan_bp {
                    out.push((
                        common::t("report-diet-on-plan"),
                        crate::format::percent(f64::from(*bp) / 10_000.0),
                    ));
                }
            }
        }
    }
    out
}

/// The title: "Informe de progreso · Sofía Acosta".
fn title(report: &Report) -> String {
    report.client_name.as_ref().map_or_else(
        || common::t("report-title"),
        |name| t!("report-title-for", name = name.clone()),
    )
}

/// "Octubre – noviembre 2026 · `FitBox` Centro · Martina Ruiz".
fn byline(report: &Report) -> String {
    let mut parts = vec![period(report)];
    if let Some(org) = &report.org_name {
        parts.push(org.clone());
    }
    parts.push(report.professional_name.clone());
    parts.join(" \u{00B7} ")
}

/// The report as text, for the share sheet.
#[must_use]
pub fn as_text(report: &Report, units: Units) -> String {
    let mut lines = vec![title(report), byline(report), String::new()];
    for (label, value) in figures(report, units) {
        lines.push(format!("{label}: {value}"));
    }
    for comment in &report.comments {
        lines.push(String::new());
        lines.push(comment.heading.clone());
        lines.push(comment.body.clone());
    }
    lines.push(String::new());
    lines.push(common::t("report-disclaimer"));
    lines.join("\n")
}

/// The report's figures and comments as CSV (item, value).
///
/// Text the professional wrote (their name, lift names, comments) is
/// neutralised against spreadsheet formulas; values the app formats from
/// numbers keep their sign.
#[must_use]
pub fn as_csv(report: &Report, units: Units) -> String {
    use myos_core::csv::{push_text_cell, push_value_cell};
    let mut csv = String::new();
    let mut row = |item: &str, value: &str, value_is_text: bool| {
        push_text_cell(&mut csv, item);
        csv.push(',');
        if value_is_text {
            push_text_cell(&mut csv, value);
        } else {
            push_value_cell(&mut csv, value);
        }
        csv.push('\n');
    };
    row(
        &common::t("report-csv-item"),
        &common::t("report-csv-value"),
        true,
    );
    row(&common::t("report-csv-period"), &period(report), false);
    row(
        &common::t("report-csv-professional"),
        &report.professional_name,
        true,
    );
    for (label, value) in figures(report, units) {
        row(&label, &value, false);
    }
    for comment in &report.comments {
        row(&comment.heading, &comment.body, true);
    }
    csv
}

/// DP4's document.
#[derive(Clone, PartialEq)]
pub struct ReportDocument(pub Report);

/// The user's units (kilograms until the settings say otherwise).
fn use_report_units() -> Memo<Units> {
    crate::context::use_data(|core| core.settings().units().unwrap_or_default())
}

impl Component for ReportDocument {
    fn render(&self) -> impl IntoElement {
        let report = &self.0;
        let units = use_report_units()();
        let wide = ui::use_width_class() != ui::WidthClass::Compact;
        let map = report.sections.iter().find_map(|section| match section {
            ReportSection::Map { cells } => Some(map_state(cells)),
            _ => None,
        });
        let mut figures_list = rect().width(Size::flex(1.)).spacing(ui::Space::SM);
        for (label, value) in figures(report, units) {
            figures_list = figures_list.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::MD)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .child(ui::Text::new(label).role(ui::TextRole::Body)),
                    )
                    .child(ui::Text::new(value).role(ui::TextRole::BodyStrong)),
            );
        }
        let maps = map.map(|state| {
            rect()
                .horizontal()
                .spacing(ui::Space::MD)
                .child(
                    ui::MuscleMap::new(ui::BodyView::Front)
                        .state(state)
                        .width(Size::px(100.))
                        .height(Size::px(200.)),
                )
                .child(
                    ui::MuscleMap::new(ui::BodyView::Back)
                        .state(state)
                        .width(Size::px(100.))
                        .height(Size::px(200.)),
                )
                .into_element()
        });
        let body = if wide {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::XL)
                .maybe_child(maps)
                .child(figures_list)
                .into_element()
        } else {
            rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .maybe_child(maps)
                .child(figures_list.width(Size::fill()))
                .into_element()
        };
        let mut card = ui::Card::new()
            .width(Size::fill())
            .child(ui::Logo::new(28.))
            .child(ui::Text::new(title(report)).role(ui::TextRole::Title2))
            .child(
                ui::Text::new(byline(report))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
            .child(body);
        for comment in &report.comments {
            card = card
                .child(ui::Text::new(comment.heading.clone()).role(ui::TextRole::CardTitle))
                .child(ui::Text::new(comment.body.clone()).role(ui::TextRole::Body));
        }
        card.child(
            ui::Text::new(common::t("report-disclaimer"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted),
        )
        .into_element()
    }
}

/// The client's report: the document, share as text, save as CSV, and
/// the delivery marked read.
#[derive(Clone, PartialEq)]
pub struct ReportScreen(pub Uuid);

impl Component for ReportScreen {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let id = self.0;
        let core_units = use_report_units()();
        let (slot, deliveries) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        let (read, _) = use_observable(|| Observable::new(Action::Idle));
        let mut saved = use_state(|| None::<SaveOutcome>);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.consent().load_deliveries(&slot)
        });
        // Opening it is reading it: the professional sees it read.
        use_side_effect({
            let core = core.clone();
            let read = read;
            move || {
                let pending = deliveries.read().data().and_then(|list| {
                    list.iter()
                        .find(|delivery| {
                            delivery.id == id
                                && delivery.kind == DeliveryKind::Report
                                && delivery.state == myos_api::deliveries::DeliveryState::Pending
                        })
                        .cloned()
                });
                if let Some(delivery) = pending
                    && matches!(read.get(), Action::Idle)
                {
                    core.perform(&read, move |app| {
                        app.consent().accept_delivery(&delivery).map(drop)
                    });
                }
            }
        });
        let now = core.now().as_millisecond();
        let top = vec![common::nav_bar(common::t("report-screen-title")).into_element()];
        let mut children = Vec::new();
        let mut actions = None;
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&deliveries.read(), now, move || {
            retry_core.consent().load_deliveries(&retry_slot);
        }) {
            children.push(status);
        }
        let delivery = deliveries
            .read()
            .data()
            .and_then(|list| list.iter().find(|delivery| delivery.id == id).cloned());
        let report = delivery
            .as_ref()
            .filter(|delivery| delivery.kind == DeliveryKind::Report)
            .and_then(|delivery| Report::from_bytes(&delivery.content.0).ok());
        match (&delivery, report) {
            (Some(_), Some(report)) => {
                let share = shell.clone();
                let units = core_units;
                let text = as_text(&report, units);
                let save = shell;
                let csv = as_csv(&report, units);
                let subject = title(&report);
                children.push(ReportDocument(report).into_element());
                let buttons = rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Button::primary(common::t("report-share"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Share)
                            .on_press(move || share.platform().share_text(&subject, &text)),
                    )
                    .child(
                        ui::Button::secondary(common::t("report-save-csv"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Download)
                            .on_press(move || {
                                let path = save.platform().scratch_dir().join("report.csv");
                                if let Err(err) = std::fs::write(&path, &csv) {
                                    log::warn!("the report could not be prepared: {err}");
                                    save.haptic(Haptic::Warning);
                                    saved.set(Some(SaveOutcome::Failed));
                                    return;
                                }
                                let outcome = save.platform().save_file(
                                    &path,
                                    &common::t("report-file-name"),
                                    "text/csv",
                                );
                                spawn(async move {
                                    let outcome =
                                        outcome.recv_async().await.unwrap_or(SaveOutcome::Failed);
                                    saved.set(Some(outcome));
                                });
                            }),
                    );
                let outcome = saved().map(|outcome| {
                    let (signal, icon, text) = match outcome {
                        SaveOutcome::Saved => {
                            (ui::Signal::Positive, IconName::Check, "report-saved")
                        }
                        SaveOutcome::Cancelled => {
                            (ui::Signal::Neutral, IconName::Info, "report-save-cancelled")
                        }
                        SaveOutcome::Unavailable => (
                            ui::Signal::Neutral,
                            IconName::Info,
                            "report-save-unavailable",
                        ),
                        SaveOutcome::Failed => {
                            (ui::Signal::Excess, IconName::Alert, "report-save-failed")
                        }
                    };
                    ui::Banner::new(signal, icon, common::t(text))
                });
                actions = Some(
                    rect()
                        .width(Size::fill())
                        .spacing(ui::Space::MD)
                        .maybe_child(outcome)
                        .child(buttons),
                );
            }
            (Some(_), None) => children.push(
                ui::EmptyState::new(
                    common::t("report-unreadable-title"),
                    common::t("report-unreadable-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Document))
                .into_element(),
            ),
            (None, _) if deliveries.read().data().is_some() => children.push(
                ui::EmptyState::new(
                    common::t("report-gone-title"),
                    common::t("report-gone-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Document))
                .into_element(),
            ),
            (None, _) => {}
        }
        common::page_with(common::PAGE_WIDTH, top, children).maybe_bottom(actions)
    }
}

/// Reports received, newest first (A8): each opens [`ReportScreen`].
#[must_use]
pub fn received(deliveries: &[DeliveryInfo]) -> Vec<&DeliveryInfo> {
    let mut reports: Vec<&DeliveryInfo> = deliveries
        .iter()
        .filter(|delivery| {
            delivery.kind == DeliveryKind::Report
                && delivery.state != myos_api::deliveries::DeliveryState::Withdrawn
        })
        .collect();
    reports.sort_by_key(|delivery| std::cmp::Reverse(delivery.created_at_ms));
    reports
}

/// What a sent report holds, for lists ("Octubre – noviembre · 3 secciones").
#[must_use]
pub fn summary_line(delivery: &DeliveryInfo) -> String {
    Report::from_bytes(&delivery.content.0).map_or_else(
        |_| common::t("report-unreadable-title"),
        |report| {
            if report.sections.is_empty() {
                t!("report-line-comments", period = period(&report))
            } else {
                t!(
                    "report-line",
                    period = period(&report),
                    count = report.sections.len() as i64
                )
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_signed() {
        assert!(change(100_000, 106_000).is_some_and(|text| text.starts_with('+')));
        assert!(change(100_000, 94_000).is_some_and(|text| text.starts_with('\u{2212}')));
        assert_eq!(change(0, 5), None);
        let pounds = Units {
            mass: myos_core::profile::MassUnit::Pound,
            ..Units::default()
        };
        assert!(weight_change(Units::default(), 64_000, 63_200).starts_with('\u{2212}'));
        assert!(weight_change(Units::default(), 64_000, 63_200).ends_with("kg"));
        assert!(weight_change(pounds, 64_000, 63_200).ends_with("lb"));
        assert!(mass_text(pounds, 100_000).starts_with("220"));
    }

    #[test]
    fn text_from_the_report_cannot_run_as_a_formula() {
        let report = Report {
            version: myos_api::report::REPORT_VERSION,
            first_day: 20_000,
            last_day: 20_030,
            professional_name: "=HYPERLINK(\"http://x\")".to_owned(),
            org_name: None,
            client_name: None,
            sections: vec![ReportSection::Strength {
                lifts: vec![myos_api::report::LiftChange {
                    name: "@SUM(A1:A9)".to_owned(),
                    start_g: Some(100_000),
                    end_g: Some(106_000),
                }],
            }],
            comments: vec![myos_api::report::ReportComment {
                heading: "+cmd".to_owned(),
                body: "-2+3\tx".to_owned(),
            }],
        };
        let csv = as_csv(&report, Units::default());
        for line in csv.lines().skip(1) {
            let item = line.split(',').next().unwrap_or_default();
            let item = item.trim_start_matches('"');
            assert!(
                !item.starts_with(['=', '+', '-', '@', '\t', '\r']),
                "{line}"
            );
        }
        assert!(csv.contains("'=HYPERLINK"), "{csv}");
        assert!(csv.contains("'@SUM(A1:A9)"), "{csv}");
        assert!(csv.contains("'+cmd"), "{csv}");
        assert!(csv.contains("'-2+3"), "{csv}");
        assert!(csv.contains(",+6"), "app changes keep their sign: {csv}");
    }
}
