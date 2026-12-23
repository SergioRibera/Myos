//! Names in other languages: `translations/<lang>.tsv`, one row per catalog
//! row, keyed by its catalog id.
//!
//! ```text
//! # id <TAB> English source <TAB> translation <TAB> origin
//! 0b8f…  Barbell Bench Press  Press de banca con barra  machine
//! ```
//!
//! `origin` is `glossary` (composed from the curated `glossary-<lang>.tsv`
//! for exercises and `glossary-food-<lang>.tsv` for foods), `machine` (a
//! food with a segment the food glossary lacks, offline machine
//! translation) or `human` (written or corrected by hand; never
//! overwritten). All come from `translate.py`. The English
//! source is kept so a changed source name is translated again. The English
//! name becomes an alias of the translation, so English searches still find
//! the row in every language.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write as _;
use std::path::Path;

use rusqlite::{Connection, Transaction, params};
use uuid::Uuid;

use crate::BuildError;

/// One translated name.
struct Row {
    id: Uuid,
    source: String,
    name: String,
}

fn valid_lang(lang: &str) -> bool {
    (2..=3).contains(&lang.len()) && lang.bytes().all(|byte| byte.is_ascii_lowercase())
}

fn parse(path: &Path) -> Result<Vec<Row>, BuildError> {
    let text = std::fs::read_to_string(path)?;
    let mut rows = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad =
            || BuildError::Invalid(format!("{}:{}: malformed row", path.display(), index + 1));
        let [id, source, name, origin] = line.split('\t').collect::<Vec<_>>()[..] else {
            return Err(bad());
        };
        if !matches!(origin, "machine" | "glossary" | "human") || name.trim().is_empty() {
            return Err(bad());
        }
        rows.push(Row {
            id: id.parse().map_err(|_| bad())?,
            source: source.to_owned(),
            name: name.trim().to_owned(),
        });
    }
    Ok(rows)
}

/// Insert the names of every `<lang>.tsv` in `dir`; returns how many.
/// Rows whose id is not in the catalog any more are skipped.
pub(crate) fn apply(tx: &Transaction<'_>, dir: &Path) -> Result<usize, BuildError> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut count = 0;
    for entry in entries {
        let path = entry?.path();
        let Some(lang) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|_| path.extension().is_some_and(|ext| ext == "tsv"))
            .filter(|lang| valid_lang(lang) && *lang != "en")
            .map(str::to_owned)
        else {
            continue;
        };
        let mut seen = HashSet::new();
        for row in parse(&path)? {
            if !seen.insert(row.id) {
                return Err(BuildError::Invalid(format!(
                    "{}: {} listed twice",
                    path.display(),
                    row.id
                )));
            }
            let id = row.id.as_bytes().as_slice();
            for (table, column, owner) in [
                ("exercise_name", "exercise_id", "exercise"),
                ("food_name", "food_id", "food"),
            ] {
                // Only rows whose English source is unchanged: a renamed
                // source waits for its new translation.
                count += tx.execute(
                    &format!(
                        "INSERT INTO {table} ({column}, lang, name, aliases)
                         SELECT ?1, ?2, ?3, n.name FROM {table} n
                         JOIN {owner} o ON o.id = n.{column}
                         WHERE n.{column} = ?1 AND n.lang = \x27en\x27 AND n.name = ?4"
                    ),
                    params![id, lang, row.name, row.source],
                )?;
            }
        }
    }
    Ok(count)
}

/// Write `id <TAB> kind <TAB> English name` of every catalog row, the
/// input of `translate.py`.
pub(crate) fn names(catalog: &Path, out: &Path) -> Result<(), BuildError> {
    let conn = Connection::open(catalog)?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
    for (table, column, kind) in [
        ("exercise_name", "exercise_id", "exercise"),
        ("food_name", "food_id", "food"),
    ] {
        let mut statement = conn.prepare(&format!(
            "SELECT {column}, name FROM {table} WHERE lang = 'en' ORDER BY name, {column}"
        ))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let id: Vec<u8> = row.get(0)?;
            let name: String = row.get(1)?;
            let id = Uuid::from_slice(&id).map_err(|_| BuildError::Invalid("bad id".into()))?;
            writeln!(file, "{id}\t{kind}\t{}", name.replace(['\t', '\n'], " "))?;
        }
    }
    file.flush()?;
    Ok(())
}

