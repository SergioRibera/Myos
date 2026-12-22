//! Movement patterns, equipment and level of free-exercise-db entries.
//!
//! The source has `force` (push / pull / static), `mechanic` (compound /
//! isolation), `category`, `equipment`, `level` and the primary muscles,
//! but no movement pattern. Patterns come from the name first (lift names
//! say what the lift is), then from force, mechanic and primary muscles,
//! and [`CURATED`] fixes the entries neither rule classifies. Equipment
//! follows the source field, plus a pull-up bar or a bench when the name
//! says so.

use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::profile::Level;

/// What the classifier reads from a source entry.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Source<'a> {
    /// Source id (`Barbell_Squat`).
    pub(crate) id: &'a str,
    /// English name.
    pub(crate) name: &'a str,
    /// `strength`, `plyometrics`, `cardio`, …
    pub(crate) category: &'a str,
    /// `push`, `pull`, `static`.
    pub(crate) force: Option<&'a str>,
    /// `compound`, `isolation`.
    pub(crate) mechanic: Option<&'a str>,
    /// Source equipment field.
    pub(crate) equipment: Option<&'a str>,
    /// `beginner`, `intermediate`, `expert`.
    pub(crate) level: Option<&'a str>,
    /// Primary muscles, source names.
    pub(crate) primary: &'a [String],
}

/// Entries the rules below leave unclassified, by source id.
const CURATED: &[(&str, MovementPattern)] = &[
    ("Backward_Drag", MovementPattern::Carry),
    ("Balance_Board", MovementPattern::TrunkStability),
    ("Bent_Press", MovementPattern::VerticalPush),
    ("Bottoms_Up", MovementPattern::TrunkFlexion),
    ("Butt-Ups", MovementPattern::TrunkFlexion),
    ("Cable_Judo_Flip", MovementPattern::Rotation),
    ("Elbow_to_Knee", MovementPattern::TrunkFlexion),
    ("Exercise_Ball_Pull-In", MovementPattern::TrunkFlexion),
    ("Hanging_Pike", MovementPattern::TrunkFlexion),
    ("Hip_Flexion_with_Band", MovementPattern::Isolation),
    ("Kettlebell_Figure_8", MovementPattern::Rotation),
    ("Kettlebell_Halo", MovementPattern::Isolation),
    (
        "Kettlebell_Pass_Between_The_Legs",
        MovementPattern::Rotation,
    ),
    ("Monster_Walk", MovementPattern::Isolation),
    ("Otis-Up", MovementPattern::TrunkFlexion),
    ("Rack_Delivery", MovementPattern::Hinge),
    ("Sandbag_Load", MovementPattern::Hinge),
    ("Sled_Overhead_Backward_Walk", MovementPattern::Carry),
    (
        "Smith_Machine_Decline_Press",
        MovementPattern::HorizontalPush,
    ),
    ("Spell_Caster", MovementPattern::Rotation),
    ("Spider_Crawl", MovementPattern::TrunkStability),
    ("Standing_Cable_Lift", MovementPattern::Rotation),
    ("Tire_Flip", MovementPattern::Hinge),
    ("Wind_Sprints", MovementPattern::TrunkFlexion),
    // Names the rules would misread: a fly with bands, a calf raise on the
    // leg press, a front squat that is not a clean, a rotational swing,
    // jumps named like ab work, a press to the chin, a sled push.
    ("Bent-Knee_Hip_Raise", MovementPattern::TrunkFlexion),
    (
        "Calf_Press_On_The_Leg_Press_Machine",
        MovementPattern::Isolation,
    ),
    ("Cross_Over_-_With_Bands", MovementPattern::Isolation),
    ("Downward_Facing_Balance", MovementPattern::TrunkStability),
    ("Front_Squat_Clean_Grip", MovementPattern::Squat),
    ("Incline_Bench_Pull", MovementPattern::HorizontalPull),
    ("Isometric_Chest_Squeezes", MovementPattern::Isolation),
    ("Keg_Load", MovementPattern::Hinge),
    ("Kettlebell_Pirate_Ships", MovementPattern::Rotation),
    (
        "Knee_Hip_Raise_On_Parallel_Bars",
        MovementPattern::TrunkFlexion,
    ),
    ("Knee_Tuck_Jump", MovementPattern::Jump),
    ("Kneeling_Squat", MovementPattern::Hinge),
    ("London_Bridges", MovementPattern::VerticalPull),
    (
        "Lying_Close-Grip_Barbell_Triceps_Press_To_Chin",
        MovementPattern::Isolation,
    ),
    ("Rope_Climb", MovementPattern::VerticalPull),
    ("Scissors_Jump", MovementPattern::Jump),
    ("Sled_Push", MovementPattern::Carry),
    ("Smith_Machine_Hip_Raise", MovementPattern::TrunkFlexion),
];

