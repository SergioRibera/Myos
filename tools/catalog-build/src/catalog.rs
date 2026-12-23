//! `catalog.db`: exercises from free-exercise-db, foods from USDA FDC
//! (Foundation Foods first, SR Legacy for coverage).

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::Path;

use myos_core::cardio::CardioActivity;
use myos_core::code::Code;
use myos_core::diet::{JOULES_PER_KCAL, Nutrient};
use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::exercise::Modality;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::profile::Level;
use myos_store::catalog::{CATALOG_SCHEMA, CATALOG_SCHEMA_VERSION};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::Deserialize;
use uuid::Uuid;

use crate::BuildError;
use crate::fetch::{self, FDC_FOUNDATION, FDC_SR_LEGACY, FREE_EXERCISE_DB};
use crate::tags;

/// Language of the source names. Translations come from curation later.
const LANG: &str = "en";

/// Stable catalog id of `key` (`exercise:<slug>`, `food:fdc:<id>`).
pub(crate) fn catalog_id(key: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("https://myos.app/catalog/{key}").as_bytes(),
    )
}

/// Numeric `key` (`version`, `schema_version`) of a reference file's meta
/// table.
pub(crate) fn read_meta(path: &Path, table: &str, key: &str) -> Result<u32, BuildError> {
    let conn = Connection::open(path)?;
    let value: Option<String> = conn
        .query_row(
            &format!("SELECT value FROM {table} WHERE key = ?1"),
            [key],
            |row| row.get(0),
        )
        .optional()?;
    value
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| BuildError::Invalid(format!("{} has no {key}", path.display())))
}

/// Create an empty reference file with `schema`, replacing `path`.
pub(crate) fn create(path: &Path, schema: &str) -> Result<Connection, BuildError> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let conn = Connection::open(path)?;
    // Attached immutable on devices: no WAL, no journal left behind.
    conn.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA page_size = 4096;")?;
    conn.execute_batch(schema)?;
    Ok(conn)
}

/// Rebuild the search indexes, compact, and check the file.
pub(crate) fn finish(conn: &Connection, fts: &[&str]) -> Result<(), BuildError> {
    for table in fts {
        conn.execute_batch(&format!(
            "INSERT INTO {table} ({table}) VALUES ('rebuild');
             INSERT INTO {table} ({table}) VALUES ('optimize');"
        ))?;
    }
    conn.execute_batch("ANALYZE; VACUUM;")?;
    let check: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    let violations: i64 =
        conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if check != "ok" || violations > 0 {
        return Err(BuildError::Invalid(format!(
            "integrity check failed: {check}, {violations} foreign key violations"
        )));
    }
    Ok(())
}

pub(crate) fn meta(
    tx: &Transaction<'_>,
    table: &str,
    pairs: &[(&str, String)],
) -> Result<(), BuildError> {
    for (key, value) in pairs {
        tx.execute(
            &format!("INSERT INTO {table} (key, value) VALUES (?1, ?2)"),
            params![key, value],
        )?;
    }
    Ok(())
}

pub(crate) fn now_iso() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    format!("{seconds}")
}

/// Build `catalog.db` at `path`.
pub(crate) fn build(
    path: &Path,
    version: u32,
    cache: &Path,
    translations: &Path,
) -> Result<(), BuildError> {
    let exercises: Vec<FreeExercise> = serde_json::from_reader(std::fs::File::open(
        fetch::cached(cache, &FREE_EXERCISE_DB)?,
    )?)?;
    let foundation: FoundationFile = read_zip_json(&fetch::cached(cache, &FDC_FOUNDATION)?)?;
    let legacy: LegacyFile = read_zip_json(&fetch::cached(cache, &FDC_SR_LEGACY)?)?;

    let mut conn = create(path, CATALOG_SCHEMA)?;
    let tx = conn.transaction()?;
    meta(
        &tx,
        "catalog_meta",
        &[
            ("schema_version", CATALOG_SCHEMA_VERSION.to_string()),
            ("version", version.to_string()),
            ("built_at", now_iso()),
        ],
    )?;
    tx.execute(
        "INSERT INTO source (id, name, license, attribution, url, version) VALUES
         (1, 'free-exercise-db', 'Unlicense', 'free-exercise-db contributors',
          'https://github.com/yuhonas/free-exercise-db', 'f00c92c'),
         (2, 'USDA FoodData Central', 'CC0-1.0',
          'U.S. Department of Agriculture, Agricultural Research Service. FoodData Central.',
          'https://fdc.nal.usda.gov', 'Foundation 2026-10-29, SR Legacy 2018-04')",
        [],
    )?;
    let exercise_count = insert_exercises(&tx, &exercises)?;
    let mut seen = HashSet::new();
    let mut food_count = 0;
    for food in foundation.foods.iter().chain(&legacy.foods) {
        // Foundation first: an SR Legacy food with the same name is skipped.
        if seen.insert(food.description.to_lowercase()) && insert_food(&tx, food)? {
            food_count += 1;
        }
    }
    let translated = crate::translations::apply(&tx, translations)?;
    let translated_steps = crate::translations::apply_steps(&tx, translations)?;
    tx.commit()?;
    finish(&conn, &["exercise_search", "food_search"])?;
    eprintln!(
        "catalog.db v{version}: {exercise_count} exercises, {food_count} foods, \
         {translated} translated names, {translated_steps} exercises with translated steps"
    );
    Ok(())
}

