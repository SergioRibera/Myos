# Menstrual cycle forecast, fertile window and training capacity

Cycle tracking is shown only to a female profile that turns it on. Myos
forecasts **a window** for the next period and marks each day as usual,
period or period expected. From rules v3 it also shows an **estimated**
ovulation day and fertile window computed from the calendar alone (§4).
It never diagnoses and is not a contraception or fertility tool: every
estimate is flagged as one and shown with a notice saying so.
Tags as in `volume-ranges.md`: **[evidence]**, **[derived]**,
**[convention]**.

Code: `crates/core/src/cycle.rs` (`CycleRules::V3`, code 3; v2 = code 2,
v1 = code 1; every version stays computable). Changing a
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

## 4. Estimated ovulation and fertile window (v3)

v3 keeps every v2 number (next-period window, day states, capacity) and
adds `Forecast::fertile`.

- **Fertile window.** Conception happened only after intercourse in a
  six-day interval ending on the day of ovulation (221 women, ovulation
  from urinary hormone metabolites) [4] **[evidence]**: the window is the
  five days before ovulation and the day itself.
- **Ovulation.** The luteal phase is far less variable than the follicular
  phase: mean 12.4 days (SD 2.4; 95 % of cycles 7–17) against a follicular
  phase of 16.9 days (SD 5.3) in 612,613 ovulatory cycles [2]
  **[evidence]**. Ovulation is placed a luteal phase before the expected
  next period: **12 days** (the mean, rounded) **[derived]**. The most
  likely day is last start + median − 12; the range is the next-period
  window shifted back 12 days and widened by **2 days** on each side
  (about one SD of the luteal phase, rounded) **[derived]**. Fertile
  window = 5 days before the earliest ovulation day through the latest
  one. Nothing is placed before the first day of the cycle.
- Example: median 29, spread 2 → ovulation on cycle day 18 (range 14–22),
  fertile window cycle days 9–22.
- **Why it is only an estimate.** Even women with regular cycles had at
  least a 10 % chance of being in their fertile window on every day from
  cycle day 6 to 21, and only about 30 % had the whole window inside days
  10–17 [5] **[evidence]**. The window is therefore wide, its confidence
  is never high (high forecast confidence is capped at moderate), and
  `FertileWindow::estimate` is always `true` with the explanation
  `FertileExplanation::CalendarEstimate` (message id
  `cycle-fertile-estimate-notice`): "an estimate from your past cycles,
  not a contraception method". It is never used for training.
- **No estimate** (`NoFertileWindow`, typed): tracking off; nothing logged;
  hormonal contraception (ovulation usually suppressed); pregnancy,
  postpartum or breastfeeding; menopause or periods marked absent;
  irregular cycles — declared irregular, perimenopause, or the shortest
  and longest counted cycle more than **9 days** apart (FIGO's upper limit
  of normal variation, 7–9 days [1]) **[derived]**; fewer than **3**
  logged cycles under the current context, or only a declared length
  (the same threshold as low forecast confidence) **[convention]**; rules
  v1/v2.
- **Who sees it.** The user, on her cycle screen. A professional with a
  *full* cycle grant sees the forecast with it (computed from the shared
  `cycle_*` rows); with a *limited* grant only `cycle_status` (state and
  capacity of a day), which v3 leaves unchanged and which never says
  "fertile". Nothing about it reaches lock-screen notifications.

## 5. Training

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

## 6. Data for the learned personal pattern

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
4. Wilcox AJ, Weinberg CR, Baird DD. Timing of sexual intercourse in
   relation to ovulation — effects on the probability of conception,
   survival of the pregnancy, and sex of the baby. *N Engl J Med*.
   1995;333(23):1517–1521. doi:10.1056/NEJM199512073332301
5. Wilcox AJ, Dunson D, Baird DD. The timing of the "fertile window" in
   the menstrual cycle: day specific estimates from a prospective study.
   *BMJ*. 2000;321(7271):1259–1262. doi:10.1136/bmj.321.7271.1259
