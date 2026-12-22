# Personal records (record model v1)

Myos detects personal records over the raw logged sets. Records are
derived data in `derived.db`: they are recomputed from the sets, so a new
model version (or the 1RM formula) rebuilds them without touching what the
user logged. Tags as in `volume-ranges.md`.

Code: `crates/core/src/records.rs` (`RecordModel::V1`, code 1),
`crates/core/src/strength.rs` (`OneRepMaxFormula::EpleyRirV1`, code 1).

## 1. Estimated one-rep max

`1RM = load × (1 + (reps + RIR) / 30)`; the load itself when reps + RIR = 1;
no estimate past 15 reps to failure or for warm-ups.

- Epley's equation comes from a strength coach's poundage chart [1], not a
  trial. It is one of seven equations LeSuer et al. compared against tested
  1RM in 67 untrained college students: predicted and tested values correlated
  strongly in the bench press, squat and deadlift, and every equation
  underestimated the deadlift [2] **[evidence]**. Estimates from sets far
  from failure are not used: the 15-reps-to-failure cut is
  **[convention]**.
- Reps in reserve are added to the reps done: a set stopped 2 reps short
  of failure counts as a set of `reps + 2` to failure [3] **[derived]**.
  Without an effort rating RIR 0 is assumed (the lower, safer estimate)
  and the record is flagged as estimated.

## 2. What counts as a record (v1)

The product lists: best set (estimated 1RM), most volume in a session, most
reps at a given weight, best cardio marks (pace, distance, time). Kinds and
their codes:

| Kind (code) | Value | Key |
|---|---|---|
| OneRepMax (1) | estimated 1RM, grams | — |
| HeaviestForReps (2) | load, grams | rep count 1–20 |
| MostRepsAtLoad (3) | reps | load in grams |
| SessionVolume (4) | Σ load × reps of the session, gram-reps | — |
| MostReps (5) | reps of a set without external load | — |
| LongestHold (6) | duration of a set without reps, ms | — |
| LongestDistance (7) | meters of one cardio or swimming set | — |
| LongestDuration (8) | ms of one cardio or swimming set | — |
| FastestPace (9) | ms per km (cardio) or per 100 m (swimming), lower is better | distance band |

- Records are kept per exercise and **side** (left, right, both).
- Distance bands (lower bounds; a set belongs to the highest band it
  reaches): cardio 1, 5, 10, 21.097 and 42.195 km; swimming 50, 100, 200,
  400, 800 and 1500 m — the standard race distances **[convention]**.
- Warm-ups never count. Ties are not new records. Session volume is
  evaluated once per session.
- History is walked in training order (day, session start, position):
  every strictly better value is stored as an improvement
  (`record_progress`), the last one per key is the current record
  (`personal_record`). Deleting or editing a set recomputes the chain.

## References

1. Epley B. *Poundage Chart*. Boyd Epley Workout. Lincoln, NE: Body
   Enterprises; 1985.
2. LeSuer DA, McCormick JH, Mayhew JL, Wasserstein RL, Arnold MD. The
   accuracy of prediction equations for estimating 1-RM performance in the
   bench press, squat, and deadlift. *J Strength Cond Res*.
   1997;11(4):211–213.
3. Helms ER, Cronin J, Storey A, Zourdos MC. Application of the
   repetitions in reserve-based rating of perceived exertion scale for
   resistance training. *Strength Cond J*. 2016;38(4):42–49.
   doi:10.1519/SSC.0000000000000218
