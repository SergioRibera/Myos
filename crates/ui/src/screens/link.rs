//! A link the app was opened with: a shared routine (R6), a
//! professional's invitation, an organization's invitation. Each previews
//! what the link holds before anything is accepted.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::Secret;
use myos_api::common::GrantCategory;
use myos_api::orgs::ProfessionalKind;
use myos_api::shares::ShareMode;
use myos_app::consent::GrantChoice;
use myos_app::links::{LinkKind, PublicLinks};
use myos_app::state::Remote;
use myos_app::{Action, Observable};
use myos_uikit::{self as ui, IconName};

use super::common::{self, nav_bar, page_with};
use crate::context::{Core, use_nav, use_observable, use_shell};
use crate::nav::Sheet;

/// The screen of one link.
#[derive(Clone, PartialEq)]
pub struct LinkScreen(pub LinkKind, pub String);

/// The name of a data category a professional may see.
#[must_use]
pub fn category_name(category: GrantCategory) -> String {
    common::t(match category {
        GrantCategory::Training => "grant-training",
        GrantCategory::Body => "grant-body",
        GrantCategory::Diet => "grant-diet",
        GrantCategory::Wellbeing => "grant-wellbeing",
        GrantCategory::Cycle => "grant-cycle",
    })
}

fn kind_name(kind: ProfessionalKind) -> String {
    common::t(match kind {
        ProfessionalKind::Trainer => "pro-trainer",
        ProfessionalKind::Nutritionist => "pro-nutritionist",
        ProfessionalKind::Other => "pro-other",
    })
}

