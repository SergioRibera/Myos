//! Workout history from other apps (CSV) and activities from wearables.
//!
//! CSV import is two steps. [`parse`] reads the file into an
//! [`ImportPreview`]: workouts with their sets, the exercise names to match
//! against Myos exercises, and the rows it skipped with why. Nothing is
//! written until the user reviewed the matches (`Store::import_workouts`).
//! Columns are found by their header names, so exports of Strong, Hevy or
//! a spreadsheet with recognizable headers read without a template; a
//! header that is not recognized can be mapped by hand ([`ColumnMap`]).
//!
//! Wearable activities carry an id from their platform; the same activity
//! from two platforms (a run on a Garmin also synced to Strava) is told
//! apart by [`overlaps`].

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use jiff::civil::{Date, DateTime, Time};

use crate::profile::{DistanceUnit, MassUnit};
use crate::session::{Effort, Rir, Rpe, SetKind, SetRecord};
use crate::units::{Distance, Mass};

/// Where imported data came from (`import_batch.source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImportSource {
    /// Strong app CSV export.
    Strong,
    /// Hevy CSV export.
    Hevy,
    /// Any spreadsheet with recognizable headers.
    Generic,
}

crate::codes!(ImportSource {
    Strong = 1,
    Hevy = 2,
    Generic = 3,
});

/// State of an import (`import_batch.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImportStatus {
    /// Written.
    Committed,
    /// Undone by the user (its sessions deleted).
    Reverted,
}

crate::codes!(ImportStatus {
    Committed = 1,
    Reverted = 2,
});

/// Wearable or health platform an activity came from
/// (`external_activity.source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActivitySource {
    /// Garmin Connect.
    Garmin,
    /// Strava.
    Strava,
    /// Apple Health.
    HealthKit,
    /// Android Health Connect.
    HealthConnect,
}

crate::codes!(ActivitySource {
    Garmin = 1,
    Strava = 2,
    HealthKit = 3,
    HealthConnect = 4,
});

/// What a CSV column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Column {
    /// Start of the workout (date, or date and time).
    Start,
    /// End of the workout.
    End,
    /// Workout name.
    Workout,
    /// Workout duration (`1h 2m`, `01:02:00`, seconds).
    Duration,
    /// Exercise name.
    Exercise,
    /// Set number within the exercise.
    SetOrder,
    /// Set type (warm-up, normal, failure, drop set).
    SetType,
    /// Load in a unit.
    Weight(Option<MassUnit>),
    /// Repetitions.
    Reps,
    /// Distance in a unit (`None`: the import's distance unit; meters when
    /// the header says so).
    Distance(Option<DistanceOrMeters>),
    /// Set duration in seconds.
    Seconds,
    /// RPE.
    Rpe,
    /// Reps in reserve.
    Rir,
    /// Set or exercise note.
    Notes,
    /// Ignored.
    Ignore,
}

/// A distance column's unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DistanceOrMeters {
    /// Kilometers or miles.
    Unit(DistanceUnit),
    /// Meters.
    Meters,
}

/// The column of each header, by position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnMap(pub Vec<Column>);

impl ColumnMap {
    /// Columns recognized by their header names (case and spaces
    /// ignored); unknown headers are ignored.
    #[must_use]
    pub fn from_header(header: &[String]) -> Self {
        Self(header.iter().map(|name| recognize(name)).collect())
    }

    fn at(&self, column: Column) -> Option<usize> {
        self.0.iter().position(|&candidate| candidate == column)
    }

    fn find(&self, matches: impl Fn(Column) -> bool) -> Option<(usize, Column)> {
        self.0
            .iter()
            .enumerate()
            .find(|&(_, &column)| matches(column))
            .map(|(at, &column)| (at, column))
    }
}

