//! Account and data settings.
//!
//! The account (sign-in, sync, ways to sign in, devices, sign out, erase
//! this device), Integraciones (A7), Exportar mis datos (A9), Borrar
//! cuenta (A10) and Acerca de (version, licenses, data sources, not
//! medical advice).

use std::collections::BTreeMap;

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::account::{AccountExport, DELETION_GRACE_DAYS};
use myos_api::auth::{IdentityInfo, IdentityKind, Platform as Os, SessionInfo};
use myos_app::health::HealthAvailability;
use myos_app::platform::SignInMethod;
use myos_app::state::Remote;
use myos_app::{Action, AuthState, Observable, SyncPhase};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::settings::{Frame, action_error, ago, framed, group, note, remote_status};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Route, Section, Sheet};
use crate::platform::{Haptic, SaveOutcome};
use myos_app::data_export::ExportKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The packages the app links, with their licenses (`tools/licenses`).
const LICENSES: &str = include_str!("../../assets/licenses.tsv");

/// The name of a way to sign in.
pub(crate) fn identity_name(kind: IdentityKind) -> String {
    common::t(match kind {
        IdentityKind::Google => "settings-identity-google",
        IdentityKind::Apple => "settings-identity-apple",
        IdentityKind::Email => "settings-identity-email",
    })
}

/// The name of a device's system.
fn platform_name(platform: Os) -> String {
    common::t(match platform {
        Os::Android => "settings-os-android",
        Os::Ios => "settings-os-ios",
        Os::Macos => "settings-os-macos",
        Os::Windows => "settings-os-windows",
        Os::Linux => "settings-os-linux",
        Os::Other => "settings-os-other",
    })
}

/// Account: the account's state, sync, the ways to sign in, the signed-in
/// devices and signing out; signed out, sign in or erase this device.
#[derive(Clone, PartialEq)]
pub struct AccountSection(pub Frame);

