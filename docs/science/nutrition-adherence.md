# Nutrition plan adherence (v2)

How a day's logged meals compare with the nutrition plan in force. Tags as
in `volume-ranges.md`. Code: `crates/core/src/nutrition.rs`
(`DayAdherence`), `Store::diet_adherence`.

- **Day type.** A day with a logged training session uses the plan's
  training-day targets, any other day its rest-day targets; a plan with a
  single "any day" type uses it for both **[convention]** (the usual way
  nutritionists write plans with different training-day intake).
- **Targets.** Energy (kcal) and protein, carbohydrate and fat (g) are
  compared only when every meal of the day was logged in detail (quick logs
  carry no amounts). A target is **met within ±10 %** **[convention]**: no
  outcome study sets an adherence band; ±10 % is a common dietetic
  tolerance and sits above the error of food-label energy values and of
  weighing portions, so it does not flag noise. It is shown as "≈" like
  every estimate. A nutrient is known for a meal, a recipe or a day only
  when every food in it gives it (`Nutrients::sum_known`): a food label
  without a fat value makes the day's fat unknown and its fat target is not
  judged. Version 1 summed the foods that had it, so a missing value read
  as zero and the day as far under target.
- **Meals.** Each planned meal is *followed* (logged against it with only
  the planned foods), *swapped* (with foods from an allowed swap group),
  *changed* (with other foods, or as a quick log) or *missed*. Logged meals
  not linked to the plan are counted apart. These are descriptions of what
  happened, never judgements.
- Changing the band or the rules is a new version of this document and of
  the type; nothing derived is stored (computed on demand).

## Quick logs

A quick log records a plate size (small, normal, large) and a protein
level, never amounts. The day still shows an energy figure for it, always
marked "≈" as an estimate. Code: `crates/core/src/diet.rs`
(`QuickEstimate`), `Diet::quick_guess`, `Diet::day_view`.

- **From the user's own meals.** The estimate comes from the user's own
  detailed meals of the same slot in the last 28 days: the lower quartile
  for a small plate, the median for a normal one, the upper quartile for a
  large one (nearest-rank quartiles), once at least three such meals exist
  **[convention]**. No published factor converts a plate size into energy
  for a given person; the user's own logged meals are the closest evidence
  of what "normal" means for them, and quartiles describe their spread
  without assuming a distribution.
- **From the plan.** With fewer than three meals, a nutrition plan that
  has a meal in that slot gives its energy (from its foods as the catalog
  knows them now) for any plate size **[convention]**.
- **Otherwise** the quick log adds no energy and the day's total is still
  marked as an estimate.
- Quick logs never count toward targets (`DayAdherence` above): they carry
  no amounts, and a planned meal logged quickly is *changed*.
- The estimate is computed on demand and never stored; a quick log keeps
  only its size and protein level.
