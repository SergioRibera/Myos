//! Plan nutricional (N4): the plan in force by day type, its meals and
//! energy, who wrote it, the swaps it allows and the goal's cited guidance;
//! and the editor of the user's own plan.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::diet::{PlanOwner, PlanView, PlannedRow, WeekDayPlan};
use myos_app::quantity::Units;
use myos_core::diet::MealSlot;
use myos_core::id::Id;
use myos_core::nutrition::{
    DayKind, DayPlan, DayTargets, PlanContent, PlanHeader, PlannedFood, PlannedMeal,
};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page};
use super::diet::{day_kind_name, plan_owner_line, slot_name};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::Route;
use crate::platform::Haptic;

/// N4.
#[derive(Clone, PartialEq)]
pub struct NutritionPlanScreen;

/// An energy in thousands for the day-type pills ("2,4k").
#[must_use]
pub fn short_energy(units: Units, kcal: u32) -> String {
    let value = units.energy(f64::from(kcal)).value / 1_000.0;
    t!("diet-thousands", value = crate::format::decimal(value))
}

/// Initials of a name for the avatar ("AL").
fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// "Avena 60 g, yogur griego 200 g, banana".
fn foods_line(row: &PlannedRow) -> String {
    if row.foods.is_empty() {
        return common::t("diet-plan-meal-empty");
    }
    row.foods
        .iter()
        .map(|food| {
            t!(
                "diet-plan-food",
                name = food.name.clone(),
                amount = crate::format::grams(food.grams_mg / 1_000)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// "2.400 kcal · 160 g proteína · 260 g carbos · 75 g grasas".
fn targets_line(units: Units, targets: DayTargets) -> String {
    let mut parts = Vec::new();
    if let Some(kcal) = targets.energy_kcal {
        parts.push(crate::format::energy(units, kcal));
    }
    if let Some(grams) = targets.protein_g {
        parts.push(t!(
            "diet-target-protein",
            amount = crate::format::grams(grams)
        ));
    }
    if let Some(grams) = targets.carbohydrate_g {
        parts.push(t!(
            "diet-target-carbs",
            amount = crate::format::grams(grams)
        ));
    }
    if let Some(grams) = targets.fat_g {
        parts.push(t!("diet-target-fat", amount = crate::format::grams(grams)));
    }
    if parts.is_empty() {
        common::t("diet-no-targets")
    } else {
        parts.join(" \u{00B7} ")
    }
}

fn author_card(view: &PlanView, units: Units) -> Element {
    let name = match &view.plan.owner {
        PlanOwner::Professional { name: Some(name) } => name.clone(),
        PlanOwner::Professional { name: None } | PlanOwner::Own => view.plan.name.clone(),
    };
    let reference = view
        .today
        .and_then(|kind| view.days.iter().find(|day| day.kind == kind))
        .or_else(|| view.days.first());
    let mut summary = Vec::new();
    if let Some(goal) = view.goal {
        summary.push(super::suggestion::goal_name(goal));
    }
    if let Some(day) = reference {
        if let Some(kcal) = day.targets.energy_kcal {
            summary.push(crate::format::energy(units, kcal));
        }
        if let Some(protein) = day.targets.protein_g {
            summary.push(t!(
                "diet-target-protein",
                amount = crate::format::grams(protein)
            ));
        }
    }
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::ListRow::new(plan_owner_line(&view.plan.owner))
                .subtitle(if summary.is_empty() {
                    view.plan.name.clone()
                } else {
                    summary.join(" \u{00B7} ")
                })
                .leading(ui::Leading::Avatar(initials(&name).into())),
        )
        .into_element()
}

fn day_pills(view: &PlanView, units: Units, selected: usize, mut chosen: State<usize>) -> Element {
    let palette = ui::use_theme().palette;
    let pills = view.days.iter().enumerate().map(|(at, day)| {
        let on = at == selected;
        let energy = day
            .targets
            .energy_kcal
            .map_or_else(|| common::t("diet-free"), |kcal| short_energy(units, kcal));
        rect()
            .width(Size::flex(1.))
            .padding((ui::Space::MD, ui::Space::SM, ui::Space::MD, ui::Space::SM))
            .spacing(ui::Space::XS)
            .cross_align(Alignment::Center)
            .corner_radius(22.)
            .background(if on { palette.ink } else { palette.surface })
            .a11y_role(AccessibilityRole::Tab)
            .a11y_focusable(true)
            .a11y_builder(move |node| node.set_selected(on))
            .on_press(move |_| chosen.set(at))
            .child(
                label()
                    .width(Size::fill())
                    .text_align(TextAlign::Center)
                    .text(day_kind_name(day.kind))
                    .font_weight(800)
                    .text_align(TextAlign::Center)
                    .color(if on {
                        palette.ground
                    } else {
                        palette.ink_muted
                    }),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text_align(TextAlign::Center)
                    .text(energy)
                    .font_weight(700)
                    .color(if on {
                        palette.ground
                    } else {
                        palette.ink_subtle
                    }),
            )
            .into_element()
    });
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .spacing(ui::Space::SM)
        .children(pills)
        .into_element()
}

fn meal_card(row: &PlannedRow, units: Units) -> Element {
    let time = row.time.map(crate::format::time_of_day);
    let title = match (&time, row.slot) {
        (Some(time), _) => t!(
            "diet-plan-meal-time",
            name = row.name.clone(),
            time = time.clone()
        ),
        (None, _) => row.name.clone(),
    };
    ui::Card::new()
        .width(Size::fill())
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
                        .spacing(ui::Space::XS)
                        .child(ui::Text::new(title).role(ui::TextRole::CardTitle))
                        .child(
                            ui::Text::new(foods_line(row))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Subtle),
                        ),
                )
                .child(
                    ui::Text::new(
                        row.kcal
                            .map_or_else(String::new, |kcal| crate::format::energy(units, kcal)),
                    )
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
                ),
        )
        .into_element()
}

