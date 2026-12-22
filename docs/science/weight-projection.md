# Body-weight trend and projection (trend model v1)

Myos shows a smoothed body-weight trend, the current rate of change and
where weight is heading toward the user's weight goal, always labelled as
an estimate ("≈ estimado"). It is not medical advice. Tags as in
`volume-ranges.md`.

Code: `crates/core/src/projection.rs` (`TrendModel::EwmaV1`, code 1);
`Store::weight_outlook`, cache `derived.weight_trend`.

## 1. Trend

- Daily weigh-ins fluctuate with water and gut content, so single readings
  say little about the trend. Myos smooths them with an exponentially
  weighted moving average (EWMA), a standard smoother for noisy series [1]:
  `trend = previous + α × (weight − previous)` with **α = 0.1 per day**, the
  value popularised for body weight by Walker's *Hacker's Diet* [2]
  **[convention]**. Several weigh-ins on one day are averaged first.
- Over a gap of `g` days the step is `1 − 0.9^g` **[derived]**: the same
  decay as `g` daily steps without new data, so a long gap lets the trend
  follow the new reading instead of lagging behind it.

## 2. Rate

- Least-squares line through the daily weights of the last **42 days**
  **[convention]**, with a 95 % interval from Student's t on n − 2 degrees
  of freedom (ordinary regression; it ignores day-to-day correlation, so the
  interval is, if anything, too narrow) **[derived]**.
- Needs **8 days** with weigh-ins spanning **14 days** **[convention]**;
  fewer is the typed state `TooFewPoints`. A last weigh-in older than **14
  days** is `Stale`. Confidence: high with ≥ 20 days over ≥ 28 days,
  moderate with ≥ 12 days, low otherwise **[convention]**.

## 3. Projection

- The common "7700 kcal per kg" (3500 kcal per pound) rule predicts a
  steady, linear change; Hall et al. showed it is an error because it
  ignores the body's adaptation to its new weight [3] **[evidence]**.
- Their rule of thumb: every permanent change of energy intake of
  **100 kJ per day** leads to an eventual weight change of about **1 kg**,
  with about **half** of it reached in **one year** and 95 % in about three
  years (adults with overweight) [3] **[evidence]**.
- Myos uses the simplest model with that behaviour **[derived]**: at
  unchanged intake, weight approaches a new steady state exponentially with
  a half-time of one year (time constant τ = 365.25 / ln 2 ≈ 527 days).
  From today's rate `r` (kg/day), weight after `t` days is
  `W(t) = W₀ + r·τ·(1 − e^(−t/τ))`. It starts with today's slope and
  flattens, instead of extending the line forever.
- The band combines the 95 % intervals of the fitted level and the rate.
  Projected points: 4, 8, 12 and 26 weeks ahead.
- This simplification ignores body composition (people with more body fat
  change more slowly and further [3]) and assumes intake stays as it is;
  it is an estimate.

## 4. Goal

Typed outcomes, never errors:

- `Reached`: the fitted weight is within 0.3 kg of the target (below
  normal day-to-day fluctuation) **[convention]**.
- `Stalled`: the rate's interval includes zero.
- `WrongDirection`: weight is moving away from the target.
- `OutOfReach`: at the current pace weight levels off before the target
  (`|target − W₀| ≥ |r|·τ`), or it would take more than 5 years.
- `Eta`: `t = −τ·ln(1 − (target − W₀)/(r·τ))`, with the earliest date from
  the faster end of the rate interval and the latest from the slower end
  (`None` when that end never gets there), and whether the central date is
  on or before the goal's date.

## 5. Energy balance

- Implied change of intake relative to the steady state of today's weight:
  `ΔE = 100 kJ/day/kg × r × τ` (from §3) **[derived]**, shown in kcal per
  day with the rate's interval.
- When at least 7 days in the 42-day window have every meal logged in
  detail (quick logs carry no energy), their mean intake is shown and
  `intake − ΔE` estimates expenditure. A missed snack in the log moves
  this number directly, so it is labelled as an estimate **[convention]**.

## References

1. Hunter JS. The exponentially weighted moving average. *J Qual Technol*.
   1986;18(4):203–210. doi:10.1080/00224065.1986.11979014
2. Walker J. *The Hacker's Diet*. 1991; online edition:
   https://www.fourmilab.ch/hackdiet/ (the trend as an exponentially
   smoothed moving average with 10 % smoothing).
3. Hall KD, Sacks G, Chandramohan D, Chow CC, Wang YC, Gortmaker SL,
   Swinburn BA. Quantification of the effect of energy imbalance on
   bodyweight. *Lancet*. 2011;378(9793):826–837.
   doi:10.1016/S0140-6736(11)60812-X