fn read_zip_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, BuildError> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let index = (0..archive.len())
        .find(|index| {
            archive.by_index(*index).is_ok_and(|file| {
                Path::new(file.name())
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
        })
        .ok_or_else(|| BuildError::Invalid(format!("no JSON in {}", path.display())))?;
    let mut text = String::new();
    archive.by_index(index)?.read_to_string(&mut text)?;
    Ok(serde_json::from_str(&text)?)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FreeExercise {
    id: String,
    name: String,
    category: String,
    equipment: Option<String>,
    force: Option<String>,
    mechanic: Option<String>,
    level: Option<String>,
    primary_muscles: Vec<String>,
    secondary_muscles: Vec<String>,
    /// How to do it, one step per entry. The source's images are never
    /// read: they are not licensed for this use.
    #[serde(default)]
    instructions: Vec<String>,
}

/// Source id of free-exercise-db in the `source` table.
const FREE_EXERCISE_DB_SOURCE: i64 = 1;

/// Most steps kept per exercise (the schema's position limit).
const MAX_STEPS: usize = 255;

/// Source steps edited before use, by source id: (text to find, its
/// replacement). One points at a picture the catalog does not ship; the
/// band hip adduction's source steps describe an abduction (the leg away
/// from the anchor), against its name and its muscle (adductors).
const STEP_FIXES: &[(&str, &str, &str)] = &[
    ("Side_Wrist_Pull", ", as pictured.", "."),
    (
        "Band_Hip_Adductions",
        "Stand with your left side to the post",
        "Stand with your right side to the post",
    ),
    (
        "Band_Hip_Adductions",
        "raise your right legs out to the side as far as you can.",
        "pull your right leg in and across in front of your left leg as far as you can.",
    ),
];

/// A step that only says to repeat for the prescribed repetitions: it
/// carries no technique, the app shows sets and reps on its own.
fn is_repeat_boilerplate(step: &str) -> bool {
    let lower = step.to_lowercase();
    let lower = lower.trim_end_matches('.');
    let repeats = lower.starts_with("repeat") || lower.starts_with("perform the amount");
    let ends = ["repetitions", "times", "program"]
        .iter()
        .any(|end| lower.ends_with(end));
    repeats
        && ends
        && ["recommended", "prescribed", "desired", "specified"]
            .iter()
            .any(|word| lower.contains(word))
        && !["side", "arm", "leg"]
            .iter()
            .any(|word| lower.contains(word))
}

/// The steps of a source entry as the catalog keeps them: whitespace
/// collapsed, a typed-in step number (`6. `) removed, [`STEP_FIXES`]
/// applied, empty entries and repetition boilerplate dropped.
fn source_steps(exercise: &FreeExercise) -> Vec<String> {
    exercise
        .instructions
        .iter()
        .map(|step| {
            let mut text = step.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some((number, rest)) = text.split_once(". ")
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit())
            {
                text = rest.to_owned();
            }
            for (id, find, replace) in STEP_FIXES {
                if *id == exercise.id {
                    text = text.replace(find, replace);
                }
            }
            text
        })
        .filter(|step| !step.is_empty() && !is_repeat_boilerplate(step))
        .take(MAX_STEPS)
        .collect()
}

/// Exercise names whose "abdominals" are the obliques (side bends, twists,
/// lateral and rotational trunk work).
const OBLIQUE_HINTS: &[&str] = &[
    "side bend",
    "oblique",
    "twist",
    "judo flip",
    "wood chop",
    "woodchop",
    "cable lift",
    "heel touch",
    "side bridge",
    "side jackknife",
    "windmill",
    "landmine 180",
    "spell caster",
    "cross-body crunch",
    "elbow to knee",
];

/// Exercise names whose "shoulders" are the rear deltoid.
const REAR_DELT_HINTS: &[&str] = &[
    "rear",
    "reverse fly",
    "reverse flye",
    "reverse machine fly",
    "reverse pec",
    "face pull",
    "back fly",
    "pull apart",
    "row to neck",
    "bent over low-pulley side lateral",
];

/// Exercise names whose "shoulders" are the lateral (middle) deltoid:
/// raises out to the side and upright rows, which abduct the arm. Checked
/// after the rear-delt hints, so a bent-over lateral raise stays rear work.
const LATERAL_DELT_HINTS: &[&str] = &[
    "lateral raise",
    "side lateral",
    "upright",
    "low-pulley deltoid raise",
];

/// free-exercise-db muscle names → Myos muscles. "shoulders" is the front
/// deltoid unless the exercise works the rear one or the lateral one;
/// "abdominals" are the obliques in side and rotational trunk work.
fn muscle(name: &str, exercise: &str) -> Option<Muscle> {
    let exercise = exercise.to_lowercase();
    let hinted = |hints: &[&str]| hints.iter().any(|hint| exercise.contains(hint));
    Some(match name {
        "abdominals" if hinted(OBLIQUE_HINTS) => Muscle::Obliques,
        "abdominals" => Muscle::Abs,
        "abductors" => Muscle::Abductors,
        "adductors" => Muscle::Adductors,
        "biceps" => Muscle::Biceps,
        "calves" => Muscle::Calves,
        "chest" => Muscle::Chest,
        "forearms" => Muscle::Forearms,
        "glutes" => Muscle::Glutes,
        "hamstrings" => Muscle::Hamstrings,
        "lats" | "middle back" => Muscle::UpperBack,
        "lower back" => Muscle::LowerBack,
        "neck" => Muscle::Neck,
        "quadriceps" => Muscle::Quadriceps,
        "traps" => Muscle::Trapezius,
        "triceps" => Muscle::Triceps,
        "shoulders" if hinted(REAR_DELT_HINTS) => Muscle::RearDeltoids,
        "shoulders" if hinted(LATERAL_DELT_HINTS) => Muscle::LateralDeltoids,
        "shoulders" => Muscle::FrontDeltoids,
        _ => return None,
    })
}

/// A muscle and its corrected role (`None` drops it).
type RoleFix = (Muscle, Option<MuscleRole>);

/// Source roles that are plainly wrong, by source id: each listed muscle
/// takes the listed role (`None` drops it). Presses the source files under
/// triceps work the chest first; jumps it files under hamstrings are
/// driven by the quadriceps; a hip adduction lists the quadriceps.
const ROLE_FIXES: &[(&str, &[RoleFix])] = &[
    ("Bench_Press_-_Powerlifting", CHEST_FIRST),
    ("Reverse_Band_Bench_Press", CHEST_FIRST),
    ("Floor_Press", CHEST_FIRST),
    ("Dumbbell_Floor_Press", CHEST_FIRST),
    ("One_Arm_Floor_Press", CHEST_FIRST),
    ("Floor_Press_with_Chains", CHEST_FIRST),
    ("Supine_Chest_Throw", CHEST_FIRST),
    ("Box_Jump_Multiple_Response", QUADS_FIRST),
    ("Box_Skip", QUADS_FIRST),
    ("Front_Box_Jump", QUADS_FIRST),
    ("Knee_Tuck_Jump", QUADS_FIRST),
    ("Hurdle_Hops", QUADS_FIRST),
    (
        "Cable_Hip_Adduction",
        &[
            (Muscle::Adductors, Some(MuscleRole::Primary)),
            (Muscle::Quadriceps, None),
        ],
    ),
];
const CHEST_FIRST: &[RoleFix] = &[
    (Muscle::Chest, Some(MuscleRole::Primary)),
    (Muscle::Triceps, Some(MuscleRole::Secondary)),
];
const QUADS_FIRST: &[RoleFix] = &[
    (Muscle::Quadriceps, Some(MuscleRole::Primary)),
    (Muscle::Hamstrings, Some(MuscleRole::Secondary)),
];

/// Muscles and roles of a source entry, with [`ROLE_FIXES`] applied.
fn source_targets(exercise: &FreeExercise) -> BTreeMap<Muscle, MuscleRole> {
    // Strongest role per muscle (two source muscles can map to one).
    let mut targets: BTreeMap<Muscle, MuscleRole> = BTreeMap::new();
    for (names, role) in [
        (&exercise.primary_muscles, MuscleRole::Primary),
        (&exercise.secondary_muscles, MuscleRole::Secondary),
    ] {
        for name in names {
            if let Some(muscle) = muscle(name, &exercise.name) {
                targets.entry(muscle).or_insert(role);
            }
        }
    }
    // Oblique work still loads the rectus abdominis.
    if targets.contains_key(&Muscle::Obliques) {
        targets.entry(Muscle::Abs).or_insert(MuscleRole::Secondary);
    }
    if let Some((_, fixes)) = ROLE_FIXES.iter().find(|(id, _)| *id == exercise.id) {
        for &(muscle, role) in *fixes {
            match role {
                Some(role) => targets.insert(muscle, role),
                None => targets.remove(&muscle),
            };
        }
    }
    targets
}

fn modality(exercise: &FreeExercise) -> Option<Modality> {
    let equipment = exercise.equipment.as_deref().unwrap_or("body only");
    match (exercise.category.as_str(), equipment) {
        // No load to account for.
        ("stretching", _) | (_, "foam roll") => None,
        ("cardio", _) => Some(Modality::Cardio),
        ("strength" | "plyometrics", "body only") => Some(Modality::Calisthenics),
        _ => Some(Modality::Strength),
    }
}

/// Cardio activity of a free-exercise-db cardio entry, by source id. The
/// prowler sprint (a sled push) has none: its muscle targets split the load.
fn cardio_activity(exercise: &FreeExercise) -> Option<CardioActivity> {
    Some(match exercise.id.as_str() {
        "Walking_Treadmill" => CardioActivity::Walking,
        "Trail_Running_Walking" => CardioActivity::Hiking,
        "Jogging_Treadmill" | "Running_Treadmill" => CardioActivity::Running,
        "Bicycling" | "Bicycling_Stationary" | "Recumbent_Bike" => CardioActivity::Cycling,
        "Rowing_Stationary" => CardioActivity::Rowing,
        "Elliptical_Trainer" => CardioActivity::Elliptical,
        "Stairmaster" | "Step_Mill" => CardioActivity::StairClimbing,
        "Rope_Jumping" => CardioActivity::JumpRope,
        "Skating" => CardioActivity::Skating,
        _ => return None,
    })
}

/// A Myos exercise the source catalog lacks (outdoor cardio, swimming).
struct OwnExercise {
    slug: &'static str,
    name: &'static str,
    modality: Modality,
    activity: Option<CardioActivity>,
    targets: &'static [(Muscle, MuscleRole)],
    equipment: &'static [Equipment],
}

/// Swimming's load splits by the stroke of each set; its targets only
/// serve search filters.
const OWN_EXERCISES: [OwnExercise; 4] = [
    OwnExercise {
        slug: "myos-running",
        name: "Running",
        modality: Modality::Cardio,
        activity: Some(CardioActivity::Running),
        targets: &[
            (Muscle::Calves, MuscleRole::Primary),
            (Muscle::Soleus, MuscleRole::Primary),
            (Muscle::Quadriceps, MuscleRole::Secondary),
            (Muscle::Glutes, MuscleRole::Secondary),
            (Muscle::Hamstrings, MuscleRole::Secondary),
        ],
        equipment: &[],
    },
    OwnExercise {
        slug: "myos-walking",
        name: "Walking",
        modality: Modality::Cardio,
        activity: Some(CardioActivity::Walking),
        targets: &[
            (Muscle::Soleus, MuscleRole::Primary),
            (Muscle::Calves, MuscleRole::Secondary),
            (Muscle::Glutes, MuscleRole::Secondary),
            (Muscle::Quadriceps, MuscleRole::Secondary),
        ],
        equipment: &[],
    },
    OwnExercise {
        slug: "myos-hiking",
        name: "Hiking",
        modality: Modality::Cardio,
        activity: Some(CardioActivity::Hiking),
        targets: &[
            (Muscle::Glutes, MuscleRole::Primary),
            (Muscle::Quadriceps, MuscleRole::Primary),
            (Muscle::Hamstrings, MuscleRole::Secondary),
            (Muscle::Calves, MuscleRole::Secondary),
        ],
        equipment: &[],
    },
    OwnExercise {
        slug: "myos-swimming",
        name: "Swimming",
        modality: Modality::Swimming,
        activity: None,
        targets: &[
            (Muscle::UpperBack, MuscleRole::Primary),
            (Muscle::Chest, MuscleRole::Secondary),
            (Muscle::Triceps, MuscleRole::Secondary),
            (Muscle::Quadriceps, MuscleRole::Secondary),
        ],
        equipment: &[Equipment::Pool],
    },
];

/// What a catalog row says beyond its muscles.
struct Tags {
    movement: MovementSet,
    equipment: EquipmentSet,
    level: Option<Level>,
    /// How to do it, in English.
    steps: Vec<String>,
}

fn insert_exercise(
    tx: &Transaction<'_>,
    slug: &str,
    name: &str,
    modality: Modality,
    activity: Option<CardioActivity>,
    targets: &BTreeMap<Muscle, MuscleRole>,
    tags: &Tags,
) -> Result<(), BuildError> {
    let id = catalog_id(&format!("exercise:{slug}"));
    tx.execute(
        "INSERT INTO exercise
           (id, slug, modality, cardio_activity, movement_mask, equipment_mask, level)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id.as_bytes().as_slice(),
            slug,
            modality.code(),
            activity.map(CardioActivity::code),
            tags.movement.bits().cast_signed(),
            tags.equipment.bits().cast_signed(),
            tags.level.map(Level::code),
        ],
    )?;
    for (muscle, role) in targets {
        tx.execute(
            "INSERT INTO exercise_target (exercise_id, muscle, role) VALUES (?1, ?2, ?3)",
            params![id.as_bytes().as_slice(), muscle.code(), role.code()],
        )?;
    }
    tx.execute(
        "INSERT INTO exercise_name (exercise_id, lang, name) VALUES (?1, ?2, ?3)",
        params![id.as_bytes().as_slice(), LANG, name.trim()],
    )?;
    for (position, text) in (1_i64..).zip(&tags.steps) {
        tx.execute(
            "INSERT INTO exercise_step (exercise_id, lang, position, text, origin, source)
             VALUES (?1, ?2, ?3, ?4, 'source', ?5)",
            params![
                id.as_bytes().as_slice(),
                LANG,
                position,
                text,
                FREE_EXERCISE_DB_SOURCE
            ],
        )?;
    }
    Ok(())
}

