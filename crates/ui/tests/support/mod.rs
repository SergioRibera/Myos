//! A real app over a temporary database for the screen tests: a small
//! catalog file, a fixed clock, in-memory device services, and seeded
//! histories (first day, a trained week).

#![allow(dead_code, reason = "each test binary uses part of the support")]
#![allow(
    unreachable_pub,
    reason = "items shared by test binaries through `mod support`"
)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use freya::prelude::*;
use freya_testing::TestingRunner;
use jiff::Timestamp;
use jiff::civil::{Date, date};
use myos_api::auth::{DeviceInfo, Platform as Os};
use myos_app::platform::{
    Clock, Credential, CredentialRequest, InlineExecutor, KeyValue, Notification,
    NotificationPermission, Notifier, SecretStore, SignInError, SignInMethod, SignInProvider,
    StoreOpener,
};
use myos_app::{HttpBackend, Platform, PlatformError};
use myos_core::code::Code as _;
use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile, EquipmentSet};
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::profile::{Goal, GoalPeriod, Level, Preferences, Theme};
use myos_core::session::{SessionOrigin, SetRecord};
use myos_core::units::Mass;
use myos_store::catalog::{CATALOG_SCHEMA, CATALOG_SCHEMA_VERSION, Reference};
use myos_store::{DatabaseKey, SessionDraft, Store};
use myos_ui::nav::Nav;
use myos_ui::platform::Recorder;
use myos_ui::{Shell, ShellInit};
use myos_uikit::{Environment, FONT_FAMILY, Pointer, fonts};
use zeroize::Zeroizing;

/// The fixed "now": Wednesday 18 November 2026, 10:00 UTC.
pub const NOW_MS: i64 = 1_794_996_000_000;

/// Today on the fixed clock.
#[must_use]
pub const fn today() -> Date {
    date(2026, 11, 18)
}

/// Exercises of the test catalog: id, slug, modality, English and Spanish
/// names, primary and secondary muscles, equipment.
pub struct Fixture {
    pub id: u128,
    pub slug: &'static str,
    pub modality: Modality,
    pub en: &'static str,
    pub es: &'static str,
    pub primary: &'static [Muscle],
    pub secondary: &'static [Muscle],
    pub equipment: &'static [Equipment],
}

/// The id of test exercise `n`.
#[must_use]
pub fn exercise(n: u128) -> ExerciseId {
    ExerciseId::from(uuid::Uuid::from_u128(n))
}

pub const BENCH: u128 = 0x1001;
pub const ROW: u128 = 0x1002;
pub const RDL: u128 = 0x1003;
pub const SQUAT: u128 = 0x1004;
pub const LATERAL: u128 = 0x1005;
pub const RUN: u128 = 0x1006;
pub const SWIM: u128 = 0x1007;
pub const PULL_UP: u128 = 0x1008;

pub const CATALOG: [Fixture; 8] = [
    Fixture {
        id: BENCH,
        slug: "bench-press",
        modality: Modality::Strength,
        en: "Bench press",
        es: "Press de banca",
        primary: &[Muscle::Chest],
        secondary: &[Muscle::Triceps, Muscle::FrontDeltoids],
        equipment: &[Equipment::Barbell, Equipment::Bench],
    },
    Fixture {
        id: ROW,
        slug: "dumbbell-row",
        modality: Modality::Strength,
        en: "Dumbbell row",
        es: "Remo con mancuerna",
        primary: &[Muscle::UpperBack],
        secondary: &[Muscle::Biceps, Muscle::Trapezius],
        equipment: &[Equipment::Dumbbell],
    },
    Fixture {
        id: RDL,
        slug: "romanian-deadlift",
        modality: Modality::Strength,
        en: "Romanian deadlift",
        es: "Peso muerto rumano",
        primary: &[Muscle::Hamstrings],
        secondary: &[Muscle::Glutes, Muscle::LowerBack],
        equipment: &[Equipment::Dumbbell],
    },
    Fixture {
        id: SQUAT,
        slug: "back-squat",
        modality: Modality::Strength,
        en: "Back squat",
        es: "Sentadilla",
        primary: &[Muscle::Quadriceps],
        secondary: &[Muscle::Glutes, Muscle::Adductors],
        equipment: &[Equipment::Barbell],
    },
    Fixture {
        id: LATERAL,
        slug: "lateral-raise",
        modality: Modality::Strength,
        en: "Lateral raise",
        es: "Elevación lateral",
        primary: &[Muscle::LateralDeltoids],
        secondary: &[],
        equipment: &[Equipment::Dumbbell],
    },
    Fixture {
        id: RUN,
        slug: "running",
        modality: Modality::Cardio,
        en: "Running",
        es: "Correr",
        primary: &[Muscle::Quadriceps, Muscle::Calves],
        secondary: &[Muscle::Hamstrings, Muscle::Glutes],
        equipment: &[],
    },
    Fixture {
        id: SWIM,
        slug: "freestyle-swim",
        modality: Modality::Swimming,
        en: "Freestyle swim",
        es: "Natación libre",
        primary: &[Muscle::UpperBack, Muscle::FrontDeltoids],
        secondary: &[Muscle::Triceps],
        equipment: &[Equipment::Pool],
    },
    Fixture {
        id: PULL_UP,
        slug: "pull-up",
        modality: Modality::Calisthenics,
        en: "Pull-up",
        es: "Dominada",
        primary: &[Muscle::UpperBack],
        secondary: &[Muscle::Biceps],
        equipment: &[Equipment::PullUpBar],
    },
];

