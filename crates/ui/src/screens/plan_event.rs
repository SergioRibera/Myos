//! Agregar evento (P2): what the event is, its day (and last day for a
//! trip), how much it matters, the phases Myos proposes before it, save
//! and delete.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::plan::{EventProblem, MAX_EVENT_NAME, event_problems};
use myos_core::plan::{
    Event, EventId, EventKind, EventPriority, MAX_TAPER_DAYS, PhaseKind, proposed_taper_days,
};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use super::plan::{event_kind_name, phase_name, priority_name, volume_percent};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::Sheet;
use crate::platform::Haptic;

/// The event form, for a new event when `None`.
#[derive(Clone, PartialEq)]
pub struct EventScreen(pub Option<EventId>);

/// Which day the calendar changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Picking {
    First,
    Last,
}

/// "en 9 semanas", "en 5 días", "hoy", "hace 3 días".
#[must_use]
pub fn days_until(day: Date, today: Date) -> String {
    let days = i64::from((day - today).get_days());
    if days == 0 {
        common::t("plan-in-today")
    } else if days < 0 {
        t!("plan-in-past", days = -days)
    } else if days < 14 {
        t!("plan-in-days", days = days)
    } else {
        t!("plan-in-weeks", weeks = days / 7)
    }
}

/// The message of an event problem.
#[must_use]
pub fn problem_text(problem: EventProblem) -> String {
    match problem {
        EventProblem::NoName => common::t("plan-event-error-name"),
        EventProblem::NameTooLong => t!(
            "plan-event-error-long",
            max = i64::try_from(MAX_EVENT_NAME).unwrap_or(0)
        ),
        EventProblem::InThePast => common::t("plan-event-error-past"),
        EventProblem::EndsBeforeStart => common::t("plan-event-error-end"),
        EventProblem::TripTooLong => t!(
            "plan-event-error-trip",
            days = myos_app::plan::MAX_TRIP_DAYS
        ),
    }
}

/// The event as saved: a blank name takes the kind's name; a trip keeps
/// its last day, other kinds are one day.
fn finished(draft: &Event) -> Event {
    let name = if draft.name.trim().is_empty() {
        event_kind_name(draft.kind)
    } else {
        draft.name.trim().to_owned()
    };
    Event {
        name,
        ends_on: if draft.kind == EventKind::Travel {
            draft.ends_on
        } else {
            None
        },
        ..draft.clone()
    }
}

fn label(text: &str) -> Element {
    ui::Text::new(common::t(text).to_uppercase())
        .role(ui::TextRole::Tag)
        .tone(ui::Tone::Muted)
        .into_element()
}

impl Component for EventScreen {
    #[expect(
        clippy::too_many_lines,
        reason = "one form: its fields, the proposal and the delete dialog"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let id = self.0;
        let today = crate::context::today();
        let stored = use_data(move |core| id.map(|id| core.plan().event(id)));
        let initial = match &*stored.read() {
            Some(Read::Ready(event)) => Some(event.clone()),
            _ => None,
        };
        let initial_name = initial
            .as_ref()
            .map(|event| event.name.clone())
            .unwrap_or_default();
        let name = use_state(move || initial_name);
        let mut draft = use_state(move || {
            initial.unwrap_or_else(|| Event {
                on: today
                    .checked_add(jiff::Span::new().weeks(8))
                    .unwrap_or(today),
                ends_on: None,
                kind: EventKind::Fight,
                priority: EventPriority::High,
                name: String::new(),
            })
        });
        let mut picking = use_state(|| None::<Picking>);
        let mut taper = use_state(|| None::<i64>);
        let mut adjusting = use_state(|| false);
        let mut apply = use_state(|| true);
        let mut tried = use_state(|| false);
        let mut confirm_delete = use_state(|| false);
        if let Some(Read::Failed(error)) = &*stored.read() {
            return page_with(
                common::PAGE_WIDTH,
                vec![nav_bar(common::t("plan-event-title")).into_element()],
                vec![failed(error, None)],
            )
            .into_element();
        }
        let mut event = draft.read().clone();
        event.name.clone_from(&name.read());
        let event = finished(&event);
        let problems = event_problems(&event, today, id.is_none());
        let shown = |problem: EventProblem| {
            (tried() || problem != EventProblem::InThePast) && problems.contains(&problem)
        };
        let taper_days = taper().unwrap_or_else(|| proposed_taper_days(event.priority));
        let proposal = shell.core().plan().propose(id, &event, taper_days);
        let trip = event.kind == EventKind::Travel;

