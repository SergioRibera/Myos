//! Yo (M8 without diet and professionals, E5): weight, the account and
//! sync, who the data is shared with ("Tengo un código"); the gear opens
//! the settings; the weigh-in sheet.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::{AuthState, SyncPhase};
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_uikit::{self as ui, IconName};

use super::common::{self, page_with};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Route, Sheet};
use crate::platform::Haptic;

/// The Yo tab root.
#[derive(Clone, PartialEq)]
pub struct Me;

/// Weigh-ins needed before the trend shows.
const TREND_WEIGH_INS: usize = 3;

/// The body card (M8): weight with its 30-day change and trend, body fat,
/// waist and the goal; opens the projection.
pub(super) fn body_card(
    trend: &[myos_core::projection::TrendPoint],
    summary: Option<&myos_app::body::BodySummary>,
    goal: Option<myos_core::profile::Goal>,
    units: myos_app::quantity::Units,
) -> Element {
    let mut nav = use_nav();
    let last = trend.last();
    let value = last
        .and_then(|point| myos_core::units::Mass::from_kg(point.weight_kg))
        .map(|mass| crate::format::load_number(units, mass));
    let few = trend.len() < TREND_WEIGH_INS;
    let note = if few {
        t!(
            "me-weight-more",
            count = (TREND_WEIGH_INS - trend.len()) as i64
        )
    } else {
        summary
            .and_then(|summary| summary.weight_change_kg)
            .map_or_else(
                || {
                    last.and_then(|point| myos_core::units::Mass::from_kg(point.trend_kg))
                        .map_or_else(String::new, |mass| {
                            t!("me-weight-trend", weight = crate::format::load(units, mass))
                        })
                },
                |change| {
                    let magnitude = myos_core::units::Mass::from_kg(change.abs())
                        .map_or_else(String::new, |mass| crate::format::load(units, mass));
                    let sign = if change < 0.0 { "\u{2212}" } else { "+" };
                    t!(
                        "me-weight-change",
                        change = format!("{sign}{magnitude}"),
                        days = myos_app::body::CHANGE_DAYS
                    )
                },
            )
    };
    let latest = |kind: MeasurementKind| summary.and_then(|summary| summary.latest(kind));
    let fat = latest(MeasurementKind::BodyFat).map_or_else(
        || "\u{2014}".to_owned(),
        |measurement| crate::format::decimal(measurement.value as f64 / 100.0),
    );
    let waist = latest(MeasurementKind::Waist).map_or_else(
        || "\u{2014}".to_owned(),
        |measurement| {
            format!(
                "{} {}",
                crate::format::length_number(units, measurement.value),
                crate::format::length_label(units)
            )
        },
    );
    let stat = |label: String, value: String, share: f32| {
        rect()
            .width(Size::flex(share))
            .spacing(ui::Space::XS)
            .child(
                ui::Text::new(label)
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Subtle),
            )
            .child(ui::Text::new(value).role(ui::TextRole::BodyStrong))
            .into_element()
    };
    let stats = [
        stat(common::t("me-body-fat"), fat, 1.),
        stat(common::t("me-waist"), waist, 1.),
        // The goal's name is the longest value.
        stat(
            common::t("me-goal"),
            goal.map_or_else(|| "\u{2014}".to_owned(), super::suggestion::goal_name),
            1.6,
        ),
    ];
    let stacked = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    let number = rect()
        .width(Size::flex(1.))
        .child(
            ui::Text::new(common::t("me-weight").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted),
        )
        .child(
            rect()
                .horizontal()
                .cross_align(Alignment::End)
                .spacing(ui::Space::SM)
                .child(
                    ui::Text::new(value.unwrap_or_else(|| "\u{2014}".to_owned()))
                        .role(ui::TextRole::BigNumber),
                )
                .child(
                    ui::Text::new(crate::format::mass_label(units))
                        .role(ui::TextRole::Title2)
                        .tone(ui::Tone::Muted),
                ),
        )
        .child(
            ui::Text::new(note)
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        );
    let aside: Element = if few {
        ui::Button::secondary(common::t("me-weigh"))
            .size(ui::ButtonSize::Medium)
            .on_press(move || nav.write().open(Sheet::WeighIn))
            .into_element()
    } else {
        let values: Vec<f32> = trend.iter().map(|point| point.trend_kg as f32).collect();
        // Penpot's trend sits beside the number, about half the card.
        rect()
            .width(Size::px(150.))
            .child(ui::Sparkline::new(
                values,
                common::t("me-weight-trend-chart"),
            ))
            .into_element()
    };
    let top = if stacked {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .child(number)
            .child(aside)
    } else {
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::flex())
            .spacing(ui::Space::LG)
            .child(number)
            .child(aside)
    };
    let stats = if stacked {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(stats)
    } else {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::SM)
            .children(stats)
    };
    ui::Card::new()
        .width(Size::fill())
        .on_press(move || nav.write().push(Route::Projection))
        .child(top)
        .child(stats)
        .into_element()
}

