//! Compartir rutina (R5).
//!
//! What the receiver gets (a copy or following the
//! routine) and whether the loads travel, the link and its QR code shown
//! once, copying it or handing it to the system share sheet, and the links
//! made before with their uses, a limit and revoking them. Links need an
//! account (the server answers them); offline a link works once synced.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::shares::ShareUses;
use myos_app::links::LinkKind;
use myos_app::sharing::ShareLink;
use myos_app::state::Remote;
use myos_app::{Action, AuthState, Observable, SyncPhase};
use myos_core::routine::{RoutineId, RoutineShare, RoutineShareId, ShareMode};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::nav::Sheet;
use crate::platform::Haptic;

/// Use limits offered for a link (`None`: no limit).
const LIMITS: [Option<u32>; 4] = [None, Some(1), Some(5), Some(20)];

/// R5 for one routine.
#[derive(Clone, PartialEq)]
pub struct ShareScreen(pub RoutineId);

impl Component for ShareScreen {
    #[expect(clippy::too_many_lines, reason = "the screen's sections in order")]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let id = self.0;
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (_, sync) = use_observable({
            let core = core;
            move || core.sync_status()
        });
        let routines = use_data(|core| core.training().routine_list());
        let shares = use_data(move |core| core.sharing().shares(id));
        let mut mode = use_state(|| ShareMode::Copy);
        let mut loads = use_state(|| false);
        let mut created = use_state(|| None::<ShareLink>);
        let mut create_error = use_state(|| None::<myos_app::UserError>);
        let top = vec![nav_bar(common::t("share-title")).into_element()];
        let mut children = Vec::new();
        let mut create = None;
        let read = routines.read().clone();
        let Some(card) = read.data().and_then(|view| view.card(id)).cloned() else {
            if let myos_app::Screen::Failed(error) = &read {
                children.push(failed(error, None));
            } else {
                children.push(
                    ui::Card::new()
                        .child(ui::EmptyState::new(
                            common::t("routine-unreadable"),
                            common::t("share-gone-body"),
                        ))
                        .into_element(),
                );
            }
            return page_with(common::PAGE_WIDTH, top, children).into_element();
        };
        children.push(
            rect()
                .width(Size::fill())
                .child(ui::Text::new(card.name.clone()).role(ui::TextRole::Title2))
                .child(
                    ui::Text::new(t!(
                        "link-routine-detail",
                        days = card.days.len() as i64,
                        exercises = i64::from(card.exercises)
                    ))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
                )
                .into_element(),
        );
        let signed_in = matches!(*auth.read(), AuthState::SignedIn(_));
        if !signed_in {
            children.push(
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("share-sign-in-title"),
                            common::t("share-sign-in-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Lock))
                        .action(
                            common::t("me-sign-in"),
                            Some(IconName::Profile),
                            move || {
                                nav.write().open(Sheet::SignIn);
                            },
                        ),
                    )
                    .into_element(),
            );
            return page_with(common::PAGE_WIDTH, top, children).into_element();
        }
        if matches!(sync.read().phase, SyncPhase::Offline) {
            children.push(
                ui::Banner::new(
                    ui::Signal::Neutral,
                    IconName::WifiOff,
                    common::t("share-offline"),
                )
                .into_element(),
            );
        }
        match created.read().clone() {
            Some(link) => {
                let copy_shell = shell.clone();
                let share_shell = shell;
                let url = link.url.clone();
                let shown = url
                    .split_once("://")
                    .map_or(url.as_str(), |(_, rest)| rest)
                    .to_owned();
                let subject = card.name;
                children.push(
                    rect()
                        .width(Size::fill())
                        .center()
                        .child(
                            ui::QrCode::new(link.qr_payload.clone(), common::t("share-qr-name"))
                                .caption(common::t("share-qr-caption")),
                        )
                        .into_element(),
                );
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            rect()
                                .width(Size::fill())
                                .horizontal()
                                .content(Content::flex())
                                .cross_align(Alignment::Center)
                                .spacing(ui::Space::MD)
                                .child(ui::Icon::new(IconName::Link).size(20.))
                                .child(
                                    rect().width(Size::flex(1.)).child(
                                        ui::Text::new(shown)
                                            .role(ui::TextRole::BodyStrong)
                                            .max_lines(1),
                                    ),
                                )
                                .child(
                                    ui::Button::secondary(common::t("share-copy"))
                                        .size(ui::ButtonSize::Small)
                                        .on_press({
                                            let url = url.clone();
                                            move || {
                                                copy_shell.platform().copy_text(&url);
                                                copy_shell.haptic(Haptic::Success);
                                                common::done(common::t("share-copied"));
                                            }
                                        }),
                                ),
                        )
                        .into_element(),
                );
                children.push(
                    ui::Text::new(common::t(match link_mode(&shares.read(), link.share) {
                        Some(ShareMode::Follow) => "share-created-follow",
                        Some(ShareMode::Copy) | None => "share-created-copy",
                    }))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
                );
                children.push(
                    ui::Button::primary(common::t("share-send"))
                        .size(ui::ButtonSize::Large)
                        .icon(IconName::Share)
                        .expanded()
                        .on_press(move || share_shell.platform().share_link(&subject, &url))
                        .into_element(),
                );
                children.push(
                    ui::Button::plain(common::t("share-another"))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || created.set(None))
                        .into_element(),
                );
            }
            None => {
                children.push(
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
                                    ui::Icon::new(IconName::Qr)
                                        .size(40.)
                                        .color(ui::use_theme().palette.accent),
                                )
                                .child(
                                    rect().width(Size::flex(1.)).child(
                                        ui::Text::new(common::t("share-explain"))
                                            .role(ui::TextRole::Body)
                                            .tone(ui::Tone::Muted),
                                    ),
                                ),
                        )
                        .into_element(),
                );
                children.push(
                    ui::SectionHeader::new(common::t("share-what").to_uppercase()).into_element(),
                );
                children.push(
                    ui::SelectOption::new(IconName::Document, common::t("share-mode-copy"))
                        .description(common::t("share-mode-copy-body"))
                        .selected(mode() == ShareMode::Copy)
                        .on_press(move || mode.set(ShareMode::Copy))
                        .into_element(),
                );
                children.push(
                    ui::SelectOption::new(IconName::Sync, common::t("share-mode-follow"))
                        .description(common::t("share-mode-follow-body"))
                        .selected(mode() == ShareMode::Follow)
                        .on_press(move || mode.set(ShareMode::Follow))
                        .into_element(),
                );
                children.push(
                    ui::ListGroup::new()
                        .row(
                            ui::ListRow::new(common::t("share-loads"))
                                .trailing(ui::Trailing::Switch(loads()))
                                .on_press(move || loads.toggle()),
                        )
                        .into_element(),
                );
                children.push(
                    ui::Text::new(common::t("share-privacy"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
                let failure = create_error.read().as_ref().map(|error| {
                    ui::Banner::new(
                        ui::Signal::Excess,
                        IconName::Alert,
                        crate::messages::error_text(error),
                    )
                });
                let create_shell = shell;
                create = Some(
                    rect()
                        .width(Size::fill())
                        .spacing(ui::Space::MD)
                        .maybe_child(failure)
                        .child(
                            ui::Button::primary(common::t("share-create"))
                                .size(ui::ButtonSize::Large)
                                .icon(IconName::Link)
                                .expanded()
                                .on_press(move || {
                                    let base =
                                        create_shell.links().base_for(LinkKind::RoutineShare);
                                    match create_shell.core().sharing().create(
                                        id,
                                        mode(),
                                        loads(),
                                        None,
                                        &base,
                                    ) {
                                        Ok(link) => {
                                            create_shell.haptic(Haptic::Success);
                                            create_error.set(None);
                                            created.set(Some(link));
                                        }
                                        Err(err) => {
                                            log::warn!("cannot share the routine: {err}");
                                            create_shell.haptic(Haptic::Warning);
                                            create_error.set(Some(err.user_error()));
                                        }
                                    }
                                }),
                        ),
                );
            }
        }
        // Links made before.
        match &*shares.read() {
            myos_app::Screen::Ready(rows) => {
                children.push(
                    ui::SectionHeader::new(common::t("share-links").to_uppercase()).into_element(),
                );
                for (share, info) in rows {
                    children.push(
                        ShareRow {
                            share: *share,
                            info: *info,
                        }
                        .into_element(),
                    );
                }
            }
            myos_app::Screen::Empty(_) => {}
            myos_app::Screen::Failed(error) => children.push(failed(error, None)),
        }
        page_with(common::PAGE_WIDTH, top, children)
            .maybe_bottom(create)
            .into_element()
    }
}

