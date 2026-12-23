# Starter routine (generator v2)

On the first day, Hoy offers a starter routine ("Para empezar", Penpot E1)
built from the goal, the level, the training days and kinds the user gave
in onboarding, and the default equipment profile. Code:
`crates/core/src/starter.rs` (`StarterModel::V2`, code 2; V1, without the
stages of §7, is kept for routines already made); the app layer is
`Training::starter`, `Training::create_starter` and
`Training::update_starter`. Tags as in
`volume-ranges.md`: **[evidence]**, **[derived]**, **[convention]**.

The generator is deterministic: the same inputs and the same catalog give
the same routine in any order of the catalog (`tests/starter.rs`). Changing
any number below needs a new `StarterModel` version.

## 1. Training days and split

| Rule | Value | Source | Tag |
|---|---|---|---|
| Strength days a week | the user's days, capped at 3 (beginner), 4 (intermediate), 5 (advanced) | ACSM 2009: 2–3 days/week for novices, 3–4 intermediate, 4–5 advanced [1] | [evidence] |
| Unanswered days | 3 (said so: `assumed_days`) | the novice upper bound [1] | [convention] |
| Each main muscle twice a week from two days on | full body 1–3 days, upper / lower at 4, upper / lower / push / pull / legs at 5 | twice a week beat once for hypertrophy [5]; with weekly volume equal frequency barely matters [4]; ≥ 2 sessions a week [2] | [derived] |
| Which split for how many days | as above | coaching practice; the evidence only says ≥ 2 sessions per muscle | [convention] |

Days the user trains above the cap are left to their other kinds of
training (cardio, sport); the routine never asks for more strength days
than the level suits.

## 2. Exercises

Each day is a list of slots: a muscle and, for compound lifts, a movement
pattern (squat, hinge, horizontal and vertical push and pull, lunge, hip
thrust) plus isolation slots (leg curl, calves, lateral and rear deltoids,
biceps, triceps) and one trunk slot. A full-body day has six slots, the
"6 ejercicios" of Penpot's card; the first weeks have fewer (§7).

- An exercise fits when its kind is trained (strength users also get
  body-weight lifts, calisthenics users only body-weight ones, anyone else
  both), its equipment is in the default profile (no profile = no filter;
  "sin equipo" = body weight only), its level is at most the user's, and
  it is not a jump, conditioning or locomotion exercise.
- **Staples first** [convention]: each slot has an ordered list of common
  lifts (the catalog's most logged exercises, the ones with hand-written
  Spanish steps). The first that fits is taken; otherwise the catalog
  exercise with the slot's pattern that works the muscle most (prime
  mover only), then the one closest to the user's level, with the fewest
  pieces of equipment, then by id (stable).
- **Variety**: a slot that repeats in the week (day C of a three-day full
  body, the second upper day) takes the next choice; one exercise never
  appears twice in a day.
- **Fallback**: a slot whose pattern no fitting exercise has takes any
  exercise with the muscle as prime mover. A slot nothing fits is left out
  and listed in `StarterPlan::missing`; the preview says which. A day with
  no exercise is dropped; no exercise at all is `NothingFits` (the card
  says the equipment has nothing for it).

## 3. Sets

| Rule | Value | Source | Tag |
|---|---|---|---|
| Weekly sets per muscle | the goal's range minimum (beginners) or halfway to the target (intermediate, advanced), range model v2 | `volume-ranges.md` §3; ≥ 10 weekly sets for hypertrophy [2], more sets more growth [6] | [derived] |
| Split over the muscle's slots | by each exercise's share on the muscle (a glute bridge in a hamstring slot counts its share) | the load model's fractional counting (`volume-ranges.md` §1) | [derived] |
| Sets per exercise | 2–4 | at least two sets per exercise [2]; 4 as the ceiling of a first routine | [evidence] / [convention] |
| Never above the upper bound | sets come off the exercise that loads an over-range muscle most until every muscle (secondary shares included) is at or under its upper bound | `volume-ranges.md` §3 | [derived] |

With few days the minimum may not fit at four sets per exercise (one
full-body day a week for an advanced hypertrophy goal): the routine stays
below it and the weekly analysis says so, rather than piling sets into one
session.

## 4. Reps, rest and effort

| Goal | Compound reps · rest | Isolation reps · rest | Source / tag |
|---|---|---|---|
| Any but endurance and health, beginner | 8–12 · 120 s | 8–12 · 90 s | novices 8–12 RM [1] [evidence]; rest within 1–2 min for moderate loads [1] [evidence], longer for compounds [3] [derived] |
| Hypertrophy, recomposition, fat loss | 6–12 · 120 s | 10–15 · 90 s | emphasis on 6–12 RM, 1–2 min rest [1]; 3 min beat 1 min in trained men [3] [evidence]; isolation range [convention] |
| Strength | 3–6 · 180 s | 6–10 · 90 s | heavy loads (1–6 RM) with 3–5 min rest [1], 3 min [3] [evidence]; 3 as the lower end of a first routine [convention] |
| Performance | 4–8 · 150 s | 8–12 · 90 s | between strength and hypertrophy [convention] |
| Endurance | 15–20 · 60 s | 15–20 · 60 s | > 15 reps at 40–60 % 1RM with short rest [1] [evidence] |
| Health | 8–12 · 90 s | 8–12 · 90 s | [1] novice loading [derived] |

