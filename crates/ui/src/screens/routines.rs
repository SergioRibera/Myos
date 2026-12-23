//! Rutinas (R1, DB2).
//!
//! The user's own routines, the ones a professional
//! sent (pending deliveries too) and the ones saved from a link; the one
//! being followed with the day that comes next; what can be done with each
//! (start a day, edit, duplicate, rename, share, delete) and the ways to
//! add one. Starting a routine day is shared with the starter card and Hoy.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_app::Screen as Read;
use myos_app::state::Remote;
use myos_app::training::{RoutineCard, RoutineOrigin, RoutinesView, StarterView};
use myos_app::{Action, AuthState, Observable};
use myos_core::exercise::ExerciseId;
use myos_core::muscle::Muscle;
use myos_core::routine::{
    RoutineContent, RoutineDay, RoutineDayId, RoutineId, RoutineItem, RoutineVersionId,
};
use myos_uikit::{self as ui, IconName, MuscleMapState, RegionState};

use super::common::{self, failed, nav_bar, page_with};
use crate::context::{Shell, use_data, use_nav, use_observable, use_shell};
use crate::nav::{EditorDraft, Nav, Route, Sheet};
use crate::platform::Haptic;

/// Sets of an exercise added to a routine.
pub const NEW_SETS: u16 = 3;
/// Rep range of an exercise added to a routine.
pub const NEW_REPS: (u16, u16) = (8, 12);
/// Rest of an exercise added to a routine.
pub const NEW_REST: std::time::Duration = std::time::Duration::from_secs(90);

/// An exercise added to a routine, with the usual targets to change.
#[must_use]
pub fn new_item(exercise: ExerciseId) -> RoutineItem {
    let mut item = RoutineItem::new(exercise, NEW_SETS);
    item.reps = Some(NEW_REPS);
    item.rest = Some(NEW_REST);
    item
}

/// Targets of a routine item: `4 × 6–8 · RIR 2 · 2 min` (`rest`: the
/// item's, else its block's).
#[must_use]
pub fn targets(item: &RoutineItem, rest: Option<std::time::Duration>) -> String {
    use myos_core::routine::EffortTarget;
    let mut parts = vec![match item.reps {
        Some((min, max)) if min == max => format!("{} \u{00d7} {min}", item.sets),
        Some((min, max)) => format!("{} \u{00d7} {min}\u{2013}{max}", item.sets),
        None => t!("routine-sets", count = i64::from(item.sets)),
    }];
    match item.effort {
        Some(EffortTarget::Rir(rir)) => parts.push(t!("routine-rir", value = i64::from(rir.get()))),
        Some(EffortTarget::Rpe(rpe)) => parts.push(t!(
            "routine-rpe",
            value = crate::format::formatter().number(rpe.get(), istmo_i18n::Fraction::up_to(1))
        )),
        None => {}
    }
    if let Some(rest) = item.rest.or(rest) {
        parts.push(crate::format::rest(rest));
    }
    parts.join(" \u{00b7} ")
}

