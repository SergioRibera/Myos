//! Foods to log: search over the user's foods, saved meals, the catalog and
//! Open Food Facts; recent foods and frequent meals from the log; barcode
//! lookup.

use std::collections::HashMap;

use myos_core::diet::{FoodRef, Meal, MealContent, MealItem, MealSlot, Nutrients, Portion};
use myos_core::nutrition::PlannedFood;
use myos_store::catalog::Product;
use myos_store::{FoodId, RecipeId, Store};

/// Catalog foods shown per search.
const CATALOG_HITS: u32 = 30;
/// Own foods and products shown per search.
const OTHER_HITS: u32 = 10;
/// Recent foods kept.
const RECENT: usize = 12;
/// Frequent meals kept.
const FREQUENT: usize = 5;
/// Shortest and longest barcodes read (EAN-8 to GTIN-14).
const BARCODE_DIGITS: std::ops::RangeInclusive<usize> = 8..=14;
/// Grams of a food added without a portion.
pub(crate) const DEFAULT_GRAMS_MG: u32 = 100_000;

/// Where a food comes from (the attribution a row shows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FoodSource {
    /// The Myos catalog.
    Catalog,
    /// Open Food Facts (`ODbL`), by barcode.
    OpenFoodFacts,
    /// A food the user created.
    Custom,
    /// A meal the user saved (a recipe).
    Saved,
}

/// A food the user can add to a meal, with what it is made of now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoodChoice {
    /// The food.
    pub food: FoodRef,
    /// Name in the app language.
    pub name: String,
    /// Brand, for products and the user's foods.
    pub brand: Option<String>,
    /// Per-100 g nutrients.
    pub density: Nutrients,
    /// Household portions, the first one the default.
    pub portions: Vec<Portion>,
    /// Where it comes from.
    pub source: FoodSource,
}

impl FoodChoice {
    /// The amount it is added with first: its first portion once, else
    /// 100 g.
    #[must_use]
    pub fn default_amount(&self) -> (Option<&Portion>, u32) {
        self.portions
            .first()
            .map_or((None, DEFAULT_GRAMS_MG), |portion| {
                (Some(portion), portion.grams_mg)
            })
    }

    /// The meal item for `grams_mg` of it, entered as `portion` when given.
    #[must_use]
    pub fn item(&self, grams_mg: u32, portion: Option<&str>) -> MealItem {
        MealItem {
            food: self.food.clone(),
            grams_mg,
            name: self.name.clone(),
            brand: self.brand.clone(),
            portion: portion.map(str::to_owned),
            density: self.density.clone(),
        }
    }

    /// The portion named `label`, if the food has it.
    #[must_use]
    pub fn portion(&self, label: &str) -> Option<&Portion> {
        self.portions.iter().find(|portion| portion.label == label)
    }
}

/// A food from the log: how it was last added and how often.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFood {
    /// The food as last logged (its snapshot: works without the catalog).
    pub choice: FoodChoice,
    /// Amount last logged, milligrams.
    pub grams_mg: u32,
    /// Portion it was last entered with.
    pub portion: Option<String>,
    /// Meals it appears in.
    pub uses: u32,
}

/// Where a frequent meal comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrequentSource {
    /// Saved by the user ("Guardar como comida frecuente").
    Saved(RecipeId),
    /// Logged this many times with the same foods.
    Repeated(u32),
}

/// A meal to log again in one tap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrequentMeal {
    /// Its name: the saved name, or the foods in order.
    pub name: String,
    /// Foods with their amounts.
    pub items: Vec<MealItem>,
    /// Energy, when every food knows it.
    pub kcal: Option<u32>,
    /// Saved or repeated.
    pub source: FrequentSource,
}

/// What a barcode is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarcodeLookup {
    /// A food the user created with that barcode.
    Own(FoodChoice),
    /// An Open Food Facts product of the region's file.
    Product(FoodChoice),
    /// Not in the region's file (the user may create the food).
    NotFound,
    /// The region has no products file: only the user's foods are known.
    NoProducts,
    /// Not a product barcode (8 to 14 digits).
    Invalid,
}

fn custom_choice(id: FoodId, food: myos_core::diet::CustomFood) -> FoodChoice {
    FoodChoice {
        food: FoodRef::Custom(id),
        name: food.name,
        brand: food.brand,
        density: food.density,
        portions: food.portions,
        source: FoodSource::Custom,
    }
}

fn product_choice(product: Product) -> FoodChoice {
    FoodChoice {
        food: FoodRef::OpenFoodFacts(product.barcode),
        name: product.name,
        brand: product.brand,
        density: product.density,
        portions: Vec::new(),
        source: FoodSource::OpenFoodFacts,
    }
}

fn recipe_choice(id: RecipeId, recipe: &myos_core::diet::RecipeContent) -> FoodChoice {
    FoodChoice {
        food: FoodRef::Recipe(id),
        name: recipe.name.clone(),
        brand: None,
        density: recipe.density(),
        // The whole dish is its portion.
        portions: vec![Portion {
            label: recipe.name.clone(),
            grams_mg: recipe.yield_mg,
        }],
        source: FoodSource::Saved,
    }
}

