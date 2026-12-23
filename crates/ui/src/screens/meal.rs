//! Registrar comida (N2, detailed) and Registro rápido (N3, quick).
//!
//! The meal being logged or edited, the barcode sheet (scan or type, Open
//! Food Facts by region), the custom food sheet and the meal time sheet.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::diet::{BarcodeLookup, FoodChoice, FoodSource, FrequentMeal, QuickGuess};
use myos_app::quantity::Units;
use myos_core::diet::{
    CustomFood, Meal, MealContent, Nutrient, Nutrients, Portion, PortionSize, ProteinLevel,
};
use myos_uikit::{self as ui, IconName};

use super::common::{self, nav_bar, page_with};
use super::diet::{SLOTS, energy_text, protein_name, size_name, slot_name};
use crate::context::{Shell, use_data, use_nav, use_shell};
use crate::nav::{DraftItem, MealDraft, MealMode, Nav, Sheet};
use crate::platform::{Haptic, ScanKind, ScanOutcome};

/// The meal editor: a screen of its own on phones and tablets, a card
/// beside the day on desktop (`inline`).
#[derive(Clone, PartialEq)]
pub struct MealEditor {
    /// Drawn inside DB4's card (no back bar).
    pub inline: bool,
}

/// Grams a food without portions steps by.
const GRAM_STEP_MG: u32 = 10_000;
/// Largest amount, milligrams (the store's limit).
const MAX_MG: u32 = 100_000_000;

fn kcal_of(nutrients: &Nutrients) -> Option<u32> {
    nutrients.get(Nutrient::Energy).map(myos_core::diet::kcal)
}

fn grams_of(nutrients: &Nutrients, nutrient: Nutrient) -> Option<u32> {
    nutrients.get(nutrient).map(myos_core::diet::grams)
}

/// "1 unidad · 72 kcal", "100 g · 52 kcal" of a food's default amount.
#[must_use]
pub fn choice_detail(units: Units, choice: &FoodChoice) -> String {
    let (portion, grams_mg) = choice.default_amount();
    let amount = portion.map_or_else(
        || crate::format::grams(grams_mg / 1_000),
        |portion| portion.label.clone(),
    );
    let energy = kcal_of(&choice.density.scaled(grams_mg)).map_or_else(
        || common::t("diet-energy-unknown"),
        |kcal| crate::format::energy(units, kcal),
    );
    let detail = t!("diet-food-detail", amount = amount, energy = energy);
    match (&choice.brand, choice.source) {
        (Some(brand), _) => t!("diet-food-brand", detail = detail, brand = brand.clone()),
        (None, FoodSource::Saved) => t!("diet-food-saved", detail = detail),
        (None, _) => detail,
    }
}

/// The amount of a draft item as shown in its stepper ("2 u.", "150 g").
#[must_use]
pub fn amount_text(item: &DraftItem) -> String {
    match item.portion_grams() {
        Some(portion) if portion > 0 => {
            let count = f64::from(item.grams_mg) / f64::from(portion);
            t!("diet-portions", count = crate::format::decimal(count))
        }
        _ => crate::format::grams(item.grams_mg / 1_000),
    }
}

/// Step an item's amount: whole portions, half a portion up to one, 10 g
/// for foods counted in grams.
fn step(item: &mut DraftItem, up: bool) {
    match item.portion_grams().filter(|grams| *grams > 1) {
        Some(portion) => {
            let half = portion / 2;
            let below = if up {
                item.grams_mg < portion
            } else {
                item.grams_mg <= portion
            };
            let step = if below { half } else { portion };
            item.grams_mg = if up {
                item.grams_mg.saturating_add(step).min(MAX_MG)
            } else {
                item.grams_mg.saturating_sub(step).max(half)
            };
        }
        None => {
            item.grams_mg = if up {
                item.grams_mg.saturating_add(GRAM_STEP_MG).min(MAX_MG)
            } else {
                item.grams_mg.saturating_sub(GRAM_STEP_MG).max(GRAM_STEP_MG)
            };
        }
    }
}

/// Whether an item's amount is at its smallest step.
fn at_min(item: &DraftItem) -> bool {
    item.portion_grams()
        .filter(|grams| *grams > 1)
        .map_or(item.grams_mg <= GRAM_STEP_MG, |portion| {
            item.grams_mg <= portion / 2
        })
}

/// When a meal of `draft` was eaten, as an instant.
fn eaten_at(shell: &Shell, draft: &MealDraft) -> jiff::Timestamp {
    let core = shell.core();
    let offset = jiff::tz::Offset::from_seconds(i32::from(core.offset_min()) * 60)
        .unwrap_or(jiff::tz::Offset::UTC);
    let time = jiff::civil::Time::new(
        i8::try_from(draft.minute / 60).unwrap_or(12),
        i8::try_from(draft.minute % 60).unwrap_or(0),
        0,
        0,
    )
    .unwrap_or_default();
    offset
        .to_timestamp(draft.day.to_datetime(time))
        .unwrap_or_else(|_| core.now())
}

