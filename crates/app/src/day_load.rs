//! The lighter version of today's session: what today's signals propose
//! and what the user chose, kept on this device.

use jiff::civil::Date;
use myos_core::cycle::DayState;
use myos_core::cycle::Toggle;
use myos_core::day_load::{DayLoad, DayLoadModel, DaySignals};
use myos_core::plan::Multiplier;
use myos_core::volume::DaySpan;
use myos_store::Store;

use crate::error::PlatformError;
use crate::platform::KeyValue;

/// Device setting holding the days the user chose on.
const KEY: &str = "day-load";
/// Days whose choice is kept.
const KEPT_DAYS: usize = 14;

/// A lighter session for a day, and whether it is the one in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayLoadView {
    /// What the day proposes.
    pub load: DayLoad,
    /// Whether the session is the lighter one.
    pub lighter: bool,
}

impl DayLoadView {
    /// Share of the sets in force; `None` for the whole session.
    #[must_use]
    pub fn volume(self) -> Option<Multiplier> {
        self.lighter.then_some(self.load.volume)
    }
}

/// The choices the user made, by day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Choices(Vec<(Date, bool)>);

impl Choices {
    /// The stored choices; entries that do not parse are left out.
    pub(crate) fn read(settings: &dyn KeyValue) -> Result<Self, PlatformError> {
        let stored = settings.get(KEY)?.unwrap_or_default();
        Ok(Self::parse(&stored))
    }

    fn parse(stored: &str) -> Self {
        Self(
            stored
                .split(',')
                .filter_map(|entry| {
                    let (day, choice) = entry.split_once('=')?;
                    let lighter = match choice {
                        "lighter" => true,
                        "whole" => false,
                        _ => return None,
                    };
                    Some((day.parse().ok()?, lighter))
                })
                .collect(),
        )
    }

    fn encode(&self) -> String {
        self.0
            .iter()
            .map(|(day, lighter)| format!("{day}={}", if *lighter { "lighter" } else { "whole" }))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn of(&self, day: Date) -> Option<bool> {
        self.0
            .iter()
            .find(|(chosen, _)| *chosen == day)
            .map(|(_, lighter)| *lighter)
    }

    /// Keep `lighter` for `day`, with the latest [`KEPT_DAYS`] days.
    pub(crate) fn choose(
        mut self,
        settings: &dyn KeyValue,
        day: Date,
        lighter: bool,
    ) -> Result<(), PlatformError> {
        self.0.retain(|(chosen, _)| *chosen != day);
        self.0.push((day, lighter));
        self.0.sort_by_key(|(chosen, _)| std::cmp::Reverse(*chosen));
        self.0.truncate(KEPT_DAYS);
        settings.set(KEY, &self.encode())
    }
}

/// The lighter session of `day`, seen from `today`; `None` when nothing
/// calls for one.
pub(crate) fn day_load(
    store: &Store,
    choices: &Choices,
    day: Date,
    today: Date,
) -> Result<Option<DayLoadView>, myos_store::Error> {
    let span = DaySpan::new(day, day).ok_or(myos_store::Error::OutOfRange("day"))?;
    let check_in = store
        .check_in_availability(span)?
        .first()
        .map(|availability| availability.capacity)
        .unwrap_or_default();
    let mut signals = DaySignals {
        check_in,
        ..DaySignals::default()
    };
    if store.cycle_unavailable()?.is_none() {
        let settings = store.cycle_settings()?;
        signals.cycle_counts = settings.adjust_training.map(|adjust| adjust == Toggle::On);
        signals.symptoms = store
            .cycle_days(span)?
            .rows
            .first()
            .map(|log| log.capacity(myos_core::cycle::CycleRules::default()))
            .unwrap_or_default();
        let place = store.day_in_cycle(day, today)?;
        signals.period_day = match place.state {
            DayState::Period => place.cycle_day,
            DayState::PeriodExpected => Some(1),
            DayState::Usual => None,
        };
    }
    Ok(DayLoadModel::default()
        .propose(signals)
        .map(|load| DayLoadView {
            load,
            lighter: choices.of(day).unwrap_or(load.applied),
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_round_trip_and_skip_what_they_cannot_read() {
        let day = |text: &str| text.parse::<Date>().expect("a date");
        let choices = Choices::parse("2026-12-23=lighter,nonsense,2026-12-22=whole,x=lighter");
        assert_eq!(choices.of(day("2026-12-23")), Some(true));
        assert_eq!(choices.of(day("2026-12-22")), Some(false));
        assert_eq!(choices.of(day("2026-12-21")), None);
        assert_eq!(Choices::parse(&choices.encode()), choices);
        assert_eq!(Choices::parse(""), Choices::default());
    }
}