/// The food `food` is now; `None` when it is gone or unreadable.
pub(crate) fn resolve(
    store: &Store,
    language: &str,
    food: &FoodRef,
) -> Result<Option<FoodChoice>, myos_store::Error> {
    Ok(match food {
        FoodRef::Catalog(id) => store.catalog_food(*id, language)?.map(|food| FoodChoice {
            food: FoodRef::Catalog(food.id),
            name: food.name,
            brand: None,
            density: food.density,
            portions: food
                .portions
                .into_iter()
                .map(|portion| Portion {
                    label: portion.label,
                    grams_mg: portion.grams_mg,
                })
                .collect(),
            source: FoodSource::Catalog,
        }),
        FoodRef::OpenFoodFacts(barcode) => store.product(barcode)?.map(product_choice),
        FoodRef::Custom(id) => match store.custom_food(*id) {
            Ok(food) => Some(custom_choice(*id, food)),
            Err(myos_store::Error::NotFound(_)) => None,
            Err(other) => return Err(other),
        },
        FoodRef::Recipe(id) => match store.recipe(*id) {
            Ok(recipe) => Some(recipe_choice(*id, &recipe)),
            Err(myos_store::Error::NotFound(_)) => None,
            Err(other) => return Err(other),
        },
    })
}

/// The meal item a planned food becomes, with the nutrients known now (an
/// unknown food keeps its planned name and unknown nutrients).
pub(crate) fn planned_item(
    store: &Store,
    language: &str,
    planned: &PlannedFood,
) -> Result<MealItem, myos_store::Error> {
    Ok(resolve(store, language, &planned.food)?.map_or_else(
        || MealItem {
            food: planned.food.clone(),
            grams_mg: planned.grams_mg,
            name: planned.name.clone(),
            brand: None,
            portion: None,
            density: Nutrients::default(),
        },
        |choice| choice.item(planned.grams_mg, None),
    ))
}

pub(crate) fn search(
    store: &Store,
    language: &str,
    query: &str,
) -> Result<Vec<FoodChoice>, myos_store::Error> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut found: Vec<FoodChoice> = store
        .search_custom_foods(query, OTHER_HITS)?
        .into_iter()
        .map(|(id, food)| custom_choice(id, food))
        .collect();
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    for (id, recipe) in store.recipes()? {
        let name = recipe.name.to_lowercase();
        if words.iter().all(|word| name.contains(word.as_str())) {
            found.push(recipe_choice(id, &recipe));
        }
    }
    for hit in store.search_foods(query, language, CATALOG_HITS)? {
        if let Some(choice) = resolve(store, language, &FoodRef::Catalog(hit.id))? {
            found.push(choice);
        }
    }
    for hit in store.search_products(query, OTHER_HITS)? {
        if let Some(product) = store.product(&hit.id)? {
            found.push(product_choice(product));
        }
    }
    Ok(found)
}

pub(crate) fn recent(meals: &[(myos_core::diet::MealId, Meal)]) -> Vec<RecentFood> {
    let mut seen: HashMap<FoodRef, RecentFood> = HashMap::new();
    let mut newest_first: Vec<&Meal> = meals.iter().map(|(_, meal)| meal).collect();
    newest_first.sort_by_key(|meal| std::cmp::Reverse(meal.eaten_at));
    let mut order = Vec::new();
    for meal in newest_first {
        let MealContent::Detailed(items) = &meal.content else {
            continue;
        };
        for item in items {
            seen.entry(item.food.clone())
                .and_modify(|recent| recent.uses += 1)
                .or_insert_with(|| {
                    order.push(item.food.clone());
                    RecentFood {
                        choice: FoodChoice {
                            food: item.food.clone(),
                            name: item.name.clone(),
                            brand: item.brand.clone(),
                            density: item.density.clone(),
                            portions: Vec::new(),
                            source: match item.food {
                                FoodRef::Catalog(_) => FoodSource::Catalog,
                                FoodRef::OpenFoodFacts(_) => FoodSource::OpenFoodFacts,
                                FoodRef::Custom(_) => FoodSource::Custom,
                                FoodRef::Recipe(_) => FoodSource::Saved,
                            },
                        },
                        grams_mg: item.grams_mg,
                        portion: item.portion.clone(),
                        uses: 1,
                    }
                });
        }
    }
    let mut recent: Vec<(usize, RecentFood)> = order
        .into_iter()
        .enumerate()
        .filter_map(|(at, food)| seen.remove(&food).map(|recent| (at, recent)))
        .collect();
    // Most used first; among equals, the one eaten last.
    recent.sort_by(|(at_a, a), (at_b, b)| b.uses.cmp(&a.uses).then(at_a.cmp(at_b)));
    recent
        .into_iter()
        .map(|(_, recent)| recent)
        .take(RECENT)
        .collect()
}