/// One translated step of `steps-<lang>.tsv`.
struct StepRow {
    exercise: Uuid,
    position: i64,
    source: String,
    text: String,
    origin: &'static str,
}

/// Rows of a steps table:
///
/// ```text
/// # exercise id <TAB> position <TAB> English source <TAB> translation <TAB> origin
/// 0b8f…  1  Lie back on a flat bench.  Acuéstate en un banco plano.  human
/// ```
///
/// `origin` is `human` (written by hand). The schema also has room for
/// `machine` steps, but none are built: offline machine translation of gym
/// instructions came out wrong (and sometimes offensive), so untranslated
/// exercises show their English steps instead.
fn parse_steps(path: &Path) -> Result<Vec<StepRow>, BuildError> {
    let text = std::fs::read_to_string(path)?;
    let mut rows = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad =
            || BuildError::Invalid(format!("{}:{}: malformed row", path.display(), index + 1));
        let [exercise, position, source, translation, origin] =
            line.split('\t').collect::<Vec<_>>()[..]
        else {
            return Err(bad());
        };
        let origin = match origin {
            "human" => "human",
            _ => return Err(bad()),
        };
        if translation.trim().is_empty() {
            return Err(bad());
        }
        rows.push(StepRow {
            exercise: exercise.parse().map_err(|_| bad())?,
            position: position
                .parse()
                .ok()
                .filter(|position| (1..=255).contains(position))
                .ok_or_else(bad)?,
            source: source.to_owned(),
            text: translation.trim().to_owned(),
            origin,
        });
    }
    Ok(rows)
}

/// The language of a `steps-<lang>.tsv` file name.
fn steps_lang(path: &Path) -> Option<String> {
    path.extension()
        .is_some_and(|ext| ext == "tsv")
        .then(|| path.file_stem()?.to_str()?.strip_prefix("steps-"))
        .flatten()
        .filter(|lang| valid_lang(lang) && *lang != "en")
        .map(str::to_owned)
}

/// Insert the translated steps of every `steps-<lang>.tsv` in `dir`;
/// returns for how many exercises. An exercise gets a language only when
/// every one of its English steps has a translation of its current text:
/// a source that changed or grew waits for its new translation (the app
/// shows English meanwhile).
pub(crate) fn apply_steps(tx: &Transaction<'_>, dir: &Path) -> Result<usize, BuildError> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut english: HashMap<Vec<u8>, Vec<String>> = HashMap::new();
    {
        let mut statement = tx.prepare(
            "SELECT exercise_id, text FROM exercise_step WHERE lang = 'en' ORDER BY exercise_id, position",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            english.entry(row.get(0)?).or_default().push(row.get(1)?);
        }
    }
    let mut count = 0;
    for entry in entries {
        let path = entry?.path();
        let Some(lang) = steps_lang(&path) else {
            continue;
        };
        let mut by_exercise: BTreeMap<Uuid, BTreeMap<i64, StepRow>> = BTreeMap::new();
        for row in parse_steps(&path)? {
            let (exercise, position) = (row.exercise, row.position);
            if by_exercise
                .entry(exercise)
                .or_default()
                .insert(position, row)
                .is_some()
            {
                return Err(BuildError::Invalid(format!(
                    "{}: step {position} of {exercise} listed twice",
                    path.display()
                )));
            }
        }
        for (exercise, rows) in by_exercise {
            let key = exercise.as_bytes().to_vec();
            let Some(source) = english.get(&key) else {
                continue;
            };
            let complete = rows.len() == source.len()
                && rows
                    .values()
                    .zip(source)
                    .zip(1_i64..)
                    .all(|((row, text), position)| row.position == position && row.source == *text);
            if !complete {
                continue;
            }
            for row in rows.values() {
                tx.execute(
                    "INSERT INTO exercise_step (exercise_id, lang, position, text, origin, source)
                     SELECT exercise_id, ?2, position, ?3, ?4, source FROM exercise_step
                     WHERE exercise_id = ?1 AND lang = 'en' AND position = ?5",
                    params![key.as_slice(), lang, row.text, row.origin, row.position],
                )?;
            }
            count += 1;
        }
    }
    Ok(count)
}

