//! Equipment: what an exercise needs and what the user has.

use crate::code::CodeSet;
use crate::id::Id;
use crate::units::Mass;

/// A piece of equipment. Body weight needs none: an exercise without
/// equipment has an empty [`EquipmentSet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Equipment {
    /// Barbell and plates.
    Barbell,
    /// Dumbbells.
    Dumbbell,
    /// Kettlebells.
    Kettlebell,
    /// Cable station.
    Cable,
    /// Plate-loaded or selectorized machine, cardio machines included.
    Machine,
    /// Resistance bands.
    Bands,
    /// Medicine ball.
    MedicineBall,
    /// Exercise (stability) ball.
    ExerciseBall,
    /// EZ curl bar.
    EzCurlBar,
    /// Foam roller.
    FoamRoller,
    /// Pull-up or chin-up bar.
    PullUpBar,
    /// Flat or adjustable bench.
    Bench,
    /// Swimming pool.
    Pool,
    /// Anything else (sleds, sandbags, tires, landmines).
    Other,
}

crate::codes!(Equipment {
    Barbell = 1,
    Dumbbell = 2,
    Kettlebell = 3,
    Cable = 4,
    Machine = 5,
    Bands = 6,
    MedicineBall = 7,
    ExerciseBall = 8,
    EzCurlBar = 9,
    FoamRoller = 10,
    PullUpBar = 11,
    Bench = 12,
    Pool = 13,
    Other = 14,
});

impl Equipment {
    /// Every piece, in code order.
    pub const ALL: [Self; 14] = [
        Self::Barbell,
        Self::Dumbbell,
        Self::Kettlebell,
        Self::Cable,
        Self::Machine,
        Self::Bands,
        Self::MedicineBall,
        Self::ExerciseBall,
        Self::EzCurlBar,
        Self::FoamRoller,
        Self::PullUpBar,
        Self::Bench,
        Self::Pool,
        Self::Other,
    ];
}

/// Equipment an exercise needs (all of it) or a user has.
pub type EquipmentSet = CodeSet<Equipment>;

/// One piece of equipment a user has, with the heaviest load available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquipmentItem {
    /// The piece.
    pub equipment: Equipment,
    /// Heaviest load (dumbbell pair, plates), when it limits exercises.
    pub max_load: Option<Mass>,
}

/// Identifier of an [`EquipmentProfile`].
pub type EquipmentProfileId = Id<EquipmentProfile>;

/// Equipment available in one place (home, gym, travel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentProfile {
    /// Name shown to the user.
    pub name: String,
    /// Used when no place is chosen.
    pub is_default: bool,
    /// What it has.
    pub items: Vec<EquipmentItem>,
}

impl EquipmentProfile {
    /// The pieces it has.
    #[must_use]
    pub fn available(&self) -> EquipmentSet {
        self.items.iter().map(|item| item.equipment).collect()
    }
}
