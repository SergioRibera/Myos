//! Storage codes are persisted in databases and sync payloads: changing one
//! corrupts existing data. These tests pin every code.

use myos_core::code::Code;
use myos_core::exercise::Modality;
use myos_core::load::LoadModel;
use myos_core::muscle::{Muscle, MuscleRole};
use myos_core::session::{SessionOrigin, SetKind, Side, Stroke};
use myos_core::strength::OneRepMaxFormula;

fn pinned<T: Code + PartialEq + std::fmt::Debug>(table: &[(T, u16)]) {
    for &(variant, code) in table {
        assert_eq!(variant.code(), code, "{variant:?}");
        assert_eq!(T::from_code(code), Some(variant), "{code}");
    }
    assert_eq!(T::from_code(0), None, "0 is reserved for unspecified");
}

#[test]
fn modality_codes() {
    pinned(&[
        (Modality::Strength, 1),
        (Modality::Calisthenics, 2),
        (Modality::Cardio, 3),
        (Modality::Swimming, 4),
    ]);
}

#[test]
fn cardio_activity_codes() {
    use myos_core::cardio::CardioActivity;
    pinned(&[
        (CardioActivity::Walking, 1),
        (CardioActivity::Hiking, 2),
        (CardioActivity::Running, 3),
        (CardioActivity::Cycling, 4),
        (CardioActivity::Rowing, 5),
        (CardioActivity::Elliptical, 6),
        (CardioActivity::StairClimbing, 7),
        (CardioActivity::JumpRope, 8),
        (CardioActivity::Skating, 9),
    ]);
}

#[test]
fn set_codes() {
    pinned(&[
        (SetKind::Warmup, 1),
        (SetKind::Working, 2),
        (SetKind::Failure, 3),
        (SetKind::Drop, 4),
    ]);
    pinned(&[(Side::Both, 1), (Side::Left, 2), (Side::Right, 3)]);
}

#[test]
fn formula_codes() {
    pinned(&[
        (LoadModel::WeightedV1, 1),
        (LoadModel::WeightedV2, 2),
        (LoadModel::WeightedV3, 3),
        (LoadModel::WeightedV4, 4),
    ]);
    pinned(&[(OneRepMaxFormula::EpleyRirV1, 1)]);
}

#[test]
fn muscle_codes() {
    pinned(&[
        (MuscleRole::Primary, 1),
        (MuscleRole::Secondary, 2),
        (MuscleRole::Stabilizer, 3),
    ]);
    // Codes are forever: the first 19 regions, then appended muscles.
    let expected: Vec<u16> = (1..=20).map(|block| block * 100).collect();
    let actual: Vec<u16> = Muscle::ALL.iter().map(|muscle| muscle.code()).collect();
    assert_eq!(actual, expected);
    assert_eq!(Muscle::LateralDeltoids.code(), 2_000);
    assert_eq!(Muscle::LateralDeltoids.index(), 19);
    for muscle in Muscle::ALL {
        assert_eq!(Muscle::from_code(muscle.code()), Some(muscle));
    }
}

#[test]
fn session_origin_codes() {
    pinned(&[
        (SessionOrigin::Manual, 1),
        (SessionOrigin::Routine, 2),
        (SessionOrigin::Import, 3),
        (SessionOrigin::Wearable, 4),
    ]);
}

#[test]
fn feeling_codes() {
    use myos_core::session::Feeling;
    pinned(&[
        (Feeling::Light, 1),
        (Feeling::Good, 2),
        (Feeling::Hard, 3),
        (Feeling::AtLimit, 4),
    ]);
    assert_eq!(Feeling::ALL.len(), 4);
}

