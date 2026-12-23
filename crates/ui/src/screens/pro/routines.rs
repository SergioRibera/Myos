//! DP2: the professional's routine library.
//!
//! The same editor as DB2, with
//! the assignment beside it: clients to pick (those who do not share
//! their training cannot be picked), how it arrives (following the
//! routine's changes or as a fixed copy) and the day it starts.
//!
//! A routine is assigned as saved: with unsaved changes the pane asks to
//! save first, so what clients get is what the editor shows.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::GrantCategory;
use myos_api::deliveries::DeliveryInfo;
use myos_app::pro::{ClientCard, Delivery, RoutineReach, routine_reach};
use myos_app::state::Remote;
use myos_app::{Action, Observable};
use myos_uikit::{self as ui, IconName};
use uuid::Uuid;

use super::client_name;
use crate::context::{use_nav, use_observable, use_shell};
use crate::platform::Haptic;
use crate::screens::common;
use crate::screens::settings::{action_error, remote_status};

/// What DP2's side pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsideTab {
    /// "Asignar a".
    Assign,
    /// The exercises to add to the routine.
    Exercises,
}

/// The side pane's tab, shared by the page header and the pane.
#[derive(Clone, Copy)]
struct PaneTab(State<AsideTab>);

/// DP2's page: the header, then the library, the editor and the side pane
/// (on narrow windows the assignment replaces the editor on request).
#[derive(Clone, PartialEq)]
pub struct RoutinesPage {
    /// A client picked beforehand (D3's "Asignar rutina").
    pub assign_to: Option<Uuid>,
}

impl Component for RoutinesPage {
    fn render(&self) -> impl IntoElement {
        let mut tab = use_provide_context(|| PaneTab(State::create(AsideTab::Assign))).0;
        let preset = self.assign_to;
        let mut assigning = use_state(move || preset.is_some());
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let header = DeskHeader {
            on_assign: Some(EventHandler::new(move |()| {
                tab.set(AsideTab::Assign);
                assigning.set(true);
            })),
        };
        let body = if !wide && assigning() {
            ui::ScrollArea::new()
                .child(
                    rect()
                        .width(Size::fill())
                        .padding(ui::Space::LG)
                        .child(AssignPane {
                            assign_to: self.assign_to,
                            on_back: Some(EventHandler::new(move |()| assigning.set(false))),
                        }),
                )
                .into_element()
        } else {
            crate::screens::routine_editor::RoutinesDesk(
                crate::screens::routine_editor::DeskMode::Panel {
                    assign_to: self.assign_to,
                },
            )
            .into_element()
        };
        rect()
            .expanded()
            .child(
                rect()
                    .width(Size::fill())
                    .padding((ui::Space::LG, ui::Space::LG, 0., ui::Space::LG))
                    .child(header),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(body),
            )
            .content(Content::flex())
            .into_element()
    }
}

/// DP2's side pane: the assignment, or the exercises to add.
#[derive(Clone, PartialEq)]
pub struct DeskAside {
    /// A client picked beforehand.
    pub assign_to: Option<Uuid>,
}

impl Component for DeskAside {
    fn render(&self) -> impl IntoElement {
        let mut tab = try_consume_context::<PaneTab>()
            .expect("invariant: DP2's page provides the pane's tab")
            .0;
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .child(
                ui::SegmentedControl::new(
                    vec![
                        common::t("pro-desk-assign").into(),
                        common::t("pro-desk-exercises").into(),
                    ],
                    usize::from(tab() == AsideTab::Exercises),
                )
                .on_select(move |at: usize| {
                    tab.set(if at == 0 {
                        AsideTab::Assign
                    } else {
                        AsideTab::Exercises
                    });
                }),
            )
            .child(match tab() {
                AsideTab::Assign => AssignPane {
                    assign_to: self.assign_to,
                    on_back: None,
                }
                .into_element(),
                AsideTab::Exercises => crate::screens::routine_editor::ExerciseAside.into_element(),
            })
            .into_element()
    }
}

/// The page header of DP2: the routine, whose template it is, how many
/// clients have it and its version; "Asignar a clientes".
#[derive(Clone, PartialEq)]
pub struct DeskHeader {
    /// Shows the assignment in place of the editor (narrow windows).
    pub on_assign: Option<EventHandler<()>>,
}

