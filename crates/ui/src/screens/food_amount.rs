//! How much of a food goes in the meal: its amount in household portions
//! or grams and what that adds up to. The meal changes only when the
//! amount is accepted.

use freya::prelude::*;
use istmo_i18n::t;
use myos_core::diet::{Nutrient, Nutrients};
use myos_uikit::{self as ui, IconName};

use super::common;
use super::meal::{grams_of, kcal_of, number};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::{DraftItem, MealMode, Sheet};
use crate::platform::Haptic;

/// Grams a food without portions steps by.
const GRAM_STEP_MG: u32 = 10_000;
/// Largest amount, milligrams (the store's limit).
const MAX_MG: u32 = 100_000_000;
/// Amounts offered with one press while counting in grams.
const QUICK_GRAMS: [u32; 5] = [50, 100, 150, 200, 250];

/// Grams of one portion when `item` is counted in portions that can be
/// halved.
fn portion_mg(item: &DraftItem) -> Option<u32> {
    item.portion_grams().filter(|grams| *grams > 1)
}

/// Step an item's amount: whole portions, half a portion up to one, 10 g
/// for foods counted in grams.
fn step(item: &mut DraftItem, up: bool) {
    let (step, least) = portion_mg(item).map_or((GRAM_STEP_MG, GRAM_STEP_MG), |portion| {
        let half = portion / 2;
        let below = if up {
            item.grams_mg < portion
        } else {
            item.grams_mg <= portion
        };
        (if below { half } else { portion }, half)
    });
    item.grams_mg = if up {
        item.grams_mg.saturating_add(step).min(MAX_MG)
    } else {
        item.grams_mg.saturating_sub(step).max(least)
    };
}

/// Whether an item's amount is at its smallest step.
fn at_min(item: &DraftItem) -> bool {
    item.grams_mg <= portion_mg(item).map_or(GRAM_STEP_MG, |portion| portion / 2)
}

/// Take a typed amount: portions or grams, as the item is counted. What is
/// not a positive number keeps the amount.
fn take_typed(item: &mut DraftItem, text: &str) {
    let Some(value) = number(text).filter(|value| *value > 0.) else {
        return;
    };
    let unit = f64::from(portion_mg(item).unwrap_or(1_000));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to the store's range"
    )]
    let grams_mg = (value * unit).round().clamp(1_000., f64::from(MAX_MG)) as u32;
    item.grams_mg = grams_mg;
}

/// Count `item` in `portion` (`None`: grams). The amount moves to the
/// nearest half portion, so it reads as a round number.
fn count_in(item: &mut DraftItem, portion: Option<String>) {
    item.portion = portion;
    if let Some(portion) = portion_mg(item) {
        let half = portion / 2;
        let halves = item.grams_mg.saturating_add(half / 2) / half;
        item.grams_mg = halves.max(1).saturating_mul(half).min(MAX_MG);
        // Two halves of an odd weight are one portion, not a milligram less.
        if halves.max(1).is_multiple_of(2) {
            item.grams_mg = (halves / 2).saturating_mul(portion).min(MAX_MG);
        }
    }
}

/// The macros of the amount ("6 g Proteína"), side by side or, at large
/// text, one per line.
fn macros(totals: &Nutrients) -> Element {
    let stacked = super::today::large_text();
    let cells = [
        ("diet-protein", Nutrient::Protein),
        ("diet-carbs", Nutrient::Carbohydrate),
        ("diet-fat", Nutrient::Fat),
    ]
    .into_iter()
    .map(|(id, nutrient)| {
        let grams =
            grams_of(totals, nutrient).map_or_else(|| "\u{2014}".to_owned(), crate::format::grams);
        rect()
            .width(if stacked {
                Size::fill()
            } else {
                Size::flex(1.)
            })
            .child(ui::Text::new(grams).role(ui::TextRole::BodyStrong))
            .child(
                ui::Text::new(common::t(id))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Subtle),
            )
            .into_element()
    });
    rect()
        .width(Size::fill())
        .maybe(!stacked, |row| row.horizontal().content(Content::flex()))
        .spacing(ui::Space::SM)
        .children(cells)
        .into_element()
}