/// Save the draft: log or replace the meal, then leave the editor.
fn save(shell: &Shell, mut nav: State<Nav>) {
    let Some(draft) = nav.read().meal().cloned() else {
        return;
    };
    let content = match draft.mode {
        MealMode::Quick => draft.protein.map(|protein| MealContent::Quick {
            size: draft.size,
            protein,
        }),
        MealMode::Detailed => {
            (!draft.items.is_empty()).then(|| MealContent::Detailed(draft.meal_items()))
        }
    };
    let Some(content) = content else {
        if let Some(draft) = nav.write().meal_mut() {
            draft.show_problems = true;
        }
        shell.haptic(Haptic::Warning);
        return;
    };
    let meal = Meal {
        eaten_at: eaten_at(shell, &draft),
        day: draft.day,
        slot: draft.slot,
        plan_meal: draft.plan_meal,
        content,
        note: None,
    };
    let diet = shell.core().diet();
    let saved = match draft.meal {
        Some(id) => diet.edit_meal(id, &meal),
        None => diet.log_meal(&meal).map(drop),
    };
    match saved {
        Ok(()) => {
            shell.haptic(Haptic::Success);
            nav.write().close_meal();
        }
        Err(err) => {
            log::warn!("cannot save the meal: {err}");
            shell.haptic(Haptic::Warning);
            common::toast(crate::messages::error_text(&err.user_error()));
        }
    }
}

/// Change the draft.
fn edit(mut nav: State<Nav>, change: impl FnOnce(&mut MealDraft)) {
    if let Some(draft) = nav.write().meal_mut() {
        change(draft);
    }
}

/// Log a frequent meal right away, in the draft's slot and time.
fn log_frequent(shell: &Shell, mut nav: State<Nav>, meal: &FrequentMeal) {
    let Some(draft) = nav.read().meal().cloned() else {
        return;
    };
    let logged = Meal {
        eaten_at: eaten_at(shell, &draft),
        day: draft.day,
        slot: draft.slot,
        plan_meal: draft.plan_meal,
        content: MealContent::Detailed(meal.items.clone()),
        note: None,
    };
    match shell.core().diet().log_meal(&logged) {
        Ok(_) => {
            shell.haptic(Haptic::Success);
            nav.write().close_meal();
        }
        Err(err) => {
            log::warn!("cannot log the frequent meal: {err}");
            common::toast(crate::messages::error_text(&err.user_error()));
        }
    }
}

/// A plate size tile (N3): a plate drawn bigger with the size.
#[derive(Clone, PartialEq)]
struct SizeTile {
    size: PortionSize,
    selected: bool,
}

impl Component for SizeTile {
    fn render(&self) -> impl IntoElement {
        let palette = ui::use_theme().palette;
        let nav = use_nav();
        let size = self.size;
        let on = self.selected;
        let plate = match size {
            PortionSize::Small => 32.,
            PortionSize::Medium => 40.,
            PortionSize::Large => 48.,
        };
        rect()
            .width(Size::flex(1.))
            .padding((14., ui::Space::SM, 14., ui::Space::SM))
            .spacing(ui::Space::SM)
            .cross_align(Alignment::Center)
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
            .a11y_role(AccessibilityRole::RadioButton)
            .a11y_focusable(true)
            .a11y_builder(move |node| node.set_toggled(on.into()))
            .on_press(move |_| edit(nav, |draft| draft.size = size))
            .child(
                rect().height(Size::px(48.)).center().child(
                    rect()
                        .width(Size::px(plate))
                        .height(Size::px(plate))
                        .corner_radius(plate / 2.)
                        .border(
                            Border::new()
                                .fill(if on {
                                    palette.accent
                                } else {
                                    palette.ink_subtle
                                })
                                .width(2.)
                                .alignment(BorderAlignment::Inner),
                        ),
                ),
            )
            .child(
                ui::Text::new(size_name(size))
                    .role(ui::TextRole::BodyStrong)
                    .align(TextAlign::Center)
                    .width(Size::fill()),
            )
    }
}

/// N3's estimate of the plate chosen.
fn estimate_text(units: Units, guess: QuickGuess, size: PortionSize) -> (Option<String>, String) {
    match (guess.estimate, guess.plan_kcal) {
        (Some(estimate), _) => (
            Some(energy_text(units, estimate.for_size(size), true)),
            t!(
                "diet-quick-basis-history",
                meals = i64::from(estimate.meals)
            ),
        ),
        (None, Some(kcal)) => (
            Some(energy_text(units, kcal, true)),
            common::t("diet-quick-basis-plan"),
        ),
        (None, None) => (None, common::t("diet-quick-basis-none")),
    }
}

/// N3: plate size, protein and frequent meals.
#[derive(Clone, PartialEq)]
struct QuickSection {
    draft: MealDraft,
}

