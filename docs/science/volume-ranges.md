# Weekly volume ranges and analysis rules (range model v2)

Myos compares each muscle's weekly volume with a **reference range** and
turns what it finds (deficits, excess, jumps, imbalances, frequency hints)
into suggestions. This document derives every number the comparison uses
and tags each one:

- **[evidence]**: taken from meta-analyses, trials or position stands.
- **[derived]**: Myos's translation of evidence into a number. A choice,
  not a finding.
- **[convention]**: coaching practice with no outcome trial behind it.

Numbers are version 2 of the range model (`RangeModel::ReferenceV2`,
code 2; §3.6 lists what changed from version 1, code 1) and the rule
versions in §5. Changing one needs a new version, so a stored suggestion
can always be explained with the numbers that produced it.

Code: `crates/core/src/ranges.rs` (ranges, tiers, phases, overrides) and
`crates/core/src/analysis/` (rules). Nothing here is medical advice; no rule
speaks of injury or health risk.

## 1. Unit: set equivalents per week

Volumes are **set equivalents (SE) per week**, counted by the load model
(`docs/science/cardio-load.md`, `crates/core/src/load.rs`): 1 = one hard set
(RIR ≤ 3) with the muscle as prime mover, 0.5 = the muscle as a secondary
mover. That is the "fractional" counting Pelland et al. found most
predictive in their meta-regressions [22]. The ranges assume it; counting a
secondary mover as a full set would make every number below too low.
Cardio and swimming add an estimated part, labelled "≈ estimado".

## 2. What the evidence supports

| Claim | Source | Confidence |
|---|---|---|
| More weekly sets give more hypertrophy, with diminishing returns; no clear ceiling inside studied ranges | [32], [22], [1] | High (direction), moderate (shape) |
| Strength rises with volume but plateaus much faster than hypertrophy | [23], [22], [30] | High |
| Indirect (secondary) sets count, about half | [22] (fractional method fit best) | Moderate |
| With weekly volume equal, frequency barely matters for hypertrophy | [31], [22], [11] | High |
| Frequency helps strength, with diminishing returns | [22], [11] (≥ 2 sessions/week) | Moderate |
| Per-session returns flatten near ~11 fractional sets per muscle (hypertrophy) and ~2 direct sets (strength) | [24] | Moderate: the "point of undetectable outcome superiority", not a harm threshold |
| ≥ 10 sets/week for hypertrophy, ≥ 2 sets per exercise, ≥ 2 sessions/week | [11] | High (consensus of reviews) |
| Health floor: all major muscle groups, ≥ 2 days/week, moderate or greater intensity | [7] | High |
| Maintenance is cheap if intensity is kept | [35] | Moderate (narrative review) |
| Taper: cut volume 41–60 %, keep intensity and frequency, about 2 weeks | [5] | Moderate–high (mostly endurance data) |
| Deload: fewer sets, reps and less proximity to failure; no agreed % | [2], [27] | Low (Delphi and survey) |
| Similar relative hypertrophy and strength gains in women and men | [26], [25] | Moderate–high |
| Menstrual phase: no shown effect on adaptations | [9], [10] | Low–moderate (absence of evidence) |
| Opposing-group volume ratios | none; the H:Q strength ratio is a weak injury predictor [17] | Low: every ratio is [convention] |
| Week-over-week spikes / ACWR predict injury | not supported for causal use [15]; 10 % rule RCT null [6] | Low |
| MEV / MAV / MRV per-muscle numbers | practitioner book [16] | Heuristic only |

The ACSM 2026 position stand [11] found that training experience had
minimal effect on outcomes in the reviews it pooled. The level differences
below are therefore about **tolerance, time and recovery** [convention], not
about beginners needing less stimulus.

## 3. Ranges

Three numbers per muscle and week:

- **min**: below it, progress for the goal is unlikely ("probably below
  what drives progress").
- **target**: middle of the productive range.
- **upper**: above it, extra sets tend to add little while fatigue keeps
  rising. **Not** a danger line: no trial shows harm right above it.

### 3.1 Base table (tier A, SE/week)

| Goal \ Level | Beginner min / target / upper | Intermediate | Advanced |
|---|---|---|---|
| Hypertrophy | 6 / 10 / 16 | 8 / 14 / 22 | 10 / 16 / 26 |
| Strength | 4 / 6 / 12 | 5 / 8 / 14 | 6 / 10 / 16 |
| FatLoss | 6 / 10 / 14 | 8 / 12 / 18 | 10 / 14 / 20 |
| Health | 4 / 6 / 14 | 4 / 6 / 14 | 4 / 6 / 14 |
| Endurance | 2 / 4 / 10 | 3 / 6 / 10 | 4 / 6 / 12 |
| Performance | 4 / 8 / 12 | 6 / 10 / 16 | 6 / 10 / 18 |
| Recomposition (v2) | 6 / 10 / 16 | 8 / 14 / 22 | 10 / 16 / 26 |

Then tier factors (§3.3), the age adjustment (§3.4), an override (§3.5)
and the phase (§4), in that order. Every result is rounded to the nearest
half set, halves up, and kept in order (`min ≤ target ≤ upper`).

### 3.2 Where each row comes from

**Hypertrophy** (confidence moderate). Floor: ACSM 2026 lists "≥ 10
sets/wk (dose-response)" [11] [evidence]; Schoenfeld 2017: each extra weekly
set ≈ +0.37 % muscle growth, 10+ sets trended above < 5 and 5–9 (p = 0.074)
[32]. Intermediate and advanced minimums (8, 10) sit at that floor; the
beginner minimum is 6 because novices grow on less (the 2009 ACSM
progression model used 1–3 sets per exercise for novices [29]) [derived].
Target: Baz-Valle 2022 suggests 12–20 sets/muscle/week as a standard
recommendation (12–20 vs > 20 showed no difference for quadriceps and
biceps) [1]; ACSM 2026, citing Pelland, places a practical plateau around
18–20 weekly sets [11]. Targets 14–16 = middle of 12–20 [derived]. Upper:
returns keep shrinking with no clear ceiling [22]; 5 sets per exercise
(~30+ sets/week for some muscles) grew more than 3 [30]. So the upper bound
is where returns per set become small: 16 / 22 / 26 [derived].

**Strength** (confidence moderate). Medium (5–9) and high (10+) weekly sets
beat low (< 5), small effect [23]; 1, 3 and 5 sets per exercise gave equal
strength gains [30]; strength shows "considerably more pronounced"
diminishing returns and rises with frequency [22] [evidence]. Targets 6–10,
upper 12–16 [derived]. Frequency matters more than volume here (§6).

**FatLoss** (confidence low–moderate). An energy deficit reduces lean-mass
gains (ES −0.57) but not strength gains; ~500 kcal/day abolished lean-mass
gains [20]; retention needs intensity more than volume [35]. Minimum equals
hypertrophy (enough stimulus to keep muscle); target and upper are lower
because recovery in a deficit is usually lower [convention; no
volume-in-deficit trial found].

**Health** (confidence high for the floor). Muscle-strengthening "at
moderate or greater intensity that involve all major muscle groups on 2 or
more days a week" [7]; "at least two sets per exercise", "at least twice
weekly" [11] [evidence]. 2 days × 2 sets = **min 4**, level-independent.
Target 6 gives room; the upper bound 14 is soft [derived].

**Endurance** (confidence low–moderate). Heavy strength training added to
endurance training improves running and cycling economy and performance
[28]; concurrent training did not blunt hypertrophy or maximal strength
[34] [evidence]. Strength-like but lower volume; upper 10–12 to protect the
endurance sessions [convention]. The row applies to the **lower body**; the
upper body and trunk take the Health row [derived].

**Performance** (confidence low). Too sport-dependent for evidence-based
defaults: strength-like targets with a hypertrophy-like upper [convention].
A coach override (§3.5) is the intended path; the range note says sport
training load is not counted here.

**MEV / MAV / MRV** (Israetel et al. [16]) is a useful mental model (min ≈
MEV, target ≈ MAV, upper ≈ an MRV proxy) but its per-muscle numbers are
coaching estimates. Myos does not use them; the tiers encode the same
intuition (small muscles need little direct work) from the evidence that
exists.

### 3.3 Muscle tiers

The volume literature measured mostly quadriceps, elbow flexors and
extensors, pectorals and some back muscles. Others get most of their work
from compound lifts, which fractional counting already credits.

| Tier | Muscles | min / target / upper factor |
|---|---|---|
| A, measured directly | Chest, UpperBack, Quadriceps, Hamstrings, Glutes, Biceps, Triceps | 1.0 / 1.0 / 1.0 |
| B, fed by compounds | FrontDeltoids, LateralDeltoids, RearDeltoids, Trapezius, Calves, Soleus, Abductors, Adductors | 0.5 / 0.7 / 1.0 |
| C, trunk and grip | Abs, Obliques, LowerBack, Forearms | 0.3 / 0.5 / 0.8 (LowerBack upper 0.6) |
| D, optional | Neck | 0 / 0 / tier C upper; never flagged as low |

[derived]: pressing gives the front deltoids 0.5 per set, rows and pulls
give the rear deltoids and trapezius 0.5, squats and lunges credit
adductors and glutes, so tier B usually reaches its reduced minimum with no
direct work. Heavy squats and deadlifts strongly activate the lumbar
erectors [14] and grip comes with every pull; there is no trial on weekly
direct-ab or forearm volume, so tier C minimums are low. The lower back's
upper bound is lower because erector-loading lifts are also the most
systemically fatiguing [convention]. There is no evidence either way on
neck volume for general populations: no gaps are raised. Gastrocnemius
(Calves) and soleus are both tier B.

The lateral (middle) deltoid (`LateralDeltoids`, code 2000, appended) is
tier B like the other two heads [derived]: overhead pressing activates the
medial head as much as the lateral raise does, both far more than bench
pressing or flyes [36], so pressing feeds it the way it feeds the front
head, and lateral raises and upright rows train it directly. Before it
existed lateral raises counted on the front deltoid; the catalog now
credits side raises and upright rows to it (`schema.md` §10, catalog
targets).

### 3.4 Sex and age

**Sex: no adjustment** [evidence]. Relative hypertrophy and lower-body
strength gains are similar; relative upper-body strength gains are larger
in women [26]; relative hypertrophy is the same (+0.69 %, HDI −1.5 to
2.9 %) [25]. **Menstrual cycle: no adjustment**: premature to conclude cycle
phase affects strength performance or adaptations [9]; no phase effect on
muscle protein synthesis [10]. Female profiles get a range note saying so
(`RangeNote::Cycle`); the cycle-tracking screens show how the user feels.

**65 and older** (confidence moderate for floors, low for caps). Largest
strength effects with 2 sessions/week and 2–3 sets per exercise; no clear
volume predictor for morphology [4]; 2–3 sessions/week, multiple sets per
major muscle group [12]; older adults add balance + strength on 3+ days a
week [7]; about twice the maintenance dose [35]. App rule [derived]: from
age 65 (counted by calendar year from the birth year) keep the minimum,
multiply the upper bound by 0.8 (target capped at it), and show the
older-adult note (stay a couple of reps short of failure, balance work on
3+ days). No adjustment for 16–64. Under 16 cannot use the app.

### 3.5 Overrides

A user or a professional may set a range for one muscle, goal and level
(`volume_range_override`, with `set_by_user_id`: none = the user, else the
professional's account). An override **replaces** the reference range for
that goal and level (no tier or age factor); phases still scale it. Its
findings say who set it (`InputKey::RangeSource`); a professional's
minimum counts as [derived, moderate], a user's as [derived, low].

### 3.6 Recomposition (range model v2)

Version 2 adds the goal **Recomposition** (`Goal::Recomposition`, code 7:
losing fat and building muscle at the same time). Every number of version
1 is unchanged; version 1 predates the goal, so no finding was ever
produced for it with version 1 (the code reads it the way version 2 does,
which keeps the match total without changing any stored result).

**Volume: the Hypertrophy rows** [derived], confidence low (tier A minimums
count as derived/low, like FatLoss). No study we found gives weekly
set-volume ranges of its own for recomposition. Recomposition happens in
trained people too, driven by progressive, hypertrophy-oriented resistance
training with a high protein intake and a modest energy deficit [37]; an
energy deficit shrinks lean-mass gains from resistance training but not
strength gains, and deficits of about 500 kcal/day or more prevented
lean-mass gains in the meta-regression [20]. The deficit therefore limits
the gain, not the training that drives it: Myos keeps the hypertrophy
stimulus (same min / target / upper, same tiers, same phases) and lowers
the confidence because the deficit makes the outcome less certain. FatLoss
keeps its own lower target and upper (§3.2), which aim at keeping muscle
rather than gaining it. The range note `RangeNote::Recomposition` (16)
says so next to the range, and `SessionsForTarget` (§5) applies to
Recomposition as to Hypertrophy (same targets).

**Energy and protein guidance** (`crates/core/src/guidance.rs`,
`GuidanceModel::V1`, code 1), shown with the goal in onboarding (O2) and in
the "¿por qué?" sheet of its suggestions, always as estimates and never as
a nutrition plan:

| Number | Value | Source | Tag |
|---|---|---|---|
| Largest daily deficit | 500 kcal | ~500 kcal/day prevented lean-mass gains [20] | [derived] (upper bound) |
| Fastest weekly loss | 0.5 % of body weight | 0.5–1 %/week to maximise muscle retention [39]; the slow end, because the goal is also to gain | [derived] |
| Protein floor | 1.6 g/kg/day | breakpoint 1.62 g/kg/day for fat-free-mass gains [40] | [evidence] |
| Higher protein in a deficit | 2.4 g/kg/day | 2.4 vs 1.2 g/kg/day in a ~40 % deficit: lean mass gained and more fat lost [38]; 2.3–3.1 g/kg of lean mass [39] | [evidence] (one trial) |

Basis derived, confidence moderate. Guidance only exists for
Recomposition in version 1; other goals show none.

## 4. Phases

The phase in force for a week is the phase covering most of its days (the
later one on a tie). A day takes:

1. the plan phase covering it (the latest to start when several do);
2. otherwise a **taper** when a high-priority event is at most 14 days
   ahead, or a medium-priority one at most 7 (event day included):
   about two weeks is the best taper length [5] [evidence for high; the 7
   days for medium are a convention]. Low-priority events are trained
   through;
3. otherwise **maintenance** on the days of a trip (an event of kind
   Travel, which may last several days and is never tapered for)
   [convention: minimum volume while away, see the maintenance floor];
4. otherwise ordinary training (accumulation).

| Phase | min | target | upper | Findings | Basis |
|---|---|---|---|---|---|
| Calibration | — | — | — | none: ranges shown greyed, "learning your baseline" | product decision: test weeks are not representative |
| Accumulation | 1.0 | 1.0 | 1.0 | all | — |
| Intensification | 0.70 | 0.75 | 0.85 | all except tier B/C minimums | [derived] from strength's steep diminishing returns [22], [23] |
| Deload | 0 | 0.5 | 0.6 | only "above the deload upper" | [2]: cut sets, reps, proximity to failure, no agreed %; [27]: ~6.4 days every ~5.6 weeks, frequency kept; 50 % is [convention]; a full week off reduced lower-body strength gains vs continuing [8], so a reduced week is preferred |
| Taper | 0 | 0.5 | 0.6 | "above the taper upper" and "loads dropped" | [5]: volume −41–60 %, intensity and frequency kept |
| Maintenance | floor | floor | 1.0 | minimum (floor) and health frequency only | [35] |

**Proposals.** `propose_phases_with(start, event, taper_days)` builds
blocks of four accumulation weeks and one deload week, two
intensification weeks before a high-priority event, and a taper of the
event's window (14 days high, 7 medium, none low). The user may adjust the
taper from 0 to 21 days: two weeks is what the evidence favours [5], the
three-week cap is [convention]. A trip gets a maintenance phase over its
days. A proposal starts today, or the day after the plan phases already
running past today that start before the event, so it never overlaps
them. In a deload or taper week a routine day's sets are the item's sets
times the phase's volume share, rounded, at least one (4 → 2, 3 → 2)
[derived from the factors above].

A plan phase's own volume multiplier (`plan_phase.volume_mult_bp`) applies
on top of the kind's factors; neutral (100 %) by default. The 0.85 → 1.15
ramp across an accumulation block some coaches use [16] is not applied: no
trial shows it beats flat volume.

**Maintenance floor** [derived]: young adults kept strength and size up to
32 weeks with 1 session/week and 1 set per exercise at the same relative
load; older adults may need 2 sessions and 2–3 sets [35]. Floor =
`max(2 × tier min factor, 0.33 × accumulation target)`, with 4 instead of 2
from age 65; tier D has none. It is both the minimum and the target; the
upper bound stays the accumulation one.

## 5. Findings

Every finding carries: rule id and version, kind (deficit, excess, spike,
imbalance, frequency, intensity, deload), subject (muscle, pair, exercise or
week), basis and confidence, whether estimated volume drives it, whether it
may notify, a severity band, an explanation template with its parameters,
and every number that produced it (`analysis::Input`, keys pinned in
`InputKey`).

### 5.1 Ranges (evaluated week)

| Rule | Fires when | Basis / confidence |
|---|---|---|
| `VolumeBelowMin` (1) | the week has **ended** and volume < min; never tier D; skipped in calibration, deload, taper and, for tiers B and C, intensification | tier A: Health evidence/high, Hypertrophy and Strength evidence/moderate, FatLoss, Endurance and Recomposition derived/low, Performance convention/low; tiers B and C derived/low |
| `VolumeAboveUpper` (2) | upper < volume (band 1 above 1.25 × upper) | derived/moderate, never notifies |
| `VolumeWellAboveUpper` (3) | above 1.25 × upper this week and the week before (each against its own range) | derived/low, never notifies |
| `PhaseVolumeAbove` (4) | deload or taper and volume > the phase's upper | deload convention/low; taper evidence/moderate [5] |
| `VolumeSpike` (5) | volume > 1.5 × mean of the previous active weeks (≥ 2 of the 4), > upper, and that mean ≥ min; not in the first week after a deload or taper | derived/low, never notifies |

Deficits wait for the week to end: a week in progress is always short.
Excess can show any time, since it only grows. The three-level excess
reading (above upper; above 1.25 × upper twice; above a reduced phase's
upper) follows the view that more volume does not hurt hypertrophy within
studied ranges [22], [30]: its cost is time and fatigue, so the wording is
about efficiency ("extra sets tend to add little"), never about danger.

Spikes [derived, low]: rapid load increases were proposed to cause
soft-tissue injuries [13], but using the acute:chronic ratio to manage
injury risk is not supported [15]; a graded 10 % rule did not reduce
injuries in 532 novice runners (20.8 % vs 20.3 %) [6]; a > 30 % weekly
distance increase was associated with more distance-related injuries in an
exploratory cohort (HR 1.59, 95 % CI 0.96–2.66) [21]. All running and team
sport data, not per-muscle sets. Myos shows no ratio and says "big jump
compared with your recent weeks", never "injury risk". Weeks with no logged
training are left out of the mean.

### 5.2 Balance (four weeks: the evaluated week and three before)

All [convention, low]; never notify; skipped in calibration, deload, taper
and maintenance; need training in at least 3 of the 4 weeks; fire only when
both sides have volume and at least one reaches four weekly minimums.

| Rule | Compares | Fires when | Basis |
|---|---|---|---|
| `BalanceHorizontalPushPull` (6) | UpperBack vs Chest | UpperBack < 0.67 × Chest | "pull at least as much as you push"; recreational lifters show altered shoulder ratios and mobility [18]; up to 36 % of documented RT injuries are at the shoulder [19] |
| `BalanceDeltoids` (7) | RearDeltoids vs FrontDeltoids | Rear < 0.5 × Front | pressing credits the front heavily; 0.5 absorbs it |
| `BalanceVerticalPushPull` (8) | vertical pull vs vertical push **sets** (movement patterns) | pull < 0.67 × push, push ≥ 4 sets | not computable from muscle totals: counted from exercises tagged `VerticalPush` / `VerticalPull` |
| `BalanceQuadsHamstrings` (9) | Hamstrings vs Quadriceps | Hamstrings < 0.5 × Quadriceps | the H:Q torque ratio has limited value predicting ACL or hamstring injury [17]; the classic 0.6 is a strength ratio, not a volume ratio; 0.5 is a deliberately loose band [derived] |
| `BalanceTrunk` (10) | Abs + Obliques vs LowerBack | one side 0 while the other reaches four weekly minimums | no evidence; squats and deadlifts load both [14] |

### Push / pull / legs (display only)

D1's weekly chart groups muscles into push (chest, front and lateral
deltoids, triceps), pull (upper back, rear deltoids, trapezius, biceps,
forearms) and legs (quadriceps, hamstrings, glutes, abductors, adductors,
calves, soleus); abs, obliques, lower back and neck belong to none
(`myos_core::muscle::MuscleGroup`). The sides match the balance rules
above (upper back against chest, rear against front deltoids, hamstrings
against quadriceps); the rest is the usual push / pull / legs split of
training programs. It is a way to show the week, not a model: no range,
threshold or rule reads it, and it carries no number of its own.

### 5.3 Left and right (four weeks)

[convention, low]: strength asymmetry is associated with worse jump, kick
and cycling performance, correlational only [3]; 10–15 % thresholds are
common practice, not validated. A logging gap (one side forgotten) is the
likelier cause, and the text says so.

- `AsymmetryVolume` (11): unilateral sets per side (Left/Right sets only,
  share × effort, no intensity), ≥ 4 SE across both sides, unilateral work
  in ≥ 2 weeks: fires when `|L − R| / max(L, R) > 10 %`.
- `AsymmetryOneRepMax` (12): best estimated 1RM per side of one exercise,
  each side estimated in ≥ 2 sessions (two sessions on one day are two
  sessions; version 1 counted days): fires above 15 %.

### 5.4 Sessions and frequency

Counted from resistance sets only (estimated cardio never counts), at
neutral intensity: share × effort factor, so "hard fractional sets".

| Rule | Fires when | Basis |
|---|---|---|
| `SessionCeiling` (13) | one muscle > 11 SE in one session (not in deload, taper, maintenance) | [24], evidence/moderate: little detectable extra growth past ~11 per session; "spreading them over more days may use them better" |
| `StrengthSessionSets` (14) | strength goal: > 3 hard sets (RIR ≤ 3 or unrated, warm-ups excluded) of one main lift in a session | [24] (~2 direct sets), [11] (2–3 sets/session), evidence/moderate |
| `StrengthFrequency` (15) | strength goal, week ended: a main lift (multi-joint pattern) trained in one session, and in ≥ 3 of the 4 weeks (a regular lift) | [11] (≥ 2 sessions/week), [22], evidence/moderate |
| `HealthFrequency` (16) | health goal, week ended: < 2 days with strength training | [7], evidence/high |
| `SessionsForTarget` (17) | hypertrophy or recomposition, accumulation, week ended, tier A below target and trained in fewer than `ceil(target / 11)` sessions | [derived] from [24]: a high weekly target needs ≥ 2 sessions |
| `TaperIntensityDrop` (18) | taper: for more than half of the main lifts trained this week and in the four before, the heaviest load fell below 0.9 × the earlier heaviest | [5] (intensity kept), evidence/moderate; the 0.9 band is [derived] |
| `DeloadDue` (19) | a plan accumulation phase in its 6th week or later | [27] (~5.6 weeks between deloads), convention/low; no evidence for a fixed interval |

| `EffortRising` (20) | not in calibration, deload or taper: for more than half of the lifts with ≥ 2 rated working sets both this week and in the three weeks before, mean RIR fell by ≥ 1 while the heaviest load did not rise; kind deload | convention/low, never notifies: reps in reserve as a fatigue signal is coaching practice built on the RIR scale (`records.md` [3]); no outcome trial behind the threshold. Raised only while the user keeps "Adelantar la descarga" on (Mi plan, `Preferences::effort_deload`, synced, on by default); turned off, its open suggestions stop waiting. The switch changes no number of the rule |

**Capacity (rule version 2).** `VolumeBelowMin`, `StrengthFrequency`,
`HealthFrequency` and `SessionsForTarget` read the week's training
availability (daily check-in, tracked cycle symptoms;
`docs/science/wellbeing.md` §3): from 2 low-capacity day-equivalents
(reduced days count half) they lose one confidence level and store
`LowCapacityDays` (33) / `ReducedCapacityDays` (34); from 4 they are not
raised. Stored (and synced) suggestions read check-ins only; the cycle part
is applied on the device when they are shown (`adjust_for_capacity`), so
nothing derived from the cycle travels with training data.

**Later versions.**

| Rule | Version | Change |
|---|---|---|
| `AsymmetryOneRepMax` (12) | 2 | sessions, not days, for the ≥ 2 sessions per side |
| `SessionCeiling` (13) | 2 | unilateral sets per side: a muscle's session volume is the mean of its sides (as weekly volume), so 3 left + 3 right sets are 3 set equivalents, not 6 |
| `StrengthSessionSets` (14) | 2 | hard sets of a lift = bilateral sets + the busier side's unilateral sets |
| `SessionsForTarget` (17) | 3 | every tier A muscle, including one with no session that week (version 2 skipped it) |

Every other rule is still version 1 (`VolumeBelowMin`, `StrengthFrequency`
and `HealthFrequency` version 2). A stored suggestion of an older version
is suggested again under the new one (`should_suggest` compares versions).

Training the same muscle hard on consecutive days is never flagged:
volume-equated frequency data show daily training is not worse for
hypertrophy [31].

## 6. Cold start and completeness

- No findings at all until **2 of the 4 weeks** before the evaluated one
  have logged training and the evaluated week has at least one counted set
  (`Status::ColdStart`). Ranges are still shown.
- Balance and asymmetry need training in **3 of the 4 weeks** of their
  window, asymmetry also unilateral work in 2 different weeks.
- Without a goal no range applies (`Status::NoGoal`); in calibration nothing
  is compared (`Status::Calibrating`).
- Deficits and the weekly frequency rules wait for the week to end.

## 7. Estimates, confidence and notifications

- A finding is **estimated** when any estimated (cardio, swimming) volume
  is in its numbers; the UI says "≈ estimado". When the estimated part is
  at least half of them, confidence drops one level.
- A finding may **notify** only when its rule allows it (above-range and
  spike rules never do), its basis is evidence or derived, and its
  confidence is at least moderate. Everything else stays on screen.
- **Bands** (0 = mildest) feed the suggestion dedupe: deficits by
  volume/min (≥ 0.75: 0, ≥ 0.5: 1, ≥ 0.25: 2, else 3); balance by ratio
  relative to the threshold (≥ 0.75: 0, ≥ 0.5: 1, else 2); asymmetry by the
  difference (< 20 %: 0, < 35 %: 1, else 2); spikes by volume/mean (> 2: 1,
  > 3: 2).

## 8. Explanation templates

The core returns template ids (`analysis::Template`, `ranges::RangeNote`)
with typed parameters; the UI holds the localized text. Neutral, short,
always saying "estimate"; never medical wording. Reference wording
(English, to be translated):

- Range (general): "This range is an estimate for {goal}. It comes from
  studies that counted hard sets per muscle each week; sets where {muscle}
  only helps count as half. Individual needs vary."
- Below min: "{muscle} got about {v} sets this week. For {goal}, studies
  usually see progress from around {min} sets. This is an estimate, not a
  rule."
- Below min, tiers B/C: "{muscle} mostly works during other exercises, and
  those sets count as half. Little or no direct work is often enough."
- Neck: "Neck training is optional. There is no research-based target, so
  we don't flag it."
- Above upper: "{muscle} got about {v} sets. Above roughly {upper}, extra
  sets tend to add less and less while fatigue keeps adding up. Higher
  volume isn't harmful in itself."
- Strength, high volume: "For strength, gains level off quickly with more
  sets. Training the lift more often tends to help more than adding sets."
- Per-session ceiling: "{muscle} got {v} sets in one session. Studies found
  little detectable extra growth past about 11 sets per session. Spreading
  them over more days may use them better."
- Frequency (strength): "{lift} was trained once this week. Strength tends
  to improve more with two or more sessions per week."
- Health floor: "Health guidelines suggest strength work for all major
  muscles on at least 2 days a week."
- Balance: "Over the last 4 weeks {a} got {x} sets and {b} got {y}. Many
  coaches keep these closer together. There is little research on exact
  ratios, so treat this as a suggestion."
- Quads/hamstrings: "Hamstrings got much less work than quadriceps lately.
  Research on strength ratios between these muscles is mixed, so this is a
  coaching suggestion, not a medical finding."
- Left/right: "Your left and right sides differ by {p}% in {measure} over 4
  weeks. This is often a logging gap; if not, some coaches add work to the
  weaker side."
- Calibration: "We're learning your working loads this week, so we don't
  compare volume against ranges yet."
- Deload: "This is a lighter week: about half your usual sets, same
  training days, easier effort. It helps manage fatigue; the evidence on
  exact amounts is limited."
- Taper: "Before an event, cutting sets by about half while keeping weights
  heavy and the same training days tends to improve performance."
- Maintenance: "To keep what you have, fewer sets work if they stay heavy:
  about a third of your usual volume, at least once a week per muscle."
- Spike: "{muscle} got {v} sets, much more than your recent average of
  {avg}. Big jumps can leave you more tired than usual. Research on exact
  limits is uncertain."
- Older adults: "For people over 65, guidelines suggest the same minimums,
  staying a couple of reps short of failure, and balance work on 3 or more
  days a week."
- Cycle: "Research has not shown that cycle phase changes how you respond
  to training, so your ranges stay the same. Adjust to how you feel."
- Effort rising: "Your sets feel harder at the same weights on {n} of {m}
  lifts (about {now} reps in reserve, {before} before). A lighter week may
  help. This is a coaching rule of thumb."
- Low-capacity week (added to a softened finding): "You noted {d} harder
  days this week, so this is a softer note than usual."

## 9. Exercise suggestions

For a deficit or an imbalance, `crates/core/src/suggest.rs` ranks catalog
exercises for the short side; see its documentation and
`docs/db/schema.md` §10 for the scoring. It is a ranking heuristic
[convention], not a prediction.

## References

1. Baz-Valle E, Balsalobre-Fernández C, Alix-Fages C, Santos-Concejero J. A
   Systematic Review of the Effects of Different Resistance Training
   Volumes on Muscle Hypertrophy. *J Hum Kinet.* 2022;81:199–210.
   https://doi.org/10.2478/hukin-2022-0017
2. Bell L, Strafford BW, Coleman M, Androulakis Korakakis P, Nolan D.
   Integrating Deloading into Strength and Physique Sports Training
   Programmes: An International Delphi Consensus Approach. *Sports Med
   Open.* 2023;9:87. https://doi.org/10.1186/s40798-023-00633-0
3. Bishop C, Turner A, Read P. Effects of inter-limb asymmetries on
   physical and sports performance: a systematic review. *J Sports Sci.*
   2018;36(10):1135–1144. https://doi.org/10.1080/02640414.2017.1361894
4. Borde R, Hortobágyi T, Granacher U. Dose-Response Relationships of
   Resistance Training in Healthy Old Adults: A Systematic Review and
   Meta-Analysis. *Sports Med.* 2015;45(12):1693–1720.
   https://doi.org/10.1007/s40279-015-0385-9
5. Bosquet L, Montpetit J, Arvisais D, Mujika I. Effects of tapering on
   performance: a meta-analysis. *Med Sci Sports Exerc.*
   2007;39(8):1358–1365. https://doi.org/10.1249/mss.0b013e31806010e0
6. Buist I, Bredeweg SW, van Mechelen W, Lemmink KA, Pepping GJ, Diercks
   RL. No effect of a graded training program on the number of
   running-related injuries in novice runners: a randomized controlled
   trial. *Am J Sports Med.* 2008;36(1):33–39.
   https://doi.org/10.1177/0363546507307505
7. Bull FC, Al-Ansari SS, Biddle S, et al. World Health Organization 2020
   guidelines on physical activity and sedentary behaviour. *Br J Sports
   Med.* 2020;54(24):1451–1462. https://doi.org/10.1136/bjsports-2020-102955
8. Coleman M, Burke R, Augustin F, Piñero A, Maldonado J, Fisher JP,
   Israetel M, Androulakis Korakakis P, Swinton P, Oberlin D, Schoenfeld
   BJ. Gaining more from doing less? The effects of a one-week deload
   period during supervised resistance training on muscular adaptations.
   *PeerJ.* 2024;12:e16777. https://doi.org/10.7717/peerj.16777
9. Colenso-Semple LM, D'Souza AC, Elliott-Sale KJ, Phillips SM. Current
   evidence shows no influence of women's menstrual cycle phase on acute
   strength performance or adaptations to resistance exercise training.
   *Front Sports Act Living.* 2023;5:1054542.
   https://doi.org/10.3389/fspor.2023.1054542
10. Colenso-Semple LM, McKendry J, Lim C, Atherton PJ, Wilkinson DJ, Smith
    K, Phillips SM. Menstrual cycle phase does not influence muscle protein
    synthesis or whole-body myofibrillar proteolysis in response to
    resistance exercise. *J Physiol.* 2025;603:1109–1121.
    https://doi.org/10.1113/jp287342
11. Currier BS, D'Souza AC, Fiatarone Singh MA, Lowisz CV, Rawson ES,
    Schoenfeld BJ, Smith-Ryan AE, Steen JP, Thomas GA, Triplett NT,
    Washington TA, Werner TJ, Phillips SM. American College of Sports
    Medicine Position Stand. Resistance Training Prescription for Muscle
    Function, Hypertrophy, and Physical Performance in Healthy Adults: An
    Overview of Reviews. *Med Sci Sports Exerc.* 2026;58(4):851–872.
    https://doi.org/10.1249/MSS.0000000000003897
12. Fragala MS, Cadore EL, Dorgo S, Izquierdo M, Kraemer WJ, Peterson MD,
    Ryan ED. Resistance Training for Older Adults: Position Statement From
    the National Strength and Conditioning Association. *J Strength Cond
    Res.* 2019;33(8):2019–2052. https://doi.org/10.1519/JSC.0000000000003230
13. Gabbett TJ. The training-injury prevention paradox: should athletes be
    training smarter and harder? *Br J Sports Med.* 2016;50(5):273–280.
    https://doi.org/10.1136/bjsports-2015-095788
14. Hamlyn N, Behm DG, Young WB. Trunk muscle activation during dynamic
    weight-training exercises and isometric instability activities. *J
    Strength Cond Res.* 2007;21(4):1108–1112. https://doi.org/10.1519/R-20366.1
15. Impellizzeri FM, Tenan MS, Kempton T, Novak A, Coutts AJ. Acute:Chronic
    Workload Ratio: Conceptual Issues and Fundamental Pitfalls. *Int J
    Sports Physiol Perform.* 2020;15(6):907–913.
    https://doi.org/10.1123/ijspp.2019-0864
16. Israetel M, Hoffmann J, Davis M, Feather J. *Scientific Principles of
    Hypertrophy Training.* Independently published (Renaissance
    Periodization); 2021. ISBN 979-8708998286. Practitioner source.
17. Kellis E, Sahinis C, Baltzopoulos V. Is hamstrings-to-quadriceps torque
    ratio useful for predicting anterior cruciate ligament and hamstring
    injuries? A systematic and critical review. *J Sport Health Sci.*
    2023;12(3):343–358. https://doi.org/10.1016/j.jshs.2022.01.002
18. Kolber MJ, Beekhuizen KS, Cheng MS, Hellman MA. Shoulder joint and
    muscle characteristics in the recreational weight training population.
    *J Strength Cond Res.* 2009;23(1):148–157.
    https://doi.org/10.1519/JSC.0b013e31818eafb4
19. Kolber MJ, Beekhuizen KS, Cheng MS, Hellman MA. Shoulder injuries
    attributed to resistance training: a brief review. *J Strength Cond
    Res.* 2010;24(6):1696–1704. https://doi.org/10.1519/JSC.0b013e3181dc4330
20. Murphy C, Koehler K. Energy deficiency impairs resistance training gains
    in lean mass but not strength: A meta-analysis and meta-regression.
    *Scand J Med Sci Sports.* 2022;32(1):125–137.
    https://doi.org/10.1111/sms.14075
21. Nielsen RØ, Parner ET, Nohr EA, Sørensen H, Lind M, Rasmussen S.
    Excessive progression in weekly running distance and risk of
    running-related injuries: an association which varies according to type
    of injury. *J Orthop Sports Phys Ther.* 2014;44(10):739–747.
    https://doi.org/10.2519/jospt.2014.5164
22. Pelland JC, Remmert JF, Robinson ZP, Hinson SR, Zourdos MC. The
    Resistance Training Dose Response: Meta-Regressions Exploring the
    Effects of Weekly Volume and Frequency on Muscle Hypertrophy and
    Strength Gains. *Sports Med.* 2026;56(2):481–505 (online 4 Dec 2025).
    https://doi.org/10.1007/s40279-025-02344-w
23. Ralston GW, Kilgore L, Wyatt FB, Baker JS. The Effect of Weekly Set
    Volume on Strength Gain: A Meta-Analysis. *Sports Med.*
    2017;47(12):2585–2601. https://doi.org/10.1007/s40279-017-0762-7
24. Remmert JF, Pelland JC, Robinson ZP, Hinson SR, Zourdos MC. Is There Too
    Much of a Good Thing? Meta-regressions of the Effect of Per-Session
    Volume on Hypertrophy and Strength: A Systematic Review. *Sports Med.*
    2026. https://doi.org/10.1007/s40279-026-02590-6 (preprint: SportRxiv
    537)