/// Write `exercise id <TAB> position <TAB> English step` of every catalog
/// exercise: what is left to translate by hand.
pub(crate) fn steps(catalog: &Path, out: &Path) -> Result<(), BuildError> {
    let conn = Connection::open(catalog)?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
    let mut statement = conn.prepare(
        "SELECT s.exercise_id, s.position, s.text FROM exercise_step s
         JOIN exercise_name n ON n.exercise_id = s.exercise_id AND n.lang = 'en'
         WHERE s.lang = 'en' ORDER BY n.name, s.exercise_id, s.position",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let id: Vec<u8> = row.get(0)?;
        let position: i64 = row.get(1)?;
        let text: String = row.get(2)?;
        let id = Uuid::from_slice(&id).map_err(|_| BuildError::Invalid("bad id".into()))?;
        writeln!(
            file,
            "{id}\t{position}\t{}",
            text.replace(['\t', '\n'], " ")
        )?;
    }
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use myos_store::catalog::CATALOG_SCHEMA;

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);
    const C: Uuid = Uuid::from_u128(3);

    fn catalog() -> Connection {
        let conn = Connection::open_in_memory().expect("in memory");
        conn.execute_batch(CATALOG_SCHEMA).expect("schema");
        conn.execute(
            "INSERT INTO source (id, name, license, attribution) VALUES (1, 's', 'Unlicense', 's')",
            [],
        )
        .expect("source");
        for (id, slug) in [(A, "a"), (B, "b"), (C, "c")] {
            conn.execute(
                "INSERT INTO exercise (id, slug, modality) VALUES (?1, ?2, 1)",
                params![id.as_bytes().as_slice(), slug],
            )
            .expect("exercise");
            for (position, text) in [(1, "Stand."), (2, "Lift.")] {
                conn.execute(
                    "INSERT INTO exercise_step (exercise_id, lang, position, text, origin, source)
                     VALUES (?1, 'en', ?2, ?3, 'source', 1)",
                    params![id.as_bytes().as_slice(), position, text],
                )
                .expect("step");
            }
        }
        conn
    }

    #[test]
    fn only_complete_and_current_translations_are_applied() {
        let dir = std::env::temp_dir().join(format!("myos-steps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(
            dir.join("steps-es.tsv"),
            format!(
                "# header\n\
                 {A}\t1\tStand.\tPárate.\thuman\n\
                 {A}\t2\tLift.\tLevanta.\thuman\n\
                 {B}\t1\tStand.\tPárate.\thuman\n\
                 {C}\t1\tStand.\tPárate.\thuman\n\
                 {C}\t2\tLift it.\tLevántalo.\thuman\n"
            ),
        )
        .expect("table");
        let mut conn = catalog();
        let tx = conn.transaction().expect("tx");
        // A is complete; B misses a step; C's second source changed.
        assert_eq!(apply_steps(&tx, &dir).expect("apply"), 1);
        let spanish: Vec<(Vec<u8>, i64, String, String)> = tx
            .prepare(
                "SELECT exercise_id, position, text, origin FROM exercise_step
                 WHERE lang = 'es' ORDER BY position",
            )
            .expect("query")
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("read");
        assert_eq!(
            spanish,
            [
                (
                    A.as_bytes().to_vec(),
                    1,
                    "Párate.".to_owned(),
                    "human".to_owned()
                ),
                (
                    A.as_bytes().to_vec(),
                    2,
                    "Levanta.".to_owned(),
                    "human".to_owned()
                ),
            ]
        );
        drop(tx);
        std::fs::write(
            dir.join("steps-es.tsv"),
            format!("{A}\t1\tStand.\tPárate.\tmachine\n"),
        )
        .expect("table");
        let tx = conn.transaction().expect("tx");
        assert!(apply_steps(&tx, &dir).is_err(), "only hand-written steps");
        drop(tx);
        let _removed = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shipped_spanish_steps_parse() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("translations/steps-es.tsv");
        let rows = parse_steps(&path).expect("steps-es.tsv");
        let exercises: HashSet<Uuid> = rows.iter().map(|row| row.exercise).collect();
        assert!(exercises.len() >= 60, "{} exercises", exercises.len());
        for row in &rows {
            assert!(
                !row.text.contains('\t') && row.text.ends_with(['.', '!', '?']),
                "{}",
                row.text
            );
        }
    }
}