/// Steps of the test catalog: exercise, language, steps. The bench press
/// has only English steps (a Spanish interface shows them with a note);
/// the squat and the rest have none.
pub const STEPS: [(u128, &str, &[&str]); 5] = [
    (
        RDL,
        "en",
        &[
            "Stand with the dumbbells in front of your thighs, knees slightly bent.",
            "Push your hips back keeping your back neutral.",
            "Lower until you feel the hamstrings stretch, just below the knee.",
            "Come up driving the hips forward, without leaning back.",
        ],
    ),
    (
        RDL,
        "es",
        &[
            "De pie, mancuernas frente a los muslos, rodillas apenas flexionadas.",
            "Lleva la cadera atrás manteniendo la espalda neutra.",
            "Baja hasta sentir tensión en isquios (debajo de la rodilla).",
            "Sube empujando la cadera adelante, sin hiperextender.",
        ],
    ),
    (
        ROW,
        "en",
        &[
            "Place your knee and hand on a bench, back flat, the dumbbell hanging from the other hand.",
            "Pull the dumbbell to the side of your chest, elbow towards the hip.",
            "Lower it under control to the starting position.",
        ],
    ),
    (
        ROW,
        "es",
        &[
            "Apoya la rodilla y la mano en un banco, con la espalda plana y la mancuerna colgando de la otra mano.",
            "Lleva la mancuerna al costado del pecho, con el codo hacia la cadera.",
            "Bájala controlando el peso hasta la posición inicial.",
        ],
    ),
    (
        BENCH,
        "en",
        &[
            "Lie back on a flat bench and take the bar from the rack with your arms locked.",
            "Breathe in and lower the bar slowly until it touches your middle chest.",
            "Push the bar back up with your chest as you breathe out.",
            "When you are done, place the bar back in the rack.",
        ],
    ),
];

/// Which catalog file the app attaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogFile {
    /// The current schema, with steps.
    Current,
    /// A schema 3 catalog, from before step-by-step instructions.
    WithoutSteps,
}

/// Write the test catalog to `path`.
pub fn build_catalog(path: &Path) {
    build_catalog_as(path, CatalogFile::Current);
}

