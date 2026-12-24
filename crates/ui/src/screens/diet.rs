//! Alimentación (N1, DB4): a day of eating against the plan in force.
//!
//! The meals still to eat, day navigation and, on desktop, the meal being
//! logged, the plan's day types and where weight is heading beside it.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::diet::{
    DayTotals, DietDayView, LoggedMeal, MealRow, MealTitle, PlanOwner, PlannedRow,
};
use myos_app::quantity::Units;
use myos_core::diet::{MealContent, MealSlot, PortionSize, ProteinLevel};
use myos_core::nutrition::{DayKind, DayTargets, MealOutcome};
use myos_core::profile::DietMode;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use crate::context::{Shell, use_data, use_nav, use_shell};
use crate::nav::{MealDraft, MealMode, Nav, Route, Sheet};
use crate::platform::Haptic;

/// The diet screen of a day (`None`: today).
#[derive(Clone, PartialEq)]
pub struct DietScreen(pub Option<Date>);

/// The name of a meal slot.
#[must_use]
pub fn slot_name(slot: MealSlot) -> String {
    common::t(match slot {
        MealSlot::Breakfast => "diet-slot-breakfast",
        MealSlot::Lunch => "diet-slot-lunch",
        MealSlot::Dinner => "diet-slot-dinner",
        MealSlot::Snack => "diet-slot-snack",
        MealSlot::PreWorkout => "diet-slot-pre",
        MealSlot::PostWorkout => "diet-slot-post",
    })
}

/// Every slot, in the order of a day.
pub const SLOTS: [MealSlot; 6] = [
    MealSlot::Breakfast,
    MealSlot::Lunch,
    MealSlot::Snack,
    MealSlot::Dinner,
    MealSlot::PreWorkout,
    MealSlot::PostWorkout,
];

/// The name of a logged meal.
#[must_use]
pub fn meal_title(title: &MealTitle) -> String {
    match title {
        MealTitle::Planned(name) => name.clone(),
        MealTitle::Slot(slot) => slot_name(*slot),
        MealTitle::Meal => common::t("diet-meal"),
    }
}

/// The name of a plate size.
#[must_use]
pub fn size_name(size: PortionSize) -> String {
    common::t(match size {
        PortionSize::Small => "diet-size-small",
        PortionSize::Medium => "diet-size-medium",
        PortionSize::Large => "diet-size-large",
    })
}

/// The name of a protein level.
#[must_use]
pub fn protein_name(level: ProteinLevel) -> String {
    common::t(match level {
        ProteinLevel::Low => "diet-protein-low",
        ProteinLevel::Medium => "diet-protein-medium",
        ProteinLevel::High => "diet-protein-high",
    })
}

/// The name of a day type of the plan.
#[must_use]
pub fn day_kind_name(kind: DayKind) -> String {
    common::t(match kind {
        DayKind::Training => "diet-day-training",
        DayKind::Rest => "diet-day-rest",
        DayKind::Any => "diet-day-any",
    })
}

/// Who wrote the plan ("Plan de Ana López · nutricionista", "Tu plan").
#[must_use]
pub fn plan_owner_line(owner: &PlanOwner) -> String {
    match owner {
        PlanOwner::Own => common::t("diet-plan-own"),
        PlanOwner::Professional { name: Some(name) } => {
            t!("diet-plan-professional", name = name.clone())
        }
        PlanOwner::Professional { name: None } => common::t("diet-plan-professional-unnamed"),
    }
}

/// `kcal` in the user's unit, with "≈" when `estimated`.
#[must_use]
pub fn energy_text(units: Units, kcal: u32, estimated: bool) -> String {
    let text = crate::format::energy(units, kcal);
    if estimated {
        t!("diet-estimate", value = text)
    } else {
        text
    }
}

