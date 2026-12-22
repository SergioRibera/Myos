//! Exercise suggestions for a deficit or an imbalance.
//!
//! A ranking heuristic, not a prediction: candidates are the resistance
//! exercises that work the short side, that the user can do with the
//! equipment they have and at their level. They are ranked by how much of
//! a set lands on the target, minus what lands on muscles that already
//! have plenty (the long side of an imbalance, muscles above their upper
//! bound), plus a bonus for exercises the user already does (known
//! technique, the easiest change is a set more). Every candidate carries
//! the reasons behind its place, as typed values the UI localizes.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::analysis::{BalancePair, Finding, InputKey, Rule, Subject};
use crate::equipment::EquipmentSet;
use crate::exercise::{Exercise, ExerciseId, Modality};
use crate::movement::MovementPattern;
use crate::muscle::{Muscle, Share};
use crate::profile::Level;

/// What a suggestion should train more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// A muscle.
    Muscle(Muscle),
    /// A movement pattern (vertical pulls for a vertical imbalance).
    Pattern(MovementPattern),
}

/// What to look for, and what to spare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The short side.
    pub target: Target,
    /// Muscles that should not get more (the long side of an imbalance,
    /// muscles above their upper bound).
    pub avoid: Vec<Muscle>,
}

impl Request {
    /// The request a finding calls for; `None` for findings an exercise
    /// does not answer (excess, spikes, frequency, plan hints, asymmetry,
    /// which is answered by more work on the weaker side of what the user
    /// already does).
    #[must_use]
    pub fn for_finding(finding: &Finding) -> Option<Self> {
        let (target, avoid) = match (finding.rule, finding.subject) {
            (Rule::VolumeBelowMin, Subject::Muscle(muscle)) => (Target::Muscle(muscle), vec![]),
            (Rule::BalanceHorizontalPushPull, _) => {
                (Target::Muscle(Muscle::UpperBack), vec![Muscle::Chest])
            }
            (Rule::BalanceDeltoids, _) => (
                Target::Muscle(Muscle::RearDeltoids),
                vec![Muscle::FrontDeltoids],
            ),
            (Rule::BalanceQuadsHamstrings, _) => {
                (Target::Muscle(Muscle::Hamstrings), vec![Muscle::Quadriceps])
            }
            (Rule::BalanceVerticalPushPull, _) => {
                (Target::Pattern(MovementPattern::VerticalPull), vec![])
            }
            (Rule::BalanceTrunk, Subject::Pair(BalancePair::Trunk)) => {
                if finding.input(InputKey::SideA).unwrap_or(0) <= 0 {
                    (Target::Muscle(Muscle::Abs), vec![])
                } else {
                    (Target::Muscle(Muscle::LowerBack), vec![])
                }
            }
            (
                Rule::VolumeBelowMin
                | Rule::BalanceTrunk
                | Rule::VolumeAboveUpper
                | Rule::VolumeWellAboveUpper
                | Rule::PhaseVolumeAbove
                | Rule::VolumeSpike
                | Rule::AsymmetryVolume
                | Rule::AsymmetryOneRepMax
                | Rule::SessionCeiling
                | Rule::StrengthSessionSets
                | Rule::StrengthFrequency
                | Rule::HealthFrequency
                | Rule::SessionsForTarget
                | Rule::TaperIntensityDrop
                | Rule::DeloadDue
                | Rule::EffortRising,
                _,
            ) => return None,
        };
        Some(Self { target, avoid })
    }
}

/// What the user can do and already does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Situation {
    /// Equipment available; `None` when the user has not said (no filter).
    pub equipment: Option<EquipmentSet>,
    /// Training level.
    pub level: Level,
    /// Sessions in which the user did each exercise recently.
    pub familiar: BTreeMap<ExerciseId, u32>,
}

/// Why a candidate ranks where it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Share of a set credited to the target muscle.
    Targets {
        /// Muscle.
        muscle: Muscle,
        /// Share.
        share: Share,
    },
    /// Has the target movement pattern.
    Pattern(MovementPattern),
    /// The user did it in this many recent sessions.
    AlreadyInTraining {
        /// Sessions.
        sessions: u32,
    },
    /// Needs only equipment the user has (or none).
    FitsEquipment,
    /// The user has not said what equipment they have.
    EquipmentUnknown,
    /// Share of the replaced exercise's set that it reproduces on the same
    /// muscles (substitutes).
    Similar {
        /// Share.
        share: Share,
    },
    /// Also loads a muscle that should not get more.
    AlsoLoads {
        /// Muscle.
        muscle: Muscle,
        /// Share.
        share: Share,
    },
}

/// One ranked exercise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Exercise.
    pub exercise: ExerciseId,
    /// Score in basis points (higher first): target share, minus half the
    /// largest share on an avoided muscle, plus a quarter for familiar
    /// exercises.
    pub score: i32,
    /// Why.
    pub reasons: Vec<Reason>,
}

/// Bonus for an exercise the user already does (basis points).
const FAMILIAR_BONUS: i32 = 2_500;

fn share_on(exercise: &Exercise, muscle: Muscle) -> Share {
    exercise
        .targets
        .iter()
        .filter(|target| target.muscle == muscle)
        .map(crate::muscle::MuscleTarget::share)
        .max()
        .unwrap_or(Share::NONE)
}

fn points(share: Share) -> i32 {
    i32::from(share.basis_points())
}