/// The letter of day `index` (A, B, … Z, then AA, AB …).
#[must_use]
pub fn day_letter(index: usize) -> String {
    let mut letters = Vec::new();
    let mut rest = index;
    loop {
        let offset = u8::try_from(rest % 26).unwrap_or(0);
        letters.push(char::from(b'A' + offset));
        if rest < 26 {
            break;
        }
        rest = rest / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// What a day is called on its own: its name, or "Día B" when it has none.
#[must_use]
pub fn day_title(index: usize, name: &str) -> String {
    if name.trim().is_empty() {
        t!("routine-day-letter", letter = day_letter(index))
    } else {
        name.to_owned()
    }
}

/// A day's chip in a list of days: "B · Tirón", or "Día B".
#[must_use]
pub fn day_chip(index: usize, name: &str) -> String {
    if name.trim().is_empty() {
        t!("routine-day-letter", letter = day_letter(index))
    } else {
        t!(
            "routine-day-chip",
            letter = day_letter(index),
            name = name.to_owned()
        )
    }
}

/// Start `day` of routine `version` and open the live session, which
/// plans the day's exercises in order with their targets. A session
/// already being logged is opened instead (it is finished first).
pub fn start_day(shell: &Shell, mut nav: State<Nav>, version: RoutineVersionId, day: RoutineDayId) {
    let training = shell.core().training();
    if training.live_session().ok().flatten().is_none() {
        if let Err(err) = training.start_routine_day(version, day) {
            log::warn!("cannot start the routine day: {err}");
            shell.haptic(Haptic::Warning);
            common::toast(crate::messages::error_text(&err.user_error()));
            return;
        }
        nav.write().clear_plan();
    }
    let mut nav = nav.write();
    nav.close();
    nav.push(Route::Live);
}

/// The editor's draft of `routine` as saved, or of a new routine with one
/// unnamed day; `None` when the routine cannot be read.
#[must_use]
pub fn draft_for(shell: &Shell, routine: Option<RoutineId>) -> Option<EditorDraft> {
    match routine {
        None => Some(EditorDraft::new(
            None,
            String::new(),
            RoutineContent {
                days: vec![RoutineDay::new("")],
            },
        )),
        Some(id) => match shell.core().training().routine(id) {
            Read::Ready(view) => Some(EditorDraft::new(
                Some(id),
                view.routine.name,
                view.routine.content,
            )),
            Read::Empty(_) | Read::Failed(_) => None,
        },
    }
}

/// Open the editor on `routine` (a new one when `None`).
pub fn edit(shell: &Shell, mut nav: State<Nav>, routine: Option<RoutineId>) {
    match draft_for(shell, routine) {
        Some(draft) => {
            let mut nav = nav.write();
            nav.close();
            nav.edit(draft);
        }
        None => {
            shell.haptic(Haptic::Warning);
            common::toast(common::t("routine-unreadable"));
        }
    }
}

/// The small body map of a routine or an exercise: its prime movers lit.
#[must_use]
pub fn thumbnail(muscles: &[Muscle]) -> Element {
    let palette = ui::use_theme().palette;
    let state: MuscleMapState = muscles
        .iter()
        .take(4)
        .map(|muscle| (common::region(*muscle), RegionState::Custom(palette.accent)))
        .collect();
    let back = muscles
        .first()
        .is_some_and(|muscle| super::muscle::best_view(*muscle) == ui::BodyView::Back);
    // Smaller with the compact panel density.
    let density = ui::use_row_density();
    rect()
        .width(Size::px(density.pick(56., 44.)))
        .height(Size::px(density.pick(56., 44.)))
        .corner_radius(12.)
        .background(palette.ground)
        .center()
        .child(
            ui::MuscleMap::new(if back {
                ui::BodyView::Back
            } else {
                ui::BodyView::Front
            })
            .state(state)
            .width(Size::px(density.pick(26., 21.)))
            .height(Size::px(density.pick(50., 40.))),
        )
        .into_element()
}

/// Where a routine came from, for its subtitle.
#[must_use]
pub fn origin_text(origin: RoutineOrigin) -> String {
    common::t(match origin {
        RoutineOrigin::Own => "routine-origin-own",
        RoutineOrigin::Professional => "routine-origin-pro",
        RoutineOrigin::Saved { follows: true } => "routine-origin-follows",
        RoutineOrigin::Saved { follows: false } => "routine-origin-saved",
    })
}

/// "Creada por ti · 3 días".
#[must_use]
pub fn card_subtitle(card: &RoutineCard) -> String {
    t!(
        "routine-subtitle",
        origin = origin_text(card.origin),
        days = card.days.len() as i64
    )
}

/// The list's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Group {
    Own,
    Assigned,
    Saved,
}

impl Group {
    const ALL: [Self; 3] = [Self::Own, Self::Assigned, Self::Saved];

    const fn holds(self, origin: RoutineOrigin) -> bool {
        matches!(
            (self, origin),
            (Self::Own, RoutineOrigin::Own)
                | (Self::Assigned, RoutineOrigin::Professional)
                | (Self::Saved, RoutineOrigin::Saved { .. })
        )
    }

    const fn tab(self) -> &'static str {
        match self {
            Self::Own => "routines-tab-own",
            Self::Assigned => "routines-tab-assigned",
            Self::Saved => "routines-tab-saved",
        }
    }

    const fn heading(self) -> &'static str {
        match self {
            Self::Own => "routines-own",
            Self::Assigned => "routines-assigned",
            Self::Saved => "routines-saved",
        }
    }

    const fn empty(self) -> &'static str {
        match self {
            Self::Own => "routines-own-empty",
            Self::Assigned => "routines-assigned-empty",
            Self::Saved => "routines-saved-empty",
        }
    }
}

