//! The professional panel (D2–D5, DP1, DP6).
//!
//! Clients with their summaries, one client's shared data, alerts, the
//! organization. The same window
//! switches between it and the user's own training ("Mi entrenamiento" /
//! "Panel profesional", a setting of the device).
//!
//! Every read of a client is the server's audited read; a category the
//! client does not share shows as not shared (with a request for it, once),
//! a client who stopped sharing shows what is left to do.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::links::ClientEntry;
use myos_api::orgs::{OrgRole, Organization, ProfessionalKind, ProfessionalProfile};
use myos_api::summary::{AlertKind, ClientSummary};
use myos_api::{CycleLevel, GrantCategory};
use myos_app::orgs::{OrgView, Permissions};
use myos_app::pro::{ClientCard, ClientDetail, ClientInvite};
use myos_app::settings::PanelMode;
use myos_app::state::Remote;
use myos_app::{Action, Observable};
use myos_core::code::Code as _;
use myos_core::muscle::Muscle;
use myos_uikit::{self as ui, IconName, MuscleMapState, RegionState};
use uuid::Uuid;

use super::common;
use super::settings::{action_error, remote_status};
use crate::context::{use_observable, use_shell};
use crate::platform::Haptic;

/// A page of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// D2 / D4: the clients.
    Clients,
    /// D3 / D5: one client.
    Client(Uuid),
    /// DP1: alerts across clients.
    Alerts,
    /// DP6: the organization.
    Organization,
}

/// The panel: its own sidebar (rail on medium widths), the page chosen.
#[derive(Clone, PartialEq)]
pub struct ProPanel;

/// How a client shows: the name they gave, else "Cliente".
fn client_name(entry: &ClientEntry) -> String {
    entry
        .link
        .client_name
        .clone()
        .unwrap_or_else(|| common::t("pro-client-unnamed"))
}

/// The name of a category.
fn category_name(category: GrantCategory) -> String {
    common::t(match category {
        GrantCategory::Training => "pro-category-training",
        GrantCategory::Body => "pro-category-body",
        GrantCategory::Diet => "pro-category-diet",
        GrantCategory::Wellbeing => "pro-category-wellbeing",
        GrantCategory::Cycle => "pro-category-cycle",
    })
}

/// The goal's name from its code.
fn goal_name(code: u16) -> Option<String> {
    myos_core::profile::Goal::from_code(code).map(super::suggestion::goal_name)
}

/// An alert in words ("Sin entrenar · 9 días").
fn alert_text(kind: AlertKind, value: i64) -> String {
    match kind {
        AlertKind::NoTraining => t!("pro-alert-no-training", days = value),
        AlertKind::Imbalance => common::t("pro-alert-imbalance"),
        AlertKind::WeightOffTrack => common::t("pro-alert-weight"),
        AlertKind::EffortRising => common::t("pro-alert-effort"),
        AlertKind::DietOffPlan => t!("pro-alert-diet", days = value),
    }
}

/// The signal of an alert: training ones blue (a deficit), the rest coral.
const fn alert_signal(kind: AlertKind) -> ui::Signal {
    match kind {
        AlertKind::Imbalance | AlertKind::EffortRising => ui::Signal::Deficit,
        AlertKind::NoTraining | AlertKind::WeightOffTrack | AlertKind::DietOffPlan => {
            ui::Signal::Excess
        }
    }
}

/// The body map a summary carries.
fn summary_map(summary: &ClientSummary) -> MuscleMapState {
    summary
        .map
        .iter()
        .filter_map(|cell| {
            let muscle = Muscle::from_code(cell.muscle)?;
            let state = match cell.level {
                0 => RegionState::Empty,
                1 => RegionState::Load(1),
                2 => RegionState::Load(2),
                3 => RegionState::Load(3),
                _ => RegionState::Excess,
            };
            Some([
                (common::region(muscle), ui::Side::Left, state),
                (common::region(muscle), ui::Side::Right, state),
            ])
        })
        .flatten()
        .collect()
}

/// A day number of the API as a date.
fn api_day(day: i32) -> Option<jiff::civil::Date> {
    jiff::civil::date(1970, 1, 1)
        .checked_add(jiff::Span::new().days(i64::from(day)))
        .ok()
}

/// "Hoy", "Ayer", "9 nov" for the last session.
fn last_session(summary: Option<&ClientSummary>, today: jiff::civil::Date) -> String {
    summary
        .and_then(|summary| summary.last_session_day)
        .and_then(api_day)
        .map_or_else(
            || common::t("pro-no-session"),
            |day| crate::format::relative_day(day, today),
        )
}

impl Component for ProPanel {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let mut page = use_state(|| Page::Clients);
        let (profile_slot, profile) = use_observable(|| Observable::new(Remote::Idle));
        let (orgs_slot, orgs) =
            use_observable(|| Observable::new(Remote::<Vec<Organization>>::Idle));
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let signed_in = matches!(*auth.read(), myos_app::AuthState::SignedIn(_));
        use_side_effect({
            let core = core.clone();
            let profile_slot = profile_slot.clone();
            let orgs_slot = orgs_slot.clone();
            move || {
                if matches!(*auth.read(), myos_app::AuthState::SignedIn(_))
                    && matches!(profile_slot.get(), Remote::Idle)
                {
                    core.pro().load_profile(&profile_slot);
                    core.orgs().load_list(&orgs_slot);
                }
            }
        });
        let org = orgs.read().data().and_then(|list| list.first().cloned());
        let profile_data: Option<Option<ProfessionalProfile>> = profile.read().data().cloned();
        let body = if signed_in {
            match profile_data {
                Some(Some(profile)) => match page() {
                    Page::Clients => ClientsPage {
                        page,
                        profile,
                        org: org.clone(),
                    }
                    .into_element(),
                    Page::Client(client) => ClientPage { client, page }.into_element(),
                    Page::Alerts => AlertsPage { page }.into_element(),
                    Page::Organization => {
                        let core = core;
                        let slot = orgs_slot;
                        OrgPage {
                            org: org.clone(),
                            on_changed: EventHandler::new(move |()| core.orgs().load_list(&slot)),
                        }
                        .into_element()
                    }
                },
                Some(None) => {
                    let core = core;
                    let slot = profile_slot;
                    ProfileSetup {
                        on_saved: EventHandler::new(move |()| core.pro().load_profile(&slot)),
                    }
                    .into_element()
                }
                None => {
                    let retry_core = core.clone();
                    let retry_slot = profile_slot;
                    common::page(vec![
                        common::nav_bar(common::t("pro-title")).into_element(),
                        remote_status(&profile.read(), core.now().as_millisecond(), move || {
                            retry_core.pro().load_profile(&retry_slot);
                        })
                        .unwrap_or_else(|| ui::Spinner::new().into_element()),
                    ])
                }
            }
        } else {
            ProSignedOut.into_element()
        };
        let current = page();
        let destinations = [
            (Page::Clients, IconName::Users, "pro-nav-clients"),
            (Page::Alerts, IconName::Alert, "pro-nav-alerts"),
            (
                Page::Organization,
                IconName::Settings,
                "pro-nav-organization",
            ),
        ]
        .into_iter()
        .map(|(target, icon, label)| {
            let active = match (target, current) {
                (Page::Clients, Page::Clients | Page::Client(_)) => true,
                (target, current) => target == current,
            };
            ui::Destination::new(icon, common::t(label))
                .active(active)
                .on_press(move || page.set(target))
                .in_tab_bar()
        })
        .collect::<Vec<_>>();
        let context = org.as_ref().map_or_else(
            || common::t("pro-context"),
            |org| t!("pro-context-org", org = org.name.clone()),
        );
        ui::AppShell::new(destinations, ui::ToastHost::default().child(body))
            .context(context)
            .footer(ModeSwitch(PanelMode::Personal))
            .into_element()
    }
}

