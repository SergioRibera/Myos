//! Personal records, detected over the logged sets.
//!
//! A record is the best value of one [`RecordKind`] for one exercise (and
//! side, and key: a rep count, a load, a distance band). Records are derived
//! data: [`RecordModel::progress`] walks the history in order and returns
//! every improvement, so the cache can be rebuilt from the raw sets and a
//! new model version recomputes them all. The estimated one-rep max uses
//! [`crate::strength::OneRepMax`] (Epley with reps in reserve, cited in
//! `docs/science/records.md`).

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;

use crate::exercise::{ExerciseId, Modality};
use crate::session::{SessionId, SetId, SetKind, SetRecord, Side};
use crate::strength::OneRepMax;

/// Version of the record rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RecordModel {
    /// Kinds, bands and exclusions of `docs/science/records.md` §2.
    #[default]
    V1,
}

crate::codes!(RecordModel { V1 = 1 });

/// What a record measures. Codes are stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RecordKind {
    /// Best estimated one-rep max (grams).
    OneRepMax,
    /// Heaviest load for a rep count (key: reps; grams).
    HeaviestForReps,
    /// Most reps at a load (key: grams; reps).
    MostRepsAtLoad,
    /// Most volume (load × reps) in one session (gram-reps).
    SessionVolume,
    /// Most reps in a set without external load.
    MostReps,
    /// Longest hold without reps (ms).
    LongestHold,
    /// Longest distance in one set (meters).
    LongestDistance,
    /// Longest cardio or swimming set (ms).
    LongestDuration,
    /// Fastest pace in a distance band (key: band's lower bound in meters;
    /// ms per km for cardio, ms per 100 m for swimming; lower is better).
    FastestPace,
}

crate::codes!(RecordKind {
    OneRepMax = 1,
    HeaviestForReps = 2,
    MostRepsAtLoad = 3,
    SessionVolume = 4,
    MostReps = 5,
    LongestHold = 6,
    LongestDistance = 7,
    LongestDuration = 8,
    FastestPace = 9,
});

impl RecordKind {
    /// Whether a lower value is better.
    #[must_use]
    pub const fn lower_is_better(self) -> bool {
        matches!(self, Self::FastestPace)
    }
}

/// Distance bands of cardio paces (meters, lower bounds): 1 km, 5 km,
/// 10 km, half and full marathon.
pub const CARDIO_BANDS: [u32; 5] = [1_000, 5_000, 10_000, 21_097, 42_195];
/// Distance bands of swimming paces (meters): the pool racing distances.
pub const SWIM_BANDS: [u32; 6] = [50, 100, 200, 400, 800, 1_500];
/// Highest rep count with its own heaviest-load record.
pub const MAX_REPS_KEY: u16 = 20;

/// What identifies a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordKey {
    /// Exercise.
    pub exercise: ExerciseId,
    /// Kind.
    pub kind: RecordKind,
    /// Side the set trained.
    pub side: Side,
    /// Rep count, load in grams or band, by kind; 0 when the kind has none.
    pub key: i64,
}

/// A record, or one improvement of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    /// What it is a record of.
    pub key: RecordKey,
    /// Value in the kind's unit.
    pub value: i64,
    /// Set that produced it (the session's last set for session volume).
    pub set: SetId,
    /// Session of that set.
    pub session: SessionId,
    /// Training day.
    pub day: Date,
    /// The value rests on an assumption (no effort rating for a 1RM).
    pub estimated: bool,
}

/// One logged set as the record rules read it.
#[derive(Debug, Clone, Copy)]
pub struct RecordSet<'a> {
    /// Set id.
    pub set: SetId,
    /// Session id.
    pub session: SessionId,
    /// Training day.
    pub day: Date,
    /// Session start, to order sessions of the same day.
    pub started_at: Timestamp,
    /// Position in the session.
    pub position: i64,
    /// What was logged.
    pub record: &'a SetRecord,
    /// Modality of the exercise, when known.
    pub modality: Option<Modality>,
}

/// One candidate value of a set.
struct Candidate {
    key: RecordKey,
    value: i64,
    estimated: bool,
}

fn band(bands: &[u32], meters: u32) -> Option<u32> {
    bands.iter().rev().find(|&&lower| meters >= lower).copied()
}

