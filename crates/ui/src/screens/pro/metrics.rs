//! DP5: the gym's metrics for owners and admins.
//!
//! Over a chosen period and
//! one site or all: active clients, 90-day retention, mean adherence and
//! clients at risk, each against the period before; retention by monthly
//! cohort; what clients train and the most common imbalance; every
//! member's clients, adherence, open alerts and response time.
//!
//! Counts and rates only (`GET /v1/orgs/{org}/dashboard`): adherence, last
//! sessions, kinds and imbalances count only where a member holds a live
//! training grant, each alert only under a live grant of its category.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::orgs::{OrgDashboard, Organization, Site};
use myos_app::Observable;
use myos_app::orgs::OrgView;
use myos_app::state::Remote;
use myos_core::analysis::Rule;
use myos_core::code::Code as _;
use myos_uikit as ui;
use uuid::Uuid;

use crate::context::{use_observable, use_shell};
use crate::screens::common;
use crate::screens::settings::remote_status;

/// The periods offered, in days.
const RANGES: [u32; 4] = myos_api::orgs::DASHBOARD_RANGES;

fn range_name(days: u32) -> String {
    common::t(match days {
        30 => "pro-metrics-range-30",
        180 => "pro-metrics-range-180",
        365 => "pro-metrics-range-365",
        _ => "pro-metrics-range-90",
    })
}

/// The imbalance a rule names ("empuje > tirón").
fn rule_name(code: u16) -> String {
    common::t(match Rule::from_code(code) {
        Some(Rule::BalanceHorizontalPushPull) => "pro-rule-push-pull",
        Some(Rule::BalanceVerticalPushPull) => "pro-rule-vertical",
        Some(Rule::BalanceDeltoids) => "pro-rule-deltoids",
        Some(Rule::BalanceQuadsHamstrings) => "pro-rule-quads",
        Some(Rule::BalanceTrunk) => "pro-rule-trunk",
        Some(Rule::AsymmetryVolume | Rule::AsymmetryOneRepMax) => "pro-rule-sides",
        Some(_) | None => "pro-rule-other",
    })
}

/// "4 h", "1 día", "35 min".
fn response(ms: i64) -> String {
    let minutes = ms / 60_000;
    if minutes < 60 {
        t!("pro-metrics-minutes", count = minutes.max(1))
    } else if minutes < 48 * 60 {
        t!("pro-metrics-hours", count = minutes / 60)
    } else {
        t!("pro-metrics-days", count = minutes / (24 * 60))
    }
}

/// "+5 pts", "−2 pts".
fn points(now: u32, before: u32) -> String {
    let delta = (i64::from(now) - i64::from(before)) / 100;
    if delta >= 0 {
        t!("pro-metrics-points-up", count = delta)
    } else {
        t!("pro-metrics-points-down", count = -delta)
    }
}

fn percent(bp: u32) -> String {
    crate::format::percent(f64::from(bp) / 10_000.0)
}

/// DP5's page.
#[derive(Clone, PartialEq)]
pub struct MetricsPage {
    /// The organization.
    pub org: Organization,
}