/// The footer button that switches the window to the other side.
#[derive(Clone, PartialEq)]
pub struct ModeSwitch(pub PanelMode);

impl Component for ModeSwitch {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let target = self.0;
        ui::Button::secondary(common::t(match target {
            PanelMode::Personal => "pro-mode-personal",
            PanelMode::Professional => "pro-mode-professional",
        }))
        .size(ui::ButtonSize::Medium)
        .icon(match target {
            PanelMode::Personal => IconName::Profile,
            PanelMode::Professional => IconName::Users,
        })
        .expanded()
        .on_press(move || {
            if let Err(err) = shell.core().settings().set_panel_mode(target) {
                log::warn!("the panel mode was not changed: {err}");
            }
        })
    }
}

/// The panel needs the account (clients' data never stays on a device).
#[derive(Clone, PartialEq)]
struct ProSignedOut;

impl Component for ProSignedOut {
    fn render(&self) -> impl IntoElement {
        let mut nav = crate::context::use_nav();
        common::page(vec![
            common::nav_bar(common::t("pro-title")).into_element(),
            ui::EmptyState::new(
                common::t("pro-signed-out-title"),
                common::t("pro-signed-out-body"),
            )
            .art(ui::EmptyArt::Icon(IconName::Users))
            .into_element(),
            ui::Button::primary(common::t("pro-sign-in"))
                .size(ui::ButtonSize::Large)
                .on_press(move || nav.write().open(crate::nav::Sheet::SignIn))
                .into_element(),
        ])
    }
}

/// D4's first step: become a professional (name and kind).
#[derive(Clone, PartialEq)]
struct ProfileSetup {
    on_saved: EventHandler<()>,
}

impl Component for ProfileSetup {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let name = use_state(String::new);
        let mut kind = use_state(|| ProfessionalKind::Trainer);
        let mut tried = use_state(|| false);
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let saved = self.on_saved.clone();
        use_side_effect(move || {
            if matches!(*progress.read(), Action::Done) {
                saved.call(());
            }
        });
        let missing = tried() && name.read().trim().is_empty();
        let kinds = [
            (ProfessionalKind::Trainer, "pro-kind-trainer"),
            (ProfessionalKind::Nutritionist, "pro-kind-nutritionist"),
            (ProfessionalKind::Other, "pro-kind-other"),
        ]
        .into_iter()
        .map(|(choice, label)| {
            ui::Chip::new(common::t(label))
                .kind(if kind() == choice {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || kind.set(choice))
                .into_element()
        });
        let save = shell;
        let mut children = vec![
            common::nav_bar(common::t("pro-setup-title")).into_element(),
            ui::Text::new(common::t("pro-setup-body"))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted)
                .into_element(),
            ui::TextField::new(name)
                .label(common::t("pro-setup-name"))
                .placeholder(common::t("pro-setup-name-hint"))
                .error(missing.then(|| common::t("pro-setup-name-missing")))
                .into_element(),
            ui::SectionHeader::new(common::t("pro-setup-kind").to_uppercase()).into_element(),
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(kinds)
                .into_element(),
            ui::Button::primary(common::t("pro-setup-create"))
                .size(ui::ButtonSize::Large)
                .expanded()
                .loading(matches!(*progress.read(), Action::Running))
                .on_press(move || {
                    tried.set(true);
                    let typed = name.peek().trim().to_owned();
                    if typed.is_empty() {
                        save.haptic(Haptic::Warning);
                        return;
                    }
                    let profile = ProfessionalProfile {
                        display_name: typed,
                        kind: *kind.peek(),
                    };
                    save.core().perform(&action, move |app| {
                        app.pro().set_profile(&profile).map(drop)
                    });
                })
                .into_element(),
        ];
        children.extend(action_error(&progress.read()));
        children.push(ConsentSteps.into_element());
        common::page(children)
    }
}

/// D4's "Cómo funciona el consentimiento".
#[derive(Clone, PartialEq)]
struct ConsentSteps;

impl Component for ConsentSteps {
    fn render(&self) -> impl IntoElement {
        let steps = [
            ("pro-consent-1-title", "pro-consent-1-body"),
            ("pro-consent-2-title", "pro-consent-2-body"),
            ("pro-consent-3-title", "pro-consent-3-body"),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (title, body))| {
            ui::ListRow::new(common::t(title))
                .subtitle(common::t(body))
                .leading(ui::Leading::Avatar((index + 1).to_string().into()))
        });
        let mut group = ui::ListGroup::new();
        for step in steps {
            group = group.row(step);
        }
        ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("pro-consent-title")).role(ui::TextRole::CardTitle))
            .child(group)
            .into_element()
    }
}

/// Which clients D2 lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Alerts,
    Idle,
    Diet,
}

/// The last session was more than a week ago (or never).
fn idle(entry: &ClientEntry, today: jiff::civil::Date) -> bool {
    let cutoff = today
        .checked_sub(jiff::Span::new().days(7))
        .unwrap_or(today);
    entry
        .summary
        .as_ref()
        .and_then(|summary| summary.last_session_day)
        .and_then(api_day)
        .is_none_or(|day| day < cutoff)
}

/// D2: the clients (D4 when there are none).
#[derive(Clone, PartialEq)]
struct ClientsPage {
    page: State<Page>,
    profile: ProfessionalProfile,
    org: Option<Organization>,
}