fn recognize(name: &str) -> Column {
    let key: String = name
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    match key.as_str() {
        "date" | "starttime" | "start" | "workoutdate" | "fecha" => Column::Start,
        "endtime" | "end" => Column::End,
        "workoutname" | "title" | "workout" | "rutina" => Column::Workout,
        "duration" | "workoutduration" | "duracion" => Column::Duration,
        "exercisename" | "exercisetitle" | "exercise" | "ejercicio" => Column::Exercise,
        "setorder" | "setindex" | "set" | "serie" => Column::SetOrder,
        "settype" | "tipo" => Column::SetType,
        "weight" | "peso" | "load" => Column::Weight(None),
        "weightkg" | "kg" => Column::Weight(Some(MassUnit::Kilogram)),
        "weightlbs" | "weightlb" | "lbs" | "lb" => Column::Weight(Some(MassUnit::Pound)),
        "reps" | "repetitions" | "repeticiones" => Column::Reps,
        "distance" | "distancia" => Column::Distance(None),
        "distancekm" | "km" => {
            Column::Distance(Some(DistanceOrMeters::Unit(DistanceUnit::Kilometer)))
        }
        "distancemiles" | "distancemi" | "miles" => {
            Column::Distance(Some(DistanceOrMeters::Unit(DistanceUnit::Mile)))
        }
        "distancem" | "meters" | "metros" => Column::Distance(Some(DistanceOrMeters::Meters)),
        "seconds" | "durationseconds" | "time" | "segundos" => Column::Seconds,
        "rpe" => Column::Rpe,
        "rir" => Column::Rir,
        "notes" | "exercisenotes" | "notas" | "note" => Column::Notes,
        _ => Column::Ignore,
    }
}

/// Units of the file's unit-less columns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportUnits {
    /// Weights.
    pub mass: MassUnit,
    /// Distances.
    pub distance: DistanceUnit,
}

/// One imported set, its exercise still a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedSet {
    /// Line of the file it came from (1 = the header).
    pub line: usize,
    /// Exercise name as written in the file.
    pub exercise: String,
    /// Set kind.
    pub kind: SetKind,
    /// Load.
    pub load: Option<Mass>,
    /// Reps.
    pub reps: Option<u16>,
    /// Effort.
    pub effort: Option<Effort>,
    /// Duration.
    pub duration: Option<Duration>,
    /// Distance.
    pub distance: Option<Distance>,
}

impl ImportedSet {
    /// The set as a record of `exercise`.
    #[must_use]
    pub const fn record(&self, exercise: crate::exercise::ExerciseId) -> SetRecord {
        let mut set = SetRecord::new(exercise).with_kind(self.kind);
        set.load = self.load;
        set.reps = self.reps;
        set.effort = self.effort;
        set.duration = self.duration;
        set.distance = self.distance;
        set
    }
}

/// One imported workout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedWorkout {
    /// Start, on the clock it was logged on.
    pub start: DateTime,
    /// End, when the file has it.
    pub end: Option<DateTime>,
    /// Name.
    pub name: Option<String>,
    /// Sets, in file order.
    pub sets: Vec<ImportedSet>,
}

/// Why a row was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowProblem {
    /// No start date the parser reads.
    Date,
    /// No exercise name.
    Exercise,
    /// A number that is not one, or outside what a set can hold.
    Value,
    /// Nothing to log (no weight, reps, distance or time above zero).
    Empty,
    /// Not a set (a rest timer row of a Strong export).
    NotASet,
}

/// What a file holds, before anything is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    /// Workouts, oldest first.
    pub workouts: Vec<ImportedWorkout>,
    /// Exercise names to match, sorted.
    pub exercises: BTreeSet<String>,
    /// Skipped rows: `(line number, why)`.
    pub skipped: Vec<(usize, RowProblem)>,
}

/// Why a file cannot be read at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImportError {
    /// Empty file.
    Empty,
    /// A quoted field never closes.
    Quote,
    /// No column holds the start date or the exercise name.
    MissingColumn(Column),
    /// More than [`MAX_ROWS`] rows or [`MAX_BYTES`] bytes.
    TooLarge,
    /// A row with more than [`MAX_COLUMNS`] fields, or a field longer than
    /// [`MAX_FIELD_CHARS`].
    TooWide,
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("the file is empty"),
            Self::Quote => f.write_str("a quoted field never closes"),
            Self::MissingColumn(column) => write!(f, "no {column:?} column"),
            Self::TooLarge => write!(f, "more than {MAX_ROWS} rows or {MAX_BYTES} bytes"),
            Self::TooWide => write!(
                f,
                "a row with more than {MAX_COLUMNS} fields or a field over {MAX_FIELD_CHARS} \
                 characters"
            ),
        }
    }
}