/// The state of a remote read as a card: loading, offline, failed, or a
/// sign-in prompt; `None` when the data is ready.
fn remote_state<T>(remote: &Remote<T>, retry: impl FnMut() + 'static) -> Option<Element> {
    let mut nav = use_nav();
    let retry = retry;
    match remote {
        Remote::Idle | Remote::Loading { previous: None } => Some(
            ui::Card::new()
                .child(
                    rect()
                        .width(Size::fill())
                        .spacing(ui::Space::MD)
                        .child(ui::Skeleton::text(Size::px(220.), ui::TextRole::Title2))
                        .child(ui::Skeleton::text(Size::px(160.), ui::TextRole::Body))
                        .child(ui::Skeleton::new(Size::fill(), 56.).radius(16.)),
                )
                .into_element(),
        ),
        Remote::Offline { previous: None, .. } => Some(
            ui::Card::new()
                .child(
                    ui::EmptyState::new(
                        common::t("link-offline-title"),
                        common::t("link-offline-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::WifiOff))
                    .action(
                        common::t("action-retry"),
                        Some(IconName::Sync),
                        retry,
                    ),
                )
                .into_element(),
        ),
        Remote::Failed {
            error,
            previous: None,
        } => Some(common::failed(error, Some(ui::Action::new(retry)))),
        Remote::SignInRequired => Some(
            ui::Card::new()
                .child(
                    ui::EmptyState::new(
                        common::t("link-sign-in-title"),
                        common::t("link-sign-in-body"),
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
        ),
        Remote::Loading { previous: Some(_) }
        | Remote::Offline {
            previous: Some(_), ..
        }
        | Remote::Failed {
            previous: Some(_), ..
        }
        | Remote::Ready { .. } => None,
    }
}

fn done_card(title: &str, body: String) -> Element {
    let mut nav = use_nav();
    ui::Card::new()
        .child(
            ui::EmptyState::new(common::t(title), body)
                .art(ui::EmptyArt::Icon(IconName::Check))
                .action(common::t("action-done"), None, move || {
                    nav.write().back();
                }),
        )
        .into_element()
}

fn action_banner(action: &Action) -> Option<Element> {
    match action {
        Action::Failed(error) => Some(
            ui::Banner::new(
                ui::Signal::Excess,
                IconName::Alert,
                crate::messages::error_text(error),
            )
            .into_element(),
        ),
        Action::Idle | Action::Running | Action::Done => None,
    }
}

impl Component for LinkScreen {
    fn render(&self) -> impl IntoElement {
        let link = PublicLinks::app_link(self.0, &Secret(self.1.clone()));
        let title = common::t(match self.0 {
            LinkKind::RoutineShare => "link-routine-title",
            LinkKind::ClientInvitation => "link-invitation-title",
            LinkKind::MemberInvitation => "link-org-title",
        });
        let (kind, body) = match self.0 {
            LinkKind::RoutineShare => (0_u8, RoutineLink(link).into_element()),
            LinkKind::ClientInvitation => (1, InvitationLink(link).into_element()),
            LinkKind::MemberInvitation => (2, OrgLink(link).into_element()),
        };
        // Keyed by the link: another link opened over this one mounts a new
        // body (its own preview, switches and progress) instead of showing
        // the first link's preview while acting on the second.
        let body = rect()
            .width(Size::fill())
            .key((kind, self.1.as_str()))
            .child(body)
            .into_element();
        page_with(
            common::PAGE_WIDTH,
            vec![nav_bar(title).into_element()],
            vec![body],
        )
    }
}

/// Load `call` into `slot` now.
fn load<T: Clone + Send + 'static>(
    core: &Core,
    slot: &Observable<Remote<T>>,
    call: impl FnOnce(&Core) -> Result<T, myos_app::AppError> + Send + 'static,
) {
    core.load(slot, call);
}

/// R6: a shared routine.
#[derive(Clone, PartialEq)]
struct RoutineLink(String);

impl Component for RoutineLink {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let link = self.0.clone();
        let (slot, preview) = use_observable(|| Observable::new(Remote::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        // The preview travels with the link it was read for: saving uses
        // that link, never a newer one.
        let read = |core: &Core, link: String| {
            core.sharing().preview(&link).map(|preview| (link, preview))
        };
        use_hook({
            let core = shell.core().clone();
            let slot = slot.clone();
            let link = link.clone();
            move || load(&core, &slot, move |core| read(core, link))
        });
        let retry = {
            let core = shell.core().clone();
            let slot = slot;
            move || {
                let link = link.clone();
                load(&core, &slot, move |core| read(core, link));
            }
        };
        let remote = preview.read().clone();
        if let Some(state) = remote_state(&remote, retry) {
            return state;
        }
        if matches!(*progress.read(), Action::Done) {
            let mut nav = use_nav();
            return ui::Card::new()
                .child(
                    ui::EmptyState::new(
                        common::t("link-routine-saved"),
                        common::t("link-routine-saved-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Check))
                    .action(
                        common::t("link-routine-see"),
                        Some(IconName::Dumbbell),
                        move || {
                            let mut nav = nav.write();
                            nav.back();
                            nav.open_routines();
                        },
                    ),
                )
                .into_element();
        }
        let Some((shown, data)) = remote.data() else {
            return rect().into_element();
        };
        let busy = matches!(*progress.read(), Action::Running);
        let redeem = {
            let core = shell.core().clone();
            let link = shown.clone();
            move || {
                let link = link.clone();
                core.perform(&action, move |app| app.sharing().redeem(&link).map(|_| ()));
            }
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .child(
                ui::Card::new()
                    .width(Size::fill())
                    .child(ui::Tag::new(
                        ui::Signal::Positive,
                        common::t(match data.mode {
                            ShareMode::Copy => "link-routine-copy",
                            ShareMode::Follow => "link-routine-follow",
                        }),
                    ))
                    .child(ui::Text::new(data.routine_name.clone()).role(ui::TextRole::Title1))
                    .child(
                        ui::Text::new(t!(
                            "link-routine-detail",
                            days = i64::from(data.days),
                            exercises = i64::from(data.exercises)
                        ))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                    )
                    .child(
                        ui::Text::new(common::t(if data.includes_loads {
                            "link-routine-loads"
                        } else {
                            "link-routine-no-loads"
                        }))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Subtle),
                    ),
            )
            .maybe_child(action_banner(&progress.read()))
            .child(
                ui::Button::primary(common::t(match data.mode {
                    ShareMode::Copy => "link-routine-save",
                    ShareMode::Follow => "link-routine-follow-action",
                }))
                .size(ui::ButtonSize::Large)
                .loading(busy)
                .on_press(redeem),
            )
            .into_element()
    }
}

/// A professional's invitation: who, what they ask for, what to share.
#[derive(Clone, PartialEq)]
struct InvitationLink(String);

impl Component for InvitationLink {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let link = self.0.clone();
        let (slot, preview) = use_observable(|| Observable::new(Remote::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        // Categories the user turned off (the rest of what was asked is
        // shared); cycle data is its own switch, off until turned on.
        let mut declined = use_state(Vec::<GrantCategory>::new);
        let mut cycle_on = use_state(|| false);
        let mut client_name = use_state(String::new);
        let mut named = use_state(|| false);
        // The preview travels with the invitation it was read for:
        // accepting sends that invitation with the choices made over it.
        let read = |core: &Core, link: String| {
            core.consent().preview(&link).map(|preview| (link, preview))
        };
        use_hook({
            let core = shell.core().clone();
            let slot = slot.clone();
            let link = link.clone();
            move || load(&core, &slot, move |core| read(core, link))
        });
        let retry = {
            let core = shell.core().clone();
            let slot = slot;
            move || {
                let link = link.clone();
                load(&core, &slot, move |core| read(core, link));
            }
        };
        // A mailed invitation offers the name the professional gave: the
        // field starts with it, the client may change it.
        use_side_effect(move || {
            let offered = preview.read().data().and_then(
                |(_, preview): &(String, myos_api::links::LinkPreview)| {
                    preview.suggested_name.clone()
                },
            );
            if let Some(offered) = offered
                && !*named.peek()
            {
                named.set(true);
                client_name.set(offered);
            }
        });
        // A mailed invitation offers the name the professional gave: the
        // field starts with it, the client may change it.
        use_side_effect(move || {
            let offered = preview.read().data().and_then(
                |(_, preview): &(String, myos_api::links::LinkPreview)| {
                    preview.suggested_name.clone()
                },
            );
            if let Some(offered) = offered
                && !*named.peek()
            {
                named.set(true);
                client_name.set(offered);
            }
        });
        let remote = preview.read().clone();
        if let Some(state) = remote_state(&remote, retry) {
            return state;
        }
        if matches!(*progress.read(), Action::Done) {
            return done_card(
                "link-invitation-accepted",
                common::t("link-invitation-accepted-body"),
            );
        }
        let Some((shown, data)) = remote.data() else {
            return rect().into_element();
        };
        let offered: Vec<GrantCategory> = data
            .categories
            .iter()
            .copied()
            .filter(|category| *category != GrantCategory::Cycle)
            .collect();
        let rows = offered
            .iter()
            .fold(ui::ListGroup::new(), |group, category| {
                let category = *category;
                let on = !declined.read().contains(&category);
                group.row(
                    ui::ListRow::new(category_name(category))
                        .trailing(ui::Trailing::Switch(on))
                        .on_press(move || {
                            let mut list = declined.write();
                            if on {
                                list.push(category);
                            } else {
                                list.retain(|item| *item != category);
                            }
                        }),
                )
            });
        let cycle_row = data
            .cycle_level
            .filter(|_| data.categories.contains(&GrantCategory::Cycle))
            .map(|level| {
                ui::ListGroup::new().row(
                    ui::ListRow::new(category_name(GrantCategory::Cycle))
                        .subtitle(common::t(match level {
                            myos_api::CycleLevel::Limited => "link-invitation-cycle-limited",
                            myos_api::CycleLevel::Full => "link-invitation-cycle-full",
                        }))
                        .trailing(ui::Trailing::Switch(cycle_on()))
                        .on_press(move || cycle_on.toggle()),
                )
            });
        let choices = choices_for(data, &declined.read(), cycle_on());
        let busy = matches!(*progress.read(), Action::Running);
        let accept = {
            let core = shell.core().clone();
            let link = shown.clone();
            let preview = data.clone();
            let choices = choices.clone();
            move || {
                let link = link.clone();
                let preview = preview.clone();
                let choices = choices.clone();
                let name = client_name.peek().clone();
                core.perform(&action, move |app| {
                    app.consent()
                        .accept_named(&link, &preview, &choices, Some(&name))
                        .map(|_| ())
                });
            }
        };
        let who = match &data.org_name {
            Some(org) => t!(
                "link-invitation-from-org",
                name = data.professional_name.clone(),
                kind = kind_name(data.professional_kind),
                org = org.clone()
            ),
            None => t!(
                "link-invitation-from",
                name = data.professional_name.clone(),
                kind = kind_name(data.professional_kind)
            ),
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .child(
                ui::Card::new()
                    .width(Size::fill())
                    .child(ui::Avatar::new(data.professional_name.clone()))
                    .child(ui::Text::new(who).role(ui::TextRole::Title2))
                    .child(
                        ui::Text::new(common::t("link-invitation-body"))
                            .role(ui::TextRole::Body)
                            .tone(ui::Tone::Muted),
                    ),
            )
            .child(
                ui::TextField::new(client_name)
                    .label(t!(
                        "link-invitation-name",
                        name = data.professional_name.clone()
                    ))
                    .helper(common::t("link-invitation-name-help")),
            )
            .child(ui::SectionHeader::new(common::t("link-invitation-share")))
            .child(rows)
            .maybe_child(cycle_row)
            .maybe_child(data.categories.contains(&GrantCategory::Cycle).then(|| {
                ui::Banner::new(
                    ui::Signal::Neutral,
                    IconName::Lock,
                    common::t("link-invitation-cycle"),
                )
            }))
            .maybe_child(action_banner(&progress.read()))
            .child(
                ui::Button::primary(common::t("link-invitation-accept"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .loading(busy)
                    .enabled(!choices.is_empty())
                    .on_press(accept),
            )
            .child(
                ui::Text::new(common::t("link-invitation-revocable"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle),
            )
            .into_element()
    }
}

/// What accepting shares.
///
/// The categories the invitation asked for that the user did not turn
/// off, and cycle data at the level asked for only when its own switch is
/// on; never anything the invitation did not ask for.
#[must_use]
pub fn choices_for(
    preview: &myos_api::links::LinkPreview,
    declined: &[GrantCategory],
    cycle_on: bool,
) -> Vec<GrantChoice> {
    let mut choices: Vec<GrantChoice> = preview
        .categories
        .iter()
        .copied()
        .filter(|category| *category != GrantCategory::Cycle && !declined.contains(category))
        .map(GrantChoice::of)
        .collect();
    if cycle_on
        && preview.categories.contains(&GrantCategory::Cycle)
        && let Some(level) = preview.cycle_level
    {
        choices.push(GrantChoice::cycle(level));
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(categories: Vec<GrantCategory>) -> myos_api::links::LinkPreview {
        myos_api::links::LinkPreview {
            professional_id: uuid::Uuid::from_u128(1),
            professional_name: "Ana".into(),
            professional_kind: ProfessionalKind::Trainer,
            org_name: None,
            cycle_level: categories
                .contains(&GrantCategory::Cycle)
                .then_some(myos_api::CycleLevel::Limited),
            categories,
            expires_at_ms: 0,
            suggested_name: None,
        }
    }

    #[test]
    fn only_what_was_asked_and_left_on_is_shared() {
        let asked = preview(vec![GrantCategory::Training, GrantCategory::Body]);
        let shared: Vec<GrantCategory> = choices_for(&asked, &[], false)
            .iter()
            .map(|choice| choice.category)
            .collect();
        assert_eq!(shared, [GrantCategory::Training, GrantCategory::Body]);
        let fewer = choices_for(&asked, &[GrantCategory::Body], true);
        assert_eq!(fewer.len(), 1, "cycle was not asked for");
        assert_eq!(
            choices_for(
                &asked,
                &[GrantCategory::Training, GrantCategory::Body],
                false
            ),
            Vec::new()
        );
        for choice in choices_for(&asked, &[], true) {
            assert!(asked.offers(&choice.request().expect("valid")));
        }
    }

    #[test]
    fn cycle_data_needs_its_own_switch() {
        let asked = preview(vec![GrantCategory::Training, GrantCategory::Cycle]);
        assert!(
            choices_for(&asked, &[], false)
                .iter()
                .all(|choice| choice.category != GrantCategory::Cycle)
        );
        let with_cycle = choices_for(&asked, &[], true);
        assert!(
            with_cycle
                .iter()
                .any(|choice| choice.category == GrantCategory::Cycle)
        );
        for choice in with_cycle {
            assert!(asked.offers(&choice.request().expect("valid")));
        }
    }
}

/// An organization's invitation to join it.
#[derive(Clone, PartialEq)]
struct OrgLink(String);

impl Component for OrgLink {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        // The invitation this screen was opened with; a newer link mounts
        // its own screen.
        let link = use_hook(|| self.0.clone());
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        if matches!(*progress.read(), Action::Done) {
            return done_card("link-org-joined", common::t("link-org-joined-body"));
        }
        let busy = matches!(*progress.read(), Action::Running);
        let join = {
            let core = shell.core().clone();
            move || {
                let link = link.clone();
                core.perform(&action, move |app| app.orgs().join(&link).map(|_| ()));
            }
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .child(
                ui::Card::new().child(
                    ui::EmptyState::new(common::t("link-org-title"), common::t("link-org-body"))
                        .art(ui::EmptyArt::Icon(IconName::Users)),
                ),
            )
            .maybe_child(action_banner(&progress.read()))
            .child(
                ui::Button::primary(common::t("link-org-join"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .loading(busy)
                    .on_press(join),
            )
            .into_element()
    }
}