impl Component for ClientsPage {
    #[expect(
        clippy::too_many_lines,
        reason = "D2's header, figures, filters and table"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let mut page = self.page;
        let (slot, clients) = use_observable(|| Observable::new(Remote::<Vec<ClientCard>>::Idle));
        let mut filter = use_state(|| Filter::All);
        let query = use_state(String::new);
        let mut inviting = use_state(|| false);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.pro().load_clients(&slot)
        });
        let today = core.today();
        let now = core.now().as_millisecond();
        let wide = ui::use_width_class() != ui::WidthClass::Compact;
        let mut children = Vec::new();
        let list: Vec<ClientCard> = clients.read().data().cloned().unwrap_or_default();
        let live: Vec<&ClientCard> = list
            .iter()
            .filter(|card| card.entry.link.ended_at_ms.is_none())
            .collect();
        let attention = live.iter().filter(|card| card.alerts > 0).count();
        let invite = ui::Button::primary(common::t("pro-invite"))
            .size(ui::ButtonSize::Medium)
            .icon(IconName::Plus)
            .on_press(move || inviting.set(true))
            .into_element();
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(ui::Space::LG)
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(ui::Space::XS)
                        .child(
                            ui::Text::new(common::t("pro-clients-title"))
                                .role(ui::TextRole::PageTitle),
                        )
                        .child(
                            ui::Text::new(if list.is_empty() {
                                common::t("pro-clients-none-yet")
                            } else {
                                t!(
                                    "pro-clients-subtitle",
                                    count = live.len() as i64,
                                    attention = attention as i64
                                )
                            })
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                        ),
                )
                .child(invite)
                .into_element(),
        );
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&clients.read(), now, move || {
            retry_core.pro().load_clients(&retry_slot);
        }) {
            children.push(status);
        }
        if inviting() {
            children.push(
                InvitePanel {
                    org: self.org.as_ref().map(|org| org.id),
                    on_close: EventHandler::new(move |()| inviting.set(false)),
                }
                .into_element(),
            );
        }
        if clients.read().data().is_some() && list.is_empty() {
            children.push(FirstClient.into_element());
            children.push(ConsentSteps.into_element());
            return common::page_of(common::GRID_WIDTH, children);
        }
        if !list.is_empty() {
            // The figures over the live clients.
            let adherences: Vec<u32> = live
                .iter()
                .filter_map(|card| card.entry.summary.as_ref()?.week_adherence_bp)
                .collect();
            let mean = (!adherences.is_empty()).then(|| {
                adherences.iter().map(|bp| u64::from(*bp)).sum::<u64>() / adherences.len() as u64
            });
            let week_start = myos_core::volume::DaySpan::iso_week(today).first();
            let trained = live
                .iter()
                .filter(|card| {
                    card.entry
                        .summary
                        .as_ref()
                        .and_then(|summary| summary.last_session_day)
                        .and_then(api_day)
                        .is_some_and(|day| day >= week_start)
                })
                .count();
            let soon = now + 7 * 86_400_000;
            let expiring = live
                .iter()
                .filter(|card| {
                    card.entry.link.grants.iter().any(|grant| {
                        grant.revoked_at_ms.is_none()
                            && grant.expires_at_ms.is_some_and(|at| at > now && at <= soon)
                    })
                })
                .count();
            let figure = |label: String, value: String, note: String| {
                ui::Card::new()
                    .width(Size::flex(1.))
                    .child(
                        ui::Text::new(label)
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                    )
                    .child(ui::Text::new(value).role(ui::TextRole::Display))
                    .child(
                        ui::Text::new(note)
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Muted),
                    )
                    .into_element()
            };
            let figures = vec![
                figure(
                    common::t("pro-figure-adherence"),
                    mean.map_or_else(
                        || "\u{2014}".to_owned(),
                        |bp| crate::format::percent(bp as f64 / 10_000.0),
                    ),
                    common::t("pro-figure-adherence-note"),
                ),
                figure(
                    common::t("pro-figure-trained"),
                    format!("{trained} / {}", live.len()),
                    t!(
                        "pro-figure-trained-note",
                        count = (live.len() - trained) as i64
                    ),
                ),
                figure(
                    common::t("pro-figure-alerts"),
                    live.iter().map(|card| card.alerts).sum::<u32>().to_string(),
                    t!("pro-figure-alerts-note", count = attention as i64),
                ),
                figure(
                    common::t("pro-figure-expiring"),
                    expiring.to_string(),
                    common::t("pro-figure-expiring-note"),
                ),
            ];
            children.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(if wide {
                        Content::flex()
                    } else {
                        Content::wrap_spacing(ui::Space::MD)
                    })
                    .spacing(ui::Space::MD)
                    .children(figures)
                    .into_element(),
            );
            let count = |keep: Filter| {
                live.iter()
                    .filter(|card| matches(keep, card, today))
                    .count() as i64
            };
            children.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
                    .spacing(ui::Space::SM)
                    .children(
                        [
                            (Filter::All, "pro-filter-all"),
                            (Filter::Alerts, "pro-filter-alerts"),
                            (Filter::Idle, "pro-filter-idle"),
                            (Filter::Diet, "pro-filter-diet"),
                        ]
                        .into_iter()
                        .map(|(choice, label)| {
                            ui::Chip::new(crate::CATALOG.text_with(
                                label,
                                &[("count", istmo_i18n::Arg::from(count(choice)))],
                            ))
                            .kind(if filter() == choice {
                                ui::ChipKind::Selected
                            } else {
                                ui::ChipKind::Neutral
                            })
                            .on_press(move || filter.set(choice))
                            .into_element()
                        }),
                    )
                    .into_element(),
            );
            children.push(
                ui::TextField::new(query)
                    .placeholder(common::t("pro-search"))
                    .into_element(),
            );
            let typed = query.read().trim().to_lowercase();
            let mut group = ui::ListGroup::new();
            let mut shown = 0;
            for card in &list {
                let ended = card.entry.link.ended_at_ms.is_some();
                if !ended && !matches(filter(), card, today) {
                    continue;
                }
                if !typed.is_empty() && !client_name(&card.entry).to_lowercase().contains(&typed) {
                    continue;
                }
                shown += 1;
                let client = card.entry.link.client_id;
                group = group.row(client_row(card, today, wide).on_press(move || {
                    page.set(Page::Client(client));
                }));
            }
            if shown == 0 {
                children.push(
                    ui::Text::new(common::t("pro-clients-none-match"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
            } else {
                children.push(group.into_element());
            }
        }
        let _ = &self.profile;
        common::page_of(common::GRID_WIDTH, children)
    }
}

/// Whether `card` shows under `filter`.
fn matches(filter: Filter, card: &ClientCard, today: jiff::civil::Date) -> bool {
    match filter {
        Filter::All => true,
        Filter::Alerts => card.alerts > 0,
        Filter::Idle => idle(&card.entry, today),
        Filter::Diet => card.shared.contains(&GrantCategory::Diet),
    }
}

/// One client in D2's list: name and team, goal, four weeks of adherence,
/// the week's body map, the first alert, the last session.
fn client_row(card: &ClientCard, today: jiff::civil::Date, wide: bool) -> ui::ListRow {
    let entry = &card.entry;
    let name = client_name(entry);
    let team = if entry.team.is_empty() {
        None
    } else {
        Some(t!(
            "pro-client-team",
            names = entry
                .team
                .iter()
                .map(|colleague| colleague.display_name.clone())
                .collect::<Vec<_>>()
                .join(" + ")
        ))
    };
    let summary = entry.summary.as_ref();
    let mut parts = Vec::new();
    if entry.link.ended_at_ms.is_some() {
        parts.push(common::t("pro-client-stopped"));
    } else {
        if let Some(goal) = summary.and_then(|summary| summary.goal).and_then(goal_name) {
            parts.push(goal);
        }
        parts.push(last_session(summary, today));
        if let Some(alert) = summary.and_then(|summary| summary.alerts.first()) {
            parts.push(alert_text(alert.kind, alert.value));
        }
    }
    let mut row = ui::ListRow::new(name.clone())
        .subtitle(team.map_or_else(
            || parts.join(" \u{00B7} "),
            |team| format!("{team} \u{00B7} {}", parts.join(" \u{00B7} ")),
        ))
        .leading(ui::Leading::Avatar(name.into()));
    if wide && let Some(summary) = summary {
        row = row.trailing(ui::Trailing::Element(
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(ui::Space::MD)
                .child(adherence_bars(last_weeks(&summary.adherence_weeks, 4)))
                .child(
                    ui::MuscleMap::new(ui::BodyView::Front)
                        .state(summary_map(summary))
                        .width(Size::px(28.))
                        .height(Size::px(56.)),
                )
                .into_element(),
        ));
    } else {
        row = row.trailing(ui::Trailing::Chevron);
    }
    row
}

/// The last `count` weeks of a summary's adherence (it may carry eight).
fn last_weeks(weeks: &[Option<u32>], count: usize) -> &[Option<u32>] {
    weeks
        .get(weeks.len().saturating_sub(count)..)
        .unwrap_or(weeks)
}

/// D2's four adherence bars and the last week's percentage.
fn adherence_bars(weeks: &[Option<u32>]) -> Element {
    let palette = ui::use_theme().palette;
    let bars = weeks.iter().map(|week| {
        let (height, fill) = match week {
            Some(bp) if *bp >= 7_000 => (22., palette.accent),
            Some(bp) if *bp >= 4_000 => (16., palette.map_levels[2]),
            Some(_) => (10., palette.excess),
            None => (6., palette.surface_sunken),
        };
        rect()
            .width(Size::px(12.))
            .height(Size::px(height))
            .corner_radius(4.)
            .background(fill)
            .into_element()
    });
    let last = weeks.last().copied().flatten().map_or_else(
        || "\u{2014}".to_owned(),
        |bp| crate::format::percent(f64::from(bp) / 10_000.0),
    );
    rect()
        .horizontal()
        .cross_align(Alignment::End)
        .spacing(ui::Space::XS)
        .children(bars)
        .child(ui::Text::new(last).role(ui::TextRole::Label))
        .into_element()
}