fn link_mode(
    shares: &myos_app::Screen<Vec<(RoutineShareId, RoutineShare)>>,
    share: RoutineShareId,
) -> Option<ShareMode> {
    shares
        .data()?
        .iter()
        .find(|(id, _)| *id == share)
        .map(|(_, info)| info.mode)
}

/// A link made before: what it gives, when, its uses and limit, revoke.
#[derive(Clone, PartialEq)]
struct ShareRow {
    share: RoutineShareId,
    info: RoutineShare,
}

impl Component for ShareRow {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let share = self.share;
        let info = self.info;
        let core = shell.core().clone();
        let (slot, uses) = use_observable(|| Observable::new(Remote::<ShareUses>::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut confirm = use_state(|| false);
        let active = info.is_active(core.now());
        use_side_effect({
            let core = core.clone();
            let slot = slot;
            move || {
                let finished = matches!(*progress.read(), Action::Done);
                if active && (matches!(slot.get(), Remote::Idle) || finished) {
                    core.sharing().load_uses(share, &slot);
                }
            }
        });
        let status = if info.revoked_at.is_some() {
            common::t("share-status-revoked")
        } else if active {
            common::t("share-status-active")
        } else {
            common::t("share-status-expired")
        };
        let mode = common::t(match info.mode {
            ShareMode::Copy => "share-mode-copy",
            ShareMode::Follow => "share-mode-follow",
        });
        let offset = jiff::tz::Offset::from_seconds(i32::from(core.offset_min()) * 60)
            .unwrap_or(jiff::tz::Offset::UTC);
        let created =
            crate::format::relative_day(offset.to_datetime(info.created_at).date(), core.today());
        let uses_text = match &*uses.read() {
            Remote::Ready { data, .. }
            | Remote::Loading {
                previous: Some(data),
            }
            | Remote::Offline {
                previous: Some(data),
                ..
            }
            | Remote::Failed {
                previous: Some(data),
                ..
            } => Some(match data.max_uses {
                Some(max) => t!(
                    "share-uses-of",
                    uses = i64::from(data.uses),
                    max = i64::from(max)
                ),
                None => t!("share-uses", uses = i64::from(data.uses)),
            }),
            Remote::Loading { previous: None } | Remote::Idle => {
                active.then(|| common::t("share-uses-loading"))
            }
            Remote::Offline { previous: None, .. } => {
                active.then(|| common::t("share-uses-offline"))
            }
            Remote::Failed { previous: None, .. } | Remote::SignInRequired => {
                active.then(|| common::t("share-uses-failed"))
            }
        };
        let current_limit = uses.read().data().and_then(|data| data.max_uses);
        let busy = matches!(*progress.read(), Action::Running);
        let limits: Vec<Element> = LIMITS
            .iter()
            .map(|limit| {
                let limit = *limit;
                let core = core.clone();
                let action = action.clone();
                ui::Chip::new(match limit {
                    Some(max) => t!("share-limit", max = i64::from(max)),
                    None => common::t("share-limit-none"),
                })
                .kind(if limit == current_limit {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || {
                    if !busy {
                        core.perform(&action, move |app| app.sharing().set_limit(share, limit));
                    }
                })
                .into_element()
            })
            .collect();
        let revoke_shell = shell;
        let dialog = confirm().then(|| {
            ui::Dialog::new(
                common::t("share-revoke-title"),
                common::t("share-revoke-body"),
                common::t("share-revoke"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Link)
            .on_confirm(move || {
                confirm.set(false);
                match revoke_shell.core().sharing().revoke(share) {
                    Ok(()) => revoke_shell.haptic(Haptic::Success),
                    Err(err) => {
                        log::warn!("cannot revoke the link: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || confirm.set(false))
        });
        let failure = match &*progress.read() {
            Action::Failed(error) => Some(
                ui::Text::new(crate::messages::error_text(error))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Excess),
            ),
            Action::Idle | Action::Running | Action::Done => None,
        };
        ui::Card::new()
            .width(Size::fill())
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .child(ui::Text::new(mode).role(ui::TextRole::BodyStrong))
                            .child(
                                ui::Text::new(t!("share-created-on", date = created))
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted),
                            ),
                    )
                    .child(ui::Tag::new(
                        if active {
                            ui::Signal::Positive
                        } else {
                            ui::Signal::Neutral
                        },
                        status,
                    )),
            )
            .maybe_child(uses_text.map(|text| {
                ui::Text::new(text)
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
            }))
            .maybe_child(active.then(|| {
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Text::new(common::t("share-limit-title"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                    )
                    .child(rect().horizontal().spacing(ui::Space::SM).children(limits))
                    .maybe_child(failure)
                    .child(
                        ui::Button::destructive(common::t("share-revoke"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || confirm.set(true)),
                    )
            }))
            .maybe_child(dialog)
            .into_element()
    }
}