25. Refalo MC, Nuckols G, Galpin AJ, Gallagher IJ, Hamilton DL, Fyfe JJ.
    Sex differences in absolute and relative changes in muscle size
    following resistance training in healthy adults: a systematic review
    with Bayesian meta-analysis. *PeerJ.* 2025;13:e19042.
    https://doi.org/10.7717/peerj.19042
26. Roberts BM, Nuckols G, Krieger JW. Sex Differences in Resistance
    Training: A Systematic Review and Meta-Analysis. *J Strength Cond Res.*
    2020;34(5):1448–1460. https://doi.org/10.1519/JSC.0000000000003521
27. Rogerson D, Nolan D, Androulakis Korakakis P, Immonen V, Wolf M, Bell L.
    Deloading Practices in Strength and Physique Sports: A Cross-sectional
    Survey. *Sports Med Open.* 2024;10(1):26 (n = 246; deloads of 6.4 ± 1.7
    days every 5.6 ± 2.3 weeks). https://doi.org/10.1186/s40798-024-00691-y
28. Rønnestad BR, Mujika I. Optimizing strength training for running and
    cycling endurance performance: A review. *Scand J Med Sci Sports.*
    2014;24(4):603–612. https://doi.org/10.1111/sms.12104
29. American College of Sports Medicine (Ratamess NA, et al.). American
    College of Sports Medicine position stand. Progression models in
    resistance training for healthy adults. *Med Sci Sports Exerc.*
    2009;41(3):687–708. https://doi.org/10.1249/MSS.0b013e3181915670
    (superseded by [11])