/// D4's "Invita a tu primer cliente".
#[derive(Clone, PartialEq)]
struct FirstClient;

impl Component for FirstClient {
    fn render(&self) -> impl IntoElement {
        ui::Card::new()
            .width(Size::fill())
            .child(
                ui::EmptyState::new(common::t("pro-first-title"), common::t("pro-first-body"))
                    .art(ui::EmptyArt::Icon(IconName::UserPlus)),
            )
            .into_element()
    }
}

/// An invitation: what the client is asked to share, then the link, its
/// QR code and the code to type, shown once.
#[derive(Clone, PartialEq)]
struct InvitePanel {
    org: Option<Uuid>,
    on_close: EventHandler<()>,
}

impl Component for InvitePanel {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut chosen = use_state(|| {
            vec![
                GrantCategory::Training,
                GrantCategory::Body,
                GrantCategory::Wellbeing,
            ]
        });
        let mut cycle = use_state(|| None::<CycleLevel>);
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let (made, created) = use_observable(|| Observable::new(None::<ClientInvite>));
        let org = self.org;
        let close = self.on_close.clone();
        let mut rows = ui::ListGroup::new();
        for category in [
            GrantCategory::Training,
            GrantCategory::Body,
            GrantCategory::Diet,
            GrantCategory::Wellbeing,
        ] {
            rows = rows.row(
                ui::ListRow::new(category_name(category))
                    .trailing(ui::Trailing::Check(chosen.read().contains(&category)))
                    .on_press(move || {
                        let mut chosen = chosen.write();
                        if let Some(at) = chosen.iter().position(|item| *item == category) {
                            chosen.remove(at);
                        } else {
                            chosen.push(category);
                        }
                    }),
            );
        }
        let cycle_chips = [
            (None, "pro-cycle-none"),
            (Some(CycleLevel::Limited), "pro-cycle-limited"),
            (Some(CycleLevel::Full), "pro-cycle-full"),
        ]
        .into_iter()
        .map(|(level, label)| {
            ui::Chip::new(common::t(label))
                .kind(if cycle() == level {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || cycle.set(level))
                .into_element()
        });
        let create = shell.clone();
        let base = shell
            .links()
            .base_for(myos_app::links::LinkKind::ClientInvitation);
        let mut children = vec![
            ui::Text::new(common::t("pro-invite-title"))
                .role(ui::TextRole::CardTitle)
                .into_element(),
            ui::Text::new(common::t("pro-invite-body"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
            rows.into_element(),
            ui::SectionHeader::new(common::t("pro-category-cycle").to_uppercase()).into_element(),
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(cycle_chips)
                .into_element(),
        ];
        match created.read().clone() {
            Some(invite) => {
                let copy = shell.clone();
                let share = shell;
                let url = invite.url.clone();
                let shared = invite.url.clone();
                children.push(
                    ui::QrCode::new(invite.qr_payload.clone(), common::t("pro-invite-qr"))
                        .caption(common::t("pro-invite-qr-caption"))
                        .into_element(),
                );
                children.push(
                    ui::Text::new(invite.url)
                        .role(ui::TextRole::Body)
                        .into_element(),
                );
                children.push(
                    rect()
                        .horizontal()
                        .spacing(ui::Space::SM)
                        .child(
                            ui::Button::primary(common::t("pro-invite-copy"))
                                .size(ui::ButtonSize::Medium)
                                .icon(IconName::Link)
                                .on_press(move || {
                                    copy.platform().copy_text(&url);
                                    copy.haptic(Haptic::Success);
                                    common::toast(common::t("pro-invite-copied"));
                                }),
                        )
                        .child(
                            ui::Button::secondary(common::t("pro-invite-share"))
                                .size(ui::ButtonSize::Medium)
                                .icon(IconName::Share)
                                .on_press(move || {
                                    share
                                        .platform()
                                        .share_link(&common::t("pro-invite-subject"), &shared);
                                }),
                        )
                        .into_element(),
                );
                children.push(
                    ui::Text::new(common::t("pro-invite-once"))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
            }
            None => {
                children.push(
                    ui::Button::primary(common::t("pro-invite-create"))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .loading(matches!(*progress.read(), Action::Running))
                        .on_press(move || {
                            let mut categories = chosen.peek().clone();
                            let level = *cycle.peek();
                            if level.is_some() {
                                categories.push(GrantCategory::Cycle);
                            }
                            if categories.is_empty() {
                                create.haptic(Haptic::Warning);
                                return;
                            }
                            let made = made.clone();
                            let base = base.clone();
                            create.core().perform(&action, move |app| {
                                let invite =
                                    app.pro().invite_client(categories, level, org, 72, &base)?;
                                made.set(Some(invite));
                                Ok(())
                            });
                        })
                        .into_element(),
                );
            }
        }
        children.extend(action_error(&progress.read()));
        children.push(
            ui::Button::secondary(common::t("pro-close"))
                .size(ui::ButtonSize::Medium)
                .on_press(move || close.call(()))
                .into_element(),
        );
        ui::Card::new()
            .width(Size::fill())
            .children(children)
            .into_element()
    }
}

/// D3 / D5: one client.
#[derive(Clone, PartialEq)]
struct ClientPage {
    client: Uuid,
    page: State<Page>,
}

/// D3's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Summary,
    Training,
    Body,
    Cycle,
    Notes,
}

impl Component for ClientPage {
    #[expect(clippy::too_many_lines, reason = "D3's header, tabs and every state")]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let client = self.client;
        let mut page = self.page;
        let (slot, detail) = use_observable(|| Observable::new(Remote::<ClientDetail>::Idle));
        let (list_slot, list) = use_observable(|| Observable::new(Remote::<Vec<ClientCard>>::Idle));
        let mut tab = use_state(|| Tab::Summary);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            let list_slot = list_slot;
            move || {
                core.pro().load_clients(&list_slot);
                core.pro().load_client(client, &slot);
            }
        });
        let now = core.now().as_millisecond();
        let today = core.today();
        let card = list.read().data().and_then(|list| {
            list.iter()
                .find(|card| card.entry.link.client_id == client)
                .cloned()
        });
        let name = card.as_ref().map_or_else(
            || common::t("pro-client-unnamed"),
            |card| client_name(&card.entry),
        );
        let mut children = vec![
            common::nav_bar(name.clone())
                .on_back(move || page.set(Page::Clients))
                .into_element(),
        ];
        if let Some(card) = &card {
            let since = crate::screens::settings::day_of(card.entry.link.created_at_ms, &core);
            let mut line = Vec::new();
            if let Some(goal) = card
                .entry
                .summary
                .as_ref()
                .and_then(|summary| summary.goal)
                .and_then(goal_name)
            {
                line.push(goal);
            }
            line.push(t!("pro-client-since", day = since));
            children.push(
                ui::Text::new(line.join(" \u{00B7} "))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
            if card.entry.link.ended_at_ms.is_some() {
                children.push(
                    Stopped {
                        card: card.clone(),
                        page: self.page,
                    }
                    .into_element(),
                );
                return common::page_of(common::GRID_WIDTH, children);
            }
            let shared: Vec<String> = card.shared.iter().map(|c| category_name(*c)).collect();
            children.push(
                ui::Tag::new(
                    ui::Signal::Neutral,
                    t!("pro-client-shares", list = shared.join(", ")),
                )
                .into_element(),
            );
        }
        children.push(
            ui::SegmentedControl::new(
                vec![
                    common::t("pro-tab-summary").into(),
                    common::t("pro-tab-training").into(),
                    common::t("pro-tab-body").into(),
                    common::t("pro-tab-cycle").into(),
                    common::t("pro-tab-notes").into(),
                ],
                match tab() {
                    Tab::Summary => 0,
                    Tab::Training => 1,
                    Tab::Body => 2,
                    Tab::Cycle => 3,
                    Tab::Notes => 4,
                },
            )
            .on_select(move |index: usize| {
                tab.set(match index {
                    1 => Tab::Training,
                    2 => Tab::Body,
                    3 => Tab::Cycle,
                    4 => Tab::Notes,
                    _ => Tab::Summary,
                });
            })
            .into_element(),
        );
        let retry_core = core.clone();
        let retry_slot = slot.clone();
        if let Some(status) = remote_status(&detail.read(), now, move || {
            retry_core.pro().load_client(client, &retry_slot);
        }) {
            children.push(status);
        }
        let Some(data) = detail.read().data().cloned() else {
            return common::page_of(common::GRID_WIDTH, children);
        };
        let reload = {
            let core = core;
            let slot = slot;
            EventHandler::new(move |()| core.pro().load_client(client, &slot))
        };
        match tab() {
            Tab::Summary => {
                let wide = ui::use_width_class() == ui::WidthClass::Expanded;
                let mut left = Vec::new();
                let mut right = Vec::new();
                left.push(match &data.week {
                    Some(week) => week_card(week),
                    None => NotShared {
                        client,
                        category: GrantCategory::Training,
                        name,
                        asked: card
                            .as_ref()
                            .is_some_and(|card| asked(card, GrantCategory::Training)),
                    }
                    .into_element(),
                });
                if let Some(sessions) = &data.sessions {
                    right.push(session_grid(sessions, today));
                }
                right.push(
                    AlertsCard {
                        client,
                        summary: data.summary,
                        resolved: card
                            .as_ref()
                            .map(|card| card.entry.resolved.clone())
                            .unwrap_or_default(),
                    }
                    .into_element(),
                );
                if wide {
                    children.push(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .spacing(ui::Space::LG)
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .spacing(ui::Space::LG)
                                    .children(left),
                            )
                            .child(
                                rect()
                                    .width(Size::flex(1.2))
                                    .spacing(ui::Space::LG)
                                    .children(right),
                            )
                            .into_element(),
                    );
                } else {
                    children.extend(left);
                    children.extend(right);
                }
            }
            Tab::Training => match &data.sessions {
                Some(sessions) => {
                    let mut group = ui::ListGroup::new();
                    for session in sessions {
                        let exercises: Vec<String> = session
                            .exercises
                            .iter()
                            .filter_map(|named| named.name.clone())
                            .collect();
                        group = group.row(
                            ui::ListRow::new(crate::format::relative_day_title(session.day, today))
                                .subtitle(exercises.join(", "))
                                .value(t!("pro-sets", count = i64::from(session.sets))),
                        );
                    }
                    if sessions.is_empty() {
                        children.push(
                            ui::Text::new(common::t("pro-no-sessions"))
                                .tone(ui::Tone::Muted)
                                .into_element(),
                        );
                    } else {
                        children.push(group.into_element());
                    }
                }
                None => children.push(
                    NotShared {
                        client,
                        category: GrantCategory::Training,
                        name,
                        asked: card
                            .as_ref()
                            .is_some_and(|card| asked(card, GrantCategory::Training)),
                    }
                    .into_element(),
                ),
            },
            Tab::Body => match &data.weight {
                Some(points) if !points.is_empty() => {
                    let mut group = ui::ListGroup::new();
                    for point in points.iter().rev().take(12) {
                        group = group.row(
                            ui::ListRow::new(crate::format::day_month(point.day))
                                .value(format!("{} kg", crate::format::decimal(point.trend_kg))),
                        );
                    }
                    children.push(
                        ui::SectionHeader::new(common::t("pro-weight-trend").to_uppercase())
                            .into_element(),
                    );
                    children.push(group.into_element());
                }
                Some(_) => children.push(
                    ui::Text::new(common::t("pro-no-weight"))
                        .tone(ui::Tone::Muted)
                        .into_element(),
                ),
                None => children.push(
                    NotShared {
                        client,
                        category: GrantCategory::Body,
                        name,
                        asked: card
                            .as_ref()
                            .is_some_and(|card| asked(card, GrantCategory::Body)),
                    }
                    .into_element(),
                ),
            },
            Tab::Cycle => match (&data.cycle, data.cycle_level) {
                (Some(days), Some(level)) => {
                    children.push(cycle_card(days, data.cycle_forecast.as_ref(), level, today));
                }
                _ => children.push(
                    NotShared {
                        client,
                        category: GrantCategory::Cycle,
                        name,
                        asked: card
                            .as_ref()
                            .is_some_and(|card| asked(card, GrantCategory::Cycle)),
                    }
                    .into_element(),
                ),
            },
            Tab::Notes => children.push(
                NotesCard {
                    client,
                    notes: data.notes,
                    reload,
                }
                .into_element(),
            ),
        }
        common::page_of(common::GRID_WIDTH, children)
    }
}

