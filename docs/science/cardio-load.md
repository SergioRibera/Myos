# Cardio and swimming load (activity model v1)

Myos shows training on the muscle map as **set equivalents**: one equivalent
is one set close to failure (RIR ≤ 3) with the muscle as prime mover. Cardio
and swimming have no repetitions to count, so their contribution is an
**estimate**, labelled "≈ estimado" everywhere it appears. This document
derives every number the estimate uses. The numbers are version 1 of the
activity model, used by load models `WeightedV2` (code 2), `WeightedV3`
(code 3) and `WeightedV4` (code 4, the default). `WeightedV1` (code 1) is
the same model without cardio and swimming. `WeightedV3` adds one input:
the average heart rate of a set, read as a zone when the maximum heart
rate is known (§3.1). `WeightedV4` reads a zero duration as no duration
(§3.2). Changing any number here needs a new `LoadModel` version,
so history can be recomputed from the raw sets.

Code: `crates/core/src/cardio.rs` (tables and weights) and
`LoadModel::activity_v1` in `crates/core/src/load.rs`.

## 1. Formula

For one cardio or swimming set (a bout, an interval or a whole session):

```
base       = minutes × intensity / 15
load(m)    = base × share(activity or stroke, m)
```

- `minutes`: the logged duration (v4: a duration of zero counts as none).
  Without one, the time summed over the heart-rate zones. Without that, the distance at the activity's reference
  pace (§5), flagged `pace`. With none of them, or zero, the set is
  skipped as `NoVolume`.
- `intensity`: the time-weighted mean of the zone weights (§3) when
  heart-rate zones were recorded. Otherwise (v3 only) the average heart
  rate read as a zone against the maximum heart rate (§3.1), flagged
  `heart_rate_max` when that maximum was predicted from age. Otherwise the
  effort rating banded into zones (§4). Otherwise 0.3, flagged `effort`.
- `15`: reference minutes at weight 1.0 per set equivalent (§6).
- `share`: the activity's or the stroke's muscle table (§2). A cardio
  exercise without an activity (a user exercise that names none) uses its
  own muscle targets.

Warm-up sets are never counted, as for strength. External load (a vest)
is ignored. Swimming without a stroke is treated as freestyle, flagged
`stroke`.

## 2. Muscle involvement per activity

Shares use the same grid as strength roles: 1.0 for prime movers, then
0.75, 0.5 and 0.25. The values are **Myos's reading** of the EMG and
musculoskeletal-modelling studies cited for each row, rounded to that grid.
No study reports these exact numbers, and surface EMG amplitude is not a
direct measure of growth stimulus. Muscles absent from a row get 0.

| Activity | 1.0 | 0.75 | 0.5 | 0.25 | Sources |
| --- | --- | --- | --- | --- | --- |
| Walking | soleus | calves | glutes, quadriceps, hamstrings, abductors | | [1] |
| Hiking (uphill) | glutes, quadriceps | hamstrings, calves, soleus | abductors | | [1], [2] |
| Running | soleus, calves | quadriceps, glutes | hamstrings, abductors | | [1], [3] |
| Cycling | quadriceps | glutes | calves, soleus, hamstrings | | [4] |
| Rowing | quadriceps | upper back, glutes | hamstrings, lower back, biceps, rear deltoids | trapezius, forearms, calves | [5] |
| Elliptical | quadriceps | glutes | hamstrings, calves, soleus | | [6] |
| Stair climbing | quadriceps, glutes | calves, soleus | hamstrings | | [7] |
| Jump rope | calves, soleus | | quadriceps | hamstrings, glutes | [8] |
| Skating | quadriceps, glutes | adductors, abductors | hamstrings | calves | [9] |

Notes per row:

- **Walking and running.** Cappellini et al. recorded 32 leg and trunk
  muscles from 3 to 12 km/h; the same leg muscles carry both gaits [1].
  For running, Dorn et al. found that "for speeds up to 7 m/s, the ankle
  plantarflexors, soleus and gastrocnemius, contributed most significantly
  to vertical support forces" [3], hence soleus and calves as prime
  movers. Walking keeps the soleus first and the gastrocnemius below it.
- **Hiking.** Walking up a 9° grade raised activity of biceps femoris by
  635 %, gluteus maximus by 345 %, vastus medialis by 366 %, medial
  gastrocnemius by 175 % and soleus by 136 % compared with level walking
  [2]: hip and knee extensors become the prime movers.
