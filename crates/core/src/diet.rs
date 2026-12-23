//! Meals, foods and nutrients.
//!
//! Nutrient amounts are integers: energy in joules (exact for both kcal and
//! kJ sources), everything else in milligrams. Densities are per 100 g;
//! totals are always `grams × density`, so editing a portion never leaves
//! stale numbers behind.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;

use crate::id::Id;

/// A tracked nutrient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Nutrient {
    /// Energy, joules.
    Energy,
    /// Protein, mg.
    Protein,
    /// Carbohydrates, mg.
    Carbohydrate,
    /// Fat, mg.
    Fat,
    /// Fiber, mg.
    Fiber,
    /// Sugars, mg.
    Sugar,
    /// Saturated fat, mg.
    SaturatedFat,
    /// Sodium, mg.
    Sodium,
}

crate::codes!(Nutrient {
    Energy = 1,
    Protein = 2,
    Carbohydrate = 3,
    Fat = 4,
    Fiber = 5,
    Sugar = 6,
    SaturatedFat = 7,
    Sodium = 8,
});

/// Joules in one thermochemical kilocalorie.
pub const JOULES_PER_KCAL: u64 = 4_184;

/// Nutrient amounts (per 100 g for densities, absolute for totals).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nutrients {
    amounts: BTreeMap<Nutrient, u64>,
}

impl Nutrients {
    /// Set `nutrient` to `amount` (joules for energy, mg otherwise).
    #[must_use]
    pub fn with(mut self, nutrient: Nutrient, amount: u64) -> Self {
        self.amounts.insert(nutrient, amount);
        self
    }

    /// Amount of `nutrient`, if known.
    #[must_use]
    pub fn get(&self, nutrient: Nutrient) -> Option<u64> {
        self.amounts.get(&nutrient).copied()
    }

    /// Every known amount, in nutrient order.
    pub fn iter(&self) -> impl Iterator<Item = (Nutrient, u64)> + '_ {
        self.amounts
            .iter()
            .map(|(nutrient, amount)| (*nutrient, *amount))
    }

    /// Amounts in `grams_mg` milligrams of food with this per-100 g density,
    /// rounded to the nearest unit.
    #[must_use]
    pub fn scaled(&self, grams_mg: u32) -> Self {
        const PER_100_G_MG: u128 = 100_000;
        let amounts = self
            .amounts
            .iter()
            .map(|(nutrient, density)| {
                let total =
                    (u128::from(*density) * u128::from(grams_mg) + PER_100_G_MG / 2) / PER_100_G_MG;
                (*nutrient, u64::try_from(total).unwrap_or(u64::MAX))
            })
            .collect();
        Self { amounts }
    }

    /// Per-100 g density of a total spread over `grams_mg` milligrams of
    /// food (a recipe's cooked yield); empty for a zero yield.
    #[must_use]
    pub fn density_over(&self, grams_mg: u32) -> Self {
        if grams_mg == 0 {
            return Self::default();
        }
        let amounts = self
            .amounts
            .iter()
            .map(|(nutrient, total)| {
                let density = (u128::from(*total) * 100_000 + u128::from(grams_mg) / 2)
                    / u128::from(grams_mg);
                (*nutrient, u64::try_from(density).unwrap_or(u64::MAX))
            })
            .collect();
        Self { amounts }
    }

    /// Sum of `parts` with only the nutrients every part knows: a food
    /// without a fat value does not make the meal's fat lower, it makes it
    /// unknown. No parts: nothing known.
    #[must_use]
    pub fn sum_known<'a>(parts: impl IntoIterator<Item = &'a Self>) -> Self {
        let mut parts = parts.into_iter();
        let Some(first) = parts.next() else {
            return Self::default();
        };
        let mut sum = first.clone();
        for part in parts {
            sum.amounts
                .retain(|nutrient, _| part.amounts.contains_key(nutrient));
            for (nutrient, amount) in &mut sum.amounts {
                *amount = amount.saturating_add(part.amounts.get(nutrient).copied().unwrap_or(0));
            }
        }
        sum
    }

    /// Add `other` into `self`, saturating.
    pub fn add(&mut self, other: &Self) {
        for (nutrient, amount) in &other.amounts {
            let slot = self.amounts.entry(*nutrient).or_default();
            *slot = slot.saturating_add(*amount);
        }
    }
}