impl std::error::Error for ImportError {}

/// Most rows a file may have.
pub const MAX_ROWS: usize = 200_000;
/// Largest file read (Strong exports of years of training stay far below).
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// Most fields in a row.
pub const MAX_COLUMNS: usize = 64;
/// Longest field, in characters (a note).
pub const MAX_FIELD_CHARS: usize = 4_096;

/// Rows of a CSV text (RFC 4180 quoting; comma, semicolon or tab, whichever
/// the header line uses most), within [`MAX_BYTES`], [`MAX_ROWS`],
/// [`MAX_COLUMNS`] and [`MAX_FIELD_CHARS`].
pub fn rows(text: &str) -> Result<Vec<Vec<String>>, ImportError> {
    Ok(records(text)?.into_iter().map(|(_, row)| row).collect())
}

/// [`rows`] with the line each row starts on (1 = the first line).
fn records(text: &str) -> Result<Vec<(usize, Vec<String>)>, ImportError> {
    if text.len() > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().next().ok_or(ImportError::Empty)?;
    let delimiter = [',', ';', '\t']
        .into_iter()
        .max_by_key(|&candidate| first.matches(candidate).count())
        .unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut field_chars = 0_usize;
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut line = 1_usize;
    let mut row_line = 1_usize;
    let end_field = |row: &mut Vec<String>, field: &mut String, count: &mut usize| {
        row.push(std::mem::take(field));
        *count = 0;
        if row.len() > MAX_COLUMNS {
            Err(ImportError::TooWide)
        } else {
            Ok(())
        }
    };
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                field_chars += 1;
                chars.next();
            }
            (true, '"') => quoted = false,
            (false, '"') if field.is_empty() => quoted = true,
            (false, '\r') => {}
            (false, '\n') => {
                end_field(&mut row, &mut field, &mut field_chars)?;
                rows.push((row_line, std::mem::take(&mut row)));
                if rows.len() > MAX_ROWS {
                    return Err(ImportError::TooLarge);
                }
                line += 1;
                row_line = line;
            }
            (false, c) if c == delimiter => end_field(&mut row, &mut field, &mut field_chars)?,
            (_, c) => {
                if c == '\n' {
                    line += 1;
                }
                field.push(c);
                field_chars += 1;
            }
        }
        if field_chars > MAX_FIELD_CHARS {
            return Err(ImportError::TooWide);
        }
    }
    if quoted {
        return Err(ImportError::Quote);
    }
    if !field.is_empty() || !row.is_empty() {
        end_field(&mut row, &mut field, &mut field_chars)?;
        rows.push((row_line, row));
    }
    rows.retain(|(_, row)| row.iter().any(|field| !field.trim().is_empty()));
    if rows.is_empty() {
        return Err(ImportError::Empty);
    }
    Ok(rows)
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// A date-time as exports write it: `2026-05-11 18:30[:00]`,
/// `2026-05-11T18:30:00[Z|±hh:mm]` (the offset is dropped: the clock time
/// is what the user saw), `2026-05-11`, or `11 May 2026, 18:30`.
#[must_use]
pub fn parse_date_time(value: &str) -> Option<DateTime> {
    let value = value.trim();
    if let Some(parsed) = parse_iso(value) {
        return Some(parsed);
    }
    // `11 May 2026, 18:30`
    let (date, time) = value.split_once(',').unwrap_or((value, ""));
    let mut parts = date.split_whitespace();
    let day: i8 = parts.next()?.parse().ok()?;
    let month = parts.next()?.to_lowercase();
    let month = MONTHS.iter().position(|name| month.starts_with(name))?;
    let year: i16 = parts.next()?.parse().ok()?;
    let date = Date::new(year, i8::try_from(month + 1).ok()?, day).ok()?;
    Some(date.to_datetime(parse_time(time.trim()).unwrap_or(Time::midnight())))
}