fn insert_exercises(tx: &Transaction<'_>, exercises: &[FreeExercise]) -> Result<usize, BuildError> {
    let mut count = 0;
    let mut slugs = HashSet::new();
    for exercise in exercises {
        let Some(modality) = modality(exercise) else {
            continue;
        };
        let slug = exercise.id.to_lowercase().replace(['_', ' '], "-");
        if !slugs.insert(slug.clone()) {
            return Err(BuildError::Invalid(format!(
                "duplicate exercise slug {slug}"
            )));
        }
        let targets = source_targets(exercise);
        let activity = (modality == Modality::Cardio)
            .then(|| cardio_activity(exercise))
            .flatten();
        let source = tags::Source {
            id: &exercise.id,
            name: &exercise.name,
            category: &exercise.category,
            force: exercise.force.as_deref(),
            mechanic: exercise.mechanic.as_deref(),
            equipment: exercise.equipment.as_deref(),
            level: exercise.level.as_deref(),
            primary: &exercise.primary_muscles,
        };
        let tags = Tags {
            movement: tags::movement(&source),
            equipment: tags::equipment(&source),
            level: tags::level(&source),
            steps: source_steps(exercise),
        };
        insert_exercise(
            tx,
            &slug,
            &exercise.name,
            modality,
            activity,
            &targets,
            &tags,
        )?;
        count += 1;
    }
    let ids: HashSet<&str> = exercises
        .iter()
        .map(|exercise| exercise.id.as_str())
        .collect();
    if let Some((id, _)) = ROLE_FIXES.iter().find(|(id, _)| !ids.contains(id)) {
        return Err(BuildError::Invalid(format!(
            "role fix for {id}, which the source lacks"
        )));
    }
    for own in &OWN_EXERCISES {
        if !slugs.insert(own.slug.to_owned()) {
            return Err(BuildError::Invalid(format!(
                "duplicate exercise slug {}",
                own.slug
            )));
        }
        let targets = own.targets.iter().copied().collect();
        let tags = Tags {
            movement: MovementSet::EMPTY.with(MovementPattern::Locomotion),
            equipment: own.equipment.iter().copied().collect(),
            level: Some(Level::Beginner),
            // Myos' own rows have no source text: no steps.
            steps: Vec::new(),
        };
        insert_exercise(
            tx,
            own.slug,
            own.name,
            own.modality,
            own.activity,
            &targets,
            &tags,
        )?;
        count += 1;
    }
    Ok(count)
}