#[test]
fn profile_codes() {
    use myos_core::profile::{
        DietMode, DistanceUnit, EffortScale, EnergyUnit, Goal, LengthUnit, Level, MassUnit, Sex,
        SwimUnit, Theme,
    };
    pinned(&[(Sex::Female, 1), (Sex::Male, 2), (Sex::Other, 3)]);
    pinned(&[
        (Goal::Hypertrophy, 1),
        (Goal::Strength, 2),
        (Goal::Endurance, 3),
        (Goal::FatLoss, 4),
        (Goal::Health, 5),
        (Goal::Performance, 6),
        (Goal::Recomposition, 7),
    ]);
    pinned(&[
        (Level::Beginner, 1),
        (Level::Intermediate, 2),
        (Level::Advanced, 3),
    ]);
    pinned(&[(Theme::System, 1), (Theme::Light, 2), (Theme::Dark, 3)]);
    pinned(&[(MassUnit::Kilogram, 1), (MassUnit::Pound, 2)]);
    pinned(&[(DistanceUnit::Kilometer, 1), (DistanceUnit::Mile, 2)]);
    pinned(&[(EnergyUnit::Kilocalorie, 1), (EnergyUnit::Kilojoule, 2)]);
    pinned(&[(LengthUnit::Centimeter, 1), (LengthUnit::Inch, 2)]);
    pinned(&[(SwimUnit::Meter, 1), (SwimUnit::Yard, 2)]);
    pinned(&[(EffortScale::Rir, 1), (EffortScale::Rpe, 2)]);
    pinned(&[(DietMode::Quick, 1), (DietMode::Detailed, 2)]);
}

#[test]
fn body_codes() {
    use myos_core::body::{MeasurementKind as K, MeasurementMethod as M, MeasurementSource as S};
    pinned(&[
        (K::Weight, 1),
        (K::BodyFat, 2),
        (K::Waist, 3),
        (K::Hips, 4),
        (K::Chest, 5),
        (K::Neck, 6),
        (K::Arm, 7),
        (K::Forearm, 8),
        (K::Thigh, 9),
        (K::Calf, 10),
        (K::Skinfold, 11),
    ]);
    pinned(&[
        (M::Unspecified, 1),
        (M::Tape, 2),
        (M::Scale, 3),
        (M::Bioimpedance, 4),
        (M::Dexa, 5),
        (M::Caliper, 6),
    ]);
    pinned(&[
        (S::Manual, 1),
        (S::SmartScale, 2),
        (S::HealthKit, 3),
        (S::HealthConnect, 4),
        (S::Garmin, 5),
        (S::Import, 6),
    ]);
}

#[test]
fn stroke_codes() {
    pinned(&[
        (Stroke::Freestyle, 1),
        (Stroke::Backstroke, 2),
        (Stroke::Breaststroke, 3),
        (Stroke::Butterfly, 4),
        (Stroke::Medley, 5),
        (Stroke::Kick, 6),
    ]);
}

#[test]
fn diet_and_routine_codes() {
    use myos_core::diet::{MealSlot, Nutrient, PortionSize, ProteinLevel};
    use myos_core::routine::{BlockKind, FollowMode, Progression};
    pinned(&[
        (Nutrient::Energy, 1),
        (Nutrient::Protein, 2),
        (Nutrient::Carbohydrate, 3),
        (Nutrient::Fat, 4),
        (Nutrient::Fiber, 5),
        (Nutrient::Sugar, 6),
        (Nutrient::SaturatedFat, 7),
        (Nutrient::Sodium, 8),
    ]);
    pinned(&[
        (MealSlot::Breakfast, 1),
        (MealSlot::Lunch, 2),
        (MealSlot::Dinner, 3),
        (MealSlot::Snack, 4),
        (MealSlot::PreWorkout, 5),
        (MealSlot::PostWorkout, 6),
    ]);
    pinned(&[
        (PortionSize::Small, 1),
        (PortionSize::Medium, 2),
        (PortionSize::Large, 3),
    ]);
    pinned(&[
        (ProteinLevel::Low, 1),
        (ProteinLevel::Medium, 2),
        (ProteinLevel::High, 3),
    ]);
    pinned(&[
        (FollowMode::Own, 1),
        (FollowMode::Copy, 2),
        (FollowMode::Follow, 3),
    ]);
    pinned(&[
        (BlockKind::Single, 1),
        (BlockKind::Superset, 2),
        (BlockKind::Circuit, 3),
    ]);
    pinned(&[
        (Progression::None, 1),
        (Progression::DoubleProgression, 2),
        (Progression::LinearLoad, 3),
        (Progression::EffortBased, 4),
    ]);
}

