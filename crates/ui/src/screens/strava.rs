//! Strava on A7 (Integraciones) and O6 (Conectar): link the account in the
//! browser, see the last import and the first 90 days coming in, import
//! now, unlink.
//!
//! Linking needs an account (the server holds the tokens): signed out,
//! "Conectar" opens the sign-in sheet. The card shows only once the server
//! says it can link Strava (it may have no Strava client): until then, and
//! when it cannot or cannot be asked, nothing about Strava shows.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::state::Remote;
use myos_app::strava::StravaView;
use myos_app::{Action, AuthState, Observable};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::settings::{action_error, ago, remote_status};
use crate::context::{use_nav, use_observable, use_shell};
use crate::nav::Sheet;
use crate::platform::Haptic;

/// Where the card sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A7: the card, its actions and the unlink question.
    Settings,
    /// O6: one row with "Conectar" and the first import's progress.
    Onboarding,
}

/// Strava's card.
#[derive(Clone, PartialEq)]
pub struct StravaCard(pub Place);

/// Whether Strava is offered: the server said it can link it. Screens
/// place [`StravaCard`] only then.
#[must_use]
pub fn use_strava_offered() -> bool {
    let shell = use_shell();
    let (slot, available) = use_observable(|| Observable::new(Remote::<bool>::Idle));
    use_hook({
        let core = shell.core().clone();
        move || core.strava().load_available(&slot)
    });
    available.read().data().copied() == Some(true)
}