/// Write the test catalog to `path` in the `file` flavor.
pub fn build_catalog_as(path: &Path, file: CatalogFile) {
    let conn = rusqlite::Connection::open(path).expect("catalog file");
    conn.execute_batch(CATALOG_SCHEMA).expect("catalog schema");
    conn.execute(
        "INSERT INTO catalog_meta (key, value) VALUES ('schema_version', ?1), ('version', '7')",
        [CATALOG_SCHEMA_VERSION.to_string()],
    )
    .expect("meta");
    for fixture in CATALOG {
        let equipment = fixture
            .equipment
            .iter()
            .fold(EquipmentSet::default(), |set, item| set.with(*item));
        let activity = match fixture.slug {
            "running" => Some(myos_core::cardio::CardioActivity::Running.code()),
            _ => None,
        };
        conn.execute(
            "INSERT INTO exercise (id, slug, modality, cardio_activity, equipment_mask, level, status)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 1)",
            rusqlite::params![
                uuid::Uuid::from_u128(fixture.id).as_bytes().as_slice(),
                fixture.slug,
                fixture.modality.code(),
                activity,
                equipment.bits().cast_signed(),
            ],
        )
        .expect("exercise");
        for (lang, name) in [("en", fixture.en), ("es", fixture.es)] {
            conn.execute(
                "INSERT INTO exercise_name (exercise_id, lang, name) VALUES (?1, ?2, ?3)",
                rusqlite::params![
                    uuid::Uuid::from_u128(fixture.id).as_bytes().as_slice(),
                    lang,
                    name
                ],
            )
            .expect("name");
        }
        for (muscles, role) in [
            (fixture.primary, MuscleRole::Primary),
            (fixture.secondary, MuscleRole::Secondary),
        ] {
            for muscle in muscles {
                conn.execute(
                    "INSERT INTO exercise_target (exercise_id, muscle, role) VALUES (?1, ?2, ?3)",
                    rusqlite::params![
                        uuid::Uuid::from_u128(fixture.id).as_bytes().as_slice(),
                        muscle.code(),
                        role.code()
                    ],
                )
                .expect("target");
            }
        }
    }
    conn.execute_batch("INSERT INTO exercise_search (exercise_search) VALUES ('rebuild')")
        .expect("search index");
    match file {
        CatalogFile::Current => {
            conn.execute(
                "INSERT INTO source (id, name, license, attribution) VALUES (1, 'test', 'Unlicense', 'test')",
                [],
            )
            .expect("source");
            for (id, lang, steps) in STEPS {
                for (position, text) in (1_i64..).zip(steps) {
                    conn.execute(
                        "INSERT INTO exercise_step (exercise_id, lang, position, text, origin, source)
                         VALUES (?1, ?2, ?3, ?4, ?5, 1)",
                        rusqlite::params![
                            uuid::Uuid::from_u128(id).as_bytes().as_slice(),
                            lang,
                            position,
                            text,
                            if lang == "en" { "source" } else { "human" }
                        ],
                    )
                    .expect("step");
                }
            }
        }
        CatalogFile::WithoutSteps => conn
            .execute_batch(
                "DROP TABLE exercise_step;
                 UPDATE catalog_meta SET value = '3' WHERE key = 'schema_version';",
            )
            .expect("schema 3"),
    }
}

#[derive(Debug, Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl SecretStore for Memory {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, PlatformError> {
        Ok(self
            .0
            .lock()
            .expect("lock")
            .get(key)
            .cloned()
            .map(Zeroizing::new))
    }
    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        self.0
            .lock()
            .expect("lock")
            .insert(key.into(), value.into());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        self.0.lock().expect("lock").remove(key);
        Ok(())
    }
}

impl KeyValue for Memory {
    fn get(&self, key: &str) -> Result<Option<String>, PlatformError> {
        Ok(self.0.lock().expect("lock").get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        self.0
            .lock()
            .expect("lock")
            .insert(key.into(), value.into());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        self.0.lock().expect("lock").remove(key);
        Ok(())
    }
}

#[derive(Debug)]
struct NoSignIn;

impl SignInProvider for NoSignIn {
    fn methods(&self) -> Vec<SignInMethod> {
        vec![SignInMethod::Apple, SignInMethod::Google]
    }
    fn credential(&self, _request: &CredentialRequest) -> Result<Credential, SignInError> {
        Err(SignInError::Unavailable)
    }
}

#[derive(Debug)]
struct Quiet;

impl Notifier for Quiet {
    fn permission(&self) -> NotificationPermission {
        NotificationPermission::NotDetermined
    }
    fn request_permission(&self) -> NotificationPermission {
        NotificationPermission::Granted
    }
    fn schedule(&self, _notification: &Notification) -> Result<(), PlatformError> {
        Ok(())
    }
    fn cancel_prefixed(&self, _prefix: &str) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Debug)]
struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> Timestamp {
        Timestamp::from_millisecond(NOW_MS).expect("valid instant")
    }
    fn offset_min(&self) -> i16 {
        0
    }
}