/// Whether `name` holds one of `words` as whole words: the phrase starts
/// at a word boundary and ends at one, allowing a plural `s` / `es`
/// ("row" matches "Rows" but not "Narrow"; "hop" not "Wood Chop").
fn has(name: &str, words: &[&str]) -> bool {
    let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    words.iter().any(|word| {
        name.match_indices(word).any(|(at, _)| {
            let before = name[..at].chars().next_back();
            let rest = &name[at + word.len()..];
            let rest = rest
                .strip_prefix("es")
                .filter(|after| boundary(after.chars().next()))
                .or_else(|| rest.strip_prefix('s'))
                .unwrap_or(rest);
            boundary(before) && boundary(rest.chars().next())
        })
    })
}

/// Conditioning drills: no lift shape, whole-body intervals.
const CONDITIONING: &[&str] = &[
    "battling rope",
    "battle rope",
    "sledgehammer",
    "mountain climber",
    "burpee",
];
const CARRY: &[&str] = &["carry", "farmer", "yoke", "sled drag", "suitcase", "conan"];
/// Shoulder and wrist rotations are isolation work, not trunk rotation.
const NOT_ROTATION: &[&str] = &[
    "internal rotation",
    "external rotation",
    "wrist rotation",
    "with a twist",
];
const ROTATION: &[&str] = &[
    "woodchop",
    "wood chop",
    "russian twist",
    "pallof",
    "twist",
    "rotation",
    "windmill",
    "landmine 180",
    "oblique crunch",
];
const TRUNK_STABILITY: &[&str] = &[
    "plank",
    "hollow",
    "dead bug",
    "bird dog",
    "side bridge",
    "l-sit",
];
/// Lateral flexion (side bends) counts as trunk flexion.
const TRUNK_FLEXION: &[&str] = &[
    "crunch",
    "side bend",
    "heel touch",
    "heel toucher",
    "leg tuck",
    "fallout",
    "sit-up",
    "situp",
    "sit up",
    "leg raise",
    "knee raise",
    "knee tuck",
    "ab roller",
    "ab wheel",
    "rollout",
    "jackknife",
    "v-up",
    "toes to bar",
    "toe touch",
    "leg pull-in",
    "flutter kick",
    "scissor",
    "cocoons",
    "air bike",
    "bicycle",
];
const LUNGE: &[&str] = &[
    "lunge",
    "split squat",
    "step-up",
    "step up",
    "stepup",
    "bulgarian",
];
const SQUAT: &[&str] = &[
    "squat",
    "leg press",
    "hack",
    "pistol",
    "thruster",
    "wall sit",
    "sissy",
];
const HINGE: &[&str] = &[
    "deadlift",
    "good morning",
    "hip thrust",
    "glute bridge",
    "butt lift",
    "hyperextension",
    "back extension",
    "romanian",
    "swing",
    "pull through",
    "rack pull",
    "clean",
    "snatch",
    "glute ham",
    "reverse hyper",
    "superman",
    "hip extension",
    "hip lift",
    "high pull",
];
const VERTICAL_PULL: &[&str] = &[
    "pull-up",
    "pullup",
    "pull up",
    "chin-up",
    "chinup",
    "chin up",
    "pulldown",
    "pull down",
    "pull-down",
    "muscle up",
    "muscle-up",
    "chin",
];
const VERTICAL_PUSH: &[&str] = &[
    "overhead press",
    "shoulder press",
    "military press",
    "push press",
    "jerk",
    "clean and press",
    "thruster",
    "arnold",
    "handstand",
    "pike push",
    "seated barbell press",
    "standing barbell press",
    "bradford",
    "see-saw press",
    "seesaw press",
    "seated dumbbell press",
    "standing dumbbell press",
    "kettlebell press",
    "kettlebell seated press",
    "para press",
    "behind the neck",
    "behind neck",
];
const HORIZONTAL_PUSH: &[&str] = &[
    "bench press",
    "chest press",
    "push-up",
    "pushup",
    "push up",
    "dip",
    "floor press",
    "close-grip",
    "board press",
    "pin press",
];
const JUMP: &[&str] = &["jump", "bound", "hop", "throw", "slam", "skater", "depth"];