fn swaps_card(view: &PlanView) -> Option<Element> {
    let professional = match &view.plan.owner {
        PlanOwner::Professional { name: Some(name) } => Some(t!(
            "diet-plan-swaps-professional",
            name = name.split_whitespace().next().unwrap_or(name).to_owned()
        )),
        PlanOwner::Professional { name: None } => {
            Some(common::t("diet-plan-swaps-professional-unnamed"))
        }
        PlanOwner::Own => None,
    };
    let groups: Vec<String> = view
        .swaps
        .iter()
        .map(|(name, foods)| {
            t!(
                "diet-plan-swap-group",
                name = name.clone(),
                foods = foods.join(", ")
            )
        })
        .collect();
    if professional.is_none() && groups.is_empty() {
        return None;
    }
    Some(
        ui::Card::new()
            .outlined()
            .width(Size::fill())
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::MD)
                    .child(ui::Icon::new(IconName::Swap).size(22.))
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(ui::Space::XS)
                            .maybe_child(professional.map(|text| {
                                ui::Text::new(text)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted)
                            }))
                            .children(groups.into_iter().map(|group| {
                                ui::Text::new(group)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted)
                                    .into_element()
                            })),
                    ),
            )
            .into_element(),
    )
}

fn guidance_card(view: &PlanView) -> Option<Element> {
    let guidance = view.guidance?;
    let text = super::suggestion::goal_guidance(guidance.goal)?;
    let protein = guidance.protein.map(|protein| {
        t!(
            "diet-plan-guidance-protein",
            min = crate::format::integer(i64::from(protein.min_g)),
            high = crate::format::integer(i64::from(protein.high_g))
        )
    });
    Some(
        ui::Card::new()
            .width(Size::fill())
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::Text::new(t!(
                                "diet-plan-guidance-title",
                                goal = super::suggestion::goal_name(guidance.goal)
                            ))
                            .role(ui::TextRole::CardTitle),
                        ),
                    )
                    .child(ui::Tag::new(ui::Signal::Neutral, common::t("estimate-tag"))),
            )
            .child(
                ui::Text::new(text)
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
            .maybe_child(protein.map(|protein| {
                ui::Text::new(protein)
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
            }))
            .into_element(),
    )
}