impl Component for AccountSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (_, sync) = use_observable({
            let core = core.clone();
            move || core.sync_status()
        });
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut confirm = use_state(|| None::<bool>);
        let mut erase_too = use_state(|| false);
        let mut confirm_erase = use_state(|| false);
        // Whether the sign-out waiting on unsynced changes was for every
        // device.
        let mut leaving_everywhere = use_state(|| false);
        let state = auth.read().clone();
        let mut children: Vec<Element> = Vec::new();
        match &state {
            AuthState::SignedIn(view) => {
                let status = sync.read().clone();
                let now = core.now().as_millisecond();
                let phase_text = common::t(status.phase.message_id());
                let last = status
                    .last_synced_at_ms
                    .map_or_else(|| common::t("settings-sync-never"), |at| ago(at, now));
                let signal = match status.phase {
                    SyncPhase::Idle => ui::Signal::Positive,
                    SyncPhase::Syncing | SyncPhase::Offline | SyncPhase::NotSignedIn => {
                        ui::Signal::Neutral
                    }
                    SyncPhase::Failing { .. }
                    | SyncPhase::UpdateRequired
                    | SyncPhase::SignInRequired => ui::Signal::Excess,
                };
                let sync_core = core.clone();
                let failed_row = (status.failed_changes > 0).then(|| {
                    ui::ListRow::new(common::t("settings-sync-failed"))
                        .subtitle(common::t("settings-sync-failed-detail"))
                        .value(crate::format::integer(i64::from(status.failed_changes)))
                });
                children.extend(group(
                    "settings-sync",
                    vec![
                        ui::ListRow::new(common::t("settings-sync-status"))
                            .subtitle(phase_text)
                            .leading(ui::Leading::Tile(IconName::Sync, signal)),
                        ui::ListRow::new(common::t("settings-sync-last")).value(last),
                        ui::ListRow::new(common::t("settings-sync-pending")).value(
                            if status.pending_changes >= 1_000 {
                                common::t("settings-sync-pending-many")
                            } else {
                                crate::format::integer(i64::from(status.pending_changes))
                            },
                        ),
                    ]
                    .into_iter()
                    .chain(failed_row)
                    .collect(),
                ));
                if status.storage_full {
                    children.push(
                        ui::Banner::new(
                            ui::Signal::Excess,
                            IconName::Alert,
                            common::t("settings-sync-storage-full"),
                        )
                        .into_element(),
                    );
                }
                match status.phase {
                    SyncPhase::UpdateRequired => children.push(
                        ui::Banner::new(
                            ui::Signal::Excess,
                            IconName::Alert,
                            common::t("settings-sync-update"),
                        )
                        .into_element(),
                    ),
                    SyncPhase::SignInRequired => children.push(
                        ui::Banner::new(
                            ui::Signal::Excess,
                            IconName::Lock,
                            common::t("sync-sign-in-required"),
                        )
                        .action(common::t("me-sign-in"), move || {
                            nav.write().open(Sheet::SignIn);
                        })
                        .into_element(),
                    ),
                    SyncPhase::NotSignedIn
                    | SyncPhase::Idle
                    | SyncPhase::Syncing
                    | SyncPhase::Offline
                    | SyncPhase::Failing { .. } => {}
                }
                children.push(
                    ui::Button::secondary(common::t("settings-sync-now"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Sync)
                        .loading(matches!(status.phase, SyncPhase::Syncing))
                        .enabled(!matches!(
                            status.phase,
                            SyncPhase::UpdateRequired | SyncPhase::SignInRequired
                        ))
                        .on_press(move || sync_core.sync_now())
                        .into_element(),
                );
                if let Some(due) = view.deletion_due_at_ms {
                    children.push(
                        ui::Banner::new(
                            ui::Signal::Excess,
                            IconName::Alert,
                            t!(
                                "settings-delete-scheduled",
                                date = super::settings::day_of(due, &core)
                            ),
                        )
                        .action(common::t("settings-delete-open"), move || {
                            nav.write()
                                .push(Route::Settings(Some(Section::DeleteAccount)));
                        })
                        .into_element(),
                    );
                }
                children.push(Identities.into_element());
                children.push(Devices.into_element());
                children.extend(group(
                    "settings-sign-out",
                    vec![
                        ui::ListRow::new(common::t("settings-sign-out-here"))
                            .leading(ui::Leading::Icon(IconName::Logout))
                            .on_press(move || confirm.set(Some(false))),
                        ui::ListRow::new(common::t("settings-sign-out-everywhere"))
                            .leading(ui::Leading::Icon(IconName::Logout))
                            .on_press(move || confirm.set(Some(true))),
                    ],
                ));
            }
            other => {
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            ui::EmptyState::new(
                                common::t(match other {
                                    AuthState::AccountDeleted => "settings-account-deleted-title",
                                    AuthState::SignInRequired { .. } => {
                                        "settings-account-expired-title"
                                    }
                                    _ => "settings-account-none-title",
                                }),
                                common::t(other.message_id()),
                            )
                            .art(ui::EmptyArt::Icon(IconName::Profile))
                            .action(
                                common::t("me-sign-in"),
                                Some(IconName::Profile),
                                move || {
                                    nav.write().open(Sheet::SignIn);
                                },
                            )
                            .note(common::t("settings-account-optional")),
                        )
                        .into_element(),
                );
                children.extend(group(
                    "settings-this-device",
                    vec![
                        ui::ListRow::new(common::t("settings-erase-local"))
                            .subtitle(common::t("settings-erase-local-detail"))
                            .leading(ui::Leading::Icon(IconName::Trash))
                            .destructive(true)
                            .on_press(move || confirm_erase.set(true)),
                    ],
                ));
            }
        }
        let unsynced = match &*progress.read() {
            Action::Failed(error) if error.id == myos_app::ErrorId::UnsyncedChanges => {
                Some(error.clone())
            }
            _ => None,
        };
        if let Some(error) = unsynced {
            let out = core.clone();
            let erase_action = action.clone();
            let export_action = action.clone();
            let cancel_action = action.clone();
            children.push(
                ui::Dialog::new(
                    common::t("settings-unsynced-title"),
                    crate::messages::error_text(&error),
                    common::t("settings-unsynced-erase"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Trash)
                .content(
                    ui::Button::secondary(common::t("settings-unsynced-export"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Download)
                        .expanded()
                        .height(Size::auto())
                        .on_press(move || {
                            export_action.set(Action::Idle);
                            nav.write().push(Route::Settings(Some(Section::Export)));
                        }),
                )
                .on_confirm(move || {
                    out.sign_out(
                        leaving_everywhere(),
                        myos_app::LocalData::Erase,
                        &erase_action,
                    );
                })
                .cancel(common::t("action-cancel"), move || {
                    cancel_action.set(Action::Idle);
                })
                .into_element(),
            );
        } else if let Some(error) = action_error(&progress.read()) {
            children.push(error);
        }
        if let Some(everywhere) = confirm() {
            let out = core.clone();
            let action = action.clone();
            let erase = erase_too();
            children.push(
                ui::Dialog::new(
                    common::t(if everywhere {
                        "settings-sign-out-everywhere-title"
                    } else {
                        "settings-sign-out-here-title"
                    }),
                    common::t(if everywhere {
                        "settings-sign-out-everywhere-body"
                    } else {
                        "settings-sign-out-here-body"
                    }),
                    common::t("settings-sign-out-confirm"),
                )
                .icon(IconName::Logout)
                .content(
                    ui::ListRow::new(common::t("settings-sign-out-erase"))
                        .subtitle(common::t("settings-sign-out-erase-detail"))
                        .trailing(ui::Trailing::Switch(erase))
                        .on_press(move || erase_too.toggle()),
                )
                .on_confirm(move || {
                    confirm.set(None);
                    leaving_everywhere.set(everywhere);
                    // Read at press time: the dialog may keep the closure
                    // of the render before the switch moved.
                    out.sign_out(
                        everywhere,
                        if erase_too() {
                            myos_app::LocalData::EraseIfSynced
                        } else {
                            myos_app::LocalData::Keep
                        },
                        &action,
                    );
                })
                .cancel(common::t("action-cancel"), move || confirm.set(None))
                .into_element(),
            );
        }
        if confirm_erase() {
            let out = core;
            children.push(
                ui::Dialog::new(
                    common::t("settings-erase-local-title"),
                    common::t("settings-erase-local-body"),
                    common::t("settings-erase-local"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Trash)
                .on_confirm(move || {
                    confirm_erase.set(false);
                    out.sign_out(false, myos_app::LocalData::Erase, &action);
                })
                .cancel(common::t("action-cancel"), move || confirm_erase.set(false))
                .into_element(),
            );
        }
        framed(self.0, Section::Account, children)
    }
}

/// The ways to sign in: each one with when it was added, removing one
/// (never the last), adding Google or Apple where the device signs in
/// natively, adding an email address.
#[derive(Clone, PartialEq)]
struct Identities;

impl Component for Identities {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let core = shell.core().clone();
        let (slot, identities) =
            use_observable(|| Observable::new(Remote::<Vec<IdentityInfo>>::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut remove = use_state(|| None::<IdentityInfo>);
        // The change tried last, run again once the owner confirmed.
        let mut retry = use_state(|| None::<ui::Action>);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.account().load_identities(&slot)
        });
        let now = core.now().as_millisecond();
        let mut children = vec![
            ui::SectionHeader::new(common::t("settings-identities").to_uppercase()).into_element(),
        ];
        let retry_core = core.clone();
        let retry_slot = slot.clone();
        if let Some(status) = remote_status(&identities.read(), now, move || {
            retry_core.account().load_identities(&retry_slot);
        }) {
            children.push(status);
        }
        let list = identities.read().data().cloned().unwrap_or_default();
        let only = list.len() <= 1;
        let mut group = ui::ListGroup::new();
        for identity in &list {
            let identity_for = identity.clone();
            group = group.row(
                ui::ListRow::new(identity_name(identity.kind))
                    .subtitle(t!(
                        "settings-identity-added",
                        date = super::settings::day_of(identity.created_at_ms, &core)
                    ))
                    .trailing(if only {
                        ui::Trailing::None
                    } else {
                        ui::Trailing::Element(
                            ui::Button::plain(common::t("settings-identity-remove"))
                                .size(ui::ButtonSize::Small)
                                .on_press(move || remove.set(Some(identity_for.clone())))
                                .into_element(),
                        )
                    }),
            );
        }
        let has = |kind: IdentityKind| list.iter().any(|identity| identity.kind == kind);
        for method in core.sign_in_methods() {
            let kind = match method {
                SignInMethod::Google => IdentityKind::Google,
                SignInMethod::Apple => IdentityKind::Apple,
                // Browser flows give a code the server only takes to sign
                // in, never to link.
                SignInMethod::GoogleBrowser | SignInMethod::AppleBrowser => continue,
            };
            if has(kind) || identities.read().data().is_none() {
                continue;
            }
            let link_core = core.clone();
            let link_slot = slot.clone();
            let action = action.clone();
            group = group.row(
                ui::ListRow::new(t!("settings-identity-add", name = identity_name(kind)))
                    .leading(ui::Leading::Icon(IconName::Plus))
                    .on_press(move || {
                        let core = link_core.clone();
                        let slot = link_slot.clone();
                        let action = action.clone();
                        let link = ui::Action::new(move || {
                            let slot = slot.clone();
                            core.perform(&action, move |app| {
                                let linked = app.account().link_provider(method).map(drop);
                                app.account().load_identities(&slot);
                                linked
                            });
                        });
                        retry.set(Some(link.clone()));
                        link.call();
                    }),
            );
        }
        if identities.read().data().is_some() {
            group = group.row(
                ui::ListRow::new(common::t("settings-identity-add-email"))
                    .leading(ui::Leading::Icon(IconName::Plus))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || nav.write().open(Sheet::LinkEmail)),
            );
        }
        children.push(group.into_element());
        if let Some(shown) = super::reauth::confirm_or_error(&progress.read(), &action, retry) {
            children.push(shown);
        }
        if let Some(identity) = remove.read().clone() {
            let unlink = core;
            let unlink_slot = slot;
            let id = identity.id;
            children.push(
                ui::Dialog::new(
                    t!(
                        "settings-identity-remove-title",
                        name = identity_name(identity.kind)
                    ),
                    common::t("settings-identity-remove-body"),
                    common::t("settings-identity-remove"),
                )
                .kind(ui::DialogKind::Destructive)
                .on_confirm(move || {
                    remove.set(None);
                    let core = unlink.clone();
                    let slot = unlink_slot.clone();
                    let action = action.clone();
                    let drop_identity = ui::Action::new(move || {
                        let slot = slot.clone();
                        core.perform(&action, move |app| {
                            let unlinked = app.account().unlink(id);
                            app.account().load_identities(&slot);
                            unlinked
                        });
                    });
                    retry.set(Some(drop_identity.clone()));
                    drop_identity.call();
                })
                .cancel(common::t("action-cancel"), move || remove.set(None))
                .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(children)
    }
}

/// The devices signed in to the account, this one marked; signing another
/// one out.
#[derive(Clone, PartialEq)]
struct Devices;

impl Component for Devices {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (slot, sessions) = use_observable(|| Observable::new(Remote::<Vec<SessionInfo>>::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.account().load_sessions(&slot)
        });
        let now = core.now().as_millisecond();
        let mut children = vec![
            ui::SectionHeader::new(common::t("settings-devices").to_uppercase()).into_element(),
        ];
        let retry_core = core.clone();
        let retry_slot = slot.clone();
        if let Some(status) = remote_status(&sessions.read(), now, move || {
            retry_core.account().load_sessions(&retry_slot);
        }) {
            children.push(status);
        }
        let mut list = sessions.read().data().cloned().unwrap_or_default();
        list.sort_by_key(|session| (!session.current, std::cmp::Reverse(session.last_seen_at_ms)));
        if !list.is_empty() {
            let mut group = ui::ListGroup::new();
            for session in list {
                let name = session
                    .device_name
                    .clone()
                    .unwrap_or_else(|| platform_name(session.platform));
                let detail = if session.current {
                    t!("settings-device-this", os = platform_name(session.platform))
                } else {
                    t!(
                        "settings-device-seen",
                        os = platform_name(session.platform),
                        ago = ago(session.last_seen_at_ms, now)
                    )
                };
                let end_core = core.clone();
                let end_slot = slot.clone();
                let action = action.clone();
                let id = session.id;
                group = group.row(
                    ui::ListRow::new(name)
                        .subtitle(detail)
                        .leading(ui::Leading::Icon(IconName::Profile))
                        .trailing(if session.current {
                            ui::Trailing::Element(
                                ui::Tag::new(
                                    ui::Signal::Positive,
                                    common::t("settings-device-current"),
                                )
                                .into_element(),
                            )
                        } else {
                            ui::Trailing::Element(
                                ui::Button::plain(common::t("settings-device-end"))
                                    .size(ui::ButtonSize::Small)
                                    .on_press(move || {
                                        let slot = end_slot.clone();
                                        end_core.perform(&action, move |app| {
                                            let ended = app.account().end_session(id);
                                            app.account().load_sessions(&slot);
                                            ended
                                        });
                                    })
                                    .into_element(),
                            )
                        }),
                );
            }
            children.push(group.into_element());
        }
        if let Some(error) = action_error(&progress.read()) {
            children.push(error);
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(children)
    }
}

/// Add an email address as a way to sign in: the address, then the mailed
/// code.
#[derive(Clone, PartialEq)]
pub struct LinkEmailSheet;

impl Component for LinkEmailSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let email = use_state(String::new);
        let typed_code = use_state(String::new);
        let (mail, sending) = use_observable(|| Observable::new(Action::Idle));
        let (verify, verifying) = use_observable(|| Observable::new(Action::Idle));
        let mut retry = use_state(|| None::<ui::Action>);
        let verify_for_press = verify.clone();
        let sent = matches!(*sending.read(), Action::Done);
        use_side_effect(move || {
            if matches!(*verifying.read(), Action::Done) {
                nav.write().close();
            }
        });
        let core = shell.core().clone();
        let mut content = vec![
            ui::TextField::new(email)
                .label(common::t("settings-link-email-address"))
                .placeholder(common::t("settings-link-email-hint"))
                .enabled(!sent)
                .into_element(),
        ];
        if sent {
            content.push(
                ui::TextField::new(typed_code)
                    .label(common::t("settings-link-email-code"))
                    .into_element(),
            );
            content.push(
                ui::Button::primary(common::t("settings-link-email-verify"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .loading(matches!(*verifying.read(), Action::Running))
                    .on_press(move || {
                        let core = core.clone();
                        let verify = verify_for_press.clone();
                        let add = ui::Action::new(move || {
                            let email = email.read().clone();
                            let mailed = typed_code.read().clone();
                            core.perform(&verify, move |app| {
                                app.account().link_email(&email, &mailed).map(drop)
                            });
                        });
                        retry.set(Some(add.clone()));
                        add.call();
                    })
                    .into_element(),
            );
        } else {
            content.push(
                ui::Button::primary(common::t("settings-link-email-send"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .loading(matches!(*sending.read(), Action::Running))
                    .on_press(move || {
                        let email = email.read().clone();
                        core.perform(&mail, move |app| app.account().start_link_email(&email));
                    })
                    .into_element(),
            );
        }
        if let Some(error) = action_error(&sending.read()) {
            content.push(error);
        }
        if let Some(shown) = super::reauth::confirm_or_error(&verifying.read(), &verify, retry) {
            content.push(shown);
        }
        ui::Sheet::new()
            .title(common::t("settings-identity-add-email"))
            .subtitle(common::t("settings-link-email-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .children(content),
            )
            .into_element()
    }
}

/// A7: the health store (Health Connect, Apple Health) in each of its
/// states: allow access, import now, write the weigh-ins back.
#[derive(Clone, PartialEq)]
pub struct HealthSection(pub Frame);

impl Component for HealthSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let strava_offered = super::strava::use_strava_offered();
        let core = shell.core().clone();
        let availability = use_data(|core| core.health().availability());
        let (access, accessing) = use_observable(|| Observable::new(Action::Idle));
        let (import, importing) = use_observable(|| Observable::new(Action::Idle));
        let (export, exporting) = use_observable(|| Observable::new(Action::Idle));
        let available = availability() == HealthAvailability::Available;
        let signal = if available {
            ui::Signal::Positive
        } else {
            ui::Signal::Neutral
        };
        let mut children = vec![
            ui::Card::new()
                .width(Size::fill())
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .cross_align(Alignment::Center)
                        .spacing(ui::Space::MD)
                        .child(
                            rect()
                                .width(Size::flex(1.))
                                .spacing(ui::Space::XS)
                                .child(
                                    ui::Text::new(common::t("settings-health-store"))
                                        .role(ui::TextRole::CardTitle),
                                )
                                .child(
                                    ui::Text::new(common::t(availability().message_id()))
                                        .role(ui::TextRole::Detail)
                                        .tone(ui::Tone::Muted),
                                ),
                        )
                        .child(
                            ui::Tag::new(
                                signal,
                                common::t(if available {
                                    "settings-health-short-available"
                                } else {
                                    "settings-health-not-connected"
                                }),
                            )
                            .dot(true),
                        ),
                )
                .into_element(),
        ];
        if available {
            let access_core = core.clone();
            let import_core = core.clone();
            let export_core = core;
            children.extend(group(
                "settings-health-actions",
                vec![
                    ui::ListRow::new(common::t("settings-health-allow"))
                        .subtitle(common::t("settings-health-allow-detail"))
                        .leading(ui::Leading::Icon(IconName::Lock))
                        .trailing(ui::Trailing::Element(
                            ui::Button::secondary(common::t(
                                if matches!(*accessing.read(), Action::Done) {
                                    "connect-done"
                                } else {
                                    "connect-allow"
                                },
                            ))
                            .size(ui::ButtonSize::Small)
                            .loading(matches!(*accessing.read(), Action::Running))
                            .on_press(move || {
                                access_core.perform(&access, |app| {
                                    app.health().request_access().map(drop)
                                });
                            })
                            .into_element(),
                        )),
                    ui::ListRow::new(common::t("settings-health-import"))
                        .subtitle(common::t("settings-health-import-detail"))
                        .leading(ui::Leading::Icon(IconName::Download))
                        .trailing(ui::Trailing::Element(
                            ui::Button::secondary(common::t("settings-health-import-now"))
                                .size(ui::ButtonSize::Small)
                                .loading(matches!(*importing.read(), Action::Running))
                                .on_press(move || {
                                    import_core
                                        .perform(&import, |app| app.health().import().map(drop));
                                })
                                .into_element(),
                        )),
                    ui::ListRow::new(common::t("settings-health-export"))
                        .subtitle(common::t("settings-health-export-detail"))
                        .leading(ui::Leading::Icon(IconName::Upload))
                        .trailing(ui::Trailing::Element(
                            ui::Button::secondary(common::t("settings-health-export-now"))
                                .size(ui::ButtonSize::Small)
                                .loading(matches!(*exporting.read(), Action::Running))
                                .on_press(move || {
                                    export_core.perform(&export, |app| {
                                        app.health().export_weights().map(drop)
                                    });
                                })
                                .into_element(),
                        )),
                ],
            ));
            for (state, done) in [
                (&*importing.read(), "settings-health-imported"),
                (&*exporting.read(), "settings-health-exported"),
            ] {
                if matches!(state, Action::Done) {
                    children.push(
                        ui::Banner::new(ui::Signal::Positive, IconName::Check, common::t(done))
                            .into_element(),
                    );
                }
            }
            for state in [&*accessing.read(), &*importing.read(), &*exporting.read()] {
                if let Some(error) = action_error(state) {
                    children.push(error);
                }
            }
        }
        if strava_offered {
            children.push(super::strava::StravaCard(super::strava::Place::Settings).into_element());
        }
        children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("settings-health-dedupe"),
            )
            .into_element(),
        );
        children.push(note(common::t("settings-health-reads")));
        // History kept in another app comes in from its exported file.
        let mut nav = use_nav();
        children.extend(group(
            "settings-import-files",
            vec![
                ui::ListRow::new(common::t("settings-import-file"))
                    .subtitle(common::t("settings-import-file-detail"))
                    .leading(ui::Leading::Icon(IconName::Upload))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || nav.write().open_import()),
            ],
        ));
        framed(self.0, Section::Health, children)
    }
}