30. Schoenfeld BJ, Contreras B, Krieger J, Grgic J, Delcastillo K, Belliard
    R, Alto A. Resistance Training Volume Enhances Muscle Hypertrophy but Not
    Strength in Trained Men. *Med Sci Sports Exerc.* 2019;51(1):94–103.
    https://doi.org/10.1249/MSS.0000000000001764
31. Schoenfeld BJ, Grgic J, Krieger J. How many times per week should a
    muscle be trained to maximize muscle hypertrophy? A systematic review
    and meta-analysis of studies examining the effects of resistance
    training frequency. *J Sports Sci.* 2019;37(11):1286–1295.
    https://doi.org/10.1080/02640414.2018.1555906
32. Schoenfeld BJ, Ogborn D, Krieger JW. Dose-response relationship between
    weekly resistance training volume and increases in muscle mass: A
    systematic review and meta-analysis. *J Sports Sci.*
    2017;35(11):1073–1082. https://doi.org/10.1080/02640414.2016.1210197
33. Schoenfeld BJ, Ogborn D, Krieger JW. Effects of Resistance Training
    Frequency on Measures of Muscle Hypertrophy: A Systematic Review and
    Meta-Analysis. *Sports Med.* 2016;46(11):1689–1697.
    https://doi.org/10.1007/s40279-016-0543-8 (history only; superseded by
    [31])
