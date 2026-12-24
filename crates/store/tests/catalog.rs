//! Catalog and food-facts files attached read-only.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::path::{Path, PathBuf};

use myos_core::cardio::CardioActivity;
use myos_core::code::Code;
use myos_core::diet::{Nutrient, Nutrients};
use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::exercise::{ExerciseLookup, Modality};
use myos_core::id::Id;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::profile::Level;
use myos_store::catalog::{
    CATALOG_SCHEMA, CATALOG_SCHEMA_VERSION, FOOD_FACTS_SCHEMA, FOOD_FACTS_SCHEMA_VERSION,
    Reference, Step, StepOrigin,
};
use myos_store::{DatabaseKey, Error, Store};
use rusqlite::{Connection, params};
use uuid::Uuid;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        // A space and a `#` check the URI escaping.
        let dir = std::env::temp_dir().join(format!("myos catalog #{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

const BENCH: Uuid = Uuid::from_u128(0x5a7e_0000_0000_5000_8000_0000_0000_0001);
const SQUAT: Uuid = Uuid::from_u128(0x5a7e_0000_0000_5000_8000_0000_0000_0002);
const OATS: Uuid = Uuid::from_u128(0x5a7e_0000_0000_5000_8000_0000_0000_0003);
const RUN: Uuid = Uuid::from_u128(0x5a7e_0000_0000_5000_8000_0000_0000_0004);

/// Movement, equipment and level of the bench press row.
fn tag_bench(conn: &Connection) {
    conn.execute(
        "UPDATE exercise SET movement_mask = ?2, equipment_mask = ?3, level = ?4 WHERE id = ?1",
        params![
            BENCH.as_bytes().as_slice(),
            MovementSet::EMPTY
                .with(MovementPattern::HorizontalPush)
                .bits()
                .cast_signed(),
            // Bit 63: equipment from a newer catalog, kept as is.
            EquipmentSet::EMPTY
                .with(Equipment::Barbell)
                .with(Equipment::Bench)
                .bits()
                .cast_signed()
                | i64::MIN,
            Level::Beginner.code(),
        ],
    )
    .unwrap();
}

/// Steps of the bench press: English, and Spanish by hand and by machine.
fn insert_steps(conn: &Connection) {
    conn.execute(
        "INSERT INTO source (id, name, license, attribution) VALUES (1, 'test', 'Unlicense', 'test')",
        [],
    )
    .unwrap();
    // The unknown origin comes from a newer catalog: written past the check.
    conn.execute_batch("PRAGMA ignore_check_constraints = ON")
        .unwrap();
    for (lang, position, text, origin) in [
        ("en", 1, "Lie on the bench.", "source"),
        ("en", 2, "Lower the bar to your chest.", "source"),
        ("es", 1, "Acuéstate en el banco.", "human"),
        ("es", 2, "Baja la barra al pecho.", "machine"),
        ("es", 3, "Repite.", "curated"),
    ] {
        conn.execute(
            "INSERT INTO exercise_step (exercise_id, lang, position, text, origin, source)
             VALUES (?1, ?2, ?3, ?4, ?5, 1)",
            params![BENCH.as_bytes().as_slice(), lang, position, text, origin],
        )
        .unwrap();
    }
}

fn build_catalog(path: &Path, version: u32) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(CATALOG_SCHEMA).unwrap();
    conn.execute(
        "INSERT INTO catalog_meta (key, value) VALUES ('schema_version', ?1), ('version', ?2)",
        [CATALOG_SCHEMA_VERSION.to_string(), version.to_string()],
    )
    .unwrap();
    for (id, slug, status, modality, activity, en, es) in [
        (
            BENCH,
            "bench-press",
            1,
            Modality::Strength,
            None,
            "Bench press",
            "Press de banca",
        ),
        (
            SQUAT,
            "back-squat",
            2,
            Modality::Strength,
            None,
            "Back squat",
            "Sentadilla",
        ),
        (
            RUN,
            "running",
            1,
            Modality::Cardio,
            Some(CardioActivity::Running),
            "Running",
            "Correr",
        ),
    ] {
        conn.execute(
            "INSERT INTO exercise (id, slug, modality, cardio_activity, status)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id.as_bytes().as_slice(),
                slug,
                modality.code(),
                activity.map(CardioActivity::code),
                status
            ],
        )
        .unwrap();
        for (lang, name) in [("en", en), ("es", es)] {
            conn.execute(
                "INSERT INTO exercise_name (exercise_id, lang, name) VALUES (?1, ?2, ?3)",
                params![id.as_bytes().as_slice(), lang, name],
            )
            .unwrap();
        }
    }
    tag_bench(&conn);
    conn.execute(
        "INSERT INTO exercise_target (exercise_id, muscle, role) VALUES (?1, ?2, ?3)",
        params![
            BENCH.as_bytes().as_slice(),
            Muscle::Chest.code(),
            MuscleRole::Primary.code()
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO food (id) VALUES (?1)",
        [OATS.as_bytes().as_slice()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO food_name (food_id, lang, name, aliases) VALUES (?1, 'es', 'Avena', 'copos')",
        [OATS.as_bytes().as_slice()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO food_nutrient (food_id, nutrient, amount_100g) VALUES (?1, ?2, 13000)",
        params![OATS.as_bytes().as_slice(), Nutrient::Protein.code()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO food_portion (food_id, position, lang, label, grams_mg)
         VALUES (?1, 1, 'es', '1 taza', 80000)",
        [OATS.as_bytes().as_slice()],
    )
    .unwrap();
    insert_steps(&conn);
    conn.execute_batch(
        "INSERT INTO exercise_search (exercise_search) VALUES ('rebuild');
         INSERT INTO food_search (food_search) VALUES ('rebuild');",
    )
    .unwrap();
}

fn build_food_facts(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(FOOD_FACTS_SCHEMA).unwrap();
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', ?1), ('version', '7'),
           ('country', 'ar'), ('license', 'ODbL 1.0'), ('attribution', '')",
        [FOOD_FACTS_SCHEMA_VERSION.to_string()],
    )
    .unwrap();
    // Protein (code 2) 25 000 mg per 100 g as a nutrient TLV.
    let nutrients = vec![2_u8, 3, 0xa8, 0xc3, 0x01];
    conn.execute(
        "INSERT INTO product (barcode, name, brand, nutrients) VALUES ('7790001', 'Yogur griego', 'Tambo', ?1)",
        [nutrients],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO product_search (product_search) VALUES ('rebuild')",
        [],
    )
    .unwrap();
}

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

#[test]
fn catalog_exercises_and_foods_are_found() {
    let dir = Dir::new();
    let path = dir.path("catalog.db");
    build_catalog(&path, 3);
    let mut store = store();
    assert!(store.catalog().unwrap().is_empty(), "nothing attached yet");
    assert_eq!(store.catalog_sources().unwrap(), Vec::new());
    assert_eq!(
        store
            .attach_reference(Reference::Catalog, &path)
            .unwrap()
            .version,
        3
    );

    let catalog = store.catalog().unwrap();
    assert_eq!((catalog.version, catalog.len()), (3, 3));
    let sources = store.catalog_sources().unwrap();
    assert_eq!(
        sources
            .iter()
            .map(|source| (source.name.as_str(), source.license.as_str()))
            .collect::<Vec<_>>(),
        [("test", "Unlicense")]
    );
    let bench = catalog.exercise(Id::from(BENCH)).unwrap();
    assert_eq!(bench.targets[0].muscle, Muscle::Chest);
    assert_eq!(bench.activity, None);
    assert_eq!(
        bench.movement.iter().collect::<Vec<_>>(),
        [MovementPattern::HorizontalPush]
    );
    assert_eq!(
        bench.equipment.iter().collect::<Vec<_>>(),
        [Equipment::Barbell, Equipment::Bench]
    );
    assert_eq!(bench.equipment.bits() >> 63, 1);
    assert_eq!(bench.level, Some(Level::Beginner));
    let active: Vec<_> = catalog.active().map(|exercise| exercise.id).collect();
    assert_eq!(active.len(), 2);
    assert!(!active.contains(&Id::from(SQUAT)));
    let run = catalog.exercise(Id::from(RUN)).unwrap();
    assert_eq!(
        (run.modality, run.activity),
        (Modality::Cardio, Some(CardioActivity::Running))
    );
    // Retired exercises still resolve for history but are not searchable.
    assert!(catalog.exercise(Id::from(SQUAT)).is_some());
    assert_eq!(store.search_exercises("sentad", "es", 10).unwrap(), []);

    let hits = store.search_exercises("pres banc", "es", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "Press de banca");
    // Diacritics folded, FTS syntax inert.
    assert_eq!(
        store
            .search_exercises("BENCH\" OR", "en", 10)
            .unwrap()
            .len(),
        0
    );
    assert_eq!(store.search_exercises("bénch", "en", 10).unwrap().len(), 1);

    let foods = store.search_foods("copos", "es", 10).unwrap();
    assert_eq!(foods[0].id, Id::from(OATS));
    let oats = store.catalog_food(Id::from(OATS), "es").unwrap().unwrap();
    assert_eq!(
        oats.density,
        Nutrients::default().with(Nutrient::Protein, 13_000)
    );
    assert_eq!(oats.portions[0].grams_mg, 80_000);
    assert!(store.catalog_food(Id::from(OATS), "en").unwrap().is_none());
}

#[test]
fn catalog_files_are_never_written_and_can_be_replaced() {
    let dir = Dir::new();
    let current = dir.path("catalog.db");
    let next = dir.path("catalog.next.db");
    build_catalog(&current, 1);
    build_catalog(&next, 2);
    let before = std::fs::read(&current).unwrap();

    let mut store = store();
    store
        .attach_reference(Reference::Catalog, &current)
        .unwrap();
    store.search_exercises("bench", "en", 5).unwrap();
    assert_eq!(std::fs::read(&current).unwrap(), before);
    let first = store.catalog().unwrap();
    assert_eq!(first.version, 1);
    assert!(!first.is_empty());
    assert_eq!(store.catalog().unwrap().len(), first.len(), "read again");

    // Cached statements on the attached file do not block the swap, and
    // the exercises already read are not the new file's.
    let info = store.replace_catalog(&next, &current).unwrap();
    assert_eq!(info.version, 2);
    assert_eq!(store.catalog().unwrap().version, 2);
    assert!(!next.exists());

    store.detach_reference(Reference::Catalog).unwrap();
    assert!(store.catalog().unwrap().is_empty());
}

#[test]
fn steps_come_in_the_asked_language_or_english() {
    let dir = Dir::new();
    let path = dir.path("catalog.db");
    build_catalog(&path, 1);
    let mut store = store();
    let bench = Id::from(BENCH);
    assert_eq!(
        store.exercise_steps(bench, "es").unwrap(),
        None,
        "no catalog"
    );
    store.attach_reference(Reference::Catalog, &path).unwrap();

    let spanish = store.exercise_steps(bench, "es").unwrap().unwrap();
    assert_eq!(spanish.lang, "es");
    assert_eq!(
        spanish.steps,
        [
            Step {
                text: "Acuéstate en el banco.".into(),
                origin: StepOrigin::Human,
            },
            Step {
                text: "Baja la barra al pecho.".into(),
                origin: StepOrigin::Machine,
            },
        ]
    );
    let french = store.exercise_steps(bench, "fr").unwrap().unwrap();
    assert_eq!(french.lang, "en");
    assert_eq!(french.steps.len(), 2);
    assert_eq!(french.steps[0].origin, StepOrigin::Source);

    let none = store.exercise_steps(Id::from(RUN), "es").unwrap().unwrap();
    assert_eq!(none.steps, []);
    let unknown = store
        .exercise_steps(Id::from(Uuid::from_u128(9)), "es")
        .unwrap()
        .unwrap();
    assert_eq!(unknown.steps, []);
}

#[test]
fn catalogs_from_before_steps_still_attach() {
    let dir = Dir::new();
    let path = dir.path("catalog-3.db");
    build_catalog(&path, 5);
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "DROP TABLE exercise_step;
         UPDATE catalog_meta SET value = '3' WHERE key = 'schema_version';",
    )
    .unwrap();
    drop(conn);
    assert!(Reference::Catalog.reads(3));
    let mut store = store();
    let info = store.attach_reference(Reference::Catalog, &path).unwrap();
    assert_eq!(info.version, 5);
    assert!(store.catalog().unwrap().exercise(Id::from(BENCH)).is_some());
    assert_eq!(store.exercise_steps(Id::from(BENCH), "es").unwrap(), None);
}

#[test]
fn files_of_another_schema_are_refused() {
    let dir = Dir::new();
    // 1, 2: catalogs from before exercises carried a cardio activity and
    // movement patterns, equipment and level.
    for schema in ["99", "5", "1", "2"] {
        let path = dir.path(&format!("other-{schema}.db"));
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(CATALOG_SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO catalog_meta (key, value) VALUES ('schema_version', ?1), ('version', '1')",
            [schema],
        )
        .unwrap();
        drop(conn);
        let mut store = store();
        assert!(matches!(
            store.attach_reference(Reference::Catalog, &path),
            Err(Error::ReferenceUnreadable)
        ));
        assert!(store.catalog().unwrap().is_empty(), "left detached");
    }
    let mut store = store();
    assert!(matches!(
        store.attach_reference(Reference::Catalog, &dir.path("missing.db")),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn products_are_found_by_barcode_and_name() {
    let dir = Dir::new();
    let path = dir.path("off-ar.db");
    build_food_facts(&path);
    let mut store = store();
    assert!(store.product("7790001").unwrap().is_none());
    assert_eq!(store.food_facts_info().unwrap(), None);
    store.attach_reference(Reference::FoodFacts, &path).unwrap();
    let info = store.food_facts_info().unwrap().unwrap();
    assert_eq!(info.country.as_deref(), Some("ar"));
    assert_eq!(info.license.as_deref(), Some("ODbL 1.0"));
    assert_eq!(info.attribution, None, "an empty value reads as none");
    let yogurt = store.product("7790001").unwrap().unwrap();
    assert_eq!(yogurt.brand.as_deref(), Some("Tambo"));
    assert_eq!(yogurt.density.get(Nutrient::Protein), Some(25_000));
    assert_eq!(store.search_products("griego", 5).unwrap()[0].id, "7790001");
    assert!(store.product("000").unwrap().is_none());
}

#[test]
fn english_names_answer_when_a_language_has_none() {
    let dir = Dir::new();
    let path = dir.path("catalog.db");
    build_catalog(&path, 1);
    let mut store = store();
    store.attach_reference(Reference::Catalog, &path).unwrap();
    // No German names: the English ones answer.
    let hits = store.search_exercises("bench", "de", 5).unwrap();
    assert_eq!(hits[0].name, "Bench press");
}

#[test]
fn an_unreadable_replacement_keeps_the_current_file() {
    let dir = Dir::new();
    let current = dir.path("catalog.db");
    let next = dir.path("catalog.next.db");
    build_catalog(&current, 1);
    std::fs::write(&next, b"not a database").unwrap();
    let mut store = store();
    store
        .attach_reference(Reference::Catalog, &current)
        .unwrap();
    assert!(store.replace_catalog(&next, &current).is_err());
    assert!(!next.exists());
    assert_eq!(store.catalog().unwrap().version, 1);
}

#[test]
fn exercise_names_follow_the_language_and_cover_custom_exercises() {
    let dir = Dir::new();
    let path = dir.path("catalog.db");
    build_catalog(&path, 1);
    let mut store = store();
    store.attach_reference(Reference::Catalog, &path).unwrap();
    let custom = store
        .create_custom_exercise(&myos_store::ExerciseDraft::new(
            "Sled push",
            Modality::Strength,
        ))
        .unwrap();
    let bench = Id::from(BENCH);
    let unknown = Id::from(Uuid::now_v7());
    let names = store
        .exercise_names(&[bench, custom, unknown], "es")
        .unwrap();
    assert_eq!(
        names.get(&bench).map(String::as_str),
        Some("Press de banca")
    );
    assert_eq!(names.get(&custom).map(String::as_str), Some("Sled push"));
    assert!(!names.contains_key(&unknown));
    let names = store.exercise_names(&[bench], "de").unwrap();
    assert_eq!(names.get(&bench).map(String::as_str), Some("Bench press"));
}

fn train_bench(store: &mut Store) {
    let session = store
        .start_session(myos_store::SessionDraft {
            started_at: jiff::Timestamp::from_second(1_795_000_000).unwrap(),
            day: jiff::civil::date(2026, 11, 18),
            tz_offset_min: 0,
            origin: myos_core::session::SessionOrigin::Manual,
        })
        .unwrap();
    store
        .log_set(
            session,
            &myos_core::session::SetRecord::new(Id::from(BENCH))
                .with_lift(myos_core::units::Mass::from_kg(60.0).unwrap(), 8),
        )
        .unwrap();
}

#[test]
fn a_replacement_missing_exercises_the_history_uses_is_refused() {
    let dir = Dir::new();
    let current = dir.path("catalog.db");
    let next = dir.path("catalog.next.db");
    build_catalog(&current, 1);
    build_catalog(&next, 2);
    {
        let conn = Connection::open(&next).unwrap();
        conn.pragma_update(None, "foreign_keys", false).unwrap();
        conn.execute(
            "DELETE FROM exercise WHERE id = ?1",
            [BENCH.as_bytes().as_slice()],
        )
        .unwrap();
    }
    let mut store = store();
    store
        .attach_reference(Reference::Catalog, &current)
        .unwrap();
    train_bench(&mut store);
    assert!(store.replace_catalog(&next, &current).is_err());
    assert!(!next.exists());
    assert_eq!(store.catalog().unwrap().version, 1, "the current one stays");
}

#[test]
fn without_any_catalog_a_replacement_missing_exercises_is_still_taken() {
    let dir = Dir::new();
    let current = dir.path("catalog.db");
    let first = dir.path("catalog.first.db");
    let next = dir.path("catalog.next.db");
    build_catalog(&first, 1);
    build_catalog(&next, 2);
    {
        let conn = Connection::open(&next).unwrap();
        conn.pragma_update(None, "foreign_keys", false).unwrap();
        conn.execute(
            "DELETE FROM exercise WHERE id = ?1",
            [BENCH.as_bytes().as_slice()],
        )
        .unwrap();
    }
    // History points at the bench press, and the installed catalog is gone.
    let mut store = store();
    store.attach_reference(Reference::Catalog, &first).unwrap();
    train_bench(&mut store);
    store.detach_reference(Reference::Catalog).unwrap();
    let info = store.replace_catalog(&next, &current).unwrap();
    assert_eq!(info.version, 2);
    assert_eq!(store.catalog().unwrap().version, 2, "a catalog again");
}

#[cfg(unix)]
#[test]
fn a_swap_that_cannot_rename_keeps_the_current_catalog_attached() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = Dir::new();
    let current = dir.path("catalog.db");
    let next = dir.path("catalog.next.db");
    build_catalog(&current, 1);
    build_catalog(&next, 2);
    let mut store = store();
    store
        .attach_reference(Reference::Catalog, &current)
        .unwrap();
    // A directory that refuses the rename (root ignores the mode: skip).
    let folder = current.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe = folder.join("probe");
    let writable = std::fs::write(&probe, b"").is_ok();
    let result = store.replace_catalog(&next, &current);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        return;
    }
    assert!(result.is_err());
    assert_eq!(store.catalog().unwrap().version, 1, "still attached");
}