#[derive(Debug)]
struct Files {
    catalog: PathBuf,
}

impl StoreOpener for Files {
    fn open_secondary(&self) -> Result<Store, myos_store::Error> {
        Err(myos_store::Error::NotFound("secondary"))
    }
    fn reset(&self, store: Store) -> Result<Store, myos_store::Error> {
        Ok(store)
    }
    fn attach_references(&self, store: &mut Store) -> Result<(), myos_store::Error> {
        store
            .attach_reference(Reference::Catalog, &self.catalog)
            .map(drop)
    }
}

/// What the database holds before the app starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seed {
    /// Nothing: onboarding from the start.
    Fresh,
    /// Onboarding done, a goal, nothing logged.
    FirstDay,
    /// A trained week and the weeks before, records, a weigh-in.
    Trained,
    /// [`Seed::Trained`] with a session being logged now.
    Live,
    /// No database at all: every read fails.
    Broken,
    /// [`Seed::Trained`] with routines: the user's own (three days, a
    /// superset), one a professional sent, one saved from a link, and the
    /// own one followed last week.
    Routines,
    /// [`Seed::Routines`] with day B of the own routine being logged now,
    /// two sets of its first exercise done.
    RoutineLive,
    /// [`Seed::FirstDay`] with a routine a professional named Martina sent
    /// and the user accepted, not started yet.
    Professional,
    /// [`Seed::Professional`] without the professional's name.
    ProfessionalUnnamed,
}

/// The own routine of [`Seed::Routines`]: Empuje, Tirón (row and RDL as a
/// superset), Piernas.
#[must_use]
pub fn own_routine() -> myos_core::routine::RoutineContent {
    use myos_core::routine::{EffortTarget, RoutineContent, RoutineDay, RoutineItem};
    let item = |id: u128, sets: u16, reps: (u16, u16), rest: u64| {
        let mut item = RoutineItem::new(exercise(id), sets);
        item.id = myos_core::id::Id::from(uuid::Uuid::from_u128(0x2_0000 + id));
        item.reps = Some(reps);
        item.rest = Some(std::time::Duration::from_secs(rest));
        item.effort = myos_core::session::Rpe::new(8.0).map(EffortTarget::Rpe);
        item
    };
    let day = |n: u128, name: &str| {
        let mut day = RoutineDay::new(name);
        day.id = myos_core::id::Id::from(uuid::Uuid::from_u128(0x3000 + n));
        day
    };
    let mut push = day(1, "Empuje");
    push.push([item(BENCH, 4, (6, 8), 120), item(LATERAL, 3, (12, 15), 60)]);
    let mut pull = day(2, "Tirón");
    pull.push([
        item(PULL_UP, 4, (6, 8), 120),
        item(ROW, 3, (8, 10), 90),
        item(RDL, 3, (8, 8), 120),
    ]);
    pull.group_with_next(1);
    if let Some(first) = pull
        .blocks
        .first_mut()
        .and_then(|block| block.items.first_mut())
    {
        first.note = Some("Agarre prono, bajada controlada".into());
    }
    let mut legs = day(3, "Piernas");
    legs.push([item(SQUAT, 4, (5, 6), 150)]);
    RoutineContent {
        days: vec![push, pull, legs],
    }
}