#[derive(Debug, Deserialize)]
struct FoundationFile {
    #[serde(rename = "FoundationFoods")]
    foods: Vec<FdcFood>,
}

#[derive(Debug, Deserialize)]
struct LegacyFile {
    #[serde(rename = "SRLegacyFoods")]
    foods: Vec<FdcFood>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FdcFood {
    fdc_id: u64,
    description: String,
    #[serde(default)]
    food_nutrients: Vec<FdcNutrient>,
    #[serde(default)]
    food_portions: Vec<FdcPortion>,
}

#[derive(Debug, Deserialize)]
struct FdcNutrient {
    nutrient: Option<FdcNutrientId>,
    amount: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct FdcNutrientId {
    number: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FdcPortion {
    amount: Option<f64>,
    gram_weight: Option<f64>,
    modifier: Option<String>,
    measure_unit: Option<FdcUnit>,
    portion_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FdcUnit {
    name: Option<String>,
}

/// Per-100 g amounts in Myos units (joules, mg) from FDC nutrient numbers.
fn nutrients(food: &FdcFood) -> BTreeMap<Nutrient, u64> {
    let mut by_number: BTreeMap<&str, f64> = BTreeMap::new();
    for entry in &food.food_nutrients {
        if let (Some(number), Some(amount)) = (
            entry.nutrient.as_ref().and_then(|id| id.number.as_deref()),
            entry.amount,
        ) && amount.is_finite()
            && amount >= 0.0
        {
            by_number.entry(number).or_insert(amount);
        }
    }
    let first = |numbers: &[&str]| {
        numbers
            .iter()
            .find_map(|number| by_number.get(number).copied())
    };
    let mut out = BTreeMap::new();
    let mut put = |nutrient, value: Option<f64>| {
        if let Some(value) = value {
            // Rounded; amounts are small and non-negative.
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked finite and non-negative above"
            )]
            out.insert(nutrient, value.round() as u64);
        }
    };
    // Energy: kJ (268) when present, else kcal (208, then Atwater 957 / 958).
    let energy = first(&["268"]).map(|kj| kj * 1000.0).or_else(|| {
        first(&["208", "957", "958"])
            .map(|kcal| kcal * f64::from(u32::try_from(JOULES_PER_KCAL).unwrap_or(4184)))
    });
    put(Nutrient::Energy, energy);
    let grams = |numbers: &[&str]| first(numbers).map(|grams| grams * 1000.0);
    put(Nutrient::Protein, grams(&["203"]));
    put(Nutrient::Carbohydrate, grams(&["205", "205.2"]));
    put(Nutrient::Fat, grams(&["204", "298"]));
    put(Nutrient::Fiber, grams(&["291"]));
    put(Nutrient::Sugar, grams(&["269", "269.3"]));
    put(Nutrient::SaturatedFat, grams(&["606"]));
    put(Nutrient::Sodium, first(&["307"]));
    out
}

fn portion_label(portion: &FdcPortion) -> Option<String> {
    let amount = portion.amount.filter(|amount| *amount > 0.0)?;
    let unit = portion
        .measure_unit
        .as_ref()
        .and_then(|unit| unit.name.as_deref())
        .filter(|name| !matches!(*name, "undetermined" | "RACC"))
        .map(str::to_owned)
        .or_else(|| portion.modifier.clone().filter(|text| !text.is_empty()))
        .or_else(|| portion.portion_description.clone())?;
    let amount = if amount.fract() == 0.0 {
        format!("{amount:.0}")
    } else {
        format!("{amount}")
    };
    Some(format!("{amount} {}", unit.trim()))
}

/// Insert a food; `false` when it lacks energy or macronutrients.
fn insert_food(tx: &Transaction<'_>, food: &FdcFood) -> Result<bool, BuildError> {
    let amounts = nutrients(food);
    if !amounts.contains_key(&Nutrient::Energy) || !amounts.contains_key(&Nutrient::Protein) {
        return Ok(false);
    }
    let id = catalog_id(&format!("food:fdc:{}", food.fdc_id));
    tx.execute(
        "INSERT INTO food (id) VALUES (?1)",
        [id.as_bytes().as_slice()],
    )?;
    tx.execute(
        "INSERT INTO food_name (food_id, lang, name) VALUES (?1, ?2, ?3)",
        params![id.as_bytes().as_slice(), LANG, food.description.trim()],
    )?;
    for (nutrient, amount) in amounts {
        tx.execute(
            "INSERT INTO food_nutrient (food_id, nutrient, amount_100g) VALUES (?1, ?2, ?3)",
            params![
                id.as_bytes().as_slice(),
                nutrient.code(),
                i64::try_from(amount).unwrap_or(i64::MAX)
            ],
        )?;
    }
    let mut labels = HashSet::new();
    for (position, portion) in food.food_portions.iter().enumerate() {
        let (Some(label), Some(grams)) = (portion_label(portion), portion.gram_weight) else {
            continue;
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to a positive u32 range first"
        )]
        let grams_mg = (grams * 1000.0).round().clamp(1.0, f64::from(u32::MAX)) as u32;
        if grams.is_finite() && grams > 0.0 && labels.insert(label.clone()) {
            tx.execute(
                "INSERT INTO food_portion (food_id, position, lang, label, grams_mg)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id.as_bytes().as_slice(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    LANG,
                    label,
                    grams_mg
                ],
            )?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, category: &str) -> FreeExercise {
        FreeExercise {
            id: id.to_owned(),
            name: id.replace('_', " "),
            category: category.to_owned(),
            equipment: Some("machine".to_owned()),
            force: None,
            mechanic: None,
            level: None,
            primary_muscles: vec!["quadriceps".to_owned()],
            secondary_muscles: Vec::new(),
            instructions: Vec::new(),
        }
    }

