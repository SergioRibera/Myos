//! Yo (M8 without diet and professionals, E5): weight, the account and
//! sync, who the data is shared with; the weigh-in and appearance sheets.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::{AuthState, SyncPhase};
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_core::profile::Theme;
use myos_uikit::{self as ui, IconName, ThemeMode};

use super::common::{self, page};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;
use crate::nav::Sheet;
use crate::platform::Haptic;

/// The Yo tab root.
#[derive(Clone, PartialEq)]
pub struct Me;

/// Weigh-ins needed before the trend shows.
const TREND_WEIGH_INS: usize = 3;

fn weight_card(
    trend: &[myos_core::projection::TrendPoint],
    units: myos_app::quantity::Units,
) -> Element {
    let mut nav = use_nav();
    let last = trend.last();
    let value = last
        .and_then(|point| myos_core::units::Mass::from_kg(point.weight_kg))
        .map(|mass| crate::format::load_number(units, mass));
    let note = if trend.len() < TREND_WEIGH_INS {
        t!(
            "me-weight-more",
            count = (TREND_WEIGH_INS - trend.len()) as i64
        )
    } else {
        last.and_then(|point| myos_core::units::Mass::from_kg(point.trend_kg))
            .map_or_else(String::new, |mass| {
                t!("me-weight-trend", weight = crate::format::load(units, mass))
            })
    };
    ui::Card::new()
        .width(Size::fill())
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::Center)
                .content(Content::flex())
                .child(
                    rect()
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
                        ),
                )
                .child(
                    ui::Button::secondary(common::t("me-weigh"))
                        .size(ui::ButtonSize::Medium)
                        .on_press(move || nav.write().open(Sheet::WeighIn)),
                ),
        )
        .child(
            ui::Text::new(note)
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

impl Component for Me {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let weight = use_data(|core| core.body().weight());
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (_, sync) = use_observable(move || core.sync_status());
        let mut children = vec![
            ui::LargeTitle::new(common::t("me-title"))
                .trailing(
                    ui::IconButton::new(IconName::Sun, common::t("appearance-title"))
                        .on_press(move || nav.write().open(Sheet::Appearance)),
                )
                .into_element(),
        ];
        // Penpot M8: the chips under the title reach what Yo holds.
        children.push(
            rect()
                .horizontal()
                .spacing(ui::Space::SM)
                .child(
                    ui::Chip::new(common::t("nav-routines"))
                        .icon(IconName::Dumbbell)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || nav.write().open_routines()),
                )
                .child(
                    ui::Chip::new(common::t("nav-plan"))
                        .icon(IconName::Calendar)
                        .kind(ui::ChipKind::Neutral)
                        .on_press(move || nav.write().open_plan()),
                )
                .into_element(),
        );
        let trend = match &*weight.read() {
            Read::Ready(view) => view.trend.clone(),
            Read::Empty(_) | Read::Failed(_) => Vec::new(),
        };
        children.push(weight_card(&trend, units()));
        children.push(ui::SectionHeader::new(common::t("me-account")).into_element());
        let state = auth.read().clone();
        match state {
            AuthState::SignedIn(_) => {
                let status = sync.read().clone();
                let (banner, text) = match status.phase {
                    SyncPhase::Idle => (
                        ui::SyncStatus::UpToDate,
                        common::t(status.phase.message_id()),
                    ),
                    SyncPhase::Syncing => (
                        ui::SyncStatus::Syncing { progress: 0.5 },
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
        children.push(
            ui::Card::new()
                .outlined()
                .width(Size::fill())
                .child(
                    ui::EmptyState::new(
                        common::t("me-sharing-empty-title"),
                        common::t("me-sharing-empty-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Users))
                    .horizontal(),
                )
                .into_element(),
        );
        page(children)
    }
}

/// The weigh-in sheet.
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
        let mut grams =
            use_state(move || last().map_or(70_000_i64, |kg| (kg * 1_000.0).round() as i64));
        let mut failed = use_state(|| false);
        let units = units();
        let step = match units.mass {
            myos_core::profile::MassUnit::Kilogram => 100,
            myos_core::profile::MassUnit::Pound => 227,
        };
        let shown = myos_core::units::Mass::from_kg(grams() as f64 / 1_000.0)
            .map_or_else(String::new, |mass| crate::format::load_number(units, mass));
        let save = shell.clone();
        ui::Sheet::new()
            .title(common::t("weigh-in-title"))
            .subtitle(common::t("weigh-in-subtitle"))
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
                        let measurement = BodyMeasurement {
                            kind: MeasurementKind::Weight,
                            side: None,
                            method: MeasurementMethod::Unspecified,
                            value: grams(),
                            measured_at: save.core().now(),
                            day: save.core().today(),
                            source: MeasurementSource::Manual,
                            note: None,
                        };
                        match save.core().body().record(&measurement) {
                            Ok(_) => {
                                save.haptic(Haptic::Success);
                                nav.write().close();
                            }
                            Err(err) => {
                                log::warn!("cannot record the weight: {err}");
                                failed.set(true);
                            }
                        }
                    }),
            )
            .into_element()
    }
}

/// Claro / Oscuro / Sistema (A1).
#[derive(Clone, PartialEq)]
pub struct Appearance;

impl Component for Appearance {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let settings = use_data(|core| core.settings().view());
        let preferences = settings.read().data().map(|view| view.preferences.clone());
        let current = preferences
            .as_ref()
            .map_or(Theme::System, |preferences| preferences.theme);
        let card = |mode: ThemeMode, theme: Theme| {
            let shell = shell.clone();
            let preferences = preferences.clone();
            rect()
                .width(Size::flex(1.))
                .child(
                    ui::ThemeCard::new(mode)
                        .selected(current == theme)
                        .on_press(move || {
                            let Some(mut preferences) = preferences.clone() else {
                                return;
                            };
                            preferences.theme = theme;
                            match shell.core().settings().set_preferences(&preferences) {
                                Ok(()) => shell.haptic(Haptic::Selection),
                                Err(err) => log::warn!("cannot save the appearance: {err}"),
                            }
                        }),
                )
                .into_element()
        };
        ui::Sheet::new()
            .title(common::t("appearance-title"))
            .subtitle(common::t("appearance-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::SM)
                    .child(card(ThemeMode::System, Theme::System))
                    .child(card(ThemeMode::Light, Theme::Light))
                    .child(card(ThemeMode::Dark, Theme::Dark)),
            )
            .into_element()
    }
}