fn parse_iso(value: &str) -> Option<DateTime> {
    let date_part = value.get(..10)?;
    let mut numbers = date_part.split('-');
    let year: i16 = numbers.next()?.parse().ok()?;
    let month: i8 = numbers.next()?.parse().ok()?;
    let day: i8 = numbers.next()?.parse().ok()?;
    let date = Date::new(year, month, day).ok()?;
    let rest = value.get(10..)?.trim_start_matches(['T', ' ']);
    let rest = rest.split(['Z', '+']).next().unwrap_or("").trim();
    // A trailing `-hh:mm` offset after the seconds.
    let rest = match rest.len() {
        len if len > 8 && rest.as_bytes().get(len - 6) == Some(&b'-') => &rest[..len - 6],
        _ => rest,
    };
    let time = if rest.is_empty() {
        Time::midnight()
    } else {
        parse_time(rest)?
    };
    Some(date.to_datetime(time))
}

fn parse_time(value: &str) -> Option<Time> {
    let mut parts = value.split(':');
    let hour: i8 = parts.next()?.trim().parse().ok()?;
    let minute: i8 = parts.next()?.trim().parse().ok()?;
    let second: i8 = match parts.next() {
        Some(second) => second.split('.').next()?.trim().parse().ok()?,
        None => 0,
    };
    Time::new(hour, minute, second, 0).ok()
}

/// A non-negative number; `Ok(None)` for an empty field.
fn number(value: &str) -> Result<Option<f64>, RowProblem> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    // Decimal commas are common in Spanish spreadsheets.
    let parsed: f64 = value
        .replace(',', ".")
        .parse()
        .map_err(|_| RowProblem::Value)?;
    if parsed.is_finite() && parsed >= 0.0 {
        Ok(Some(parsed))
    } else {
        Err(RowProblem::Value)
    }
}

/// What a "Set Order" field says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SetOrder {
    /// A position (or nothing): the set type column, if any, decides.
    Position,
    /// Strong's letters: `W` warm-up, `D` drop set, `F` failure.
    Kind(SetKind),
    /// A `Rest Timer` row of a Strong export: not a set.
    RestTimer,
}

impl SetOrder {
    fn read(value: &str) -> Self {
        let value = value.trim();
        if value.is_empty() || value.parse::<f64>().is_ok() {
            Self::Position
        } else if value.eq_ignore_ascii_case("rest timer") {
            Self::RestTimer
        } else {
            Self::Kind(set_kind(value))
        }
    }
}

fn set_kind(value: &str) -> SetKind {
    match value.trim().to_lowercase().as_str() {
        "warmup" | "warm-up" | "warm up" | "w" | "calentamiento" => SetKind::Warmup,
        "failure" | "f" | "fallo" => SetKind::Failure,
        "dropset" | "drop" | "drop set" | "d" => SetKind::Drop,
        _ => SetKind::Working,
    }
}

/// Seconds of `1h 2m`, `01:02:00`, `62:00` or `3720`.
fn duration_seconds(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if value.contains(':') {
        return value.split(':').try_fold(0_u64, |total, part| {
            total
                .checked_mul(60)?
                .checked_add(part.trim().parse::<u64>().ok()?)
        });
    }
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds);
    }
    let mut total = 0_u64;
    for part in value.split_whitespace() {
        let (amount, unit) = part.split_at(part.find(|c: char| !c.is_ascii_digit())?);
        let amount: u64 = amount.parse().ok()?;
        let seconds = match unit {
            "h" => amount.checked_mul(3_600)?,
            "m" | "min" => amount.checked_mul(60)?,
            "s" => amount,
            _ => return None,
        };
        total = total.checked_add(seconds)?;
    }
    Some(total)
}

/// Which app wrote `text`, from its header line: Hevy's snake-case
/// `start_time` and `exercise_title`, Strong's `Exercise Name` and `Set
/// Order`; anything else is a spreadsheet.
#[must_use]
pub fn detect_source(text: &str) -> ImportSource {
    let header = text
        .trim_start_matches('\u{feff}')
        .lines()
        .next()
        .unwrap_or("")
        .to_lowercase();
    let has = |name: &str| header.contains(name);
    if has("exercise_title") && has("start_time") {
        ImportSource::Hevy
    } else if has("exercise name") && has("set order") {
        ImportSource::Strong
    } else {
        ImportSource::Generic
    }
}

