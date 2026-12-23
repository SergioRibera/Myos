//! Profesionales y permisos (A8, A11).
//!
//! What each professional sees, per category with the cycle at its own
//! level; adding, narrowing and
//! revoking; ending a link; who read what; what professionals sent;
//! organization memberships; and "Tengo un código".

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::links::{AuditEntry, GrantInfo, LinkInfo};
use myos_api::orgs::{OrgRole, Organization};
use myos_api::{CycleLevel, GrantCategory};
use myos_app::consent::GrantChoice;
use myos_app::state::Remote;
use myos_app::{Action, AuthState, Observable};
use myos_core::profile::Sex;
use myos_uikit::{self as ui, IconName};

use super::common;
use super::link::category_name;
use super::settings::{Frame, action_error, framed, note, remote_status, when};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::nav::{Section, Sheet};
use crate::platform::{Haptic, ScanKind, ScanOutcome};

/// Categories with an on / off switch; the cycle has its own row.
const SWITCHED: [GrantCategory; 4] = [
    GrantCategory::Training,
    GrantCategory::Body,
    GrantCategory::Diet,
    GrantCategory::Wellbeing,
];

/// Audit entries shown.
const AUDIT_ROWS: usize = 20;

/// Whether `grant` is in force at `now_ms`.
fn live(grant: &GrantInfo, now_ms: i64) -> bool {
    grant.revoked_at_ms.is_none() && grant.expires_at_ms.is_none_or(|end| end > now_ms)
}

/// The name a link shows.
fn professional_name(link: &LinkInfo) -> String {
    link.professional_name
        .clone()
        .unwrap_or_else(|| common::t("settings-pro-unnamed"))
}

/// The name of a professional by account, from the links.
fn name_of(links: &[LinkInfo], account: uuid::Uuid) -> String {
    links
        .iter()
        .find(|link| link.professional_id == account)
        .map_or_else(|| common::t("settings-pro-unnamed"), professional_name)
}

/// What a delivery is.
fn delivery_kind(kind: DeliveryKind) -> String {
    common::t(match kind {
        DeliveryKind::Routine => "settings-delivery-routine",
        DeliveryKind::NutritionPlan => "settings-delivery-plan",
        DeliveryKind::Periodization => "settings-delivery-periodization",
        DeliveryKind::Comment => "settings-delivery-comment",
        DeliveryKind::Report => "settings-delivery-report",
    })
}

/// The server reads of [`Shared`].
#[derive(Clone)]
struct Slots {
    links: Observable<Remote<Vec<LinkInfo>>>,
    deliveries: Observable<Remote<Vec<DeliveryInfo>>>,
    audit: Observable<Remote<Vec<AuditEntry>>>,
    orgs: Observable<Remote<Vec<Organization>>>,
}

impl Slots {
    fn load(&self, core: &crate::context::Core) {
        core.consent().load_links(&self.links);
        core.consent().load_deliveries(&self.deliveries);
        core.consent().load_audit(&self.audit);
        core.orgs().load_list(&self.orgs);
    }
}

/// Runs a change on the server, then reads everything again (whether the
/// change went through or not: what is shown must be what is there).
#[derive(Clone)]
struct Acting {
    core: crate::context::Core,
    slots: Slots,
}

impl Acting {
    /// The grant of `category` in force on `link` in the links shown now.
    fn grant(&self, link: uuid::Uuid, category: GrantCategory, now_ms: i64) -> Option<GrantInfo> {
        self.slots.links.get().data().and_then(|links| {
            links
                .iter()
                .find(|found| found.id == link)
                .and_then(|found| {
                    found
                        .grants
                        .iter()
                        .find(|grant| grant.category == category && live(grant, now_ms))
                        .cloned()
                })
        })
    }

    fn perform(
        &self,
        action: &Observable<Action>,
        intent: impl FnOnce(&crate::context::Core) -> Result<(), myos_app::AppError> + Send + 'static,
    ) {
        let slots = self.slots.clone();
        self.core.perform(action, move |app| {
            let result = intent(app);
            slots.load(app);
            result
        });
    }
}

/// A8: the code entry, pending deliveries, each professional with what
/// they see, who read what, and organizations.
#[derive(Clone, PartialEq)]
pub struct ProfessionalsSection(pub Frame);

