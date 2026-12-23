//! Routines: templates of days, blocks and exercise targets.
//!
//! A routine's content is immutable once saved as a version; editing saves a
//! new version, so two devices (or a professional and a client) never merge
//! half-edits of the same plan.

use std::time::Duration;

use crate::exercise::{ExerciseId, ExerciseLookup};
use crate::id::Id;
use crate::muscle::{Muscle, MuscleRole};
use crate::session::{Rir, Rpe};
use crate::units::Mass;

/// Identifier of a routine (its head, stable across versions).
pub type RoutineId = Id<Routine>;

/// Identifier of one saved version of a routine.
pub type RoutineVersionId = Id<RoutineContent>;

/// Identifier of an item inside a routine, stable across versions so logged
/// sets can point at what they fulfilled.
pub type RoutineItemId = Id<RoutineItem>;

/// Identifier of a day inside a routine, stable across versions so a
/// session can say which day it followed.
pub type RoutineDayId = Id<RoutineDay>;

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
    /// What to keep in mind ("pausa abajo", "agarre neutro").
    pub note: Option<String>,
}

impl RoutineItem {
    /// `sets` working sets of `exercise` with no other target.
    #[must_use]
    pub fn new(exercise: ExerciseId, sets: u16) -> Self {
        Self {
            id: Id::generate(),
            exercise,
            sets,
            reps: None,
            effort: None,
            rest: None,
            load: None,
            progression: Progression::None,
            step: None,
            note: None,
        }
    }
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineDay {
    /// Stable id across versions.
    pub id: RoutineDayId,
    /// Day name ("Empuje", "Piernas").
    pub name: String,
    /// Blocks, in order.
    pub blocks: Vec<RoutineBlock>,
    /// Weekdays it is planned for; empty when the routine is followed in
    /// order, whatever the day.
    pub weekdays: Weekdays,
}

/// Weekdays of the week, as a set (Monday bit 0 to Sunday bit 6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Weekdays(u8);

impl Weekdays {
    /// Every weekday.
    pub const ALL: Self = Self(0x7f);

    /// The set of `bits`; `None` when a bit past Sunday is set.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::ALL.0 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// The bits, Monday at bit 0.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether no weekday is in it.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    const fn bit(day: jiff::civil::Weekday) -> u8 {
        // 0 (Monday) ..= 6 (Sunday): the shift stays inside the byte.
        1 << day.to_monday_zero_offset().unsigned_abs()
    }

    /// Whether `day` is in it.
    #[must_use]
    pub const fn contains(self, day: jiff::civil::Weekday) -> bool {
        self.0 & Self::bit(day) != 0
    }

    /// The set with `day` added.
    #[must_use]
    pub const fn with(self, day: jiff::civil::Weekday) -> Self {
        Self(self.0 | Self::bit(day))
    }

    /// The set with `day` in or out.
    #[must_use]
    pub const fn toggled(self, day: jiff::civil::Weekday) -> Self {
        Self(self.0 ^ Self::bit(day))
    }

    /// Both sets together.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The weekdays in it, Monday first.
    pub fn iter(self) -> impl Iterator<Item = jiff::civil::Weekday> {
        (0..7_i8).filter_map(move |offset| {
            let day = jiff::civil::Weekday::from_monday_zero_offset(offset).ok()?;
            self.contains(day).then_some(day)
        })
    }
}

impl FromIterator<jiff::civil::Weekday> for Weekdays {
    fn from_iter<I: IntoIterator<Item = jiff::civil::Weekday>>(days: I) -> Self {
        days.into_iter().fold(Self::default(), Self::with)
    }
}

/// The content of one routine version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutineContent {
    /// Days, in order.
    pub days: Vec<RoutineDay>,
}

impl RoutineContent {
    /// Weekdays any of its days is planned for.
    #[must_use]
    pub fn planned_weekdays(&self) -> Weekdays {
        self.days
            .iter()
            .fold(Weekdays::default(), |all, day| all.union(day.weekdays))
    }

    /// The first day planned for `weekday`, if any.
    #[must_use]
    pub fn day_on(&self, weekday: jiff::civil::Weekday) -> Option<&RoutineDay> {
        self.days.iter().find(|day| day.weekdays.contains(weekday))
    }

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

/// Longest routine or day name, in characters.
pub const MAX_NAME_CHARS: usize = 120;
/// Longest item note, in characters.
pub const MAX_NOTE_CHARS: usize = 500;

/// Which way an item moves in a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Move {
    /// Toward the start of the day.
    Up,
    /// Toward the end of the day.
    Down,
}

