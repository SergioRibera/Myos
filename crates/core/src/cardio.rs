//! Cardio and swimming: activity kinds and the factors behind their
//! estimated load.
//!
//! Continuous efforts have no repetitions to count, so their load is an
//! estimate: minutes of work, weighted by intensity, converted to set
//! equivalents and split across muscles by a fixed per-activity table.
//! Every number here is version 1 of the activity model, derived in
//! `docs/science/cardio-load.md`; changing one needs a new
//! [`LoadModel`](crate::load::LoadModel) version.

use std::time::Duration;

use crate::muscle::{Muscle, Share};
use crate::session::{Effort, HeartRateZones, Stroke};
use crate::units::Distance;

/// What a cardio exercise is, which decides how it loads each muscle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardioActivity {
    /// Walking on level ground or a treadmill.
    Walking,
    /// Walking uphill, trails, incline treadmill.
    Hiking,
    /// Running or jogging.
    Running,
    /// Cycling, road or stationary.
    Cycling,
    /// Rowing ergometer or boat.
    Rowing,
    /// Elliptical trainer.
    Elliptical,
    /// Stairs, stair mill, step machine.
    StairClimbing,
    /// Jump rope.
    JumpRope,
    /// Ice or inline skating.
    Skating,
}

impl CardioActivity {
    /// Every activity, in code order.
    pub const ALL: [Self; 9] = [
        Self::Walking,
        Self::Hiking,
        Self::Running,
        Self::Cycling,
        Self::Rowing,
        Self::Elliptical,
        Self::StairClimbing,
        Self::JumpRope,
        Self::Skating,
    ];

    /// Share of the activity's load credited to `muscle` (1.0 for prime
    /// movers, zero for muscles it does not work).
    #[must_use]
    pub fn share(self, muscle: Muscle) -> Share {
        lookup(self.table(), muscle)
    }

    /// Typical moderate pace, used to turn a distance into minutes when no
    /// duration was logged; `None` for activities whose distance says
    /// little about time (elliptical, stairs, rope, skating).
    #[must_use]
    pub const fn reference_pace(self) -> Option<Pace> {
        match self {
            Self::Walking | Self::Hiking => Some(Pace::per_km_seconds(720)),
            Self::Running => Some(Pace::per_km_seconds(360)),
            Self::Cycling => Some(Pace::per_km_seconds(180)),
            Self::Rowing => Some(Pace::per_km_seconds(300)),
            Self::Elliptical | Self::StairClimbing | Self::JumpRope | Self::Skating => None,
        }
    }

    const fn table(self) -> &'static [(Muscle, u16)] {
        use Muscle::{
            Abductors, Adductors, Biceps, Calves, Forearms, Glutes, Hamstrings, LowerBack,
            Quadriceps, RearDeltoids, Soleus, Trapezius, UpperBack,
        };
        match self {
            Self::Walking => &[
                (Soleus, 10_000),
                (Calves, 7_500),
                (Glutes, 5_000),
                (Quadriceps, 5_000),
                (Hamstrings, 5_000),
                (Abductors, 5_000),
            ],
            Self::Hiking => &[
                (Glutes, 10_000),
                (Quadriceps, 10_000),
                (Hamstrings, 7_500),
                (Calves, 7_500),
                (Soleus, 7_500),
                (Abductors, 5_000),
            ],
            Self::Running => &[
                (Soleus, 10_000),
                (Calves, 10_000),
                (Quadriceps, 7_500),
                (Glutes, 7_500),
                (Hamstrings, 5_000),
                (Abductors, 5_000),
            ],
            Self::Cycling => &[
                (Quadriceps, 10_000),
                (Glutes, 7_500),
                (Calves, 5_000),
                (Soleus, 5_000),
                (Hamstrings, 5_000),
            ],
            Self::Rowing => &[
                (Quadriceps, 10_000),
                (UpperBack, 7_500),
                (Glutes, 7_500),
                (Hamstrings, 5_000),
                (LowerBack, 5_000),
                (Biceps, 5_000),
                (RearDeltoids, 5_000),
                (Trapezius, 2_500),
                (Forearms, 2_500),
                (Calves, 2_500),
            ],
            Self::Elliptical => &[
                (Quadriceps, 10_000),
                (Glutes, 7_500),
                (Hamstrings, 5_000),
                (Calves, 5_000),
                (Soleus, 5_000),
            ],
            Self::StairClimbing => &[
                (Quadriceps, 10_000),
                (Glutes, 10_000),
                (Calves, 7_500),
                (Soleus, 7_500),
                (Hamstrings, 5_000),
            ],
            Self::JumpRope => &[
                (Calves, 10_000),
                (Soleus, 10_000),
                (Quadriceps, 5_000),
                (Hamstrings, 2_500),
                (Glutes, 2_500),
            ],
            Self::Skating => &[
                (Quadriceps, 10_000),
                (Glutes, 10_000),
                (Adductors, 7_500),
                (Abductors, 7_500),
                (Hamstrings, 5_000),
                (Calves, 2_500),
            ],
        }
    }
}

