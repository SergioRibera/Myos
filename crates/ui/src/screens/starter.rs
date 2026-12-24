//! The starter routine of the first day: the "Para empezar" card on Hoy
//! (E1) and the sheet that previews it, saves it once, and starts its
//! first day.

use std::collections::HashMap;

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::training::{StarterCreated, StarterOffer, StarterView};
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::ExerciseId;
use myos_core::profile::Level;
use myos_core::routine::{RoutineContent, RoutineVersionId};
use myos_core::starter::{DayFocus, Slot, Split, StarterDay, StarterPlan};
use myos_uikit::{self as ui, IconName};

use super::common;
use crate::context::{Shell, use_data, use_nav, use_shell};
use crate::nav::{Nav, Sheet};
use crate::platform::Haptic;

/// The name of a split.
#[must_use]
pub fn split_name(split: Split) -> String {
    common::t(match split {
        Split::FullBody => "starter-split-full-body",
        Split::UpperLower => "starter-split-upper-lower",
        Split::UpperLowerPushPullLegs => "starter-split-five",
    })
}

/// The name of a slot (what a missing exercise was for).
#[must_use]
pub fn slot_name(slot: Slot) -> String {
    common::t(match slot {
        Slot::Squat => "starter-slot-squat",
        Slot::Hinge => "starter-slot-hinge",
        Slot::HorizontalPush => "starter-slot-horizontal-push",
        Slot::HorizontalPull => "starter-slot-horizontal-pull",
        Slot::VerticalPush => "starter-slot-vertical-push",
        Slot::VerticalPull => "starter-slot-vertical-pull",
        Slot::Lunge => "starter-slot-lunge",
        Slot::HipThrust => "starter-slot-hip-thrust",
        Slot::LegCurl => "starter-slot-leg-curl",
        Slot::Calves => "starter-slot-calves",
        Slot::LateralRaise => "starter-slot-lateral-raise",
        Slot::RearDelts => "starter-slot-rear-delts",
        Slot::Biceps => "starter-slot-biceps",
        Slot::Triceps => "starter-slot-triceps",
        Slot::Core => "starter-slot-core",
    })
}

/// The name a day of `plan` is saved with: its focus, and its letter
/// when the plan has more than one day of that focus ("Cuerpo completo B").
#[must_use]
pub fn day_name(plan: &StarterPlan, day: &StarterDay) -> String {
    let focus = common::t(match day.focus {
        DayFocus::FullBody => "starter-focus-full-body",
        DayFocus::Upper => "starter-focus-upper",
        DayFocus::Lower => "starter-focus-lower",
        DayFocus::Push => "starter-focus-push",
        DayFocus::Pull => "starter-focus-pull",
        DayFocus::Legs => "starter-focus-legs",
    });
    let same = plan
        .days
        .iter()
        .filter(|other| other.focus == day.focus)
        .count();
    if same > 1 {
        let letter = char::from(b'A'.saturating_add(day.variant));
        format!("{focus} {letter}")
    } else {
        focus
    }
}

/// The routine's name: "Para empezar · Cuerpo completo".
#[must_use]
pub fn routine_name(plan: &StarterPlan) -> String {
    t!("starter-routine-name", split = split_name(plan.split))
}

fn title(split: Split, level: Level) -> String {
    t!(
        "starter-title",
        split = split_name(split),
        level = crate::format::level(level).to_lowercase()
    )
}

/// The equipment chip: one or two pieces by name, more as the first and a
/// count; nothing when the user did not say.
fn equipment_label(equipment: Option<EquipmentSet>) -> Option<String> {
    let set = equipment?;
    let pieces: Vec<String> = set.iter().map(crate::format::equipment).collect();
    Some(match pieces.as_slice() {
        [] => common::t("equipment-none"),
        [one] => one.clone(),
        [one, two] => format!("{one}, {two}"),
        [first, rest @ ..] => t!(
            "starter-equipment-more",
            first = first.clone(),
            count = i64::try_from(rest.len()).unwrap_or(i64::MAX)
        ),
    })
}

fn chips(minutes: u16, exercises: usize, equipment: Option<String>) -> Element {
    // One row as in Penpot, flowing into two on narrow phones; stacked above 130 % text so none is cut.
    let large = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    rect()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .maybe(!large, |row| {
            row.horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
        })
        .child(
            ui::Chip::new(t!("starter-minutes", minutes = i64::from(minutes)))
                .icon(IconName::Timer),
        )
        .child(
            ui::Chip::new(t!(
                "starter-exercises",
                count = i64::try_from(exercises).unwrap_or(i64::MAX)
            ))
            .icon(IconName::Dumbbell),
        )
        .maybe_child(equipment.map(ui::Chip::new))
        .into_element()
}

fn overline(id: &str) -> Element {
    ui::Text::new(common::t(id))
        .role(ui::TextRole::Label)
        .tone(ui::Tone::Accent)
        .into_element()
}