    #[test]
    fn the_band_hip_adduction_steps_describe_an_adduction() {
        let mut exercise = source("Band_Hip_Adductions", "strength");
        exercise.instructions = vec![
            "Stand with your left side to the post, and put your right foot through the band, getting it around the ankle.".to_owned(),
            "Keeping the knee straight, raise your right legs out to the side as far as you can.".to_owned(),
        ];
        assert_eq!(
            source_steps(&exercise),
            [
                "Stand with your right side to the post, and put your right foot through the band, getting it around the ankle.",
                "Keeping the knee straight, pull your right leg in and across in front of your left leg as far as you can.",
            ]
        );
    }

    #[test]
    fn steps_are_cleaned_and_lose_repetition_boilerplate() {
        let mut exercise = source("Side_Wrist_Pull", "stretching");
        exercise.instructions = vec![
            "  Stand   tall. ".to_owned(),
            String::new(),
            "Lift it up to shoulder height, as pictured.".to_owned(),
            "Repeat the movement for the prescribed amount of repetitions.".to_owned(),
            "6. Switch arms and repeat the movement.".to_owned(),
            "Repeat for the recommended amount of repetitions.".to_owned(),
        ];
        assert_eq!(
            source_steps(&exercise),
            [
                "Stand tall.",
                "Lift it up to shoulder height.",
                "Switch arms and repeat the movement."
            ]
        );
        for boilerplate in [
            "Repeat the movement for the prescribed amount of repetitions.",
            "Repeat for the desired number of repetitions.",
            "Repeat the movement for the prescribed amount of repetitions of your training program.",
            "Repeat for the recommended amount of times.",
            "Perform the amount of repetitions prescribed in the program.",
        ] {
            assert!(is_repeat_boilerplate(boilerplate), "{boilerplate}");
        }
        assert!(!is_repeat_boilerplate(
            "Repeat for the recommended amount of repetitions on each side."
        ));
    }

