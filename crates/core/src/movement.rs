//! Movement patterns: the shape of an exercise, independent of its muscles.
//!
//! Balance rules that muscle totals cannot answer (vertical push against
//! vertical pull: the pulldown and the overhead press both credit several
//! shared muscles) count sets by pattern instead.

use crate::code::CodeSet;

/// What an exercise does, as coaches classify lifts. An exercise may have
/// more than one (a thruster is a squat and a vertical push).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MovementPattern {
    /// Pushing away from the chest (bench press, push-up, dip).
    HorizontalPush,
    /// Pulling toward the chest (rows, face pulls).
    HorizontalPull,
    /// Pushing overhead (overhead press, handstand push-up).
    VerticalPush,
    /// Pulling from overhead (pull-up, chin-up, pulldown).
    VerticalPull,
    /// Knee-dominant, both feet (squat, leg press).
    Squat,
    /// Hip-dominant (deadlift, good morning, hip thrust, back extension).
    Hinge,
    /// One leg forward (lunge, split squat, step-up).
    Lunge,
    /// Walking with a load (farmer's walk, sled drag, yoke).
    Carry,
    /// Trunk rotation and anti-rotation (woodchop, Pallof press).
    Rotation,
    /// Trunk flexion (crunch, leg raise, ab wheel).
    TrunkFlexion,
    /// Holding the trunk still (plank, hollow hold).
    TrunkStability,
    /// One joint moving (curl, extension, raise, fly).
    Isolation,
    /// Continuous locomotion (running, cycling, rowing, swimming).
    Locomotion,
    /// Jumps, bounds and throws.
    Jump,
    /// Whole-body conditioning intervals that are no lift, jump or
    /// locomotion (battling ropes, sledgehammer strikes, mountain climbers,
    /// burpees).
    Conditioning,
}

crate::codes!(MovementPattern {
    HorizontalPush = 1,
    HorizontalPull = 2,
    VerticalPush = 3,
    VerticalPull = 4,
    Squat = 5,
    Hinge = 6,
    Lunge = 7,
    Carry = 8,
    Rotation = 9,
    TrunkFlexion = 10,
    TrunkStability = 11,
    Isolation = 12,
    Locomotion = 13,
    Jump = 14,
    Conditioning = 15,
});

impl MovementPattern {
    /// Every pattern, in code order.
    pub const ALL: [Self; 15] = [
        Self::HorizontalPush,
        Self::HorizontalPull,
        Self::VerticalPush,
        Self::VerticalPull,
        Self::Squat,
        Self::Hinge,
        Self::Lunge,
        Self::Carry,
        Self::Rotation,
        Self::TrunkFlexion,
        Self::TrunkStability,
        Self::Isolation,
        Self::Locomotion,
        Self::Jump,
        Self::Conditioning,
    ];

    /// Multi-joint patterns a strength program is built on: the lifts the
    /// frequency rules watch.
    #[must_use]
    pub const fn is_main_lift(self) -> bool {
        match self {
            Self::HorizontalPush
            | Self::HorizontalPull
            | Self::VerticalPush
            | Self::VerticalPull
            | Self::Squat
            | Self::Hinge
            | Self::Lunge => true,
            Self::Carry
            | Self::Rotation
            | Self::TrunkFlexion
            | Self::TrunkStability
            | Self::Isolation
            | Self::Locomotion
            | Self::Jump
            | Self::Conditioning => false,
        }
    }
}

/// Patterns of one exercise.
pub type MovementSet = CodeSet<MovementPattern>;