/// Where a food comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FoodRef {
    /// Myos catalog food.
    Catalog(Id<Food>),
    /// Open Food Facts product by barcode (separate database).
    OpenFoodFacts(String),
    /// Food the user created.
    Custom(Id<Food>),
    /// Recipe the user created.
    Recipe(Id<Recipe>),
}

/// Marker for food ids.
#[derive(Debug, Clone, Copy)]
pub struct Food(std::convert::Infallible);

/// Marker for recipe ids.
#[derive(Debug, Clone, Copy)]
pub struct Recipe(std::convert::Infallible);

/// One food in a meal, with what it looked like when logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MealItem {
    /// Food eaten.
    pub food: FoodRef,
    /// Amount eaten, milligrams.
    pub grams_mg: u32,
    /// Name at logging time (history survives catalog changes).
    pub name: String,
    /// Brand at logging time.
    pub brand: Option<String>,
    /// Household portion the amount was entered with ("1 unidad"), if any:
    /// the amount is a whole or fractional number of that portion.
    pub portion: Option<String>,
    /// Per-100 g density at logging time.
    pub density: Nutrients,
}

impl MealItem {
    /// Nutrients in the eaten amount.
    #[must_use]
    pub fn totals(&self) -> Nutrients {
        self.density.scaled(self.grams_mg)
    }
}

/// Time-of-day slot of a meal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MealSlot {
    /// Breakfast.
    Breakfast,
    /// Lunch.
    Lunch,
    /// Dinner.
    Dinner,
    /// Snack.
    Snack,
    /// Before training.
    PreWorkout,
    /// After training.
    PostWorkout,
}

crate::codes!(MealSlot {
    Breakfast = 1,
    Lunch = 2,
    Dinner = 3,
    Snack = 4,
    PreWorkout = 5,
    PostWorkout = 6,
});

/// Rough size of a quickly logged meal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortionSize {
    /// Small.
    Small,
    /// Medium.
    Medium,
    /// Large.
    Large,
}

crate::codes!(PortionSize {
    Small = 1,
    Medium = 2,
    Large = 3,
});

/// Rough protein level of a quickly logged meal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProteinLevel {
    /// Little or no protein.
    Low,
    /// Some protein.
    Medium,
    /// Protein-centred.
    High,
}

crate::codes!(ProteinLevel {
    Low = 1,
    Medium = 2,
    High = 3,
});

/// What a meal records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MealContent {
    /// Size and protein only.
    Quick {
        /// Portion size.
        size: PortionSize,
        /// Protein level.
        protein: ProteinLevel,
    },
    /// Foods and amounts.
    Detailed(Vec<MealItem>),
}

/// Identifier of a [`Meal`].
pub type MealId = Id<Meal>;

/// A meal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meal {
    /// When it was eaten.
    pub eaten_at: Timestamp,
    /// Day on the user's clock.
    pub day: Date,
    /// Slot, if the user picked one.
    pub slot: Option<MealSlot>,
    /// Planned meal it was logged against, if any.
    pub plan_meal: Option<crate::nutrition::PlannedMealId>,
    /// What was eaten.
    pub content: MealContent,
    /// Free note.
    pub note: Option<String>,
}

impl Meal {
    /// Nutrients of a detailed meal (each known only when every item knows
    /// it); `None` for quick meals.
    #[must_use]
    pub fn totals(&self) -> Option<Nutrients> {
        match &self.content {
            MealContent::Quick { .. } => None,
            MealContent::Detailed(items) => {
                let totals: Vec<Nutrients> = items.iter().map(MealItem::totals).collect();
                Some(Nutrients::sum_known(&totals))
            }
        }
    }
}

/// A household portion of a food ("1 taza", "1 unidad").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portion {
    /// Label shown to the user.
    pub label: String,
    /// Weight of one portion, milligrams.
    pub grams_mg: u32,
}

/// A food the user created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFood {
    /// Name.
    pub name: String,
    /// Brand.
    pub brand: Option<String>,
    /// Barcode, if the user scanned one.
    pub barcode: Option<String>,
    /// Per-100 g density.
    pub density: Nutrients,
    /// Household portions.
    pub portions: Vec<Portion>,
}

