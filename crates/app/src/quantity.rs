//! Quantities in the user's units.
//!
//! Everything is stored metric. View models carry the stored quantity; the
//! UI asks [`Units`] for the value in the user's unit and formats it with
//! the locale (istmo-i18n). Typed input in the user's unit comes back here
//! to become a stored quantity.

use myos_core::profile::{DistanceUnit, EffortScale, EnergyUnit, MassUnit, Preferences};
use myos_core::units::{Distance, Mass};

/// Grams in a pound (exact by definition).
const GRAMS_PER_POUND: f64 = 453.592_37;
/// Meters in a statute mile (exact by definition).
const METERS_PER_MILE: f64 = 1_609.344;
/// Kilojoules in a kilocalorie (thermochemical calorie, exact).
const KJ_PER_KCAL: f64 = 4.184;

/// The user's display units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Units {
    /// Body weight and loads.
    pub mass: MassUnit,
    /// Cardio and swimming distances.
    pub distance: DistanceUnit,
    /// Food energy.
    pub energy: EnergyUnit,
    /// How effort is entered and shown.
    pub effort: EffortScale,
}

impl From<&Preferences> for Units {
    fn from(preferences: &Preferences) -> Self {
        Self {
            mass: preferences.mass_unit,
            distance: preferences.distance_unit,
            energy: preferences.energy_unit,
            effort: preferences.effort_scale,
        }
    }
}

/// A number in a unit, ready for locale formatting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Amount<U> {
    /// The value in `unit`.
    pub value: f64,
    /// The unit.
    pub unit: U,
}

impl Units {
    /// `mass` in the user's unit.
    #[must_use]
    pub fn mass(self, mass: Mass) -> Amount<MassUnit> {
        let value = match self.mass {
            MassUnit::Kilogram => mass.kg(),
            MassUnit::Pound => f64::from(mass.grams()) / GRAMS_PER_POUND,
        };
        Amount {
            value,
            unit: self.mass,
        }
    }

    /// A mass typed in the user's unit; `None` when out of range.
    #[must_use]
    pub fn parse_mass(self, value: f64) -> Option<Mass> {
        match self.mass {
            MassUnit::Kilogram => Mass::from_kg(value),
            MassUnit::Pound => Mass::from_kg(value * GRAMS_PER_POUND / 1_000.0),
        }
    }

    /// `distance` in the user's unit (kilometers or miles).
    #[must_use]
    pub fn distance(self, distance: Distance) -> Amount<DistanceUnit> {
        let meters = f64::from(distance.meters());
        let value = match self.distance {
            DistanceUnit::Kilometer => meters / 1_000.0,
            DistanceUnit::Mile => meters / METERS_PER_MILE,
        };
        Amount {
            value,
            unit: self.distance,
        }
    }

    /// A distance typed in the user's unit; `None` when out of range.
    #[must_use]
    pub fn parse_distance(self, value: f64) -> Option<Distance> {
        let meters = match self.distance {
            DistanceUnit::Kilometer => value * 1_000.0,
            DistanceUnit::Mile => value * METERS_PER_MILE,
        };
        if !meters.is_finite() || !(0.0..=f64::from(u32::MAX)).contains(&meters) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "range checked above"
        )]
        let meters = meters.round() as u32;
        Some(Distance::from_meters(meters))
    }

    /// Food energy given in kilocalories, in the user's unit.
    #[must_use]
    pub fn energy(self, kcal: f64) -> Amount<EnergyUnit> {
        let value = match self.energy {
            EnergyUnit::Kilocalorie => kcal,
            EnergyUnit::Kilojoule => kcal * KJ_PER_KCAL,
        };
        Amount {
            value,
            unit: self.energy,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pounds_and_miles_round_trip() {
        let units = Units {
            mass: MassUnit::Pound,
            distance: DistanceUnit::Mile,
            ..Units::default()
        };
        let mass = units.parse_mass(225.0).expect("in range");
        assert_eq!(mass.grams(), 102_058);
        assert!((units.mass(mass).value - 225.0).abs() < 0.01);
        let distance = units.parse_distance(3.1).expect("in range");
        assert_eq!(distance.meters(), 4_989);
        assert!(units.parse_distance(-1.0).is_none());
        assert!(units.parse_mass(f64::NAN).is_none());
        let kj = Units {
            energy: EnergyUnit::Kilojoule,
            ..Units::default()
        };
        assert!((kj.energy(100.0).value - 418.4).abs() < 1e-9);
    }
}
