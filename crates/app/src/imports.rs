//! Workout history from another app's CSV export (Strong, Hevy or a
//! spreadsheet): read it, show what it holds with each exercise matched to
//! a Myos exercise, write what the user confirmed, and undo it.

use std::collections::HashMap;
use std::sync::Arc;

use jiff::civil::Date;
use myos_core::exercise::ExerciseId;
use myos_core::import::{ImportError, ImportPreview, ImportSource, ImportUnits};
use myos_store::{ImportBatchId, ImportReport};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::training::NamedExercise;

/// Candidates offered for each name in the file.
const CANDIDATES: u32 = 5;

/// Why a file cannot be imported at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFileProblem {
    /// Not text (UTF-8), or text the CSV reader cannot split.
    Unreadable,
    /// No column with the date or the exercise name: not an export this
    /// build reads.
    UnknownFormat,
    /// More rows or bytes than an import takes.
    TooLarge,
}

impl From<ImportError> for ImportFileProblem {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::MissingColumn(_) => Self::UnknownFormat,
            ImportError::TooLarge => Self::TooLarge,
            // Empty, an open quote, too wide, or kinds added later.
            _ => Self::Unreadable,
        }
    }
}

/// The file being imported; equal when the bytes hash the same.
#[derive(Clone)]
pub struct ImportFile {
    bytes: Arc<[u8]>,
    digest: [u8; 32],
}

impl ImportFile {
    fn new(bytes: Vec<u8>) -> Self {
        use sha2::Digest as _;
        let digest = sha2::Sha256::digest(&bytes).into();
        Self {
            bytes: bytes.into(),
            digest,
        }
    }
}

impl ImportFile {
    /// Its SHA-256 in hex: tells one file from another.
    #[must_use]
    pub fn id(&self) -> String {
        use std::fmt::Write as _;
        self.digest.iter().fold(String::new(), |mut text, byte| {
            let _infallible = write!(text, "{byte:02x}");
            text
        })
    }
}

// Manual: the bytes stay out of logs.
impl std::fmt::Debug for ImportFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportFile")
            .field("len", &self.bytes.len())
            .field("sha256", &self.id())
            .finish_non_exhaustive()
    }
}

impl PartialEq for ImportFile {
    fn eq(&self, other: &Self) -> bool {
        self.digest == other.digest
    }
}

impl Eq for ImportFile {}

/// One exercise name of the file and what it may be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameMatch {
    /// As written in the file.
    pub name: String,
    /// Sets of it in the file.
    pub sets: u32,
    /// Myos exercises it may be, best first (the user's own with the same
    /// name, then catalog matches).
    pub candidates: Vec<NamedExercise>,
}

/// What a file holds, before anything is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReview {
    /// The app that wrote it.
    pub source: ImportSource,
    /// Workouts and skipped rows.
    pub preview: ImportPreview,
    /// Each exercise name with its candidates, in the file's sorted order.
    pub names: Vec<NameMatch>,
    /// First and last day of its workouts.
    pub days: Option<(Date, Date)>,
    /// Sets over every workout.
    pub sets: u32,
    /// The file (kept to refuse importing it twice).
    pub file: ImportFile,
}

impl ImportReview {
    /// The first candidate of every name that has one: the matches a
    /// review starts from.
    #[must_use]
    pub fn suggested(&self) -> HashMap<String, ExerciseId> {
        self.names
            .iter()
            .filter_map(|name| {
                name.candidates
                    .first()
                    .map(|first| (name.name.clone(), first.id))
            })
            .collect()
    }
}

/// History import use cases.
#[derive(Debug)]
pub struct Imports<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Imports<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Read `bytes` (a CSV export) with the user's units for unit-less
    /// columns, and match each exercise name.
    ///
    /// # Errors
    ///
    /// [`AppError::ImportFile`] when the file is not one this build reads.
    pub fn review(&self, bytes: Vec<u8>) -> Result<ImportReview, AppError> {
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| AppError::ImportFile(ImportFileProblem::Unreadable))?;
        let text = text.trim_start_matches('\u{feff}');
        let source = myos_core::import::detect_source(text);
        let units = self.core.db.read("read preferences", |store| {
            let preferences = store.preferences()?;
            Ok(ImportUnits {
                mass: preferences.mass_unit,
                distance: preferences.distance_unit,
            })
        })?;
        let preview = myos_core::import::parse(text, None, units)
            .map_err(|error| AppError::ImportFile(error.into()))?;
        let mut sets_of: HashMap<&str, u32> = HashMap::new();
        for set in preview.workouts.iter().flat_map(|workout| &workout.sets) {
            *sets_of.entry(set.exercise.as_str()).or_default() += 1;
        }
        let language = self.core.language();
        // The catalog attached (or refreshed) before names are matched.
        self.core.refresh_derived()?;
        let names = self.core.db.read("match imported exercises", |store| {
            let candidates =
                store.exercise_candidates_for(&preview.exercises, &language, CANDIDATES)?;
            let ids: Vec<ExerciseId> = candidates.values().flatten().copied().collect();
            let display = store.exercise_names(&ids, &language)?;
            Ok(candidates
                .into_iter()
                .map(|(name, found)| NameMatch {
                    sets: sets_of.get(name.as_str()).copied().unwrap_or(0),
                    candidates: found
                        .into_iter()
                        .map(|id| NamedExercise {
                            id,
                            name: display.get(&id).cloned(),
                        })
                        .collect(),
                    name,
                })
                .collect())
        })?;
        let days = preview
            .workouts
            .first()
            .zip(preview.workouts.last())
            .map(|(first, last)| (first.start.date(), last.start.date()));
        let sets = u32::try_from(sets_of.values().map(|count| u64::from(*count)).sum::<u64>())
            .unwrap_or(u32::MAX);
        Ok(ImportReview {
            source,
            preview,
            names,
            days,
            sets,
            file: ImportFile::new(bytes),
        })
    }

    /// Write `review` with `matches` (name → exercise; names left out are
    /// not imported). Workouts starting when a session already does are
    /// skipped as duplicates; the same file twice is refused.
    ///
    /// # Errors
    ///
    /// A store error, `AlreadyImported` included.
    pub fn commit(
        &self,
        review: &ImportReview,
        matches: &HashMap<String, ExerciseId>,
    ) -> Result<ImportReport, AppError> {
        let offset = self.core.clock().offset_min();
        self.core.db.write("import workouts", |store| {
            store.import_workouts(
                &review.preview,
                matches,
                review.source,
                &review.file.bytes,
                offset,
            )
        })
    }

    /// Undo an import: its sessions are deleted.
    ///
    /// # Errors
    ///
    /// A store error.
    pub fn revert(&self, batch: ImportBatchId) -> Result<u32, AppError> {
        self.core
            .db
            .write("revert import", |store| store.revert_import(batch))
    }
}