/// R1 on a phone; DB2 (list, editor, exercises) on wide windows.
#[derive(Clone, PartialEq)]
pub struct RoutinesScreen;

impl Component for RoutinesScreen {
    fn render(&self) -> impl IntoElement {
        let class = ui::use_width_class();
        if class == ui::WidthClass::Compact {
            return RoutineList { wide: false }.into_element();
        }
        super::routine_editor::RoutinesDesk(super::routine_editor::DeskMode::Personal)
            .into_element()
    }
}

/// The routine list. `wide`: the DB2 list pane (a row selects it for the
/// editor beside it instead of opening its actions).
#[derive(Clone, PartialEq)]
pub struct RoutineList {
    /// Drawn as DB2's list pane.
    pub wide: bool,
}

impl Component for RoutineList {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let wide = self.wide;
        let routines = use_data(|core| core.training().routine_list());
        let starter = use_data(|core| core.training().starter());
        let mut group = use_state(|| Group::Own);
        let selected = nav.read().editor().and_then(|draft| draft.routine);
        let create_shell = shell.clone();
        let create = move || {
            if wide {
                super::routine_editor::select(&create_shell, nav, None);
            } else {
                edit(&create_shell, nav, None);
            }
        };
        let mut top: Vec<Element> = Vec::new();
        let mut children: Vec<Element> = Vec::new();
        let create_button = ui::Button::primary(common::t(if wide {
            "routines-new"
        } else {
            "routines-create"
        }))
        .size(ui::ButtonSize::Medium)
        .on_press(create.clone());
        if wide {
            top.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::flex())
                    .child(rect().width(Size::flex(1.)).child(
                        ui::Text::new(common::t("routines-title")).role(ui::TextRole::Title2),
                    ))
                    .child(create_button)
                    .into_element(),
            );
        } else {
            top.push(
                nav_bar(common::t("routines-title"))
                    .trailing(create_button)
                    .into_element(),
            );
        }
        let read = routines.read().clone();
        match &read {
            Read::Ready(view) => {
                if !wide {
                    let names: Vec<std::borrow::Cow<'static, str>> = Group::ALL
                        .iter()
                        .map(|group| common::t(group.tab()).into())
                        .collect();
                    let at = Group::ALL
                        .iter()
                        .position(|item| *item == group())
                        .unwrap_or(0);
                    top.push(
                        ui::SegmentedControl::new(names, at)
                            .on_select(move |index: usize| {
                                group.set(Group::ALL.get(index).copied().unwrap_or(Group::Own));
                            })
                            .into_element(),
                    );
                }
                if let Some(active) = active_card(view, &shell) {
                    children.push(active);
                }
                let shown: Vec<Group> = if wide {
                    Group::ALL.to_vec()
                } else {
                    vec![group()]
                };
                for current in shown {
                    let cards: Vec<RoutineCard> =
                        view.of(|origin| current.holds(origin)).cloned().collect();
                    if wide && cards.is_empty() && current != Group::Assigned {
                        continue;
                    }
                    if wide || !cards.is_empty() {
                        children.push(
                            ui::SectionHeader::new(common::t(current.heading()).to_uppercase())
                                .into_element(),
                        );
                    }
                    // The professionals' group stays in the wide list (what
                    // they send waits under it): empty, it says so.
                    if cards.is_empty() && (!wide || current == Group::Assigned) {
                        children.push(
                            ui::Text::new(common::t(current.empty()))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted)
                                .into_element(),
                        );
                    }
                    let mut list = ui::ListGroup::new();
                    for card in &cards {
                        list = list.row(routine_row(&shell, nav, card, wide, selected));
                    }
                    if !cards.is_empty() {
                        children.push(list.into_element());
                    }
                    if current == Group::Assigned {
                        children.push(PendingDeliveries.into_element());
                    }
                }
            }
            Read::Empty(_) => children.push(empty_state(&starter.read(), create.clone(), nav)),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        children.push(add_section(&starter.read(), wide, create, nav));
        let frame = page_with(common::PAGE_WIDTH, top, children);
        if wide {
            frame.in_pane(ui::Space::LG)
        } else {
            frame.showing(group() as usize)
        }
    }
}