/// Where an export stands.
#[derive(Debug, Clone, PartialEq)]
enum Export {
    Idle,
    Saving,
    Done(SaveOutcome),
}

/// What A9 prepares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFormat {
    /// Readable CSV files of chosen categories, in a `.zip`.
    Csv,
    /// The encrypted copy of everything (`.myos`).
    Encrypted,
}

/// A9: CSV files of chosen categories, or an encrypted copy of everything.
///
/// Both go through the system's save dialog; signed in, what the server
/// keeps about the account follows.
#[derive(Clone, PartialEq)]
pub struct ExportSection(pub Frame);

impl Component for ExportSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (_, auth) = use_observable(move || core.auth_state());
        let mut format = use_state(|| ExportFormat::Csv);
        let last_export = use_data(|core| core.account().last_export().ok().flatten());
        let mut children = vec![
            ui::SectionHeader::new(common::t("settings-export-format").to_uppercase())
                .into_element(),
            ui::SegmentedControl::new(
                vec![
                    common::t("settings-export-csv").into(),
                    common::t("settings-export-encrypted").into(),
                ],
                usize::from(format() == ExportFormat::Encrypted),
            )
            .on_select(move |index: usize| {
                format.set(if index == 0 {
                    ExportFormat::Csv
                } else {
                    ExportFormat::Encrypted
                });
            })
            .into_element(),
        ];
        if let Some(last) = last_export() {
            children.push(note(last_export_text(last, shell.core())));
        }
        children.push(match format() {
            ExportFormat::Csv => CsvExport.into_element(),
            ExportFormat::Encrypted => EncryptedExport.into_element(),
        });
        children.push(note(common::t("settings-export-private")));
        if matches!(*auth.read(), AuthState::SignedIn(_)) {
            children.push(ServerExport.into_element());
        }
        framed(self.0, Section::Export, children)
    }
}