- **Cycling.** The vasti and gluteus maximus produce most of the power
  in the downstroke; plantar flexors transfer it and the hamstrings act
  mostly around the bottom of the stroke [4].
- **Rowing.** Turpin et al. recorded 23 muscles of legs, trunk and arms
  on an ergometer; activity rose with power in 22 of them [5]. The drive
  starts with the legs, then the trunk extensors and the arm pull.
- **Elliptical.** Elliptical training showed greater rectus femoris
  activity than overground walking, treadmill walking and cycling, with
  similar hamstring activity [6].
- **Stair climbing.** Ascent is a knee- and hip-extensor task with the
  plantar flexors pushing off [7].
- **Jump rope.** Rebounds are dominated by the ankle; [8] measured
  lower-limb EMG and joint kinematics during rope skipping.
- **Skating.** Adductor magnus activity rose disproportionately with
  skating speed, with the hip abductor-adductor action central to the
  stride [9]; knee and hip extensors drive the push.

### Swimming per stroke

| Stroke | 1.0 | 0.75 | 0.5 | 0.25 |
| --- | --- | --- | --- | --- |
| Freestyle | upper back | chest, triceps | front and rear deltoids | trapezius, forearms, abs, obliques, quadriceps, glutes |
| Backstroke | upper back | triceps | chest, front and rear deltoids | trapezius, forearms, obliques, quadriceps, glutes |
| Breaststroke | quadriceps | adductors, chest, upper back | glutes, hamstrings | calves, triceps, front deltoids, biceps |
| Butterfly | upper back, chest | triceps | front deltoids, abs, lower back | rear deltoids, glutes, quadriceps |
| Kick drills | quadriceps | | glutes, hamstrings | calves, abs |
| Medley | mean of the four competitive strokes | | | |

Arm strokes propel crawl, backstroke and butterfly, led by the latissimus
dorsi and pectoralis with the triceps finishing the push [10]. In
breaststroke the leg kick is a major propulsive phase; world-class
breaststrokers show distinct activation of rectus femoris, gastrocnemius,
biceps femoris and pectoralis major across the leg and arm phases [11].
The systematic review [10] warns that methods vary widely and
between-swimmer variability is large; treat these rows as coarse.

## 3. Heart-rate zone weights

| Zone (% HRmax) | 1 (50–60) | 2 (60–70) | 3 (70–80) | 4 (80–90) | 5 (90–100) |
| --- | --- | --- | --- | --- | --- |
| Weight | 0.15 | 0.25 | 0.35 | 0.8 | 1.0 |

Why intensity matters this much: at low intensity only slow-twitch fibres
work, and fast-twitch fibres join progressively as intensity rises.
Gollnick et al. found that glycogen depletion was "2.7 and 7.4 times
greater" at 64 % and 84 % of VO₂max than at 31 %, with slow-twitch fibres
used first and fast-twitch fibres recruited later [12]. Vøllestad and Blom
found glycogen breakdown in about 20 % of type IIA fibres at 43 % VO₂max,
65 % at 61 %, and all type IIA plus half of the IIAB/IIB fibres at 91 %
[13]. Myos uses the relative rate of glycogen use as the index of how
much contractile work the muscle does:

1. Zone mid-points (55, 65, 75, 85, 95 % HRmax) are converted to % heart
   rate reserve with an illustrative resting rate of 60 and maximum of 190
   bpm: 34, 49, 64, 78, 93 % HRR. % HRR is taken as % VO₂ reserve, which
   Swain and Leutholtz showed to be equivalent [14], and VO₂ reserve as
   close to % VO₂max at these intensities.
2. Gollnick's rates (1 at 31 %, 2.7 at 64 %, 7.4 at 84 % VO₂max) are
   interpolated linearly: 1.15, 1.93, 2.7, 5.99, and ≥ 7.4 above 84 %.
3. Divided by 7.4 and rounded: 0.15, 0.25, 0.35, 0.8, 1.0.

Effect: an hour of easy zone-2 running weighs as much as 15 minutes in
zone 5 (60 × 0.25 = 15 × 1.0). Low-intensity steady state counts far less than hard work,
which is what the fibre-recruitment data predict.

### 3.1 Average heart rate (`WeightedV3`)

Many devices export only the average heart rate of a session. Reading it
as an intensity needs the person's maximum heart rate:

- **Entered**: the user's own maximum (a test, a device), stored in the
  profile (`profile.hr_max_bpm`, 100–250 bpm).