/// Whether the professional asked for `category` on this link before.
fn asked(card: &ClientCard, category: GrantCategory) -> bool {
    card.entry
        .link
        .requests
        .iter()
        .any(|request| request.category == category)
}

/// D3's "Mapa · esta semana" with the muscles behind it.
fn week_card(week: &[myos_app::training::MuscleLoad]) -> Element {
    let state = common::map_state(week, false);
    let mut rows = ui::ListGroup::new();
    let mut trained: Vec<&myos_app::training::MuscleLoad> = week
        .iter()
        .filter(|load| load.volume > 0.0 || load.range.is_some())
        .collect();
    trained.sort_by(|a, b| b.volume.total_cmp(&a.volume));
    for load in trained.into_iter().take(8) {
        let status = common::t(match load.status {
            myos_app::training::RangeStatus::Within => "pro-status-within",
            myos_app::training::RangeStatus::Above => "pro-status-above",
            myos_app::training::RangeStatus::Below => "pro-status-below",
            myos_app::training::RangeStatus::NoRange => "pro-status-none",
        });
        rows = rows.row(
            ui::ListRow::new(crate::format::muscle(load.muscle))
                .subtitle(t!("pro-sets-week", sets = crate::format::sets(load.volume)))
                .value(status),
        );
    }
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("pro-map-title")).role(ui::TextRole::CardTitle))
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .main_align(Alignment::Center)
                .spacing(ui::Space::LG)
                .child(
                    ui::MuscleMap::new(ui::BodyView::Front)
                        .state(state)
                        .width(Size::px(120.))
                        .height(Size::px(230.)),
                )
                .child(
                    ui::MuscleMap::new(ui::BodyView::Back)
                        .state(state)
                        .width(Size::px(120.))
                        .height(Size::px(230.)),
                ),
        )
        .child(rows)
        .child(
            ui::Text::new(common::t("pro-map-note"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// The last four weeks, a cell per day: trained ("Hecho") or not.
fn session_grid(sessions: &[myos_app::training::SessionCard], today: jiff::civil::Date) -> Element {
    let palette = ui::use_theme().palette;
    let monday = myos_core::volume::DaySpan::iso_week(today).first();
    let mut weeks = Vec::new();
    for back in (0..4_i64).rev() {
        let start = monday
            .checked_sub(jiff::Span::new().weeks(back))
            .unwrap_or(monday);
        let cells = (0..7_i64).map(|offset| {
            let day = start
                .checked_add(jiff::Span::new().days(offset))
                .unwrap_or(start);
            let done = sessions.iter().any(|session| session.day == day);
            let future = day > today;
            rect()
                .width(Size::flex(1.))
                .height(Size::px(30.))
                .corner_radius(8.)
                .center()
                .background(if done {
                    palette.surface_sunken
                } else {
                    palette.surface
                })
                .child(
                    label()
                        .text(if done {
                            common::t("pro-done")
                        } else if future {
                            String::new()
                        } else {
                            "\u{00B7}".to_owned()
                        })
                        .color(if done {
                            palette.accent
                        } else {
                            palette.ink_subtle
                        }),
                )
                .into_element()
        });
        let week_label = if back == 0 {
            common::t("pro-this-week")
        } else {
            t!("pro-weeks-ago", count = back)
        };
        weeks.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(ui::Space::XS)
                .child(
                    rect()
                        .width(Size::px(64.))
                        .child(ui::Text::new(week_label).role(ui::TextRole::Detail)),
                )
                .children(cells)
                .into_element(),
        );
    }
    let header = rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .spacing(ui::Space::XS)
        .child(rect().width(Size::px(64.)))
        .children((0..7_i64).map(|offset| {
            let day = monday
                .checked_add(jiff::Span::new().days(offset))
                .unwrap_or(monday);
            rect()
                .width(Size::flex(1.))
                .center()
                .child(
                    ui::Text::new(crate::format::weekday_initial(day))
                        .role(ui::TextRole::Label)
                        .tone(ui::Tone::Muted),
                )
                .into_element()
        }));
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("pro-sessions-title")).role(ui::TextRole::CardTitle))
        .child(header)
        .children(weeks)
        .into_element()
}