impl Component for ProfessionalsSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core;
            move || core.auth_state()
        });
        let signed_in = matches!(*auth.read(), AuthState::SignedIn(_));
        let mut children = vec![
            ui::ListGroup::new()
                .row(
                    ui::ListRow::new(common::t("settings-code"))
                        .subtitle(common::t("settings-code-detail"))
                        .leading(ui::Leading::Icon(IconName::Qr))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || nav.write().open(Sheet::Code)),
                )
                .into_element(),
        ];
        if signed_in {
            children.push(Shared.into_element());
        } else {
            children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("settings-pro-signed-out-title"),
                            common::t("settings-pro-signed-out-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Users))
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
        }
        framed(self.0, Section::Professionals, children)
    }
}

/// Everything that needs the account: deliveries, links, audit, orgs.
#[derive(Clone, PartialEq)]
struct Shared;

impl Component for Shared {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let mut nav = use_nav();
        let female = use_data(|core| {
            core.settings()
                .view()
                .data()
                .is_some_and(|view| view.profile.sex == Some(Sex::Female))
        });
        let (links_slot, links) = use_observable(|| Observable::new(Remote::<Vec<LinkInfo>>::Idle));
        let (deliveries_slot, deliveries) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        let (audit_slot, audit) =
            use_observable(|| Observable::new(Remote::<Vec<AuditEntry>>::Idle));
        let (orgs_slot, orgs) =
            use_observable(|| Observable::new(Remote::<Vec<Organization>>::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut ending = use_state(|| None::<uuid::Uuid>);
        let mut leaving = use_state(|| None::<uuid::Uuid>);
        let slots = Slots {
            links: links_slot.clone(),
            deliveries: deliveries_slot,
            audit: audit_slot.clone(),
            orgs: orgs_slot,
        };
        // Read everything once; each change reads it again.
        use_hook({
            let core = core.clone();
            let slots = slots.clone();
            move || slots.load(&core)
        });
        let acting = Acting {
            core: core.clone(),
            slots,
        };
        let now = core.now().as_millisecond();
        let links_now = links.read().clone();
        let all_links: Vec<LinkInfo> = links_now
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|link| link.ended_at_ms.is_none())
            .collect();
        let mut children: Vec<Element> = Vec::new();
        if let Some(error) = action_error(&progress.read()) {
            children.push(error);
        }
        // What professionals sent, waiting for an answer.
        let pending: Vec<DeliveryInfo> = deliveries
            .read()
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|delivery| {
                delivery.state == DeliveryState::Pending && delivery.kind != DeliveryKind::Report
            })
            .collect();
        // Reports: their own list, opened to read.
        let received: Vec<DeliveryInfo> = deliveries
            .read()
            .data()
            .map(|list| super::report::received(list).into_iter().cloned().collect())
            .unwrap_or_default();
        if !received.is_empty() {
            let mut group = ui::ListGroup::new();
            for delivery in received {
                let id = delivery.id;
                let mut row = ui::ListRow::new(t!(
                    "settings-report-from",
                    name = name_of(&all_links, delivery.professional_id)
                ))
                .subtitle(super::report::summary_line(&delivery))
                .leading(ui::Leading::Icon(IconName::Document))
                .on_press(move || nav.write().push(crate::nav::Route::Report(id)));
                row = if delivery.state == DeliveryState::Pending {
                    row.trailing(ui::Trailing::Element(
                        ui::Tag::new(ui::Signal::Positive, common::t("settings-report-new"))
                            .into_element(),
                    ))
                } else {
                    row.trailing(ui::Trailing::Chevron)
                };
                group = group.row(row);
            }
            children.push(
                ui::SectionHeader::new(common::t("settings-reports").to_uppercase()).into_element(),
            );
            children.push(group.into_element());
        }
        for delivery in pending {
            let accept_core = acting.clone();
            let dismiss_core = acting.clone();
            let accept_action = action.clone();
            let dismiss_action = action.clone();
            let id = delivery.id;
            let sent = delivery.clone();
            children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::Text::new(
                            t!(
                                "settings-delivery-pending",
                                kind = delivery_kind(delivery.kind)
                            )
                            .to_uppercase(),
                        )
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Accent),
                    )
                    .child(
                        ui::Text::new(t!(
                            "settings-delivery-from",
                            title = delivery.title.clone(),
                            name = name_of(&all_links, delivery.professional_id)
                        ))
                        .role(ui::TextRole::BodyStrong),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .spacing(ui::Space::SM)
                            .child(
                                ui::Button::primary(common::t("settings-delivery-accept"))
                                    .size(ui::ButtonSize::Small)
                                    .on_press(move || {
                                        let sent = sent.clone();
                                        accept_core.perform(&accept_action, move |app| {
                                            app.consent().accept_delivery(&sent).map(drop)
                                        });
                                    }),
                            )
                            .child(
                                ui::Button::plain(common::t("settings-delivery-dismiss"))
                                    .size(ui::ButtonSize::Small)
                                    .on_press(move || {
                                        dismiss_core.perform(&dismiss_action, move |app| {
                                            app.consent().dismiss_delivery(id)
                                        });
                                    }),
                            ),
                    )
                    .into_element(),
            );
        }
        // The links and their grants.
        children.push(
            ui::SectionHeader::new(common::t("settings-pro-access").to_uppercase()).into_element(),
        );
        let retry_core = core.clone();
        let retry_slot = links_slot;
        if let Some(status) = remote_status(&links_now, now, move || {
            retry_core.consent().load_links(&retry_slot);
        }) {
            children.push(status);
        }
        if links_now.data().is_some() && all_links.is_empty() {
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
        }
        let offline = matches!(links_now, Remote::Offline { .. });
        for link in &all_links {
            let grants: Vec<GrantInfo> = link
                .grants
                .iter()
                .filter(|grant| live(grant, now))
                .cloned()
                .collect();
            let mut card = ui::Card::new().width(Size::fill()).child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::MD)
                    .child(ui::Avatar::new(professional_name(link)))
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .child(
                                ui::Text::new(match &link.org_name {
                                    Some(org) => t!(
                                        "settings-pro-at-org",
                                        name = professional_name(link),
                                        org = org.clone()
                                    ),
                                    None => professional_name(link),
                                })
                                .role(ui::TextRole::CardTitle),
                            )
                            .child(
                                ui::Text::new(t!(
                                    "settings-pro-since",
                                    date = super::settings::day_of(link.created_at_ms, &core)
                                ))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                            ),
                    ),
            );
            // What the professional asked for later: share it or not
            // (asked once; a "no" is not asked again).
            for request in link
                .requests
                .iter()
                .filter(|request| request.answer.is_none())
            {
                let answer_core = acting.clone();
                let answer_action = action.clone();
                let answer_link = link.clone();
                let asked = *request;
                card = card.child(
                    rect()
                        .key(request.id.to_string())
                        .width(Size::fill())
                        .child(RequestRow {
                            request: asked,
                            offline,
                            on_answer: EventHandler::new(
                                move |(share, level): (bool, Option<myos_api::CycleLevel>)| {
                                    let link = answer_link.clone();
                                    answer_core.perform(&answer_action, move |app| {
                                        app.consent().answer_request(&link, &asked, share, level)
                                    });
                                },
                            ),
                        }),
                );
            }
            let mut rows = ui::ListGroup::new();
            for category in SWITCHED {
                let grant = grants
                    .iter()
                    .find(|grant| grant.category == category)
                    .cloned();
                let on = grant.is_some();
                let switch_core = acting.clone();
                let switch_action = action.clone();
                let link_id = link.id;
                rows = rows.row(
                    ui::ListRow::new(category_name(category))
                        .trailing(ui::Trailing::Switch(on))
                        .enabled(!offline)
                        .on_press(move || {
                            let grant = switch_core.grant(link_id, category, now);
                            switch_core.perform(&switch_action, move |app| match grant {
                                Some(grant) => app.consent().revoke(grant.id),
                                None => app.consent().add_grant(link_id, GrantChoice::of(category)),
                            });
                        }),
                );
            }
            card = card.child(rows);
            let cycle = grants
                .iter()
                .find(|grant| grant.category == GrantCategory::Cycle)
                .cloned();
            if female() || cycle.is_some() {
                let level = cycle.as_ref().and_then(|grant| grant.cycle_level);
                let selected = match level {
                    None => 0,
                    Some(CycleLevel::Limited) => 1,
                    Some(CycleLevel::Full) => 2,
                };
                let cycle_core = acting.clone();
                let cycle_action = action.clone();
                let link_id = link.id;
                card = card
                    .child(
                        ui::Text::new(category_name(GrantCategory::Cycle))
                            .role(ui::TextRole::BodyStrong),
                    )
                    .child(
                        ui::SegmentedControl::new(
                            vec![
                                common::t("settings-pro-cycle-off").into(),
                                common::t("settings-pro-cycle-limited").into(),
                                common::t("settings-pro-cycle-full").into(),
                            ],
                            selected,
                        )
                        .on_select(move |index: usize| {
                            if index == selected {
                                return;
                            }
                            let cycle = cycle_core.grant(link_id, GrantCategory::Cycle, now);
                            cycle_core.perform(&cycle_action, move |app| {
                                let wanted = match index {
                                    1 => Some(CycleLevel::Limited),
                                    2 => Some(CycleLevel::Full),
                                    _ => None,
                                };
                                match (cycle, wanted) {
                                    (Some(grant), None) => app.consent().revoke(grant.id),
                                    (Some(grant), Some(level)) => {
                                        app.consent().set_cycle_level(grant.id, level)
                                    }
                                    (None, Some(level)) => {
                                        app.consent().add_grant(link_id, GrantChoice::cycle(level))
                                    }
                                    (None, None) => Ok(()),
                                }
                            });
                        }),
                    )
                    .child(
                        ui::Text::new(common::t(match level {
                            None => "settings-pro-cycle-off-detail",
                            Some(CycleLevel::Limited) => "link-invitation-cycle-limited",
                            Some(CycleLevel::Full) => "link-invitation-cycle-full",
                        }))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                    );
            }
            let end = link.id;
            card = card.child(
                ui::Button::plain(common::t("settings-pro-revoke-all"))
                    .size(ui::ButtonSize::Small)
                    .icon(IconName::Close)
                    .enabled(!offline)
                    .on_press(move || ending.set(Some(end))),
            );
            children.push(card.into_element());
        }
        if !all_links.is_empty() {
            children.push(note(common::t("settings-pro-never-everything")));
        }
        // Who read what.
        children.push(
            ui::SectionHeader::new(common::t("settings-audit").to_uppercase()).into_element(),
        );
        let audit_now = audit.read().clone();
        let retry_core = core.clone();
        let retry_slot = audit_slot;
        if let Some(status) = remote_status(&audit_now, now, move || {
            retry_core.consent().load_audit(&retry_slot);
        }) {
            children.push(status);
        }
        if let Some(entries) = audit_now.data() {
            if entries.is_empty() {
                children.push(note(common::t("settings-audit-empty")));
            } else {
                let mut group = ui::ListGroup::new();
                let mut entries = entries.clone();
                entries.sort_by_key(|entry| std::cmp::Reverse(entry.at_ms));
                for entry in entries.iter().take(AUDIT_ROWS) {
                    let what = entry
                        .categories
                        .iter()
                        .map(|category| category_name(*category))
                        .collect::<Vec<_>>()
                        .join(", ");
                    group = group.row(
                        ui::ListRow::new(name_of(&all_links, entry.actor_id))
                            .subtitle(t!(
                                "settings-audit-read",
                                what = what,
                                rows = i64::from(entry.rows),
                                when = when(entry.at_ms, &core)
                            ))
                            .leading(ui::Leading::Icon(IconName::Eye)),
                    );
                }
                children.push(group.into_element());
            }
        }
        // Organizations the account belongs to.
        let orgs_now = orgs.read().clone();
        if let Some(list) = orgs_now.data()
            && !list.is_empty()
        {
            children.push(
                ui::SectionHeader::new(common::t("settings-orgs").to_uppercase()).into_element(),
            );
            let mut group = ui::ListGroup::new();
            for org in list {
                let role = common::t(match org.role {
                    OrgRole::Owner => "settings-org-owner",
                    OrgRole::Admin => "settings-org-admin",
                    OrgRole::Trainer => "settings-org-trainer",
                });
                let leave = org.id;
                let mut row = ui::ListRow::new(org.name.clone())
                    .subtitle(role)
                    .leading(ui::Leading::Icon(IconName::Users));
                if org.role != OrgRole::Owner {
                    row = row.trailing(ui::Trailing::Element(
                        ui::Button::plain(common::t("settings-org-leave"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || leaving.set(Some(leave)))
                            .into_element(),
                    ));
                }
                group = group.row(row);
            }
            children.push(group.into_element());
        }
        if let Remote::Failed { error, .. } = &orgs_now {
            children.push(note(crate::messages::error_text(error)));
        }
        if let Some(link) = ending()
            .and_then(|id| all_links.iter().find(|link| link.id == id))
            .cloned()
        {
            let end_core = acting.clone();
            let end_action = action.clone();
            let id = link.id;
            let categories = link
                .grants
                .iter()
                .filter(|grant| live(grant, now))
                .map(|grant| category_name(grant.category).to_lowercase())
                .collect::<Vec<_>>()
                .join(", ");
            children.push(
                ui::Dialog::new(
                    t!("settings-pro-revoke-title", name = professional_name(&link)),
                    if categories.is_empty() {
                        common::t("settings-pro-revoke-body-none")
                    } else {
                        t!("settings-pro-revoke-body", what = categories)
                    },
                    common::t("settings-pro-revoke"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Users)
                .on_confirm(move || {
                    ending.set(None);
                    end_core.perform(&end_action, move |app| app.consent().end_link(id));
                })
                .cancel(common::t("action-cancel"), move || ending.set(None))
                .into_element(),
            );
        }
        if let Some(org) =
            leaving().and_then(|id| orgs_now.data()?.iter().find(|org| org.id == id).cloned())
        {
            let leave_core = acting;
            let id = org.id;
            children.push(
                ui::Dialog::new(
                    t!("settings-org-leave-title", name = org.name),
                    common::t("settings-org-leave-body"),
                    common::t("settings-org-leave"),
                )
                .kind(ui::DialogKind::Destructive)
                .on_confirm(move || {
                    leaving.set(None);
                    leave_core.perform(&action, move |app| {
                        let Some(me) = app.account_id() else {
                            return Err(myos_app::AppError::SignedOut);
                        };
                        app.orgs().remove_member(id, me)
                    });
                })
                .cancel(common::t("action-cancel"), move || leaving.set(None))
                .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
    }
}

/// "Tengo un código": scan (phones), paste or type an invitation, an
/// organization's invitation or a shared routine; it opens like the link.
#[derive(Clone, PartialEq)]
pub struct CodeSheet;

impl Component for CodeSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let typed = use_state(String::new);
        let mut invalid = use_state(|| false);
        let mut scan_failed = use_state(|| None::<ScanOutcome>);
        let mut scanning = use_state(|| false);
        let open = {
            let shell = shell.clone();
            move |text: String| {
                let text = text.trim().to_owned();
                let route = shell
                    .links()
                    .route(&text)
                    .map(|route| (route.kind, route.token.0));
                // A client invitation's short code (`K7QM-2XPA`).
                let route = route.or_else(|| {
                    myos_api::links::InviteCode::parse(&text)
                        .map(|code| (myos_app::links::LinkKind::ClientInvitation, code.display()))
                });
                let route = route.or_else(|| {
                    myos_app::sharing::parse_link(&text)
                        .map(|token| (myos_app::links::LinkKind::RoutineShare, token.0))
                });
                match route {
                    Some((kind, token)) => {
                        invalid.set(false);
                        nav.write().open_link(kind, token);
                    }
                    None => {
                        invalid.set(true);
                        shell.haptic(Haptic::Warning);
                    }
                }
            }
        };
        let scan = {
            let shell = shell.clone();
            let open = open.clone();
            move || {
                scanning.set(true);
                scan_failed.set(None);
                let outcome = shell
                    .platform()
                    .scan(ScanKind::Qr, &common::t("settings-code-scan-prompt"));
                let mut open = open.clone();
                spawn(async move {
                    let outcome = outcome.recv_async().await.unwrap_or(ScanOutcome::Failed);
                    scanning.set(false);
                    match outcome {
                        ScanOutcome::Code(text) => open(text),
                        ScanOutcome::Cancelled => {}
                        other => scan_failed.set(Some(other)),
                    }
                });
            }
        };
        let can_scan = shell.platform().can_scan();
        let refused = scan_failed.read().clone().map(|outcome| {
            let id = match outcome {
                ScanOutcome::PermissionDenied => "routine-link-scan-denied",
                ScanOutcome::Unavailable => "routine-link-scan-unavailable",
                ScanOutcome::Code(_) | ScanOutcome::Cancelled | ScanOutcome::Failed => {
                    "routine-link-scan-failed"
                }
            };
            ui::Banner::new(ui::Signal::Excess, IconName::Alert, common::t(id))
        });
        let mut submit = open;
        ui::Sheet::new()
            .title(common::t("settings-code"))
            .subtitle(common::t(if can_scan {
                "settings-code-subtitle-scan"
            } else {
                "settings-code-subtitle"
            }))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .maybe_child(can_scan.then(|| {
                        ui::Button::primary(common::t("settings-code-scan"))
                            .icon(IconName::Qr)
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .loading(scanning())
                            .on_press(scan)
                    }))
                    .maybe_child(refused)
                    .child(
                        ui::TextField::new(typed)
                            .label(common::t("settings-code-field"))
                            .placeholder(common::t("settings-code-hint"))
                            .error(invalid().then(|| common::t("settings-code-invalid"))),
                    )
                    .maybe_child((!can_scan).then(|| {
                        ui::Banner::new(
                            ui::Signal::Neutral,
                            IconName::Qr,
                            common::t("routine-link-qr"),
                        )
                    }))
                    .child(
                        ui::Button::secondary(common::t("settings-code-open"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || {
                                let text = typed.read().clone();
                                submit(text);
                            }),
                    ),
            )
            .into_element()
    }
}