/// "520 kcal · 32 g prot." of a meal.
fn meal_numbers(units: Units, kcal: Option<u32>, protein: Option<u32>, estimated: bool) -> String {
    match (kcal, protein) {
        (Some(kcal), Some(protein)) => t!(
            "diet-meal-numbers",
            energy = energy_text(units, kcal, estimated),
            protein = crate::format::grams(protein)
        ),
        (Some(kcal), None) => energy_text(units, kcal, estimated),
        (None, _) if estimated => common::t("diet-quick-unknown"),
        (None, _) => common::t("diet-energy-unknown"),
    }
}

/// The line under a logged meal's name.
fn logged_detail(meal: &LoggedMeal) -> String {
    let foods = match &meal.meal.content {
        MealContent::Quick { size, protein } => t!(
            "diet-quick-detail",
            size = size_name(*size),
            protein = protein_name(*protein)
        ),
        MealContent::Detailed(_) => meal.foods.join(", "),
    };
    match meal.outcome {
        Some(MealOutcome::Followed) => t!("diet-from-plan", foods = foods),
        Some(MealOutcome::Swapped) => t!("diet-swapped", foods = foods),
        Some(MealOutcome::Changed) => t!("diet-changed", foods = foods),
        Some(MealOutcome::Missed) | None => foods,
    }
}

/// The current minute of the day on the user's clock.
#[must_use]
pub fn now_minute(shell: &Shell) -> u16 {
    let core = shell.core();
    let now = core.now();
    let offset = jiff::tz::Offset::from_seconds(i32::from(core.offset_min()) * 60)
        .unwrap_or(jiff::tz::Offset::UTC);
    let time = offset.to_datetime(now).time();
    u16::try_from(i32::from(time.hour()) * 60 + i32::from(time.minute())).unwrap_or(0)
}

/// The mode the user logs meals in by default.
#[must_use]
pub fn default_mode(shell: &Shell) -> MealMode {
    let mode = shell
        .core()
        .settings()
        .view()
        .data()
        .map(|view| view.preferences.diet_mode);
    match mode {
        Some(DietMode::Detailed) => MealMode::Detailed,
        Some(DietMode::Quick) | None => MealMode::Quick,
    }
}

/// A new meal of `day` now (or at noon for another day).
#[must_use]
pub fn new_meal(shell: &Shell, day: Date, mode: MealMode) -> MealDraft {
    let minute = if day == shell.core().today() {
        now_minute(shell)
    } else {
        12 * 60
    };
    MealDraft::new(day, minute, mode)
}

/// Where a food comes from, by its reference.
#[must_use]
pub const fn source_of(food: &myos_core::diet::FoodRef) -> myos_app::diet::FoodSource {
    match food {
        myos_core::diet::FoodRef::Catalog(_) => myos_app::diet::FoodSource::Catalog,
        myos_core::diet::FoodRef::OpenFoodFacts(_) => myos_app::diet::FoodSource::OpenFoodFacts,
        myos_core::diet::FoodRef::Custom(_) => myos_app::diet::FoodSource::Custom,
        myos_core::diet::FoodRef::Recipe(_) => myos_app::diet::FoodSource::Saved,
    }
}

/// The draft that edits a logged meal.
#[must_use]
pub fn edit_meal(shell: &Shell, day: Date, meal: &LoggedMeal) -> MealDraft {
    let mut draft = MealDraft::new(day, meal.minute, MealMode::Detailed);
    draft.meal = Some(meal.id);
    draft.slot = meal.meal.slot;
    draft.plan_meal = meal.meal.plan_meal;
    draft.title = Some(meal_title(&meal.title));
    match &meal.meal.content {
        MealContent::Quick { size, protein } => {
            draft.mode = MealMode::Quick;
            draft.size = *size;
            draft.protein = Some(*protein);
        }
        MealContent::Detailed(items) => {
            draft.items = items
                .iter()
                .map(|item| {
                    // What was eaten stays as logged; the food's portions
                    // come from what it is now.
                    let now = shell.core().diet().choice(&item.food).ok().flatten();
                    let choice = myos_app::diet::FoodChoice {
                        food: item.food.clone(),
                        name: item.name.clone(),
                        brand: item.brand.clone(),
                        density: item.density.clone(),
                        portions: now
                            .as_ref()
                            .map(|now| now.portions.clone())
                            .unwrap_or_default(),
                        source: now.map_or_else(|| source_of(&item.food), |now| now.source),
                    };
                    crate::nav::DraftItem {
                        choice,
                        portion: item.portion.clone(),
                        grams_mg: item.grams_mg,
                    }
                })
                .collect();
        }
    }
    draft
}

