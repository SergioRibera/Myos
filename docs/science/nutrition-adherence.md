# Nutrition plan adherence (v1)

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
  every estimate.
- **Meals.** Each planned meal is *followed* (logged against it with only
  the planned foods), *swapped* (with foods from an allowed swap group),
  *changed* (with other foods, or as a quick log) or *missed*. Logged meals
  not linked to the plan are counted apart. These are descriptions of what
  happened, never judgements.
- Changing the band or the rules is a new version of this document and of
  the type; nothing derived is stored (computed on demand).