fn ms(duration: std::time::Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[expect(clippy::too_many_lines, reason = "one table of kinds per modality")]
fn candidates(set: &RecordSet<'_>) -> Vec<Candidate> {
    let record = set.record;
    let mut out = Vec::new();
    if record.kind == SetKind::Warmup {
        return out;
    }
    let mut push = |kind, side, key, value, estimated| {
        out.push(Candidate {
            key: RecordKey {
                exercise: record.exercise,
                kind,
                side,
                key,
            },
            value,
            estimated,
        });
    };
    let timed = record.distance.is_some()
        || matches!(set.modality, Some(Modality::Cardio | Modality::Swimming));
    if timed {
        let swim = set.modality == Some(Modality::Swimming);
        if let Some(distance) = record.distance.filter(|distance| distance.meters() > 0) {
            push(
                RecordKind::LongestDistance,
                Side::Both,
                0,
                i64::from(distance.meters()),
                false,
            );
            if let Some(duration) = record.duration.filter(|duration| !duration.is_zero()) {
                let (bands, per): (&[u32], f64) = if swim {
                    (&SWIM_BANDS, 100.0)
                } else {
                    (&CARDIO_BANDS, 1_000.0)
                };
                if let Some(lower) = band(bands, distance.meters()) {
                    #[expect(
                        clippy::cast_precision_loss,
                        clippy::cast_possible_truncation,
                        reason = "paces are far inside i64"
                    )]
                    let pace =
                        (ms(duration) as f64 * per / f64::from(distance.meters())).round() as i64;
                    push(
                        RecordKind::FastestPace,
                        Side::Both,
                        i64::from(lower),
                        pace,
                        false,
                    );
                }
            }
        }
        if let Some(duration) = record.duration.filter(|duration| !duration.is_zero()) {
            push(
                RecordKind::LongestDuration,
                Side::Both,
                0,
                ms(duration),
                false,
            );
        }
        return out;
    }
    let side = record.side;
    let load = record.load.filter(|load| load.grams() > 0);
    let reps = record.reps.filter(|reps| *reps > 0);
    match (load, reps) {
        (Some(load), Some(reps)) => {
            if let Some(estimate) = OneRepMax::estimate(record) {
                #[expect(clippy::cast_possible_truncation, reason = "bounded estimates")]
                let grams = (estimate.kg * 1_000.0).round() as i64;
                push(
                    RecordKind::OneRepMax,
                    side,
                    0,
                    grams,
                    estimate.effort_assumed,
                );
            }
            if reps <= MAX_REPS_KEY {
                push(
                    RecordKind::HeaviestForReps,
                    side,
                    i64::from(reps),
                    i64::from(load.grams()),
                    false,
                );
            }
            push(
                RecordKind::MostRepsAtLoad,
                side,
                i64::from(load.grams()),
                i64::from(reps),
                false,
            );
        }
        (None, Some(reps)) => push(RecordKind::MostReps, side, 0, i64::from(reps), false),
        (_, None) => {
            if let Some(duration) = record.duration.filter(|duration| !duration.is_zero()) {
                push(RecordKind::LongestHold, side, 0, ms(duration), false);
            }
        }
    }
    out
}

const fn better(kind: RecordKind, value: i64, best: i64) -> bool {
    if kind.lower_is_better() {
        value < best
    } else {
        value > best
    }
}

impl RecordModel {
    /// Every improvement in `sets`, in training order (day, session start,
    /// position): the first value of a key is a record, and every later
    /// strictly better value another one. Session volume is evaluated once
    /// per session, at its last set of the exercise.
    #[must_use]
    pub fn progress(self, sets: &[RecordSet<'_>]) -> Vec<Record> {
        match self {
            Self::V1 => progress_v1(sets),
        }
    }
}

fn progress_v1(sets: &[RecordSet<'_>]) -> Vec<Record> {
    let mut ordered: Vec<&RecordSet<'_>> = sets.iter().collect();
    ordered.sort_by_key(|set| (set.day, set.started_at, set.session, set.position, set.set));
    let mut best: BTreeMap<RecordKey, i64> = BTreeMap::new();
    let mut out = Vec::new();
    let mut offer = |candidate: Candidate, set: &RecordSet<'_>, out: &mut Vec<Record>| {
        let improves = best
            .get(&candidate.key)
            .is_none_or(|&current| better(candidate.key.kind, candidate.value, current));
        if improves {
            best.insert(candidate.key, candidate.value);
            out.push(Record {
                key: candidate.key,
                value: candidate.value,
                set: set.set,
                session: set.session,
                day: set.day,
                estimated: candidate.estimated,
            });
        }
    };
    let mut index = 0;
    while let Some(first) = ordered.get(index) {
        // One session at a time: per-set kinds in order, then its volume.
        let session = first.session;
        let mut volume: BTreeMap<(ExerciseId, Side), (i64, &RecordSet<'_>)> = BTreeMap::new();
        while let Some(set) = ordered.get(index).filter(|set| set.session == session) {
            for candidate in candidates(set) {
                offer(candidate, set, &mut out);
            }
            let record = set.record;
            let strength = record.distance.is_none()
                && !matches!(set.modality, Some(Modality::Cardio | Modality::Swimming));
            if strength
                && record.kind != SetKind::Warmup
                && let (Some(load), Some(reps)) = (record.load, record.reps)
                && load.grams() > 0
                && reps > 0
            {
                let entry = volume
                    .entry((record.exercise, record.side))
                    .or_insert((0, set));
                entry.0 = entry
                    .0
                    .saturating_add(i64::from(load.grams()) * i64::from(reps));
                entry.1 = set;
            }
            index += 1;
        }
        let mut totals: Vec<_> = volume.into_iter().collect();
        totals.sort_by_key(|(_, (_, set))| set.position);
        for ((exercise, side), (total, set)) in totals {
            offer(
                Candidate {
                    key: RecordKey {
                        exercise,
                        kind: RecordKind::SessionVolume,
                        side,
                        key: 0,
                    },
                    value: total,
                    estimated: false,
                },
                set,
                &mut out,
            );
        }
    }
    out
}

/// The current record of every key in `progress` (its last improvement).
#[must_use]
pub fn current(progress: &[Record]) -> Vec<Record> {
    let mut latest: BTreeMap<RecordKey, Record> = BTreeMap::new();
    for record in progress {
        latest.insert(record.key, *record);
    }
    latest.into_values().collect()
}