/// Candidates for `request`, best first, at most `limit`.
#[must_use]
pub fn rank<'a>(
    exercises: impl IntoIterator<Item = &'a Exercise>,
    request: &Request,
    situation: &Situation,
    limit: usize,
) -> Vec<Candidate> {
    let mut ranked: Vec<(Candidate, i32, u32)> = exercises
        .into_iter()
        .filter_map(|exercise| score(exercise, request, situation))
        .collect();
    ranked.sort_by_key(|(candidate, target, familiar)| {
        (
            Reverse(candidate.score),
            Reverse(*target),
            Reverse(*familiar),
            candidate.exercise,
        )
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(candidate, _, _)| candidate)
        .collect()
}

/// `(candidate, target points, familiar sessions)`; `None` when the
/// exercise is not a candidate.
fn score(
    exercise: &Exercise,
    request: &Request,
    situation: &Situation,
) -> Option<(Candidate, i32, u32)> {
    if !matches!(
        exercise.modality,
        Modality::Strength | Modality::Calisthenics
    ) {
        return None;
    }
    if exercise.level.is_some_and(|level| level > situation.level) {
        return None;
    }
    let mut reasons = Vec::new();
    let target = match request.target {
        Target::Muscle(muscle) => {
            let share = share_on(exercise, muscle);
            if share == Share::NONE {
                return None;
            }
            reasons.push(Reason::Targets { muscle, share });
            points(share)
        }
        Target::Pattern(pattern) => {
            if !exercise.movement.contains(pattern) {
                return None;
            }
            reasons.push(Reason::Pattern(pattern));
            points(Share::FULL)
        }
    };
    match situation.equipment {
        Some(available) if !exercise.equipment.is_subset(available) => return None,
        Some(_) => reasons.push(Reason::FitsEquipment),
        None => reasons.push(Reason::EquipmentUnknown),
    }
    let mut penalty = 0;
    for &muscle in &request.avoid {
        let share = share_on(exercise, muscle);
        if share > Share::NONE {
            reasons.push(Reason::AlsoLoads { muscle, share });
            penalty = penalty.max(points(share) / 2);
        }
    }
    let familiar = situation.familiar.get(&exercise.id).copied().unwrap_or(0);
    let bonus = if familiar > 0 {
        reasons.push(Reason::AlreadyInTraining { sessions: familiar });
        FAMILIAR_BONUS
    } else {
        0
    };
    let score = target - penalty + bonus;
    (score > 0).then_some({
        (
            Candidate {
                exercise: exercise.id,
                score,
                reasons,
            },
            target,
            familiar,
        )
    })
}

/// Least share of the replaced exercise's muscle work a substitute must
/// reproduce.
pub const MIN_SIMILARITY: Share = Share::HALF;
/// Bonus for a substitute with a movement pattern in common (basis points).
const PATTERN_BONUS: i32 = 1_000;

/// Exercises that can replace `original`, best first.
///
/// For an exercise the equipment at hand does not allow: same kind of
/// exercise, at least
/// [`MIN_SIMILARITY`] of its muscle work on the same muscles (Σ min of
/// the two shares over Σ of the original's), doable with the equipment and
/// at the level, best first. Ranked by similarity, plus a bonus for a
/// shared movement pattern and for exercises the user already does.
#[must_use]
pub fn substitutes<'a>(
    original: &Exercise,
    exercises: impl IntoIterator<Item = &'a Exercise>,
    situation: &Situation,
    limit: usize,
) -> Vec<Candidate> {
    let strength = |modality| matches!(modality, Modality::Strength | Modality::Calisthenics);
    let total: i32 = original
        .targets
        .iter()
        .map(|target| points(target.share()))
        .sum();
    if total == 0 {
        return Vec::new();
    }
    let mut ranked: Vec<(Candidate, i32)> = exercises
        .into_iter()
        .filter(|exercise| exercise.id != original.id)
        .filter(|exercise| {
            exercise.modality == original.modality
                || (strength(exercise.modality) && strength(original.modality))
        })
        .filter(|exercise| exercise.level.is_none_or(|level| level <= situation.level))
        .filter_map(|exercise| {
            let mut reasons = Vec::new();
            match situation.equipment {
                Some(available) if !exercise.equipment.is_subset(available) => return None,
                Some(_) => reasons.push(Reason::FitsEquipment),
                None => reasons.push(Reason::EquipmentUnknown),
            }
            let common: i32 = original
                .targets
                .iter()
                .map(|target| points(target.share()).min(points(share_on(exercise, target.muscle))))
                .sum();
            let similarity = u16::try_from(common * 10_000 / total).unwrap_or(0);
            let share = Share::from_basis_points(similarity)?;
            if share < MIN_SIMILARITY {
                return None;
            }
            reasons.insert(0, Reason::Similar { share });
            let mut score = points(share);
            if let Some(pattern) = original
                .movement
                .iter()
                .find(|pattern| exercise.movement.contains(*pattern))
            {
                reasons.push(Reason::Pattern(pattern));
                score += PATTERN_BONUS;
            }
            let familiar = situation.familiar.get(&exercise.id).copied().unwrap_or(0);
            if familiar > 0 {
                reasons.push(Reason::AlreadyInTraining { sessions: familiar });
                score += FAMILIAR_BONUS;
            }
            Some((
                Candidate {
                    exercise: exercise.id,
                    score,
                    reasons,
                },
                points(share),
            ))
        })
        .collect();
    ranked.sort_by_key(|(candidate, similarity)| {
        (
            Reverse(candidate.score),
            Reverse(*similarity),
            candidate.exercise,
        )
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(candidate, _)| candidate)
        .collect()
}