/// The client's cycle as the grant shows it: the day's state (limited), or
/// also the forecast with the estimated fertile window (full).
fn cycle_card(
    days: &[myos_core::cycle::CycleStatus],
    forecast: Option<&myos_core::cycle::Outlook>,
    level: CycleLevel,
    today: jiff::civil::Date,
) -> Element {
    let state = days.iter().find(|status| status.day == today).map_or_else(
        || common::t("pro-cycle-unknown"),
        |status| common::t(crate::messages::MessageId::message_id(&status.state)),
    );
    let mut card = ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("pro-cycle-today")).role(ui::TextRole::CardTitle))
        .child(ui::Text::new(state).role(ui::TextRole::Body));
    match (level, forecast) {
        (CycleLevel::Full, Some(outlook)) => {
            if let myos_core::cycle::Outlook::Forecast(next) = outlook {
                card = card.child(
                    ui::Text::new(t!(
                        "pro-cycle-next",
                        from = crate::format::day_month(next.next_from),
                        to = crate::format::day_month(next.next_to)
                    ))
                    .role(ui::TextRole::Body),
                );
            }
            if let myos_core::cycle::FertileOutlook::Estimate(window) = outlook.fertile() {
                card = card
                    .child(
                        ui::Tag::new(ui::Signal::Neutral, common::t("pro-estimate")).into_element(),
                    )
                    .child(
                        ui::Text::new(t!(
                            "pro-cycle-fertile",
                            from = crate::format::day_month(window.from),
                            to = crate::format::day_month(window.to)
                        ))
                        .role(ui::TextRole::Body),
                    )
                    .child(
                        ui::Text::new(common::t("pro-not-contraception"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Muted),
                    );
            }
        }
        (CycleLevel::Full, None) | (CycleLevel::Limited, _) => {
            card = card.child(
                ui::Text::new(common::t("pro-cycle-limited-note"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted),
            );
        }
    }
    card.into_element()
}

/// D5's left card: a category the client does not share, and asking for
/// it once.
#[derive(Clone, PartialEq)]
struct NotShared {
    client: Uuid,
    category: GrantCategory,
    name: String,
    asked: bool,
}

impl Component for NotShared {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let client = self.client;
        let category = self.category;
        let done = self.asked || matches!(*progress.read(), Action::Done);
        let ask = shell;
        let mut card = ui::Card::new()
            .width(Size::fill())
            .child(ui::Icon::new(IconName::Lock).size(28.))
            .child(
                ui::Text::new(t!(
                    "pro-not-shared-title",
                    name = self.name.clone(),
                    category = category_name(category).to_lowercase()
                ))
                .role(ui::TextRole::Title1),
            )
            .child(
                ui::Text::new(common::t("pro-not-shared-body"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            );
        card = if done {
            card.child(ui::Tag::new(ui::Signal::Neutral, common::t("pro-asked")).into_element())
        } else {
            card.child(
                ui::Button::primary(t!(
                    "pro-ask-access",
                    category = category_name(category).to_lowercase()
                ))
                .size(ui::ButtonSize::Medium)
                .loading(matches!(*progress.read(), Action::Running))
                .on_press(move || {
                    let level = (category == GrantCategory::Cycle).then_some(CycleLevel::Limited);
                    ask.core().perform(&action, move |app| {
                        app.pro().request_access(client, category, level).map(drop)
                    });
                }),
            )
        };
        card = card.child(
            ui::Text::new(common::t("pro-ask-note"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Muted),
        );
        let mut children = vec![card.into_element()];
        children.extend(action_error(&progress.read()));
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
            .into_element()
    }
}

/// D5's right card: the client stopped sharing.
#[derive(Clone, PartialEq)]
struct Stopped {
    card: ClientCard,
    page: State<Page>,
}

impl Component for Stopped {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let client = self.card.entry.link.client_id;
        let name = client_name(&self.card.entry);
        let mut page = self.page;
        let (archive, archiving) = use_observable(|| Observable::new(Action::Idle));
        let mut inviting = use_state(|| false);
        use_side_effect(move || {
            if matches!(*archiving.read(), Action::Done) {
                page.set(Page::Clients);
            }
        });
        let ended = self
            .card
            .entry
            .link
            .ended_at_ms
            .map(|at| crate::screens::settings::day_of(at, &core))
            .unwrap_or_default();
        let export = shell.clone();
        let archive_shell = shell;
        let mut children = vec![
            ui::Tag::new(ui::Signal::Excess, common::t("pro-stopped-tag")).into_element(),
            ui::Text::new(t!("pro-stopped-title", name = name))
                .role(ui::TextRole::Title1)
                .into_element(),
            ui::Text::new(t!("pro-stopped-body", day = ended))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted)
                .into_element(),
            ui::SectionHeader::new(common::t("pro-stopped-what").to_uppercase()).into_element(),
            ui::ListGroup::new()
                .row(
                    ui::ListRow::new(common::t("pro-archive"))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || {
                            archive_shell
                                .core()
                                .perform(&archive, move |app| app.pro().archive(client));
                        }),
                )
                .row(
                    ui::ListRow::new(common::t("pro-new-invitation"))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || inviting.set(true)),
                )
                .row(
                    ui::ListRow::new(common::t("pro-export-notes"))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || {
                            let path = export.platform().scratch_dir().join("notes.csv");
                            match export.core().pro().export_notes(client, &path) {
                                Ok(_) => {
                                    let _outcome = export.platform().save_file(
                                        &path,
                                        &common::t("pro-notes-file"),
                                        "text/csv",
                                    );
                                }
                                Err(err) => {
                                    common::toast(crate::messages::error_text(&err.user_error()));
                                }
                            }
                        }),
                )
                .into_element(),
        ];
        if inviting() {
            children.push(
                InvitePanel {
                    org: self.card.entry.link.org_id,
                    on_close: EventHandler::new(move |()| inviting.set(false)),
                }
                .into_element(),
            );
        }
        children.extend(action_error(&archiving.read()));
        ui::Card::new()
            .width(Size::fill())
            .children(children)
            .into_element()
    }
}

/// D3's "Alertas" with "Marcar resuelta".
#[derive(Clone, PartialEq)]
struct AlertsCard {
    client: Uuid,
    summary: Option<ClientSummary>,
    resolved: Vec<AlertKind>,
}

