//! How much of a planned session suits today
//! (`docs/science/wellbeing.md` §4): what the check-in, the logged cycle
//! symptoms and a period day say, turned into a share of the sets.

use crate::plan::Multiplier;
use crate::wellbeing::Capacity;

/// Version of the rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DayLoadModel {
    /// `docs/science/wellbeing.md` §4, version 1.
    #[default]
    V1,
}

crate::codes!(DayLoadModel { V1 = 1 });

/// What is known about the day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DaySignals {
    /// Capacity from the check-in alone.
    pub check_in: Capacity,
    /// Capacity from the symptoms logged in the cycle.
    pub symptoms: Capacity,
    /// Day of the period (1 = first), or 1 while one is expected; `None`
    /// outside.
    pub period_day: Option<u16>,
    /// Whether the user wants training to account for the cycle; `None`
    /// when she never said.
    pub cycle_counts: Option<bool>,
}

/// Where a lighter session comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayLoadReason {
    /// The user's own check-in.
    CheckIn,
    /// Logged symptoms or a period day: shown without naming the cycle.
    Cycle,
}

/// A lighter version of the day's session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DayLoad {
    /// Share of the planned sets.
    pub volume: Multiplier,
    /// Where it comes from.
    pub reason: DayLoadReason,
    /// Whether the session starts lighter unless the user asks for the
    /// whole one; otherwise it is only offered.
    pub applied: bool,
}

/// Share of the sets on a day of reduced capacity (basis points).
const REDUCED_SHARE: u16 = 7_000;
/// Share of the sets on a day of low capacity (basis points).
const LOW_SHARE: u16 = 5_000;

impl DayLoadModel {
    /// Days from the start of a period a lighter session is offered on.
    pub const PERIOD_DAYS: u16 = 3;

    /// The lighter session the day calls for; `None` when nothing does.
    ///
    /// What the user reported lowers the session by itself. A period day
    /// alone never does: its average effect on performance is trivial, so
    /// it is an offer.
    #[must_use]
    pub fn propose(self, signals: DaySignals) -> Option<DayLoad> {
        let Self::V1 = self;
        let share = |capacity| {
            let share = match capacity {
                Capacity::Usual => return None,
                Capacity::Reduced => REDUCED_SHARE,
                Capacity::Low => LOW_SHARE,
            };
            Multiplier::from_basis_points(share)
        };
        let load = |volume, reason, applied| DayLoad {
            volume,
            reason,
            applied,
        };
        let check_in = share(signals.check_in);
        let symptoms = (signals.cycle_counts != Some(false))
            .then(|| share(signals.symptoms))
            .flatten();
        let symptoms_applied = signals.cycle_counts == Some(true);
        match (check_in, symptoms) {
            (Some(own), Some(cycle)) if symptoms_applied && cycle < own => {
                Some(load(cycle, DayLoadReason::Cycle, true))
            }
            (Some(own), _) => Some(load(own, DayLoadReason::CheckIn, true)),
            (None, Some(cycle)) => Some(load(cycle, DayLoadReason::Cycle, symptoms_applied)),
            (None, None) => signals
                .period_day
                .filter(|day| *day <= Self::PERIOD_DAYS && signals.cycle_counts != Some(false))
                .and_then(|_| share(Capacity::Reduced))
                .map(|volume| load(volume, DayLoadReason::Cycle, false)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn propose(signals: DaySignals) -> Option<(u16, DayLoadReason, bool)> {
        DayLoadModel::V1
            .propose(signals)
            .map(|load| (load.volume.basis_points(), load.reason, load.applied))
    }

    #[test]
    fn an_ordinary_day_changes_nothing() {
        assert_eq!(propose(DaySignals::default()), None);
        assert_eq!(
            propose(DaySignals {
                period_day: Some(4),
                ..DaySignals::default()
            }),
            None
        );
    }

    #[test]
    fn what_the_user_reports_lowers_the_session() {
        let day = |check_in| {
            propose(DaySignals {
                check_in,
                ..DaySignals::default()
            })
        };
        assert_eq!(
            day(Capacity::Reduced),
            Some((7_000, DayLoadReason::CheckIn, true))
        );
        assert_eq!(
            day(Capacity::Low),
            Some((5_000, DayLoadReason::CheckIn, true))
        );
    }

    #[test]
    fn a_period_day_is_only_an_offer_and_can_be_turned_off() {
        let day = |cycle_counts| {
            propose(DaySignals {
                period_day: Some(1),
                cycle_counts,
                ..DaySignals::default()
            })
        };
        let offer = Some((7_000, DayLoadReason::Cycle, false));
        assert_eq!(day(None), offer);
        assert_eq!(day(Some(true)), offer);
        assert_eq!(day(Some(false)), None);
    }

    #[test]
    fn symptoms_count_as_the_user_asked() {
        let day = |check_in, cycle_counts| {
            propose(DaySignals {
                check_in,
                symptoms: Capacity::Low,
                period_day: Some(1),
                cycle_counts,
            })
        };
        assert_eq!(
            day(Capacity::Usual, Some(true)),
            Some((5_000, DayLoadReason::Cycle, true))
        );
        assert_eq!(
            day(Capacity::Usual, None),
            Some((5_000, DayLoadReason::Cycle, false))
        );
        assert_eq!(day(Capacity::Usual, Some(false)), None);
        // The lower of the two; symptoms not counted never hide it.
        assert_eq!(
            day(Capacity::Reduced, Some(true)),
            Some((5_000, DayLoadReason::Cycle, true))
        );
        assert_eq!(
            day(Capacity::Reduced, None),
            Some((7_000, DayLoadReason::CheckIn, true))
        );
    }
}
