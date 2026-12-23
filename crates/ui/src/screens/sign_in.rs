//! Sign-in: the providers this device offers and a mailed code, with every
//! step of the session's state (waiting for the provider, verifying,
//! another account's data on the device, failure).

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::platform::SignInMethod;
use myos_app::{Action, AuthState, LocalData, Observable};
use myos_uikit::{self as ui, IconName};

use super::common;
use crate::context::{use_data, use_nav, use_observable, use_shell};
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
        let mut typed_code = use_state(String::new);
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
                return sheet.child(Mismatch { action }).into_element();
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
            | AuthState::CodeSent { .. }
            | AuthState::SignInRequired { .. }
            | AuthState::AccountDeleted => {}
        }
        if let Action::Failed(error) = &*progress.read() {
            // Too many tries lock the mailed code: a new one is the way on.
            let text = if matches!(state, AuthState::CodeSent { .. })
                && error.id == myos_app::ErrorId::RateLimited
            {
                common::t("sign-in-code-locked")
            } else {
                crate::messages::error_text(error)
            };
            sheet = sheet.child(ui::Banner::new(ui::Signal::Excess, IconName::Alert, text));
        }
        // "Or with your email" follows the other ways; alone, the field
        // needs no heading.
        let alternatives = !methods.is_empty();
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
        if alternatives {
            sheet = sheet.child(ui::SectionHeader::new(common::t("sign-in-email-heading")));
        }
        if let AuthState::CodeSent { email: sent_to } = &state {
            let verify_core = core.clone();
            let verify_action = action.clone();
            let verify_to = sent_to.clone();
            let submit_core = core.clone();
            let submit_action = action.clone();
            let submit_to = sent_to.clone();
            let resend_core = core.clone();
            let resend_action = action;
            let resend_to = sent_to.clone();
            let other_core = core;
            sheet = sheet
                .child(
                    ui::Text::new(t!("sign-in-code-sent-to", email = sent_to.as_str()))
                        .role(ui::TextRole::Body),
                )
                .child(
                    ui::TextField::new(typed_code)
                        .label(common::t("sign-in-code"))
                        .placeholder(common::t("sign-in-code-hint"))
                        // Enter verifies, as the button does.
                        .on_submit(move |typed: String| {
                            let typed = typed.trim().to_owned();
                            if !busy && !typed.is_empty() {
                                submit_core.verify_email_code(
                                    submit_to.clone(),
                                    typed,
                                    &submit_action,
                                );
                            }
                        }),
                )
                .child(
                    ui::Button::primary(common::t("sign-in-verify"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .loading(busy)
                        .enabled(!typed_code.read().trim().is_empty())
                        .on_press(move || {
                            verify_core.verify_email_code(
                                verify_to.clone(),
                                typed_code.read().trim().to_owned(),
                                &verify_action,
                            );
                        }),
                )
                .child(
                    ui::Button::secondary(common::t("sign-in-resend"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .enabled(!busy)
                        .on_press(move || {
                            resend_core.start_email_sign_in(resend_to.clone(), &resend_action);
                        }),
                )
                .child(
                    ui::Button::ghost(common::t("sign-in-other-email"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .enabled(!busy)
                        .on_press(move || {
                            typed_code.set(String::new());
                            other_core.cancel_email_sign_in();
                        }),
                );
        } else {
            let submit_core = core.clone();
            let submit_action = action.clone();
            let start_core = core;
            let start_action = action;
            sheet = sheet
                .child(
                    ui::TextField::new(email)
                        .label(common::t("sign-in-email"))
                        .placeholder(common::t("sign-in-email-hint"))
                        .leading(IconName::Note)
                        // Enter sends the code, as the button does.
                        .on_submit(move |typed: String| {
                            let typed = typed.trim().to_owned();
                            if !busy && typed.contains('@') {
                                submit_core.start_email_sign_in(typed, &submit_action);
                            }
                        }),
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

/// Another account's data is on this device: keep it (sign this account
/// out), export a copy, or erase it after a confirmation that says what
/// was never synced.
#[derive(Clone)]
struct Mismatch {
    action: Observable<Action>,
}

// The sheet makes its action once and passes the same one on every render:
// there is nothing to compare.
impl PartialEq for Mismatch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Component for Mismatch {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let progress = use_observable({
            let action = self.action.clone();
            move || action
        })
        .1;
        let busy = matches!(*progress.read(), Action::Running);
        let mut confirm = use_state(|| false);
        // The copy is made right here: during onboarding settings are not
        // reachable, and leaving the sheet would lose the choice.
        let mut exporting = use_state(|| false);
        let changes = use_data(|core| core.local_changes().unwrap_or_default());
        let changes = changes();
        let unsynced = (!changes.is_empty()).then(|| {
            crate::messages::error_text(
                &myos_app::UserError::new(myos_app::ErrorId::UnsyncedChanges)
                    .with(
                        "pending",
                        myos_app::Param::Count(i64::from(changes.pending)),
                    )
                    .with("failed", myos_app::Param::Count(i64::from(changes.failed))),
            )
        });
        let keep_core = core.clone();
        let keep_action = self.action.clone();
        let erase_core = core;
        let erase_action = self.action.clone();
        let failed = match &*progress.read() {
            Action::Failed(error) => Some(crate::messages::error_text(error)),
            Action::Idle | Action::Running | Action::Done => None,
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .child(ui::Banner::new(
                ui::Signal::Excess,
                IconName::Alert,
                common::t("sign-in-mismatch"),
            ))
            .maybe_child(unsynced.clone().map(|text| {
                ui::Text::new(text)
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Subtle)
            }))
            .maybe_child(
                failed.map(|text| ui::Banner::new(ui::Signal::Excess, IconName::Alert, text)),
            )
            .child(
                ui::Button::primary(common::t("sign-in-keep-data"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .height(Size::auto())
                    .enabled(!busy)
                    .on_press(move || keep_core.sign_out(false, LocalData::Keep, &keep_action)),
            )
            .child(
                ui::Button::secondary(common::t("sign-in-export-first"))
                    .size(ui::ButtonSize::Large)
                    .icon(IconName::Download)
                    .expanded()
                    .height(Size::auto())
                    .enabled(!busy)
                    .on_press(move || exporting.toggle()),
            )
            .maybe_child(
                exporting().then(|| super::settings_account::EncryptedExport.into_element()),
            )
            .child(
                ui::Button::destructive(common::t("sign-in-erase-continue"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .height(Size::auto())
                    .loading(busy)
                    .on_press(move || confirm.set(true)),
            )
            .maybe_child(confirm().then(|| {
                let body = match &unsynced {
                    Some(text) => format!("{} {text}", common::t("sign-in-erase-body")),
                    None => common::t("sign-in-erase-body"),
                };
                ui::Dialog::new(
                    common::t("sign-in-erase-title"),
                    body,
                    common::t("sign-in-erase-continue"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Trash)
                .on_confirm(move || {
                    confirm.set(false);
                    erase_core.erase_and_continue(&erase_action);
                })
                .cancel(common::t("action-cancel"), move || confirm.set(false))
            }))
    }
}