    #[test]
    fn source_cardio_entries_map_to_activities() {
        for (id, activity) in [
            ("Running_Treadmill", Some(CardioActivity::Running)),
            ("Bicycling_Stationary", Some(CardioActivity::Cycling)),
            ("Rowing_Stationary", Some(CardioActivity::Rowing)),
            ("Step_Mill", Some(CardioActivity::StairClimbing)),
            ("Trail_Running_Walking", Some(CardioActivity::Hiking)),
            ("Prowler_Sprint", None),
        ] {
            let exercise = source(id, "cardio");
            assert_eq!(modality(&exercise), Some(Modality::Cardio));
            assert_eq!(cardio_activity(&exercise), activity, "{id}");
        }
    }

    fn with_muscles(id: &str, name: &str, primary: &[&str], secondary: &[&str]) -> FreeExercise {
        let mut exercise = source(id, "strength");
        exercise.name = name.to_owned();
        exercise.primary_muscles = primary.iter().map(|&m| m.to_owned()).collect();
        exercise.secondary_muscles = secondary.iter().map(|&m| m.to_owned()).collect();
        exercise
    }

    #[test]
    fn side_and_rotational_trunk_work_targets_the_obliques() {
        let bend = with_muscles(
            "Dumbbell_Side_Bend",
            "Dumbbell Side Bend",
            &["abdominals"],
            &[],
        );
        assert_eq!(
            source_targets(&bend).into_iter().collect::<Vec<_>>(),
            [
                (Muscle::Abs, MuscleRole::Secondary),
                (Muscle::Obliques, MuscleRole::Primary),
            ]
        );
        let crunch = with_muscles("Crunches", "Crunches", &["abdominals"], &[]);
        assert_eq!(
            source_targets(&crunch).into_iter().collect::<Vec<_>>(),
            [(Muscle::Abs, MuscleRole::Primary)]
        );
    }