/// A period of history to export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportPeriod {
    All,
    Year,
    Quarter,
    Month,
}

impl ExportPeriod {
    const ALL: [Self; 4] = [Self::All, Self::Year, Self::Quarter, Self::Month];

    /// First day exported, as of `today`.
    fn since(self, today: jiff::civil::Date) -> Option<jiff::civil::Date> {
        let span = match self {
            Self::All => return None,
            Self::Year => jiff::Span::new().years(1),
            Self::Quarter => jiff::Span::new().months(3),
            Self::Month => jiff::Span::new().months(1),
        };
        today.checked_sub(span).ok()
    }

    const fn label(self) -> &'static str {
        match self {
            Self::All => "settings-export-period-all",
            Self::Year => "settings-export-period-year",
            Self::Quarter => "settings-export-period-quarter",
            Self::Month => "settings-export-period-month",
        }
    }
}

/// The name of an exportable category in A9.
fn export_category_name(category: myos_store::Category) -> String {
    common::t(match category {
        myos_store::Category::Training => "settings-export-training",
        myos_store::Category::Body => "settings-export-body",
        myos_store::Category::Diet => "settings-export-diet",
        myos_store::Category::Wellbeing => "settings-export-wellbeing",
        myos_store::Category::Cycle => "settings-export-cycle",
        myos_store::Category::Settings => "settings-export-settings",
        myos_store::Category::Practice => "settings-export-practice",
    })
}