/// What the plan screen shows without a plan.
fn empty(mut nav: State<crate::nav::Nav>) -> Element {
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::EmptyState::new(
                common::t("diet-no-plan-title"),
                common::t("diet-plan-empty-body"),
            )
            .art(ui::EmptyArt::Icon(IconName::Note))
            .action(
                common::t("diet-plan-create"),
                Some(IconName::Plus),
                move || {
                    nav.write().push(Route::NutritionPlanEditor);
                },
            )
            .note(common::t("diet-plan-empty-note")),
        )
        .into_element()
}

impl Component for NutritionPlanScreen {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let view = use_data(|core| core.diet().plan_view());
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let chosen = use_state(|| usize::MAX);
        let read = view.read().clone();
        let own = matches!(&read, Read::Ready(view) if view.plan.owner == PlanOwner::Own);
        let bar = nav_bar(common::t("diet-plan-title"))
            .maybe(own, |bar| {
                bar.trailing(
                    ui::IconButton::new(IconName::Edit, common::t("diet-plan-edit"))
                        .on_press(move || nav.write().push(Route::NutritionPlanEditor)),
                )
            })
            .into_element();
        let mut children = vec![bar];
        match &read {
            Read::Ready(view) => {
                let today = view
                    .today
                    .and_then(|kind| view.days.iter().position(|day| day.kind == kind))
                    .unwrap_or(0);
                let selected = if *chosen.read() < view.days.len() {
                    *chosen.read()
                } else {
                    today
                };
                children.push(author_card(view, units));
                if view.days.len() > 1 {
                    children.push(day_pills(view, units, selected, chosen));
                }
                if let Some(day) = view.days.get(selected) {
                    children.push(day_section(day, selected == today, units));
                }
                children.extend(swaps_card(view));
                children.extend(guidance_card(view));
                if !own {
                    children.push(
                        ui::Text::new(common::t("diet-plan-from-professional-note"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Subtle)
                            .into_element(),
                    );
                }
            }
            Read::Empty(_) => children.push(empty(nav)),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        page(children)
    }
}

fn day_section(day: &WeekDayPlan, today: bool, units: Units) -> Element {
    let overline = if today {
        t!("diet-plan-today", kind = day_kind_name(day.kind))
    } else {
        day_kind_name(day.kind)
    };
    let mut children = vec![
        ui::SectionHeader::new(overline).into_element(),
        ui::Text::new(targets_line(units, day.targets))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted)
            .into_element(),
    ];
    if day.meals.is_empty() {
        children.push(
            ui::Text::new(common::t("diet-plan-no-meals"))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
    }
    children.extend(day.meals.iter().map(|row| meal_card(row, units)));
    rect()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .children(children)
        .into_element()
}

/// A day type being written.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DayForm {
    kind: DayKind,
    energy: String,
    protein: String,
    carbs: String,
    fat: String,
    meals: Vec<PlannedMeal>,
}

fn number_text(value: Option<u32>) -> String {
    value.map_or_else(String::new, |value| value.to_string())
}

fn parse(text: &str) -> Result<Option<u32>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<u32>().map(Some).map_err(|_| ())
}

impl DayForm {
    fn of(day: &DayPlan) -> Self {
        Self {
            kind: day.kind,
            energy: number_text(day.targets.energy_kcal),
            protein: number_text(day.targets.protein_g),
            carbs: number_text(day.targets.carbohydrate_g),
            fat: number_text(day.targets.fat_g),
            meals: day.meals.clone(),
        }
    }