/// Where an item sits in a day: its block and its place in the block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemPlace {
    /// Block index.
    pub block: usize,
    /// Index inside the block.
    pub index: usize,
}

impl RoutineDay {
    /// An empty day named `name` with a fresh id.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Id::generate(),
            name: name.into(),
            blocks: Vec::new(),
            weekdays: Weekdays::default(),
        }
    }

    /// Every item of the day, in order.
    pub fn items(&self) -> impl Iterator<Item = &RoutineItem> + '_ {
        self.blocks.iter().flat_map(|block| &block.items)
    }

    /// Where `item` is.
    #[must_use]
    pub fn place(&self, item: RoutineItemId) -> Option<ItemPlace> {
        self.blocks.iter().enumerate().find_map(|(block, items)| {
            items
                .items
                .iter()
                .position(|candidate| candidate.id == item)
                .map(|index| ItemPlace { block, index })
        })
    }

    /// The item `item`, to change its targets.
    pub fn item_mut(&mut self, item: RoutineItemId) -> Option<&mut RoutineItem> {
        self.blocks
            .iter_mut()
            .flat_map(|block| &mut block.items)
            .find(|candidate| candidate.id == item)
    }

    /// Append `items`, each in a block of its own.
    pub fn push(&mut self, items: impl IntoIterator<Item = RoutineItem>) {
        self.blocks
            .extend(items.into_iter().map(|item| RoutineBlock {
                kind: BlockKind::Single,
                rest: None,
                items: vec![item],
            }));
    }

    /// Remove `item`; a superset left with one exercise becomes a single
    /// block, an empty block goes away. `false` when it was not here.
    pub fn remove(&mut self, item: RoutineItemId) -> bool {
        let Some(place) = self.place(item) else {
            return false;
        };
        self.blocks[place.block].items.remove(place.index);
        self.tidy();
        true
    }

    /// Move `item` one step. A single block swaps with its neighbour block
    /// (a whole superset moves past it as one); inside a superset the item
    /// swaps with its neighbour, and at the superset's edge it leaves the
    /// superset to stand on its own just outside it. `false` when it cannot
    /// move further.
    pub fn move_item(&mut self, item: RoutineItemId, direction: Move) -> bool {
        let Some(place) = self.place(item) else {
            return false;
        };
        let len = self.blocks[place.block].items.len();
        let moved = if len == 1 {
            match direction {
                Move::Up if place.block > 0 => {
                    self.blocks.swap(place.block, place.block - 1);
                    true
                }
                Move::Down if place.block + 1 < self.blocks.len() => {
                    self.blocks.swap(place.block, place.block + 1);
                    true
                }
                Move::Up | Move::Down => false,
            }
        } else {
            match direction {
                Move::Up if place.index > 0 => {
                    self.blocks[place.block]
                        .items
                        .swap(place.index, place.index - 1);
                }
                Move::Down if place.index + 1 < len => {
                    self.blocks[place.block]
                        .items
                        .swap(place.index, place.index + 1);
                }
                Move::Up | Move::Down => {
                    let alone = self.blocks[place.block].items.remove(place.index);
                    let at = match direction {
                        Move::Up => place.block,
                        Move::Down => place.block + 1,
                    };
                    self.blocks.insert(
                        at,
                        RoutineBlock {
                            kind: BlockKind::Single,
                            rest: None,
                            items: vec![alone],
                        },
                    );
                }
            }
            true
        };
        self.tidy();
        moved
    }

    /// Move block `from` to position `to` (dragging a row; a superset moves
    /// as one). Out-of-range positions are clamped; `false` when nothing
    /// moved.
    pub fn move_block(&mut self, from: usize, to: usize) -> bool {
        if from >= self.blocks.len() {
            return false;
        }
        let to = to.min(self.blocks.len() - 1);
        if from == to {
            return false;
        }
        let block = self.blocks.remove(from);
        self.blocks.insert(to, block);
        true
    }

    /// Join block `block` with the next one into a superset. `false` when
    /// there is no next block.
    pub fn group_with_next(&mut self, block: usize) -> bool {
        if block + 1 >= self.blocks.len() {
            return false;
        }
        let next = self.blocks.remove(block + 1);
        let joined = &mut self.blocks[block];
        joined.items.extend(next.items);
        joined.kind = BlockKind::Superset;
        true
    }

    /// Split block `block` into one block per exercise. `false` when it
    /// already was a single exercise.
    pub fn ungroup(&mut self, block: usize) -> bool {
        let Some(joined) = self.blocks.get(block) else {
            return false;
        };
        if joined.items.len() < 2 {
            return false;
        }
        let joined = self.blocks.remove(block);
        for (offset, item) in joined.items.into_iter().enumerate() {
            self.blocks.insert(
                block + offset,
                RoutineBlock {
                    kind: BlockKind::Single,
                    rest: None,
                    items: vec![item],
                },
            );
        }
        true
    }

    /// Set equivalents the day's working sets give each muscle [estimate]:
    /// each item's sets times its exercise's share on the muscle
    /// (stabilizers count nothing), the way the starter routine counts its
    /// plan. Exercises `lookup` does not know count nothing. Largest first.
    #[must_use]
    pub fn planned_volume(&self, lookup: &(impl ExerciseLookup + ?Sized)) -> Vec<(Muscle, f64)> {
        let mut volume: std::collections::BTreeMap<Muscle, u64> = std::collections::BTreeMap::new();
        for item in self.items() {
            let Some(exercise) = lookup.exercise(item.exercise) else {
                continue;
            };
            for target in &exercise.targets {
                if target.role == MuscleRole::Stabilizer {
                    continue;
                }
                *volume.entry(target.muscle).or_default() +=
                    u64::from(item.sets) * u64::from(target.share().basis_points());
            }
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "set counts times basis points stay far below 2^52"
        )]
        let mut out: Vec<(Muscle, f64)> = volume
            .into_iter()
            .map(|(muscle, bp)| (muscle, bp as f64 / 10_000.0))
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    fn tidy(&mut self) {
        self.blocks.retain(|block| !block.items.is_empty());
        for block in &mut self.blocks {
            if block.items.len() == 1 {
                block.kind = BlockKind::Single;
            }
        }
    }
}

