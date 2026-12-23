//! A3's "Mensajes": what the server pushes, and whether it reaches this
//! device.
//!
//! The switches (from professionals, client alerts) are synced; the status
//! says registered, needs the permission, needs a UnifiedPush distributor
//! (which ones and where to get them), the distributor wants the user, not
//! offered here or by the server, or failed.

use freya::prelude::*;
use myos_app::push::PushState;
use myos_app::state::Remote;
use myos_app::{AuthState, Observable};
use myos_core::reminder::NotificationKind;
use myos_uikit::{self as ui, IconName};

use super::common;
use super::settings::group;
use super::settings_general::change_preferences;
use crate::context::{use_data, use_observable, use_shell};

/// The switches and the device's push status.
#[derive(Clone, PartialEq)]
pub struct PushSection;

impl Component for PushSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (_, state) = use_observable({
            let core = core.clone();
            move || core.push().state()
        });
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (profile_slot, profile) = use_observable(|| Observable::new(Remote::Idle));
        use_hook({
            let core = core.clone();
            move || core.push().refresh()
        });
        use_side_effect({
            move || {
                if matches!(*auth.read(), AuthState::SignedIn(_))
                    && matches!(profile_slot.get(), Remote::Idle)
                {
                    core.pro().load_profile(&profile_slot);
                }
            }
        });
        let professional = matches!(profile.read().data(), Some(Some(_)));
        let preferences = use_data(|core| {
            core.settings()
                .view()
                .data()
                .map(|view| view.preferences.clone())
        });
        let current = preferences.read().clone().unwrap_or_default();
        let switch = |kind: NotificationKind, title: &str, detail: &str| {
            let shell = shell.clone();
            ui::ListRow::new(common::t(title))
                .subtitle(common::t(detail))
                .trailing(ui::Trailing::Switch(current.notifications.contains(kind)))
                .on_press(move || {
                    change_preferences(&shell, |preferences| {
                        preferences.notifications = if preferences.notifications.contains(kind) {
                            preferences.notifications.without(kind)
                        } else {
                            preferences.notifications.with(kind)
                        };
                    });
                })
        };
        let mut rows = vec![switch(
            NotificationKind::Professionals,
            "settings-push-professionals",
            "settings-push-professionals-detail",
        )];
        if professional {
            rows.push(switch(
                NotificationKind::ClientAlerts,
                "settings-push-client-alerts",
                "settings-push-client-alerts-detail",
            ));
        }
        let mut children = group("settings-push", rows);
        children.push(status(&state.read(), &shell));
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(children)
    }
}

/// Where push stands, under the switches.
fn status(state: &PushState, shell: &crate::context::Shell) -> Element {
    let banner = |signal: ui::Signal, icon: IconName, id: &str| {
        ui::Banner::new(signal, icon, common::t(id)).into_element()
    };
    match state {
        PushState::Registered => banner(
            ui::Signal::Positive,
            IconName::Check,
            "settings-push-registered",
        ),
        PushState::Unknown | PushState::Checking => banner(
            ui::Signal::Neutral,
            IconName::Sync,
            "settings-push-checking",
        ),
        PushState::SignedOut => banner(
            ui::Signal::Neutral,
            IconName::Profile,
            "settings-push-signed-out",
        ),
        PushState::ServerOff => banner(
            ui::Signal::Neutral,
            IconName::Bell,
            "settings-push-server-off",
        ),
        PushState::Unsupported => banner(
            ui::Signal::Neutral,
            IconName::Bell,
            "settings-push-unsupported",
        ),
        PushState::PermissionNeeded => banner(
            ui::Signal::Excess,
            IconName::Alert,
            "settings-push-permission",
        ),
        PushState::ActionRequired => {
            let core = shell.core().clone();
            ui::Banner::new(
                ui::Signal::Excess,
                IconName::Alert,
                common::t("settings-push-action-required"),
            )
            .action(common::t("action-retry"), move || core.push().refresh())
            .into_element()
        }
        PushState::Failed(error) => {
            let core = shell.core().clone();
            let banner = ui::Banner::new(
                ui::Signal::Excess,
                IconName::Alert,
                crate::messages::error_text(error),
            );
            if error.id.retryable() {
                banner
                    .action(common::t("action-retry"), move || core.push().refresh())
                    .into_element()
            } else {
                banner.into_element()
            }
        }
        PushState::NoDistributor => DistributorGuide.into_element(),
    }
}

/// Android without a UnifiedPush distributor: what it is for, the
/// distributors with their store pages, and "Ya la instalé".
#[derive(Clone, PartialEq)]
pub struct DistributorGuide;

impl Component for DistributorGuide {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let distributors = shell.core().push().distributors();
        let mut list = ui::ListGroup::new();
        for distributor in distributors {
            let stores = std::iter::once((
                common::t("settings-push-store-play"),
                distributor.google_play,
            ))
            .chain(std::iter::once((
                common::t("settings-push-store-fdroid"),
                Some(distributor.f_droid),
            )));
            for (store, url) in stores {
                let Some(url) = url else {
                    continue;
                };
                let open = shell.clone();
                list = list.row(
                    ui::ListRow::new(distributor.name.clone())
                        .subtitle(store)
                        .leading(ui::Leading::Icon(IconName::Bell))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || open.platform().open_url(&url)),
                );
            }
        }
        let refresh = shell.core().clone();
        ui::Card::new().width(Size::fill()).child(
            rect()
                .width(Size::fill())
                .spacing(ui::Space::MD)
                .child(
                    ui::Text::new(common::t("settings-push-install-title"))
                        .role(ui::TextRole::CardTitle),
                )
                .child(
                    ui::Text::new(common::t("settings-push-install-body"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .child(list)
                .child(
                    ui::Text::new(common::t("settings-push-install-note"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Button::secondary(common::t("settings-push-installed"))
                        .icon(IconName::Sync)
                        .expanded()
                        .height(Size::auto())
                        .on_press(move || refresh.push().refresh()),
                ),
        )
    }
}
