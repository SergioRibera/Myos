//! A real app over a temporary database for the screen tests: a small
//! catalog file, a fixed clock, in-memory device services, and seeded
//! histories (first day, a trained week).

#![allow(dead_code, reason = "each test binary uses part of the support")]
#![allow(
    unreachable_pub,
    reason = "items shared by test binaries through `mod support`"
)]

pub mod cut;
pub mod routes;
pub mod server;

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
    /// The current one plus the exercises that have a movement
    /// ([`with_movements`]).
    WithMovements,
}

/// The catalog exercises with a movement: a squat, a cable row and a
/// dumbbell bench press, under their real ids.
fn with_movements() -> [Fixture; 3] {
    let id = |slug| {
        myos_core::starter::catalog_exercise_id(slug)
            .uuid()
            .as_u128()
    };
    [
        Fixture {
            id: id("bodyweight-squat"),
            slug: "bodyweight-squat",
            modality: Modality::Calisthenics,
            en: "Bodyweight squat",
            es: "Sentadilla sin peso",
            primary: &[Muscle::Quadriceps],
            secondary: &[Muscle::Glutes, Muscle::Hamstrings],
            equipment: &[],
        },
        Fixture {
            id: id("seated-cable-rows"),
            slug: "seated-cable-rows",
            modality: Modality::Strength,
            en: "Seated cable row",
            es: "Remo sentado en polea",
            primary: &[Muscle::UpperBack],
            secondary: &[Muscle::Biceps, Muscle::Trapezius],
            equipment: &[Equipment::Cable],
        },
        Fixture {
            id: id("dumbbell-bench-press"),
            slug: "dumbbell-bench-press",
            modality: Modality::Strength,
            en: "Dumbbell bench press",
            es: "Press de banca con mancuernas",
            primary: &[Muscle::Chest],
            secondary: &[Muscle::Triceps, Muscle::FrontDeltoids],
            equipment: &[Equipment::Dumbbell, Equipment::Bench],
        },
    ]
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
    let moving = (file == CatalogFile::WithMovements).then(with_movements);
    for fixture in CATALOG.into_iter().chain(moving.into_iter().flatten()) {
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
    build_foods(&conn);
    match file {
        CatalogFile::Current | CatalogFile::WithMovements => {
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

/// Foods of the test catalog: id, English and Spanish names, kcal,
/// protein, carbohydrate and fat per 100 g, and one portion (English and
/// Spanish label, grams).
pub struct FoodFixture {
    pub id: u128,
    pub en: &'static str,
    pub es: &'static str,
    pub per_100: (u64, u64, u64, u64),
    pub portion: Option<(&'static str, &'static str, u32)>,
}

pub const EGG: u128 = 0x7001;
pub const EGG_WHITES: u128 = 0x7002;
pub const TOAST: u128 = 0x7003;
pub const OATS: u128 = 0x7004;
pub const YOGURT: u128 = 0x7005;
pub const BANANA: u128 = 0x7006;
pub const CHICKEN: u128 = 0x7007;
pub const RICE: u128 = 0x7008;
pub const SALMON: u128 = 0x7009;
pub const POTATO: u128 = 0x700A;

pub const FOODS: [FoodFixture; 10] = [
    FoodFixture {
        id: EGG,
        en: "Whole egg",
        es: "Huevo entero",
        per_100: (143, 12_600, 700, 9_500),
        portion: Some(("1 egg", "unidad", 50_000)),
    },
    FoodFixture {
        id: EGG_WHITES,
        en: "Egg whites",
        es: "Claras de huevo",
        per_100: (52, 10_900, 700, 200),
        portion: None,
    },
    FoodFixture {
        id: TOAST,
        en: "Whole wheat toast",
        es: "Tostada integral",
        per_100: (267, 13_000, 41_000, 3_500),
        portion: Some(("1 slice", "rebanada", 30_000)),
    },
    FoodFixture {
        id: OATS,
        en: "Oats",
        es: "Avena",
        per_100: (379, 13_200, 67_700, 6_500),
        portion: Some(("1 cup", "taza", 80_000)),
    },
    FoodFixture {
        id: YOGURT,
        en: "Greek yogurt",
        es: "Yogur griego",
        per_100: (97, 9_000, 3_900, 5_000),
        portion: None,
    },
    FoodFixture {
        id: BANANA,
        en: "Banana",
        es: "Banana",
        per_100: (89, 1_100, 22_800, 300),
        portion: Some(("1 banana", "unidad", 120_000)),
    },
    FoodFixture {
        id: CHICKEN,
        en: "Chicken breast",
        es: "Pechuga de pollo",
        per_100: (165, 31_000, 0, 3_600),
        portion: None,
    },
    FoodFixture {
        id: RICE,
        en: "White rice, cooked",
        es: "Arroz blanco cocido",
        per_100: (130, 2_700, 28_200, 300),
        portion: Some(("1 cup", "taza", 160_000)),
    },
    FoodFixture {
        id: SALMON,
        en: "Salmon",
        es: "Salmón",
        per_100: (208, 20_400, 0, 13_400),
        portion: None,
    },
    FoodFixture {
        id: POTATO,
        en: "Potato, boiled",
        es: "Papa hervida",
        per_100: (87, 1_900, 20_100, 100),
        portion: Some(("1 potato", "unidad", 150_000)),
    },
];

fn build_foods(conn: &rusqlite::Connection) {
    for food in FOODS {
        let id = uuid::Uuid::from_u128(food.id);
        let key = id.as_bytes().as_slice();
        conn.execute("INSERT INTO food (id) VALUES (?1)", [key])
            .expect("food");
        for (lang, name) in [("en", food.en), ("es", food.es)] {
            conn.execute(
                "INSERT INTO food_name (food_id, lang, name) VALUES (?1, ?2, ?3)",
                rusqlite::params![key, lang, name],
            )
            .expect("food name");
        }
        let (kcal, protein, carbs, fat) = food.per_100;
        for (nutrient, amount) in [(1_i64, kcal * 4_184), (2, protein), (3, carbs), (4, fat)] {
            conn.execute(
                "INSERT INTO food_nutrient (food_id, nutrient, amount_100g) VALUES (?1, ?2, ?3)",
                rusqlite::params![key, nutrient, amount.cast_signed()],
            )
            .expect("food nutrient");
        }
        if let Some((en, es, grams_mg)) = food.portion {
            for (lang, label) in [("en", en), ("es", es)] {
                conn.execute(
                    "INSERT INTO food_portion (food_id, position, lang, label, grams_mg)
                     VALUES (?1, 0, ?2, ?3, ?4)",
                    rusqlite::params![key, lang, label, grams_mg],
                )
                .expect("food portion");
            }
        }
    }
    conn.execute_batch("INSERT INTO food_search (food_search) VALUES ('rebuild')")
        .expect("food search index");
}

/// A catalog food of the test catalog.
#[must_use]
pub fn food(n: u128) -> myos_core::diet::FoodRef {
    myos_core::diet::FoodRef::Catalog(myos_core::id::Id::from(uuid::Uuid::from_u128(n)))
}

/// The barcode of the test products file's yogurt.
pub const PRODUCT_BARCODE: &str = "7790001000017";

/// Write a products file (`off-ar.db`) with one yogurt to `path`.
pub fn build_food_facts(path: &Path) {
    use myos_store::catalog::{FOOD_FACTS_SCHEMA, FOOD_FACTS_SCHEMA_VERSION};
    let conn = rusqlite::Connection::open(path).expect("products file");
    conn.execute_batch(FOOD_FACTS_SCHEMA)
        .expect("products schema");
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', ?1), ('version', '1'),
           ('country', 'ar'), ('license', 'ODbL 1.0'), ('attribution', 'Open Food Facts')",
        [FOOD_FACTS_SCHEMA_VERSION.to_string()],
    )
    .expect("products meta");
    let mut nutrients = myos_store::tlv::Tlv::default();
    nutrients
        .put_uint(1, 97 * 4_184)
        .put_uint(2, 9_000)
        .put_uint(3, 3_900)
        .put_uint(4, 5_000);
    conn.execute(
        "INSERT INTO product (barcode, name, brand, quantity, nutrients)
         VALUES (?1, 'Yogur griego natural', 'La Serenísima', '190 g', ?2)",
        rusqlite::params![PRODUCT_BARCODE, nutrients.encode()],
    )
    .expect("product");
    conn.execute_batch("INSERT INTO product_search (product_search) VALUES ('rebuild')")
        .expect("product search");
}

impl Harness {
    /// Attach the test products file (barcode lookups find the yogurt).
    pub fn attach_food_facts(&self) {
        let path = self.dir.join("off-ar.db");
        build_food_facts(&path);
        self.core
            .catalog()
            .update(|store| store.attach_reference(Reference::FoodFacts, &path))
            .expect("store")
            .expect("products attached");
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

thread_local! {
    /// This test's device offers no provider (sign-in methods are read
    /// while rendering, on the test's thread).
    static NO_PROVIDERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// From now on this test's device offers no sign-in provider.
#[allow(dead_code, reason = "shared by several test binaries")]
pub fn without_providers() {
    NO_PROVIDERS.with(|cell| cell.set(true));
}

#[derive(Debug)]
struct NoSignIn;

impl SignInProvider for NoSignIn {
    fn methods(&self) -> Vec<SignInMethod> {
        if NO_PROVIDERS.with(std::cell::Cell::get) {
            return Vec::new();
        }
        vec![SignInMethod::Apple, SignInMethod::Google]
    }
    fn credential(&self, _request: &CredentialRequest) -> Result<Credential, SignInError> {
        Err(SignInError::Unavailable)
    }
    /// The browser comes back with a fixed code, as a user who allowed
    /// it.
    fn authorize(
        &self,
        request: &myos_app::platform::AuthorizeRequest,
    ) -> Result<myos_app::platform::AuthorizationGrant, SignInError> {
        assert_eq!(request.scope, myos_api::strava::SCOPE);
        Ok(myos_app::platform::AuthorizationGrant {
            code: myos_api::Secret("strava-code".into()),
            redirect_uri: "https://myos.example/strava/callback".into(),
            scope: "read,activity:read_all".into(),
        })
    }
}

/// Remote push whose availability the test sets (unsupported at first,
/// as on a desktop).
#[derive(Debug)]
pub struct Pushes(Mutex<Option<Result<(), myos_app::platform::PushRegisterError>>>);

impl Default for Pushes {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl Pushes {
    /// Registering succeeds (`Some(Ok)`), fails with the error, or the
    /// device has no push service (`None`).
    pub fn set(&self, outcome: Option<Result<(), myos_app::platform::PushRegisterError>>) {
        *self.0.lock().expect("lock") = outcome;
    }
}

impl myos_app::platform::PushService for Pushes {
    fn availability(&self) -> myos_app::platform::PushAvailability {
        use myos_app::platform::{PushAvailability, PushRegisterError};
        match &*self.0.lock().expect("lock") {
            None | Some(Err(PushRegisterError::Unsupported)) => PushAvailability::Unsupported,
            Some(Err(PushRegisterError::NoDistributor)) => PushAvailability::NoDistributor,
            Some(_) => PushAvailability::Available,
        }
    }
    fn register(
        &self,
        _vapid_key: &str,
    ) -> Result<myos_app::platform::PushRegistration, myos_app::platform::PushRegisterError> {
        use base64::Engine as _;
        let outcome = self
            .0
            .lock()
            .expect("lock")
            .clone()
            .unwrap_or(Err(myos_app::platform::PushRegisterError::Unsupported));
        outcome.map(|()| {
            let mut point = [7_u8; 65];
            point[0] = 4;
            myos_app::platform::PushRegistration {
                provider: myos_api::push::PushProvider::UnifiedPush,
                endpoint: myos_api::Secret("https://ntfy.example/upTest".into()),
                p256dh: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(point),
                auth: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([1_u8; 16]),
            }
        })
    }
    fn distributors(&self) -> Vec<myos_app::platform::Distributor> {
        vec![
            myos_app::platform::Distributor {
                name: "ntfy".into(),
                f_droid: "https://f-droid.org/en/packages/io.heckel.ntfy/".into(),
                google_play: Some(
                    "https://play.google.com/store/apps/details?id=io.heckel.ntfy".into(),
                ),
            },
            myos_app::platform::Distributor {
                name: "Sunup".into(),
                f_droid: "https://f-droid.org/en/packages/org.unifiedpush.distributor.sunup/"
                    .into(),
                google_play: None,
            },
        ]
    }
}

/// Notifications with a permission the test sets (not asked yet at
/// first; asking grants it).
#[derive(Debug)]
pub struct Quiet(Mutex<NotificationPermission>);

impl Default for Quiet {
    fn default() -> Self {
        Self(Mutex::new(NotificationPermission::NotDetermined))
    }
}

impl Quiet {
    /// Answer `permission` from now on.
    pub fn set(&self, permission: NotificationPermission) {
        *self.0.lock().expect("lock") = permission;
    }
}

impl Notifier for Quiet {
    fn permission(&self) -> NotificationPermission {
        *self.0.lock().expect("lock")
    }
    fn request_permission(&self) -> NotificationPermission {
        let mut permission = self.0.lock().expect("lock");
        if *permission == NotificationPermission::NotDetermined {
            *permission = NotificationPermission::Granted;
        }
        *permission
    }
    fn schedule(&self, _notification: &Notification) -> Result<(), PlatformError> {
        Ok(())
    }
    fn cancel_prefixed(&self, _prefix: &str) -> Result<(), PlatformError> {
        Ok(())
    }
    fn cancel(&self, _id: &str) -> Result<(), PlatformError> {
        Ok(())
    }
}

/// How far the clock of the apps in this test binary moved past
/// [`NOW_MS`] ([`advance_clock`]).
static CLOCK_SHIFT_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Move the clock of every app in this test binary forward by `by`: a test
/// that does is its own binary.
pub fn advance_clock(by: std::time::Duration) {
    let by = i64::try_from(by.as_millis()).expect("a short advance");
    CLOCK_SHIFT_MS.fetch_add(by, std::sync::atomic::Ordering::SeqCst);
}

#[derive(Debug)]
struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> Timestamp {
        let shift = CLOCK_SHIFT_MS.load(std::sync::atomic::Ordering::SeqCst);
        Timestamp::from_millisecond(NOW_MS + shift).expect("valid instant")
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

/// A health store whose availability the test sets (none at first);
/// access is granted and there is nothing to import.
#[derive(Debug)]
pub struct Health(
    Mutex<myos_app::health::HealthAvailability>,
    std::sync::atomic::AtomicBool,
    /// How many times the store's page was opened.
    std::sync::atomic::AtomicU32,
);

impl Default for Health {
    fn default() -> Self {
        Self(
            Mutex::new(myos_app::health::HealthAvailability::Unsupported),
            std::sync::atomic::AtomicBool::new(false),
            std::sync::atomic::AtomicU32::new(0),
        )
    }
}

impl Health {
    /// Report `availability` from now on.
    pub fn set(&self, availability: myos_app::health::HealthAvailability) {
        *self.0.lock().expect("lock") = availability;
    }

    /// Refuse access from now on (the user said no).
    pub fn refuse(&self) {
        self.1.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Grant access from now on.
    pub fn allow(&self) {
        self.1.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many times the store's page was opened.
    pub fn opened(&self) -> u32 {
        self.2.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl myos_app::health::HealthSource for Health {
    fn platform(&self) -> Option<myos_app::health::HealthPlatform> {
        (self.availability() == myos_app::health::HealthAvailability::Available)
            .then_some(myos_app::health::HealthPlatform::HealthConnect)
    }
    fn availability(&self) -> myos_app::health::HealthAvailability {
        *self.0.lock().expect("lock")
    }
    fn request_access(
        &self,
        kinds: &[myos_app::health::HealthKind],
    ) -> Result<Vec<myos_app::health::HealthKind>, myos_app::health::HealthError> {
        self.granted(kinds)
    }
    fn granted(
        &self,
        kinds: &[myos_app::health::HealthKind],
    ) -> Result<Vec<myos_app::health::HealthKind>, myos_app::health::HealthError> {
        // The store answers a refusal with nothing granted, not an error.
        Ok(if self.1.load(std::sync::atomic::Ordering::SeqCst) {
            Vec::new()
        } else {
            kinds.to_vec()
        })
    }
    fn open_provider(&self) -> Result<(), myos_app::health::HealthError> {
        self.2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn changes(
        &self,
        _kind: myos_app::health::HealthKind,
        _anchor: Option<&[u8]>,
        _limit: u32,
    ) -> Result<myos_app::health::ChangesPage, myos_app::health::HealthError> {
        Ok(myos_app::health::ChangesPage {
            changes: Vec::new(),
            anchor: vec![0],
            has_more: false,
        })
    }
    fn write_weights(
        &self,
        _records: &[myos_app::health::HealthWrite],
    ) -> Result<(), myos_app::health::HealthError> {
        Ok(())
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
    /// [`Seed::FirstDay`] with a recomposition goal, the nutrition plan
    /// Ana López sent (training and rest days), today's breakfast as
    /// planned and lunch changed, earlier meals, six weeks of weigh-ins
    /// going down, body fat and waist.
    Diet,
    /// [`Seed::Diet`] without the plan: the user's own meals only.
    DietOwn,
    /// [`Seed::Trained`] with last week's findings recorded as open
    /// suggestions (deficits, imbalances).
    Suggestions,
}

/// The own routine of [`Seed::Routines`]: Empuje, Tirón (row and RDL as a
/// superset), Piernas, planned Monday, Wednesday and Friday.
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
    // Monday, Wednesday (today) and Friday.
    push.weekdays = myos_core::routine::Weekdays::default().with(jiff::civil::Weekday::Monday);
    pull.weekdays = myos_core::routine::Weekdays::default().with(jiff::civil::Weekday::Wednesday);
    legs.weekdays = myos_core::routine::Weekdays::default().with(jiff::civil::Weekday::Friday);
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

/// A client's synced rows, as the server's audited feed hands them to a
/// professional: the own routine (Monday, Wednesday, Friday) followed for
/// four weeks — Mondays done, Wednesdays half done, Fridays missed but
/// one, this Friday still ahead.
#[must_use]
pub fn client_rows(dir: &std::path::Path, client: uuid::Uuid) -> Vec<myos_store::RemoteRow> {
    /// Takes what a sync pushes and answers it applied, in order.
    struct Capture(Vec<myos_store::RemoteRow>);
    impl myos_store::Transport for Capture {
        type Error = std::io::Error;
        fn push(
            &mut self,
            batch: &myos_store::PushBatch,
        ) -> Result<myos_store::PushResponse, Self::Error> {
            let mut outcomes = Vec::new();
            for op in &batch.ops {
                let server_rev = i64::try_from(self.0.len()).expect("revisions") + 1;
                self.0.push(myos_store::RemoteRow {
                    entity: op.entity,
                    row_id: op.row_id,
                    op: op.op,
                    hlc: op.hlc,
                    node: op.node,
                    server_rev,
                    payload_ver: op.payload_ver,
                    payload: op.payload.clone(),
                });
                outcomes.push(myos_store::PushOutcome {
                    op_id: op.op_id,
                    result: myos_store::PushResult::Applied { server_rev },
                });
            }
            Ok(myos_store::PushResponse {
                outcomes,
                server_time_ms: NOW_MS,
                min_proto: 1,
            })
        }
        fn pull(
            &mut self,
            _stream: u16,
            after: i64,
            _limit: u32,
        ) -> Result<myos_store::PullPage, Self::Error> {
            Ok(myos_store::PullPage {
                rows: Vec::new(),
                next: after,
                more: false,
                server_time_ms: NOW_MS,
                min_proto: 1,
                horizon: 0,
            })
        }
    }
    std::fs::create_dir_all(dir).expect("client dir");
    let catalog = dir.join("client-catalog.db");
    build_catalog_as(&catalog, CatalogFile::Current);
    let mut store = Store::open_in_memory(&DatabaseKey::generate().expect("key")).expect("store");
    store
        .attach_reference(Reference::Catalog, &catalog)
        .expect("catalog");
    store
        .attach_account(client, &[7; 32], myos_store::AccountOrigin::Existing)
        .expect("account");
    let content = own_routine();
    let routine = store
        .create_routine("Empuje / Tirón / Piernas", &content)
        .expect("routine");
    let version = store.routine(routine).expect("routine").version;
    // Monday of this week (the 16th), and the three weeks before.
    let monday = today().checked_sub(jiff::Span::new().days(2)).expect("day");
    for back in 0..4_i64 {
        let week = monday
            .checked_sub(jiff::Span::new().weeks(back))
            .expect("week");
        // Monday: every set of Empuje; Wednesday: half of Tirón (not this
        // week: today is Wednesday and nothing is logged yet); Friday:
        // Piernas only three weeks ago.
        let mut plan: Vec<(i64, usize, usize)> = vec![(0, 0, 7)];
        if back > 0 {
            plan.push((2, 1, 5));
        }
        if back == 3 {
            plan.push((4, 2, 4));
        }
        for (offset, day_index, sets) in plan {
            let day = week
                .checked_add(jiff::Span::new().days(offset))
                .expect("day");
            let started = jiff::tz::Offset::UTC
                .to_timestamp(day.at(18, 0, 0, 0))
                .expect("instant");
            let session = store
                .start_routine_session(
                    SessionDraft {
                        started_at: started,
                        day,
                        tz_offset_min: 0,
                        origin: SessionOrigin::Routine,
                    },
                    version,
                    Some(content.days[day_index].id),
                )
                .expect("session");
            let items: Vec<&myos_core::routine::RoutineItem> = content.days[day_index]
                .blocks
                .iter()
                .flat_map(|block| &block.items)
                .collect();
            for n in 0..sets {
                let item = items[n % items.len()];
                store
                    .log_routine_set(
                        session,
                        &SetRecord::new(item.exercise)
                            .with_lift(Mass::from_kg(40.0).expect("mass"), 8),
                        item.id,
                    )
                    .expect("set");
            }
            store
                .end_session(
                    session,
                    started
                        .checked_add(jiff::SignedDuration::from_mins(50))
                        .expect("end"),
                )
                .expect("end");
        }
    }
    let mut capture = Capture(Vec::new());
    store.sync_once(&mut capture).expect("sync");
    capture.0
}

fn at_minute(day: Date, minute: i64) -> Timestamp {
    jiff::tz::Offset::UTC
        .to_timestamp(day.at(
            i8::try_from(minute / 60).expect("hour"),
            i8::try_from(minute % 60).expect("minute"),
            0,
            0,
        ))
        .expect("instant")
}

fn catalog_item(n: u128, grams: u32, portion: Option<&str>) -> myos_core::diet::MealItem {
    let fixture = FOODS.iter().find(|food| food.id == n).expect("test food");
    let (kcal, protein, carbs, fat) = fixture.per_100;
    myos_core::diet::MealItem {
        food: food(n),
        grams_mg: grams * 1_000,
        name: fixture.es.to_owned(),
        brand: None,
        portion: portion.map(str::to_owned),
        density: myos_core::diet::Nutrients::default()
            .with(myos_core::diet::Nutrient::Energy, kcal * 4_184)
            .with(myos_core::diet::Nutrient::Protein, protein)
            .with(myos_core::diet::Nutrient::Carbohydrate, carbs)
            .with(myos_core::diet::Nutrient::Fat, fat),
    }
}

/// The planned meal ids of [`Seed::Diet`]'s training day: breakfast, lunch,
/// snack, dinner, pre-workout.
pub const PLANNED: [u128; 5] = [0x8001, 0x8002, 0x8003, 0x8004, 0x8005];

fn seed_diet(store: &mut Store, with_plan: bool) {
    use myos_core::diet::{Meal, MealContent, MealSlot, PortionSize, ProteinLevel};
    use myos_core::nutrition::{
        DayKind, DayPlan, DayTargets, PlanContent, PlanHeader, PlannedFood, PlannedMeal, SwapGroup,
    };
    store
        .set_goal(GoalPeriod {
            from: date(2026, 11, 1),
            goal: Goal::Recomposition,
            level: Level::Intermediate,
        })
        .expect("goal");
    let planned =
        |n: u128, offset: u128, name: &str, slot, minute: u16, foods: &[(u128, u32)]| PlannedMeal {
            id: myos_core::id::Id::from(uuid::Uuid::from_u128(n + offset)),
            slot: Some(slot),
            name: name.to_owned(),
            time: Some(minute),
            foods: foods
                .iter()
                .map(|(food_id, grams)| PlannedFood {
                    food: food(*food_id),
                    grams_mg: grams * 1_000,
                    name: FOODS
                        .iter()
                        .find(|fixture| fixture.id == *food_id)
                        .expect("food")
                        .es
                        .to_owned(),
                })
                .collect(),
        };
    let meals = |offset: u128| {
        vec![
            planned(
                PLANNED[0],
                offset,
                "Desayuno",
                MealSlot::Breakfast,
                8 * 60 + 10,
                &[(OATS, 60), (YOGURT, 200), (BANANA, 120)],
            ),
            planned(
                PLANNED[1],
                offset,
                "Almuerzo",
                MealSlot::Lunch,
                13 * 60 + 30,
                &[(RICE, 150), (CHICKEN, 180)],
            ),
            planned(
                PLANNED[2],
                offset,
                "Merienda",
                MealSlot::Snack,
                17 * 60,
                &[(TOAST, 60), (EGG, 100)],
            ),
            planned(
                PLANNED[3],
                offset,
                "Cena",
                MealSlot::Dinner,
                21 * 60,
                &[(SALMON, 160), (POTATO, 200)],
            ),
            planned(
                PLANNED[4],
                offset,
                "Pre-entreno",
                MealSlot::PreWorkout,
                18 * 60,
                &[(BANANA, 100)],
            ),
        ]
    };
    let content = PlanContent {
        days: vec![
            DayPlan {
                kind: DayKind::Training,
                targets: DayTargets {
                    energy_kcal: Some(2_400),
                    protein_g: Some(160),
                    carbohydrate_g: Some(260),
                    fat_g: Some(75),
                },
                meals: meals(0),
            },
            DayPlan {
                kind: DayKind::Rest,
                targets: DayTargets {
                    energy_kcal: Some(2_200),
                    protein_g: Some(160),
                    carbohydrate_g: Some(220),
                    fat_g: Some(70),
                },
                meals: meals(0x100).into_iter().take(4).collect(),
            },
        ],
        schedule: None,
        swaps: vec![SwapGroup {
            name: "Cereales".to_owned(),
            foods: vec![food(OATS), food(RICE), food(POTATO)],
        }],
    };
    if with_plan {
        store
            .create_nutrition_plan(
                &PlanHeader {
                    name: "Recomposición".to_owned(),
                    starts_on: Some(date(2026, 11, 1)),
                    ends_on: None,
                    default_mode: None,
                },
                Some((uuid::Uuid::from_u128(0x6000), Some("Ana López"))),
                &content,
            )
            .expect("plan");
    }
    let plan_meal =
        |n: u128| with_plan.then(|| myos_core::id::Id::from(uuid::Uuid::from_u128(n + 0x100)));
    let today = today();
    // Today (a rest day): breakfast as planned, lunch changed.
    let log = |store: &mut Store, meal: Meal| {
        store.log_meal(&meal, 0).expect("meal");
    };
    log(
        store,
        Meal {
            eaten_at: at_minute(today, 8 * 60 + 10),
            day: today,
            slot: Some(MealSlot::Breakfast),
            plan_meal: plan_meal(PLANNED[0]),
            content: MealContent::Detailed(vec![
                catalog_item(OATS, 60, None),
                catalog_item(YOGURT, 200, None),
                catalog_item(BANANA, 120, Some("unidad")),
            ]),
            note: None,
        },
    );
    log(
        store,
        Meal {
            eaten_at: at_minute(today, 13 * 60 + 30),
            day: today,
            slot: Some(MealSlot::Lunch),
            plan_meal: plan_meal(PLANNED[1]),
            content: MealContent::Detailed(vec![
                catalog_item(CHICKEN, 180, None),
                catalog_item(TOAST, 90, Some("rebanada")),
            ]),
            note: None,
        },
    );
    // Earlier days: snacks of toast and eggs (frequent, recent), a quick
    // dinner.
    for back in 1..=4_i64 {
        let day = today
            .checked_sub(jiff::Span::new().days(back))
            .expect("day");
        log(
            store,
            Meal {
                eaten_at: at_minute(day, 17 * 60),
                day,
                slot: Some(MealSlot::Snack),
                plan_meal: None,
                content: MealContent::Detailed(vec![
                    catalog_item(TOAST, 60, Some("rebanada")),
                    catalog_item(EGG, 100, Some("unidad")),
                ]),
                note: None,
            },
        );
        log(
            store,
            Meal {
                eaten_at: at_minute(day, 21 * 60),
                day,
                slot: Some(MealSlot::Dinner),
                plan_meal: None,
                content: MealContent::Quick {
                    size: PortionSize::Medium,
                    protein: ProteinLevel::High,
                },
                note: None,
            },
        );
    }
    // Six weeks of weigh-ins every other day, from 81 kg down 0.35 kg a
    // week, with water noise.
    for back in (0..=42_i64).rev().step_by(2) {
        let day = today
            .checked_sub(jiff::Span::new().days(back))
            .expect("day");
        let noise = [0, 150, -100, 80, -150, 50][usize::try_from(back % 6).expect("index")];
        let grams = 81_000 - (42 - back) * 50 + noise;
        let measurement = myos_core::body::BodyMeasurement {
            kind: myos_core::body::MeasurementKind::Weight,
            side: None,
            method: myos_core::body::MeasurementMethod::Scale,
            value: grams,
            measured_at: at_minute(day, 7 * 60),
            day,
            source: myos_core::body::MeasurementSource::Manual,
            note: None,
        };
        store.record_measurement(&measurement, 0).expect("weight");
    }
    for (kind, value) in [
        (myos_core::body::MeasurementKind::BodyFat, 1_780),
        (myos_core::body::MeasurementKind::Waist, 820),
    ] {
        let measurement = myos_core::body::BodyMeasurement {
            kind,
            side: None,
            method: myos_core::body::MeasurementMethod::Tape,
            value,
            measured_at: at_minute(today, 7 * 60 + 5),
            day: today,
            source: myos_core::body::MeasurementSource::Manual,
            note: None,
        };
        store
            .record_measurement(&measurement, 0)
            .expect("measurement");
    }
    store
        .set_body_goal(&myos_core::body::BodyGoal {
            from: date(2026, 11, 1),
            kind: myos_core::body::MeasurementKind::Weight,
            target: 76_000,
            by: Some(date(2027, 3, 1)),
        })
        .expect("weight goal");
}

/// A started app and where its files are.
pub struct Harness {
    pub dir: PathBuf,
    pub core: myos_ui::Core,
    pub recorder: Recorder,
    /// The notification permission the app sees.
    pub notifications: Arc<Quiet>,
    /// The health store the app sees.
    pub health: Arc<Health>,
    /// Remote push as the app sees it.
    pub push: Arc<Pushes>,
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
    if matches!(seed, Seed::Diet | Seed::DietOwn) {
        seed_diet(store, seed == Seed::Diet);
        return;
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
    if seed == Seed::Suggestions {
        let catalog = store.catalog().expect("catalog");
        store
            .refresh_derived(&catalog, catalog.version)
            .expect("derived");
        let last_week = today()
            .checked_sub(jiff::Span::new().weeks(1))
            .expect("last week");
        let analysis = store
            .analyze_week(last_week, today(), &catalog)
            .expect("analysis");
        store
            .record_findings(&analysis, Timestamp::from_millisecond(NOW_MS).expect("now"))
            .expect("findings");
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

/// [`start_with_server`] with server reads and intents on worker threads
/// (the screens show their loading states meanwhile).
pub fn start_threaded(name: &str, seed_with: Seed, theme: Theme, base: &str) -> Harness {
    start_on(
        name,
        seed_with,
        theme,
        base,
        "es",
        CatalogFile::Current,
        Arc::new(myos_app::platform::ThreadExecutor),
    )
}

/// Server work held back while it is held: jobs wait in a queue until
/// [`Deferred::release`], so a screen can be drawn while its read is
/// still loading. Unheld, jobs run inline.
#[derive(Default)]
pub struct Deferred {
    held: std::sync::atomic::AtomicBool,
    queue: Mutex<Vec<myos_app::platform::Job>>,
}

impl Deferred {
    /// Hold every job from now on.
    pub fn hold(&self) {
        self.held.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Run the held jobs and every later one inline.
    pub fn release(&self) {
        self.held.store(false, std::sync::atomic::Ordering::SeqCst);
        let jobs = std::mem::take(&mut *self.queue.lock().expect("lock"));
        for job in jobs {
            job();
        }
    }

    /// Jobs waiting.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.queue.lock().expect("lock").len()
    }
}

impl myos_app::platform::Executor for Deferred {
    fn spawn(&self, _name: &'static str, job: myos_app::platform::Job) {
        if self.held.load(std::sync::atomic::Ordering::SeqCst) {
            self.queue.lock().expect("lock").push(job);
        } else {
            job();
        }
    }
}

/// [`start_with_server`] whose server work can be held back
/// ([`Deferred`]): the loading state of every remote read can be drawn.
pub fn start_deferred(
    name: &str,
    seed_with: Seed,
    theme: Theme,
    base: &str,
) -> (Harness, Arc<Deferred>) {
    let deferred = Arc::new(Deferred::default());
    let harness = start_on(
        name,
        seed_with,
        theme,
        base,
        "es",
        CatalogFile::Current,
        deferred.clone(),
    );
    (harness, deferred)
}

fn start_with(
    name: &str,
    seed_with: Seed,
    theme: Theme,
    base: &str,
    language: &str,
    file: CatalogFile,
) -> Harness {
    start_on(
        name,
        seed_with,
        theme,
        base,
        language,
        file,
        Arc::new(InlineExecutor),
    )
}

fn start_on(
    name: &str,
    seed_with: Seed,
    theme: Theme,
    base: &str,
    language: &str,
    file: CatalogFile,
    executor: Arc<dyn myos_app::platform::Executor>,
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
    let notifications = Arc::new(Quiet::default());
    let health = Arc::new(Health::default());
    let push = Arc::new(Pushes::default());
    let platform = Platform {
        secrets: Arc::new(Memory::default()),
        settings,
        sign_in: Arc::new(NoSignIn),
        notifier: notifications.clone(),
        push: push.clone(),
        health: health.clone(),
        stores: Arc::new(Files { catalog }),
        clock: Arc::new(Fixed),
        executor,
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
        notifications,
        health,
        push,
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