/// A professional's request for one more category. For the cycle the
/// user reads what each level exposes and picks one, the day's state
/// first; "everything" is offered only when it was asked for (a request
/// without a level asks for the day's state).
#[derive(Clone, PartialEq)]
struct RequestRow {
    request: myos_api::links::AccessRequest,
    offline: bool,
    on_answer: EventHandler<(bool, Option<myos_api::CycleLevel>)>,
}

impl Component for RequestRow {
    fn render(&self) -> impl IntoElement {
        use myos_api::CycleLevel;
        let mut level = use_state(|| CycleLevel::Limited);
        let cycle = self.request.category == GrantCategory::Cycle;
        let asked_full = self.request.cycle_level == Some(CycleLevel::Full);
        let share = self.on_answer.clone();
        let decline = self.on_answer.clone();
        let text = if cycle {
            common::t("settings-pro-request-cycle")
        } else {
            t!(
                "settings-pro-request",
                category = category_name(self.request.category).to_lowercase()
            )
        };
        let mut column = rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(ui::Text::new(text).role(ui::TextRole::Body));
        if cycle {
            let mut options = ui::ListGroup::new().row(
                ui::ListRow::new(common::t("settings-pro-cycle-limited"))
                    .subtitle(common::t("settings-pro-request-cycle-limited"))
                    .trailing(ui::Trailing::Check(level() == CycleLevel::Limited))
                    .on_press(move || level.set(CycleLevel::Limited)),
            );
            if asked_full {
                options = options.row(
                    ui::ListRow::new(common::t("settings-pro-cycle-full"))
                        .subtitle(common::t("settings-pro-request-cycle-full"))
                        .trailing(ui::Trailing::Check(level() == CycleLevel::Full))
                        .on_press(move || level.set(CycleLevel::Full)),
                );
            }
            column = column.child(options);
        }
        column
            .child(
                rect()
                    .horizontal()
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Button::primary(common::t("settings-pro-request-share"))
                            .size(ui::ButtonSize::Small)
                            .enabled(!self.offline)
                            .on_press(move || {
                                share.call((true, cycle.then(|| *level.peek())));
                            }),
                    )
                    .child(
                        ui::Button::secondary(common::t("settings-pro-request-decline"))
                            .size(ui::ButtonSize::Small)
                            .enabled(!self.offline)
                            .on_press(move || decline.call((false, None))),
                    ),
            )
            .into_element()
    }
}