fn seed_routines(store: &mut Store, live: bool) {
    let content = own_routine();
    let own = store
        .create_routine("Empuje / Tirón / Piernas", &content)
        .expect("own routine");
    let version = store.routine(own).expect("routine").version;
    let mut copy = own_routine();
    for (n, day) in copy.days.iter_mut().enumerate() {
        day.id = myos_core::id::Id::from(uuid::Uuid::from_u128(0x4000 + n as u128));
        for block in &mut day.blocks {
            for item in &mut block.items {
                item.id = myos_core::id::Id::generate();
            }
        }
    }
    copy.days.truncate(2);
    store
        .receive_delivered_routine(
            "Fuerza 4 días",
            uuid::Uuid::from_u128(0x5000),
            Some("Martina"),
            myos_core::id::Id::from(uuid::Uuid::from_u128(0x5001)),
            &copy,
        )
        .expect("delivered");
    copy.days.truncate(1);
    store
        .receive_routine(
            "Full body en casa",
            myos_core::routine::FollowMode::Copy,
            myos_core::id::Id::from(uuid::Uuid::from_u128(0x5002)),
            &copy,
        )
        .expect("saved");
    // Day A last Monday.
    let last = today().checked_sub(jiff::Span::new().days(2)).expect("day");
    let started = jiff::tz::Offset::UTC
        .to_timestamp(last.at(18, 0, 0, 0))
        .expect("instant");
    let past = store
        .start_routine_session(
            SessionDraft {
                started_at: started,
                day: last,
                tz_offset_min: 0,
                origin: SessionOrigin::Routine,
            },
            version,
            Some(content.days[0].id),
        )
        .expect("routine session");
    let bench = &content.days[0].blocks[0].items[0];
    for _ in 0..4 {
        store
            .log_routine_set(past, &lift(BENCH, 92.5, 8), bench.id)
            .expect("tied set");
    }
    store
        .end_session(
            past,
            started
                .checked_add(jiff::SignedDuration::from_mins(50))
                .expect("end"),
        )
        .expect("end");
    if live {
        let now = Timestamp::from_millisecond(NOW_MS).expect("now");
        let id = store
            .start_routine_session(
                SessionDraft {
                    started_at: now
                        .checked_sub(jiff::SignedDuration::from_mins(18))
                        .expect("start"),
                    day: today(),
                    tz_offset_min: 0,
                    origin: SessionOrigin::Routine,
                },
                version,
                Some(content.days[1].id),
            )
            .expect("live routine session");
        let pull_up = &content.days[1].blocks[0].items[0];
        for reps in [8, 7] {
            let set = SetRecord::new(exercise(PULL_UP)).with_reps(reps);
            store
                .log_routine_set(id, &set, pull_up.id)
                .expect("live tied set");
        }
    }
}

/// A started app and where its files are.
pub struct Harness {
    pub dir: PathBuf,
    pub core: myos_ui::Core,
    pub recorder: Recorder,
}