impl Component for DeskHeader {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let (sent_slot, sent) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        let (profile_slot, profile) = use_observable(|| Observable::new(Remote::Idle));
        use_hook({
            let core = shell.core().clone();
            move || {
                core.pro().load_sent(&sent_slot);
                core.pro().load_profile(&profile_slot);
            }
        });
        let draft = nav.read().editor().cloned();
        let title = draft.as_ref().map_or_else(
            || common::t("pro-nav-routines"),
            |draft| {
                if draft.name.trim().is_empty() {
                    common::t("routine-new-title")
                } else {
                    draft.name.clone()
                }
            },
        );
        let owner = profile
            .read()
            .data()
            .cloned()
            .flatten()
            .map(|profile: myos_api::orgs::ProfessionalProfile| profile.display_name)
            .unwrap_or_default();
        let meta = draft.as_ref().and_then(|draft| {
            let routine = draft.routine?;
            let number = match shell.core().training().routine(routine) {
                myos_app::Screen::Ready(view) => view.routine.number,
                _ => return None,
            };
            let reach = sent
                .read()
                .data()
                .map_or_else(RoutineReach::default, |sent| routine_reach(sent, routine));
            Some(t!(
                "pro-routine-meta",
                owner = owner.clone(),
                count = i64::from(reach.clients),
                version = i64::from(number)
            ))
        });
        let on_assign = self.on_assign.clone();
        let mut back_nav = nav;
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(ui::Space::LG)
            // Back to the library (the routine open takes the page).
            .maybe_child(draft.is_some().then(|| {
                ui::IconButton::new(IconName::Back, common::t("pro-routines-library"))
                    .on_press(move || back_nav.write().close_editor())
            }))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(ui::Space::XS)
                    .child(ui::Text::new(title).role(ui::TextRole::PageTitle))
                    .maybe_child(meta.map(|meta| {
                        ui::Text::new(meta)
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted)
                    })),
            )
            .maybe_child(on_assign.map(|on_assign| {
                ui::Button::primary(common::t("pro-assign-clients"))
                    .size(ui::ButtonSize::Medium)
                    .enabled(draft.is_some())
                    .on_press(move || on_assign.call(()))
            }))
            .into_element()
    }
}

/// Whether `card` shares training now (a routine needs it).
fn shares_training(card: &ClientCard) -> bool {
    card.entry.link.ended_at_ms.is_none() && card.shared.contains(&GrantCategory::Training)
}

/// DP2's "Asignar a": clients, how it arrives, the start day.
#[derive(Clone, PartialEq)]
pub struct AssignPane {
    /// A client picked beforehand.
    pub assign_to: Option<Uuid>,
    /// Back to the editor (narrow windows, where the pane replaces it).
    pub on_back: Option<EventHandler<()>>,
}