    fn day(&self) -> Result<DayPlan, ()> {
        Ok(DayPlan {
            kind: self.kind,
            targets: DayTargets {
                energy_kcal: parse(&self.energy)?,
                protein_g: parse(&self.protein)?,
                carbohydrate_g: parse(&self.carbs)?,
                fat_g: parse(&self.fat)?,
            },
            meals: self.meals.clone(),
        })
    }
}

fn starting_meals() -> Vec<PlannedMeal> {
    [
        (MealSlot::Breakfast, 8 * 60),
        (MealSlot::Lunch, 13 * 60),
        (MealSlot::Snack, 17 * 60),
        (MealSlot::Dinner, 21 * 60),
    ]
    .into_iter()
    .map(|(slot, time)| PlannedMeal {
        id: Id::generate(),
        slot: Some(slot),
        name: slot_name(slot),
        time: Some(time),
        foods: Vec::new(),
    })
    .collect()
}

/// The user's plan being written.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlanForm {
    plan: Option<myos_core::nutrition::NutritionPlanId>,
    name: String,
    saved_name: String,
    days: Vec<DayForm>,
    day: usize,
    adding: Option<usize>,
    tried: bool,
}

impl PlanForm {
    fn new() -> Self {
        Self {
            plan: None,
            name: common::t("diet-plan-own-name"),
            saved_name: String::new(),
            days: vec![DayForm {
                kind: DayKind::Any,
                energy: String::new(),
                protein: String::new(),
                carbs: String::new(),
                fat: String::new(),
                meals: starting_meals(),
            }],
            day: 0,
            adding: None,
            tried: false,
        }
    }

    fn of(view: &PlanView) -> Self {
        Self {
            plan: Some(view.plan.id),
            name: view.plan.name.clone(),
            saved_name: view.plan.name.clone(),
            days: view.stored.content.days.iter().map(DayForm::of).collect(),
            day: 0,
            adding: None,
            tried: false,
        }
    }

    const fn split(&self) -> bool {
        self.days.len() > 1
    }

    /// One plan for every day, or training and rest days apart.
    fn set_split(&mut self, split: bool) {
        if split == self.split() {
            return;
        }
        if split {
            let mut training = self
                .days
                .first()
                .cloned()
                .unwrap_or_else(|| Self::new().days.remove(0));
            training.kind = DayKind::Training;
            let mut rest = training.clone();
            rest.kind = DayKind::Rest;
            // Planned meal ids are unique across the plan.
            for meal in &mut rest.meals {
                meal.id = Id::generate();
            }
            self.days = vec![training, rest];
        } else {
            self.days.truncate(1);
            if let Some(day) = self.days.first_mut() {
                day.kind = DayKind::Any;
            }
        }
        self.day = 0;
    }

    fn content(&self) -> Result<PlanContent, ()> {
        Ok(PlanContent {
            days: self
                .days
                .iter()
                .map(DayForm::day)
                .collect::<Result<_, _>>()?,
            swaps: Vec::new(),
        })
    }
}

/// The editor of the user's own plan.
#[derive(Clone, PartialEq)]
pub struct PlanEditor;