/// The "Para empezar" card of the first day; `None` when there is nothing
/// to offer (no catalog or goal: Hoy's notices say so; deleted by the
/// user).
#[must_use]
pub fn starter_card(view: &Read<StarterView>) -> Option<Element> {
    let mut nav = use_nav();
    let open = move || nav.write().open(Sheet::Starter);
    match view {
        Read::Ready(StarterView::Offer(offer)) => Some(
            ui::Card::new()
                .width(Size::fill())
                .spacing(ui::Space::SM)
                .on_press(open)
                .child(overline("starter-overline"))
                .child(
                    ui::Text::new(title(offer.plan.split, offer.level)).role(ui::TextRole::Title2),
                )
                .child(
                    ui::Text::new(common::t("starter-body"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .child(chips(
                    offer.plan.minutes,
                    offer.plan.exercises_per_session(),
                    equipment_label(offer.equipment),
                ))
                .into_element(),
        ),
        Read::Ready(StarterView::Created(created)) => Some(
            ui::Card::new()
                .width(Size::fill())
                .spacing(ui::Space::SM)
                .on_press(open)
                .child(overline("starter-created-overline"))
                .child(ui::Text::new(created.name.clone()).role(ui::TextRole::Title2))
                .child(
                    ui::Text::new(t!(
                        "starter-created-body",
                        days = i64::try_from(created.content.days.len()).unwrap_or(i64::MAX)
                    ))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
                )
                .child(chips(
                    created.minutes,
                    created.exercises_per_session(),
                    None,
                ))
                .into_element(),
        ),
        Read::Ready(StarterView::NothingFits) => Some(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("starter-nothing-fits"),
            )
            .into_element(),
        ),
        Read::Ready(StarterView::Dismissed) | Read::Empty(_) | Read::Failed(_) => None,
    }
}

/// The card that offers the routine fitted to the user now, when the saved
/// one is no longer it.
#[must_use]
pub fn update_card(view: &Read<StarterView>) -> Option<Element> {
    let mut nav = use_nav();
    let Read::Ready(StarterView::Created(created)) = view else {
        return None;
    };
    let update = created.update.as_ref()?;
    Some(
        ui::Card::new()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .on_press(move || nav.write().open(Sheet::Starter))
            .child(overline("starter-update-overline"))
            .child(ui::Text::new(update_title(created, update)).role(ui::TextRole::Title2))
            .child(
                ui::Text::new(common::t("starter-update-body"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .child(chips(
                update.plan.minutes,
                update.plan.exercises_per_session(),
                None,
            ))
            .into_element(),
    )
}

fn update_title(created: &StarterCreated, update: &StarterOffer) -> String {
    common::t(
        if update.plan.exercises_per_session() < created.exercises_per_session() {
            "starter-update-title"
        } else {
            "starter-update-title-more"
        },
    )
}

/// Start the first day of the saved routine: a session that follows it,
/// with the day's exercises planned with their targets.
pub fn start_first_day(
    shell: &Shell,
    nav: State<Nav>,
    version: RoutineVersionId,
    content: &RoutineContent,
) {
    if let Some(day) = content.days.first() {
        super::routines::start_day(shell, nav, version, day.id);
    }
}

/// One exercise row: name, sets × reps and rest.
fn item_row(
    names: &HashMap<ExerciseId, String>,
    exercise: ExerciseId,
    sets: u16,
    reps: Option<(u16, u16)>,
    rest: Option<std::time::Duration>,
) -> Element {
    let name = names
        .get(&exercise)
        .cloned()
        .unwrap_or_else(|| common::t("exercise-unnamed"));
    let value = match reps {
        Some((min, max)) if min == max => t!(
            "starter-sets-reps-fixed",
            sets = i64::from(sets),
            reps = i64::from(min)
        ),
        Some((min, max)) => t!(
            "starter-sets-reps",
            sets = i64::from(sets),
            min = i64::from(min),
            max = i64::from(max)
        ),
        None => t!("sets-count", count = i64::from(sets)),
    };
    let row = ui::ListRow::new(name).value(value);
    let row = match rest {
        Some(rest) => row.subtitle(t!(
            "starter-rest",
            rest = crate::format::clock(rest.as_secs())
        )),
        None => row,
    };
    row.into_element()
}

fn day_section(title: String, rows: Vec<Element>) -> Element {
    let mut group = ui::ListGroup::new();
    for row in rows {
        group = group.row(row);
    }
    rect()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(ui::SectionHeader::new(title))
        .child(group)
        .into_element()
}

fn offer_days(offer: &StarterOffer) -> Vec<Element> {
    offer
        .plan
        .days
        .iter()
        .enumerate()
        .map(|(index, day)| {
            day_section(
                t!(
                    "starter-day",
                    number = i64::try_from(index + 1).unwrap_or(i64::MAX),
                    name = day_name(&offer.plan, day)
                ),
                day.items
                    .iter()
                    .map(|item| {
                        item_row(
                            &offer.names,
                            item.exercise,
                            item.sets,
                            Some(item.reps),
                            Some(item.rest),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

fn created_days(created: &StarterCreated) -> Vec<Element> {
    created
        .content
        .days
        .iter()
        .enumerate()
        .map(|(index, day)| {
            day_section(
                t!(
                    "starter-day",
                    number = i64::try_from(index + 1).unwrap_or(i64::MAX),
                    name = day.name.clone()
                ),
                day.blocks
                    .iter()
                    .flat_map(|block| &block.items)
                    .map(|item| {
                        item_row(
                            &created.names,
                            item.exercise,
                            item.sets,
                            item.reps,
                            item.rest,
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

fn note(text: String) -> Element {
    ui::Text::new(text)
        .role(ui::TextRole::Caption)
        .tone(ui::Tone::Subtle)
        .into_element()
}

/// The preview sheet.
#[derive(Clone, PartialEq)]
pub struct StarterSheet;

impl Component for StarterSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let view = use_data(|core| core.training().starter());
        let mut failed = use_state(|| false);
        let sheet = ui::Sheet::new()
            .title(common::t("starter-sheet-title"))
            .on_dismiss(move || nav.write().close());
        match &*view.read() {
            Read::Ready(StarterView::Offer(offer)) => {
                let mut sheet = sheet.subtitle(t!(
                    "starter-sheet-subtitle",
                    title = title(offer.plan.split, offer.level),
                    minutes = i64::from(offer.plan.minutes)
                ));
                for day in offer_days(offer) {
                    sheet = sheet.child(day);
                }
                if !offer.plan.missing.is_empty() {
                    let slots: Vec<String> =
                        offer.plan.missing.iter().copied().map(slot_name).collect();
                    sheet = sheet.child(note(t!("starter-missing", slots = slots.join(", "))));
                }
                if offer.plan.assumed_days {
                    sheet = sheet.child(note(common::t("starter-assumed-days")));
                }
                sheet = sheet
                    .maybe_child(offer.easing.then(|| note(common::t("starter-first-weeks"))))
                    .child(note(common::t("starter-estimate")))
                    .maybe_child(failed().then(|| {
                        ui::Banner::new(
                            ui::Signal::Excess,
                            IconName::Alert,
                            common::t("starter-create-failed"),
                        )
                    }));
                let plan = offer.plan.clone();
                let save = shell;
                sheet
                    .footer(
                        ui::Button::primary(common::t("starter-create"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || {
                                let name = routine_name(&plan);
                                let named = |day: &StarterDay| day_name(&plan, day);
                                match save.core().training().create_starter(&name, &named) {
                                    Ok(_) => {
                                        save.haptic(Haptic::Success);
                                        failed.set(false);
                                    }
                                    Err(err) => {
                                        log::warn!("cannot save the starter routine: {err}");
                                        save.haptic(Haptic::Warning);
                                        failed.set(true);
                                    }
                                }
                            }),
                    )
                    .into_element()
            }
            Read::Ready(StarterView::Created(
                created @ StarterCreated {
                    update: Some(update),
                    ..
                },
            )) => {
                let update = update.clone();
                let mut sheet = sheet.subtitle(update_title(created, &update));
                for day in offer_days(&update) {
                    sheet = sheet.child(day);
                }
                let save = shell;
                sheet
                    .child(note(common::t("starter-update-body")))
                    .child(note(common::t("starter-estimate")))
                    .footer(
                        ui::Button::primary(common::t("starter-update-action"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || {
                                let plan = &update.plan;
                                let named = |day: &StarterDay| day_name(plan, day);
                                match save
                                    .core()
                                    .training()
                                    .update_starter(&routine_name(plan), &named)
                                {
                                    Ok(_) => {
                                        save.haptic(Haptic::Success);
                                        common::done(common::t("starter-update-done"));
                                    }
                                    Err(err) => common::report(
                                        &save,
                                        "cannot update the starter routine",
                                        &err,
                                    ),
                                }
                            }),
                    )
                    .into_element()
            }
            Read::Ready(StarterView::Created(created)) => {
                let mut sheet = sheet.subtitle(t!(
                    "starter-sheet-created",
                    name = created.name.clone(),
                    minutes = i64::from(created.minutes)
                ));
                for day in created_days(created) {
                    sheet = sheet.child(day);
                }
                let (version, content) = (created.version, created.content.clone());
                let start = shell;
                sheet
                    .child(note(common::t("starter-estimate")))
                    .footer(
                        ui::Button::primary(common::t("starter-start"))
                            .size(ui::ButtonSize::Large)
                            .icon(IconName::Play)
                            .expanded()
                            .on_press(move || start_first_day(&start, nav, version, &content)),
                    )
                    .into_element()
            }
            Read::Ready(StarterView::NothingFits | StarterView::Dismissed) | Read::Empty(_) => {
                sheet
                    .child(
                        ui::Text::new(common::t("starter-gone"))
                            .role(ui::TextRole::Body)
                            .tone(ui::Tone::Muted),
                    )
                    .into_element()
            }
            Read::Failed(error) => sheet.child(common::failed(error, None)).into_element(),
        }
    }
}