        // Read at press time: a closure kept by a button that did not
        // re-render must not save an older draft.
        let save_shell = shell.clone();
        let save = move || {
            let mut current = draft.read().clone();
            current.name.clone_from(&name.read());
            let current = finished(&current);
            let today = crate::context::today();
            if !event_problems(&current, today, id.is_none()).is_empty() {
                tried.set(true);
                save_shell.haptic(Haptic::Warning);
                return;
            }
            let phases = if apply() {
                let days = taper().unwrap_or_else(|| proposed_taper_days(current.priority));
                save_shell.core().plan().propose(id, &current, days).phases
            } else {
                Vec::new()
            };
            match save_shell.core().plan().save_event(id, &current, &phases) {
                Ok(_) => {
                    save_shell.haptic(Haptic::Success);
                    nav.write().back();
                }
                Err(err) => {
                    log::warn!("cannot save the event: {err}");
                    save_shell.haptic(Haptic::Warning);
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        let bar = nav_bar(common::t(if id.is_some() {
            "plan-event-title"
        } else {
            "plan-event-new"
        }))
        .trailing(
            ui::Button::primary(common::t("action-save"))
                .size(ui::ButtonSize::Medium)
                .on_press(save),
        )
        .into_element();

        let kinds = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(ui::Space::SM))
            .spacing(ui::Space::SM)
            .children(EventKind::ALL.iter().map(|kind| {
                let kind = *kind;
                ui::Chip::new(event_kind_name(kind))
                    .selected(event.kind == kind)
                    .on_press(move || {
                        let mut draft = draft.write();
                        draft.kind = kind;
                        if kind == EventKind::Travel && draft.ends_on.is_none() {
                            draft.ends_on = draft.on.checked_add(jiff::Span::new().days(4)).ok();
                        }
                    })
                    .into_element()
            }));
        let calendar = picking().and_then(|which| {
            let selected = match which {
                Picking::First => event.on,
                Picking::Last => event.last_day(),
            };
            let first_day = crate::format::cldr(today)?;
            let picker = ui::DatePicker::new(crate::format::cldr(selected), first_day)
                .first_day(crate::format::calendar_first_day())
                .on_select(move |picked: istmo_i18n::Date| {
                    let Some(day) = crate::format::civil(picked) else {
                        return;
                    };
                    let mut draft = draft.write();
                    match which {
                        Picking::First => {
                            let length = draft.ends_on.map(|end| end - draft.on);
                            draft.on = day;
                            draft.ends_on = length.and_then(|length| day.checked_add(length).ok());
                        }
                        Picking::Last => draft.ends_on = Some(day),
                    }
                    picking.set(None);
                });
            Some(if id.is_none() {
                picker.min(first_day).into_element()
            } else {
                picker.into_element()
            })
        });
        let priorities = rect().width(Size::fill()).spacing(ui::Space::SM).children(
            [
                EventPriority::High,
                EventPriority::Medium,
                EventPriority::Low,
            ]
            .into_iter()
            .map(|priority| {
                ui::SelectOption::new(
                    match priority {
                        EventPriority::High => IconName::Trophy,
                        EventPriority::Medium => IconName::Calendar,
                        EventPriority::Low => IconName::Dumbbell,
                    },
                    priority_name(priority),
                )
                .description(common::t(match priority {
                    EventPriority::High => "plan-priority-high-body",
                    EventPriority::Medium => "plan-priority-medium-body",
                    EventPriority::Low => "plan-priority-low-body",
                }))
                .selected(event.priority == priority)
                .on_press(move || {
                    draft.write().priority = priority;
                    taper.set(None);
                })
                .into_element()
            }),
        );
        let proposal_card = proposal.key_phase().copied().map(|key| {
            let weeks = i64::from((key.ends_on - key.starts_on).get_days().max(1) + 6) / 7;
            let (title, body) = if key.kind == PhaseKind::Maintenance {
                (
                    common::t("plan-proposal-trip-short"),
                    common::t("plan-proposal-trip-body"),
                )
            } else {
                (
                    t!("plan-proposal-taper-short", weeks = weeks),
                    t!(
                        "plan-proposal-taper-form",
                        volume = myos_core::ranges::phase_volume(PhaseKind::Taper)
                            .map_or_else(String::new, volume_percent)
                    ),
                )
            };
            let steps = rect().width(Size::fill()).spacing(ui::Space::XS).children(
                proposal.phases.iter().map(|phase| {
                    ui::Text::new(t!(
                        "plan-proposal-phase",
                        phase = phase_name(phase.kind),
                        days = crate::format::day_span(phase.starts_on, phase.ends_on)
                    ))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted)
                    .into_element()
                }),
            );
            let adjust = (adjusting() && key.kind == PhaseKind::Taper).then(|| {
                ui::NumberStepper::new(
                    common::t("plan-proposal-weeks"),
                    crate::format::integer(taper_days / 7),
                    String::new(),
                )
                .at_min(taper_days <= 7)
                .at_max(taper_days >= MAX_TAPER_DAYS)
                .on_decrement(move || {
                    let now = taper().unwrap_or_else(|| proposed_taper_days(draft.read().priority));
                    taper.set(Some((now - 7).max(7)));
                })
                .on_increment(move || {
                    let now = taper().unwrap_or_else(|| proposed_taper_days(draft.read().priority));
                    taper.set(Some((now + 7).min(MAX_TAPER_DAYS)));
                })
            });
            ui::Card::new()
                .width(Size::fill())
                .child(ui::Tag::new(
                    ui::Signal::Neutral,
                    common::t("plan-proposal-tag"),
                ))
                .child(ui::Text::new(title).role(ui::TextRole::BodyStrong))
                .child(
                    ui::Text::new(body)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(steps)
                .maybe_child(adjust)
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .cross_align(Alignment::Center)
                        .spacing(ui::Space::SM)
                        .maybe_child((key.kind == PhaseKind::Taper).then(|| {
                            ui::Button::secondary(common::t("plan-proposal-adjust-weeks"))
                                .size(ui::ButtonSize::Small)
                                .on_press(move || adjusting.toggle())
                        }))
                        .child(
                            rect().width(Size::flex(1.)).child(
                                ui::Button::ghost(common::t("plan-proposal-why"))
                                    .size(ui::ButtonSize::Small)
                                    .on_press(move || nav.write().open(Sheet::TaperWhy)),
                            ),
                        ),
                )
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .cross_align(Alignment::Center)
                        .spacing(ui::Space::MD)
                        .child(
                            rect().width(Size::flex(1.)).child(
                                ui::Text::new(common::t("plan-proposal-apply"))
                                    .role(ui::TextRole::Body),
                            ),
                        )
                        .child(ui::Switch::new(apply()).on_toggle(move || apply.toggle())),
                )
                .into_element()
        });
        let covered = proposal_card.is_none()
            && (event.kind == EventKind::Travel || event.priority > EventPriority::Low);
        let delete_shell = shell;
        let dialog = confirm_delete().then(|| {
            ui::Dialog::new(
                common::t("plan-event-delete-title"),
                t!("plan-event-delete-body", name = event.name.clone()),
                common::t("plan-delete"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm_delete.set(false);
                let Some(id) = id else {
                    return;
                };
                match delete_shell.core().plan().delete_event(id) {
                    Ok(()) => {
                        delete_shell.haptic(Haptic::Success);
                        nav.write().back();
                    }
                    Err(err) => {
                        log::warn!("cannot delete the event: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || {
                confirm_delete.set(false);
            })
        });

        let mut children = vec![
            ui::TextField::new(name)
                .label(common::t("plan-event-name"))
                .placeholder(event_kind_name(event.kind))
                .error(
                    shown(EventProblem::NameTooLong)
                        .then(|| problem_text(EventProblem::NameTooLong)),
                )
                .into_element(),
            label("plan-event-kind"),
            kinds.into_element(),
            label(if trip {
                "plan-event-from"
            } else {
                "plan-event-day"
            }),
            ui::PickerField::new(IconName::Calendar, crate::format::day_long(event.on))
                .hint(days_until(event.on, today))
                .on_press(move || {
                    picking.set(if picking() == Some(Picking::First) {
                        None
                    } else {
                        Some(Picking::First)
                    });
                })
                .into_element(),
        ];
        if trip {
            children.push(label("plan-event-to"));
            children.push(
                ui::PickerField::new(
                    IconName::Calendar,
                    crate::format::day_long(event.last_day()),
                )
                .hint(t!(
                    "plan-event-trip-days",
                    days = i64::from((event.last_day() - event.on).get_days() + 1)
                ))
                .on_press(move || {
                    picking.set(if picking() == Some(Picking::Last) {
                        None
                    } else {
                        Some(Picking::Last)
                    });
                })
                .into_element(),
            );
        }
        children.extend(calendar);
        for problem in [
            EventProblem::InThePast,
            EventProblem::EndsBeforeStart,
            EventProblem::TripTooLong,
        ] {
            if shown(problem) {
                children.push(
                    ui::Text::new(problem_text(problem))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Excess)
                        .into_element(),
                );
            }
        }
        if !trip {
            children.push(label("plan-event-priority"));
            children.push(priorities.into_element());
        }
        children.extend(proposal_card);
        if covered {
            children.push(
                ui::Banner::new(
                    ui::Signal::Neutral,
                    IconName::Info,
                    common::t("plan-proposal-covered"),
                )
                .into_element(),
            );
        }
        children.push(
            ui::Text::new(common::t("plan-event-coach-note"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
        if id.is_some() {
            children.push(
                ui::Button::plain(common::t("plan-event-delete"))
                    .size(ui::ButtonSize::Small)
                    .on_press(move || confirm_delete.set(true))
                    .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .child(page_with(common::PAGE_WIDTH, vec![bar], children))
            .maybe_child(dialog)
            .into_element()
    }
}