/// Movement patterns of an entry.
pub(crate) fn movement(source: &Source<'_>) -> MovementSet {
    use MovementPattern as P;
    if let Some(&(_, pattern)) = CURATED.iter().find(|(id, _)| *id == source.id) {
        return MovementSet::EMPTY.with(pattern);
    }
    if source.category == "cardio" {
        return MovementSet::EMPTY.with(P::Locomotion);
    }
    let name = source.name.to_lowercase();
    let name = name.as_str();
    // A sledgehammer swing is no hip hinge, a burpee more than a jump.
    if has(name, CONDITIONING) {
        return MovementSet::EMPTY.with(P::Conditioning);
    }
    let mut set = MovementSet::EMPTY;
    for (words, pattern) in [
        (CARRY, P::Carry),
        (TRUNK_STABILITY, P::TrunkStability),
        (TRUNK_FLEXION, P::TrunkFlexion),
        (HINGE, P::Hinge),
    ] {
        if has(name, words) {
            set.insert(pattern);
        }
    }
    if has(name, ROTATION) && !has(name, NOT_ROTATION) {
        set.insert(P::Rotation);
    }
    if has(name, LUNGE) {
        set.insert(P::Lunge);
    } else if has(name, SQUAT) {
        set.insert(P::Squat);
    }
    if has(name, VERTICAL_PULL) {
        set.insert(P::VerticalPull);
    } else if name.contains("upright") && name.contains("row") {
        set.insert(P::Isolation);
    } else if has(name, &["row", "face pull", "renegade"]) {
        set.insert(P::HorizontalPull);
    }
    // "Pulldown behind the neck" is a pull, not a press.
    if !set.contains(P::VerticalPull) {
        if has(name, VERTICAL_PUSH) {
            set.insert(P::VerticalPush);
        // "Close-grip" also names curls and triceps extensions.
        } else if has(name, HORIZONTAL_PUSH) && !has(name, &["curl", "extension"]) {
            set.insert(P::HorizontalPush);
        }
    }
    if (source.category == "plyometrics" || has(name, JUMP)) && !set.contains(P::TrunkFlexion) {
        set.insert(P::Jump);
    }
    if set.is_empty() {
        set = by_mechanics(source, name);
    }
    set
}

/// Fallback from force, mechanic and primary muscles.
fn by_mechanics(source: &Source<'_>, name: &str) -> MovementSet {
    use MovementPattern as P;
    let primary = |muscles: &[&str]| {
        source
            .primary
            .iter()
            .any(|muscle| muscles.contains(&muscle.as_str()))
    };
    let pattern = if source.mechanic == Some("isolation")
        || has(
            name,
            &[
                "curl",
                "extension",
                "raise",
                "fly",
                "flye",
                "kickback",
                "shrug",
                "pullover",
                "crossover",
                "pec deck",
                "calf",
                "internal rotation",
                "external rotation",
            ],
        ) {
        Some(P::Isolation)
    } else {
        match (source.force, source.mechanic) {
            (Some("push"), Some("compound")) => {
                if primary(&["shoulders"]) {
                    Some(P::VerticalPush)
                } else if primary(&["chest", "triceps"]) {
                    Some(P::HorizontalPush)
                } else if primary(&["quadriceps"]) {
                    Some(P::Squat)
                } else if primary(&["glutes", "hamstrings"]) {
                    Some(P::Hinge)
                } else {
                    None
                }
            }
            (Some("pull"), Some("compound")) => {
                if primary(&["lats", "middle back", "biceps"]) {
                    Some(P::HorizontalPull)
                } else if primary(&["hamstrings", "lower back", "glutes"]) {
                    Some(P::Hinge)
                } else {
                    None
                }
            }
            (Some("static"), _) if primary(&["abdominals"]) => Some(P::TrunkStability),
            _ => None,
        }
    };
    pattern.map_or(MovementSet::EMPTY, |pattern| {
        MovementSet::EMPTY.with(pattern)
    })
}