impl Component for AlertsCard {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let mut done = use_state(Vec::<AlertKind>::new);
        let client = self.client;
        let alerts: Vec<_> = self
            .summary
            .as_ref()
            .map(|summary| summary.alerts.clone())
            .unwrap_or_default();
        let mut card = ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("pro-alerts-title")).role(ui::TextRole::CardTitle));
        if alerts.is_empty() {
            card = card.child(
                ui::Text::new(common::t("pro-alerts-none"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            );
        }
        for alert in alerts {
            let kind = alert.kind;
            let resolved = self.resolved.contains(&kind) || done.read().contains(&kind);
            let resolve = shell.clone();
            let action = action.clone();
            card = card.child(
                rect()
                    .key(format!("{kind:?}"))
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::MD)
                    .child(rect().width(Size::flex(1.)).child(
                        ui::Tag::new(alert_signal(kind), alert_text(kind, alert.value)).dot(true),
                    ))
                    .child(if resolved {
                        ui::Tag::new(ui::Signal::Positive, common::t("pro-resolved")).into_element()
                    } else {
                        ui::Button::secondary(common::t("pro-resolve"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || {
                                done.write().push(kind);
                                resolve.core().perform(&action, move |app| {
                                    app.pro().resolve_alert(client, kind, true)
                                });
                            })
                            .into_element()
                    }),
            );
        }
        let mut children = vec![card.into_element()];
        children.extend(action_error(&progress.read()));
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
            .into_element()
    }
}

/// D3's notes: the professional's own, never shared with the client.
#[derive(Clone, PartialEq)]
struct NotesCard {
    client: Uuid,
    notes: Vec<(myos_store::ClientNoteId, myos_store::ClientNote)>,
    reload: EventHandler<()>,
}

impl Component for NotesCard {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let draft = use_state(String::new);
        let client = self.client;
        let reload = self.reload.clone();
        let core = shell.core().clone();
        let mut card = ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("pro-notes-title")).role(ui::TextRole::CardTitle));
        if self.notes.is_empty() {
            card = card.child(
                ui::Text::new(common::t("pro-notes-none"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            );
        }
        for (id, note) in &self.notes {
            card = card.child(rect().key(id.uuid().to_string()).width(Size::fill()).child(
                ui::ListRow::new(note.body.clone()).subtitle(crate::screens::settings::day_of(
                    note.created_at.as_millisecond(),
                    &core,
                )),
            ));
        }
        let save = shell;
        let mut draft_state = draft;
        card = card
            .child(ui::TextField::new(draft).placeholder(common::t("pro-note-placeholder")))
            .child(
                ui::Button::primary(common::t("action-save"))
                    .size(ui::ButtonSize::Medium)
                    .on_press(move || {
                        let body = draft_state.peek().trim().to_owned();
                        if body.is_empty() {
                            save.haptic(Haptic::Warning);
                            return;
                        }
                        match save.core().pro().add_note(client, None, &body) {
                            Ok(_) => {
                                draft_state.set(String::new());
                                save.haptic(Haptic::Success);
                                reload.call(());
                            }
                            Err(err) => {
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        }
                    }),
            )
            .child(
                ui::Text::new(common::t("pro-notes-private"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted),
            );
        card.into_element()
    }
}

/// DP1: every open alert, by category, and the resolved ones.
#[derive(Clone, PartialEq)]
struct AlertsPage {
    page: State<Page>,
}

/// DP1's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlertFilter {
    All,
    Training,
    Diet,
    Body,
    Resolved,
}

impl Component for AlertsPage {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let mut page = self.page;
        let (slot, clients) = use_observable(|| Observable::new(Remote::<Vec<ClientCard>>::Idle));
        let mut filter = use_state(|| AlertFilter::All);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.pro().load_clients(&slot)
        });
        let now = core.now().as_millisecond();
        let list: Vec<ClientCard> = clients.read().data().cloned().unwrap_or_default();
        let rows: Vec<(ClientCard, myos_api::summary::Alert, bool)> = list
            .iter()
            .flat_map(|card| {
                card.entry
                    .summary
                    .iter()
                    .flat_map(|summary| summary.alerts.iter().copied())
                    .map(|alert| {
                        let resolved = card.entry.resolved.contains(&alert.kind);
                        (card.clone(), alert, resolved)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let keep =
            |chosen: AlertFilter, alert: &myos_api::summary::Alert, resolved: bool| match chosen {
                AlertFilter::Resolved => resolved,
                AlertFilter::All => !resolved,
                AlertFilter::Training => {
                    !resolved && alert.kind.category() == GrantCategory::Training
                }
                AlertFilter::Diet => !resolved && alert.kind.category() == GrantCategory::Diet,
                AlertFilter::Body => !resolved && alert.kind.category() == GrantCategory::Body,
            };
        let count = |chosen: AlertFilter| {
            rows.iter()
                .filter(|(_, alert, resolved)| keep(chosen, alert, *resolved))
                .count() as i64
        };
        let open = count(AlertFilter::All);
        let mut children =
            vec![
                ui::Text::new(common::t("pro-alerts-page-title"))
                    .role(ui::TextRole::PageTitle)
                    .into_element(),
                ui::Text::new(t!("pro-alerts-subtitle", count = open))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
                    .spacing(ui::Space::SM)
                    .children(
                        [
                            (AlertFilter::All, "pro-alerts-all"),
                            (AlertFilter::Training, "pro-alerts-training"),
                            (AlertFilter::Diet, "pro-alerts-diet"),
                            (AlertFilter::Body, "pro-alerts-body"),
                            (AlertFilter::Resolved, "pro-alerts-resolved"),
                        ]
                        .into_iter()
                        .map(|(choice, label)| {
                            ui::Chip::new(crate::CATALOG.text_with(
                                label,
                                &[("count", istmo_i18n::Arg::from(count(choice)))],
                            ))
                            .kind(if filter() == choice {
                                ui::ChipKind::Selected
                            } else {
                                ui::ChipKind::Neutral
                            })
                            .on_press(move || filter.set(choice))
                            .into_element()
                        }),
                    )
                    .into_element(),
            ];
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&clients.read(), now, move || {
            retry_core.pro().load_clients(&retry_slot);
        }) {
            children.push(status);
        }
        let mut group = ui::ListGroup::new();
        let mut shown = 0;
        for (card, alert, resolved) in &rows {
            if !keep(filter(), alert, *resolved) {
                continue;
            }
            shown += 1;
            let client = card.entry.link.client_id;
            let name = client_name(&card.entry);
            group = group.row(
                ui::ListRow::new(name.clone())
                    .subtitle(alert_text(alert.kind, alert.value))
                    .leading(ui::Leading::Avatar(name.into()))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || page.set(Page::Client(client))),
            );
        }
        if shown == 0 && clients.read().data().is_some() {
            children.push(
                ui::EmptyState::new(
                    common::t("pro-alerts-empty-title"),
                    common::t("pro-alerts-empty-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Check))
                .into_element(),
            );
        } else if shown > 0 {
            children.push(group.into_element());
        }
        common::page_of(common::GRID_WIDTH, children)
    }
}

/// DP6: the organization (or making or joining one).
#[derive(Clone, PartialEq)]
struct OrgPage {
    org: Option<Organization>,
    on_changed: EventHandler<()>,
}

impl Component for OrgPage {
    fn render(&self) -> impl IntoElement {
        match &self.org {
            Some(org) => OrgScreen { org: org.id }.into_element(),
            None => NoOrg {
                on_changed: self.on_changed.clone(),
            }
            .into_element(),
        }
    }
}

/// No organization yet: create one, or join with an invitation link.
#[derive(Clone, PartialEq)]
struct NoOrg {
    on_changed: EventHandler<()>,
}

impl Component for NoOrg {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let name = use_state(String::new);
        let link = use_state(String::new);
        let (create, creating) = use_observable(|| Observable::new(Action::Idle));
        let (join, joining) = use_observable(|| Observable::new(Action::Idle));
        let changed = self.on_changed.clone();
        use_side_effect(move || {
            let finished =
                matches!(*creating.read(), Action::Done) || matches!(*joining.read(), Action::Done);
            if finished {
                changed.call(());
            }
        });
        let make = shell.clone();
        let enter = shell;
        let mut children = vec![
            common::nav_bar(common::t("pro-org-title")).into_element(),
            ui::Text::new(common::t("pro-org-none-body"))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted)
                .into_element(),
            ui::TextField::new(name)
                .label(common::t("pro-org-name"))
                .into_element(),
            ui::Button::primary(common::t("pro-org-create"))
                .size(ui::ButtonSize::Large)
                .loading(matches!(*creating.read(), Action::Running))
                .on_press(move || {
                    let typed = name.peek().clone();
                    make.core()
                        .perform(&create, move |app| app.orgs().create(&typed).map(drop));
                })
                .into_element(),
            ui::SectionHeader::new(common::t("pro-org-join").to_uppercase()).into_element(),
            ui::TextField::new(link)
                .label(common::t("pro-org-join-link"))
                .into_element(),
            ui::Button::secondary(common::t("pro-org-join-button"))
                .size(ui::ButtonSize::Medium)
                .loading(matches!(*joining.read(), Action::Running))
                .on_press(move || {
                    let typed = link.peek().clone();
                    enter
                        .core()
                        .perform(&join, move |app| app.orgs().join(&typed).map(drop));
                })
                .into_element(),
        ];
        children.extend(action_error(&creating.read()));
        children.extend(action_error(&joining.read()));
        common::page(children)
    }
}