impl Stroke {
    /// Share of a swimming set's load credited to `muscle` for this stroke.
    #[must_use]
    pub fn share(self, muscle: Muscle) -> Share {
        match self {
            Self::Freestyle
            | Self::Backstroke
            | Self::Breaststroke
            | Self::Butterfly
            | Self::Kick => lookup(stroke_table(self), muscle),
            // The four competitive strokes in equal parts.
            Self::Medley => {
                let total: u32 = [
                    Self::Freestyle,
                    Self::Backstroke,
                    Self::Breaststroke,
                    Self::Butterfly,
                ]
                .into_iter()
                .map(|stroke| u32::from(lookup(stroke_table(stroke), muscle).basis_points()))
                .sum();
                Share::from_basis_points(u16::try_from(total / 4).unwrap_or(u16::MAX))
                    .unwrap_or(Share::FULL)
            }
        }
    }
}

/// Swimming pace used when only a distance was logged (2:30 per 100 m).
pub const SWIM_PACE: Pace = Pace::per_km_seconds(1_500);

const fn stroke_table(stroke: Stroke) -> &'static [(Muscle, u16)] {
    use Muscle::{
        Abs, Adductors, Biceps, Calves, Chest, Forearms, FrontDeltoids, Glutes, Hamstrings,
        LowerBack, Obliques, Quadriceps, RearDeltoids, Trapezius, Triceps, UpperBack,
    };
    match stroke {
        Stroke::Freestyle => &[
            (UpperBack, 10_000),
            (Chest, 7_500),
            (Triceps, 7_500),
            (FrontDeltoids, 5_000),
            (RearDeltoids, 5_000),
            (Trapezius, 2_500),
            (Forearms, 2_500),
            (Abs, 2_500),
            (Obliques, 2_500),
            (Quadriceps, 2_500),
            (Glutes, 2_500),
        ],
        Stroke::Backstroke => &[
            (UpperBack, 10_000),
            (Triceps, 7_500),
            (Chest, 5_000),
            (FrontDeltoids, 5_000),
            (RearDeltoids, 5_000),
            (Trapezius, 2_500),
            (Forearms, 2_500),
            (Obliques, 2_500),
            (Quadriceps, 2_500),
            (Glutes, 2_500),
        ],
        Stroke::Breaststroke => &[
            (Quadriceps, 10_000),
            (Adductors, 7_500),
            (Chest, 7_500),
            (UpperBack, 7_500),
            (Glutes, 5_000),
            (Hamstrings, 5_000),
            (Calves, 2_500),
            (Triceps, 2_500),
            (FrontDeltoids, 2_500),
            (Biceps, 2_500),
        ],
        Stroke::Butterfly => &[
            (UpperBack, 10_000),
            (Chest, 10_000),
            (Triceps, 7_500),
            (FrontDeltoids, 5_000),
            (Abs, 5_000),
            (LowerBack, 5_000),
            (RearDeltoids, 2_500),
            (Glutes, 2_500),
            (Quadriceps, 2_500),
        ],
        Stroke::Kick => &[
            (Quadriceps, 10_000),
            (Glutes, 5_000),
            (Hamstrings, 5_000),
            (Calves, 2_500),
            (Abs, 2_500),
        ],
        // Mixed from the competitive strokes in `Stroke::share`.
        Stroke::Medley => &[],
    }
}