/// A dish the user composes from foods: its density follows from the
/// ingredients and the cooked yield.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeContent {
    /// Name.
    pub name: String,
    /// Weight of the finished dish, milligrams (water lost or gained while
    /// cooking changes the density).
    pub yield_mg: u32,
    /// Ingredients with their snapshots.
    pub items: Vec<MealItem>,
}

impl RecipeContent {
    /// Per-100 g density of the finished dish (a nutrient known only when
    /// every ingredient knows it).
    #[must_use]
    pub fn density(&self) -> Nutrients {
        let totals: Vec<Nutrients> = self.items.iter().map(MealItem::totals).collect();
        Nutrients::sum_known(&totals).density_over(self.yield_mg)
    }
}

/// Energy a quickly logged meal stands for (an estimate, shown as one).
///
/// From the user's own detailed meals of the same slot
/// (`docs/science/nutrition-adherence.md`, "Quick logs"): the lower quartile
/// for a small plate, the median for a normal one, the upper quartile for a
/// large one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickEstimate {
    /// Small plate, kcal.
    pub small_kcal: u32,
    /// Normal plate, kcal.
    pub medium_kcal: u32,
    /// Large plate, kcal.
    pub large_kcal: u32,
    /// Detailed meals it comes from.
    pub meals: u16,
}

impl QuickEstimate {
    /// Detailed meals needed before an estimate is shown.
    pub const MIN_MEALS: usize = 3;

    /// Quartiles of `kcal` (one value per detailed meal, nearest rank);
    /// `None` with fewer than [`Self::MIN_MEALS`].
    #[must_use]
    pub fn from_meals(kcal: &[u32]) -> Option<Self> {
        if kcal.len() < Self::MIN_MEALS {
            return None;
        }
        let mut sorted = kcal.to_vec();
        sorted.sort_unstable();
        let rank = |quarter: usize| {
            // Nearest rank: ceil(p × n), one-based.
            let index = (quarter * sorted.len()).div_ceil(4).saturating_sub(1);
            sorted.get(index).copied().unwrap_or_default()
        };
        Some(Self {
            small_kcal: rank(1),
            medium_kcal: rank(2),
            large_kcal: rank(3),
            meals: u16::try_from(sorted.len()).unwrap_or(u16::MAX),
        })
    }

    /// The estimate for `size`.
    #[must_use]
    pub const fn for_size(self, size: PortionSize) -> u32 {
        match size {
            PortionSize::Small => self.small_kcal,
            PortionSize::Medium => self.medium_kcal,
            PortionSize::Large => self.large_kcal,
        }
    }
}

/// Kilocalories in `joules`, rounded to the nearest one.
#[must_use]
pub fn kcal(joules: u64) -> u32 {
    u32::try_from(joules.saturating_add(JOULES_PER_KCAL / 2) / JOULES_PER_KCAL).unwrap_or(u32::MAX)
}

/// Grams in `milligrams`, rounded to the nearest one.
#[must_use]
pub fn grams(milligrams: u64) -> u32 {
    u32::try_from(milligrams.saturating_add(500) / 1_000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod quick_tests {
    use super::*;

    #[test]
    fn quick_plates_follow_the_quartiles_of_own_meals() {
        assert_eq!(QuickEstimate::from_meals(&[400, 500]), None);
        let estimate = QuickEstimate::from_meals(&[600, 300, 450, 500, 900, 350, 520, 410])
            .expect("eight meals");
        assert_eq!(estimate.small_kcal, 350);
        assert_eq!(estimate.medium_kcal, 450);
        assert_eq!(estimate.large_kcal, 520);
        assert_eq!(estimate.meals, 8);
        assert_eq!(estimate.for_size(PortionSize::Large), 520);
        let three = QuickEstimate::from_meals(&[300, 500, 700]).expect("three meals");
        assert_eq!(
            (three.small_kcal, three.medium_kcal, three.large_kcal),
            (300, 500, 700)
        );
    }

    #[test]
    fn energy_and_mass_round_to_whole_units() {
        assert_eq!(kcal(4_184 * 72 + 2_000), 72);
        assert_eq!(kcal(4_184 * 72 + 2_100), 73);
        assert_eq!(grams(12_499), 12);
        assert_eq!(grams(12_500), 13);
    }
}