impl Component for AssignPane {
    #[expect(
        clippy::too_many_lines,
        reason = "DP2's pane: search, clients, delivery, start, send"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let core = shell.core().clone();
        let (slot, clients) = use_observable(|| Observable::new(Remote::<Vec<ClientCard>>::Idle));
        let (sent_slot, sent) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let query = use_state(String::new);
        let preset = self.assign_to;
        let mut picked = use_state(move || preset.into_iter().collect::<Vec<Uuid>>());
        let mut delivery = use_state(|| Delivery::Follow);
        let mut start = use_state(|| None::<jiff::civil::Date>);
        let mut choosing_day = use_state(|| false);
        let (outcome_slot, outcome) =
            use_observable(|| Observable::new(None::<(usize, Vec<String>)>));
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            let sent_slot = sent_slot.clone();
            move || {
                core.pro().load_clients(&slot);
                core.pro().load_sent(&sent_slot);
            }
        });
        let today = core.today();
        let now = core.now().as_millisecond();
        let draft = nav.read().editor().cloned();
        let routine = draft.as_ref().and_then(|draft| draft.routine);
        let dirty = draft.as_ref().is_some_and(crate::nav::EditorDraft::dirty);
        let list: Vec<ClientCard> = clients
            .read()
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|card| card.entry.link.ended_at_ms.is_none())
            .collect();
        let held: Vec<Uuid> = match (routine, sent.read().data()) {
            (Some(routine), Some(sent)) => sent
                .iter()
                .filter(|delivery| {
                    delivery.about_id == Some(routine.uuid())
                        && matches!(
                            delivery.state,
                            myos_api::deliveries::DeliveryState::Pending
                                | myos_api::deliveries::DeliveryState::Accepted
                        )
                })
                .map(|delivery| delivery.client_id)
                .collect(),
            _ => Vec::new(),
        };
        let mut children = vec![
            ui::Text::new(common::t("pro-assign-title"))
                .role(ui::TextRole::Title2)
                .into_element(),
        ];
        if let Some(on_back) = self.on_back.clone() {
            children.push(
                ui::Button::ghost(common::t("pro-assign-back"))
                    .icon(IconName::ChevronLeft)
                    .on_press(move || on_back.call(()))
                    .into_element(),
            );
        }
        children.push(ui::SearchField::new(query, common::t("pro-assign-search")).into_element());
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&clients.read(), now, move || {
            retry_core.pro().load_clients(&retry_slot);
        }) {
            children.push(status);
        }
        let typed = query.read().trim().to_lowercase();
        let mut group = ui::ListGroup::new();
        let mut shown = 0;
        for card in &list {
            let name = client_name(&card.entry);
            if !typed.is_empty() && !name.to_lowercase().contains(&typed) {
                continue;
            }
            shown += 1;
            let client = card.entry.link.client_id;
            let can = shares_training(card);
            let checked = picked.read().contains(&client);
            let mut row = ui::ListRow::new(name)
                .leading(ui::Leading::Check(checked && can))
                .enabled(can)
                .on_press(move || {
                    let mut picked = picked.write();
                    if let Some(at) = picked.iter().position(|item| *item == client) {
                        picked.remove(at);
                    } else {
                        picked.push(client);
                    }
                });
            if !can {
                row = row.subtitle_signal(common::t("pro-assign-no-training"), ui::Signal::Excess);
            } else if held.contains(&client) {
                row = row.subtitle(common::t("pro-assign-has-it"));
            }
            group = group.row(row);
        }
        if clients.read().data().is_some() {
            children.push(if list.is_empty() {
                ui::Text::new(common::t("pro-assign-no-clients"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element()
            } else if shown == 0 {
                ui::Text::new(common::t("pro-clients-none-match"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element()
            } else {
                group.into_element()
            });
        }
        children.push(
            ui::SectionHeader::new(common::t("pro-assign-how").to_uppercase()).into_element(),
        );
        for (choice, icon, title, detail) in [
            (
                Delivery::Follow,
                IconName::Sync,
                "pro-assign-follow",
                "pro-assign-follow-detail",
            ),
            (
                Delivery::Copy,
                IconName::Document,
                "pro-assign-copy",
                "pro-assign-copy-detail",
            ),
        ] {
            children.push(
                ui::SelectOption::new(icon, common::t(title))
                    .description(common::t(detail))
                    .selected(delivery() == choice)
                    .on_press(move || delivery.set(choice))
                    .into_element(),
            );
        }
        children.push(
            ui::SectionHeader::new(common::t("pro-assign-start").to_uppercase()).into_element(),
        );
        let start_day = start().filter(|day| *day > today);
        children.push(
            ui::PickerField::new(
                IconName::Calendar,
                start_day.map_or_else(|| common::t("pro-assign-today"), crate::format::day_long),
            )
            .on_press(move || choosing_day.toggle())
            .into_element(),
        );
        if choosing_day()
            && let Some(first) = crate::format::cldr(today)
        {
            children.push(
                ui::DatePicker::new(start_day.and_then(crate::format::cldr), first)
                    .first_day(crate::format::calendar_first_day())
                    .min(first)
                    .on_select(move |picked: istmo_i18n::Date| {
                        if let Some(day) = crate::format::civil(picked) {
                            start.set(Some(day));
                        }
                        choosing_day.set(false);
                    })
                    .into_element(),
            );
        }
        let usable: Vec<Uuid> = picked
            .read()
            .iter()
            .copied()
            .filter(|client| {
                list.iter()
                    .any(|card| card.entry.link.client_id == *client && shares_training(card))
            })
            .collect();
        if routine.is_none() || dirty {
            children.push(
                ui::Text::new(common::t("pro-assign-save-first"))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
        }
        let assign = shell;
        let names: Vec<(Uuid, String)> = list
            .iter()
            .map(|card| (card.entry.link.client_id, client_name(&card.entry)))
            .collect();
        let count = usable.len();
        let outcome_slot = outcome_slot;
        children.push(
            ui::Button::primary(if count == 0 {
                common::t("pro-assign-send-none")
            } else {
                t!("pro-assign-send", count = count as i64)
            })
            .size(ui::ButtonSize::Large)
            .expanded()
            .enabled(count > 0 && routine.is_some() && !dirty)
            .loading(matches!(*progress.read(), Action::Running))
            .on_press(move || {
                let Some(routine) = routine else {
                    return;
                };
                let clients = usable.clone();
                let names = names.clone();
                let how = *delivery.peek();
                let day = *start.peek();
                let sent_slot = sent_slot.clone();
                let outcome = outcome_slot.clone();
                assign.haptic(Haptic::Selection);
                assign.core().perform(&action, move |app| {
                    let answers = app.pro().assign_routine(routine, &clients, how, day)?;
                    let missed: Vec<String> = answers
                        .iter()
                        .filter(|(_, answer)| answer.is_err())
                        .filter_map(|(client, _)| {
                            names
                                .iter()
                                .find(|(id, _)| id == client)
                                .map(|(_, name)| name.clone())
                        })
                        .collect();
                    outcome.set(Some((answers.len() - missed.len(), missed)));
                    app.pro().load_sent(&sent_slot);
                    Ok(())
                });
                picked.write().clear();
            })
            .into_element(),
        );
        if let Some((sent_to, missed)) = outcome.read().clone() {
            if sent_to > 0 {
                children.push(
                    ui::Banner::new(
                        ui::Signal::Positive,
                        IconName::Check,
                        t!("pro-assign-sent", count = sent_to as i64),
                    )
                    .into_element(),
                );
            }
            if !missed.is_empty() {
                children.push(
                    ui::Banner::new(
                        ui::Signal::Excess,
                        IconName::Alert,
                        t!("pro-assign-failed", names = missed.join(", ")),
                    )
                    .into_element(),
                );
            }
        }
        children.extend(action_error(&progress.read()));
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
            .into_element()
    }
}