/// A9's "Último export: 2 nov · CSV · 3,4 MB".
fn last_export_text(
    last: myos_app::data_export::LastExport,
    core: &crate::context::Core,
) -> String {
    let day = super::settings::day_of(last.at_ms, core);
    t!(
        "settings-export-last",
        day = day,
        kind = common::t(match last.kind {
            ExportKind::Csv => "settings-export-csv",
            ExportKind::Encrypted => "settings-export-encrypted",
        }),
        size = crate::format::file_size(last.bytes)
    )
}

/// Keep the export's size once the dialog saved it (A9's "Último export").
fn remember_export(
    shell: &crate::context::Shell,
    outcome: SaveOutcome,
    kind: ExportKind,
    bytes: u64,
) {
    if outcome == SaveOutcome::Saved
        && let Err(err) = shell.core().account().record_export(kind, bytes)
    {
        log::warn!("the last export was not kept: {err}");
    }
}

/// The outcome of the save dialog as a banner.
fn save_banner(outcome: SaveOutcome) -> Element {
    let (signal, icon, id) = match outcome {
        SaveOutcome::Saved => (
            ui::Signal::Positive,
            IconName::Check,
            "settings-export-saved",
        ),
        SaveOutcome::Cancelled => (
            ui::Signal::Neutral,
            IconName::Info,
            "settings-export-cancelled",
        ),
        SaveOutcome::Unavailable => (
            ui::Signal::Excess,
            IconName::Alert,
            "settings-export-unavailable",
        ),
        SaveOutcome::Failed => (
            ui::Signal::Excess,
            IconName::Alert,
            "settings-export-failed",
        ),
    };
    ui::Banner::new(signal, icon, common::t(id)).into_element()
}

/// A9 "CSV (planilla)": which categories, the period, then the file.
#[derive(Clone, PartialEq)]
struct CsvExport;

impl Component for CsvExport {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut chosen = use_state(|| {
            vec![
                myos_store::Category::Training,
                myos_store::Category::Body,
                myos_store::Category::Diet,
                myos_store::Category::Wellbeing,
            ]
        });
        let mut period = use_state(|| ExportPeriod::All);
        let mut missing = use_state(|| false);
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut export = use_state(|| Export::Idle);
        let mut target = use_state(|| None::<(std::path::PathBuf, String)>);
        let size = use_hook(|| Arc::new(AtomicU64::new(0)));
        let prepare_size = size.clone();
        let start = use_data(|core| {
            core.account()
                .history_start(&myos_app::data_export::PERSONAL)
                .ok()
                .flatten()
        });
        use_side_effect({
            let shell = shell.clone();
            move || {
                let prepared = target.peek().clone();
                if matches!(*progress.read(), Action::Done)
                    && let Some((path, name)) = prepared
                {
                    target.set(None);
                    export.set(Export::Saving);
                    let outcome = shell.platform().save_file(&path, &name, "application/zip");
                    let shell = shell.clone();
                    let bytes = size.load(Ordering::Relaxed);
                    spawn(async move {
                        let outcome = outcome.recv_async().await.unwrap_or(SaveOutcome::Failed);
                        remember_export(&shell, outcome, ExportKind::Csv, bytes);
                        export.set(Export::Done(outcome));
                    });
                }
            }
        });
        let rows: Vec<ui::ListRow> = myos_app::data_export::PERSONAL
            .into_iter()
            .map(|category| {
                ui::ListRow::new(export_category_name(category))
                    .trailing(ui::Trailing::Check(chosen.read().contains(&category)))
                    .on_press(move || {
                        // Read when pressed: rows keep their first handler.
                        let mut chosen = chosen.write();
                        if let Some(at) = chosen.iter().position(|item| *item == category) {
                            chosen.remove(at);
                        } else {
                            chosen.push(category);
                        }
                        missing.set(false);
                    })
            })
            .collect();
        let mut children = super::settings::group("settings-export-include", rows);
        if missing() {
            children.push(
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    common::t("settings-export-none-chosen"),
                )
                .into_element(),
            );
        }
        children.push(
            ui::SectionHeader::new(common::t("settings-export-period").to_uppercase())
                .into_element(),
        );
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(ExportPeriod::ALL.into_iter().map(|choice| {
                    ui::Chip::new(common::t(choice.label()))
                        .kind(if period() == choice {
                            ui::ChipKind::Selected
                        } else {
                            ui::ChipKind::Neutral
                        })
                        .on_press(move || period.set(choice))
                        .into_element()
                }))
                .into_element(),
        );
        let today = shell.core().today();
        let reach = match (period().since(today), start()) {
            (None, Some(first)) => t!(
                "settings-export-since-start",
                month = crate::format::month_short(first),
                year = first.year().to_string()
            ),
            (None, None) => common::t("settings-export-no-history"),
            (Some(since), _) => t!(
                "settings-export-since",
                day = crate::format::day_month(since)
            ),
        };
        children.push(note(reach));
        let busy = matches!(*progress.read(), Action::Running) || *export.read() == Export::Saving;
        let prepare = shell;
        children.push(
            ui::Button::primary(common::t("settings-export-prepare"))
                .size(ui::ButtonSize::Large)
                .icon(IconName::Upload)
                .expanded()
                .loading(busy)
                .on_press(move || {
                    let categories = chosen.read().clone();
                    if categories.is_empty() {
                        missing.set(true);
                        prepare.haptic(Haptic::Warning);
                        return;
                    }
                    export.set(Export::Idle);
                    let today = prepare.core().today();
                    let since = period.peek().since(today);
                    let name = format!("myos-{today}.zip");
                    let path = prepare.platform().scratch_dir().join(&name);
                    target.set(Some((path.clone(), name)));
                    let written = prepare_size.clone();
                    prepare.core().perform(&action, move |app| {
                        app.account()
                            .export_csv(&categories, since, &path)
                            .map(|summary| written.store(summary.bytes, Ordering::Relaxed))
                    });
                })
                .into_element(),
        );
        if let Some(error) = action_error(&progress.read()) {
            children.push(error);
        }
        if let Export::Done(outcome) = export.read().clone() {
            children.push(save_banner(outcome));
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(children)
            .into_element()
    }
}

