# Menstrual cycle forecast and training capacity (cycle rules v1)

Cycle tracking is shown only to a female profile that turns it on. Myos
forecasts **a window** for the next period and marks each day as usual,
period or period expected. It never predicts ovulation or a fertile
window, never diagnoses, and is not a contraception or fertility tool.
Tags as in `volume-ranges.md`: **[evidence]**, **[derived]**,
**[convention]**.

Code: `crates/core/src/cycle.rs` (`CycleRules::V2`, code 2; v1 = code 1).
Changing a
number here is a new `CycleRules` version; `cycle_status.rule_version`
records which rules produced each shared status.

## 1. What a cycle looks like

- FIGO's normal limits for menstruation: cycle frequency 24–38 days,
  duration up to 8 days, and a variation between the shortest and longest
  cycle of up to 7–9 days [1] **[evidence]**.
- In 612,613 ovulatory cycles from 124,648 app users, mean cycle length was
  29.3 days and only about 13 % of cycles were 28 days long; the
  follicular phase varied much more than the luteal phase [2]
  **[evidence]**. A fixed "28-day cycle" is therefore a poor default; the
  forecast uses the user's own history.

## 2. Which cycles count

- A cycle is the distance between two consecutive period starts; it is
  never stored, only computed.
- Gaps shorter than 15 days or longer than 90 days are not counted
  **[derived]**: well outside FIGO's 24–38 day range [1], they are far more
  often spotting logged as a period or a period that was not logged than a
  real cycle.
- Only cycles whose two starts fall under the **context in force today**
  count (`cycle_context`: contraception, regularity, life stage), so a
  cycle on the pill is never compared with one without it **[derived]**.
- The 12 most recent counted cycles are used **[convention]**: recent
  cycles say more than old ones (cycle length changes with age [2]).

## 3. Forecast (v2)

- **Median** of the counted lengths **[derived]**: robust to a single
  unusual cycle, unlike the mean.
- **Spread** (half-width of the window) = 1.5 × the median absolute
  deviation, rounded up, between 2 and 10 days **[derived]**. The
  deviations are taken from the exact median (half a day with an even
  number of cycles) and only the final value is rounded up: lengths 26, 28,
  31, 33 have median 29.5, MAD 2.5 and spread ⌈3.75⌉ = 4 days. Version 1
  rounded the median (to 30) and the MAD (to 3) first and got 5, a window
  one day wider than its own rule; that is the only change of v2, so the
  shared status of a day changes only where the window edge moved. With fewer
  than 3 cycles the spread is at least 4 days, and at least 5 when the user
  says her cycles are irregular or she is perimenopausal **[convention]**.
- No logged cycle but a typical length declared at setup: the forecast is
  **seeded** from it with a 4-day spread and low confidence.
- Next window = last start + median ± spread. Period length = median of
  logged period lengths, else the declared one, else 5 days
  **[convention]**.
- **Confidence**: low under 3 cycles (and always when seeded or
  irregular), moderate with 3–5, high with 6 or more and a spread of at
  most 3 days **[derived]**.
- **No forecast** (typed reasons): tracking off; nothing logged or
  declared; hormonal contraception (bleeds are withdrawal or breakthrough
  bleeds, not a natural cycle) — the copper IUD is not hormonal;
  pregnancy, postpartum or breastfeeding; menopause or periods marked
  absent.
- A day after the window with no period logged reads as usual with the
  days it is "late"; the UI words it neutrally.

## 4. Training

- Menstrual cycle phase had at most a **trivial** effect on performance in
  a systematic review and meta-analysis (lowest, still trivial, in the
  early follicular phase), with low-quality evidence and large
  between-study variation; the authors recommend an individual approach
  instead of general guidance [3] **[evidence]**. Myos therefore does not
  change ranges or training by phase (`volume-ranges.md`,
  `RangeNote::Cycle`).
- The individual approach: when the user turns on "adjust training",
  **symptoms she reports** set the day's capacity **[convention]**:
  pain 4–5 = low; pain 3 or heavy flow = reduced; otherwise usual. The
  capacity feeds the availability model (`wellbeing.md`).
- `cycle_status` (state + capacity of a day) is the only cycle data a
  professional with limited consent sees; it says nothing about flow,
  symptoms or dates.

## 5. Data for the learned personal pattern

Every input a later per-user model needs is stored from v1 (periods, daily
logs, context series, check-ins, sessions by day), and `derived.db`
`cycle_index` maps each day to its cycle and cycle day, so performance by
cycle day is a join on `day`. No migration is needed to add the pattern.

## References

1. Munro MG, Critchley HOD, Fraser IS; FIGO Menstrual Disorders Committee.
   The two FIGO systems for normal and abnormal uterine bleeding symptoms
   and classification of causes of abnormal uterine bleeding in the
   reproductive years: 2018 revisions. *Int J Gynaecol Obstet*.
   2018;143(3):393–408. doi:10.1002/ijgo.12666
2. Bull JR, Rowland SP, Scherwitzl EB, Scherwitzl R, Danielsson KG,
   Harper J. Real-world menstrual cycle characteristics of more than
   600,000 menstrual cycles. *NPJ Digit Med*. 2019;2:83.
   doi:10.1038/s41746-019-0152-7
3. McNulty KL, Elliott-Sale KJ, Dolan E, et al. The effects of menstrual
   cycle phase on exercise performance in eumenorrheic women: a systematic
   review and meta-analysis. *Sports Med*. 2020;50(10):1813–1827.
   doi:10.1007/s40279-020-01319-3