/// No routine yet: what a routine is for and how to get one.
fn empty_state(
    starter: &Read<StarterView>,
    create: impl FnMut() + 'static,
    mut nav: State<Nav>,
) -> Element {
    let state = ui::EmptyState::new(
        common::t("routines-empty-title"),
        common::t("routines-empty-body"),
    )
    .art(ui::EmptyArt::Icon(IconName::Dumbbell))
    .action(common::t("routines-create"), Some(IconName::Plus), create);
    let state = if matches!(starter, Read::Ready(StarterView::Offer(_))) {
        state.secondary(common::t("routines-starter"), move || {
            nav.write().open(Sheet::Starter);
        })
    } else {
        state
    };
    ui::Card::new().child(state).into_element()
}

/// AGREGAR: from scratch, from a link (a QR code opens Myos from the
/// camera), history from another app's file, the starter routine while it
/// is offered.
fn add_section(
    starter: &Read<StarterView>,
    wide: bool,
    create: impl FnMut() + 'static,
    mut nav: State<Nav>,
) -> Element {
    let offer = matches!(starter, Read::Ready(StarterView::Offer(_)));
    let tile = |icon: IconName, id: &str, detail: &str| {
        ui::KindTile::new(icon, common::t(id), common::t(detail))
    };
    let mut tiles: Vec<Element> = vec![
        tile(
            IconName::Plus,
            "routines-add-scratch",
            "routines-add-scratch-detail",
        )
        .on_press(create)
        .into_element(),
        tile(
            IconName::Qr,
            "routines-add-link",
            "routines-add-link-detail",
        )
        .on_press(move || nav.write().open(Sheet::RoutineLink))
        .into_element(),
        tile(
            IconName::Upload,
            "routines-add-import",
            "routines-add-import-detail",
        )
        .on_press(move || nav.write().open_import())
        .into_element(),
    ];
    if offer {
        tiles.push(
            tile(
                IconName::Bolt,
                "routines-add-starter",
                "routines-add-starter-detail",
            )
            .on_press(move || nav.write().open(Sheet::Starter))
            .into_element(),
        );
    }
    if wide {
        // DB2: one outlined row each, under the list.
        let palette = ui::use_theme().palette;
        let mut entries: Vec<(IconName, &str, ui::Action)> = vec![
            (
                IconName::Upload,
                "routines-add-import-desk",
                ui::Action::new(move || nav.write().open_import()),
            ),
            (
                IconName::Qr,
                "routines-add-link",
                ui::Action::new(move || nav.write().open(Sheet::RoutineLink)),
            ),
        ];
        if offer {
            entries.push((
                IconName::Bolt,
                "routines-add-starter",
                ui::Action::new(move || nav.write().open(Sheet::Starter)),
            ));
        }
        drop(tiles);
        return rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(ui::SectionHeader::new(
                common::t("routines-add").to_uppercase(),
            ))
            .children(entries.into_iter().map(|(icon, id, action)| {
                rect()
                    .width(Size::fill())
                    .corner_radius(ui::Radius::ROW)
                    .border(
                        Border::new()
                            .fill(palette.line)
                            .width(1.)
                            .alignment(BorderAlignment::Inner),
                    )
                    .child(
                        ui::ListRow::new(common::t(id))
                            .leading(ui::Leading::Icon(icon))
                            .on_press(action),
                    )
                    .into_element()
            }))
            .into_element();
    }
    let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    let row = if stack {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(tiles)
    } else if tiles.len() > 3 {
        // Four tiles: two rows of two.
        let mut tiles = tiles.into_iter();
        let mut rows = Vec::new();
        while let Some(first) = tiles.next() {
            rows.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::SM)
                    .child(first)
                    .maybe_child(tiles.next())
                    .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(rows)
    } else {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::SM)
            .children(tiles)
    };
    rect()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(ui::SectionHeader::new(
            common::t("routines-add").to_uppercase(),
        ))
        .child(row)
        .child(
            ui::Text::new(common::t("routines-add-note"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// One routine: thumbnail, name, where it came from and its days.
fn routine_row(
    shell: &Shell,
    mut nav: State<Nav>,
    card: &RoutineCard,
    wide: bool,
    selected: Option<RoutineId>,
) -> ui::ListRow {
    let id = card.id;
    let row = ui::ListRow::new(card.name.clone())
        .subtitle(card_subtitle(card))
        .leading(ui::Leading::Element(thumbnail(&card.muscles)))
        .trailing(ui::Trailing::Chevron);
    if wide {
        let shell = shell.clone();
        row.selected(selected == Some(id))
            .on_press(move || super::routine_editor::select(&shell, nav, Some(id)))
    } else {
        row.on_press(move || nav.write().open(Sheet::RoutineActions(id)))
    }
}

/// The routine being followed: its week, its days with the next one
/// chosen, and starting it.
fn active_card(view: &RoutinesView, shell: &Shell) -> Option<Element> {
    let active = view.active?;
    let card = view.card(active.routine)?.clone();
    Some(
        ActiveCard {
            card,
            next: active.next_day,
            week: active.week,
            shell: shell.clone(),
        }
        .into_element(),
    )
}

#[derive(Clone, PartialEq)]
struct ActiveCard {
    card: RoutineCard,
    next: usize,
    week: u32,
    shell: Shell,
}

impl Component for ActiveCard {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let next = self.next;
        let mut chosen = use_state(move || next);
        let live = use_data(|core| core.training().live_session().ok().flatten().is_some());
        let palette = ui::use_theme().palette;
        let card = self.card.clone();
        let day = chosen().min(card.days.len().saturating_sub(1));
        let pills: Vec<Element> = card
            .days
            .iter()
            .enumerate()
            .map(|(index, _)| {
                ui::Chip::new(day_letter(index))
                    .kind(if index == day {
                        ui::ChipKind::Selected
                    } else {
                        ui::ChipKind::Neutral
                    })
                    .on_press(move || chosen.set(index))
                    .into_element()
            })
            .collect();
        let resume = live().then(|| {
            ui::Button::primary(common::t("today-resume-session"))
                .size(ui::ButtonSize::Medium)
                .icon(IconName::Play)
                .on_press(move || nav.write().push(Route::Live))
        });
        let start = card.days.get(day).filter(|_| resume.is_none()).map(|head| {
            let shell = self.shell.clone();
            let version = card.version;
            let id = head.id;
            ui::Button::primary(t!("routines-start-day", day = day_chip(day, &head.name)))
                .size(ui::ButtonSize::Medium)
                .icon(IconName::Play)
                .on_press(move || start_day(&shell, nav, version, id))
        });
        let today = (day == next).then(|| {
            ui::Text::new(t!("routines-next-day", letter = day_letter(next)))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
        });
        rect()
            .width(Size::fill())
            .corner_radius(24.)
            .padding(1.5)
            .border(Border::new().width(1.5).fill(palette.accent))
            .child(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::Text::new(
                            t!("routines-active", week = i64::from(self.week)).to_uppercase(),
                        )
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Accent),
                    )
                    .child(ui::Text::new(card.name.clone()).role(ui::TextRole::Title2))
                    .child(
                        ui::Chip::new(origin_text(card.origin))
                            .icon(match card.origin {
                                RoutineOrigin::Professional => IconName::Users,
                                RoutineOrigin::Saved { .. } => IconName::Link,
                                RoutineOrigin::Own => IconName::Dumbbell,
                            })
                            .kind(ui::ChipKind::Neutral),
                    )
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                            .spacing(ui::Space::SM)
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .horizontal()
                                    .spacing(ui::Space::SM)
                                    .children(pills),
                            )
                            .maybe_child(today),
                    )
                    .maybe_child(start)
                    .maybe_child(resume),
            )
            .into_element()
    }
}

