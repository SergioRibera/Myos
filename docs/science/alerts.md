# Client alerts and substitutes (v2)

Alerts a professional sees on a client's card, and how Myos proposes a
replacement for an exercise the equipment at hand does not allow. Tags as
in `volume-ranges.md`. Every alert reuses an engine the client also sees,
so its explanation is the client's own: nothing here is a diagnosis.

Code: `crates/core/src/alerts.rs` (`AlertModel::V2`, code 2; v1 = code 1),
`crates/core/src/suggest.rs` (`substitutes`), `Store::client_alerts`,
`Store::substitutes_for`.

## 1. Alerts (v2)

v2 changes only what DietOffPlan reads: plan adherence v2
(`nutrition-adherence.md`), where an energy value a logged food lacks
leaves the day's energy target unjudged instead of missed. Alerts are
computed when shown and never stored.

| Alert (code) | Fires when | Tag |
|---|---|---|
| NoTraining (1) | 7 or more days since the last logged session | [convention]: one week is the usual training cycle; the client may train elsewhere, so the card shows the days, not a judgement |
| Imbalance (2) | an imbalance finding of band ≥ 2 in the last complete week (`volume-ranges.md` §5.2–5.3) | [convention], same basis as the finding |
| WeightOffTrack (3) | the weight projection goes away from the goal, levels off before it, or reaches it after the goal's date (`weight-projection.md` §4) | [derived] |
| EffortRising (4) | the `EffortRising` finding fired in the last complete week | [convention] (possible deload) |
| DietOffPlan (5) | the energy target was missed (±10 %) on 4 or more of the 7 days before today that have a complete detailed log and a plan (`nutrition-adherence.md`) | [convention] |

Alerts are computed on the client's device from data the client shares;
the server's dashboard summary reads them (service work).

## 2. Substitutes

- Candidates: the same kind of exercise (strength and calisthenics
  replace each other; cardio and swimming only within their modality), not
  above the user's level, doable with the equipment of the chosen profile.
- **Similarity** = Σ over the replaced exercise's muscles of
  min(its share, the candidate's share) / Σ of its shares (shares as in
  the load model: prime mover 1, secondary 0.5). At least **0.5**
  **[convention]**: a substitute must reproduce at least half of the work
  on the same muscles.
- Score = similarity + 0.1 for a shared movement pattern + 0.25 for an
  exercise done in the last four weeks (same familiarity bonus as the
  deficit suggestions) **[convention]**; ties go to the closer match.