impl Component for PlanEditor {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let existing = use_data(|core| core.diet().plan_view());
        let initial = match &*existing.read() {
            Read::Ready(view) if view.plan.owner == PlanOwner::Own => Some(PlanForm::of(view)),
            _ => None,
        };
        let mut form = use_state(move || initial.unwrap_or_else(PlanForm::new));
        let mut confirm_delete = use_state(|| false);
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let query = use_state(String::new);
        let results = {
            let shell = shell.clone();
            use_memo(move || {
                let text = query.read().clone();
                shell.core().diet().search_foods(&text).unwrap_or_default()
            })
        };
        let current = form.read().clone();
        let save = {
            let shell = shell.clone();
            move || {
                form.write().tried = true;
                let current = form.read().clone();
                let name = current.name.trim().to_owned();
                let Ok(content) = current.content() else {
                    shell.haptic(Haptic::Warning);
                    return;
                };
                if name.is_empty() {
                    shell.haptic(Haptic::Warning);
                    return;
                }
                let header = PlanHeader {
                    name: name.clone(),
                    starts_on: None,
                    ends_on: None,
                    default_mode: None,
                };
                let diet = shell.core().diet();
                let saved = match current.plan {
                    None => diet.create_plan(&header, &content).map(drop),
                    Some(plan) => diet.save_plan(plan, &content).and_then(|_| {
                        if name == current.saved_name {
                            Ok(())
                        } else {
                            diet.update_plan(plan, &header)
                        }
                    }),
                };
                match saved {
                    Ok(()) => {
                        shell.haptic(Haptic::Success);
                        nav.write().back();
                    }
                    Err(err) => {
                        log::warn!("cannot save the nutrition plan: {err}");
                        shell.haptic(Haptic::Warning);
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            }
        };
        let name_field = TargetField {
            label: common::t("diet-plan-name"),
            value: current.name.clone(),
            invalid: current.tried && current.name.trim().is_empty(),
            error: common::t("diet-plan-name-missing"),
            on_change: EventHandler::new(move |text: String| {
                if form.peek().name != text {
                    form.write().name = text;
                }
            }),
        };
        let split = ui::SegmentedControl::new(
            vec![
                common::t("diet-plan-every-day").into(),
                common::t("diet-plan-split").into(),
            ],
            usize::from(current.split()),
        )
        .on_select(move |index: usize| form.write().set_split(index == 1));
        let day_index = current.day.min(current.days.len().saturating_sub(1));
        let day_switch = current.split().then(|| {
            ui::SegmentedControl::new(
                current
                    .days
                    .iter()
                    .map(|day| day_kind_name(day.kind).into())
                    .collect(),
                day_index,
            )
            .on_select(move |index: usize| {
                let mut form = form.write();
                form.day = index;
                form.adding = None;
            })
        });
        let mut children = vec![
            nav_bar(common::t(if current.plan.is_some() {
                "diet-plan-edit"
            } else {
                "diet-plan-create"
            }))
            .trailing(
                ui::Button::primary(common::t("action-save"))
                    .size(ui::ButtonSize::Medium)
                    .on_press(save),
            )
            .into_element(),
            name_field.into_element(),
            split.into_element(),
        ];
        children.extend(day_switch.map(IntoElement::into_element));
        if let Some(day) = current.days.get(day_index) {
            children.push(targets_form(day, day_index, current.tried, form));
            children.push(ui::SectionHeader::new(common::t("diet-plan-meals")).into_element());
            for (meal_index, meal) in day.meals.iter().enumerate() {
                children.push(meal_form(
                    meal,
                    day_index,
                    meal_index,
                    current.adding == Some(meal_index),
                    form,
                    query,
                    &results.read(),
                    units,
                ));
            }
            children.push(
                ui::Button::secondary(common::t("diet-plan-add-meal"))
                    .icon(IconName::Plus)
                    .expanded()
                    .on_press(move || {
                        let mut form = form.write();
                        if let Some(day) = form.days.get_mut(day_index) {
                            day.meals.push(PlannedMeal {
                                id: Id::generate(),
                                slot: None,
                                name: common::t("diet-meal"),
                                time: None,
                                foods: Vec::new(),
                            });
                        }
                    })
                    .into_element(),
            );
        }
        if let Some(plan) = current.plan {
            let shell = shell;
            children.push(
                ui::Button::destructive(common::t("diet-plan-delete"))
                    .icon(IconName::Trash)
                    .expanded()
                    .on_press(move || confirm_delete.set(true))
                    .into_element(),
            );
            if confirm_delete() {
                children.push(
                    ui::Dialog::new(
                        common::t("diet-plan-delete-title"),
                        common::t("diet-plan-delete-body"),
                        common::t("diet-plan-delete"),
                    )
                    .kind(ui::DialogKind::Destructive)
                    .icon(IconName::Trash)
                    .on_confirm(move || {
                        confirm_delete.set(false);
                        match shell.core().diet().delete_plan(plan) {
                            Ok(()) => {
                                shell.haptic(Haptic::Success);
                                nav.write().back();
                            }
                            Err(err) => {
                                log::warn!("cannot delete the nutrition plan: {err}");
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        }
                    })
                    .cancel(common::t("action-cancel"), move || {
                        confirm_delete.set(false);
                    })
                    .into_element(),
                );
            }
        }
        page(children)
    }
}

fn targets_form(day: &DayForm, index: usize, tried: bool, form: State<PlanForm>) -> Element {
    #[derive(Clone, Copy)]
    enum Target {
        Energy,
        Protein,
        Carbs,
        Fat,
    }
    let field = |target: Target, label: String, value: &str| {
        TargetField {
            label,
            value: value.to_owned(),
            invalid: tried && parse(value).is_err(),
            error: common::t("diet-plan-target-invalid"),
            on_change: EventHandler::new(move |text: String| {
                let mut form = form;
                let mut form = form.write();
                if let Some(day) = form.days.get_mut(index) {
                    match target {
                        Target::Energy => day.energy = text,
                        Target::Protein => day.protein = text,
                        Target::Carbs => day.carbs = text,
                        Target::Fat => day.fat = text,
                    }
                }
            }),
        }
        .into_element()
    };
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("diet-plan-targets")).role(ui::TextRole::CardTitle))
        .child(field(
            Target::Energy,
            common::t("diet-plan-target-energy"),
            &day.energy,
        ))
        .child(field(
            Target::Protein,
            common::t("diet-plan-target-protein"),
            &day.protein,
        ))
        .child(field(
            Target::Carbs,
            common::t("diet-plan-target-carbs"),
            &day.carbs,
        ))
        .child(field(
            Target::Fat,
            common::t("diet-plan-target-fat"),
            &day.fat,
        ))
        .into_element()
}