- **Predicted**: otherwise, from age with Tanaka, Monahan and Seals:
  `HRmax = 208 − 0.7 × age` [24]. The equation came from a meta-analysis
  of 351 studies (492 groups, 18,712 subjects) and was cross-validated in
  a laboratory study of 514 healthy adults (which gave `209 − 0.7 × age`);
  it did not differ between men and women or with habitual activity [24].
  Age is counted by calendar year (the profile keeps only the birth year),
  so the prediction can be off by up to 0.7 bpm from that alone; the
  equation's own error between individuals is far larger (the abstract
  does not report it), which is why every set read this way is flagged
  `heart_rate_max` and its load is labelled an estimate.
- Without an entered maximum or a birth year, the average heart rate is
  not used (same as `WeightedV2`).

The average is placed in the zones of §3 by its fraction of the maximum
(lower edges of zones 2–5 at 60, 70, 80 and 90 % HRmax; below 50 % is
still zone 1, above 100 % zone 5). When the user also entered a resting
heart rate (`profile.hr_rest_bpm`, ≤ 120 bpm and below the maximum), the
average is read on the heart-rate reserve instead,
`(HR − rest) / (max − rest)` (the Karvonen method [25]; % HRR tracks
% VO₂ reserve [14]), against the same edges converted the way §3
converted the zone mid-points (rest 60, max 190): 41.5, 56.2, 70.8 and
85.4 % HRR. At rest 60 / max 190 both readings agree; a lower resting rate
moves the same average into a higher zone, which is the point of asking
for it.

Order of precedence in `WeightedV3` and `WeightedV4`: recorded zones, then the average heart
rate, then the effort rating, then the default 0.3. A measured heart rate
goes before a rating because it does not depend on recall. Sets that
already had zones, or no average heart rate, load exactly as in
`WeightedV2`; only sets with an average heart rate and no zones change,
which is why v3 is a new model version and the derived cache rebuilds.
It also rebuilds whenever the birth year, the entered maximum or the
resting rate changes.

### 3.2 A zero duration (`WeightedV4`)

A set logged with a duration of `0` and recorded heart-rate zones (an
export that leaves the duration field at zero) was skipped by `WeightedV3`
as having no volume, although the zones say how long it lasted. From
`WeightedV4` a zero duration counts as no duration, so the minutes come
from the zones (§1), like a set logged without one. No number changes;
only those sets load differently, which is why v4 is a new model version
and the derived cache rebuilds. (The device store refuses zones longer
than a logged duration, so such sets reach the model only from other
sources.)

## 4. Effort rating instead of heart rate

When no zones were recorded but the user rated the session on the 0–10
scale (CR10, the scale of session RPE [15], [16]), the rating is banded
into the five zones: ≤ 2 → zone 1, ≤ 4 → zone 2, ≤ 6 → zone 3, ≤ 8 →
zone 4, above → zone 5. The equal-width banding is Myos's choice; the
CR10 anchors put "moderate" at 3 and "strong" at 5 [16]. A rating logged
as RIR reads as `RPE = 10 − RIR`.

Without zones or a rating the weight is **0.3**, between zones 2 and 3:
most recreational cardio is continuous moderate work. The set is flagged
so the UI can ask for a rating.

## 5. Reference paces (distance without a duration)

| Activity | Pace | Basis |
| --- | --- | --- |
| Walking, hiking | 12 min/km (5 km/h) | Compendium 17190, "walking, 2.8 to 3.4 mph, level, moderate pace" [17] |
| Running | 6 min/km (10 km/h) | Compendium 12050, "running, 6–6.3 mph (10 min/mile)" [17] |
| Cycling | 3 min/km (20 km/h) | Compendium 01030, "bicycling, 12–13.9 mph, leisure, moderate effort" [17] |
| Rowing | 5 min/km (2:30 / 500 m) | ≈ 100 W, the edge of Compendium 02071 "rowing, stationary ergometer, < 100 watts, moderate effort" [17]; watts = 2.80 / pace³ (s/m) [18] |
| Swimming | 25 min/km (2:30 / 100 m) | 40 m/min, inside Compendium 18292 "crawl, slow speed, 30–45 yards/minute, moderate effort" [17] |

Hiking has no speed in the Compendium and uses the walking pace.
Elliptical, stairs, jump rope and skating have no pace: their distance says
little about time, so a distance-only set is skipped as `NoVolume`.

## 6. Reference minutes per set equivalent

The conversion to set equivalents is a **calibration choice**, not a
measured constant. It is anchored on a training study that measured
muscle growth from cycling alone:

- Harber et al.: 12 weeks of cycle-ergometer training, 3–4 sessions per
  week, 20–45 minutes, 60–80 % of heart rate reserve, 42 sessions in total;
  quadriceps volume grew by 5 ± 1 % (young) and 6 ± 1 % (older men) [19].
  Konopka and Harber review the wider evidence that aerobic training
  induces skeletal muscle hypertrophy [20].
- Weekly dose: 42 sessions × ~32 min / 12 weeks ≈ 114 min per week, at
  60–80 % HRR, which the zone weights put at ≈ 0.6 on average (0.36 at
  64 %, 0.87 at 80 %). That is ≈ 68 minutes at weight 1.0 per week.
- Resistance-training dose response: each extra weekly set adds ≈ 0.37 %
  to the gain in muscle size [21], with diminishing returns as volume
  grows [22]. Read linearly from zero, a 5–6 % gain would match about 15
  weekly sets, but that overstates: low-volume groups in resistance
  studies already grow substantially (the curve is not linear from zero
  [22]), the subjects in [19] were untrained and responded to any new
  stimulus, and aerobic growth is mainly in slow-twitch fibres [19].
- Myos takes the conservative end and counts the protocol of [19] as
  ≈ 4.5 set equivalents per week for the quadriceps: 68 / 4.5 ≈ 15
  minutes at weight 1.0 per set equivalent.

Proximity to failure is what makes a set count [23]; cardio rarely gets
there, which is why even zone 5 needs 15 minutes per equivalent.

Consequences, to check the scale: 3 × 30 min of easy running in zone 2
gives ≈ 1.5 equivalents per week to the calves and soleus; 3 × 60 min of
cycling at a zone 3–4 mix gives ≈ 7 to the quadriceps.

## 7. Limits

- Every value is an estimate and is shown as such. It never feeds a
  1RM or a record.
- Shares come from activation studies (EMG, modelling), not from growth
  measured per muscle per activity; such data do not exist for most
  activities.
- The anchor in §6 comes from one study of untrained men cycling, and
  trained endurance athletes adapt less to the same dose.
- An average heart rate hides how the time was spread: 30 minutes
  alternating zones 2 and 5 average out to zone 3–4, whose weight is not
  the mean of the two. Recorded zones are always preferred.
- The age-predicted maximum is a population estimate; an individual's
  real maximum can differ by more than a zone.
- Heart rate in water runs lower than on land at the same effort; zones
  recorded while swimming are used as they are.

## Sources

1. Cappellini G, Ivanenko YP, Poppele RE, Lacquaniti F (2006). Motor
   patterns in human walking and running. *J Neurophysiol* 95(6):3426–3437.
   https://doi.org/10.1152/jn.00081.2006
2. Franz JR, Kram R (2012). The effects of grade and speed on leg muscle
   activations during walking. *Gait Posture* 35(1):143–147.
   https://doi.org/10.1016/j.gaitpost.2011.08.025
3. Dorn TW, Schache AG, Pandy MG (2012). Muscular strategy shift in human
   running: dependence of running speed on hip and ankle muscle
   performance. *J Exp Biol* 215(11):1944–1956.
   https://doi.org/10.1242/jeb.064527
4. Hug F, Dorel S (2009). Electromyographic analysis of pedaling: a
   review. *J Electromyogr Kinesiol* 19(2):182–198.
   https://doi.org/10.1016/j.jelekin.2007.10.010
5. Turpin NA, Guével A, Durand S, Hug F (2011). Effect of power output on
   muscle coordination during rowing. *Eur J Appl Physiol*
   111(12):3017–3029. https://doi.org/10.1007/s00421-011-1928-x
6. Prosser LA, Stanley CJ, Norman TL, Park HS, Damiano DL (2011).
   Comparison of elliptical training, stationary cycling, treadmill walking
   and overground walking: electromyographic patterns. *Gait Posture*
   33(2):244–250. https://doi.org/10.1016/j.gaitpost.2010.11.013
7. McFadyen BJ, Winter DA (1988). An integrated biomechanical analysis of
   normal stair ascent and descent. *J Biomech* 21(9):733–744.
   https://doi.org/10.1016/0021-9290(88)90282-5
8. Lin Y, Lu Z, Cen X, Thirupathi A, Sun D, Gu Y (2022). The influence of
   different rope jumping methods on adolescents' lower limb biomechanics
   during the ground-contact phase. *Children* 9(5):721.
   https://doi.org/10.3390/children9050721