/// DP6's sites, team and what each role may do.
#[derive(Clone, PartialEq)]
struct OrgScreen {
    org: Uuid,
}

impl Component for OrgScreen {
    #[expect(
        clippy::too_many_lines,
        reason = "DP6's three cards and the invitation"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let org = self.org;
        let (slot, view) = use_observable(|| Observable::new(Remote::<OrgView>::Idle));
        let site_name = use_state(String::new);
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let invite = use_state(|| None::<myos_app::orgs::MemberInvite>);
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            move || core.orgs().load(org, &slot)
        });
        use_side_effect({
            let core = core.clone();
            let slot = slot.clone();
            move || {
                if matches!(*progress.read(), Action::Done) {
                    core.orgs().load(org, &slot);
                }
            }
        });
        let now = core.now().as_millisecond();
        let mut children = Vec::new();
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&view.read(), now, move || {
            retry_core.orgs().load(org, &retry_slot);
        }) {
            children.push(status);
        }
        let Some(data) = view.read().data().cloned() else {
            return common::page_of(common::GRID_WIDTH, children);
        };
        let allowed = Permissions::of(data.org.role);
        children.insert(
            0,
            ui::Text::new(t!(
                "pro-org-subtitle",
                org = data.org.name.clone(),
                sites = data.sites.len() as i64,
                members = data.members.len() as i64
            ))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted)
            .into_element(),
        );
        children.insert(
            0,
            ui::Text::new(common::t("pro-org-title"))
                .role(ui::TextRole::PageTitle)
                .into_element(),
        );
        // Sites.
        let mut sites = ui::ListGroup::new();
        for site in &data.sites {
            sites = sites.row(
                ui::ListRow::new(site.name.clone())
                    .subtitle(site.address.clone().unwrap_or_default()),
            );
        }
        let add = shell.clone();
        let mut sites_card = ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("pro-org-sites")).role(ui::TextRole::CardTitle))
            .child(sites);
        if allowed.manage {
            let mut typed = site_name;
            let action = action;
            sites_card = sites_card
                .child(ui::TextField::new(site_name).placeholder(common::t("pro-org-site-name")))
                .child(
                    ui::Button::secondary(common::t("pro-org-new-site"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Plus)
                        .on_press(move || {
                            let name = typed.peek().trim().to_owned();
                            if name.is_empty() {
                                add.haptic(Haptic::Warning);
                                return;
                            }
                            typed.set(String::new());
                            add.core().perform(&action, move |app| {
                                app.orgs().add_site(org, &name).map(drop)
                            });
                        }),
                );
        }
        children.push(sites_card.into_element());
        // Team.
        let mut team = ui::ListGroup::new();
        for member in &data.members {
            let role = common::t(match member.role {
                OrgRole::Owner => "pro-role-owner",
                OrgRole::Admin => "pro-role-admin",
                OrgRole::Trainer => "pro-role-trainer",
            });
            let site = member
                .site_id
                .and_then(|site| data.sites.iter().find(|known| known.id == site))
                .map_or_else(|| common::t("pro-org-all-sites"), |site| site.name.clone());
            team = team.row(
                ui::ListRow::new(
                    member
                        .display_name
                        .clone()
                        .unwrap_or_else(|| common::t("pro-client-unnamed")),
                )
                .subtitle(site)
                .value(role),
            );
        }
        children.push(
            ui::Card::new()
                .width(Size::fill())
                .child(ui::Text::new(common::t("pro-org-team")).role(ui::TextRole::CardTitle))
                .child(team)
                .into_element(),
        );
        // Invite a professional.
        if allowed.invite_trainers {
            let ask = shell.clone();
            let mut made = invite;
            let base = shell
                .links()
                .base_for(myos_app::links::LinkKind::MemberInvitation);
            children.push(match invite.read().clone() {
                Some(created) => {
                    let copy = shell;
                    let url = created.url.clone();
                    ui::Card::new()
                        .width(Size::fill())
                        .child(ui::Text::new(created.url).role(ui::TextRole::Body))
                        .child(
                            ui::Button::primary(common::t("pro-invite-copy"))
                                .size(ui::ButtonSize::Medium)
                                .on_press(move || {
                                    copy.platform().copy_text(&url);
                                    common::toast(common::t("pro-invite-copied"));
                                }),
                        )
                        .into_element()
                }
                None => ui::Button::primary(common::t("pro-org-invite"))
                    .size(ui::ButtonSize::Medium)
                    .icon(IconName::UserPlus)
                    .on_press(move || {
                        match ask
                            .core()
                            .orgs()
                            .invite(org, OrgRole::Trainer, 1, 72, &base)
                        {
                            Ok(created) => made.set(Some(created)),
                            Err(err) => {
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        }
                    })
                    .into_element(),
            });
        }
        // What each role may do.
        let mark = |yes: bool| if yes { "\u{2713}" } else { "\u{2013}" };
        let mut roles = ui::ListGroup::new();
        for (label, check) in [
            ("pro-perm-clients", (true, true, true)),
            ("pro-perm-manage", (true, true, false)),
            ("pro-perm-invite", (true, true, false)),
            ("pro-perm-admins", (true, false, false)),
            ("pro-perm-metrics", (true, true, false)),
        ] {
            roles = roles.row(ui::ListRow::new(common::t(label)).value(format!(
                "{}  {}  {}",
                mark(check.0),
                mark(check.1),
                mark(check.2)
            )));
        }
        children.push(
            ui::Card::new()
                .width(Size::fill())
                .child(ui::Text::new(common::t("pro-org-roles")).role(ui::TextRole::CardTitle))
                .child(
                    ui::Text::new(common::t("pro-org-roles-columns"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(roles)
                .child(
                    ui::Text::new(common::t("pro-org-roles-note"))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted),
                )
                .into_element(),
        );
        children.extend(action_error(&progress.read()));
        common::page_of(common::GRID_WIDTH, children)
    }
}