/// A field of the form: its own text state, reported on change.
#[derive(Clone, PartialEq)]
struct TargetField {
    label: String,
    value: String,
    invalid: bool,
    error: String,
    on_change: EventHandler<String>,
}

impl Component for TargetField {
    fn render(&self) -> impl IntoElement {
        let initial = self.value.clone();
        let text = use_state(move || initial);
        let on_change = self.on_change.clone();
        use_side_effect(move || {
            let value = text.read().clone();
            on_change.call(value);
        });
        ui::TextField::new(text)
            .label(self.label.clone())
            .error(self.invalid.then(|| self.error.clone()))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one meal of the form with its search"
)]
fn meal_form(
    meal: &PlannedMeal,
    day: usize,
    index: usize,
    adding: bool,
    mut form: State<PlanForm>,
    query: State<String>,
    results: &[myos_app::diet::FoodChoice],
    units: Units,
) -> Element {
    let time = meal.time.map_or_else(
        || common::t("diet-plan-no-time"),
        crate::format::time_of_day,
    );
    let mut change = move |change: &dyn Fn(&mut PlannedMeal)| {
        let mut form = form.write();
        if let Some(meal) = form
            .days
            .get_mut(day)
            .and_then(|day| day.meals.get_mut(index))
        {
            change(meal);
        }
    };
    let slots = super::diet::SLOTS.into_iter().map(|slot| {
        ui::Chip::new(slot_name(slot))
            .selected(meal.slot == Some(slot))
            .on_press(move || {
                change(&|meal: &mut PlannedMeal| {
                    meal.slot = Some(slot);
                    meal.name = slot_name(slot);
                });
            })
            .into_element()
    });
    let foods = meal.foods.iter().enumerate().map(|(at, food)| {
        ui::ListRow::new(food.name.clone())
            .trailing(ui::Trailing::Element(
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Stepper::new(crate::format::grams(food.grams_mg / 1_000))
                            .at_min(food.grams_mg <= 10_000)
                            .on_decrement(move || {
                                change(&|meal: &mut PlannedMeal| {
                                    if let Some(food) = meal.foods.get_mut(at) {
                                        food.grams_mg =
                                            food.grams_mg.saturating_sub(10_000).max(10_000);
                                    }
                                });
                            })
                            .on_increment(move || {
                                change(&|meal: &mut PlannedMeal| {
                                    if let Some(food) = meal.foods.get_mut(at) {
                                        food.grams_mg =
                                            food.grams_mg.saturating_add(10_000).min(100_000_000);
                                    }
                                });
                            }),
                    )
                    .child(
                        ui::IconButton::new(IconName::Trash, common::t("diet-remove-food"))
                            .on_press(move || {
                                change(&|meal: &mut PlannedMeal| {
                                    if at < meal.foods.len() {
                                        meal.foods.remove(at);
                                    }
                                });
                            }),
                    )
                    .into_element(),
            ))
            .into_element()
    });
    let time_stepper = ui::Stepper::new(time)
        .at_min(meal.time.is_none_or(|time| time < 15))
        .at_max(meal.time.is_some_and(|time| time >= 23 * 60 + 45))
        .on_decrement(move || {
            change(&|meal: &mut PlannedMeal| {
                meal.time = Some(meal.time.unwrap_or(12 * 60).saturating_sub(15));
            });
        })
        .on_increment(move || {
            change(&|meal: &mut PlannedMeal| {
                meal.time = Some((meal.time.unwrap_or(12 * 60) + 15).min(23 * 60 + 45));
            });
        });
    let mut card = ui::Card::new()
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
                        .child(ui::Text::new(meal.name.clone()).role(ui::TextRole::CardTitle)),
                )
                .child(
                    ui::IconButton::new(IconName::Trash, common::t("diet-plan-remove-meal"))
                        .on_press(move || {
                            let mut form = form.write();
                            if let Some(day) = form.days.get_mut(day)
                                && index < day.meals.len()
                            {
                                day.meals.remove(index);
                            }
                            form.adding = None;
                        }),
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
                        ui::Text::new(common::t("diet-plan-time"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Subtle),
                    ),
                )
                .child(time_stepper),
        )
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(slots),
        )
        .children(foods);
    if adding {
        let mut list = ui::ListGroup::new();
        for choice in results.iter().take(8) {
            let chosen = choice.clone();
            list = list.row(
                ui::ListRow::new(choice.name.clone())
                    .subtitle(super::meal::choice_detail(units, choice))
                    .trailing(ui::Trailing::Element(
                        ui::Icon::new(IconName::Plus).size(22.).into_element(),
                    ))
                    .on_press(move || {
                        let (_, grams_mg) = chosen.default_amount();
                        let food = PlannedFood {
                            food: chosen.food.clone(),
                            grams_mg,
                            name: chosen.name.clone(),
                        };
                        let mut form = form.write();
                        if let Some(meal) = form
                            .days
                            .get_mut(day)
                            .and_then(|day| day.meals.get_mut(index))
                        {
                            meal.foods.push(food);
                        }
                    }),
            );
        }
        card = card
            .child(ui::SearchField::new(query, common::t("diet-search")))
            .child(list)
            .child(
                ui::Button::ghost(common::t("action-done"))
                    .on_press(move || form.write().adding = None),
            );
    } else {
        card = card.child(
            ui::Button::ghost(common::t("diet-plan-add-food"))
                .icon(IconName::Plus)
                .on_press(move || form.write().adding = Some(index)),
        );
    }
    card.into_element()
}
