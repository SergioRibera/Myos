//! Connecting the health store (Health Connect, Apple Health), as
//! onboarding (O6) and Integraciones (A7) show it: every state says where
//! it stands and what to do next, down to installing the store's app.

use freya::prelude::*;
use myos_app::error::ErrorId;
use myos_app::health::HealthAvailability;
use myos_app::state::Remote;
use myos_app::{Action, Observable, UserError};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::settings::action_error;
use crate::context::{use_data, use_observable, use_revision, use_shell};
use crate::messages::MessageId as _;

/// Where connecting stands.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// The store's app is missing.
    Install,
    /// The store's app is too old.
    Update,
    /// No store can be used on this device.
    Unusable(HealthAvailability),
    /// Ready to be asked.
    Ready,
    /// Asking or importing.
    Connecting,
    /// Allowed and imported.
    Connected,
    /// The user allowed nothing.
    Refused,
    /// Asking or importing failed.
    Failed(UserError),
}

impl Step {
    /// The step for a store in `availability`, after `action`, when it was
    /// `connected` before.
    fn of(availability: HealthAvailability, action: &Action, connected: bool) -> Self {
        match availability {
            HealthAvailability::NotInstalled => return Self::Install,
            HealthAvailability::UpdateRequired => return Self::Update,
            HealthAvailability::Unsupported | HealthAvailability::Restricted => {
                return Self::Unusable(availability);
            }
            HealthAvailability::Available => {}
        }
        match action {
            Action::Running => Self::Connecting,
            Action::Done => Self::Connected,
            Action::Failed(error) if error.id == ErrorId::PermissionDenied => Self::Refused,
            Action::Failed(error) => Self::Failed(error.clone()),
            Action::Idle if connected => Self::Connected,
            Action::Idle => Self::Ready,
        }
    }

    /// What the row says under its title.
    fn detail(&self) -> String {
        common::t(match self {
            Self::Install => HealthAvailability::NotInstalled.message_id(),
            Self::Update => HealthAvailability::UpdateRequired.message_id(),
            Self::Unusable(availability) => availability.message_id(),
            Self::Ready => "connect-health-detail",
            Self::Connecting => "connect-health-connecting",
            Self::Connected => "connect-health-connected",
            Self::Refused => "connect-health-refused",
            Self::Failed(_) => "connect-health-failed",
        })
    }
}

/// The health store's row: its state, the button that moves it forward,
/// and what went wrong.
#[derive(Clone, PartialEq)]
pub struct HealthConnect;

impl Component for HealthConnect {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let revision = use_revision();
        let availability = use_data(|core| core.health().availability());
        let (connect, connecting) = use_observable(|| Observable::new(Action::Idle));
        let (open, opening) = use_observable(|| Observable::new(Action::Idle));
        let (slot, connected) = use_observable(|| Observable::new(Remote::<bool>::Idle));
        // Asked again on every change: the store's own settings can take the
        // access back while the app is away.
        use_side_effect({
            let core = shell.core().clone();
            move || {
                let _seen = *revision.read();
                core.load(&slot, |app| app.health().connected());
            }
        });
        let step = Step::of(
            availability(),
            &connecting.read(),
            connected.read().data().copied() == Some(true),
        );
        let core = shell.core().clone();
        let ask = {
            let core = core.clone();
            move || core.perform(&connect, |app| app.health().connect().map(drop))
        };
        let provider = move || core.perform(&open, |app| app.health().open_provider());
        let button =
            |label: &str| ui::Button::secondary(common::t(label)).size(ui::ButtonSize::Medium);
        let action = match &step {
            Step::Install => Some(button("connect-install").on_press(provider.clone())),
            Step::Update => Some(button("connect-update").on_press(provider.clone())),
            Step::Unusable(_) => None,
            Step::Ready => Some(button("connect-health-start").on_press(ask)),
            Step::Connecting => Some(button("connect-health-start").loading(true)),
            Step::Connected => Some(button("connect-done").icon(IconName::Check).enabled(false)),
            Step::Refused | Step::Failed(_) => Some(button("action-retry").on_press(ask)),
        };
        let mut row = ui::ListRow::new(common::t("connect-health"))
            .subtitle(step.detail())
            .leading(ui::Leading::Tile(IconName::Heart, ui::Signal::Neutral));
        if let Some(action) = action {
            row = row.trailing(ui::Trailing::Element(action.into_element()));
        }
        let problem = match &step {
            // The store stops asking after two refusals: its settings are
            // the way back.
            Step::Refused => Some(
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    common::t("connect-health-refused-help"),
                )
                .action(common::t("connect-health-open"), provider)
                .into_element(),
            ),
            Step::Failed(error) => action_error(&Action::Failed(error.clone())),
            Step::Install
            | Step::Update
            | Step::Unusable(_)
            | Step::Ready
            | Step::Connecting
            | Step::Connected => None,
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .child(row)
            .maybe_child(problem)
            .maybe_child(action_error(&opening.read()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outcome_has_its_own_step() {
        let available = HealthAvailability::Available;
        let failed = |id: ErrorId| Action::Failed(id.into());
        for (availability, action, connected, step) in [
            (
                HealthAvailability::NotInstalled,
                Action::Idle,
                false,
                Step::Install,
            ),
            (
                HealthAvailability::UpdateRequired,
                Action::Idle,
                true,
                Step::Update,
            ),
            (
                HealthAvailability::Unsupported,
                Action::Idle,
                false,
                Step::Unusable(HealthAvailability::Unsupported),
            ),
            (available, Action::Idle, false, Step::Ready),
            (available, Action::Idle, true, Step::Connected),
            (available, Action::Running, false, Step::Connecting),
            (available, Action::Done, false, Step::Connected),
            (
                available,
                failed(ErrorId::PermissionDenied),
                false,
                Step::Refused,
            ),
            (
                available,
                failed(ErrorId::Unexpected),
                true,
                Step::Failed(ErrorId::Unexpected.into()),
            ),
        ] {
            assert_eq!(Step::of(availability, &action, connected), step);
        }
    }
}