/// The diet card (M8, E5): today's energy against the target and the three
/// macros as rings; without anything logged and without a plan, the two
/// ways to log (E5).
pub(super) fn diet_card(
    shell: &crate::context::Shell,
    view: &myos_app::Screen<myos_app::diet::DietDayView>,
    units: myos_app::quantity::Units,
) -> Element {
    let mut nav = use_nav();
    let today = crate::context::today();
    let wide = ui::use_width_class() == ui::WidthClass::Expanded;
    let overline = ui::Text::new(common::t("me-diet-today").to_uppercase())
        .role(ui::TextRole::Tag)
        .tone(ui::Tone::Muted);
    let view = match view {
        myos_app::Screen::Ready(view) => view,
        myos_app::Screen::Empty(_) => {
            return ui::Card::new()
                .width(Size::fill())
                .child(overline)
                .child(ui::Text::new(common::t("diet-empty-title")).role(ui::TextRole::Title2))
                .child(
                    ui::Text::new(common::t("me-diet-empty-body"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .child(super::diet::mode_choice(shell, today, nav))
                .into_element();
        }
        myos_app::Screen::Failed(error) => return super::common::failed(error, None),
    };
    let totals = view.totals;
    let targets = view.targets.unwrap_or_default();
    let energy = if totals.estimated {
        t!(
            "diet-estimate",
            value = crate::format::energy_number(units, totals.kcal)
        )
    } else {
        crate::format::energy_number(units, totals.kcal)
    };
    let of = targets.energy_kcal.map_or_else(
        || crate::format::energy_label(units),
        |target| t!("me-diet-of", target = crate::format::energy(units, target)),
    );
    let ring = |id: &str, value: u32, target: Option<u32>, meter: ui::Meter| {
        let ratio = target
            .filter(|target| *target > 0)
            .map_or(0., |target| value as f32 / target as f32);
        let center = target.filter(|target| *target > 0).map_or_else(
            || crate::format::grams(value),
            |_| crate::format::percent(f64::from(ratio)),
        );
        let detail = target.map_or_else(
            || crate::format::grams(value),
            |target| {
                t!(
                    "diet-of-grams",
                    value = crate::format::integer(i64::from(value)),
                    target = crate::format::grams(target)
                )
            },
        );
        rect()
            .width(Size::flex(1.))
            .spacing(ui::Space::XS)
            .cross_align(Alignment::Center)
            .child(
                ui::ProgressRing::new(ratio, common::t(id))
                    .size(64.)
                    .meter(meter)
                    .center(center),
            )
            .child(
                ui::Text::new(common::t(id))
                    .role(ui::TextRole::Detail)
                    .align(TextAlign::Center)
                    .width(Size::fill()),
            )
            .child(
                ui::Text::new(detail)
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle)
                    .align(TextAlign::Center)
                    .width(Size::fill()),
            )
            .into_element()
    };
    let shell = shell.clone();
    ui::Card::new()
        .width(Size::fill())
        .on_press(move || nav.write().open_diet())
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(
                    rect().width(Size::flex(1.)).child(overline).child(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::End)
                            .spacing(ui::Space::SM)
                            .child(ui::Text::new(energy).role(ui::TextRole::Display))
                            .child(
                                ui::Text::new(of)
                                    .role(ui::TextRole::BodyStrong)
                                    .tone(ui::Tone::Subtle),
                            ),
                    ),
                )
                .child(
                    ui::IconButton::new(IconName::Plus, common::t("diet-log-meal")).on_press(
                        move || {
                            let draft = super::diet::new_meal(
                                &shell,
                                today,
                                super::diet::default_mode(&shell),
                            );
                            super::meal::open(nav, draft, wide);
                        },
                    ),
                ),
        )
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::SM)
                .child(ring(
                    "diet-protein",
                    totals.protein_g,
                    targets.protein_g,
                    ui::Meter::Accent,
                ))
                .child(ring(
                    "diet-carbs",
                    totals.carbohydrate_g,
                    targets.carbohydrate_g,
                    ui::Meter::Ink,
                ))
                .child(ring(
                    "diet-fat",
                    totals.fat_g,
                    targets.fat_g,
                    ui::Meter::Muted,
                )),
        )
        .into_element()
}