/// The draft that logs a planned meal with changes.
#[must_use]
pub fn planned_meal(shell: &Shell, day: Date, row: &PlannedRow) -> MealDraft {
    let minute = row.time.unwrap_or_else(|| now_minute(shell));
    let mut draft = MealDraft::new(day, minute, MealMode::Detailed);
    draft.slot = row.slot.or(draft.slot);
    draft.plan_meal = Some(row.id);
    draft.title = Some(row.name.clone());
    if let Read::Ready(plan) = shell.core().diet().plan_view()
        && let Some(meal) = plan
            .stored
            .content
            .days
            .iter()
            .flat_map(|day| &day.meals)
            .find(|meal| meal.id == row.id)
    {
        for food in &meal.foods {
            let choice = shell
                .core()
                .diet()
                .choice(&food.food)
                .ok()
                .flatten()
                .unwrap_or_else(|| myos_app::diet::FoodChoice {
                    food: food.food.clone(),
                    name: food.name.clone(),
                    brand: None,
                    density: myos_core::diet::Nutrients::default(),
                    portions: Vec::new(),
                    source: source_of(&food.food),
                });
            // Counted in a portion when the planned amount is whole ones.
            let portion = choice
                .portions
                .iter()
                .find(|portion| portion.grams_mg > 0 && food.grams_mg % portion.grams_mg == 0)
                .map(|portion| portion.label.clone());
            draft.items.push(crate::nav::DraftItem {
                choice,
                portion,
                grams_mg: food.grams_mg,
            });
        }
    }
    draft
}

/// The ring and the macro bars of a day.
#[must_use]
pub fn summary_card(
    units: Units,
    totals: DayTotals,
    targets: Option<DayTargets>,
    wide: bool,
) -> Element {
    let target = targets.unwrap_or_default();
    let ratio = |value: u32, target: Option<u32>| {
        target.filter(|target| *target > 0).map_or(0., |target| {
            #[expect(clippy::cast_precision_loss, reason = "small amounts")]
            let ratio = value as f32 / target as f32;
            ratio
        })
    };
    let kcal = if totals.estimated {
        t!(
            "diet-estimate",
            value = crate::format::energy_number(units, totals.kcal)
        )
    } else {
        crate::format::energy_number(units, totals.kcal)
    };
    let caption = target.energy_kcal.map_or_else(
        || crate::format::energy_label(units),
        |target| {
            t!(
                "diet-of-target",
                target = crate::format::energy(units, target)
            )
        },
    );
    let bar = |id: &str, value: u32, target: Option<u32>, meter: ui::Meter| {
        let text = target.map_or_else(
            || crate::format::grams(value),
            |target| {
                t!(
                    "diet-of-grams",
                    value = crate::format::integer(i64::from(value)),
                    target = crate::format::grams(target)
                )
            },
        );
        ui::ProgressBar::new(ratio(value, target))
            .meter(meter)
            .labels(common::t(id), text)
            .into_element()
    };
    let ring = ui::ProgressRing::new(
        ratio(totals.kcal, target.energy_kcal),
        common::t("diet-energy"),
    )
    .size(if wide { 112. } else { 104. })
    .center(kcal)
    .caption(caption);
    let bars = rect()
        .width(Size::flex(1.))
        .spacing(ui::Space::MD)
        .child(bar(
            "diet-protein",
            totals.protein_g,
            target.protein_g,
            ui::Meter::Accent,
        ))
        .child(bar(
            "diet-carbs",
            totals.carbohydrate_g,
            target.carbohydrate_g,
            ui::Meter::Ink,
        ))
        .child(bar(
            "diet-fat",
            totals.fat_g,
            target.fat_g,
            ui::Meter::Muted,
        ));
    let stacked = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    let body = if stacked {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .cross_align(Alignment::Center)
            .child(ring)
            .child(bars.width(Size::fill()))
            .into_element()
    } else {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(ui::Space::LG)
            .child(ring)
            .child(bars)
            .into_element()
    };
    ui::Card::new()
        .width(Size::fill())
        .child(body)
        .into_element()
}

