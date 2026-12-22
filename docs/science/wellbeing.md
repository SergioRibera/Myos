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