impl Component for QuickSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let day = self.draft.day;
        let slot = self.draft.slot;
        let guess = use_data(move |core| core.diet().quick_guess(day, slot).ok());
        let frequent = use_data(move |core| core.diet().frequent_meals(slot).unwrap_or_default());
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let draft = &self.draft;
        let stacked = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
        let tiles: Vec<Element> = [PortionSize::Small, PortionSize::Medium, PortionSize::Large]
            .into_iter()
            .map(|size| {
                SizeTile {
                    size,
                    selected: draft.size == size,
                }
                .into_element()
            })
            .collect();
        let tiles = if stacked {
            rect()
                .width(Size::fill())
                .spacing(ui::Space::SM)
                .children(tiles)
        } else {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::SM)
                .children(tiles)
        };
        let (energy, basis) = guess().map_or_else(
            || (None, common::t("diet-quick-basis-none")),
            |guess| estimate_text(units, guess, draft.size),
        );
        let levels = [ProteinLevel::Low, ProteinLevel::Medium, ProteinLevel::High];
        let selected = draft
            .protein
            .and_then(|level| levels.iter().position(|candidate| *candidate == level));
        let protein = ui::ScaleSelector::new(
            common::t("diet-quick-protein"),
            levels
                .iter()
                .map(|level| protein_name(*level).into())
                .collect(),
        )
        .selected(selected)
        .on_select(move |index: usize| {
            if let Some(level) = levels.get(index).copied() {
                edit(nav, |draft| {
                    draft.protein = Some(level);
                    draft.show_problems = false;
                });
            }
        });
        let mut children = vec![
            ui::Text::new(common::t("diet-quick-title"))
                .role(ui::TextRole::Title2)
                .into_element(),
            tiles.into_element(),
            rect()
                .width(Size::fill())
                .spacing(ui::Space::XS)
                .maybe_child(
                    energy.map(|energy| ui::Text::new(energy).role(ui::TextRole::Headline)),
                )
                .child(
                    ui::Text::new(basis)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Subtle),
                )
                .into_element(),
            ui::SectionHeader::new(common::t("diet-quick-protein")).into_element(),
            protein.into_element(),
            ui::Text::new(common::t("diet-quick-tip"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Subtle)
                .into_element(),
        ];
        if draft.show_problems && draft.protein.is_none() {
            children.push(
                ui::Text::new(common::t("diet-quick-needs-protein"))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Excess)
                    .into_element(),
            );
        }
        let frequent = frequent.read().clone();
        if !frequent.is_empty() {
            children.push(ui::SectionHeader::new(common::t("diet-frequent")).into_element());
            let mut list = ui::ListGroup::new();
            for meal in frequent.into_iter().take(3) {
                let shell = shell.clone();
                let energy = meal
                    .kcal
                    .map_or_else(String::new, |kcal| crate::format::energy(units, kcal));
                let title = if energy.is_empty() {
                    meal.name.clone()
                } else {
                    t!(
                        "diet-frequent-line",
                        name = meal.name.as_str(),
                        energy = energy
                    )
                };
                list = list.row(
                    ui::ListRow::new(title)
                        .trailing(ui::Trailing::Element(
                            ui::Icon::new(IconName::Plus).size(22.).into_element(),
                        ))
                        .on_press(move || log_frequent(&shell, nav, &meal)),
                );
            }
            children.push(list.into_element());
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::LG)
            .children(children)
    }
}

/// The amount panel of the item being changed (N2's "Porción" card).
fn portion_panel(item: &DraftItem, index: usize, units: Units, nav: State<Nav>) -> Element {
    let totals = item.item().totals();
    let energy = kcal_of(&totals).map_or_else(
        || common::t("diet-energy-unknown"),
        |kcal| crate::format::energy(units, kcal),
    );
    let macros = t!(
        "diet-macros",
        protein = grams_of(&totals, Nutrient::Protein).map_or_else(
            || "\u{2014}".to_owned(),
            |g| crate::format::integer(i64::from(g))
        ),
        carbs = grams_of(&totals, Nutrient::Carbohydrate).map_or_else(
            || "\u{2014}".to_owned(),
            |g| crate::format::integer(i64::from(g))
        ),
        fat = grams_of(&totals, Nutrient::Fat).map_or_else(
            || "\u{2014}".to_owned(),
            |g| crate::format::integer(i64::from(g))
        )
    );
    let has_portions = !item.choice.portions.is_empty();
    let in_portions = item.portion.is_some();
    let units_switch = has_portions.then(|| {
        let first = item
            .choice
            .portions
            .first()
            .map(|portion| portion.label.clone());
        ui::SegmentedControl::new(
            vec![
                item.choice
                    .portions
                    .first()
                    .map_or_else(String::new, |portion| portion.label.clone())
                    .into(),
                common::t("diet-unit-grams").into(),
            ],
            usize::from(!in_portions),
        )
        .on_select(move |at: usize| {
            let first = first.clone();
            edit(nav, |draft| {
                if let Some(item) = draft.items.get_mut(index) {
                    item.portion = if at == 0 { first } else { None };
                }
            });
        })
    });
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
                        ui::Text::new(item.choice.name.clone()).role(ui::TextRole::CardTitle),
                    ),
                )
                .child(
                    ui::IconButton::new(IconName::Trash, common::t("diet-remove-food"))
                        .on_press(move || edit(nav, |draft| draft.remove(index))),
                ),
        )
        .child(
            ui::Text::new(common::t("diet-portion"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Subtle),
        )
        .maybe_child(units_switch)
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(ui::Space::LG)
                .child(
                    ui::Stepper::new(amount_text(item))
                        .at_min(at_min(item))
                        .on_decrement(move || {
                            edit(nav, |draft| {
                                if let Some(item) = draft.items.get_mut(index) {
                                    step(item, false);
                                }
                            });
                        })
                        .on_increment(move || {
                            edit(nav, |draft| {
                                if let Some(item) = draft.items.get_mut(index) {
                                    step(item, true);
                                }
                            });
                        }),
                )
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .child(ui::Text::new(energy).role(ui::TextRole::Title2))
                        .child(
                            ui::Text::new(macros)
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Subtle),
                        ),
                ),
        )
        .into_element()
}

/// An amount a food is offered with (the last one it was logged with).
#[derive(Clone)]
struct Amount {
    portion: Option<String>,
    grams_mg: u32,
}