/// Read a CSV export. `map` overrides the recognized columns (`None`: from
/// the header line).
pub fn parse(
    text: &str,
    map: Option<&ColumnMap>,
    units: ImportUnits,
) -> Result<ImportPreview, ImportError> {
    let rows = records(text)?;
    let ((_, header), body) = rows.split_first().ok_or(ImportError::Empty)?;
    let recognized = ColumnMap::from_header(header);
    let map = map.unwrap_or(&recognized);
    let start = map
        .at(Column::Start)
        .ok_or(ImportError::MissingColumn(Column::Start))?;
    let exercise = map
        .at(Column::Exercise)
        .ok_or(ImportError::MissingColumn(Column::Exercise))?;
    let field = |row: &[String], at: Option<usize>| -> String {
        at.and_then(|at| row.get(at))
            .map_or_else(String::new, |value| value.trim().to_owned())
    };
    let weight = map.find(|column| matches!(column, Column::Weight(_)));
    let distance = map.find(|column| matches!(column, Column::Distance(_)));
    let mut preview = ImportPreview {
        workouts: Vec::new(),
        exercises: BTreeSet::new(),
        skipped: Vec::new(),
    };
    // Workout of each (start, name), by position in `preview.workouts`.
    let mut by_start: HashMap<(DateTime, Option<String>), usize> = HashMap::new();
    for (line, row) in body {
        let line = *line;
        let Some(begin) = parse_date_time(&field(row, Some(start))) else {
            preview.skipped.push((line, RowProblem::Date));
            continue;
        };
        let name = field(row, Some(exercise));
        if name.is_empty() {
            preview.skipped.push((line, RowProblem::Exercise));
            continue;
        }
        let order_kind = match SetOrder::read(&field(row, map.at(Column::SetOrder))) {
            SetOrder::Position => None,
            SetOrder::Kind(kind) => Some(kind),
            SetOrder::RestTimer => {
                preview.skipped.push((line, RowProblem::NotASet));
                continue;
            }
        };
        let read = Read {
            weight,
            distance,
            units,
            order_kind,
        };
        let set = match read.set(row, map, line, name.clone()) {
            Ok(Some(set)) => set,
            Ok(None) => {
                preview.skipped.push((line, RowProblem::Empty));
                continue;
            }
            Err(problem) => {
                preview.skipped.push((line, problem));
                continue;
            }
        };
        preview.exercises.insert(name);
        let workout_name =
            Some(field(row, map.at(Column::Workout))).filter(|name| !name.is_empty());
        let end = parse_date_time(&field(row, map.at(Column::End))).or_else(|| {
            let seconds = duration_seconds(&field(row, map.at(Column::Duration)))?;
            begin
                .checked_add(jiff::SignedDuration::from_secs(
                    i64::try_from(seconds).ok()?,
                ))
                .ok()
        });
        match by_start.entry((begin, workout_name.clone())) {
            std::collections::hash_map::Entry::Occupied(at) => {
                preview.workouts[*at.get()].sets.push(set);
            }
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(preview.workouts.len());
                preview.workouts.push(ImportedWorkout {
                    start: begin,
                    end,
                    name: workout_name,
                    sets: vec![set],
                });
            }
        }
    }
    preview.workouts.sort_by_key(|workout| workout.start);
    Ok(preview)
}

/// How the values of a row are read.
#[derive(Debug, Clone, Copy)]
struct Read {
    weight: Option<(usize, Column)>,
    distance: Option<(usize, Column)>,
    units: ImportUnits,
    /// Kind a non-numeric set order gives.
    order_kind: Option<SetKind>,
}