34. Schumann M, Feuerbacher JF, Sünkeler M, Freitag N, Rønnestad BR, Doma K,
    Lundberg TR. Compatibility of Concurrent Aerobic and Strength Training
    for Skeletal Muscle Size and Function: An Updated Systematic Review and
    Meta-Analysis. *Sports Med.* 2022;52(3):601–612.
    https://doi.org/10.1007/s40279-021-01587-7
35. Spiering BA, Mujika I, Sharp MA, Foulis SA. Maintaining Physical
    Performance: The Minimal Dose of Exercise Needed to Preserve Endurance
    and Strength Over Time. *J Strength Cond Res.* 2021;35(5):1449–1458.
    https://doi.org/10.1519/JSC.0000000000003964

36. Campos YAC, Vianna JM, Guimarães MP, Oliveira JLD, Hernández-Mosqueira
    C, da Silva SF, Marchetti PH. Different Shoulder Exercises Affect the
    Activation of Deltoid Portions in Resistance-Trained Individuals.
    *J Hum Kinet.* 2020;75:5–14. https://doi.org/10.2478/hukin-2020-0033
    (only the qualitative ranking is used: shoulder press and lateral raise
    above bench press and fly for the anterior and medial heads)

37. Barakat C, Pearson J, Escalante G, Campbell B, De Souza EO. Body
    Recomposition: Can Trained Individuals Build Muscle and Lose Fat at the
    Same Time? *Strength Cond J.* 2020;42(5):7–21.
    https://doi.org/10.1519/SSC.0000000000000584