#[test]
fn plan_codes() {
    use myos_core::plan::{
        CalibrationProtocol as C, EventKind as E, EventPriority as P, PhaseKind as K,
        Response as R, ResponseReason as W, SuggestionKind as S,
    };
    pinned(&[
        (K::Calibration, 1),
        (K::Accumulation, 2),
        (K::Deload, 3),
        (K::Intensification, 4),
        (K::Taper, 5),
        (K::Maintenance, 6),
    ]);
    pinned(&[
        (E::Fight, 1),
        (E::Race, 2),
        (E::Competition, 3),
        (E::Test, 4),
        (E::Other, 5),
    ]);
    pinned(&[(P::Low, 1), (P::Medium, 2), (P::High, 3)]);
    pinned(&[
        (C::WorkingLoad, 1),
        (C::RepsTest, 2),
        (C::Endurance, 3),
        (C::Mobility, 4),
    ]);
    pinned(&[
        (S::Deficit, 1),
        (S::Excess, 2),
        (S::Imbalance, 3),
        (S::Deload, 4),
        (S::Exercise, 5),
        (S::Spike, 6),
        (S::Frequency, 7),
        (S::Intensity, 8),
    ]);
    pinned(&[
        (R::Accepted, 1),
        (R::Ignored, 2),
        (R::NotApplicable, 3),
        (R::Snoozed, 4),
    ]);
    pinned(&[
        (W::Injury, 1),
        (W::TrainedElsewhere, 2),
        (W::NotMyGoal, 3),
        (W::Other, 4),
    ]);
}

#[test]
fn movement_codes() {
    use myos_core::movement::MovementPattern as M;
    pinned(&[
        (M::HorizontalPush, 1),
        (M::HorizontalPull, 2),
        (M::VerticalPush, 3),
        (M::VerticalPull, 4),
        (M::Squat, 5),
        (M::Hinge, 6),
        (M::Lunge, 7),
        (M::Carry, 8),
        (M::Rotation, 9),
        (M::TrunkFlexion, 10),
        (M::TrunkStability, 11),
        (M::Isolation, 12),
        (M::Locomotion, 13),
        (M::Jump, 14),
        (M::Conditioning, 15),
    ]);
    assert_eq!(M::ALL.len(), 15);
    assert!(!M::Conditioning.is_main_lift());
}

#[test]
fn equipment_codes() {
    use myos_core::equipment::Equipment as E;
    pinned(&[
        (E::Barbell, 1),
        (E::Dumbbell, 2),
        (E::Kettlebell, 3),
        (E::Cable, 4),
        (E::Machine, 5),
        (E::Bands, 6),
        (E::MedicineBall, 7),
        (E::ExerciseBall, 8),
        (E::EzCurlBar, 9),
        (E::FoamRoller, 10),
        (E::PullUpBar, 11),
        (E::Bench, 12),
        (E::Pool, 13),
        (E::Other, 14),
    ]);
    assert_eq!(E::ALL.len(), 14);
}

#[test]
fn code_sets_store_bit_code_minus_one_and_keep_unknown_bits() {
    use myos_core::equipment::{Equipment, EquipmentSet};
    let set: EquipmentSet = [Equipment::Barbell, Equipment::Bench].into_iter().collect();
    assert_eq!(set.bits(), 0b1000_0000_0001);
    assert!(set.contains(Equipment::Bench));
    assert!(!set.contains(Equipment::Dumbbell));
    // Bit 63 is a code from a newer build: kept, not iterated.
    let future = EquipmentSet::from_bits(set.bits() | 1 << 63);
    assert_eq!(future.bits() >> 63, 1);
    assert_eq!(
        future.iter().collect::<Vec<_>>(),
        [Equipment::Barbell, Equipment::Bench]
    );
    assert!(set.is_subset(future));
    assert!(!future.is_subset(set));
    assert!(EquipmentSet::EMPTY.is_subset(set));
    assert!(set.intersects(EquipmentSet::EMPTY.with(Equipment::Bench)));
}

#[test]
fn notification_kind_codes() {
    use myos_core::reminder::NotificationKind;
    pinned(&[
        (NotificationKind::Reminders, 1),
        (NotificationKind::Suggestions, 2),
        (NotificationKind::SyncProblems, 3),
        (NotificationKind::Professionals, 4),
        (NotificationKind::Records, 5),
        (NotificationKind::WeeklySummary, 6),
    ]);
}