/// Something that keeps a routine from being saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoutineProblem {
    /// The routine has no name.
    NameEmpty,
    /// The name is longer than [`MAX_NAME_CHARS`].
    NameTooLong,
    /// The routine has no days.
    NoDays,
    /// A day has no exercises.
    EmptyDay(RoutineDayId),
    /// A day's name is longer than [`MAX_NAME_CHARS`].
    DayNameTooLong(RoutineDayId),
    /// An item's note is longer than [`MAX_NOTE_CHARS`].
    NoteTooLong(RoutineItemId),
    /// An item has no sets.
    NoSets(RoutineItemId),
    /// An item's rep range goes down.
    RepsReversed(RoutineItemId),
}

impl RoutineContent {
    /// Index of day `day`.
    #[must_use]
    pub fn day_index(&self, day: RoutineDayId) -> Option<usize> {
        self.days.iter().position(|candidate| candidate.id == day)
    }

    /// What keeps this content, saved as `name`, from being a routine one
    /// can follow; empty when it can be saved.
    #[must_use]
    pub fn problems(&self, name: &str) -> Vec<RoutineProblem> {
        let mut problems = Vec::new();
        let name_chars = name.trim().chars().count();
        if name_chars == 0 {
            problems.push(RoutineProblem::NameEmpty);
        } else if name_chars > MAX_NAME_CHARS {
            problems.push(RoutineProblem::NameTooLong);
        }
        if self.days.is_empty() {
            problems.push(RoutineProblem::NoDays);
        }
        for day in &self.days {
            if day.name.chars().count() > MAX_NAME_CHARS {
                problems.push(RoutineProblem::DayNameTooLong(day.id));
            }
            if day.blocks.iter().all(|block| block.items.is_empty()) {
                problems.push(RoutineProblem::EmptyDay(day.id));
            }
            for item in day.items() {
                if item.sets == 0 {
                    problems.push(RoutineProblem::NoSets(item.id));
                }
                if item.reps.is_some_and(|(min, max)| min > max) {
                    problems.push(RoutineProblem::RepsReversed(item.id));
                }
                if item
                    .note
                    .as_deref()
                    .is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS)
                {
                    problems.push(RoutineProblem::NoteTooLong(item.id));
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u128) -> RoutineItem {
        let mut item = RoutineItem::new(Id::from(uuid::Uuid::from_u128(n)), 3);
        item.id = Id::from(uuid::Uuid::from_u128(100 + n));
        item
    }

    fn order(day: &RoutineDay) -> Vec<(u128, BlockKind)> {
        day.blocks
            .iter()
            .flat_map(|block| {
                block
                    .items
                    .iter()
                    .map(move |item| (item.exercise.uuid().as_u128(), block.kind))
            })
            .collect()
    }

    #[test]
    fn supersets_group_move_as_one_and_split() {
        let mut day = RoutineDay::new("B");
        day.push([item(1), item(2), item(3), item(4)]);
        assert!(day.group_with_next(1));
        assert_eq!(
            order(&day),
            [
                (1, BlockKind::Single),
                (2, BlockKind::Superset),
                (3, BlockKind::Superset),
                (4, BlockKind::Single)
            ]
        );
        // A single block jumps the whole superset.
        assert!(day.move_item(item(4).id, Move::Up));
        assert_eq!(order(&day)[1], (4, BlockKind::Single));
        // Inside the superset the item swaps; at its edge it leaves.
        assert!(day.move_item(item(3).id, Move::Up));
        assert_eq!(
            order(&day)[2..4],
            [(3, BlockKind::Superset), (2, BlockKind::Superset)]
        );
        assert!(day.move_item(item(2).id, Move::Down));
        assert_eq!(
            order(&day),
            [
                (1, BlockKind::Single),
                (4, BlockKind::Single),
                (3, BlockKind::Single),
                (2, BlockKind::Single)
            ],
            "a superset of one is a single block again"
        );
        assert!(!day.move_item(item(1).id, Move::Up), "nowhere to go");
        assert!(day.group_with_next(0));
        assert!(day.move_block(0, 5), "a drag past the end lands last");
        assert_eq!(
            order(&day)[2..],
            [(1, BlockKind::Superset), (4, BlockKind::Superset)]
        );
        assert!(day.ungroup(2));
        assert!(!day.ungroup(2));
        assert!(day.remove(item(1).id));
        assert_eq!(day.items().count(), 3);
    }

    #[test]
    fn a_days_volume_counts_shares_and_skips_stabilizers() {
        use crate::muscle::MuscleTarget;
        let row = crate::exercise::Exercise {
            id: Id::from(uuid::Uuid::from_u128(1)),
            modality: crate::exercise::Modality::Strength,
            activity: None,
            targets: vec![
                MuscleTarget::new(Muscle::UpperBack, MuscleRole::Primary),
                MuscleTarget::new(Muscle::Biceps, MuscleRole::Secondary),
                MuscleTarget::new(Muscle::Abs, MuscleRole::Stabilizer),
            ],
            movement: crate::movement::MovementSet::EMPTY,
            equipment: crate::equipment::EquipmentSet::EMPTY,
            level: None,
        };
        let mut day = RoutineDay::new("B");
        day.push([item(1), item(9)]);
        let volume = day.planned_volume(&[row][..]);
        assert_eq!(
            volume.len(),
            2,
            "unknown exercises and stabilizers count nothing"
        );
        assert_eq!(volume[0], (Muscle::UpperBack, 3.0));
        assert!(volume[1].1 > 0.0 && volume[1].1 < 3.0);
    }

    #[test]
    fn problems_name_what_blocks_saving() {
        let mut content = RoutineContent::default();
        assert_eq!(
            content.problems(" "),
            [RoutineProblem::NameEmpty, RoutineProblem::NoDays]
        );
        let mut day = RoutineDay::new("A");
        let empty = day.id;
        content.days.push(day.clone());
        day = RoutineDay::new("B");
        let mut bad = item(1);
        bad.reps = Some((10, 8));
        bad.note = Some("x".repeat(MAX_NOTE_CHARS + 1));
        day.push([bad.clone()]);
        content.days.push(day);
        assert_eq!(
            content.problems("PPL"),
            [
                RoutineProblem::EmptyDay(empty),
                RoutineProblem::RepsReversed(bad.id),
                RoutineProblem::NoteTooLong(bad.id)
            ]
        );
    }
}

#[cfg(test)]
mod weekday_tests {
    use jiff::civil::Weekday;

    use super::Weekdays;

    #[test]
    fn weekdays_keep_monday_at_bit_zero() {
        let days: Weekdays = [Weekday::Sunday, Weekday::Monday].into_iter().collect();
        assert_eq!(days.bits(), 0b100_0001);
        assert_eq!(
            days.iter().collect::<Vec<_>>(),
            [Weekday::Monday, Weekday::Sunday]
        );
        assert!(days.toggled(Weekday::Monday).contains(Weekday::Sunday));
        assert!(!days.toggled(Weekday::Monday).contains(Weekday::Monday));
        assert_eq!(Weekdays::from_bits(0x80), None);
        assert_eq!(Weekdays::from_bits(0x7f), Some(Weekdays::ALL));
    }
}