/// Routines a professional sent that wait for an answer (signed in only).
#[derive(Clone, PartialEq)]
struct PendingDeliveries;

impl Component for PendingDeliveries {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (slot, deliveries) = use_observable(|| Observable::new(Remote::Idle));
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        // Answered here: hidden until the server's list catches up.
        let mut answered = use_state(Vec::<uuid::Uuid>::new);
        let signed_in = matches!(*auth.read(), AuthState::SignedIn(_));
        use_side_effect({
            let core = core.clone();
            let slot = slot.clone();
            move || {
                let signed = matches!(*auth.read(), AuthState::SignedIn(_));
                let finished = matches!(*progress.read(), Action::Done);
                if signed && (matches!(slot.get(), Remote::Idle) || finished) {
                    core.consent().load_deliveries(&slot);
                }
            }
        });
        if !signed_in {
            return rect().into_element();
        }
        let remote = deliveries.read().clone();
        let refused = matches!(*progress.read(), Action::Failed(_));
        let pending: Vec<DeliveryInfo> = remote
            .data()
            .map(|all| {
                all.iter()
                    .filter(|delivery| {
                        delivery.kind == DeliveryKind::Routine
                            && delivery.state == DeliveryState::Pending
                            && (refused || !answered.read().contains(&delivery.id))
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let mut children: Vec<Element> = Vec::new();
        match &remote {
            Remote::Loading { previous: None } => children.push(
                ui::Skeleton::new(Size::fill(), 64.)
                    .radius(16.)
                    .into_element(),
            ),
            Remote::Offline { previous: None, .. } => children.push(
                ui::Banner::new(
                    ui::Signal::Neutral,
                    IconName::WifiOff,
                    common::t("routines-deliveries-offline"),
                )
                .into_element(),
            ),
            Remote::Failed {
                error,
                previous: None,
            } => children.push(
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    crate::messages::error_text(error),
                )
                .action(common::t("action-retry"), {
                    let core = core.clone();
                    let slot = slot;
                    move || core.consent().load_deliveries(&slot)
                })
                .into_element(),
            ),
            _ => {}
        }
        if let Action::Failed(error) = &*progress.read() {
            children.push(
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    crate::messages::error_text(error),
                )
                .into_element(),
            );
        }
        if !pending.is_empty() {
            children.push(
                ui::Text::new(common::t("routines-deliveries").to_uppercase())
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Accent)
                    .into_element(),
            );
        }
        let busy = matches!(*progress.read(), Action::Running);
        for delivery in pending {
            let accept = {
                let core = core.clone();
                let action = action.clone();
                let delivery = delivery.clone();
                move || {
                    let delivery = delivery.clone();
                    answered.write().push(delivery.id);
                    core.perform(&action, move |app| {
                        app.consent().accept_delivery(&delivery).map(|_| ())
                    });
                }
            };
            let dismiss = {
                let core = core.clone();
                let action = action.clone();
                let id = delivery.id;
                move || {
                    answered.write().push(id);
                    core.perform(&action, move |app| app.consent().dismiss_delivery(id));
                }
            };
            let buttons = rect()
                .horizontal()
                .spacing(ui::Space::SM)
                .child(
                    ui::Button::ghost(common::t("routines-delivery-dismiss"))
                        .size(ui::ButtonSize::Small)
                        .enabled(!busy)
                        .on_press(dismiss),
                )
                .child(
                    ui::Button::primary(common::t("routines-delivery-accept"))
                        .size(ui::ButtonSize::Small)
                        .loading(busy)
                        .on_press(accept),
                );
            children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(ui::Text::new(delivery.title).role(ui::TextRole::BodyStrong))
                    .child(
                        ui::Text::new(common::t("routines-delivery-from"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                    )
                    .child(buttons)
                    .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(children)
            .into_element()
    }
}

/// R1: what to do with one routine.
#[derive(Clone, PartialEq)]
pub struct RoutineActions(pub RoutineId);

impl Component for RoutineActions {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let id = self.0;
        let routines = use_data(|core| core.training().routine_list());
        let mut renaming = use_state(|| false);
        let mut typed = use_state(String::new);
        let mut rename_error = use_state(|| false);
        let mut confirm_delete = use_state(|| false);
        let read = routines.read().clone();
        let Some(card) = read.data().and_then(|view| view.card(id)).cloned() else {
            return ui::Sheet::new()
                .title(common::t("routines-title"))
                .on_dismiss(move || nav.write().close())
                .child(
                    ui::Text::new(common::t("routine-unreadable"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .into_element();
        };
        let mut days = ui::ListGroup::new();
        for (index, day) in card.days.iter().enumerate() {
            let shell = shell.clone();
            let version = card.version;
            let day_id = day.id;
            days = days.row(
                ui::ListRow::new(t!("routines-start-day", day = day_chip(index, &day.name)))
                    .leading(ui::Leading::Tile(IconName::Play, ui::Signal::Positive))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || start_day(&shell, nav, version, day_id)),
            );
        }
        let edit_shell = shell.clone();
        let duplicate_shell = shell.clone();
        let rename_shell = shell.clone();
        let name = card.name.clone();
        let actions = ui::ListGroup::new()
            .row(
                ui::ListRow::new(common::t("routine-action-edit"))
                    .leading(ui::Leading::Icon(IconName::Edit))
                    .on_press(move || edit(&edit_shell, nav, Some(id))),
            )
            .row(
                ui::ListRow::new(common::t("routine-action-duplicate"))
                    .leading(ui::Leading::Icon(IconName::Document))
                    .on_press(move || {
                        let copy = t!("routine-copy-name", name = name.clone());
                        match duplicate_shell
                            .core()
                            .training()
                            .duplicate_routine(id, &copy)
                        {
                            Ok(_) => {
                                duplicate_shell.haptic(Haptic::Success);
                                common::done(common::t("routine-duplicated"));
                                nav.write().close();
                            }
                            Err(err) => {
                                log::warn!("cannot duplicate the routine: {err}");
                                duplicate_shell.haptic(Haptic::Warning);
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        }
                    }),
            )
            .row({
                let name = card.name.clone();
                ui::ListRow::new(common::t("routine-action-rename"))
                    .leading(ui::Leading::Icon(IconName::Edit))
                    .on_press(move || {
                        typed.set(name.clone());
                        renaming.set(true);
                    })
            })
            .row(
                ui::ListRow::new(common::t("routine-action-share"))
                    .leading(ui::Leading::Icon(IconName::Share))
                    .on_press(move || {
                        let mut nav = nav.write();
                        nav.close();
                        nav.push(Route::RoutineShare(id));
                    }),
            )
            .row(
                ui::ListRow::new(common::t("routine-action-delete"))
                    .leading(ui::Leading::Icon(IconName::Trash))
                    .destructive(true)
                    .on_press(move || confirm_delete.set(true)),
            );
        let rename = renaming().then(|| {
            let save = move || {
                let text = typed.read().trim().to_owned();
                if text.is_empty() || text.chars().count() > myos_core::routine::MAX_NAME_CHARS {
                    rename_error.set(true);
                    rename_shell.haptic(Haptic::Warning);
                    return;
                }
                match rename_shell.core().training().rename_routine(id, &text) {
                    Ok(()) => {
                        rename_shell.haptic(Haptic::Success);
                        renaming.set(false);
                        rename_error.set(false);
                    }
                    Err(err) => {
                        log::warn!("cannot rename the routine: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            };
            rect()
                .width(Size::fill())
                .spacing(ui::Space::MD)
                .child(
                    ui::TextField::new(typed)
                        .label(common::t("routine-name"))
                        .error(rename_error().then(|| common::t("routine-name-error"))),
                )
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .spacing(ui::Space::SM)
                        .child(
                            rect().width(Size::flex(1.)).child(
                                ui::Button::secondary(common::t("action-cancel"))
                                    .expanded()
                                    .on_press(move || {
                                        renaming.set(false);
                                        rename_error.set(false);
                                    }),
                            ),
                        )
                        .child(
                            rect().width(Size::flex(1.)).child(
                                ui::Button::primary(common::t("action-save"))
                                    .expanded()
                                    .on_press(save),
                            ),
                        ),
                )
                .into_element()
        });
        let delete_shell = shell;
        let dialog = confirm_delete().then(|| {
            ui::Dialog::new(
                common::t("routine-delete-title"),
                t!("routine-delete-body", name = card.name.clone()),
                common::t("routine-action-delete"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm_delete.set(false);
                match delete_shell.core().training().delete_routine(id) {
                    Ok(()) => {
                        delete_shell.haptic(Haptic::Success);
                        nav.write().close();
                    }
                    Err(err) => {
                        log::warn!("cannot delete the routine: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || {
                confirm_delete.set(false);
            })
        });
        rect()
            .expanded()
            .child(
                ui::Sheet::new()
                    .title(card.name.clone())
                    .subtitle(card_subtitle(&card))
                    .on_dismiss(move || nav.write().close())
                    .child(
                        rect()
                            .width(Size::fill())
                            .spacing(ui::Space::LG)
                            .maybe_child(rename)
                            .maybe_child((!renaming()).then(|| {
                                rect()
                                    .width(Size::fill())
                                    .spacing(ui::Space::LG)
                                    .child(days)
                                    .child(actions)
                            })),
                    ),
            )
            .maybe_child(dialog)
            .into_element()
    }
}

/// Open a routine link someone sent (pasted); a QR code opens Myos from
/// the camera instead.
#[derive(Clone, PartialEq)]
pub struct LinkSheet;

impl Component for LinkSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let typed = use_state(String::new);
        let mut invalid = use_state(|| false);
        let mut scan_failed = use_state(|| None::<crate::platform::ScanOutcome>);
        let mut scanning = use_state(|| false);
        let open = {
            let shell = shell.clone();
            move |text: String| {
                let text = text.trim().to_owned();
                let route = shell
                    .links()
                    .route(&text)
                    .filter(|route| route.kind == myos_app::links::LinkKind::RoutineShare);
                match route {
                    Some(route) => {
                        invalid.set(false);
                        nav.write().open_link(route.kind, route.token.0);
                    }
                    None => match myos_app::sharing::parse_link(&text) {
                        Some(token) => {
                            invalid.set(false);
                            nav.write()
                                .open_link(myos_app::links::LinkKind::RoutineShare, token.0);
                        }
                        None => {
                            invalid.set(true);
                            shell.haptic(Haptic::Warning);
                        }
                    },
                }
            }
        };
        let scan = {
            let shell = shell.clone();
            let open = open.clone();
            move || {
                scanning.set(true);
                scan_failed.set(None);
                let outcome = shell.platform().scan(
                    crate::platform::ScanKind::Qr,
                    &common::t("routine-link-scan-prompt"),
                );
                let mut open = open.clone();
                spawn(async move {
                    let outcome = outcome
                        .recv_async()
                        .await
                        .unwrap_or(crate::platform::ScanOutcome::Failed);
                    scanning.set(false);
                    match outcome {
                        crate::platform::ScanOutcome::Code(text) => open(text),
                        crate::platform::ScanOutcome::Cancelled => {}
                        other => scan_failed.set(Some(other)),
                    }
                });
            }
        };
        let can_scan = shell.platform().can_scan();
        let refused = scan_failed.read().clone().map(|outcome| {
            let id = match outcome {
                crate::platform::ScanOutcome::PermissionDenied => "routine-link-scan-denied",
                crate::platform::ScanOutcome::Unavailable => "routine-link-scan-unavailable",
                crate::platform::ScanOutcome::Code(_)
                | crate::platform::ScanOutcome::Cancelled
                | crate::platform::ScanOutcome::Failed => "routine-link-scan-failed",
            };
            ui::Banner::new(ui::Signal::Excess, IconName::Alert, common::t(id))
        });
        let submit = {
            let mut open = open;
            move || {
                let text = typed.read().clone();
                open(text);
            }
        };
        ui::Sheet::new()
            .title(common::t("routine-link-title"))
            .subtitle(common::t(if can_scan {
                "routine-link-subtitle-scan"
            } else {
                "routine-link-subtitle"
            }))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .maybe_child(can_scan.then(|| {
                        ui::Button::primary(common::t("routine-link-scan"))
                            .icon(IconName::Qr)
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .loading(scanning())
                            .on_press(scan)
                    }))
                    .maybe_child(refused)
                    .child(
                        ui::TextField::new(typed)
                            .label(common::t("routine-link-field"))
                            .placeholder(common::t("routine-link-hint"))
                            .error(invalid().then(|| common::t("routine-link-invalid"))),
                    )
                    .maybe_child((!can_scan).then(|| {
                        ui::Banner::new(
                            ui::Signal::Neutral,
                            IconName::Qr,
                            common::t("routine-link-qr"),
                        )
                    }))
                    .child(
                        ui::Button::secondary(common::t("routine-link-open"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(submit),
                    ),
            )
            .into_element()
    }
}