/// The sheet a food opens: a new one is added when accepted, one already
/// in the meal takes the amount. Dismissing changes nothing.
#[derive(Clone, PartialEq)]
pub struct FoodAmountSheet(pub DraftItem);

impl FoodAmountSheet {
    /// The units the food can be counted in.
    fn units(item: &DraftItem, mut state: State<DraftItem>) -> Option<Element> {
        let portions = &item.choice.portions;
        if portions.is_empty() {
            return None;
        }
        let options = portions
            .iter()
            .map(|portion| Some(portion.label.clone()))
            .chain([None]);
        let chips = options.map(|option| {
            ui::Chip::new(
                option
                    .clone()
                    .unwrap_or_else(|| common::t("diet-unit-grams")),
            )
            .selected(item.portion == option)
            .on_press(move || count_in(&mut state.write(), option.clone()))
            .into_element()
        });
        Some(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(chips)
                .into_element(),
        )
    }

    /// The amount, stepped or typed.
    fn stepper(item: &DraftItem, mut state: State<DraftItem>) -> ui::NumberStepper {
        let (value, unit) = match (portion_mg(item), &item.portion) {
            (Some(portion), Some(label)) => (
                crate::format::decimal(f64::from(item.grams_mg) / f64::from(portion)),
                t!(
                    "diet-amount-portion",
                    portion = label.as_str(),
                    grams = crate::format::grams(item.grams_mg / 1_000)
                ),
            ),
            _ => (
                crate::format::integer(i64::from(item.grams_mg / 1_000)),
                "g".to_owned(),
            ),
        };
        ui::NumberStepper::new(common::t("diet-amount"), value, unit)
            .at_min(at_min(item))
            .at_max(item.grams_mg >= MAX_MG)
            .on_decrement(move || step(&mut state.write(), false))
            .on_increment(move || step(&mut state.write(), true))
            .on_typed(move |text: String| take_typed(&mut state.write(), &text))
    }

    /// Common amounts, while counting in grams.
    fn quick(item: &DraftItem, mut state: State<DraftItem>) -> Option<Element> {
        item.portion.is_none().then(|| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(QUICK_GRAMS.into_iter().map(|grams| {
                    ui::Chip::new(crate::format::grams(grams))
                        .selected(item.grams_mg == grams * 1_000)
                        .on_press(move || state.write().grams_mg = grams * 1_000)
                        .into_element()
                }))
                .into_element()
        })
    }

    /// What the amount adds up to.
    fn totals(totals: &Nutrients, energy: String) -> ui::Card {
        ui::Card::new()
            .outlined()
            .width(Size::fill())
            .child(ui::Text::new(energy).role(ui::TextRole::Title2))
            .child(macros(totals))
    }
}