/// One food row of the search or recent foods.
fn food_row(
    choice: &FoodChoice,
    in_meal: Option<usize>,
    units: Units,
    nav: State<Nav>,
    amount: Option<Amount>,
) -> Element {
    let added = choice.clone();
    let subtitle = match &amount {
        Some(amount) => {
            let item = DraftItem {
                choice: choice.clone(),
                portion: amount.portion.clone(),
                grams_mg: amount.grams_mg,
            };
            let energy = kcal_of(&item.item().totals()).map_or_else(
                || common::t("diet-energy-unknown"),
                |kcal| crate::format::energy(units, kcal),
            );
            t!(
                "diet-food-detail",
                amount = amount_text(&item),
                energy = energy
            )
        }
        None => choice_detail(units, choice),
    };
    ui::ListRow::new(choice.name.clone())
        .subtitle(subtitle)
        .selected(in_meal.is_some())
        .trailing(ui::Trailing::Check(in_meal.is_some()))
        .on_press(move || {
            let added = added.clone();
            let amount = amount.clone();
            edit(nav, |draft| match in_meal {
                Some(at) if draft.selected == Some(at) => draft.remove(at),
                Some(at) => draft.selected = Some(at),
                None => {
                    draft.add(added);
                    if let (Some(amount), Some(item)) = (amount, draft.items.last_mut()) {
                        item.portion = amount.portion;
                        item.grams_mg = amount.grams_mg;
                    }
                }
            });
        })
        .into_element()
}

/// N2: search, recent foods, the meal's foods and their amounts.
#[derive(Clone, PartialEq)]
struct DetailedSection {
    draft: MealDraft,
    /// Beside the day (DB4): "Guardar" follows the meal's total.
    inline: bool,
}

impl Component for DetailedSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let query = use_state(String::new);
        let results = {
            let shell = shell.clone();
            use_memo(move || {
                let _seen = *crate::context::use_revision().peek();
                let text = query.read().clone();
                shell
                    .core()
                    .diet()
                    .search_foods(&text)
                    .map_err(|error| error.user_error())
            })
        };
        let recent = use_data(|core| core.diet().recent_foods().unwrap_or_default());
        let facts = use_data(|core| core.diet().food_facts().ok().flatten());
        let plan_kcal = {
            let planned = self.draft.plan_meal;
            use_data(move |core| {
                planned.and_then(|planned| {
                    core.diet().plan_view().data().and_then(|plan| {
                        plan.days
                            .iter()
                            .flat_map(|day| &day.meals)
                            .find(|meal| meal.id == planned)
                            .and_then(|meal| meal.kcal)
                    })
                })
            })
        };
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let draft = &self.draft;
        let in_meal = |choice: &FoodChoice| {
            draft
                .items
                .iter()
                .position(|item| item.choice.food == choice.food)
        };
        let scan = shell.platform().can_scan();
        let search = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(ui::SearchField::new(query, common::t("diet-search"))),
            )
            .child(
                ui::IconButton::new(
                    if scan { IconName::Qr } else { IconName::Search },
                    common::t(if scan {
                        "diet-scan"
                    } else {
                        "diet-barcode-type"
                    }),
                )
                .on_press(move || nav.write().open(Sheet::Barcode)),
            );
        let mut children = vec![search.into_element()];
        // Recent foods go after the meal's own foods and amounts.
        let mut later: Vec<Element> = Vec::new();
        let typed = !query.read().trim().is_empty();
        let mut shows_products = draft
            .items
            .iter()
            .any(|item| item.choice.source == FoodSource::OpenFoodFacts);
        if typed {
            match &*results.read() {
                Ok(found) if found.is_empty() => children.push(
                    ui::EmptyState::new(
                        common::t("diet-search-none-title"),
                        common::t("diet-search-none-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Search))
                    .action(
                        common::t("diet-create-food"),
                        Some(IconName::Plus),
                        move || {
                            nav.write().open(Sheet::CustomFood(None));
                        },
                    )
                    .into_element(),
                ),
                Ok(found) => {
                    shows_products |= found
                        .iter()
                        .any(|choice| choice.source == FoodSource::OpenFoodFacts);
                    let mut list = ui::ListGroup::new();
                    for choice in found.iter().take(30) {
                        list = list.row(food_row(choice, in_meal(choice), units, nav, None));
                    }
                    children.push(list.into_element());
                }
                Err(error) => children.push(super::common::failed(error, None)),
            }
        } else {
            if !draft.items.is_empty() {
                children.push(ui::SectionHeader::new(common::t("diet-in-meal")).into_element());
                let mut list = ui::ListGroup::new();
                for (at, item) in draft.items.iter().enumerate() {
                    let detail = amount_text(item);
                    list = list.row(
                        ui::ListRow::new(item.choice.name.clone())
                            .subtitle(detail)
                            .selected(draft.selected == Some(at))
                            .trailing(ui::Trailing::Check(true))
                            .on_press(move || edit(nav, |draft| draft.selected = Some(at))),
                    );
                }
                children.push(list.into_element());
            }
            let recent = recent.read().clone();
            let fresh: Vec<_> = recent
                .iter()
                .filter(|recent| in_meal(&recent.choice).is_none())
                .take(8)
                .collect();
            if fresh.is_empty() && draft.items.is_empty() {
                later.push(
                    ui::Text::new(common::t("diet-search-hint"))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Subtle)
                        .into_element(),
                );
            } else if !fresh.is_empty() {
                later.push(ui::SectionHeader::new(common::t("diet-recent")).into_element());
                let mut list = ui::ListGroup::new();
                for recent in fresh {
                    // Offered with the amount it was last logged with.
                    let amount = Amount {
                        portion: recent.portion.clone(),
                        grams_mg: recent.grams_mg,
                    };
                    list = list.row(food_row(&recent.choice, None, units, nav, Some(amount)));
                }
                later.push(list.into_element());
            }
        }
        if let Some(index) = draft.selected
            && let Some(item) = draft.items.get(index)
        {
            children.push(portion_panel(item, index, units, nav));
        }
        if draft.show_problems && draft.items.is_empty() {
            children.push(
                ui::Text::new(common::t("diet-needs-food"))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Excess)
                    .into_element(),
            );
        }
        if !draft.items.is_empty() {
            let totals = Nutrients::sum_known(
                &draft
                    .items
                    .iter()
                    .map(|item| item.item().totals())
                    .collect::<Vec<_>>(),
            );
            let energy = kcal_of(&totals).map_or_else(
                || common::t("diet-energy-unknown"),
                |kcal| crate::format::energy(units, kcal),
            );
            let total = grams_of(&totals, Nutrient::Protein).map_or_else(
                || energy.clone(),
                |protein| {
                    t!(
                        "diet-meal-total-line",
                        energy = energy.as_str(),
                        protein = crate::format::grams(protein)
                    )
                },
            );
            children.push(
                ui::Card::new()
                    .outlined()
                    .width(Size::fill())
                    .child(
                        ui::Text::new(common::t("diet-this-meal"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Subtle),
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
                                    .child(ui::Text::new(total).role(ui::TextRole::BodyStrong)),
                            )
                            .maybe_child(plan_kcal().map(|kcal| {
                                ui::Tag::new(
                                    ui::Signal::Neutral,
                                    t!(
                                        "diet-plan-kcal",
                                        energy = crate::format::energy(units, kcal)
                                    ),
                                )
                            })),
                    )
                    .into_element(),
            );
            let name = draft
                .title
                .clone()
                .or_else(|| draft.slot.map(slot_name))
                .unwrap_or_else(|| common::t("diet-meal"));
            if self.inline {
                let save_shell = shell.clone();
                children.push(
                    ui::Button::primary(t!("diet-save-slot", meal = name.to_lowercase()))
                        .size(ui::ButtonSize::Medium)
                        .expanded()
                        .height(Size::auto())
                        .on_press(move || save(&save_shell, nav))
                        .into_element(),
                );
            }
            let save_shell = shell;
            let items = draft.meal_items();
            children.push(
                ui::Button::ghost(common::t("diet-save-frequent"))
                    .icon(IconName::Plus)
                    .on_press(
                        move || match save_shell.core().diet().save_meal(&name, &items) {
                            Ok(_) => {
                                save_shell.haptic(Haptic::Success);
                                common::done(common::t("diet-saved-frequent"));
                            }
                            Err(err) => {
                                log::warn!("cannot save the meal as frequent: {err}");
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        },
                    )
                    .into_element(),
            );
        }
        children.extend(later);
        if shows_products {
            children.push(attribution(facts.read().as_ref()));
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
    }
}

