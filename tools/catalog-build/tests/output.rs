//! Smoke test of built reference files: the app's store must attach and
//! read them. Runs when `CATALOG_DIST` points at the build output (CI);
//! skipped otherwise.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::path::PathBuf;

use myos_core::diet::Nutrient;
use myos_core::exercise::ExerciseLookup;
use myos_store::catalog::{Reference, StepOrigin};
use myos_store::{DatabaseKey, Store};

#[test]
fn built_files_open_in_the_app_store() {
    let Some(dist) = std::env::var_os("CATALOG_DIST").map(PathBuf::from) else {
        eprintln!("skipping: CATALOG_DIST not set");
        return;
    };
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    store
        .attach_reference(Reference::Catalog, &dist.join("catalog.db"))
        .unwrap();
    let catalog = store.catalog().unwrap();
    assert!(catalog.len() > 500, "{} exercises", catalog.len());

    let bench = store
        .search_exercises("barbell bench press", "en", 5)
        .unwrap();
    assert_ne!(bench, []);
    let exercise = catalog.exercise(bench[0].id).unwrap();
    assert_ne!(exercise.targets, []);

    let banana = store.search_foods("banana raw", "en", 5).unwrap();
    let food = store.catalog_food(banana[0].id, "en").unwrap().unwrap();
    let energy = food.density.get(Nutrient::Energy).unwrap();
    // Raw banana: about 89 kcal / 100 g.
    assert!((300_000..450_000).contains(&energy), "{energy} J");

    for entry in std::fs::read_dir(&dist).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("off-") && path.extension().is_some_and(|ext| ext == "db") {
            store.attach_reference(Reference::FoodFacts, &path).unwrap();
            store.search_products("a", 1).unwrap();
        }
    }
}

#[test]
fn spanish_names_are_searchable() {
    let Some(dist) = std::env::var_os("CATALOG_DIST").map(PathBuf::from) else {
        return;
    };
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    store
        .attach_reference(Reference::Catalog, &dist.join("catalog.db"))
        .unwrap();
    let bench = store.search_exercises("press de banca", "es", 5).unwrap();
    assert!(
        bench
            .iter()
            .any(|hit| hit.name.starts_with("Press de banca")),
        "{bench:?}"
    );
    // English still finds the row from a Spanish search (alias).
    assert_ne!(store.search_exercises("bench press", "es", 5).unwrap(), []);
    assert_ne!(store.search_foods("manzana", "es", 5).unwrap(), []);
}

#[test]
fn every_exercise_has_a_spanish_name() {
    let Some(dist) = std::env::var_os("CATALOG_DIST").map(PathBuf::from) else {
        return;
    };
    let conn = rusqlite::Connection::open(dist.join("catalog.db")).unwrap();
    let missing: Vec<String> = conn
        .prepare(
            "SELECT n.name FROM exercise_name n
             WHERE n.lang = 'en' AND NOT EXISTS (
               SELECT 1 FROM exercise_name es
               WHERE es.exercise_id = n.exercise_id AND es.lang = 'es')",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn steps_come_in_english_and_by_hand_in_spanish() {
    let Some(dist) = std::env::var_os("CATALOG_DIST").map(PathBuf::from) else {
        return;
    };
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    store
        .attach_reference(Reference::Catalog, &dist.join("catalog.db"))
        .unwrap();
    let bench = store
        .search_exercises("barbell bench press medium grip", "en", 1)
        .unwrap();
    let english = store.exercise_steps(bench[0].id, "en").unwrap().unwrap();
    assert!(english.steps.len() >= 3, "{english:?}");
    assert!(
        english
            .steps
            .iter()
            .all(|step| step.origin == StepOrigin::Source)
    );
    let spanish = store.exercise_steps(bench[0].id, "es").unwrap().unwrap();
    assert_eq!(spanish.lang, "es");
    assert_eq!(spanish.steps.len(), english.steps.len());
    assert!(
        spanish
            .steps
            .iter()
            .all(|step| step.origin == StepOrigin::Human)
    );

    // No step points at the source's pictures, which the catalog lacks.
    let conn = rusqlite::Connection::open(dist.join("catalog.db")).unwrap();
    let pictured: i64 = conn
        .query_row(
            "SELECT count(*) FROM exercise_step WHERE text LIKE '%pictured%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(pictured, 0);
}