/// A9 "Copia cifrada": everything on this device behind a passphrase.
/// Also offered in place where a device's data is about to be erased.
#[derive(Clone, PartialEq)]
pub(crate) struct EncryptedExport;

impl Component for EncryptedExport {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let passphrase = use_state(String::new);
        let repeat = use_state(String::new);
        let mut problem = use_state(|| None::<&'static str>);
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut export = use_state(|| Export::Idle);
        let mut target = use_state(|| None::<(std::path::PathBuf, String)>);
        let size = use_hook(|| Arc::new(AtomicU64::new(0)));
        let prepare_size = size.clone();
        // Once the file is written, the user picks where it goes.
        use_side_effect({
            let shell = shell.clone();
            move || {
                let prepared = target.peek().clone();
                if matches!(*progress.read(), Action::Done)
                    && let Some((path, name)) = prepared
                {
                    target.set(None);
                    export.set(Export::Saving);
                    let outcome =
                        shell
                            .platform()
                            .save_file(&path, &name, "application/octet-stream");
                    let shell = shell.clone();
                    let bytes = size.load(Ordering::Relaxed);
                    spawn(async move {
                        let outcome = outcome.recv_async().await.unwrap_or(SaveOutcome::Failed);
                        remember_export(&shell, outcome, ExportKind::Encrypted, bytes);
                        export.set(Export::Done(outcome));
                    });
                }
            }
        });
        let minimum = myos_store::MIN_PASSPHRASE_CHARS;
        let mut children = vec![
            ui::Card::new()
                .width(Size::fill())
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .spacing(ui::Space::MD)
                        .child(
                            ui::Icon::new(IconName::Lock)
                                .size(32.)
                                .color(ui::use_theme().palette.accent),
                        )
                        .child(
                            rect()
                                .width(Size::flex(1.))
                                .spacing(ui::Space::XS)
                                .child(
                                    ui::Text::new(common::t("settings-export-what"))
                                        .role(ui::TextRole::CardTitle),
                                )
                                .child(
                                    ui::Text::new(common::t("settings-export-what-body"))
                                        .role(ui::TextRole::Detail)
                                        .tone(ui::Tone::Muted),
                                ),
                        ),
                )
                .into_element(),
            ui::TextField::new(passphrase)
                .label(common::t("settings-export-passphrase"))
                .helper(t!(
                    "settings-export-passphrase-help",
                    count = minimum as i64
                ))
                .secret(common::t("settings-show"), common::t("settings-hide"))
                .error(
                    (problem() == Some("short"))
                        .then(|| t!("settings-export-passphrase-short", count = minimum as i64)),
                )
                .into_element(),
            ui::TextField::new(repeat)
                .label(common::t("settings-export-repeat"))
                .secret(common::t("settings-show"), common::t("settings-hide"))
                .error(
                    (problem() == Some("mismatch")).then(|| common::t("settings-export-mismatch")),
                )
                .into_element(),
            note(common::t("settings-export-passphrase-note")),
        ];
        let busy = matches!(*progress.read(), Action::Running) || *export.read() == Export::Saving;
        let prepare_shell = shell;
        children.push(
            ui::Button::primary(common::t("settings-export-prepare"))
                .size(ui::ButtonSize::Large)
                .icon(IconName::Upload)
                .expanded()
                .loading(busy)
                .on_press(move || {
                    let typed = passphrase.read().clone();
                    if typed.chars().count() < minimum {
                        problem.set(Some("short"));
                        prepare_shell.haptic(Haptic::Warning);
                        return;
                    }
                    if *repeat.read() != typed {
                        problem.set(Some("mismatch"));
                        prepare_shell.haptic(Haptic::Warning);
                        return;
                    }
                    problem.set(None);
                    export.set(Export::Idle);
                    let name = format!("myos-{}.myos", prepare_shell.core().today());
                    let path = prepare_shell.platform().scratch_dir().join(&name);
                    target.set(Some((path.clone(), name)));
                    let written = prepare_size.clone();
                    prepare_shell.core().perform(&action, move |app| {
                        app.account()
                            .export_local(&path, &typed)
                            .map(|bytes| written.store(bytes, Ordering::Relaxed))
                    });
                })
                .into_element(),
        );
        if let Some(error) = action_error(&progress.read()) {
            children.push(error);
        }
        if let Export::Done(outcome) = export.read().clone() {
            children.push(save_banner(outcome));
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(children)
            .into_element()
    }
}

/// What the server keeps about the account (A9, signed in).
#[derive(Clone, PartialEq)]
struct ServerExport;

