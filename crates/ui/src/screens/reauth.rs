//! "Confirm it's you" before changes the server guards.
//!
//! The server asks the session's owner to sign in again before adding or
//! removing a way to sign in or asking for deletion. A native provider or
//! a code mailed to one of the account's addresses confirms it; the change
//! that asked is then tried again.

use freya::prelude::*;
use myos_app::platform::SignInMethod;
use myos_app::{Action, ErrorId, Observable};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::settings::action_error;
use crate::context::{use_observable, use_shell};
use crate::messages::MessageId as _;

/// Whether `action` failed because the server wants a fresh confirmation.
#[must_use]
pub fn needs_confirmation(action: &Action) -> bool {
    matches!(action, Action::Failed(error) if error.id == ErrorId::ReauthRequired)
}

/// The confirmation sheet.
#[derive(Clone, PartialEq)]
pub struct ConfirmIdentity {
    /// Called once the owner confirmed.
    pub on_confirmed: EventHandler<()>,
    /// Called when the sheet is closed without confirming.
    pub on_cancel: EventHandler<()>,
}

impl Component for ConfirmIdentity {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let email = use_state(String::new);
        let mailed_code = use_state(String::new);
        let (provider, confirming) = use_observable(|| Observable::new(Action::Idle));
        let (mail, mailing) = use_observable(|| Observable::new(Action::Idle));
        let (verify, verifying) = use_observable(|| Observable::new(Action::Idle));
        let confirmed = self.on_confirmed.clone();
        use_side_effect(move || {
            let done = matches!(*confirming.read(), Action::Done)
                || matches!(*verifying.read(), Action::Done);
            if done {
                confirmed.call(());
            }
        });
        let busy = [&*confirming.read(), &*mailing.read(), &*verifying.read()]
            .iter()
            .any(|state| matches!(state, Action::Running));
        let sent = matches!(*mailing.read(), Action::Done);
        let mut content: Vec<Element> = Vec::new();
        let mut providers: Vec<Element> = Vec::new();
        for method in core.sign_in_methods() {
            // The server confirms with an ID token: browser flows give a
            // code it only takes to sign in.
            if !matches!(method, SignInMethod::Google | SignInMethod::Apple) {
                continue;
            }
            let core = core.clone();
            let provider = provider.clone();
            providers.push(
                ui::Button::secondary(common::t(method.message_id()))
                    .size(ui::ButtonSize::Large)
                    .icon(match method {
                        SignInMethod::Apple | SignInMethod::AppleBrowser => IconName::Apple,
                        SignInMethod::Google | SignInMethod::GoogleBrowser => IconName::Globe,
                    })
                    .expanded()
                    .height(Size::auto())
                    .enabled(!busy)
                    .on_press(move || {
                        core.perform(&provider, move |app| {
                            app.account().reauthenticate_provider(method)
                        });
                    })
                    .into_element(),
            );
        }
        content.push(
            ui::TextField::new(email)
                .label(common::t("reauth-email"))
                .placeholder(common::t("sign-in-email-hint"))
                .enabled(!sent)
                .into_element(),
        );
        if sent {
            let verify_core = core;
            content.push(
                ui::TextField::new(mailed_code)
                    .label(common::t("sign-in-code"))
                    .placeholder(common::t("sign-in-code-hint"))
                    .into_element(),
            );
            content.push(
                ui::Button::primary(common::t("reauth-confirm"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .height(Size::auto())
                    .loading(matches!(*verifying.read(), Action::Running))
                    .on_press(move || {
                        let address = email.read().clone();
                        let typed = mailed_code.read().clone();
                        verify_core.perform(&verify, move |app| {
                            app.account().reauthenticate_email(&address, &typed)
                        });
                    })
                    .into_element(),
            );
        } else {
            let mail_core = core;
            content.push(
                ui::Button::primary(common::t("sign-in-send-code"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .height(Size::auto())
                    .loading(matches!(*mailing.read(), Action::Running))
                    .on_press(move || {
                        let address = email.read().clone();
                        mail_core
                            .perform(&mail, move |app| app.account().start_reauth_email(&address));
                    })
                    .into_element(),
            );
        }
        // The address first: its button stays near the top as the steps
        // grow; the providers follow.
        content.extend(providers);
        for state in [&*confirming.read(), &*mailing.read(), &*verifying.read()] {
            if let Some(error) = action_error(state) {
                content.push(error);
            }
        }
        let cancel = self.on_cancel.clone();
        ui::Sheet::new()
            .title(common::t("reauth-title"))
            .subtitle(common::t("reauth-body"))
            .on_dismiss(move || cancel.call(()))
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .children(content),
            )
            .into_element()
    }
}

/// What a screen shows for `progress`.
///
/// The confirmation sheet when the server asked for one (then `retry`'s
/// current action runs again), else the failure banner, else nothing.
/// `retry` holds the change that was tried last.
#[must_use]
pub fn confirm_or_error(
    progress: &Action,
    action: &Observable<Action>,
    retry: State<Option<ui::Action>>,
) -> Option<Element> {
    if needs_confirmation(progress) {
        let confirmed = action.clone();
        let cancelled = action.clone();
        Some(
            ConfirmIdentity {
                on_confirmed: EventHandler::new(move |()| {
                    confirmed.set(Action::Idle);
                    let again = retry.peek().clone();
                    if let Some(again) = again {
                        again.call();
                    }
                }),
                on_cancel: EventHandler::new(move |()| cancelled.set(Action::Idle)),
            }
            .into_element(),
        )
    } else {
        action_error(progress)
    }
}