/// "Datos de productos: Open Food Facts (`ODbL`)".
fn attribution(facts: Option<&myos_store::catalog::FoodFactsInfo>) -> Element {
    let license = facts
        .and_then(|facts| facts.license.clone())
        .unwrap_or_else(|| "ODbL".to_owned());
    ui::Text::new(t!("diet-off-attribution", license = license))
        .role(ui::TextRole::Detail)
        .tone(ui::Tone::Subtle)
        .into_element()
}

/// The time and slot row ("Merienda · 17:00").
fn when_row(draft: &MealDraft, mut nav: State<Nav>) -> Element {
    let slot = draft.slot.map_or_else(|| common::t("diet-meal"), slot_name);
    ui::Chip::new(t!(
        "diet-when",
        slot = slot,
        time = crate::format::time_of_day(draft.minute)
    ))
    .icon(IconName::Clock)
    .kind(ui::ChipKind::Neutral)
    .on_press(move || nav.write().open(Sheet::MealTime))
    .into_element()
}

impl Component for MealEditor {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let mut confirm_delete = use_state(|| false);
        let draft = nav.read().meal().cloned();
        let Some(draft) = draft else {
            let gone = ui::EmptyState::new(
                common::t("diet-meal-gone-title"),
                common::t("diet-meal-gone-body"),
            )
            .art(ui::EmptyArt::Icon(IconName::Apple))
            .into_element();
            return if self.inline {
                gone
            } else {
                page_with(
                    common::PAGE_WIDTH,
                    vec![nav_bar(common::t("diet-title")).into_element()],
                    vec![gone],
                )
                .into_element()
            };
        };
        let title = draft
            .title
            .clone()
            .or_else(|| draft.slot.map(slot_name))
            .unwrap_or_else(|| common::t("diet-meal"));
        let done = {
            let shell = shell.clone();
            ui::Button::primary(common::t("diet-done"))
                .size(ui::ButtonSize::Medium)
                .on_press(move || save(&shell, nav))
        };
        let mode = ui::SegmentedControl::new(
            vec![
                common::t("diet-mode-quick").into(),
                common::t("diet-mode-detailed").into(),
                common::t("diet-mode-photo").into(),
            ],
            usize::from(draft.mode == MealMode::Detailed),
        )
        // Logging from a photo is shown as coming, never offered.
        .disabled(2)
        .on_select({
            let shell = shell.clone();
            move |index: usize| {
                let mode = if index == 0 {
                    MealMode::Quick
                } else {
                    MealMode::Detailed
                };
                super::diet::remember_mode(&shell, mode);
                edit(nav, |draft| draft.mode = mode);
            }
        });
        let body = match draft.mode {
            MealMode::Quick => rect()
                .width(Size::fill())
                .key(format!("quick-{:?}", draft.slot))
                .child(QuickSection {
                    draft: draft.clone(),
                })
                .into_element(),
            MealMode::Detailed => DetailedSection {
                draft: draft.clone(),
                inline: self.inline,
            }
            .into_element(),
        };
        let delete = draft.meal.map(|id| {
            let shell = shell.clone();
            ui::Dialog::new(
                common::t("diet-delete-title"),
                common::t("diet-delete-body"),
                common::t("diet-delete"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm_delete.set(false);
                match shell.core().diet().delete_meal(id) {
                    Ok(()) => {
                        shell.haptic(Haptic::Success);
                        nav.write().close_meal();
                    }
                    Err(err) => {
                        log::warn!("cannot delete the meal: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || {
                confirm_delete.set(false);
            })
        });
        let trash = draft.meal.map(|_| {
            ui::IconButton::new(IconName::Trash, common::t("diet-delete"))
                .on_press(move || confirm_delete.set(true))
                .into_element()
        });
        let dialog = confirm_delete().then_some(delete).flatten();
        if self.inline {
            // With foods in a detailed meal, "Guardar" already follows the
            // total (DB4).
            let saved_after_total = draft.mode == MealMode::Detailed && !draft.items.is_empty();
            let header = rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(ui::Space::SM)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Text::new(t!("diet-log-slot", meal = title.to_lowercase()))
                            .role(ui::TextRole::Title2),
                    ),
                )
                .maybe_child(trash);
            return rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .child(header)
                .child(when_row(&draft, nav))
                .child(mode)
                .child(body)
                .maybe_child((!saved_after_total).then(|| {
                    ui::Button::primary(t!("diet-save-slot", meal = title.to_lowercase()))
                        .size(ui::ButtonSize::Medium)
                        .expanded()
                        .height(Size::auto())
                        .on_press(move || save(&shell, nav))
                }))
                .maybe_child(dialog)
                .into_element();
        }
        let trailing = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .maybe_child(trash)
            .child(done);
        let bar = ui::NavBar::new(title)
            .back_label(common::t("action-back"))
            .on_back(move || {
                nav.write().back();
            })
            .trailing(trailing)
            .into_element();
        // Back with foods or amounts not saved asks first.
        let discard = nav.read().confirm_meal_discard().then(|| {
            ui::Dialog::new(
                common::t("diet-discard-title"),
                common::t("diet-discard-body"),
                common::t("diet-discard"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Alert)
            .on_confirm(move || nav.write().close_meal())
            .cancel(common::t("diet-keep-logging"), move || {
                nav.write().keep_meal();
            })
        });
        rect()
            .expanded()
            .child(page_with(
                common::PAGE_WIDTH,
                vec![bar, when_row(&draft, nav), mode.into_element()],
                vec![body],
            ))
            .maybe_child(dialog)
            .maybe_child(discard)
            .into_element()
    }
}

/// When the meal was eaten and which meal it was.
#[derive(Clone, PartialEq)]
pub struct MealTimeSheet;

impl Component for MealTimeSheet {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let draft = nav.read().meal().cloned();
        let Some(draft) = draft else {
            return ui::Sheet::new()
                .title(common::t("diet-when-title"))
                .on_dismiss(move || nav.write().close())
                .into_element();
        };
        let minute = draft.minute;
        let time = istmo_i18n::Time::new(
            u8::try_from(minute / 60).unwrap_or(12),
            u8::try_from(minute % 60).unwrap_or(0),
            0,
        )
        .ok();
        let slots = SLOTS.into_iter().map(|slot| {
            ui::Chip::new(slot_name(slot))
                .selected(draft.slot == Some(slot))
                .on_press(move || edit(nav, |draft| draft.slot = Some(slot)))
                .into_element()
        });
        ui::Sheet::new()
            .title(common::t("diet-when-title"))
            .on_dismiss(move || nav.write().close())
            .maybe_child(time.map(|time| {
                ui::TimePicker::new(time).on_change(move |time: istmo_i18n::Time| {
                    edit(nav, |draft| {
                        draft.minute = u16::from(time.hour()) * 60 + u16::from(time.minute());
                    });
                })
            }))
            .child(ui::SectionHeader::new(common::t("diet-which-meal")))
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
                    .spacing(ui::Space::SM)
                    .children(slots),
            )
            .footer(
                ui::Button::primary(common::t("action-done"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .on_press(move || nav.write().close()),
            )
            .into_element()
    }
}

/// Where a barcode lookup stands.
#[derive(Clone, PartialEq)]
enum Scan {
    /// Nothing asked yet.
    Idle,
    /// The camera is open.
    Scanning,
    /// The scanner could not run.
    Refused(ScanOutcome),
    /// A code was looked up.
    Looked(String, BarcodeLookup),
}

/// Scan or type a product barcode (N2): found, not found, no products for
/// the region, camera refused, no scanner.
#[derive(Clone, PartialEq)]
pub struct BarcodeSheet;

impl Component for BarcodeSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let mut state = use_state(|| Scan::Idle);
        let typed = use_state(String::new);
        let mut invalid = use_state(|| false);
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let facts = use_data(|core| core.diet().food_facts().ok().flatten());
        let can_scan = shell.platform().can_scan();
        let lookup = {
            let shell = shell.clone();
            move |code: String| match shell.core().diet().barcode(&code) {
                Ok(BarcodeLookup::Invalid) => {
                    invalid.set(true);
                    shell.haptic(Haptic::Warning);
                }
                Ok(found) => {
                    invalid.set(false);
                    state.set(Scan::Looked(code.trim().to_owned(), found));
                }
                Err(err) => {
                    log::warn!("cannot look up the barcode: {err}");
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        let scan = {
            let shell = shell;
            let lookup = lookup.clone();
            move || {
                state.set(Scan::Scanning);
                let outcome = shell
                    .platform()
                    .scan(ScanKind::Product, &common::t("diet-scan-prompt"));
                let mut lookup = lookup.clone();
                spawn(async move {
                    match outcome.recv_async().await {
                        Ok(ScanOutcome::Code(code)) => lookup(code),
                        Ok(ScanOutcome::Cancelled) => state.set(Scan::Idle),
                        Ok(other) => state.set(Scan::Refused(other)),
                        Err(_) => state.set(Scan::Refused(ScanOutcome::Failed)),
                    }
                });
            }
        };
        let mut children: Vec<Element> = Vec::new();
        if can_scan {
            children.push(
                ui::Button::primary(common::t("diet-scan"))
                    .icon(IconName::Qr)
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .loading(*state.read() == Scan::Scanning)
                    .on_press(scan)
                    .into_element(),
            );
        } else {
            children.push(
                ui::Banner::new(
                    ui::Signal::Neutral,
                    IconName::Info,
                    common::t("diet-scan-unavailable-device"),
                )
                .into_element(),
            );
        }
        let refused = match &*state.read() {
            Scan::Refused(ScanOutcome::PermissionDenied) => Some("diet-scan-denied"),
            Scan::Refused(ScanOutcome::Unavailable) => Some("diet-scan-unavailable"),
            Scan::Refused(_) => Some("diet-scan-failed"),
            Scan::Idle | Scan::Scanning | Scan::Looked(..) => None,
        };
        if let Some(id) = refused {
            children.push(
                ui::Banner::new(ui::Signal::Excess, IconName::Alert, common::t(id)).into_element(),
            );
        }
        let submit = {
            let mut lookup = lookup;
            move || {
                let code = typed.read().clone();
                lookup(code);
            }
        };
        children.push(
            ui::TextField::new(typed)
                .label(common::t("diet-barcode-field"))
                .placeholder(common::t("diet-barcode-hint"))
                .error(invalid().then(|| common::t("diet-barcode-invalid")))
                .on_submit({
                    let mut submit = submit.clone();
                    move |_: String| submit()
                })
                .into_element(),
        );
        children.push(
            ui::Button::secondary(common::t("diet-barcode-look-up"))
                .expanded()
                .on_press(submit)
                .into_element(),
        );
        if let Scan::Looked(code, found) = &*state.read() {
            let code = code.clone();
            match found {
                BarcodeLookup::Product(choice) | BarcodeLookup::Own(choice) => {
                    let added = choice.clone();
                    let product = matches!(found, BarcodeLookup::Product(_));
                    let kcal = kcal_of(&choice.density).map_or_else(
                        || common::t("diet-energy-unknown"),
                        |kcal| t!("diet-per-100", energy = crate::format::energy(units, kcal)),
                    );
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .child(
                                ui::Text::new(common::t(if product {
                                    "diet-barcode-found"
                                } else {
                                    "diet-barcode-own"
                                }))
                                .role(ui::TextRole::Tag)
                                .tone(ui::Tone::Accent),
                            )
                            .child(ui::Text::new(choice.name.clone()).role(ui::TextRole::CardTitle))
                            .maybe_child(choice.brand.clone().map(|brand| {
                                ui::Text::new(brand)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted)
                            }))
                            .child(
                                ui::Text::new(kcal)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Subtle),
                            )
                            .child(
                                ui::Button::primary(common::t("diet-barcode-add"))
                                    .size(ui::ButtonSize::Medium)
                                    .expanded()
                                    .on_press(move || {
                                        let added = added.clone();
                                        let mut nav = nav.write();
                                        if let Some(draft) = nav.meal_mut() {
                                            draft.mode = MealMode::Detailed;
                                            draft.add(added);
                                        }
                                        nav.close();
                                    }),
                            )
                            .maybe_child(product.then(|| attribution(facts.read().as_ref())))
                            .into_element(),
                    );
                }
                BarcodeLookup::NotFound | BarcodeLookup::NoProducts => {
                    let (title, body) = if matches!(found, BarcodeLookup::NotFound) {
                        ("diet-barcode-not-found", "diet-barcode-not-found-body")
                    } else {
                        ("diet-barcode-no-products", "diet-barcode-no-products-body")
                    };
                    children.push(
                        ui::Card::new()
                            .outlined()
                            .width(Size::fill())
                            .child(
                                ui::EmptyState::new(common::t(title), common::t(body))
                                    .art(ui::EmptyArt::Icon(IconName::Search))
                                    .action(
                                        common::t("diet-create-food"),
                                        Some(IconName::Plus),
                                        move || {
                                            nav.write().open(Sheet::CustomFood(Some(code.clone())));
                                        },
                                    ),
                            )
                            .into_element(),
                    );
                }
                BarcodeLookup::Invalid => {}
            }
        }
        ui::Sheet::new()
            .title(common::t(if can_scan {
                "diet-barcode-title"
            } else {
                "diet-barcode-type-title"
            }))
            .subtitle(common::t("diet-barcode-subtitle"))
            // Results and measurements are added below: the sheet opens tall.
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .children(children),
            )
            .into_element()
    }
}