/// A logged meal's card.
#[derive(Clone, PartialEq)]
struct LoggedCard {
    meal: LoggedMeal,
    day: Date,
    units: Units,
}

const fn status_icon(outcome: Option<MealOutcome>) -> Option<(IconName, ui::Tone)> {
    match outcome {
        Some(MealOutcome::Followed) => Some((IconName::Check, ui::Tone::Accent)),
        Some(MealOutcome::Swapped | MealOutcome::Changed) => {
            Some((IconName::Swap, ui::Tone::Deficit))
        }
        Some(MealOutcome::Missed) | None => None,
    }
}

fn meal_body(time: String, title: String, detail: String, numbers: String) -> Element {
    // Large text: the time goes over the meal.
    let stack = super::today::large_text();
    rect()
        .width(if stack { Size::fill() } else { Size::flex(1.) })
        .maybe(!stack, |row| row.horizontal().content(Content::flex()))
        .spacing(if stack { ui::Space::XS } else { ui::Space::LG })
        .child(
            rect()
                .width(if stack { Size::fill() } else { Size::px(48.) })
                .child(
                    ui::Text::new(time)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Subtle),
                ),
        )
        .child(
            rect()
                .width(if stack { Size::fill() } else { Size::flex(1.) })
                .spacing(ui::Space::XS)
                .child(ui::Text::new(title).role(ui::TextRole::CardTitle))
                .child(
                    ui::Text::new(detail)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Text::new(numbers)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Subtle),
                ),
        )
        .into_element()
}

impl Component for LoggedCard {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let meal = self.meal.clone();
        let day = self.day;
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let status = status_icon(meal.outcome).map(|(icon, tone)| {
            rect()
                .width(Size::px(32.))
                .height(Size::px(32.))
                .center()
                .corner_radius(16.)
                .background(ui::use_theme().palette.ground)
                .child(
                    ui::Icon::new(icon)
                        .size(18.)
                        .color(tone.color(ui::use_theme().palette)),
                )
                .into_element()
        });
        ui::Card::new()
            .width(Size::fill())
            .on_press(move || super::meal::open(nav, edit_meal(&shell, day, &meal), wide))
            .child(
                rect()
                    .width(Size::fill())
                    .maybe(!super::today::large_text(), |row| {
                        row.horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                    })
                    .spacing(ui::Space::SM)
                    .child(meal_body(
                        crate::format::time_of_day(self.meal.minute),
                        meal_title(&self.meal.title),
                        logged_detail(&self.meal),
                        meal_numbers(
                            self.units,
                            self.meal.kcal,
                            self.meal.protein_g,
                            self.meal.estimated,
                        ),
                    ))
                    .maybe_child(status),
            )
    }
}

/// A planned meal not eaten yet, with "Lo comí".
#[derive(Clone, PartialEq)]
struct PlannedCard {
    row: PlannedRow,
    day: Date,
    units: Units,
}