38. Longland TM, Oikawa SY, Mitchell CJ, Devries MC, Phillips SM. Higher
    compared with lower dietary protein during an energy deficit combined
    with intense exercise promotes greater lean mass gain and fat mass
    loss: a randomized trial. *Am J Clin Nutr.* 2016;103(3):738–746.
    https://doi.org/10.3945/ajcn.115.119339
39. Helms ER, Aragon AA, Fitschen PJ. Evidence-based recommendations for
    natural bodybuilding contest preparation: nutrition and
    supplementation. *J Int Soc Sports Nutr.* 2014;11:20.
    https://doi.org/10.1186/1550-2783-11-20
40. Morton RW, Murphy KT, McKellar SR, Schoenfeld BJ, Henselmans M, Helms E,
    Aragon AA, Devries MC, Banfield L, Krieger JW, Phillips SM. A
    systematic review, meta-analysis and meta-regression of the effect of
    protein supplementation on resistance training-induced gains in muscle
    mass and strength in healthy adults. *Br J Sports Med.*
    2018;52(6):376–384. https://doi.org/10.1136/bjsports-2017-097608

### Verification notes

Every reference was checked against PubMed, Europe PMC, Crossref or the
publisher (DOIs resolved). Kolber 2009 / 2010 DOIs and the "up to 36 %"
figure were confirmed in Crossref and Europe PMC; the Israetel author list,
year and ISBN come from a bookseller record (no publisher page was
reachable); Rogerson 2024's article number (10(1):26) and figures come from
Crossref and its abstract. Pelland 2025/26: the abstract was read in full,
the predicted values at N sets were not accessible, so no number is taken
from its figures; the "~18–20 sets plateau" is quoted from [11], which
cites it.