impl Component for Me {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let weight = use_data(|core| core.body().weight());
        let summary = use_data(|core| core.body().summary());
        let goal = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.goal.map(|period| period.goal))
        });
        let today = crate::context::today();
        let diet = use_data(move |core| core.diet().day_view(today));
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (_, sync) = use_observable(move || core.sync_status());
        let mut top = vec![
            ui::LargeTitle::new(common::t("me-title"))
                .trailing(
                    ui::IconButton::new(IconName::Settings, common::t("settings-title"))
                        .on_press(move || nav.write().open_settings(None)),
                )
                .into_element(),
        ];
        // Penpot M8: the chips under the title reach what Yo holds.
        top.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .child(
                    ui::Chip::new(common::t("nav-plan"))
                        .icon(IconName::Calendar)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || nav.write().open_plan()),
                )
                .child(
                    ui::Chip::new(common::t("nav-routines"))
                        .icon(IconName::Dumbbell)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || nav.write().open_routines()),
                )
                .child(
                    ui::Chip::new(common::t("nav-diet"))
                        .icon(IconName::Apple)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || nav.write().open_diet()),
                )
                .into_element(),
        );
        let mut children = Vec::new();
        let trend = match &*weight.read() {
            Read::Ready(view) => view.trend.clone(),
            Read::Empty(_) | Read::Failed(_) => Vec::new(),
        };
        let summary = summary.read().data().cloned();
        children.push(body_card(&trend, summary.as_ref(), goal(), units()));
        children.push(diet_card(&shell, &diet.read(), units()));
        children.push(ui::SectionHeader::new(common::t("me-account")).into_element());
        let state = auth.read().clone();
        let signed_in = matches!(state, AuthState::SignedIn(_));
        match state {
            AuthState::SignedIn(_) => {
                let status = sync.read().clone();
                let (banner, text) = match status.phase {
                    SyncPhase::Idle => (
                        ui::SyncStatus::UpToDate,
                        common::t(status.phase.message_id()),
                    ),
                    SyncPhase::Syncing => (
                        ui::SyncStatus::Syncing { progress: None },
                        common::t(status.phase.message_id()),
                    ),
                    SyncPhase::Offline | SyncPhase::NotSignedIn => (
                        ui::SyncStatus::Offline,
                        common::t(status.phase.message_id()),
                    ),
                    SyncPhase::Failing { .. }
                    | SyncPhase::UpdateRequired
                    | SyncPhase::SignInRequired => {
                        (ui::SyncStatus::Error, common::t(status.phase.message_id()))
                    }
                };
                let retry = shell;
                children.push(
                    ui::SyncBanner::new(banner, text)
                        .on_retry(move || retry.core().sync_now())
                        .into_element(),
                );
            }
            other => children.push(
                ui::ListGroup::new()
                    .row(
                        ui::ListRow::new(common::t("me-sign-in"))
                            .subtitle(common::t(other.message_id()))
                            .leading(ui::Leading::Icon(IconName::Profile))
                            .trailing(ui::Trailing::Chevron)
                            .on_press(move || nav.write().open(Sheet::SignIn)),
                    )
                    .into_element(),
            ),
        }
        children.push(ui::SectionHeader::new(common::t("me-sharing")).into_element());
        children.push(Sharing { signed_in }.into_element());
        page_with(common::PAGE_WIDTH, top, children)
    }
}

/// Compartes con (M8, E5): the professionals who see something, each with
/// what; nobody yet, with "Tengo un código".
#[derive(Clone, PartialEq)]
struct Sharing {
    signed_in: bool,
}