impl Component for PlannedCard {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let row = self.row.clone();
        let day = self.day;
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let eat = {
            let shell = shell.clone();
            let id = row.id;
            let time = row.time;
            move || {
                let minute = time.unwrap_or_else(|| now_minute(&shell));
                let core = shell.core();
                let offset = jiff::tz::Offset::from_seconds(i32::from(core.offset_min()) * 60)
                    .unwrap_or(jiff::tz::Offset::UTC);
                let at = day.to_datetime(
                    jiff::civil::Time::new(
                        i8::try_from(minute / 60).unwrap_or(12),
                        i8::try_from(minute % 60).unwrap_or(0),
                        0,
                        0,
                    )
                    .unwrap_or_default(),
                );
                let at = offset.to_timestamp(at).unwrap_or_else(|_| core.now());
                match core.diet().eat_planned(day, id, at) {
                    Ok(_) => shell.haptic(Haptic::Success),
                    Err(err) => {
                        log::warn!("cannot log the planned meal: {err}");
                        shell.haptic(Haptic::Warning);
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            }
        };
        let foods: Vec<String> = row.foods.iter().map(|food| food.name.clone()).collect();
        let detail = t!("diet-from-plan", foods = foods.join(", "));
        ui::Card::new()
            .outlined()
            .width(Size::fill())
            .on_press(move || super::meal::open(nav, planned_meal(&shell, day, &row), wide))
            .child(
                rect()
                    .width(Size::fill())
                    .maybe(!super::today::large_text(), |row| {
                        row.horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                    })
                    .spacing(ui::Space::SM)
                    .child(meal_body(
                        self.row
                            .time
                            .map_or_else(String::new, crate::format::time_of_day),
                        self.row.name.clone(),
                        detail,
                        meal_numbers(self.units, self.row.kcal, self.row.protein_g, false),
                    ))
                    .child(
                        ui::Button::secondary(common::t("diet-ate-it"))
                            .size(ui::ButtonSize::Medium)
                            .on_press(eat),
                    ),
            )
    }
}

/// Logged and planned meals, by time.
#[must_use]
pub fn meal_rows(view: &DietDayView, units: Units) -> Vec<Element> {
    view.rows
        .iter()
        .map(|row| match row {
            MealRow::Logged(meal) => LoggedCard {
                meal: meal.clone(),
                day: view.day,
                units,
            }
            .into_element(),
            MealRow::Planned(row) => PlannedCard {
                row: row.clone(),
                day: view.day,
                units,
            }
            .into_element(),
        })
        .collect()
}

/// "‹ martes 18 nov ›": the day shown and the days around it.
fn day_switcher(day: Date, today: Date, mut nav: State<Nav>) -> Element {
    let mut go = move |to: Date| {
        let mut nav = nav.write();
        let route = Route::Diet((to != today).then_some(to));
        nav.replace(route);
    };
    let previous = day.yesterday().ok();
    let next = day.tomorrow().ok().filter(|next| *next <= today);
    let label = if day == today {
        common::t("diet-today")
    } else {
        crate::format::day_long(day)
    };
    rect()
        .width(Size::fill())
        .horizontal()
        .main_align(Alignment::Center)
        .cross_align(Alignment::Center)
        .spacing(ui::Space::SM)
        .child(
            ui::IconButton::new(IconName::ChevronLeft, common::t("diet-previous-day"))
                .enabled(previous.is_some())
                .on_press(move || {
                    if let Some(previous) = previous {
                        go(previous);
                    }
                }),
        )
        .child(ui::Text::new(label).role(ui::TextRole::BodyStrong))
        .child(
            ui::IconButton::new(IconName::ChevronRight, common::t("diet-next-day"))
                .enabled(next.is_some())
                .on_press(move || {
                    if let Some(next) = next {
                        go(next);
                    }
                }),
        )
        .into_element()
}

/// The chip naming the plan in force; opens it.
fn plan_chip(owner: &PlanOwner, mut nav: State<Nav>) -> Element {
    rect()
        .child(
            ui::Chip::new(plan_owner_line(owner))
                .icon(match owner {
                    PlanOwner::Own => IconName::Note,
                    PlanOwner::Professional { .. } => IconName::Users,
                })
                .kind(ui::ChipKind::Neutral)
                .on_press(move || nav.write().push(Route::NutritionPlan)),
        )
        .into_element()
}

/// One of E5's two ways to log: icon, name and what it asks for.
#[derive(Clone, PartialEq)]
struct ModeTile {
    icon: IconName,
    title: String,
    detail: String,
    selected: bool,
    on_press: ui::Action,
}

impl Component for ModeTile {
    fn render(&self) -> impl IntoElement {
        let palette = ui::use_theme().palette;
        let on = self.selected;
        let on_press = self.on_press.clone();
        rect()
            .width(Size::flex(1.))
            .padding(ui::Space::LG)
            .spacing(ui::Space::SM)
            .corner_radius(20.)
            .background(if on {
                palette.surface_raised
            } else {
                palette.surface
            })
            .border(
                Border::new()
                    .fill(if on { palette.ink } else { palette.line })
                    .width(if on { 2. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .on_press(move |_| on_press.call())
            .child(ui::Icon::new(self.icon).size(24.).color(palette.accent))
            .child(ui::Text::new(self.title.clone()).role(ui::TextRole::CardTitle))
            .child(
                ui::Text::new(self.detail.clone())
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
    }
}

/// The two ways to log, as on E5 ("Rápido" / "Detallado"); either opens
/// the meal editor in that mode and keeps it as the default.
#[must_use]
pub fn mode_choice(shell: &Shell, day: Date, nav: State<Nav>) -> Element {
    let current = default_mode(shell);
    let wide = ui::use_width_class() == ui::WidthClass::Expanded;
    let option = |mode: MealMode, icon: IconName, title: &str, detail: &str| {
        let shell = shell.clone();
        ModeTile {
            icon,
            title: common::t(title),
            detail: common::t(detail),
            selected: current == mode,
            on_press: ui::Action::from(move || {
                remember_mode(&shell, mode);
                super::meal::open(nav, new_meal(&shell, day, mode), wide);
            }),
        }
        .into_element()
    };
    let stacked = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    let options = [
        option(
            MealMode::Quick,
            IconName::Bolt,
            "diet-mode-quick",
            "diet-mode-quick-detail",
        ),
        option(
            MealMode::Detailed,
            IconName::Apple,
            "diet-mode-detailed",
            "diet-mode-detailed-detail",
        ),
    ];
    if stacked {
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(options)
            .into_element()
    } else {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(ui::Space::SM)
            .children(options)
            .into_element()
    }
}

/// Keep `mode` as the default way of logging meals (synced preferences).
pub fn remember_mode(shell: &Shell, mode: MealMode) {
    let settings = shell.core().settings();
    let Some(mut preferences) = settings.view().data().map(|view| view.preferences.clone()) else {
        return;
    };
    let wanted = match mode {
        MealMode::Quick => DietMode::Quick,
        MealMode::Detailed => DietMode::Detailed,
    };
    if preferences.diet_mode == wanted {
        return;
    }
    preferences.diet_mode = wanted;
    if let Err(err) = settings.set_preferences(&preferences) {
        log::warn!("the logging mode is not kept: {err}");
    }
}

/// The empty day: what logging is and the two ways to do it.
fn empty_day(shell: &Shell, day: Date, mut nav: State<Nav>) -> Vec<Element> {
    vec![
        ui::Card::new()
            .width(Size::fill())
            .child(ui::Text::new(common::t("diet-empty-title")).role(ui::TextRole::Title2))
            .child(
                ui::Text::new(common::t("diet-empty-body"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .child(mode_choice(shell, day, nav))
            .into_element(),
        ui::Card::new()
            .outlined()
            .width(Size::fill())
            .on_press(move || nav.write().push(Route::NutritionPlan))
            .child(
                ui::EmptyState::new(
                    common::t("diet-no-plan-title"),
                    common::t("diet-no-plan-body"),
                )
                .art(ui::EmptyArt::Icon(IconName::Note))
                .horizontal(),
            )
            .into_element(),
    ]
}

/// The day's meals as a column (phones, tablets, DB4's left card).
fn day_column(
    shell: &Shell,
    view: &DietDayView,
    units: Units,
    nav: State<Nav>,
    wide: bool,
) -> Vec<Element> {
    let mut children = vec![summary_card(units, view.totals, view.targets, wide)];
    match &view.plan {
        Some(plan) if !wide => children.push(plan_chip(&plan.owner, nav)),
        Some(_) => {}
        None => children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Note,
                common::t("diet-no-plan-banner"),
            )
            .action(common::t("diet-no-plan-action"), {
                let mut nav = nav;
                move || nav.write().push(Route::NutritionPlan)
            })
            .into_element(),
        ),
    }
    if view.hidden > 0 {
        children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                t!("diet-hidden", count = i64::from(view.hidden)),
            )
            .into_element(),
        );
    }
    children.extend(meal_rows(view, units));
    let shell = shell.clone();
    let day = view.day;
    children.push(
        ui::Button::secondary(common::t("diet-log-another"))
            .size(ui::ButtonSize::Regular)
            .icon(IconName::Plus)
            .expanded()
            .height(Size::auto())
            .on_press(move || {
                let draft = new_meal(&shell, day, default_mode(&shell));
                super::meal::open(nav, draft, wide);
            })
            .into_element(),
    );
    children.push(
        ui::Text::new(common::t("diet-approximate"))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Subtle)
            .align(TextAlign::Center)
            .width(Size::fill())
            .into_element(),
    );
    children
}

impl Component for DietScreen {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let today = crate::context::today();
        let day = self.0.unwrap_or(today);
        let view = use_data(move |core| core.diet().day_view(day));
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let units = units();
        let read = view.read().clone();
        if wide {
            return super::diet_desk::Desk {
                day,
                today,
                view: read,
                units,
            }
            .into_element();
        }
        let bar = nav_bar(common::t("diet-title"))
            .trailing(
                ui::IconButton::new(IconName::Calendar, common::t("diet-pick-day"))
                    .on_press(move || nav.write().open(Sheet::DietDay(day))),
            )
            .into_element();
        let top = vec![bar, day_switcher(day, today, nav)];
        let mut children = Vec::new();
        match &read {
            Read::Ready(view) => children.extend(day_column(&shell, view, units, nav, false)),
            Read::Empty(_) => children.extend(empty_day(&shell, day, nav)),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        children.push(
            ui::ListGroup::new()
                .row(
                    ui::ListRow::new(common::t("projection-title"))
                        .subtitle(common::t("diet-projection-row"))
                        .leading(ui::Leading::Icon(IconName::Progress))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || nav.write().push(Route::Projection)),
                )
                .into_element(),
        );
        page_with(common::PAGE_WIDTH, top, children)
            .showing(day)
            .into_element()
    }
}

/// Pick the day the diet screen shows (N1's calendar button).
#[derive(Clone, PartialEq)]
pub struct DayPicker(pub Date);

impl Component for DayPicker {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let today = crate::context::today();
        let shown = self.0;
        let picker = crate::format::cldr(today).map(|cldr_today| {
            ui::DatePicker::new(crate::format::cldr(shown), cldr_today)
                .first_day(crate::format::calendar_first_day())
                .max(cldr_today)
                .on_select(move |date: istmo_i18n::Date| {
                    let Some(day) = crate::format::civil(date) else {
                        return;
                    };
                    let mut nav = nav.write();
                    nav.close();
                    nav.replace(Route::Diet((day != today).then_some(day)));
                })
        });
        ui::Sheet::new()
            .title(common::t("diet-pick-day"))
            .on_dismiss(move || nav.write().close())
            .maybe_child(picker)
            .into_element()
    }
}

/// Number of planned meals still to eat on a day view.
#[must_use]
pub fn planned_left(view: &DietDayView) -> usize {
    view.rows
        .iter()
        .filter(|row| matches!(row, MealRow::Planned(_)))
        .count()
}

/// Layout pieces DB4 reuses.
pub(crate) fn column_for_desk(
    shell: &Shell,
    view: &DietDayView,
    units: Units,
    nav: State<Nav>,
) -> Vec<Element> {
    day_column(shell, view, units, nav, true)
}

/// Empty pieces DB4 reuses.
pub(crate) fn empty_for_desk(shell: &Shell, day: Date, nav: State<Nav>) -> Vec<Element> {
    empty_day(shell, day, nav)
}

/// A page of the diet screens at the desk width.
#[must_use]
pub fn desk_page(top: Vec<Element>, children: Vec<Element>) -> Element {
    page_with(common::GRID_WIDTH, top, children).into_element()
}
