# Daily check-in and training availability (availability model v1)

The daily check-in asks how the day feels: energy, mood, stress, soreness
and sleep (quality 1–5 and hours). Myos turns the answers into a training
**capacity** for the day (usual, reduced, low). The weekly analysis reads
capacities so that a week with hard days is not reported as missing
training. Tags as in `volume-ranges.md`: **[evidence]**, **[derived]**,
**[convention]**.

Code: `crates/core/src/wellbeing.rs` (`AvailabilityModel::V1`, code 1) and
`crates/core/src/analysis/engine.rs` (`apply_capacity`). Changing a number
here is a new `AvailabilityModel` version; the analysis rules that read
capacity carry their own version (rule version 2).

## 1. Why self-reported wellness

- Subjective, self-reported measures (mood, perceived stress, recovery,
  soreness, sleep quality) responded to changes in training load more
  consistently than objective markers in a systematic review; the authors
  support their use alone or with objective measures [1] **[evidence]**.
- Hooper and Mackinnon's monitoring recommendations rate sleep, stress,
  fatigue and muscle soreness on short ordinal scales; the "Hooper index"
  in later practice sums them [2] **[convention]** (no validated cut-off
  turns a score into a training decision).
- Adults need 7 or more hours of sleep regularly [3] **[evidence]**.

## 2. Rules (v1)

A **signal** is one of:

| Signal | Rule | Tag |
|---|---|---|
| Low energy | energy 1 or 2 | [convention] |
| Poor sleep | sleep quality 1 or 2 | [convention] |
| Short sleep | under 6 h (one hour under the 7 h consensus [3]) | [derived] |
| High stress | stress 4 or 5 | [convention] |
| Soreness | soreness 4 or 5 | [convention] |
| Low mood | mood 1 | [convention] |
| Cycle symptoms | see `cycle.md` §4 | [convention] |

Capacity: no signal = **usual**; one or two = **reduced**; three or more =
**low**; energy 1 or soreness 5 alone = **low**. Cycle symptoms give their
own capacity and the day takes the lower of the two.

The thresholds are conventions over ordinal scales: the review [1] supports
monitoring these dimensions, not specific cut-offs. They are deliberately
conservative (a single middling answer never lowers capacity).

## 3. What capacity changes in the analysis

Weekly analysis (`volume-ranges.md` rules that read a short week as missed
training: below minimum, strength frequency, health frequency, sessions for
target; version 2 of each):

- Day-equivalents = low days + ½ × reduced days of the evaluated week.
- From **2** day-equivalents: the finding loses one confidence level (and
  with it, usually, the notification) and stores `LowCapacityDays` /
  `ReducedCapacityDays` among its inputs.
- From **4**: the finding is not raised. A week mostly at low capacity is
  not a deficit.
- Excess, spikes, balance and plan rules do not read capacity
  **[convention]**: a hard day does not make more volume fine.

Suggestion inputs store only the day counts, never the reasons: a cycle
symptom behind a low day stays inside the cycle category.

## 4. A lighter session today (day load model v1)

Code: `crates/core/src/day_load.rs` (`DayLoadModel::V1`, code 1).

| What the day says | Share of the sets | How | Tag |
|---|---|---|---|
| Check-in: reduced capacity | 70 % | applied, one press to undo | [convention] |
| Check-in: low capacity | 50 % | applied, one press to undo | [convention] |
| Cycle symptoms, reduced or low (`cycle.md` §4) | 70 % / 50 % | applied when the user turned on training adjustments for the cycle; offered when never asked; ignored when off | [convention] |
| Days 1–3 of a period, or a period expected today, without symptoms | 70 % | only offered, never when adjustments are off | [convention] |

- **A period day alone never changes the session.** A meta-analysis found
  that performance "might be trivially reduced" in the early follicular
  phase, that general guidelines cannot be formed from the evidence, and
  recommends an individual approach [4] **[evidence]**. So the app asks.
- The app does not say that training relieves period pain. The review of
  exercise for period pain rests on low-quality evidence and none of its
  studies used resistance training [5].
- The check-in and the symptoms do not add up: the lower share is used.
  In a week of reduced volume, the lower of the week's and the day's.
- The weights do not change, only the number of sets, with at least one per
  exercise. In the calibration week a lighter day asks for one test
  instead of two.
- The choice for the day is kept on the device for 14 days and is not
  synced. A session shortened by the cycle says "por lo que registraste",
  without naming the cycle, because a phone is often read by others.

## References

1. Saw AE, Main LC, Gastin PB. Monitoring the athlete training response:
   subjective self-reported measures trump commonly used objective
   measures: a systematic review. *Br J Sports Med*. 2016;50(5):281–291.
   doi:10.1136/bjsports-2015-094758
2. Hooper SL, Mackinnon LT. Monitoring overtraining in athletes:
   recommendations. *Sports Med*. 1995;20(5):321–327.
   doi:10.2165/00007256-199520050-00003
3. Watson NF, Badr MS, Belenky G, et al. Recommended amount of sleep for a
   healthy adult: a joint consensus statement of the American Academy of
   Sleep Medicine and Sleep Research Society. *J Clin Sleep Med*.
   2015;11(6):591–592. doi:10.5664/jcsm.4758
4. McNulty KL, et al. *Sports Med*. 2020;50(10):1813–1827.
   doi:10.1007/s40279-020-01319-3
5. Armour M, et al. *Cochrane Database Syst Rev*. 2019;CD004142.pub4.
   doi:10.1002/14651858.CD004142.pub4

[4] and [5] were checked against their Europe PMC abstracts.