fn lookup(table: &[(Muscle, u16)], muscle: Muscle) -> Share {
    table
        .iter()
        .find(|(entry, _)| *entry == muscle)
        .and_then(|&(_, basis_points)| Share::from_basis_points(basis_points))
        .unwrap_or(Share::NONE)
}

/// Time per kilometre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pace {
    per_km: Duration,
}

impl Pace {
    /// `seconds` per kilometre.
    #[must_use]
    pub const fn per_km_seconds(seconds: u64) -> Self {
        Self {
            per_km: Duration::from_secs(seconds),
        }
    }

    /// Time per kilometre.
    #[must_use]
    pub const fn per_km(self) -> Duration {
        self.per_km
    }

    /// Minutes needed to cover `distance` at this pace.
    #[must_use]
    pub fn minutes_for(self, distance: Distance) -> f64 {
        f64::from(distance.meters()) / 1_000.0 * self.per_km.as_secs_f64() / 60.0
    }
}

/// Intensity weight of each heart-rate zone (zone 1 first): the relative
/// rate of muscle glycogen breakdown at the zone's mid-point, normalized to
/// zone 5.
pub const ZONE_WEIGHTS: [f64; 5] = [0.15, 0.25, 0.35, 0.8, 1.0];

/// Weight used when neither heart-rate zones nor an effort rating were
/// logged: continuous moderate work between zones 2 and 3.
pub const DEFAULT_INTENSITY: f64 = 0.3;

/// Minutes at weight 1.0 that count as one set equivalent for a muscle
/// with share 1.0.
pub const REFERENCE_MINUTES_PER_SET: f64 = 15.0;

/// Mean intensity weight over the time spent in `zones`; `None` when no
/// time was recorded.
#[must_use]
pub fn zone_intensity(zones: &HeartRateZones) -> Option<f64> {
    let total: f64 = zones.0.iter().map(Duration::as_secs_f64).sum();
    if total <= 0.0 {
        return None;
    }
    let weighted: f64 = zones
        .0
        .iter()
        .zip(ZONE_WEIGHTS)
        .map(|(time, weight)| time.as_secs_f64() * weight)
        .sum();
    Some(weighted / total)
}

/// Intensity weight of a session rating on the 0–10 perceived-exertion
/// scale, banded into the five zones (≤ 2, ≤ 4, ≤ 6, ≤ 8, above). RIR
/// ratings are read as `RPE = 10 − RIR`.
#[must_use]
pub fn effort_intensity(effort: Effort) -> f64 {
    let rpe = 10.0 - effort.reps_in_reserve();
    let zone = if rpe <= 2.0 {
        0
    } else if rpe <= 4.0 {
        1
    } else if rpe <= 6.0 {
        2
    } else if rpe <= 8.0 {
        3
    } else {
        4
    };
    ZONE_WEIGHTS[zone]
}

crate::codes!(CardioActivity {
    Walking = 1,
    Hiking = 2,
    Running = 3,
    Cycling = 4,
    Rowing = 5,
    Elliptical = 6,
    StairClimbing = 7,
    JumpRope = 8,
    Skating = 9,
});

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> impl Iterator<Item = &'static [(Muscle, u16)]> {
        CardioActivity::ALL
            .into_iter()
            .map(CardioActivity::table)
            .chain(
                [
                    Stroke::Freestyle,
                    Stroke::Backstroke,
                    Stroke::Breaststroke,
                    Stroke::Butterfly,
                    Stroke::Kick,
                ]
                .into_iter()
                .map(stroke_table),
            )
    }

    #[test]
    fn every_table_has_one_prime_mover_and_no_duplicates() {
        for table in tables() {
            assert!(table.iter().any(|&(_, share)| share == 10_000));
            for &(muscle, share) in table {
                assert!(share > 0 && share <= 10_000);
                assert_eq!(
                    table.iter().filter(|(other, _)| *other == muscle).count(),
                    1
                );
            }
        }
    }

    #[test]
    fn medley_is_the_mean_of_the_competitive_strokes() {
        // Upper back: (1.0 + 1.0 + 0.75 + 1.0) / 4.
        assert_eq!(
            Stroke::Medley.share(Muscle::UpperBack).basis_points(),
            9_375
        );
        assert_eq!(Stroke::Medley.share(Muscle::Neck), Share::NONE);
    }
}