Effort: stop 3 reps short of failure as a beginner, 2 otherwise
[convention]; the load model counts sets at 3 or fewer reps in reserve as
hard sets (`volume-ranges.md` §1), so every planned set counts.
Progression: double progression (reps to the top of the range, then load)
[convention].

## 5. Session length (estimate)

40 s of work per set plus its rest, 2 minutes per exercise to reach the
machine and set the weight, plus a 5 minute warm-up, averaged over the days
and rounded to 5 minutes [convention]. Shown with "≈". V1 left out the
set-up time and promised less than a session took.

## 6. Saving it once

The routine is saved as an ordinary routine with a natural-key id (one per
user, the same on every device of the account; `Store::create_starter_routine`,
`docs/db/schema.md` §10). Asking again returns the routine already made,
here or on another device; a starter routine the user deleted is never
offered again.

## 7. The first sessions

A full six-exercise day is too much for somebody who has not been training:
the first people who tried it finished two exercises. The routine therefore
has a stage, worked out from the sessions with sets in the last 56 days:

| Stage | Who | Exercises a day | Sets per exercise | Tag |
|---|---|---|---|---|
| Easing in | a beginner, or anybody in the calibration week, with fewer than 6 sessions | 4 | 2 | [convention] |
| Building up | the same people from the 6th session | 5 | 2–3 | [convention] |
| Usual | everybody else | §2 | §3 | |

- Weekly volume is below the range minimum of §3 during these stages on
  purpose. The weekly analysis still says where each muscle stands.
- **First staples** [convention]: machines, cables and dumbbells come
  before barbells. They are chosen because they need less instruction, not
  because they work better: compared directly, free weights and machines
  gave no different strength, jump or hypertrophy results [8], and 38
  trained men progressed alike with either [7] **[evidence]**.
- The third day of a three-day week repeats the first, so there are fewer
  movements to learn [convention].
- When the saved routine is no longer the one the generator would make now,
  the app **offers** the new version. It never changes a routine by itself,
  and never offers one over a routine the user edited.
- The 6 sessions, the 56 days and the number of exercises are conventions:
  no study found gives a threshold for them.

## References

1. American College of Sports Medicine (Ratamess NA, et al.). American
   College of Sports Medicine position stand. Progression models in
   resistance training for healthy adults. *Med Sci Sports Exerc.*
   2009;41(3):687–708. https://doi.org/10.1249/MSS.0b013e3181915670
2. Currier BS, D'Souza AC, Fiatarone Singh MA, et al. American College of
   Sports Medicine Position Stand. Resistance Training Prescription for
   Muscle Function, Hypertrophy, and Physical Performance in Healthy
   Adults: An Overview of Reviews. *Med Sci Sports Exerc.*
   2026;58(4):851–872. https://doi.org/10.1249/MSS.0000000000003897
3. Schoenfeld BJ, Pope ZK, Benik FM, Hester GM, Sellers J, Nooner JL,
   Schnaiter JA, Bond-Williams KE, Carter AS, Ross CL, Just BL,
   Henselmans M, Krieger JW. Longer Interset Rest Periods Enhance Muscle
   Strength and Hypertrophy in Resistance-Trained Men. *J Strength Cond
   Res.* 2016;30(7):1805–1812. https://doi.org/10.1519/JSC.0000000000001272
4. Schoenfeld BJ, Grgic J, Krieger J. How many times per week should a
   muscle be trained to maximize muscle hypertrophy? A systematic review
   and meta-analysis of studies examining the effects of resistance
   training frequency. *J Sports Sci.* 2019;37(11):1286–1295.
   https://doi.org/10.1080/02640414.2018.1555906
5. Schoenfeld BJ, Ogborn D, Krieger JW. Effects of Resistance Training
   Frequency on Measures of Muscle Hypertrophy: A Systematic Review and
   Meta-Analysis. *Sports Med.* 2016;46(11):1689–1697.
   https://doi.org/10.1007/s40279-016-0543-8
6. Schoenfeld BJ, Ogborn D, Krieger JW. Dose-response relationship between
   weekly resistance training volume and increases in muscle mass: A
   systematic review and meta-analysis. *J Sports Sci.*
   2017;35(11):1073–1082. https://doi.org/10.1080/02640414.2016.1210197
7. Hernández-Belmonte A, et al. *Med Sci Sports Exerc.*
   2023;55(12):2316–2327. https://doi.org/10.1249/mss.0000000000003271
8. Haugen ME, et al. *BMC Sports Sci Med Rehabil.* 2023;15(1):103.
   https://doi.org/10.1186/s13102-023-00713-4

### Verification notes

[1] was checked against the Europe PMC record (abstract: novice 8–12 RM;
1–12 RM for intermediate and advanced with emphasis on heavy loads and
3–5 min rest; 2–3, 3–4 and 4–5 days a week; hypertrophy 6–12 RM, 1–2 min
rest; local muscular endurance 40–60 % 1RM, > 15 reps, short rest). [3]
was checked against PubMed (PMID 26605807, DOI, pages). [2], [4], [5] and
[6] are the verified references of `volume-ranges.md` ([11], [31], [33],
[32] there). [7]
and [8] were checked against their Europe PMC abstracts only.