impl Component for ServerExport {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (slot, export) = use_observable(|| Observable::new(Remote::<AccountExport>::Idle));
        let mut children = vec![
            ui::SectionHeader::new(common::t("settings-server-export").to_uppercase())
                .into_element(),
            note(common::t("settings-server-export-body")),
        ];
        let load_core = core.clone();
        let load_slot = slot.clone();
        let loading = matches!(*export.read(), Remote::Loading { .. });
        match &*export.read() {
            Remote::Idle => children.push(
                ui::Button::secondary(common::t("settings-server-export-load"))
                    .size(ui::ButtonSize::Medium)
                    .on_press(move || load_core.account().load_server_export(&load_slot))
                    .into_element(),
            ),
            remote => {
                let retry_core = core.clone();
                let retry_slot = slot;
                if let Some(status) =
                    remote_status(remote, core.now().as_millisecond(), move || {
                        retry_core.account().load_server_export(&retry_slot);
                    })
                {
                    children.push(status);
                }
                if let Some(data) = remote.data() {
                    let count = |value: usize| crate::format::integer(value as i64);
                    children.push(
                        ui::ListGroup::new()
                            .row(
                                ui::ListRow::new(common::t("settings-server-created"))
                                    .value(super::settings::day_of(data.created_at_ms, &core)),
                            )
                            .row(
                                ui::ListRow::new(common::t("settings-identities"))
                                    .value(count(data.identities.len())),
                            )
                            .row(
                                ui::ListRow::new(common::t("settings-devices"))
                                    .value(count(data.sessions.len())),
                            )
                            .row(
                                ui::ListRow::new(common::t("settings-professionals"))
                                    .value(count(data.links.len())),
                            )
                            .row(
                                ui::ListRow::new(common::t("settings-server-consent"))
                                    .value(count(data.consent_events.len())),
                            )
                            .row(
                                ui::ListRow::new(common::t("settings-server-reads"))
                                    .value(count(data.access_audit.len())),
                            )
                            .row(
                                ui::ListRow::new(common::t("settings-server-rows"))
                                    .value(crate::format::integer(data.synced_rows)),
                            )
                            .into_element(),
                    );
                    children.push(
                        ui::Button::plain(common::t("settings-server-export-load"))
                            .size(ui::ButtonSize::Small)
                            .loading(loading)
                            .on_press(move || load_core.account().load_server_export(&load_slot))
                            .into_element(),
                    );
                }
            }
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(children)
    }
}

/// A10: what deleting removes, the grace period, exporting first, the
/// typed confirmation; scheduled, its date and cancelling it; deleted, what
/// happened.
#[derive(Clone, PartialEq)]
pub struct DeleteSection(pub Frame);

impl Component for DeleteSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut retry = use_state(|| None::<ui::Action>);
        let typed = use_state(String::new);
        let palette = ui::use_theme().palette;
        let state = auth.read().clone();
        let mut children: Vec<Element> = Vec::new();
        match &state {
            AuthState::SignedIn(view) => match view.deletion_due_at_ms {
                Some(due) => {
                    let cancel = core.clone();
                    let cancel_action = action.clone();
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .child(
                                ui::EmptyState::new(
                                    common::t("settings-delete-pending-title"),
                                    t!(
                                        "settings-delete-scheduled",
                                        date = super::settings::day_of(due, &core)
                                    ),
                                )
                                .art(ui::EmptyArt::Icon(IconName::Clock))
                                .action(
                                    common::t("settings-delete-cancel"),
                                    Some(IconName::Check),
                                    move || {
                                        cancel.perform(&cancel_action, |app| {
                                            app.account().cancel_deletion()
                                        });
                                    },
                                ),
                            )
                            .into_element(),
                    );
                    children.push(note(common::t("settings-delete-pending-note")));
                }
                None => {
                    children.push(
                        rect()
                            .width(Size::px(48.))
                            .height(Size::px(48.))
                            .corner_radius(24.)
                            .center()
                            .background(ui::Signal::Excess.surface(palette))
                            .child(
                                ui::Icon::new(IconName::Alert)
                                    .size(24.)
                                    .color(palette.excess),
                            )
                            .into_element(),
                    );
                    children.push(
                        ui::Text::new(common::t("settings-delete-heading"))
                            .role(ui::TextRole::Title2)
                            .into_element(),
                    );
                    for id in [
                        "settings-delete-history",
                        "settings-delete-routines",
                        "settings-delete-professionals",
                    ] {
                        children.push(
                            rect()
                                .width(Size::fill())
                                .horizontal()
                                .content(Content::flex())
                                .spacing(ui::Space::SM)
                                .child(
                                    rect()
                                        .margin((6., 0., 0., 2.))
                                        .width(Size::px(8.))
                                        .height(Size::px(8.))
                                        .corner_radius(4.)
                                        .background(palette.excess),
                                )
                                .child(
                                    rect().width(Size::flex(1.)).child(
                                        ui::Text::new(common::t(id))
                                            .role(ui::TextRole::Body)
                                            .tone(ui::Tone::Muted),
                                    ),
                                )
                                .into_element(),
                        );
                    }
                    children.push(
                        ui::Banner::new(
                            ui::Signal::Neutral,
                            IconName::Info,
                            t!(
                                "settings-delete-grace",
                                days = i64::from(DELETION_GRACE_DAYS)
                            ),
                        )
                        .into_element(),
                    );
                    children.push(
                        ui::Button::secondary(common::t("settings-delete-export-first"))
                            .size(ui::ButtonSize::Medium)
                            .expanded()
                            .on_press(move || {
                                nav.write().replace(Route::Settings(Some(Section::Export)));
                            })
                            .into_element(),
                    );
                    let word = common::t("settings-delete-word");
                    let matches_word = typed.read().trim().to_uppercase() == word.to_uppercase();
                    children.push(
                        ui::TextField::new(typed)
                            .label(t!("settings-delete-type", word = word))
                            .into_element(),
                    );
                    let schedule = core;
                    let schedule_action = action.clone();
                    let ask = ui::Action::new(move || {
                        schedule.perform(&schedule_action, |app| {
                            app.account().schedule_deletion().map(drop)
                        });
                    });
                    if retry.peek().is_none() {
                        retry.set(Some(ask.clone()));
                    }
                    children.push(
                        ui::Button::destructive(common::t("settings-delete-confirm"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .enabled(matches_word)
                            .loading(matches!(*progress.read(), Action::Running))
                            .on_press(move || ask.call())
                            .into_element(),
                    );
                }
            },
            AuthState::AccountDeleted => children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("settings-account-deleted-title"),
                            common::t("auth-account-deleted"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Check)),
                    )
                    .into_element(),
            ),
            _ => children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("settings-delete-no-account-title"),
                            common::t("settings-delete-no-account-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Profile))
                        .action(
                            common::t("settings-erase-local-open"),
                            Some(IconName::Trash),
                            move || nav.write().replace(Route::Settings(Some(Section::Account))),
                        ),
                    )
                    .into_element(),
            ),
        }
        if let Some(shown) = super::reauth::confirm_or_error(&progress.read(), &action, retry) {
            children.push(shown);
        }
        framed(self.0, Section::DeleteAccount, children)
    }
}