/// Equipment an entry needs.
pub(crate) fn equipment(source: &Source<'_>) -> EquipmentSet {
    let mut set = EquipmentSet::EMPTY;
    let base = match source.equipment.unwrap_or("body only") {
        "barbell" => Some(Equipment::Barbell),
        "dumbbell" => Some(Equipment::Dumbbell),
        "kettlebells" => Some(Equipment::Kettlebell),
        "cable" => Some(Equipment::Cable),
        "machine" => Some(Equipment::Machine),
        "bands" => Some(Equipment::Bands),
        "medicine ball" => Some(Equipment::MedicineBall),
        "exercise ball" => Some(Equipment::ExerciseBall),
        "e-z curl bar" => Some(Equipment::EzCurlBar),
        "foam roll" => Some(Equipment::FoamRoller),
        "body only" => None,
        // "other" and anything new: something the user must have.
        _ => Some(Equipment::Other),
    };
    if let Some(base) = base {
        set.insert(base);
    }
    let name = source.name.to_lowercase();
    let name = name.as_str();
    if has(
        name,
        &[
            "pull-up",
            "pullup",
            "pull up",
            "chin-up",
            "chinup",
            "chin up",
            "hanging",
            "muscle up",
            "muscle-up",
            "toes to bar",
        ],
    ) && !has(name, &["band assisted", "pulldown"])
        && !set.contains(Equipment::Machine)
        && !set.contains(Equipment::Cable)
    {
        set.insert(Equipment::PullUpBar);
    }
    let free_weight = base.is_none()
        || set.contains(Equipment::Barbell)
        || set.contains(Equipment::Dumbbell)
        || set.contains(Equipment::EzCurlBar)
        || set.contains(Equipment::Kettlebell);
    if free_weight
        && has(
            name,
            &["bench", "incline", "decline", "lying", "preacher", "prone"],
        )
        && !has(name, &["bench jump", "bench sprint"])
    {
        set.insert(Equipment::Bench);
    }
    set
}