impl Component for MetricsPage {
    #[expect(
        clippy::too_many_lines,
        reason = "DP5's figures, cohorts, kinds and trainers"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let org = self.org.id;
        let (slot, dashboard) = use_observable(|| Observable::new(Remote::<OrgDashboard>::Idle));
        let (view_slot, view) = use_observable(|| Observable::new(Remote::<OrgView>::Idle));
        let mut site = use_state(|| None::<Uuid>);
        let mut days = use_state(|| 90_u32);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            let view_slot = view_slot;
            move || {
                core.orgs().load(org, &view_slot);
                core.orgs().load_dashboard(org, None, 90, &slot);
            }
        });
        let now = core.now().as_millisecond();
        let palette = ui::use_theme().palette;
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let sites: Vec<Site> = view
            .read()
            .data()
            .map(|view| view.sites.clone())
            .unwrap_or_default();
        let reload = {
            let core = core;
            let slot = slot;
            move |site: Option<Uuid>, days: u32| core.orgs().load_dashboard(org, site, days, &slot)
        };
        let top = vec![
            rect()
                .width(Size::fill())
                .horizontal()
                .content(if wide {
                    Content::flex()
                } else {
                    Content::wrap_spacing(ui::Space::MD)
                })
                .cross_align(Alignment::Center)
                .spacing(ui::Space::LG)
                .child(
                    rect()
                        .width(if wide { Size::flex(1.) } else { Size::fill() })
                        .spacing(ui::Space::XS)
                        .child(
                            ui::Text::new(common::t("pro-metrics-title"))
                                .role(ui::TextRole::PageTitle),
                        )
                        .child(
                            ui::Text::new(t!(
                                "pro-metrics-subtitle",
                                org = self.org.name.clone(),
                                sites = sites.len() as i64,
                                range = range_name(days())
                            ))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                        ),
                )
                .maybe_child((!sites.is_empty()).then(|| {
                    let reload = reload.clone();
                    let mut options = vec![common::t("pro-metrics-all-sites").into()];
                    options.extend(sites.iter().map(|site| site.name.clone().into()));
                    let chosen = site()
                        .and_then(|id| sites.iter().position(|item| item.id == id))
                        .map_or(0, |at| at + 1);
                    let ids: Vec<Uuid> = sites.iter().map(|site| site.id).collect();
                    ui::SegmentedControl::new(options, chosen)
                        .style(ui::SegmentedStyle::Strong)
                        .width(if wide { Size::px(320.) } else { Size::fill() })
                        .on_select(move |at: usize| {
                            let picked = at.checked_sub(1).and_then(|at| ids.get(at).copied());
                            site.set(picked);
                            reload(picked, *days.peek());
                        })
                }))
                .into_element(),
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(RANGES.into_iter().map(|range| {
                    let reload = reload.clone();
                    ui::Chip::new(range_name(range))
                        .kind(if days() == range {
                            ui::ChipKind::Selected
                        } else {
                            ui::ChipKind::Neutral
                        })
                        .on_press(move || {
                            days.set(range);
                            reload(*site.peek(), range);
                        })
                        .into_element()
                }))
                .into_element(),
        ];
        let mut children = Vec::new();
        let retry = reload;
        if let Some(status) = remote_status(&dashboard.read(), now, move || {
            retry(*site.peek(), *days.peek());
        }) {
            children.push(status);
        }
        let Some(data) = dashboard.read().data().cloned() else {
            return common::page_with(common::GRID_WIDTH, top, children);
        };

        // The four figures.
        let figure = |name: String, value: String, note: String, signal: ui::Signal| {
            ui::Card::new()
                .width(if wide { Size::flex(1.) } else { Size::fill() })
                .child(
                    ui::Text::new(name)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(ui::Text::new(value).role(ui::TextRole::Display))
                .child(
                    label()
                        .text(note)
                        .font_size(12.)
                        .font_weight(700)
                        .color(match signal {
                            ui::Signal::Neutral => palette.ink_subtle,
                            other => other.ink(palette),
                        }),
                )
                .into_element()
        };
        let delta = i64::from(data.active_clients) - i64::from(data.active_clients_before);
        let figures = vec![
            figure(
                common::t("pro-metrics-active"),
                data.active_clients.to_string(),
                if delta >= 0 {
                    t!(
                        "pro-metrics-active-up",
                        count = delta,
                        days = i64::from(data.range_days)
                    )
                } else {
                    t!(
                        "pro-metrics-active-down",
                        count = -delta,
                        days = i64::from(data.range_days)
                    )
                },
                if delta >= 0 {
                    ui::Signal::Positive
                } else {
                    ui::Signal::Excess
                },
            ),
            figure(
                common::t("pro-metrics-retention"),
                data.retention_bp
                    .map_or_else(|| "\u{2014}".to_owned(), percent),
                match (data.retention_bp, data.retention_before_bp) {
                    (Some(now), Some(before)) => points(now, before),
                    _ => common::t("pro-metrics-retention-young"),
                },
                ui::Signal::Positive,
            ),
            figure(
                common::t("pro-metrics-adherence"),
                data.adherence_bp
                    .map_or_else(|| "\u{2014}".to_owned(), percent),
                match (data.adherence_bp, data.adherence_before_bp) {
                    (Some(now), Some(before)) => {
                        t!("pro-metrics-vs-week", delta = points(now, before))
                    }
                    _ => common::t("pro-metrics-adherence-none"),
                },
                ui::Signal::Positive,
            ),
            figure(
                common::t("pro-metrics-at-risk"),
                data.at_risk.to_string(),
                common::t("pro-metrics-at-risk-note"),
                ui::Signal::Excess,
            ),
        ];
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(if wide {
                    Content::flex()
                } else {
                    Content::wrap_spacing(ui::Space::MD)
                })
                .spacing(ui::Space::MD)
                .children(figures)
                .into_element(),
        );

        // Cohorts.
        let mut cohorts = ui::Card::new()
            .width(if wide { Size::flex(1.4) } else { Size::fill() })
            .child(ui::Text::new(common::t("pro-metrics-cohorts")).role(ui::TextRole::CardTitle))
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::SM)
                    .child(rect().width(Size::px(48.)))
                    .children((0..4_i64).map(|month| {
                        rect()
                            .width(Size::flex(1.))
                            .center()
                            .child(
                                ui::Text::new(t!("pro-metrics-month", count = month))
                                    .role(ui::TextRole::Label)
                                    .tone(ui::Tone::Muted),
                            )
                            .into_element()
                    })),
            );
        for cohort in &data.cohorts {
            let month = jiff::civil::date(1970, 1, 1)
                .checked_add(jiff::Span::new().days(i64::from(cohort.month_day)))
                .map_or_else(|_| String::new(), crate::format::month_short);
            let cells = (0..4_usize).map(|at| match cohort.kept_bp.get(at) {
                Some(bp) if cohort.size > 0 => {
                    // DP5's cells: the darkest map level, fainter as
                    // fewer clients stayed.
                    let strength = 0.7f64.mul_add((f64::from(*bp) / 10_000.0).clamp(0.0, 1.0), 0.3);
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "an opacity between 0.3 and 1, as a byte"
                    )]
                    let alpha = (strength * 255.0).round() as u8;
                    rect()
                        .width(Size::flex(1.))
                        .height(Size::px(40.))
                        .corner_radius(10.)
                        .center()
                        .background(palette.map_levels[3].with_a(alpha))
                        .child(
                            label()
                                .text(percent(*bp))
                                .font_size(12.)
                                .font_weight(700)
                                .color(palette.ink),
                        )
                        .into_element()
                }
                _ => rect()
                    .width(Size::flex(1.))
                    .height(Size::px(40.))
                    .into_element(),
            });
            cohorts = cohorts.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::SM)
                    .child(
                        rect()
                            .width(Size::px(48.))
                            .child(ui::Text::new(month).role(ui::TextRole::Detail)),
                    )
                    .children(cells),
            );
        }
        if data.cohorts.iter().all(|cohort| cohort.size == 0) {
            cohorts = cohorts.child(
                ui::Text::new(common::t("pro-metrics-cohorts-none"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            );
        }

        // What they train.
        let seen = data.clients_seen.max(1);
        let mut kinds = ui::Card::new()
            .width(if wide { Size::flex(1.) } else { Size::fill() })
            .child(ui::Text::new(common::t("pro-metrics-kinds")).role(ui::TextRole::CardTitle));
        // DP5's bars: carbón, blue, lime, then muted.
        let meters = [
            ui::Meter::Ink,
            ui::Meter::Deficit,
            ui::Meter::Accent,
            ui::Meter::Muted,
        ];
        for (at, share) in data.kinds.iter().take(6).enumerate() {
            let name = myos_core::exercise::Modality::from_code(share.kind).map_or_else(
                || common::t("pro-metrics-kind-other"),
                crate::format::modality,
            );
            let ratio = f64::from(share.clients) / f64::from(seen);
            kinds = kinds.child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::XS)
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .child(ui::Text::new(name).role(ui::TextRole::BodyStrong)),
                            )
                            .child(
                                ui::Text::new(crate::format::percent(ratio))
                                    .role(ui::TextRole::BodyStrong),
                            ),
                    )
                    .child(
                        ui::ProgressBar::new(ratio.clamp(0.0, 1.0) as f32)
                            .meter(meters.get(at).copied().unwrap_or(ui::Meter::Muted)),
                    ),
            );
        }
        if data.kinds.is_empty() {
            kinds = kinds.child(
                ui::Text::new(common::t("pro-metrics-kinds-none"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            );
        }
        if let Some(top) = data.imbalances.first() {
            kinds = kinds.child(
                ui::Text::new(t!(
                    "pro-metrics-imbalance",
                    rule = rule_name(top.rule),
                    percent = crate::format::percent(f64::from(top.clients) / f64::from(seen))
                ))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
            );
        }
        children.push(if wide {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(cohorts)
                .child(kinds)
                .into_element()
        } else {
            rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .child(cohorts)
                .child(kinds)
                .into_element()
        });

        // Trainers.
        let site_name = |id: Option<Uuid>| {
            id.and_then(|id| {
                sites
                    .iter()
                    .find(|site| site.id == id)
                    .map(|site| site.name.clone())
            })
            .unwrap_or_else(|| common::t("pro-metrics-no-site"))
        };
        let mut trainers = ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("pro-metrics-trainers")).role(ui::TextRole::CardTitle));
        if wide {
            let head = |text: &'static str| {
                rect()
                    .width(Size::flex(1.))
                    .child(
                        ui::Text::new(common::t(text).to_uppercase())
                            .role(ui::TextRole::Label)
                            .tone(ui::Tone::Muted),
                    )
                    .into_element()
            };
            trainers = trainers.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .padding((0., ui::Space::MD))
                    .children([
                        head("pro-metrics-col-trainer"),
                        head("pro-metrics-col-site"),
                        head("pro-metrics-col-clients"),
                        head("pro-metrics-col-adherence"),
                        head("pro-metrics-col-alerts"),
                        head("pro-metrics-col-response"),
                    ]),
            );
            for (at, row) in data.trainers.iter().enumerate() {
                let cell = |text: String, strong: bool| {
                    rect()
                        .width(Size::flex(1.))
                        .child(ui::Text::new(text).role(if strong {
                            ui::TextRole::BodyStrong
                        } else {
                            ui::TextRole::Body
                        }))
                        .into_element()
                };
                let mut line = rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .padding(ui::Space::MD)
                    .corner_radius(12.)
                    .children([
                        cell(
                            row.display_name
                                .clone()
                                .unwrap_or_else(|| common::t("pro-metrics-unnamed")),
                            true,
                        ),
                        cell(site_name(row.site_id), false),
                        cell(row.clients.to_string(), false),
                        cell(
                            row.adherence_bp
                                .map_or_else(|| "\u{2014}".to_owned(), percent),
                            false,
                        ),
                        cell(row.alerts.to_string(), false),
                        cell(
                            row.response_ms
                                .map_or_else(|| "\u{2014}".to_owned(), response),
                            false,
                        ),
                    ]);
                if at % 2 == 0 {
                    line = line.background(palette.surface_raised);
                }
                trainers = trainers.child(line);
            }
        } else {
            let mut group = ui::ListGroup::new();
            for row in &data.trainers {
                let name = row
                    .display_name
                    .clone()
                    .unwrap_or_else(|| common::t("pro-metrics-unnamed"));
                group = group.row(
                    ui::ListRow::new(name.clone())
                        .leading(ui::Leading::Avatar(name.into()))
                        .subtitle(t!(
                            "pro-metrics-trainer-line",
                            site = site_name(row.site_id),
                            clients = i64::from(row.clients),
                            adherence = row
                                .adherence_bp
                                .map_or_else(|| "\u{2014}".to_owned(), percent),
                            alerts = i64::from(row.alerts),
                            response = row
                                .response_ms
                                .map_or_else(|| "\u{2014}".to_owned(), response)
                        )),
                );
            }
            trainers = trainers.child(group);
        }
        if data.trainers.is_empty() {
            trainers = trainers.child(
                ui::Text::new(common::t("pro-metrics-trainers-none"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            );
        }
        children.push(trainers.into_element());
        children.push(
            ui::Text::new(common::t("pro-metrics-privacy"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
        common::page_with(common::GRID_WIDTH, top, children)
    }
}