/// Energy of `items`, when every one knows it.
pub(crate) fn items_kcal(items: &[MealItem]) -> Option<u32> {
    let totals: Vec<Nutrients> = items.iter().map(MealItem::totals).collect();
    Nutrients::sum_known(&totals)
        .get(myos_core::diet::Nutrient::Energy)
        .map(myos_core::diet::kcal)
        .filter(|_| !items.is_empty())
}

fn joined_names(items: &[MealItem]) -> String {
    items
        .iter()
        .map(|item| item.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Same foods with the same amounts, in the same order.
type MealKey = Vec<(FoodRef, u32)>;

pub(crate) fn frequent(
    saved: &[(RecipeId, myos_core::diet::RecipeContent)],
    meals: &[(myos_core::diet::MealId, Meal)],
    slot: Option<MealSlot>,
) -> Vec<FrequentMeal> {
    let mut out: Vec<FrequentMeal> = saved
        .iter()
        .map(|(id, recipe)| FrequentMeal {
            name: recipe.name.clone(),
            kcal: items_kcal(&recipe.items),
            items: recipe.items.clone(),
            source: FrequentSource::Saved(*id),
        })
        .collect();
    let mut groups: Vec<(MealKey, Vec<&Meal>)> = Vec::new();
    for (_, meal) in meals {
        let MealContent::Detailed(items) = &meal.content else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        let key: MealKey = items
            .iter()
            .map(|item| (item.food.clone(), item.grams_mg))
            .collect();
        match groups.iter_mut().find(|(seen, _)| *seen == key) {
            Some((_, group)) => group.push(meal),
            None => groups.push((key, vec![meal])),
        }
    }
    let mut repeated: Vec<(bool, usize, jiff::Timestamp, FrequentMeal)> = groups
        .into_iter()
        .filter(|(_, group)| group.len() >= 2)
        .filter_map(|(_, group)| {
            let latest = group.iter().max_by_key(|meal| meal.eaten_at)?;
            let MealContent::Detailed(items) = &latest.content else {
                return None;
            };
            let in_slot = slot.is_some() && group.iter().any(|meal| meal.slot == slot);
            Some((
                in_slot,
                group.len(),
                latest.eaten_at,
                FrequentMeal {
                    name: joined_names(items),
                    kcal: items_kcal(items),
                    items: items.clone(),
                    source: FrequentSource::Repeated(
                        u32::try_from(group.len()).unwrap_or(u32::MAX),
                    ),
                },
            ))
        })
        .collect();
    repeated.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    out.extend(repeated.into_iter().map(|(_, _, _, meal)| meal));
    out.truncate(FREQUENT);
    out
}

/// A saved meal from `items`: its yield is the sum of the amounts.
pub(crate) fn saved_meal(name: &str, items: &[MealItem]) -> Option<myos_core::diet::RecipeContent> {
    let name = name.trim();
    if name.is_empty() || items.is_empty() {
        return None;
    }
    let yield_mg = items
        .iter()
        .try_fold(0_u32, |sum, item| sum.checked_add(item.grams_mg))?;
    Some(myos_core::diet::RecipeContent {
        name: name.to_owned(),
        yield_mg,
        items: items
            .iter()
            .map(|item| MealItem {
                portion: None,
                ..item.clone()
            })
            .collect(),
    })
}

/// Whether `text` reads as a product barcode.
#[must_use]
pub fn valid_barcode(text: &str) -> bool {
    BARCODE_DIGITS.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// `text` and the other spelling of the same product: a UPC-A (12 digits)
/// is an EAN-13 with a leading zero, and scanners report either.
fn spellings(text: &str) -> Vec<String> {
    let mut spellings = vec![text.to_owned()];
    if text.len() == 12 {
        spellings.push(format!("0{text}"));
    } else if let Some(upc) = text.strip_prefix('0').filter(|_| text.len() == 13) {
        spellings.push(upc.to_owned());
    }
    spellings
}

pub(crate) fn barcode(store: &Store, text: &str) -> Result<BarcodeLookup, myos_store::Error> {
    let text = text.trim();
    if !valid_barcode(text) {
        return Ok(BarcodeLookup::Invalid);
    }
    let spellings = spellings(text);
    for spelling in &spellings {
        if let Some((id, food)) = store.custom_food_by_barcode(spelling)? {
            return Ok(BarcodeLookup::Own(custom_choice(id, food)));
        }
    }
    if store.food_facts_info()?.is_none() {
        return Ok(BarcodeLookup::NoProducts);
    }
    for spelling in &spellings {
        if let Some(product) = store.product(spelling)? {
            return Ok(BarcodeLookup::Product(product_choice(product)));
        }
    }
    Ok(BarcodeLookup::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upc_and_ean_spellings_are_the_same_product() {
        assert_eq!(spellings("012345678905"), ["012345678905", "0012345678905"]);
        assert_eq!(
            spellings("0012345678905"),
            ["0012345678905", "012345678905"]
        );
        assert_eq!(spellings("7790001000017"), ["7790001000017"]);
        assert!(valid_barcode("77900011"));
        assert!(!valid_barcode("7790001a"));
        assert!(!valid_barcode("123456789012345"));
    }
}
