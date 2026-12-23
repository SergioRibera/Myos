//! "Confirm it's you" before changes the server guards.
//!
//! The server asks the session's owner to sign in again before adding or
//! removing a way to sign in or asking for deletion. A native provider or
//! a code mailed to one of the account's addresses confirms it; the change
//! that asked is then tried again.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::auth::{IdentityInfo, IdentityKind};
use myos_app::platform::SignInMethod;
use myos_app::state::Remote;
use myos_app::{Action, ErrorId, Observable};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::settings::action_error;
use super::settings_account::identity_name;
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
    #[expect(
        clippy::too_many_lines,
        reason = "the sheet's steps (providers, address, code) read best in one place"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let email = use_state(String::new);
        let mut mailed_code = use_state(String::new);
        let (provider, confirming) = use_observable(|| Observable::new(Action::Idle));
        let (mail, mailing) = use_observable(|| Observable::new(Action::Idle));
        let (verify, verifying) = use_observable(|| Observable::new(Action::Idle));
        let (identities_slot, identities) =
            use_observable(|| Observable::new(Remote::<Vec<IdentityInfo>>::Idle));
        use_hook({
            let core = core.clone();
            let slot = identities_slot;
            move || core.account().load_identities(&slot)
        });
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
        // The account's ways to sign in, once known: only those are
        // offered (another provider's account never confirms this one).
        let kinds: Option<Vec<IdentityKind>> = identities
            .read()
            .data()
            .map(|list| list.iter().map(|identity| identity.kind).collect());
        let offers = |kind: IdentityKind| kinds.as_ref().is_none_or(|kinds| kinds.contains(&kind));
        let mut content: Vec<Element> = Vec::new();
        let mut providers: Vec<Element> = Vec::new();
        // Native methods give an ID token, browser methods (Apple on
        // Android and desktop) a code the server exchanges: both confirm.
        for method in core.sign_in_methods() {
            if !offers(method.provider().into()) {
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
        let by_email = offers(IdentityKind::Email);
        if by_email {
            content.push(
                ui::TextField::new(email)
                    .label(common::t("reauth-email"))
                    .placeholder(common::t("sign-in-email-hint"))
                    .enabled(!sent)
                    .into_element(),
            );
        }
        if by_email && sent {
            let verify_core = core.clone();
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
            // A code that never arrived, or a typo in the address.
            let resend_core = core;
            let resend = mail.clone();
            let change = mail;
            content.push(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Button::ghost(common::t("reauth-resend"))
                            .enabled(!busy)
                            .on_press(move || {
                                let address = email.read().clone();
                                mailed_code.set(String::new());
                                resend_core.perform(&resend, move |app| {
                                    app.account().start_reauth_email(&address)
                                });
                            }),
                    )
                    .child(
                        ui::Button::ghost(common::t("reauth-change-address"))
                            .enabled(!busy)
                            .on_press(move || {
                                mailed_code.set(String::new());
                                change.set(Action::Idle);
                            }),
                    )
                    .into_element(),
            );
        } else if by_email {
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
        let none_here = providers.is_empty() && !by_email;
        // The address first: its button stays near the top as the steps
        // grow; the providers follow.
        content.extend(providers);
        if none_here && let Some(kinds) = &kinds {
            let ways = kinds
                .iter()
                .map(|kind| identity_name(*kind))
                .collect::<Vec<_>>()
                .join(", ");
            content.push(
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    t!("reauth-no-method", ways = ways),
                )
                .into_element(),
            );
        }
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
