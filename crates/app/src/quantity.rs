//! Quantities in the user's units.
//!
//! Everything is stored metric. View models carry the stored quantity; the
//! UI asks [`Units`] for the value in the user's unit and formats it with
//! the locale (istmo-i18n). Typed input in the user's unit comes back here
//! to become a stored quantity.

use myos_core::profile::{DistanceUnit, EffortScale, EnergyUnit, MassUnit, Preferences};
pub use myos_core::profile::{LengthUnit, SwimUnit};
use myos_core::units::{Distance, Mass};

/// Grams in a pound (exact by definition).
const GRAMS_PER_POUND: f64 = 453.592_37;
/// Meters in a statute mile (exact by definition).
const METERS_PER_MILE: f64 = 1_609.344;
/// Kilojoules in a kilocalorie (thermochemical calorie, exact).
const KJ_PER_KCAL: f64 = 4.184;

/// Millimeters in an inch (exact by definition).
const MM_PER_INCH: f64 = 25.4;
/// Meters in a yard (exact by definition).
const METERS_PER_YARD: f64 = 0.9144;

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
    /// Body circumferences.
    pub length: LengthUnit,
    /// Swimming distances.
    pub swim: SwimUnit,
}

impl From<&Preferences> for Units {
    fn from(preferences: &Preferences) -> Self {
        Self {
            mass: preferences.mass_unit,
            distance: preferences.distance_unit,
            energy: preferences.energy_unit,
            effort: preferences.effort_scale,
            length: preferences.length_unit,
            swim: preferences.swim_unit,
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

    /// Unit of body circumferences.
    #[must_use]
    pub const fn length_unit(self) -> LengthUnit {
        self.length
    }

    /// A swimming distance in the user's unit.
    #[must_use]
    pub fn swim_distance(self, distance: Distance) -> Amount<SwimUnit> {
        let meters = f64::from(distance.meters());
        let value = match self.swim {
            SwimUnit::Meter => meters,
            SwimUnit::Yard => meters / METERS_PER_YARD,
        };
        Amount {
            value,
            unit: self.swim,
        }
    }

    /// A swimming distance typed in the user's unit; `None` when out of
    /// range.
    #[must_use]
    pub fn parse_swim(self, value: f64) -> Option<Distance> {
        let meters = match self.swim {
            SwimUnit::Meter => value,
            SwimUnit::Yard => value * METERS_PER_YARD,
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

    /// A body circumference stored in millimeters, in the user's unit.
    #[must_use]
    pub fn body_length(self, millimeters: i64) -> Amount<LengthUnit> {
        #[expect(clippy::cast_precision_loss, reason = "body lengths are small")]
        let millimeters = millimeters as f64;
        let unit = self.length_unit();
        let value = match unit {
            LengthUnit::Centimeter => millimeters / 10.0,
            LengthUnit::Inch => millimeters / MM_PER_INCH,
        };
        Amount { value, unit }
    }

    /// A body circumference typed in the user's unit, in millimeters;
    /// `None` when not a finite positive number.
    #[must_use]
    pub fn parse_body_length(self, value: f64) -> Option<i64> {
        let millimeters = match self.length_unit() {
            LengthUnit::Centimeter => value * 10.0,
            LengthUnit::Inch => value * MM_PER_INCH,
        };
        if !millimeters.is_finite() || !(0.0..=1.0e6).contains(&millimeters) {
            return None;
        }
        #[expect(clippy::cast_possible_truncation, reason = "range checked above")]
        let millimeters = millimeters.round() as i64;
        Some(millimeters)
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
            length: LengthUnit::Inch,
            ..Units::default()
        };
        let mass = units.parse_mass(225.0).expect("in range");
        assert_eq!(mass.grams(), 102_058);
        assert!((units.mass(mass).value - 225.0).abs() < 0.01);
        assert_eq!(units.parse_body_length(32.0), Some(813));
        assert!((units.body_length(813).value - 32.0).abs() < 0.01);
        assert_eq!(Units::default().parse_body_length(82.5), Some(825));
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

    #[test]
    fn yards_round_trip_and_lengths_follow_their_own_unit() {
        let yards = Units {
            swim: SwimUnit::Yard,
            ..Units::default()
        };
        let pool = yards.parse_swim(25.0).expect("in range");
        assert_eq!(pool.meters(), 23);
        assert!((yards.swim_distance(Distance::from_meters(914)).value - 999.56).abs() < 0.01);
        assert!((Units::default().swim_distance(pool).value - 23.0).abs() < 1e-9);
        let miles_in_centimeters = Units {
            distance: DistanceUnit::Mile,
            ..Units::default()
        };
        assert_eq!(miles_in_centimeters.length_unit(), LengthUnit::Centimeter);
    }
}