/// A decimal number typed with a comma or a point; `None` when empty or
/// not a number.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return None;
    }
    text.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

/// Create a food (N2: a barcode nobody knows, or a food not in the
/// catalog): name, brand, nutrients per 100 g, one household portion.
#[derive(Clone, PartialEq)]
pub struct CustomFoodSheet(pub Option<String>);

impl Component for CustomFoodSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let name = use_state(String::new);
        let brand = use_state(String::new);
        let initial = self.0.clone().unwrap_or_default();
        let barcode = use_state(move || initial);
        let energy = use_state(String::new);
        let protein = use_state(String::new);
        let carbs = use_state(String::new);
        let fat = use_state(String::new);
        let portion = use_state(String::new);
        let portion_grams = use_state(String::new);
        let mut tried = use_state(|| false);
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let name_missing = tried() && name.read().trim().is_empty();
        let energy_missing = tried() && number(&energy.read()).is_none();
        let barcode_bad = {
            let code = barcode.read().trim().to_owned();
            tried() && !code.is_empty() && !myos_app::diet::valid_barcode(&code)
        };
        let field = |value: State<String>, label: String| {
            ui::TextField::new(value).label(label).into_element()
        };
        let save = move || {
            tried.set(true);
            let name_text = name.read().trim().to_owned();
            let Some(kcal) = number(&energy.read()) else {
                shell.haptic(Haptic::Warning);
                return;
            };
            let code = barcode.read().trim().to_owned();
            if name_text.is_empty() || (!code.is_empty() && !myos_app::diet::valid_barcode(&code)) {
                shell.haptic(Haptic::Warning);
                return;
            }
            // Energy in the user's unit; stored in joules per 100 g.
            let kcal = match units.energy {
                myos_core::profile::EnergyUnit::Kilocalorie => kcal,
                myos_core::profile::EnergyUnit::Kilojoule => kcal / 4.184,
            };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "non-negative and bounded by the field"
            )]
            let joules = (kcal * 4_184.0).round().min(1.0e9) as u64;
            let mut density = Nutrients::default().with(Nutrient::Energy, joules);
            for (value, nutrient) in [
                (protein, Nutrient::Protein),
                (carbs, Nutrient::Carbohydrate),
                (fat, Nutrient::Fat),
            ] {
                if let Some(grams) = number(&value.read()) {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "non-negative and bounded"
                    )]
                    let milligrams = (grams * 1_000.0).round().min(1.0e8) as u64;
                    density = density.with(nutrient, milligrams);
                }
            }
            let portions = match (portion.read().trim(), number(&portion_grams.read())) {
                (label, Some(grams)) if !label.is_empty() && grams > 0.0 => {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "positive and bounded"
                    )]
                    let grams_mg = (grams * 1_000.0).round().min(1.0e8) as u32;
                    vec![Portion {
                        label: label.to_owned(),
                        grams_mg,
                    }]
                }
                _ => Vec::new(),
            };
            let brand_text = brand.read().trim().to_owned();
            let food = CustomFood {
                name: name_text,
                brand: (!brand_text.is_empty()).then_some(brand_text),
                barcode: (!code.is_empty()).then_some(code),
                density,
                portions,
            };
            match shell.core().diet().create_food(&food) {
                Ok(id) => {
                    shell.haptic(Haptic::Success);
                    let choice = FoodChoice {
                        food: myos_core::diet::FoodRef::Custom(id),
                        name: food.name,
                        brand: food.brand,
                        density: food.density,
                        portions: food.portions,
                        source: FoodSource::Custom,
                    };
                    let mut nav = nav.write();
                    if let Some(draft) = nav.meal_mut() {
                        draft.mode = MealMode::Detailed;
                        draft.add(choice);
                    }
                    nav.close();
                }
                Err(err) => {
                    log::warn!("cannot create the food: {err}");
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        let per = |id: &str| t!("diet-food-per-100", nutrient = common::t(id));
        ui::Sheet::new()
            .title(common::t("diet-create-food"))
            .subtitle(common::t("diet-create-food-subtitle"))
            // Results and measurements are added below: the sheet opens tall.
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .child(
                        ui::TextField::new(name)
                            .label(common::t("diet-food-name"))
                            .placeholder(common::t("diet-food-name-hint"))
                            .error(name_missing.then(|| common::t("diet-food-name-missing"))),
                    )
                    .child(field(brand, common::t("diet-food-brand-field")))
                    .child(
                        ui::TextField::new(barcode)
                            .label(common::t("diet-barcode-field"))
                            .error(barcode_bad.then(|| common::t("diet-barcode-invalid"))),
                    )
                    .child(
                        ui::TextField::new(energy)
                            .label(t!(
                                "diet-food-energy-field",
                                unit = crate::format::energy_label(units)
                            ))
                            .placeholder(common::t("diet-food-energy-hint"))
                            .error(energy_missing.then(|| common::t("diet-food-energy-missing"))),
                    )
                    .child(field(protein, per("diet-protein")))
                    .child(field(carbs, per("diet-carbs")))
                    .child(field(fat, per("diet-fat")))
                    .child(field(portion, common::t("diet-food-portion-field")))
                    .child(field(portion_grams, common::t("diet-food-portion-grams"))),
            )
            .footer(
                ui::Button::primary(common::t("diet-create-food-save"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .on_press(save),
            )
            .into_element()
    }
}

/// Open the editor for `draft`: a screen of its own, or the desktop card.
pub fn open(mut nav: State<Nav>, draft: MealDraft, wide: bool) {
    if wide {
        let mut nav = nav.write();
        if !matches!(nav.top(), Some(crate::nav::Route::Diet(_))) {
            nav.open_diet();
        }
        nav.adopt_meal(draft);
    } else {
        nav.write().log_meal(draft);
    }
}