fn session(
    store: &mut Store,
    day: Date,
    hour: i64,
    sets: &[SetRecord],
    end: bool,
) -> myos_core::session::SessionId {
    let started_at = day.at(i8::try_from(hour).expect("hour"), 0, 0, 0);
    let started_at = jiff::tz::Offset::UTC
        .to_timestamp(started_at)
        .expect("instant");
    let id = store
        .start_session(SessionDraft {
            started_at,
            day,
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .expect("session");
    for set in sets {
        store.log_set(id, set).expect("set");
    }
    if end {
        store
            .end_session(
                id,
                started_at
                    .checked_add(jiff::SignedDuration::from_mins(48))
                    .expect("end"),
            )
            .expect("end");
    }
    id
}

fn lift(id: u128, kg: f64, reps: u16) -> SetRecord {
    SetRecord::new(exercise(id)).with_lift(Mass::from_kg(kg).expect("mass"), reps)
}

fn seed(store: &mut Store, seed: Seed, theme: Theme) {
    let preferences = Preferences {
        theme,
        ..Preferences::default()
    };
    store.set_preferences(&preferences).expect("preferences");
    if seed == Seed::Fresh {
        return;
    }
    store
        .set_goal(GoalPeriod {
            from: date(2026, 9, 1),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
        })
        .expect("goal");
    store
        .create_equipment_profile(&EquipmentProfile {
            name: "Gym".into(),
            is_default: true,
            items: [
                Equipment::Barbell,
                Equipment::Dumbbell,
                Equipment::Bench,
                Equipment::PullUpBar,
            ]
            .into_iter()
            .map(|equipment| EquipmentItem {
                equipment,
                max_load: None,
            })
            .collect(),
        })
        .expect("equipment");
    if matches!(seed, Seed::Professional | Seed::ProfessionalUnnamed) {
        let mut content = own_routine();
        content.days.truncate(2);
        store
            .receive_delivered_routine(
                "Fuerza 4 días",
                uuid::Uuid::from_u128(0x5000),
                (seed == Seed::Professional).then_some("Martina"),
                myos_core::id::Id::from(uuid::Uuid::from_u128(0x5001)),
                &content,
            )
            .expect("delivered");
    }
    if matches!(
        seed,
        Seed::FirstDay | Seed::Professional | Seed::ProfessionalUnnamed
    ) {
        return;
    }
    for weeks_back in (1..=8_i64).rev() {
        let day = today()
            .checked_sub(jiff::Span::new().weeks(weeks_back))
            .expect("day");
        let load = 2.5f64.mul_add((8 - weeks_back) as f64, 70.0);
        session(
            store,
            day,
            18,
            &[
                lift(BENCH, load, 8),
                lift(BENCH, load, 8),
                lift(BENCH, load, 7),
                lift(SQUAT, load + 20.0, 6),
                lift(SQUAT, load + 20.0, 6),
                lift(ROW, 22.0 + (8 - weeks_back) as f64, 10),
            ],
            true,
        );
    }
    let monday = date(2026, 11, 16);
    session(
        store,
        monday,
        18,
        &[
            lift(BENCH, 92.5, 8),
            lift(BENCH, 92.5, 8),
            lift(BENCH, 90.0, 9),
            lift(BENCH, 90.0, 8),
            lift(LATERAL, 10.0, 15),
            lift(LATERAL, 10.0, 14),
            lift(SQUAT, 110.0, 6),
            lift(SQUAT, 110.0, 6),
            lift(SQUAT, 110.0, 5),
            lift(RDL, 80.0, 8).with_side(myos_core::session::Side::Left),
        ],
        true,
    );
    session(
        store,
        date(2026, 11, 17),
        7,
        &[SetRecord::new(exercise(RUN))
            .with_duration(std::time::Duration::from_secs(1_680))
            .with_distance(myos_core::units::Distance::from_meters(5_200))],
        true,
    );
    let weigh = |store: &mut Store, day: Date, grams: i64| {
        let measurement = myos_core::body::BodyMeasurement {
            kind: myos_core::body::MeasurementKind::Weight,
            side: None,
            method: myos_core::body::MeasurementMethod::Unspecified,
            value: grams,
            measured_at: jiff::tz::Offset::UTC
                .to_timestamp(day.at(7, 0, 0, 0))
                .expect("instant"),
            day,
            source: myos_core::body::MeasurementSource::Manual,
            note: None,
        };
        store.record_measurement(&measurement, 0).expect("weight");
    };
    weigh(store, date(2026, 11, 10), 79_000);
    weigh(store, date(2026, 11, 14), 78_700);
    weigh(store, date(2026, 11, 18), 78_400);
    if matches!(seed, Seed::Routines | Seed::RoutineLive) {
        seed_routines(store, seed == Seed::RoutineLive);
    }
    if seed == Seed::Live {
        let now = Timestamp::from_millisecond(NOW_MS).expect("now");
        let started = now
            .checked_sub(jiff::SignedDuration::from_mins(18))
            .expect("start");
        let id = store
            .start_session(SessionDraft {
                started_at: started,
                day: today(),
                tz_offset_min: 0,
                origin: SessionOrigin::Manual,
            })
            .expect("live");
        for set in [lift(ROW, 22.0, 10), lift(ROW, 24.0, 10)] {
            store.log_set(id, &set).expect("live set");
        }
    }
}

/// Start an app over a fresh temporary database seeded with `seed`.
pub fn start(name: &str, seed_with: Seed, theme: Theme) -> Harness {
    start_with_server(name, seed_with, theme, "http://127.0.0.1:9")
}

/// [`start`] against the server at `base`.
pub fn start_with_server(name: &str, seed_with: Seed, theme: Theme, base: &str) -> Harness {
    start_with(name, seed_with, theme, base, "es", CatalogFile::Current)
}

/// [`start`] with catalog names and steps in `language` (BCP 47 primary
/// tag) over a catalog of the `file` flavor.
pub fn start_in(
    name: &str,
    seed_with: Seed,
    theme: Theme,
    language: &str,
    file: CatalogFile,
) -> Harness {
    start_with(name, seed_with, theme, "http://127.0.0.1:9", language, file)
}

/// Show the interface in `language` (BCP 47 tag). The language is
/// process-wide: only a test binary of its own may switch it, so the
/// binaries that render English never see it.
pub fn interface_language(language: &str) {
    let i18n = istmo_i18n::I18n::global();
    i18n.set_supported(myos_ui::catalog().languages());
    i18n.set_language(language.parse::<istmo_i18n::Language>().ok());
}

fn start_with(
    name: &str,
    seed_with: Seed,
    theme: Theme,
    base: &str,
    language: &str,
    file: CatalogFile,
) -> Harness {
    let dir = std::env::temp_dir().join(format!(
        "myos-ui-{name}-{}-{}",
        std::process::id(),
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let catalog = dir.join("catalog.db");
    build_catalog_as(&catalog, file);
    let settings = Arc::new(Memory::default());
    if !matches!(seed_with, Seed::Fresh) {
        settings.0.lock().expect("lock").insert(
            "onboarding".into(),
            "welcome,goal,training,start,equipment,body,connect".into(),
        );
    }
    let store = if seed_with == Seed::Broken {
        None
    } else {
        let key = DatabaseKey::generate().expect("key");
        let mut store = Store::open(dir.join("user.db"), &key).expect("store");
        store
            .attach_reference(Reference::Catalog, &catalog)
            .expect("catalog");
        seed(&mut store, seed_with, theme);
        Some(store)
    };
    let platform = Platform {
        secrets: Arc::new(Memory::default()),
        settings,
        sign_in: Arc::new(NoSignIn),
        notifier: Arc::new(Quiet),
        health: Arc::new(myos_app::health::NoHealth),
        stores: Arc::new(Files { catalog }),
        clock: Arc::new(Fixed),
        executor: Arc::new(InlineExecutor),
        device: DeviceInfo {
            device_id: uuid::Uuid::from_u128(1),
            name: Some("Test".into()),
            platform: Os::Linux,
        },
    };
    let backend = HttpBackend::new(base).expect("backend");
    let core = myos_app::App::start(backend, store, platform, language);
    core.set_online(false);
    Harness {
        dir,
        core,
        recorder: Recorder::default(),
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.dir);
    }
}

thread_local! {
    static SHELL: std::cell::RefCell<Option<Shell>> = const { std::cell::RefCell::new(None) };
}

fn app() -> Element {
    myos_ui::Root.into_element()
}

/// A window of `size` over `harness` opened at `nav` with `environment`.
pub fn window(
    harness: &Harness,
    nav: Nav,
    environment: Environment,
    size: (f32, f32),
) -> TestingRunner {
    window_with(harness, nav, environment, size, myos_ui::Feeds::default())
}

/// [`window`] fed by `feeds` (links delivered while it is open).
pub fn window_with(
    harness: &Harness,
    nav: Nav,
    environment: Environment,
    size: (f32, f32),
    feeds: myos_ui::Feeds,
) -> TestingRunner {
    let shell = Shell::from(ShellInit {
        core: harness.core.clone(),
        platform: Rc::new(harness.recorder.clone()),
        links: myos_app::links::PublicLinks::new("https://myos.example").expect("base"),
        environment,
        feeds,
        start: Some(nav),
    });
    let (mut test, ()) = TestingRunner::new(
        app,
        (size.0, size.1).into(),
        move |runner| {
            runner.provide_root_context(move || shell);
        },
        1.,
    );
    for face in fonts::FACES {
        test.set_fonts(HashMap::from([(FONT_FAMILY, face)]));
    }
    test.set_default_fonts(&[FONT_FAMILY.into()]);
    test.sync_and_update();
    test.poll_n(std::time::Duration::from_millis(16), 6);
    test.sync_and_update();
    test
}

/// The phone environment of the tests.
#[must_use]
pub fn phone(text_scale: f32) -> Environment {
    Environment {
        pointer: Pointer::TouchAndroid,
        text_scale,
        safe_area: myos_uikit::Insets {
            top: 24.,
            right: 0.,
            bottom: 16.,
            left: 0.,
        },
        ..Environment::default()
    }
}

/// The desktop environment of the tests.
#[must_use]
pub fn desktop() -> Environment {
    Environment {
        pointer: Pointer::Fine,
        ..Environment::default()
    }
}

/// Where snapshots go, when asked for.
#[must_use]
pub fn snapshot_dir() -> Option<PathBuf> {
    std::env::var_os("MYOS_UI_SNAPSHOT").map(PathBuf::from)
}