impl Read {
    fn set(
        self,
        row: &[String],
        map: &ColumnMap,
        line: usize,
        exercise: String,
    ) -> Result<Option<ImportedSet>, RowProblem> {
        let Self {
            weight,
            distance,
            units,
            order_kind,
        } = self;
        let value =
            |at: Option<usize>| number(at.and_then(|at| row.get(at)).map_or("", String::as_str));
        let load = match weight {
            Some((at, Column::Weight(unit))) => match value(Some(at))? {
                Some(amount) => {
                    let kg = match unit.unwrap_or(units.mass) {
                        MassUnit::Kilogram => amount,
                        MassUnit::Pound => amount * 0.453_592_37,
                    };
                    Some(Mass::from_kg(kg).ok_or(RowProblem::Value)?)
                }
                None => None,
            },
            _ => None,
        };
        let reps = value(map.at(Column::Reps))?
            .map(|reps| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "range checked"
                )]
                let reps = reps.round() as u32;
                u16::try_from(reps).map_err(|_| RowProblem::Value)
            })
            .transpose()?;
        let meters = match distance {
            Some((at, Column::Distance(unit))) => value(Some(at))?.map(|amount| {
                amount
                    * match unit {
                        Some(DistanceOrMeters::Meters) => 1.0,
                        Some(DistanceOrMeters::Unit(DistanceUnit::Mile)) => 1_609.344,
                        Some(DistanceOrMeters::Unit(DistanceUnit::Kilometer)) => 1_000.0,
                        None => match units.distance {
                            DistanceUnit::Kilometer => 1_000.0,
                            DistanceUnit::Mile => 1_609.344,
                        },
                    }
            }),
            _ => None,
        };
        let distance = meters
            .map(|meters| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "range checked"
                )]
                let meters = meters.round() as u64;
                u32::try_from(meters)
                    .map(Distance::from_meters)
                    .map_err(|_| RowProblem::Value)
            })
            .transpose()?;
        let duration = value(map.at(Column::Seconds))?
            .filter(|seconds| *seconds > 0.0)
            .map(|seconds| Duration::try_from_secs_f64(seconds).map_err(|_| RowProblem::Value))
            .transpose()?;
        let effort = match (value(map.at(Column::Rpe))?, value(map.at(Column::Rir))?) {
            (Some(rpe), _) => Rpe::new(rpe).map(Effort::Rpe),
            (None, Some(rir)) => {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "range checked"
                )]
                let rir = rir.round() as u8;
                Rir::new(rir).map(Effort::Rir)
            }
            (None, None) => None,
        };
        let kind = map
            .at(Column::SetType)
            .and_then(|at| row.get(at))
            .map(|value| set_kind(value))
            .or(order_kind)
            .unwrap_or(SetKind::Working);
        // Zero weights, reps, distances and times say nothing was done.
        let load = load.filter(|load| load.grams() > 0);
        let reps = reps.filter(|reps| *reps > 0);
        let distance = distance.filter(|distance| distance.meters() > 0);
        if load.is_none() && reps.is_none() && distance.is_none() && duration.is_none() {
            return Ok(None);
        }
        Ok(Some(ImportedSet {
            line,
            exercise,
            kind,
            load,
            reps,
            effort,
            duration,
            distance,
        }))
    }
}

/// Shortest overlap, as a share of the shorter activity, for two activities
/// from different platforms to count as the same one.
pub const SAME_ACTIVITY_OVERLAP: f64 = 0.5;

/// Whether two activities (start, end) are the same one recorded twice:
/// their time ranges overlap by at least [`SAME_ACTIVITY_OVERLAP`] of the
/// shorter one.
#[must_use]
pub fn overlaps(
    a: (jiff::Timestamp, jiff::Timestamp),
    b: (jiff::Timestamp, jiff::Timestamp),
) -> bool {
    let start = a.0.max(b.0);
    let end = a.1.min(b.1);
    let millis = |from: jiff::Timestamp, to: jiff::Timestamp| {
        to.as_millisecond().saturating_sub(from.as_millisecond())
    };
    let shorter = millis(a.0, a.1).min(millis(b.0, b.1));
    if shorter <= 0 || end <= start {
        return false;
    }
    #[expect(clippy::cast_precision_loss, reason = "durations in ms")]
    let share = millis(start, end) as f64 / shorter as f64;
    share >= SAME_ACTIVITY_OVERLAP
}