    #[test]
    fn rear_delt_work_is_told_apart_from_front_delt_work() {
        let apart = with_muscles("Band_Pull_Apart", "Band Pull Apart", &["shoulders"], &[]);
        assert!(source_targets(&apart).contains_key(&Muscle::RearDeltoids));
        let raise = with_muscles(
            "Front_Plate_Raise",
            "Front Plate Raise",
            &["shoulders"],
            &[],
        );
        assert!(source_targets(&raise).contains_key(&Muscle::FrontDeltoids));
    }

    #[test]
    fn side_raises_and_upright_rows_work_the_lateral_deltoid() {
        for (id, name) in [
            ("Side_Lateral_Raise", "Side Lateral Raise"),
            ("Lateral_Raise_-_With_Bands", "Lateral Raise - With Bands"),
            ("One-Arm_Side_Laterals", "One-Arm Side Laterals"),
            ("Upright_Barbell_Row", "Upright Barbell Row"),
            ("Upright_Cable_Row", "Upright Cable Row"),
            (
                "Standing_Low-Pulley_Deltoid_Raise",
                "Standing Low-Pulley Deltoid Raise",
            ),
        ] {
            let exercise = with_muscles(id, name, &["shoulders"], &["traps"]);
            let targets = source_targets(&exercise);
            assert_eq!(
                targets.get(&Muscle::LateralDeltoids),
                Some(&MuscleRole::Primary),
                "{name}"
            );
            assert!(!targets.contains_key(&Muscle::FrontDeltoids), "{name}");
        }
        // Bent over, the raise is rear-delt work.
        for (id, name) in [
            (
                "Dumbbell_Lying_Rear_Lateral_Raise",
                "Dumbbell Lying Rear Lateral Raise",
            ),
            (
                "Bent_Over_Low-Pulley_Side_Lateral",
                "Bent Over Low-Pulley Side Lateral",
            ),
        ] {
            let exercise = with_muscles(id, name, &["shoulders"], &[]);
            assert!(
                source_targets(&exercise).contains_key(&Muscle::RearDeltoids),
                "{name}"
            );
        }
    }

