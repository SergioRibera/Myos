//! Routines: templates of days, blocks and exercise targets.
//!
//! A routine's content is immutable once saved as a version; editing saves a
//! new version, so two devices (or a professional and a client) never merge
//! half-edits of the same plan.

use std::time::Duration;

use crate::exercise::ExerciseId;
use crate::id::Id;
use crate::session::{Rir, Rpe};
use crate::units::Mass;

/// Identifier of a routine (its head, stable across versions).
pub type RoutineId = Id<Routine>;

/// Identifier of one saved version of a routine.
pub type RoutineVersionId = Id<RoutineContent>;

/// Identifier of an item inside a routine, stable across versions so logged
/// sets can point at what they fulfilled.
pub type RoutineItemId = Id<RoutineItem>;

/// Marker for routine ids.
#[derive(Debug, Clone, Copy)]
pub struct Routine(std::convert::Infallible);

/// How a routine relates to where it came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FollowMode {
    /// The user's own routine.
    #[default]
    Own,
    /// A copy: upstream changes are not offered.
    Copy,
    /// Follows the upstream: new upstream versions are offered.
    Follow,
}

crate::codes!(FollowMode {
    Own = 1,
    Copy = 2,
    Follow = 3,
});

/// How sets of a block are performed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// One exercise at a time.
    #[default]
    Single,
    /// Exercises alternate set by set.
    Superset,
    /// Exercises run back to back as rounds.
    Circuit,
}

crate::codes!(BlockKind {
    Single = 1,
    Superset = 2,
    Circuit = 3,
});

/// How an item progresses between sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Progression {
    /// No automatic progression.
    #[default]
    None,
    /// Add reps up to the top of the range, then load.
    DoubleProgression,
    /// Add a fixed load each session.
    LinearLoad,
    /// Adjust load to hit the effort target.
    EffortBased,
}

crate::codes!(Progression {
    None = 1,
    DoubleProgression = 2,
    LinearLoad = 3,
    EffortBased = 4,
});

/// Effort target of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffortTarget {
    /// Reps in reserve.
    Rir(Rir),
    /// Perceived exertion.
    Rpe(Rpe),
}

/// One exercise with its targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineItem {
    /// Stable id across versions.
    pub id: RoutineItemId,
    /// Exercise.
    pub exercise: ExerciseId,
    /// Working sets.
    pub sets: u16,
    /// Rep range (`min ..= max`); equal bounds for a fixed count.
    pub reps: Option<(u16, u16)>,
    /// Effort target.
    pub effort: Option<EffortTarget>,
    /// Rest after each set.
    pub rest: Option<Duration>,
    /// Starting load.
    pub load: Option<Mass>,
    /// Progression rule.
    pub progression: Progression,
    /// Load step for load-based progressions.
    pub step: Option<Mass>,
}

/// Exercises performed together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutineBlock {
    /// How they are performed.
    pub kind: BlockKind,
    /// Rest after the block (round).
    pub rest: Option<Duration>,
    /// Items, in order.
    pub items: Vec<RoutineItem>,
}

/// One training day of a routine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutineDay {
    /// Day name ("Empuje", "Piernas").
    pub name: String,
    /// Blocks, in order.
    pub blocks: Vec<RoutineBlock>,
}

/// The content of one routine version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutineContent {
    /// Days, in order.
    pub days: Vec<RoutineDay>,
}

impl RoutineContent {
    /// Every item, in order.
    pub fn items(&self) -> impl Iterator<Item = &RoutineItem> + '_ {
        self.days
            .iter()
            .flat_map(|day| &day.blocks)
            .flat_map(|block| &block.items)
    }
}

impl RoutineContent {
    /// The content without loads and load steps: what a share link that
    /// does not include weights hands out.
    #[must_use]
    pub fn without_loads(&self) -> Self {
        let mut content = self.clone();
        for day in &mut content.days {
            for block in &mut day.blocks {
                for item in &mut block.items {
                    item.load = None;
                    item.step = None;
                }
            }
        }
        content
    }
}

/// Marker for share link ids.
#[derive(Debug, Clone, Copy)]
pub struct RoutineShareMarker(std::convert::Infallible);

/// Identifier of a share link.
pub type RoutineShareId = Id<RoutineShareMarker>;

/// What the receiver of a share link gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShareMode {
    /// A copy: later changes are not offered.
    Copy,
    /// Follows: new versions are offered.
    Follow,
}

crate::codes!(ShareMode { Copy = 1, Follow = 2 });

/// A share link (link or QR). Shares only the routine: never history or
/// body data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutineShare {
    /// Routine shared.
    pub routine: RoutineId,
    /// Copy or follow.
    pub mode: ShareMode,
    /// Whether loads travel with it.
    pub include_loads: bool,
    /// When it was created.
    pub created_at: jiff::Timestamp,
    /// When it stops working, if ever.
    pub expires_at: Option<jiff::Timestamp>,
    /// When it was revoked.
    pub revoked_at: Option<jiff::Timestamp>,
}

impl RoutineShare {
    /// Whether the link works at `now`.
    #[must_use]
    pub fn is_active(&self, now: jiff::Timestamp) -> bool {
        self.revoked_at.is_none() && self.expires_at.is_none_or(|expires| now < expires)
    }
}

/// How much of a routine version was done over a period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineAdherence {
    /// Per item, in routine order: `(item, planned sets, done sets)`.
    pub items: Vec<(RoutineItemId, u16, u16)>,
    /// Days of the routine with at least one item logged.
    pub days_done: u16,
    /// Days in the routine.
    pub days: u16,
    /// Done sets over planned sets, basis points (capped at 10 000 per
    /// item so extra sets on one item do not hide a skipped one).
    pub sets_bp: u16,
}

impl RoutineAdherence {
    /// Compare `content` with the working sets logged against its items
    /// (`done`: sets per item; warm-ups excluded by the caller).
    #[must_use]
    pub fn compute(
        content: &RoutineContent,
        done: &std::collections::BTreeMap<RoutineItemId, u16>,
    ) -> Self {
        let mut items = Vec::new();
        let mut days_done = 0_u16;
        let (mut planned_total, mut done_total) = (0_u32, 0_u32);
        for day in &content.days {
            let mut any = false;
            for item in day.blocks.iter().flat_map(|block| &block.items) {
                let logged = done.get(&item.id).copied().unwrap_or(0);
                any |= logged > 0;
                planned_total += u32::from(item.sets);
                done_total += u32::from(logged.min(item.sets));
                items.push((item.id, item.sets, logged));
            }
            days_done += u16::from(any);
        }
        let sets_bp = (done_total * 10_000)
            .checked_div(planned_total)
            .map_or(0, |bp| u16::try_from(bp).unwrap_or(10_000));
        Self {
            items,
            days_done,
            days: u16::try_from(content.days.len()).unwrap_or(u16::MAX),
            sets_bp,
        }
    }
}
