# Calibration tests (calibration model v1)

A calibration phase (two weeks when a user restarts after a break or an
injury, or any phase of kind Calibration the user or a professional adds)
replaces range comparisons with guided tests that find real working loads
(`volume-ranges.md` §4: nothing is compared while calibrating). Tags as in
`volume-ranges.md`.

Code: `crates/core/src/calibration.rs`; use cases in
`crates/app/src/plan.rs` (`calibration_week`, `calibration_test`,
`record_attempt`, `finish_calibration`).

## 1. Which exercises are tested

The first six different exercises of the routine being followed (else the
first routine listed), in the routine's order, that have a strength test:
loaded lifts take the working-load test, bodyweight lifts a reps test.
Cardio and swimming have none. At most two are offered on one day (one on
a lighter day, `wellbeing.md` §4): each test takes several attempts with
rests, before a session that also has to be done. The ones done today stay
in today's list so "1 of 2" does not shift.
**[convention]** — no trial compares batteries; the routine's own lifts
are what the next weeks load.

Without a routine there is nothing to test until the user picks an
exercise from the library.

## 2. The working-load test

The user picks a load they expect to lift for **10 reps stopping 2 short
of failure** (RIR 2) and reports, after each attempt, how many more reps
were left: 0, 1, 2, 3 or "4 or more" (stored as 4).

- Without a known load the first attempt starts light: an empty 20 kg bar,
  10 kg on a machine or cable, 5 kg otherwise **[convention]**. "4 or more"
  then leads up to the working load.
- Reps in reserve are added to the reps done and fed to the same estimated
  one-rep max as records: `1RM = load × (1 + (reps + RIR) / 30)` (Epley
  with RIR, `records.md` §1 [1] [2] [3]); no estimate past 15 reps to
  failure.
- The working load is the load that gives 12 reps to failure under the same
  equation, `1RM / (1 + 12 / 30)`, rounded down to 0.5 kg **[derived]**.
  The 10 reps at RIR 2 target is **[convention]**: a moderate load whose
  reserve can be rated (the RIR scale, `records.md` [3]).
- "4 or more" means the attempt was too easy to read: the next attempt goes
  to the estimate, at least one load step heavier. Predictions of reps left
  are somewhat more accurate close to failure [1], so the result comes from
  the latest attempt rated 0–3 **[derived]**.
- Every attempt is a logged set (so it shows in history and feeds records)
  and a `calibration_result` row with the load (reps for bodyweight), the
  declared reserve and the set it came from: the raw values, never the
  computed load (`docs/db/schema.md` §4.7). The estimate is always labelled
  "≈ estimado".
- A test session started by the screen ends when the user finishes the
  tests, but only if every set in it is a calibration attempt.

## 3. Skipping

"Saltar calibración" ends the phase yesterday (or removes it when it
started today): ranges and findings apply again from today.

## References

1. Halperin I, Malleron T, Har-Nir I, Androulakis-Korakakis P, Wolf M,
   Fisher J, Steele J. Accuracy in Predicting Repetitions to Task Failure
   in Resistance Exercise: A Scoping Review and Exploratory Meta-analysis.
   *Sports Med.* 2022;52(2):377–390.
   https://doi.org/10.1007/s40279-021-01559-x

### Verification notes

[1] checked in Europe PMC (title, authors, journal, issue, pages, the
meta-regression on proximity to failure). The other numbers come from
`records.md`, whose references are verified there.