9. Chang R, Turcotte R, Pearsall D (2009). Hip adductor muscle function in
   forward skating. *Sports Biomech* 8(3):212–222.
   https://doi.org/10.1080/14763140903229534
10. Martens J, Figueiredo P, Daly D (2015). Electromyography in the four
    competitive swimming strokes: a systematic review. *J Electromyogr
    Kinesiol* 25(2):273–291. https://doi.org/10.1016/j.jelekin.2014.12.003
11. Olstad BH, Zinner C, Vaz JR, Cabri JMH, Kjendlie PL (2017). Muscle
    activation in world-champion, world-class, and national breaststroke
    swimmers. *Int J Sports Physiol Perform* 12(4):538–547.
    https://doi.org/10.1123/ijspp.2015-0703
12. Gollnick PD, Piehl K, Saltin B (1974). Selective glycogen depletion
    pattern in human muscle fibres after exercise of varying intensity and
    at varying pedalling rates. *J Physiol* 241(1):45–57.
    https://doi.org/10.1113/jphysiol.1974.sp010639
13. Vøllestad NK, Blom PC (1985). Effect of varying exercise intensity on
    glycogen depletion in human muscle fibres. *Acta Physiol Scand*
    125(3):395–405. https://doi.org/10.1111/j.1748-1716.1985.tb07735.x
14. Swain DP, Leutholtz BC (1997). Heart rate reserve is equivalent to
    %VO2 reserve, not to %VO2max. *Med Sci Sports Exerc* 29(3):410–414.
    https://doi.org/10.1097/00005768-199703000-00018
15. Foster C, Florhaug JA, Franklin J, et al. (2001). A new approach to
    monitoring exercise training. *J Strength Cond Res* 15(1):109–115.
    https://doi.org/10.1519/00124278-200102000-00019
16. Borg GA (1982). Psychophysical bases of perceived exertion. *Med Sci
    Sports Exerc* 14(5):377–381.
    https://doi.org/10.1249/00005768-198205000-00012
17. Herrmann SD, Willis EA, Ainsworth BE, et al. (2024). 2024 Adult
    Compendium of Physical Activities: a third update of the energy costs
    of human activities. *J Sport Health Sci* 13(1):6–12.
    https://doi.org/10.1016/j.jshs.2023.10.010 — activity codes from
    https://pacompendium.com
18. Concept2. Pace-to-Watts calculator.
    https://concept2.com/training/watts-calculator
19. Harber MP, Konopka AR, Undem MK, et al. (2012). Aerobic exercise
    training induces skeletal muscle hypertrophy and age-dependent
    adaptations in myofiber function in young and older men. *J Appl
    Physiol* 113(9):1495–1504. https://doi.org/10.1152/japplphysiol.00786.2012
20. Konopka AR, Harber MP (2014). Skeletal muscle hypertrophy after aerobic
    exercise training. *Exerc Sport Sci Rev* 42(2):53–61.
    https://doi.org/10.1249/JES.0000000000000007
21. Schoenfeld BJ, Ogborn D, Krieger JW (2017). Dose-response relationship
    between weekly resistance training volume and increases in muscle
    mass: a systematic review and meta-analysis. *J Sports Sci*
    35(11):1073–1082. https://doi.org/10.1080/02640414.2016.1210197
22. Pelland JC, Remmert JF, Robinson ZP, et al. (2025). The resistance
    training dose response: meta-regressions exploring the effects of
    weekly volume and frequency on muscle hypertrophy and strength gains.
    *Sports Med* 56(2):481–505. https://doi.org/10.1007/s40279-025-02344-w
23. Robinson ZP, Pelland JC, Remmert JF, et al. (2024). Exploring the
    dose–response relationship between estimated resistance training
    proximity to failure, strength gain, and muscle hypertrophy: a series
    of meta-regressions. *Sports Med* 54(9):2209–2231.
    https://doi.org/10.1007/s40279-024-02069-2
24. Tanaka H, Monahan KD, Seals DR (2001). Age-predicted maximal heart
    rate revisited. *J Am Coll Cardiol* 37(1):153–156.
    https://doi.org/10.1016/S0735-1097(00)01054-8 (PMID 11153730)
25. Karvonen MJ, Kentala E, Mustala O (1957). The effects of training on
    heart rate; a longitudinal study. *Ann Med Exp Biol Fenn*
    35(3):307–315. PMID 13470504 (no DOI; the heart-rate-reserve method is
    attributed to this paper by convention).