/// Level of an entry (`expert` is advanced).
pub(crate) fn level(source: &Source<'_>) -> Option<Level> {
    match source.level? {
        "beginner" => Some(Level::Beginner),
        "intermediate" => Some(Level::Intermediate),
        "expert" => Some(Level::Advanced),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source<'a>(id: &'a str, name: &'a str, primary: &'a [String]) -> Source<'a> {
        Source {
            id,
            name,
            category: "strength",
            force: None,
            mechanic: None,
            equipment: None,
            level: None,
            primary,
        }
    }

    fn patterns(source: &Source<'_>) -> Vec<MovementPattern> {
        movement(source).iter().collect()
    }

    #[test]
    fn names_decide_the_pattern() {
        use MovementPattern as P;
        let none: [String; 0] = [];
        for (name, expected) in [
            ("Barbell Bench Press - Medium Grip", vec![P::HorizontalPush]),
            ("Pullups", vec![P::VerticalPull]),
            ("Wide-Grip Lat Pulldown", vec![P::VerticalPull]),
            ("Wide-Grip Pulldown Behind The Neck", vec![P::VerticalPull]),
            ("Bent Over Barbell Row", vec![P::HorizontalPull]),
            ("Upright Barbell Row", vec![P::Isolation]),
            ("Standing Military Press", vec![P::VerticalPush]),
            ("Barbell Squat", vec![P::Squat]),
            ("Dumbbell Lunges", vec![P::Lunge]),
            ("Romanian Deadlift", vec![P::Hinge]),
            ("Kettlebell Thruster", vec![P::VerticalPush, P::Squat]),
            ("Farmer's Walk", vec![P::Carry]),
            ("Plank", vec![P::TrunkStability]),
            ("Crunches", vec![P::TrunkFlexion]),
            ("Russian Twist", vec![P::Rotation]),
            ("External Rotation with Band", vec![P::Isolation]),
            ("Narrow Stance Squats", vec![P::Squat]),
            ("Kneeling High Pulley Row", vec![P::HorizontalPull]),
            ("Close-Grip EZ Bar Curl", vec![P::Isolation]),
            ("Close-Grip Barbell Bench Press", vec![P::HorizontalPush]),
            ("Standing Cable Wood Chop", vec![P::Rotation]),
            ("Mixed Grip Chin", vec![P::VerticalPull]),
            ("Dumbbell Side Bend", vec![P::TrunkFlexion]),
            ("Dips - Triceps Version", vec![P::HorizontalPush]),
        ] {
            assert_eq!(patterns(&source("x", name, &none)), expected, "{name}");
        }
    }

    #[test]
    fn conditioning_drills_are_their_own_pattern() {
        use MovementPattern as P;
        let none: [String; 0] = [];
        for name in [
            "Battling Ropes",
            "Sledgehammer Swings",
            "Mountain Climbers",
            "Burpee",
        ] {
            let mut entry = source("x", name, &none);
            entry.category = "plyometrics";
            entry.force = Some("pull");
            entry.mechanic = Some("compound");
            assert_eq!(patterns(&entry), [P::Conditioning], "{name}");
        }
        // Sled drags stay carries; a kettlebell swing stays a hinge.
        assert_eq!(
            patterns(&source("x", "Sled Drag - Harness", &none)),
            [P::Carry]
        );
        assert_eq!(
            patterns(&source("x", "One-Arm Kettlebell Swings", &none)),
            [P::Hinge]
        );
    }

    #[test]
    fn mechanics_classify_what_names_do_not() {
        let chest = ["chest".to_owned()];
        let mut entry = source("x", "Svend Something", &chest);
        entry.force = Some("push");
        entry.mechanic = Some("compound");
        assert_eq!(patterns(&entry), [MovementPattern::HorizontalPush]);
        entry.mechanic = Some("isolation");
        assert_eq!(patterns(&entry), [MovementPattern::Isolation]);
        let abs = ["abdominals".to_owned()];
        let mut hold = source("x", "Some Hold", &abs);
        hold.force = Some("static");
        assert_eq!(patterns(&hold), [MovementPattern::TrunkStability]);
    }

    #[test]
    fn curated_entries_win_and_are_unique() {
        let none: [String; 0] = [];
        assert_eq!(
            patterns(&source("Tire_Flip", "Tire Flip", &none)),
            [MovementPattern::Hinge]
        );
        for (index, (id, _)) in CURATED.iter().enumerate() {
            assert!(
                CURATED[index + 1..].iter().all(|(other, _)| other != id),
                "{id}"
            );
        }
    }

    #[test]
    fn equipment_adds_bars_and_benches_from_the_name() {
        let none: [String; 0] = [];
        let pull_up = source("x", "Chin-Up", &none);
        assert_eq!(
            equipment(&pull_up).iter().collect::<Vec<_>>(),
            [Equipment::PullUpBar]
        );
        let mut press = source("x", "Incline Dumbbell Press", &none);
        press.equipment = Some("dumbbell");
        assert_eq!(
            equipment(&press).iter().collect::<Vec<_>>(),
            [Equipment::Dumbbell, Equipment::Bench]
        );
        let mut pulldown = source("x", "Wide-Grip Lat Pulldown", &none);
        pulldown.equipment = Some("cable");
        assert_eq!(
            equipment(&pulldown).iter().collect::<Vec<_>>(),
            [Equipment::Cable]
        );
        let mut sled = source("x", "Sled Push", &none);
        sled.equipment = Some("other");
        assert_eq!(
            equipment(&sled).iter().collect::<Vec<_>>(),
            [Equipment::Other]
        );
        assert!(equipment(&source("x", "Push-Up", &none)).is_empty());
    }

    #[test]
    fn levels_map_expert_to_advanced() {
        let none: [String; 0] = [];
        let mut entry = source("x", "x", &none);
        entry.level = Some("expert");
        assert_eq!(level(&entry), Some(Level::Advanced));
        entry.level = None;
        assert_eq!(level(&entry), None);
    }
}
