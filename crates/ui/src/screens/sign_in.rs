//! Sign-in: the providers this device offers and a mailed code, with every
//! step of the session's state (waiting for the provider, verifying,
//! another account's data on the device, failure).

use freya::prelude::*;
use myos_app::platform::SignInMethod;
use myos_app::{Action, AuthState, Observable};
use myos_uikit::{self as ui, IconName};

use super::common;
use crate::context::{use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;

/// The sign-in sheet.
#[derive(Clone, PartialEq)]
pub struct SignIn;

const fn method_icon(method: SignInMethod) -> IconName {
    match method {
        SignInMethod::Apple | SignInMethod::AppleBrowser => IconName::Apple,
        SignInMethod::Google | SignInMethod::GoogleBrowser => IconName::Globe,
    }
}

impl Component for SignIn {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let email = use_state(String::new);
        let typed_code = use_state(String::new);
        let methods = shell.core().sign_in_methods();
        let busy = matches!(*progress.read(), Action::Running);
        let state = auth.read().clone();
        let mut sheet = ui::Sheet::new()
            .title(common::t("sign-in-title"))
            .subtitle(common::t("sign-in-subtitle"))
            .on_dismiss(move || nav.write().close());
        match &state {
            AuthState::SignedIn(_) => {
                sheet = sheet
                    .child(ui::Banner::new(
                        ui::Signal::Positive,
                        IconName::Check,
                        common::t(state.message_id()),
                    ))
                    .footer(
                        ui::Button::primary(common::t("action-done"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || nav.write().close()),
                    );
                return sheet.into_element();
            }
            AuthState::AccountMismatch { .. } => {
                let erase_core = core;
                let erase_action = action;
                sheet = sheet
                    .child(ui::Banner::new(
                        ui::Signal::Excess,
                        IconName::Alert,
                        common::t("sign-in-mismatch"),
                    ))
                    .footer(
                        ui::Button::destructive(common::t("sign-in-erase-continue"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .loading(busy)
                            .on_press(move || erase_core.erase_and_continue(&erase_action)),
                    );
                return sheet.into_element();
            }
            AuthState::SigningIn(_) => {
                sheet = sheet.child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .spacing(ui::Space::MD)
                        .cross_align(Alignment::Center)
                        .child(ui::Spinner::new())
                        .child(
                            ui::Text::new(common::t(state.message_id())).role(ui::TextRole::Body),
                        ),
                );
            }
            AuthState::SignedOut
            | AuthState::CodeSent
            | AuthState::SignInRequired { .. }
            | AuthState::AccountDeleted => {}
        }
        if let Action::Failed(error) = &*progress.read() {
            sheet = sheet.child(ui::Banner::new(
                ui::Signal::Excess,
                IconName::Alert,
                crate::messages::error_text(error),
            ));
        }
        for method in methods {
            let core = core.clone();
            let action = action.clone();
            sheet = sheet.child(
                ui::Button::secondary(common::t(method.message_id()))
                    .size(ui::ButtonSize::Large)
                    .icon(method_icon(method))
                    .enabled(!busy)
                    .on_press(move || core.sign_in(method, &action)),
            );
        }
        sheet = sheet.child(ui::SectionHeader::new(common::t("sign-in-email-heading")));
        if matches!(state, AuthState::CodeSent) {
            let verify_core = core;
            let verify_action = action;
            sheet = sheet
                .child(
                    ui::TextField::new(typed_code)
                        .label(common::t("sign-in-code"))
                        .placeholder(common::t("sign-in-code-hint")),
                )
                .child(
                    ui::Button::primary(common::t("sign-in-verify"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .loading(busy)
                        .enabled(!typed_code.read().trim().is_empty())
                        .on_press(move || {
                            verify_core.verify_email_code(
                                email.read().trim().to_owned(),
                                typed_code.read().trim().to_owned(),
                                &verify_action,
                            );
                        }),
                );
        } else {
            let start_core = core;
            let start_action = action;
            sheet = sheet
                .child(
                    ui::TextField::new(email)
                        .label(common::t("sign-in-email"))
                        .placeholder(common::t("sign-in-email-hint"))
                        .leading(IconName::Note),
                )
                .child(
                    ui::Button::primary(common::t("sign-in-send-code"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .loading(busy)
                        .enabled(email.read().contains('@'))
                        .on_press(move || {
                            start_core
                                .start_email_sign_in(email.read().trim().to_owned(), &start_action);
                        }),
                );
        }
        sheet
            .child(
                ui::Text::new(common::t("sign-in-optional"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle),
            )
            .into_element()
    }
}