    #[test]
    fn role_fixes_override_the_source() {
        let press = with_muscles(
            "Floor_Press",
            "Floor Press",
            &["triceps"],
            &["chest", "shoulders"],
        );
        let targets = source_targets(&press);
        assert_eq!(targets.get(&Muscle::Chest), Some(&MuscleRole::Primary));
        assert_eq!(targets.get(&Muscle::Triceps), Some(&MuscleRole::Secondary));
        let adduction = with_muscles(
            "Cable_Hip_Adduction",
            "Cable Hip Adduction",
            &["quadriceps"],
            &[],
        );
        assert_eq!(
            source_targets(&adduction).into_iter().collect::<Vec<_>>(),
            [(Muscle::Adductors, MuscleRole::Primary)]
        );
        for (index, (id, _)) in ROLE_FIXES.iter().enumerate() {
            assert!(
                ROLE_FIXES[index + 1..].iter().all(|(other, _)| other != id),
                "{id}"
            );
        }
    }

    #[test]
    fn own_exercises_are_consistent() {
        let mut slugs = HashSet::new();
        for own in &OWN_EXERCISES {
            assert!(slugs.insert(own.slug), "{}", own.slug);
            assert!(own.slug.starts_with("myos-"));
            assert_eq!(
                own.activity.is_some(),
                own.modality == Modality::Cardio,
                "{}",
                own.slug
            );
            assert_ne!(own.targets.len(), 0, "{}", own.slug);
        }
    }
}