impl Component for StravaCard {
    #[expect(
        clippy::too_many_lines,
        reason = "every state of the link in one place"
    )]
    fn render(&self) -> impl IntoElement {
        let place = self.0;
        let shell = use_shell();
        let core = shell.core().clone();
        let mut nav = use_nav();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (slot, status) = use_observable(|| Observable::new(Remote::<StravaView>::Idle));
        let (connect, connecting) = use_observable(|| Observable::new(Action::Idle));
        let (import, importing) = use_observable(|| Observable::new(Action::Idle));
        let (unlink, unlinking) = use_observable(|| Observable::new(Action::Idle));
        let mut confirm = use_state(|| false);
        let signed_in = matches!(*auth.read(), AuthState::SignedIn(_));
        // Read once signed in, and again after each action ends.
        use_side_effect({
            let core = core.clone();
            let slot = slot.clone();
            move || {
                let signed = matches!(*auth.read(), AuthState::SignedIn(_));
                let finished = [&*connecting.read(), &*importing.read(), &*unlinking.read()]
                    .iter()
                    .any(|state| matches!(state, Action::Done));
                if signed && (matches!(slot.get(), Remote::Idle) || finished) {
                    core.strava().load(&slot);
                }
            }
        });
        let now = core.now().as_millisecond();
        let title = ui::Text::new(common::t("strava-name")).role(ui::TextRole::CardTitle);
        let mut children: Vec<Element> = Vec::new();
        let busy = matches!(*connecting.read(), Action::Running);
        let connect_button = {
            let core = core.clone();
            move |label: &'static str| {
                let core = core.clone();
                let connect = connect.clone();
                ui::Button::secondary(common::t(label))
                    .size(ui::ButtonSize::Medium)
                    .loading(busy)
                    .on_press(move || {
                        if signed_in {
                            core.perform(&connect, |app| app.strava().connect().map(drop));
                        } else {
                            nav.write().open(Sheet::SignIn);
                        }
                    })
                    .into_element()
            }
        };
        let view = status.read().data().cloned();
        let connection = view
            .as_ref()
            .and_then(|view| view.status.connection.clone());
        let (detail, trailing) = if signed_in {
            match (&view, &connection) {
                (Some(view), _) if !view.status.available => (
                    common::t("strava-unavailable"),
                    ui::Tag::new(ui::Signal::Neutral, common::t("strava-not-offered"))
                        .into_element(),
                ),
                (Some(view), Some(_)) => (
                    view.imported.last_ms.map_or_else(
                        || common::t("strava-never-imported"),
                        |last| t!("strava-last-import", ago = ago(last, now)),
                    ),
                    ui::Tag::new(ui::Signal::Positive, common::t("strava-connected"))
                        .dot(true)
                        .into_element(),
                ),
                (Some(_), None) => (
                    common::t(match place {
                        Place::Settings => "strava-not-connected",
                        Place::Onboarding => "strava-what",
                    }),
                    connect_button("strava-connect"),
                ),
                (None, _) if matches!(*status.read(), Remote::Idle | Remote::Loading { .. }) => {
                    (common::t("strava-what"), ui::Spinner::new().into_element())
                }
                // Offline or failed with nothing read: the banner under it
                // says why and retries.
                (None, _) => (common::t("strava-what"), rect().into_element()),
            }
        } else {
            (
                common::t("strava-needs-account"),
                connect_button("strava-connect"),
            )
        };
        match place {
            Place::Onboarding => children.push(
                ui::ListRow::new(common::t("strava-name"))
                    .subtitle(detail)
                    .leading(ui::Leading::Tile(IconName::Run, ui::Signal::Neutral))
                    .trailing(ui::Trailing::Element(trailing))
                    .into_element(),
            ),
            Place::Settings => {
                let row = rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::MD)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(ui::Space::XS)
                            .child(title)
                            .child(
                                ui::Text::new(detail)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted),
                            ),
                    )
                    .child(trailing);
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(row)
                        .into_element(),
                );
            }
        }
        if signed_in && let Some(remote) = Some(&*status.read()) {
            let retry_core = core.clone();
            let retry_slot = slot;
            if let Some(state) = remote_status(remote, now, move || {
                retry_core.strava().load(&retry_slot);
            }) && !matches!(remote, Remote::Loading { previous: None } | Remote::Idle)
            {
                children.push(state);
            }
        }
        if let (Some(view), Some(link)) = (&view, &connection) {
            if !link.can_read {
                children.push(
                    ui::Banner::new(
                        ui::Signal::Excess,
                        IconName::Alert,
                        common::t("strava-cannot-read"),
                    )
                    .into_element(),
                );
            } else if !link.backfilled || place == Place::Onboarding {
                // The first 90 days coming in (O6's card).
                let fraction = if link.activities == 0 {
                    0.
                } else {
                    #[expect(clippy::cast_precision_loss, reason = "a ratio of counts")]
                    let ratio = view.imported.sessions as f32 / link.activities as f32;
                    ratio.min(1.)
                };
                let done = link.backfilled && view.imported.last_ms.is_some();
                let palette = ui::use_theme().palette;
                children.push(
                    rect()
                        .width(Size::fill())
                        .padding(ui::Space::LG)
                        .spacing(ui::Space::SM)
                        .corner_radius(ui::Radius::CARD)
                        .border(Border::new().fill(palette.accent).width(1.5))
                        .background(palette.surface)
                        .child(
                            ui::Text::new(
                                common::t(if done {
                                    "strava-imported-overline"
                                } else {
                                    "strava-importing-overline"
                                })
                                .to_uppercase(),
                            )
                            .role(ui::TextRole::Label)
                            .tone(ui::Tone::Accent),
                        )
                        .child(
                            ui::Text::new(t!(
                                "strava-importing-count",
                                count = i64::from(link.activities),
                                days = i64::from(myos_api::strava::BACKFILL_DAYS)
                            ))
                            .role(ui::TextRole::CardTitle),
                        )
                        .child(ui::ProgressBar::new(if done { 1. } else { fraction }))
                        .into_element(),
                );
            }
            if place == Place::Settings {
                let import_core = core.clone();
                let import_slot = import;
                children.push(
                    ui::ListGroup::new()
                        .row(
                            ui::ListRow::new(common::t("strava-import"))
                                .subtitle(common::t("strava-import-detail"))
                                .leading(ui::Leading::Icon(IconName::Download))
                                .trailing(ui::Trailing::Element(
                                    ui::Button::secondary(common::t("strava-import-now"))
                                        .size(ui::ButtonSize::Small)
                                        .loading(matches!(*importing.read(), Action::Running))
                                        .on_press(move || {
                                            import_core.perform(&import_slot, |app| {
                                                app.strava().import().map(drop)
                                            });
                                        })
                                        .into_element(),
                                )),
                        )
                        .row(
                            ui::ListRow::new(common::t("strava-disconnect"))
                                .subtitle(common::t("strava-disconnect-detail"))
                                .leading(ui::Leading::Icon(IconName::Close))
                                .destructive(true)
                                .on_press(move || confirm.set(true)),
                        )
                        .into_element(),
                );
            }
        }
        if matches!(*importing.read(), Action::Done) {
            children.push(
                ui::Banner::new(
                    ui::Signal::Positive,
                    IconName::Check,
                    common::t("strava-imported"),
                )
                .into_element(),
            );
        }
        if matches!(*unlinking.read(), Action::Done) && connection.is_none() {
            children.push(
                ui::Banner::new(
                    ui::Signal::Neutral,
                    IconName::Info,
                    common::t("strava-disconnected"),
                )
                .into_element(),
            );
        }
        for state in [&*connecting.read(), &*importing.read(), &*unlinking.read()] {
            if let Some(error) = action_error(state) {
                children.push(error);
            }
        }
        if confirm() {
            let unlink_core = core;
            children.push(
                ui::Dialog::new(
                    common::t("strava-disconnect-title"),
                    common::t("strava-disconnect-body"),
                    common::t("strava-disconnect"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Close)
                .on_confirm(move || {
                    confirm.set(false);
                    shell.haptic(Haptic::Selection);
                    unlink_core.perform(&unlink, |app| app.strava().disconnect());
                })
                .cancel(common::t("action-cancel"), move || confirm.set(false))
                .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
            .into_element()
    }
}
