//! Weekly analysis: deficits, excess, spikes, imbalances and frequency
//! hints, each with the numbers that produced it.
//!
//! [`analyze`] reads the volume of the evaluated ISO week and up to four
//! weeks before it, the sessions of those weeks, the goal, the plan and the
//! range overrides, and returns [`Finding`]s. A finding carries its rule
//! and rule version, the kind of evidence and confidence behind it, whether
//! estimated (cardio, swimming) volume drives it, whether it may raise a
//! notification, and an [`Explanation`]: a stable template id with typed
//! parameters the UI localizes. The core holds no user-facing text.
//!
//! Rules, thresholds and their sources are in
//! `docs/science/volume-ranges.md`. No rule speaks of injury or health
//! risk: excess is an efficiency message and every ratio is a coaching
//! convention.

mod engine;
mod finding;

pub use engine::{
    ACTIVE_WEEKS_FOR_BALANCE, ACTIVE_WEEKS_FOR_RANGES, AnalysisInput, CAPACITY_SKIP_DAYS,
    CAPACITY_SOFTEN_DAYS, CapacityOutcome, SESSION_CEILING, STRENGTH_SETS_PER_SESSION,
    adjust_for_capacity, analyze, capacity_outcome,
};
pub use finding::{
    Analysis, AsymmetryMeasure, BalancePair, Explanation, Finding, Input, InputKey, Rule, Status,
    Subject, Template,
};
