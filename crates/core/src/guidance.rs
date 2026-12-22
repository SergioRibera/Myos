//! Energy and protein guidance per training goal (versioned).
//!
//! Numbers come from `docs/science/volume-ranges.md` §3.6 with their
//! sources. They are estimates shown next to the ranges, never a nutrition
//! plan: a plan from the user or a nutritionist (`crate::nutrition`) is what
//! days are compared with. Changing a number needs a new
//! [`GuidanceModel`] version.

use crate::profile::Goal;
use crate::ranges::{Basis, Confidence};
use crate::units::Mass;

/// Version of the guidance numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GuidanceModel {
    /// Recomposition: deficit of at most 500 kcal/day, loss of at most
    /// 0.5 % of body weight a week, protein 1.6–2.4 g/kg/day.
    #[default]
    V1,
}

crate::codes!(GuidanceModel { V1 = 1 });

/// Energy and protein guidance for a goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NutritionGuidance {
    /// Largest daily energy deficit, kcal.
    pub max_deficit_kcal: u16,
    /// Fastest weekly weight loss, thousandths of body weight.
    pub max_weekly_loss_permille: u16,
    /// Protein floor, tenths of a gram per kilogram of body weight a day.
    pub protein_min_dg_per_kg: u16,
    /// Higher protein intake studied in a deficit, same unit.
    pub protein_high_dg_per_kg: u16,
    /// Kind of evidence behind the numbers.
    pub basis: Basis,
    /// How sure it is.
    pub confidence: Confidence,
}

/// Daily protein for a body weight, grams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProteinRange {
    /// Floor.
    pub min_g: u32,
    /// Higher end.
    pub high_g: u32,
}

impl NutritionGuidance {
    /// Daily protein for `weight`, rounded to the nearest 5 g (estimates
    /// read as estimates).
    #[must_use]
    pub fn protein_for(self, weight: Mass) -> ProteinRange {
        let grams = |tenths: u16| {
            // weight (g) × tenths of g/kg / 1 000 = tenths of a gram.
            let tenths_g = u64::from(weight.grams()) * u64::from(tenths) / 1_000;
            let rounded = (tenths_g + 25) / 50 * 5;
            u32::try_from(rounded).unwrap_or(u32::MAX)
        };
        ProteinRange {
            min_g: grams(self.protein_min_dg_per_kg),
            high_g: grams(self.protein_high_dg_per_kg),
        }
    }

    /// Largest weekly loss for `weight`, grams.
    #[must_use]
    pub fn max_weekly_loss(self, weight: Mass) -> Mass {
        let grams = u64::from(weight.grams()) * u64::from(self.max_weekly_loss_permille) / 1_000;
        Mass::from_grams(u32::try_from(grams).unwrap_or(u32::MAX))
    }
}

impl GuidanceModel {
    /// Guidance for `goal`; `None` where this version has none.
    #[must_use]
    pub const fn nutrition(self, goal: Goal) -> Option<NutritionGuidance> {
        match self {
            Self::V1 => match goal {
                Goal::Recomposition => Some(NutritionGuidance {
                    max_deficit_kcal: 500,
                    max_weekly_loss_permille: 5,
                    protein_min_dg_per_kg: 16,
                    protein_high_dg_per_kg: 24,
                    basis: Basis::Derived,
                    confidence: Confidence::Moderate,
                }),
                Goal::Hypertrophy
                | Goal::Strength
                | Goal::Endurance
                | Goal::FatLoss
                | Goal::Health
                | Goal::Performance => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recomposition_is_the_only_goal_with_guidance() {
        for goal in [
            Goal::Hypertrophy,
            Goal::Strength,
            Goal::Endurance,
            Goal::FatLoss,
            Goal::Health,
            Goal::Performance,
        ] {
            assert_eq!(GuidanceModel::V1.nutrition(goal), None);
        }
        let guidance = GuidanceModel::V1
            .nutrition(Goal::Recomposition)
            .expect("recomposition has guidance");
        assert_eq!(guidance.max_deficit_kcal, 500);
        assert_eq!(
            guidance.protein_for(Mass::from_grams(72_000)),
            ProteinRange {
                min_g: 115,
                high_g: 175
            }
        );
        assert_eq!(
            guidance.max_weekly_loss(Mass::from_grams(80_000)),
            Mass::from_grams(400)
        );
    }
}