impl Component for Sharing {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let core = shell.core().clone();
        let (slot, links) = use_observable(|| {
            myos_app::Observable::new(
                myos_app::state::Remote::<Vec<myos_api::links::LinkInfo>>::Idle,
            )
        });
        let signed_in = self.signed_in;
        use_hook(move || {
            if signed_in {
                core.consent().load_links(&slot);
            }
        });
        let now = shell.core().now().as_millisecond();
        let live: Vec<myos_api::links::LinkInfo> = links
            .read()
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|link| link.ended_at_ms.is_none())
            .collect();
        if self.signed_in && !live.is_empty() {
            let mut group = ui::ListGroup::new();
            for link in live {
                let name = link
                    .professional_name
                    .clone()
                    .unwrap_or_else(|| common::t("settings-pro-unnamed"));
                let what = link
                    .grants
                    .iter()
                    .filter(|grant| {
                        grant.revoked_at_ms.is_none()
                            && grant.expires_at_ms.is_none_or(|end| end > now)
                    })
                    .map(|grant| super::link::category_name(grant.category))
                    .collect::<Vec<_>>()
                    .join(" · ");
                group = group.row(
                    ui::ListRow::new(name.clone())
                        .subtitle(what)
                        .leading(ui::Leading::Avatar(name.into()))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || {
                            nav.write()
                                .open_settings(Some(crate::nav::Section::Professionals));
                        }),
                );
            }
            return group.into_element();
        }
        ui::Card::new()
            .outlined()
            .width(Size::fill())
            .child(
                ui::EmptyState::new(
                    common::t("me-sharing-empty-title"),
                    common::t("me-sharing-empty-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Users))
                .action(common::t("settings-code"), None, move || {
                    nav.write().open(Sheet::Code);
                })
                .secondary(common::t("settings-professionals"), move || {
                    nav.write()
                        .open_settings(Some(crate::nav::Section::Professionals));
                })
                .horizontal(),
            )
            .into_element()
    }
}

/// Tape and body measurements offered with a weigh-in, in this order.
const MEASUREMENTS: [MeasurementKind; 9] = [
    MeasurementKind::BodyFat,
    MeasurementKind::Waist,
    MeasurementKind::Hips,
    MeasurementKind::Chest,
    MeasurementKind::Neck,
    MeasurementKind::Arm,
    MeasurementKind::Forearm,
    MeasurementKind::Thigh,
    MeasurementKind::Calf,
];

/// The name of a measurement kind.
#[must_use]
pub fn measurement_name(kind: MeasurementKind) -> String {
    common::t(match kind {
        MeasurementKind::Weight => "me-weight",
        MeasurementKind::BodyFat => "me-body-fat",
        MeasurementKind::Waist => "me-waist",
        MeasurementKind::Hips => "measure-hips",
        MeasurementKind::Chest => "measure-chest",
        MeasurementKind::Neck => "measure-neck",
        MeasurementKind::Arm => "measure-arm",
        MeasurementKind::Forearm => "measure-forearm",
        MeasurementKind::Thigh => "measure-thigh",
        MeasurementKind::Calf => "measure-calf",
        MeasurementKind::Skinfold => "measure-skinfold",
    })
}

/// A measurement being entered with the weigh-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    kind: MeasurementKind,
    side: Option<myos_core::session::Side>,
    value: i64,
}

/// Where a new measurement of `kind` starts: the last one, else the middle
/// of a usual range.
fn start_value(kind: MeasurementKind, summary: Option<&myos_app::body::BodySummary>) -> i64 {
    summary
        .and_then(|summary| summary.latest(kind))
        .map_or_else(
            || match kind {
                MeasurementKind::BodyFat => 2_000,
                MeasurementKind::Waist => 850,
                MeasurementKind::Hips | MeasurementKind::Chest => 950,
                MeasurementKind::Neck => 380,
                MeasurementKind::Arm => 320,
                MeasurementKind::Forearm => 270,
                MeasurementKind::Thigh => 550,
                MeasurementKind::Calf => 370,
                MeasurementKind::Weight | MeasurementKind::Skinfold => kind.range().0,
            },
            |measurement| measurement.value,
        )
}

/// The weigh-in sheet: the weight and, on demand, body fat and tape
/// measurements in the user's units.
#[derive(Clone, PartialEq)]
pub struct WeighIn;