/// One package of the license list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    name: &'static str,
    version: &'static str,
}

/// The license list by license, most packages first.
fn licenses() -> Vec<(&'static str, Vec<Package>)> {
    let mut by_license: BTreeMap<&'static str, Vec<Package>> = BTreeMap::new();
    for line in LICENSES.lines() {
        let mut parts = line.split('\t');
        let (Some(name), Some(version), Some(license)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        by_license
            .entry(license)
            .or_default()
            .push(Package { name, version });
    }
    let mut list: Vec<_> = by_license.into_iter().collect();
    list.sort_by_key(|(license, packages)| (std::cmp::Reverse(packages.len()), *license));
    list
}

/// Acerca de: version, not medical advice, where the exercise and food
/// data come from (their licenses and attributions), and the open-source
/// licenses of the app.
#[derive(Clone, PartialEq)]
pub struct AboutSection(pub Frame);

impl Component for AboutSection {
    fn render(&self) -> impl IntoElement {
        let sources = use_data(|core| core.catalog().sources().unwrap_or_default());
        let products = use_data(|core| core.catalog().food_facts().ok().flatten());
        let mut open = use_state(|| None::<&'static str>);
        let mut show_licenses = use_state(|| false);
        let mut children = vec![
            ui::Card::new()
                .width(Size::fill())
                .child(ui::Text::new(common::t("app-name")).role(ui::TextRole::Title2))
                .child(
                    ui::Text::new(t!(
                        "settings-about-version",
                        version = env!("CARGO_PKG_VERSION")
                    ))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
                )
                .into_element(),
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("settings-about-not-medical"),
            )
            .into_element(),
            ui::SectionHeader::new(common::t("settings-about-data").to_uppercase()).into_element(),
        ];
        let sources = sources.read().clone();
        if sources.is_empty() {
            children.push(note(common::t("empty-no-catalog")));
        }
        for source in sources {
            let detail = match &source.version {
                Some(version) => t!(
                    "settings-about-source-detail-version",
                    license = source.license.clone(),
                    version = version.clone()
                ),
                None => t!(
                    "settings-about-source-detail",
                    license = source.license.clone()
                ),
            };
            let mut card = ui::Card::new()
                .width(Size::fill())
                .child(ui::Text::new(source.name.clone()).role(ui::TextRole::BodyStrong))
                .child(
                    ui::Text::new(detail)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Text::new(source.attribution.clone())
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Subtle),
                );
            if let Some(url) = source.url {
                card = card.child(
                    ui::Text::new(url)
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Subtle),
                );
            }
            children.push(card.into_element());
        }
        children.push(note(common::t("settings-about-exercise-images")));
        match products.read().clone() {
            Some(products) => {
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            ui::Text::new(common::t("settings-about-products"))
                                .role(ui::TextRole::BodyStrong),
                        )
                        .child(
                            ui::Text::new(t!(
                                "settings-about-source-detail",
                                license = products.license.unwrap_or_else(|| common::t(
                                    "settings-about-products-license"
                                ))
                            ))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                        )
                        .child(
                            ui::Text::new(products.attribution.unwrap_or_else(|| {
                                common::t("settings-about-products-attribution")
                            }))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Subtle),
                        )
                        .into_element(),
                );
            }
            None => children.push(note(common::t("settings-about-products-none"))),
        }
        let list = licenses();
        let total: usize = list.iter().map(|(_, packages)| packages.len()).sum();
        children.push(
            ui::SectionHeader::new(common::t("settings-about-licenses").to_uppercase())
                .into_element(),
        );
        children.push(
            ui::ListGroup::new()
                .row(
                    ui::ListRow::new(t!("settings-about-packages", count = total as i64))
                        .subtitle(common::t("settings-about-licenses-detail"))
                        .leading(ui::Leading::Icon(IconName::Document))
                        .trailing(ui::Trailing::Element(
                            ui::Icon::new(if show_licenses() {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .size(18.)
                            .into_element(),
                        ))
                        .on_press(move || show_licenses.toggle()),
                )
                .into_element(),
        );
        if show_licenses() {
            let mut group = ui::ListGroup::new();
            for (license, packages) in &list {
                let license = *license;
                let expanded = open() == Some(license);
                group = group.row(
                    ui::ListRow::new(license)
                        .value(crate::format::integer(packages.len() as i64))
                        .on_press(move || {
                            open.set(if expanded { None } else { Some(license) });
                        }),
                );
            }
            children.push(group.into_element());
            if let Some(license) = open()
                && let Some((_, packages)) = list.iter().find(|(name, _)| *name == license)
            {
                children.push(
                    ui::Text::new(
                        packages
                            .iter()
                            .map(|package| format!("{} {}", package.name, package.version))
                            .collect::<Vec<_>>()
                            .join(" · "),
                    )
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted)
                    .into_element(),
                );
            }
        }
        framed(self.0, Section::About, children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The license list names the packages the lock file resolves, at its
    /// versions (`cargo run -p licenses` refreshes it).
    #[test]
    fn the_license_list_matches_the_lock_file() {
        let lock = include_str!("../../../../Cargo.lock");
        let mut locked = std::collections::HashSet::new();
        let mut name = None;
        for line in lock.lines() {
            if let Some(value) = line.strip_prefix("name = ") {
                name = Some(value.trim_matches('"'));
            } else if let Some(value) = line.strip_prefix("version = ")
                && let Some(name) = name.take()
            {
                locked.insert((name, value.trim_matches('"')));
            }
        }
        let list = licenses();
        assert!(
            list.iter()
                .map(|(_, packages)| packages.len())
                .sum::<usize>()
                > 100
        );
        for (license, packages) in list {
            assert_ne!(license, "");
            for package in packages {
                assert!(
                    locked.contains(&(package.name, package.version)),
                    "{} {} is not in Cargo.lock: run `cargo run -p licenses`",
                    package.name,
                    package.version
                );
            }
        }
    }
}