impl Component for FoodAmountSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let initial = self.0.clone();
        let state = use_state(move || initial);
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let item = state.read().clone();
        let food = item.choice.food.clone();
        let in_meal = nav
            .read()
            .meal()
            .is_some_and(|draft| draft.position(&food).is_some());
        let energy_of = |nutrients: &Nutrients| {
            kcal_of(nutrients).map(|kcal| crate::format::energy(units, kcal))
        };
        let per_100 = energy_of(&item.choice.density).map_or_else(
            || common::t("diet-energy-unknown"),
            |energy| t!("diet-per-100", energy = energy),
        );
        let subtitle = match &item.choice.brand {
            Some(brand) => t!("diet-food-brand", detail = per_100, brand = brand.as_str()),
            None => per_100,
        };
        let totals = item.item().totals();
        let energy = energy_of(&totals).unwrap_or_else(|| common::t("diet-energy-unknown"));
        let accept = {
            move || {
                shell.haptic(Haptic::Success);
                let mut nav = nav.write();
                if let Some(draft) = nav.meal_mut() {
                    draft.mode = MealMode::Detailed;
                    draft.put(state.peek().clone());
                }
                nav.close();
            }
        };
        let remove = in_meal.then(|| {
            ui::Button::plain(common::t("diet-remove-food"))
                .icon(IconName::Trash)
                .on_press(move || {
                    let mut nav = nav.write();
                    if let Some(draft) = nav.meal_mut() {
                        draft.remove(&food);
                    }
                    nav.close();
                })
        });
        ui::Sheet::new()
            .title(item.choice.name.clone())
            .subtitle(subtitle)
            .on_dismiss(move || nav.write().close())
            .maybe_child(Self::units(&item, state))
            .child(Self::stepper(&item, state))
            .maybe_child(Self::quick(&item, state))
            .child(Self::totals(&totals, energy))
            .maybe_child(remove)
            .footer(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Button::primary(common::t(if in_meal {
                            "diet-amount-save"
                        } else {
                            "diet-barcode-add"
                        }))
                        .size(ui::ButtonSize::Large)
                        .expanded()
                        .on_press(accept),
                    )
                    .child(
                        ui::Button::ghost(common::t("action-cancel"))
                            .expanded()
                            .on_press(move || nav.write().close()),
                    ),
            )
    }
}

/// Open the amount of `item` over the meal; the food as it is in the meal
/// when it is already there.
pub fn open(nav: &mut crate::nav::Nav, item: DraftItem) {
    let item = nav
        .meal()
        .and_then(|draft| draft.items.get(draft.position(&item.choice.food)?))
        .cloned()
        .unwrap_or(item);
    nav.open(Sheet::FoodAmount(Box::new(item)));
}

#[cfg(test)]
mod tests {
    use myos_app::diet::{FoodChoice, FoodSource};
    use myos_core::diet::{FoodRef, Portion};

    use super::*;

    fn egg() -> DraftItem {
        DraftItem::new(FoodChoice {
            food: FoodRef::OpenFoodFacts("1".into()),
            name: "Egg".into(),
            brand: None,
            density: Nutrients::default(),
            portions: vec![Portion {
                label: "unit".into(),
                grams_mg: 55_001,
            }],
            source: FoodSource::Custom,
        })
    }

    #[test]
    fn portions_step_by_half_up_to_one() {
        let mut item = egg();
        step(&mut item, false);
        assert_eq!(item.grams_mg, 27_501);
        step(&mut item, false);
        assert_eq!(item.grams_mg, 27_500);
        assert!(at_min(&item));
        let mut item = egg();
        step(&mut item, true);
        assert_eq!(item.grams_mg, 110_002);
    }

    #[test]
    fn typed_amounts_follow_the_unit_and_ignore_nonsense() {
        let mut item = egg();
        take_typed(&mut item, "2");
        assert_eq!(item.grams_mg, 110_002);
        for text in ["", "abc", "0", "-3"] {
            take_typed(&mut item, text);
            assert_eq!(item.grams_mg, 110_002, "{text:?} keeps the amount");
        }
        count_in(&mut item, None);
        take_typed(&mut item, "230");
        assert_eq!(item.grams_mg, 230_000);
        take_typed(&mut item, "1e12");
        assert_eq!(item.grams_mg, MAX_MG);
    }

    #[test]
    fn changing_to_portions_lands_on_a_half() {
        let mut item = egg();
        count_in(&mut item, None);
        take_typed(&mut item, "100");
        count_in(&mut item, Some("unit".into()));
        assert_eq!(item.grams_mg, 110_002, "two eggs, exactly");
        count_in(&mut item, None);
        take_typed(&mut item, "10");
        count_in(&mut item, Some("unit".into()));
        assert_eq!(item.grams_mg, 27_500, "never none");
    }
}