impl Component for WeighIn {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let last = use_data(|core| {
            core.body()
                .weight()
                .data()
                .and_then(|view| view.trend.last().map(|point| point.weight_kg))
        });
        let summary = use_data(|core| core.body().summary().data().cloned());
        let mut grams =
            use_state(move || last().map_or(70_000_i64, |kg| (kg * 1_000.0).round() as i64));
        let mut entries = use_state(Vec::<Entry>::new);
        let mut failed = use_state(|| false);
        let units = units();
        let step = match units.mass {
            myos_core::profile::MassUnit::Kilogram => 100,
            myos_core::profile::MassUnit::Pound => 227,
        };
        let shown = myos_core::units::Mass::from_kg(grams() as f64 / 1_000.0)
            .map_or_else(String::new, |mass| crate::format::load_number(units, mass));
        let save = shell.clone();
        let chosen: Vec<MeasurementKind> = entries.read().iter().map(|entry| entry.kind).collect();
        let chips = MEASUREMENTS.into_iter().map(|kind| {
            let on = chosen.contains(&kind);
            let summary = summary.read().clone();
            ui::Chip::new(measurement_name(kind))
                .selected(on)
                .on_press(move || {
                    let mut entries = entries.write();
                    if on {
                        entries.retain(|entry| entry.kind != kind);
                    } else {
                        entries.push(Entry {
                            kind,
                            side: kind.lateral().then_some(myos_core::session::Side::Right),
                            value: start_value(kind, summary.as_ref()),
                        });
                    }
                })
                .into_element()
        });
        let rows = entries
            .read()
            .clone()
            .into_iter()
            .enumerate()
            .map(|(at, entry)| {
                let (min, max) = entry.kind.range();
                let (value, unit, step) = if entry.kind == MeasurementKind::BodyFat {
                    (
                        crate::format::decimal(entry.value as f64 / 100.0),
                        "%".to_owned(),
                        10,
                    )
                } else {
                    let step = match units.length_unit() {
                        myos_app::quantity::LengthUnit::Centimeter => 5,
                        myos_app::quantity::LengthUnit::Inch => 3,
                    };
                    (
                        crate::format::length_number(units, entry.value),
                        crate::format::length_label(units),
                        step,
                    )
                };
                let side = entry.kind.lateral().then(|| {
                    let at_left = entry.side == Some(myos_core::session::Side::Left);
                    ui::SegmentedControl::new(
                        vec![
                            common::t("side-left").into(),
                            common::t("side-right").into(),
                        ],
                        usize::from(!at_left),
                    )
                    .on_select(move |index: usize| {
                        if let Some(entry) = entries.write().get_mut(at) {
                            entry.side = Some(if index == 0 {
                                myos_core::session::Side::Left
                            } else {
                                myos_core::session::Side::Right
                            });
                        }
                    })
                });
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(
                        ui::NumberStepper::new(
                            measurement_name(entry.kind).to_uppercase(),
                            value,
                            unit,
                        )
                        .at_min(entry.value - step < min)
                        .at_max(entry.value + step > max)
                        .on_decrement(move || {
                            if let Some(entry) = entries.write().get_mut(at) {
                                entry.value = (entry.value - step).max(min);
                            }
                        })
                        .on_increment(move || {
                            if let Some(entry) = entries.write().get_mut(at) {
                                entry.value = (entry.value + step).min(max);
                            }
                        }),
                    )
                    .maybe_child(side)
                    .into_element()
            });
        ui::Sheet::new()
            .title(common::t("weigh-in-title"))
            .subtitle(common::t("weigh-in-subtitle"))
            // Results and measurements are added below: the sheet opens tall.
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(
                ui::NumberStepper::new(
                    common::t("me-weight"),
                    shown,
                    crate::format::mass_label(units),
                )
                .at_min(grams() <= 20_000)
                .on_decrement({
                    let shell = shell.clone();
                    move || {
                        grams.set((grams() - step).max(20_000));
                        shell.haptic(Haptic::Selection);
                    }
                })
                .on_increment(move || {
                    grams.set((grams() + step).min(400_000));
                    shell.haptic(Haptic::Selection);
                }),
            )
            .child(ui::SectionHeader::new(common::t("weigh-in-measurements")))
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
                    .spacing(ui::Space::SM)
                    .children(chips),
            )
            .children(rows)
            .maybe_child(failed().then(|| {
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    common::t("weigh-in-failed"),
                )
            }))
            .footer(
                ui::Button::primary(common::t("action-save"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .on_press(move || {
                        let core = save.core();
                        let measured = |kind, side, value, method| BodyMeasurement {
                            kind,
                            side,
                            method,
                            value,
                            measured_at: core.now(),
                            day: core.today(),
                            source: MeasurementSource::Manual,
                            note: None,
                        };
                        let mut all = vec![measured(
                            MeasurementKind::Weight,
                            None,
                            grams(),
                            MeasurementMethod::Unspecified,
                        )];
                        all.extend(entries.read().iter().map(|entry| {
                            let method = if entry.kind == MeasurementKind::BodyFat {
                                MeasurementMethod::Unspecified
                            } else {
                                MeasurementMethod::Tape
                            };
                            measured(entry.kind, entry.side, entry.value, method)
                        }));
                        match core.body().record_all(&all) {
                            Ok(()) => {
                                save.haptic(Haptic::Success);
                                nav.write().close();
                            }
                            Err(err) => {
                                log::warn!("cannot record the weigh-in: {err}");
                                failed.set(true);
                            }
                        }
                    }),
            )
            .into_element()
    }
}
