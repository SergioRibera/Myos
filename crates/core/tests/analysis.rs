//! Weekly analysis rules: boundaries, phases, overrides, cold start and
//! estimated volume.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::time::Duration;

use jiff::Timestamp;
use jiff::ToSpan;
use jiff::civil::{Date, date};
use myos_core::analysis::{
    ACTIVE_WEEKS_FOR_RANGES, Analysis, AnalysisInput, AsymmetryMeasure, BalancePair, Explanation,
    Finding, InputKey, Rule, Status, Subject, Template, analyze,
};
use myos_core::cardio::CardioActivity;
use myos_core::code::Code;
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{Exercise, Modality};
use myos_core::id::Id;
use myos_core::load::LoadModel;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::plan::{
    Event, EventKind, EventPriority, Multiplier, Phase, PhaseKind, SuggestionKind,
};
use myos_core::profile::{Goal, Level};
use myos_core::ranges::{
    Basis, Confidence, OverrideAuthor, RangeModel, RangeOverride, VolumeRange,
};
use myos_core::session::{Effort, Rir, Rpe, Session, SetKind, SetRecord, Side};
use myos_core::units::Mass;
use myos_core::volume::{DaySpan, NoReferences, VolumeReport};
use myos_core::wellbeing::{AvailabilityModel, DailyCheckIn, DayAvailability, Score};

fn exercise(
    pattern: MovementPattern,
    modality: Modality,
    targets: &[(Muscle, MuscleRole)],
) -> Exercise {
    Exercise {
        id: Id::generate(),
        modality,
        activity: None,
        targets: targets
            .iter()
            .map(|&(muscle, role)| MuscleTarget::new(muscle, role))
            .collect(),
        movement: MovementSet::EMPTY.with(pattern),
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

/// The exercises every scenario can use.
struct Gym {
    bench: Exercise,
    row: Exercise,
    press: Exercise,
    pull_up: Exercise,
    squat: Exercise,
    leg_curl: Exercise,
    lunge: Exercise,
    back_extension: Exercise,
    run: Exercise,
    all: Vec<Exercise>,
}

impl Gym {
    fn new() -> Self {
        use Muscle as M;
        use MuscleRole::{Primary as P, Secondary as S};
        let bench = exercise(
            MovementPattern::HorizontalPush,
            Modality::Strength,
            &[(M::Chest, P), (M::Triceps, S), (M::FrontDeltoids, S)],
        );
        let row = exercise(
            MovementPattern::HorizontalPull,
            Modality::Strength,
            &[(M::UpperBack, P), (M::Biceps, S), (M::RearDeltoids, S)],
        );
        let press = exercise(
            MovementPattern::VerticalPush,
            Modality::Strength,
            &[(M::FrontDeltoids, P), (M::Triceps, S)],
        );
        let pull_up = exercise(
            MovementPattern::VerticalPull,
            Modality::Calisthenics,
            &[(M::UpperBack, P), (M::Biceps, S)],
        );
        let squat = exercise(
            MovementPattern::Squat,
            Modality::Strength,
            &[(M::Quadriceps, P), (M::Glutes, S)],
        );
        let leg_curl = exercise(
            MovementPattern::Isolation,
            Modality::Strength,
            &[(M::Hamstrings, P)],
        );
        let lunge = exercise(
            MovementPattern::Lunge,
            Modality::Strength,
            &[(M::Quadriceps, P), (M::Glutes, S)],
        );
        let back_extension = exercise(
            MovementPattern::Hinge,
            Modality::Strength,
            &[(M::LowerBack, P)],
        );
        let mut run = exercise(MovementPattern::Locomotion, Modality::Cardio, &[]);
        run.activity = Some(CardioActivity::Running);
        let all = vec![
            bench.clone(),
            row.clone(),
            press.clone(),
            pull_up.clone(),
            squat.clone(),
            leg_curl.clone(),
            lunge.clone(),
            back_extension.clone(),
            run.clone(),
        ];
        Self {
            bench,
            row,
            press,
            pull_up,
            squat,
            leg_curl,
            lunge,
            back_extension,
            run,
            all,
        }
    }
}

/// `count` hard sets (RIR 2, 60 kg × 8).
fn hard(exercise: &Exercise, count: usize) -> Vec<SetRecord> {
    lifted(exercise, count, 60.0)
}

fn lifted(exercise: &Exercise, count: usize, kg: f64) -> Vec<SetRecord> {
    (0..count)
        .map(|_| {
            SetRecord::new(exercise.id)
                .with_lift(Mass::from_kg(kg).unwrap(), 8)
                .with_effort(Effort::Rir(Rir::new(2).unwrap()))
        })
        .collect()
}

/// Monday of the evaluated week: 2026-11-16.
const EVALUATED: Date = date(2026, 11, 16);

fn monday(weeks_back: i64) -> Date {
    EVALUATED.checked_sub((weeks_back * 7).days()).unwrap()
}

/// Sessions per week (0 = evaluated, 1.. = before); analysis over them.
struct Scenario {
    gym: Gym,
    sessions: Vec<Session>,
    goal: Option<(Goal, Level)>,
    birth_year: Option<i16>,
    phases: Vec<Phase>,
    events: Vec<Event>,
    overrides: Vec<RangeOverride>,
    today: Date,
    availability: Vec<DayAvailability>,
    effort_deload: bool,
}

impl Scenario {
    fn new() -> Self {
        Self {
            gym: Gym::new(),
            sessions: Vec::new(),
            goal: Some((Goal::Hypertrophy, Level::Intermediate)),
            birth_year: Some(1990),
            phases: Vec::new(),
            events: Vec::new(),
            overrides: Vec::new(),
            // Tuesday after the evaluated week: it is complete.
            today: date(2026, 11, 24),
            availability: Vec::new(),
            effort_deload: true,
        }
    }

    /// A session `weeks_back` weeks before the evaluated one, on weekday
    /// `offset` (0 Monday).
    fn session(&mut self, weeks_back: i64, offset: i64, sets: Vec<SetRecord>) -> &mut Self {
        let day = monday(weeks_back).checked_add(offset.days()).unwrap();
        // Only needs to tell sessions of one day apart.
        let started_at =
            Timestamp::from_second(i64::try_from(self.sessions.len()).unwrap()).unwrap();
        self.sessions.push(Session {
            id: Id::generate(),
            started_at,
            day,
            sets,
        });
        self
    }

    /// A light, unrelated session in each of `weeks` earlier weeks, so the
    /// history is not a cold start.
    fn history(&mut self, weeks: i64) -> &mut Self {
        for back in 1..=weeks {
            let sets = hard(&self.gym.back_extension, 1);
            self.session(back, 2, sets);
        }
        self
    }

    fn report(&self, weeks_back: i64) -> VolumeReport {
        VolumeReport::compute(
            DaySpan::iso_week(monday(weeks_back)),
            LoadModel::WeightedV3,
            &self.sessions,
            self.gym.all.as_slice(),
            &NoReferences,
        )
    }

    fn analyze(&self) -> Analysis {
        let week = self.report(0);
        let previous: Vec<VolumeReport> = (1..=4).map(|back| self.report(back)).collect();
        let analysis = analyze(&AnalysisInput {
            week: &week,
            previous: &previous,
            sessions: &self.sessions,
            exercises: self.gym.all.as_slice(),
            goal: self.goal,
            birth_year: self.birth_year,
            sex: None,
            phases: &self.phases,
            events: &self.events,
            overrides: &self.overrides,
            model: RangeModel::ReferenceV1,
            today: self.today,
            availability: &self.availability,
            effort_deload: self.effort_deload,
        });
        for finding in &analysis.findings {
            check(finding);
        }
        analysis
    }
}

/// Every finding can be explained again from what a suggestion stores.
fn check(finding: &Finding) {
    assert_eq!(finding.kind, finding.rule.kind());
    assert_eq!(finding.rule_version, finding.rule.version());
    let rebuilt = Explanation::from_parts(
        finding.explanation.template(),
        finding.subject,
        &finding.inputs,
    );
    assert_eq!(rebuilt, Some(finding.explanation), "{:?}", finding.rule);
    assert!(finding.band <= 3);
}

fn find(analysis: &Analysis, rule: Rule, subject: Subject) -> Option<&Finding> {
    analysis
        .findings
        .iter()
        .find(|finding| finding.rule == rule && finding.subject == subject)
}

fn fires(analysis: &Analysis, rule: Rule) -> bool {
    analysis.findings.iter().any(|finding| finding.rule == rule)
}

fn chest_deficit(analysis: &Analysis) -> Option<&Finding> {
    find(
        analysis,
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::Chest),
    )
}

fn chest_deficit_in(findings: &[Finding]) -> Option<&Finding> {
    findings.iter().find(|finding| {
        finding.rule == Rule::VolumeBelowMin && finding.subject == Subject::Muscle(Muscle::Chest)
    })
}

const fn phase(kind: PhaseKind, from: Date, to: Date) -> Phase {
    Phase {
        starts_on: from,
        ends_on: to,
        kind,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    }
}

#[test]
fn codes_are_pinned() {
    for (index, rule) in [
        Rule::VolumeBelowMin,
        Rule::VolumeAboveUpper,
        Rule::VolumeWellAboveUpper,
        Rule::PhaseVolumeAbove,
        Rule::VolumeSpike,
        Rule::BalanceHorizontalPushPull,
        Rule::BalanceDeltoids,
        Rule::BalanceVerticalPushPull,
        Rule::BalanceQuadsHamstrings,
        Rule::BalanceTrunk,
        Rule::AsymmetryVolume,
        Rule::AsymmetryOneRepMax,
        Rule::SessionCeiling,
        Rule::StrengthSessionSets,
        Rule::StrengthFrequency,
        Rule::HealthFrequency,
        Rule::SessionsForTarget,
        Rule::TaperIntensityDrop,
        Rule::DeloadDue,
        Rule::EffortRising,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(usize::from(rule.code()), index + 1, "{rule:?}");
        assert_eq!(Rule::from_code(rule.code()), Some(rule));
    }
    for (index, pair) in [
        BalancePair::HorizontalPushPull,
        BalancePair::Deltoids,
        BalancePair::VerticalPushPull,
        BalancePair::QuadsHamstrings,
        BalancePair::Trunk,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(usize::from(pair.code()), index + 1);
    }
    for code in 1..=18 {
        assert_eq!(Template::from_code(code).unwrap().code(), code);
    }
    assert_eq!(Template::from_code(19), None);
    for code in 1..=37 {
        assert_eq!(InputKey::from_code(code).unwrap().code(), code);
    }
    assert_eq!(InputKey::from_code(38), None);
    assert_eq!(InputKey::LowCapacityDays.code(), 33);
    assert_eq!(InputKey::RirBefore.code(), 37);
    // Versions are part of every stored suggestion: pinned.
    let versions: Vec<(Rule, u16)> = (1..=20)
        .filter_map(Rule::from_code)
        .map(|rule| (rule, rule.version()))
        .collect();
    assert_eq!(
        versions,
        [
            (Rule::VolumeBelowMin, 2),
            (Rule::VolumeAboveUpper, 1),
            (Rule::VolumeWellAboveUpper, 1),
            (Rule::PhaseVolumeAbove, 1),
            (Rule::VolumeSpike, 1),
            (Rule::BalanceHorizontalPushPull, 1),
            (Rule::BalanceDeltoids, 1),
            (Rule::BalanceVerticalPushPull, 1),
            (Rule::BalanceQuadsHamstrings, 1),
            (Rule::BalanceTrunk, 1),
            (Rule::AsymmetryVolume, 1),
            (Rule::AsymmetryOneRepMax, 2),
            (Rule::SessionCeiling, 2),
            (Rule::StrengthSessionSets, 2),
            (Rule::StrengthFrequency, 2),
            (Rule::HealthFrequency, 2),
            (Rule::SessionsForTarget, 3),
            (Rule::TaperIntensityDrop, 1),
            (Rule::DeloadDue, 1),
            (Rule::EffortRising, 1),
        ]
    );
    assert_eq!(AsymmetryMeasure::Volume.code(), 1);
    assert_eq!(AsymmetryMeasure::OneRepMax.code(), 2);
}

#[test]
fn without_a_goal_nothing_is_compared() {
    let mut scenario = Scenario::new();
    scenario.goal = None;
    scenario.history(4);
    let analysis = scenario.analyze();
    assert_eq!(analysis.status, Status::NoGoal);
    assert!(analysis.ranges.is_empty() && analysis.findings.is_empty());
}

#[test]
fn cold_start_needs_two_active_weeks_and_training_this_week() {
    let mut scenario = Scenario::new();
    let bench = hard(&scenario.gym.bench, 3);
    scenario.session(0, 1, bench).history(1);
    let analysis = scenario.analyze();
    assert_eq!(
        analysis.status,
        Status::ColdStart {
            active_weeks: 1,
            needed: ACTIVE_WEEKS_FOR_RANGES
        }
    );
    assert_eq!(analysis.findings, []);
    assert_eq!(analysis.ranges.len(), Muscle::COUNT, "ranges still shown");

    scenario.history(2);
    let analysis = scenario.analyze();
    assert_eq!(analysis.status, Status::Ready);
    assert!(chest_deficit(&analysis).is_some());

    // An untrained week is not analyzed.
    let mut idle = Scenario::new();
    idle.history(4);
    assert!(matches!(idle.analyze().status, Status::ColdStart { .. }));
}

#[test]
fn calibration_compares_nothing() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 2);
    scenario.session(0, 0, sets);
    scenario.phases.push(phase(
        PhaseKind::Calibration,
        monday(0),
        monday(0).checked_add(6.days()).unwrap(),
    ));
    let analysis = scenario.analyze();
    assert_eq!(analysis.status, Status::Calibrating);
    assert_eq!(analysis.findings, []);
}

#[test]
fn below_min_fires_under_the_minimum_once_the_week_ends() {
    // Hypertrophy, intermediate: chest min 8.
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 7);
    scenario.session(0, 0, sets);
    let analysis = scenario.analyze();
    let deficit = chest_deficit(&analysis).unwrap();
    assert_eq!(deficit.kind, SuggestionKind::Deficit);
    assert_eq!(
        (
            deficit.basis,
            deficit.confidence,
            deficit.notify,
            deficit.estimated
        ),
        (Basis::Evidence, Confidence::Moderate, true, false)
    );
    assert_eq!(deficit.input(InputKey::WeekVolume), Some(7_000));
    assert_eq!(deficit.input(InputKey::RangeMin), Some(8_000));
    assert_eq!(deficit.band, 0);
    assert!(matches!(
        deficit.explanation,
        Explanation::BelowMin {
            muscle: Muscle::Chest,
            goal: Goal::Hypertrophy,
            ..
        }
    ));
    // Tier B below its minimum: indirect wording, low confidence, no
    // notification. Triceps got 3.5 (tier A, min 8): low band.
    let rear = find(
        &analysis,
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::RearDeltoids),
    )
    .unwrap();
    assert_eq!(rear.explanation.template(), Template::BelowMinIndirect);
    assert_eq!((rear.basis, rear.notify), (Basis::Derived, false));
    assert_eq!(rear.band, 3, "nothing at all");
    let triceps = find(
        &analysis,
        Rule::VolumeBelowMin,
        Subject::Muscle(Muscle::Triceps),
    )
    .unwrap();
    assert_eq!(triceps.band, 2);
    // The neck is never low.
    assert!(
        find(
            &analysis,
            Rule::VolumeBelowMin,
            Subject::Muscle(Muscle::Neck)
        )
        .is_none()
    );

    // At the minimum: nothing.
    let extra = hard(&scenario.gym.bench, 1);
    scenario.session(0, 3, extra);
    assert!(chest_deficit(&scenario.analyze()).is_none());

    // The same week while it is still running: no deficit yet.
    let mut running = Scenario::new();
    running.history(4);
    let sets = hard(&running.gym.bench, 7);
    running.session(0, 0, sets);
    running.today = date(2026, 11, 22);
    let analysis = running.analyze();
    assert!(!analysis.complete);
    assert!(chest_deficit(&analysis).is_none());
}

#[test]
fn recomposition_compares_against_the_hypertrophy_minimum_as_a_derived_estimate() {
    let mut scenario = Scenario::new();
    scenario.goal = Some((Goal::Recomposition, Level::Intermediate));
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 7);
    scenario.session(0, 0, sets);
    let analysis = scenario.analyze();
    let deficit = chest_deficit(&analysis).unwrap();
    assert_eq!(deficit.input(InputKey::RangeMin), Some(8_000));
    assert_eq!(
        (deficit.basis, deficit.confidence, deficit.notify),
        (Basis::Derived, Confidence::Low, false)
    );
    assert!(matches!(
        deficit.explanation,
        Explanation::BelowMin {
            goal: Goal::Recomposition,
            ..
        }
    ));
}

#[test]
fn intensification_keeps_only_tier_a_minimums() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 2);
    scenario.session(0, 0, sets);
    scenario.phases.push(phase(
        PhaseKind::Intensification,
        monday(0),
        monday(0).checked_add(6.days()).unwrap(),
    ));
    let analysis = scenario.analyze();
    assert!(chest_deficit(&analysis).is_some());
    assert!(
        find(
            &analysis,
            Rule::VolumeBelowMin,
            Subject::Muscle(Muscle::Calves)
        )
        .is_none()
    );
}

#[test]
fn above_upper_is_an_efficiency_note() {
    // Upper 22 for chest.
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 11);
    scenario.session(0, 0, sets.clone()).session(0, 2, sets);
    let analysis = scenario.analyze();
    assert!(
        find(
            &analysis,
            Rule::VolumeAboveUpper,
            Subject::Muscle(Muscle::Chest)
        )
        .is_none()
    );

    let one = hard(&scenario.gym.bench, 1);
    scenario.session(0, 4, one);
    let analysis = scenario.analyze();
    let excess = find(
        &analysis,
        Rule::VolumeAboveUpper,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(excess.kind, SuggestionKind::Excess);
    assert!(!excess.notify, "never notifies");
    assert_eq!(excess.band, 0);
    assert_eq!(excess.explanation.template(), Template::AboveUpper);

    // 28 > 1.25 × 22 = 27.5 in one week: same rule, higher band.
    let more = hard(&scenario.gym.bench, 5);
    scenario.session(0, 5, more);
    let analysis = scenario.analyze();
    let excess = find(
        &analysis,
        Rule::VolumeAboveUpper,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(excess.band, 1);

    // And the week before too: well above.
    let before = hard(&scenario.gym.bench, 14);
    scenario.session(1, 0, before.clone()).session(1, 2, before);
    let analysis = scenario.analyze();
    let well = find(
        &analysis,
        Rule::VolumeWellAboveUpper,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(well.input(InputKey::PreviousVolume), Some(28_000));
    assert!(!well.notify);

    // Strength goal: the strength wording.
    let mut strength = Scenario::new();
    strength.goal = Some((Goal::Strength, Level::Intermediate));
    strength.history(4);
    let sets = hard(&strength.gym.bench, 8);
    strength.session(0, 0, sets.clone()).session(0, 2, sets);
    let analysis = strength.analyze();
    assert_eq!(
        find(
            &analysis,
            Rule::VolumeAboveUpper,
            Subject::Muscle(Muscle::Chest)
        )
        .unwrap()
        .explanation
        .template(),
        Template::StrengthAboveUpper
    );
}

#[test]
fn spikes_need_a_productive_baseline() {
    let build = |baseline: usize, now: usize| {
        let mut scenario = Scenario::new();
        for back in 1..=4 {
            let sets = hard(&scenario.gym.bench, baseline);
            scenario.session(back, 0, sets);
        }
        let sets = hard(&scenario.gym.bench, now);
        scenario.session(0, 0, sets);
        scenario
    };
    // Mean 15 (≥ min 8); 23 > 22.5 and > upper 22.
    let analysis = build(15, 23).analyze();
    let spike = find(&analysis, Rule::VolumeSpike, Subject::Muscle(Muscle::Chest)).unwrap();
    assert_eq!(spike.kind, SuggestionKind::Spike);
    assert_eq!(spike.input(InputKey::BaselineMean), Some(15_000));
    assert!(!spike.notify);
    // 22 is not above the upper bound.
    assert!(!fires(&build(14, 22).analyze(), Rule::VolumeSpike));
    // Coming back from little: mean 6 is below the minimum.
    assert!(!fires(&build(6, 23).analyze(), Rule::VolumeSpike));
    // First week after a deload: no spike.
    let mut after = build(15, 23);
    after.phases.push(phase(
        PhaseKind::Deload,
        monday(1),
        monday(1).checked_add(6.days()).unwrap(),
    ));
    assert!(!fires(&after.analyze(), Rule::VolumeSpike));
}

#[test]
fn deload_and_taper_only_watch_their_reduced_upper() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    // Deload upper for chest: 22 × 0.6 = 13.2 → 13.
    let sets = hard(&scenario.gym.bench, 14);
    scenario.session(0, 0, sets);
    scenario.phases.push(phase(
        PhaseKind::Deload,
        monday(0),
        monday(0).checked_add(6.days()).unwrap(),
    ));
    let analysis = scenario.analyze();
    let above = find(
        &analysis,
        Rule::PhaseVolumeAbove,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(above.input(InputKey::RangeUpper), Some(13_000));
    assert_eq!((above.basis, above.notify), (Basis::Conventional, false));
    assert!(!fires(&analysis, Rule::VolumeBelowMin));
    assert!(!fires(&analysis, Rule::VolumeAboveUpper));

    // A high-priority race next Sunday: taper, evidence-based.
    let mut taper = Scenario::new();
    taper.history(4);
    let sets = hard(&taper.gym.bench, 14);
    taper.session(0, 0, sets);
    taper.events.push(Event {
        on: date(2026, 11, 29),
        ends_on: None,
        kind: EventKind::Race,
        priority: EventPriority::High,
        name: "Maratón".into(),
    });
    let analysis = taper.analyze();
    assert_eq!(analysis.phase.kind, PhaseKind::Taper);
    let above = find(
        &analysis,
        Rule::PhaseVolumeAbove,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(
        (above.basis, above.confidence, above.notify),
        (Basis::Evidence, Confidence::Moderate, true)
    );
}

#[test]
fn taper_watches_loads() {
    let mut scenario = Scenario::new();
    for back in 1..=4 {
        let sets = lifted(&scenario.gym.squat, 3, 100.0);
        scenario.session(back, 0, sets);
    }
    let sets = lifted(&scenario.gym.squat, 2, 85.0);
    scenario.session(0, 0, sets);
    scenario.phases.push(phase(
        PhaseKind::Taper,
        monday(0),
        monday(0).checked_add(6.days()).unwrap(),
    ));
    let analysis = scenario.analyze();
    let drop = find(&analysis, Rule::TaperIntensityDrop, Subject::Week).unwrap();
    assert_eq!(drop.kind, SuggestionKind::Intensity);
    assert_eq!(drop.input(InputKey::LiftsDropped), Some(1));
    // 90 kg is exactly 0.9 × 100: kept.
    let mut kept = Scenario::new();
    for back in 1..=4 {
        let sets = lifted(&kept.gym.squat, 3, 100.0);
        kept.session(back, 0, sets);
    }
    let sets = lifted(&kept.gym.squat, 2, 90.0);
    kept.session(0, 0, sets);
    kept.phases = scenario.phases.clone();
    assert!(!fires(&kept.analyze(), Rule::TaperIntensityDrop));
}

#[test]
fn maintenance_keeps_a_floor_and_ignores_excess() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    // Floor for chest: max(2, 0.33 × 14) = 4.5.
    let sets = hard(&scenario.gym.bench, 4);
    scenario.session(0, 0, sets);
    let squat = hard(&scenario.gym.squat, 15);
    scenario.session(0, 1, squat.clone()).session(0, 3, squat);
    scenario.phases.push(phase(
        PhaseKind::Maintenance,
        monday(2),
        monday(0).checked_add(6.days()).unwrap(),
    ));
    let analysis = scenario.analyze();
    assert_eq!(
        chest_deficit(&analysis).unwrap().input(InputKey::RangeMin),
        Some(4_500)
    );
    assert!(!fires(&analysis, Rule::VolumeAboveUpper));
    assert!(!fires(&analysis, Rule::SessionCeiling));
}

#[test]
fn overrides_move_the_minimum_and_are_reported() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 7);
    scenario.session(0, 0, sets);
    scenario.overrides.push(RangeOverride {
        muscle: Muscle::Chest,
        goal: Goal::Hypertrophy,
        level: Level::Intermediate,
        range: VolumeRange::from_milli(6_000, 10_000, 16_000).unwrap(),
        author: OverrideAuthor::Professional(uuid::Uuid::from_u128(9)),
    });
    assert!(chest_deficit(&scenario.analyze()).is_none());
    scenario.overrides[0].range = VolumeRange::from_milli(10_000, 12_000, 16_000).unwrap();
    let analysis = scenario.analyze();
    let deficit = chest_deficit(&analysis).unwrap();
    assert_eq!(deficit.input(InputKey::RangeSource), Some(2));
    assert_eq!(
        (deficit.basis, deficit.confidence),
        (Basis::Derived, Confidence::Moderate)
    );
}

/// Four weeks of the same sessions.
fn every_week(scenario: &mut Scenario, sets: &[SetRecord]) {
    for back in 0..4 {
        scenario.session(back, 0, sets.to_vec());
    }
}

#[test]
fn horizontal_push_and_pull_compare_four_weeks() {
    let build = |rows: usize| {
        let mut scenario = Scenario::new();
        let mut sets = hard(&scenario.gym.bench, 10);
        sets.extend(hard(&scenario.gym.row, rows));
        every_week(&mut scenario, &sets);
        scenario.analyze()
    };
    // 24 < 0.67 × 40 = 26.8.
    let analysis = build(6);
    let finding = find(
        &analysis,
        Rule::BalanceHorizontalPushPull,
        Subject::Pair(BalancePair::HorizontalPushPull),
    )
    .unwrap();
    assert_eq!(finding.kind, SuggestionKind::Imbalance);
    assert_eq!(
        (
            finding.input(InputKey::SideA),
            finding.input(InputKey::SideB)
        ),
        (Some(24_000), Some(40_000))
    );
    assert_eq!(
        (finding.basis, finding.confidence, finding.notify),
        (Basis::Conventional, Confidence::Low, false)
    );
    assert!(!fires(&build(7), Rule::BalanceHorizontalPushPull));
    // Never fires on one side alone.
    assert!(!fires(&build(0), Rule::BalanceHorizontalPushPull));
}

#[test]
fn balance_needs_three_active_weeks() {
    let mut scenario = Scenario::new();
    let mut sets = hard(&scenario.gym.bench, 20);
    sets.extend(hard(&scenario.gym.row, 2));
    scenario.session(0, 0, sets.clone()).session(1, 0, sets);
    scenario.history(4);
    // Chest 40 ≥ four weekly minimums (32); weeks 2 and 3 have history
    // only: still three active weeks.
    assert!(fires(&scenario.analyze(), Rule::BalanceHorizontalPushPull));
    let mut sparse = Scenario::new();
    let mut sets = hard(&sparse.gym.bench, 20);
    sets.extend(hard(&sparse.gym.row, 2));
    sparse.session(0, 0, sets.clone()).session(1, 0, sets);
    let only = hard(&sparse.gym.back_extension, 1);
    sparse.session(4, 0, only);
    // Two active weeks inside the window.
    assert!(!fires(&sparse.analyze(), Rule::BalanceHorizontalPushPull));
}

#[test]
fn deltoids_quads_and_hamstrings() {
    let mut scenario = Scenario::new();
    // Front: 8 bench × 0.5 + 4 press = 8/wk; rear: 4 rows × 0.5 = 2/wk.
    let mut sets = hard(&scenario.gym.bench, 8);
    sets.extend(hard(&scenario.gym.press, 4));
    sets.extend(hard(&scenario.gym.row, 4));
    // Quads 10/wk; hamstrings 4/wk: 16 < 0.5 × 40.
    sets.extend(hard(&scenario.gym.squat, 10));
    sets.extend(hard(&scenario.gym.leg_curl, 4));
    every_week(&mut scenario, &sets);
    let analysis = scenario.analyze();
    assert!(fires(&analysis, Rule::BalanceDeltoids));
    let legs = find(
        &analysis,
        Rule::BalanceQuadsHamstrings,
        Subject::Pair(BalancePair::QuadsHamstrings),
    )
    .unwrap();
    assert_eq!(legs.explanation.template(), Template::QuadsHamstrings);

    // 5/wk hamstrings: 20 is not below 20.
    let mut even = Scenario::new();
    let mut sets = hard(&even.gym.squat, 10);
    sets.extend(hard(&even.gym.leg_curl, 5));
    every_week(&mut even, &sets);
    assert!(!fires(&even.analyze(), Rule::BalanceQuadsHamstrings));
}

#[test]
fn vertical_balance_counts_sets_by_pattern() {
    let build = |pull_ups: usize| {
        let mut scenario = Scenario::new();
        let mut sets = hard(&scenario.gym.press, 4);
        sets.extend(hard(&scenario.gym.pull_up, pull_ups));
        every_week(&mut scenario, &sets);
        scenario.analyze()
    };
    // 8 < 0.67 × 16 = 10.72.
    assert!(fires(&build(2), Rule::BalanceVerticalPushPull));
    assert!(!fires(&build(3), Rule::BalanceVerticalPushPull));
    assert!(!fires(&build(0), Rule::BalanceVerticalPushPull));
}

#[test]
fn trunk_flags_a_side_never_trained() {
    let mut scenario = Scenario::new();
    // Lower back 4/wk (window min 4 × 2.5 = 10), no abs.
    let sets = hard(&scenario.gym.back_extension, 4);
    every_week(&mut scenario, &sets);
    let analysis = scenario.analyze();
    let trunk = find(
        &analysis,
        Rule::BalanceTrunk,
        Subject::Pair(BalancePair::Trunk),
    )
    .unwrap();
    assert_eq!(trunk.input(InputKey::SideA), Some(0));
    assert_eq!(trunk.input(InputKey::SideB), Some(16_000));
}

fn one_side(sets: Vec<SetRecord>, side: Side) -> Vec<SetRecord> {
    sets.into_iter().map(|set| set.with_side(side)).collect()
}

#[test]
fn left_right_volume_over_four_weeks() {
    let build = |right: usize| {
        let mut scenario = Scenario::new();
        scenario.history(4);
        for back in 0..2 {
            let mut sets = one_side(hard(&scenario.gym.lunge, 5), Side::Left);
            sets.extend(one_side(hard(&scenario.gym.lunge, right), Side::Right));
            scenario.session(back, 3, sets);
        }
        scenario.analyze()
    };
    // Quads 10 vs 8: 20 % > 10 %.
    let analysis = build(4);
    let finding = find(
        &analysis,
        Rule::AsymmetryVolume,
        Subject::Muscle(Muscle::Quadriceps),
    )
    .unwrap();
    assert_eq!(finding.input(InputKey::DifferencePercent), Some(2_000));
    assert_eq!(finding.band, 1);
    assert!(matches!(
        finding.explanation,
        Explanation::LeftRight {
            measure: AsymmetryMeasure::Volume,
            percent_bp: 2_000
        }
    ));
    assert!(!fires(&build(5), Rule::AsymmetryVolume));
}

#[test]
fn left_right_one_rep_max_over_four_weeks() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    for back in 0..2 {
        let mut sets = one_side(lifted(&scenario.gym.lunge, 1, 30.0), Side::Left);
        sets.extend(one_side(lifted(&scenario.gym.lunge, 1, 24.0), Side::Right));
        scenario.session(back, 3, sets);
    }
    let analysis = scenario.analyze();
    let finding = find(
        &analysis,
        Rule::AsymmetryOneRepMax,
        Subject::Exercise(scenario.gym.lunge.id),
    )
    .unwrap();
    assert_eq!(finding.input(InputKey::DifferencePercent), Some(2_000));
    // 26 vs 24: 7.7 %.
    let mut close = Scenario::new();
    close.history(4);
    for back in 0..2 {
        let mut sets = one_side(lifted(&close.gym.lunge, 1, 26.0), Side::Left);
        sets.extend(one_side(lifted(&close.gym.lunge, 1, 24.0), Side::Right));
        close.session(back, 3, sets);
    }
    assert!(!fires(&close.analyze(), Rule::AsymmetryOneRepMax));
}

#[test]
fn session_ceiling_at_eleven() {
    let build = |count: usize| {
        let mut scenario = Scenario::new();
        scenario.history(4);
        let sets = hard(&scenario.gym.bench, count);
        scenario.session(0, 0, sets);
        scenario.analyze()
    };
    let analysis = build(12);
    let ceiling = find(
        &analysis,
        Rule::SessionCeiling,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(ceiling.input(InputKey::SessionVolume), Some(12_000));
    assert_eq!((ceiling.basis, ceiling.notify), (Basis::Evidence, true));
    assert!(!fires(&build(11), Rule::SessionCeiling));
}

#[test]
fn strength_goal_hints() {
    let mut scenario = Scenario::new();
    scenario.goal = Some((Goal::Strength, Level::Intermediate));
    let squat = &scenario.gym.squat.clone();
    for back in 1..=3 {
        let sets = hard(squat, 3);
        scenario.session(back, 0, sets);
    }
    let mut sets = vec![SetRecord::new(squat.id).with_kind(SetKind::Warmup)];
    sets.extend(hard(squat, 4));
    // One easy set (RIR 5) is not hard.
    sets.push(
        SetRecord::new(squat.id)
            .with_lift(Mass::from_kg(40.0).unwrap(), 5)
            .with_effort(Effort::Rir(Rir::new(5).unwrap())),
    );
    scenario.session(0, 0, sets);
    let analysis = scenario.analyze();
    let per_session = find(
        &analysis,
        Rule::StrengthSessionSets,
        Subject::Exercise(squat.id),
    )
    .unwrap();
    assert_eq!(per_session.input(InputKey::Sets), Some(4));
    let frequency = find(
        &analysis,
        Rule::StrengthFrequency,
        Subject::Exercise(squat.id),
    )
    .unwrap();
    assert_eq!(frequency.kind, SuggestionKind::Frequency);

    // Twice this week, three hard sets each: neither fires.
    let mut twice = Scenario::new();
    twice.goal = scenario.goal;
    let squat = twice.gym.squat.clone();
    for back in 1..=3 {
        twice.session(back, 0, hard(&squat, 3));
    }
    twice
        .session(0, 0, hard(&squat, 3))
        .session(0, 3, hard(&squat, 3));
    let analysis = twice.analyze();
    assert!(!fires(&analysis, Rule::StrengthSessionSets));
    assert!(!fires(&analysis, Rule::StrengthFrequency));
}

#[test]
fn health_goal_wants_two_days() {
    let build = |days: i64| {
        let mut scenario = Scenario::new();
        scenario.goal = Some((Goal::Health, Level::Beginner));
        scenario.history(4);
        for day in 0..days {
            let sets = hard(&scenario.gym.squat, 2);
            scenario.session(0, day * 2, sets);
        }
        scenario.analyze()
    };
    let analysis = build(1);
    let hint = find(&analysis, Rule::HealthFrequency, Subject::Week).unwrap();
    assert_eq!(
        (hint.basis, hint.confidence, hint.notify),
        (Basis::Evidence, Confidence::High, true)
    );
    assert_eq!(hint.input(InputKey::StrengthDays), Some(1));
    assert!(!fires(&build(2), Rule::HealthFrequency));
}

#[test]
fn hypertrophy_targets_need_enough_sessions() {
    // Chest target 14 needs two sessions.
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 10);
    scenario.session(0, 0, sets);
    let analysis = scenario.analyze();
    let hint = find(
        &analysis,
        Rule::SessionsForTarget,
        Subject::Muscle(Muscle::Chest),
    )
    .unwrap();
    assert_eq!(hint.input(InputKey::SessionsNeeded), Some(2));
    assert_eq!(hint.input(InputKey::Sessions), Some(1));
    let split = hard(&scenario.gym.bench, 1);
    scenario.session(0, 3, split);
    assert!(
        find(
            &scenario.analyze(),
            Rule::SessionsForTarget,
            Subject::Muscle(Muscle::Chest)
        )
        .is_none()
    );
}

#[test]
fn a_muscle_not_trained_at_all_needs_sessions_too() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.squat, 6);
    scenario.session(0, 0, sets);
    let analysis = scenario.analyze();
    let hint = find(
        &analysis,
        Rule::SessionsForTarget,
        Subject::Muscle(Muscle::Chest),
    )
    .expect("chest got no session this week");
    assert_eq!(hint.input(InputKey::Sessions), Some(0));
    assert_eq!(hint.rule_version, 3);
}

#[test]
fn left_and_right_sets_count_once_per_side_in_a_session() {
    use myos_core::session::Side;
    let sided = |exercise: &Exercise, count: usize| -> Vec<SetRecord> {
        hard(exercise, count)
            .into_iter()
            .enumerate()
            .map(|(at, set)| set.with_side(if at % 2 == 0 { Side::Left } else { Side::Right }))
            .collect()
    };
    // Strength: 3 lunges per leg (6 sets) are 3 sets of work, not 6.
    let mut scenario = Scenario::new();
    scenario.goal = Some((Goal::Strength, Level::Intermediate));
    scenario.history(4);
    let sets = sided(&scenario.gym.lunge, 6);
    scenario.session(0, 0, sets);
    let analysis = scenario.analyze();
    assert!(!fires(&analysis, Rule::StrengthSessionSets));
    // Four per leg are too many.
    let mut more = Scenario::new();
    more.goal = scenario.goal;
    more.history(4);
    let sets = sided(&more.gym.lunge, 8);
    more.session(0, 0, sets);
    let finding = find(
        &more.analyze(),
        Rule::StrengthSessionSets,
        Subject::Exercise(more.gym.lunge.id),
    )
    .cloned()
    .unwrap();
    assert_eq!(finding.input(InputKey::Sets), Some(4));
    assert_eq!(finding.rule_version, 2);

    // Hypertrophy: 8 sets per leg are 8 set equivalents for the quads, under
    // the session ceiling; 12 per leg are over it.
    let ceiling = |per_side: usize| {
        let mut scenario = Scenario::new();
        scenario.history(4);
        let sets = sided(&scenario.gym.lunge, per_side * 2);
        scenario.session(0, 0, sets);
        scenario.analyze()
    };
    assert!(!fires(&ceiling(8), Rule::SessionCeiling));
    assert!(fires(&ceiling(12), Rule::SessionCeiling));
}

#[test]
fn one_rep_max_asymmetry_counts_sessions_not_days() {
    use myos_core::session::Side;
    let side = |exercise: &Exercise, side: Side, kg: f64| {
        lifted(exercise, 1, kg)
            .into_iter()
            .map(|set| set.with_side(side))
            .collect::<Vec<_>>()
    };
    let mut scenario = Scenario::new();
    let lunge = scenario.gym.lunge.clone();
    for back in 1..=3 {
        scenario.session(back, 0, hard(&scenario.gym.squat.clone(), 3));
    }
    // Two sessions on the same day, each side estimated in both.
    scenario
        .session(0, 1, side(&lunge, Side::Left, 60.0))
        .session(0, 1, side(&lunge, Side::Right, 40.0))
        .session(0, 1, side(&lunge, Side::Left, 60.0))
        .session(0, 1, side(&lunge, Side::Right, 40.0));
    let analysis = scenario.analyze();
    let finding = find(
        &analysis,
        Rule::AsymmetryOneRepMax,
        Subject::Exercise(lunge.id),
    )
    .expect("two sessions, even on one day");
    assert_eq!(finding.rule_version, 2);
}

#[test]
fn long_accumulation_suggests_a_deload() {
    let build = |weeks_before: i64| {
        let mut scenario = Scenario::new();
        scenario.history(4);
        let sets = hard(&scenario.gym.bench, 9);
        scenario.session(0, 0, sets);
        scenario.phases.push(phase(
            PhaseKind::Accumulation,
            monday(weeks_before),
            date(2027, 1, 31),
        ));
        scenario.analyze()
    };
    let analysis = build(5);
    let due = find(&analysis, Rule::DeloadDue, Subject::Week).unwrap();
    assert_eq!(due.input(InputKey::PhaseWeeks), Some(6));
    assert_eq!(due.kind, SuggestionKind::Deload);
    assert!(!fires(&build(4), Rule::DeloadDue));
}

#[test]
fn estimated_volume_is_flagged_and_lowers_confidence() {
    let build = |squat_sets: usize, run_minutes: u64| {
        let mut scenario = Scenario::new();
        scenario.history(4);
        let mut sets = hard(&scenario.gym.squat, squat_sets);
        // RPE 9: zone 5, 15 minutes = 1 set at share 1 (quads 0.75).
        sets.push(
            SetRecord::new(scenario.gym.run.id)
                .with_duration(Duration::from_secs(run_minutes * 60))
                .with_effort(Effort::Rpe(Rpe::new(9.0).unwrap())),
        );
        scenario.session(0, 0, sets);
        scenario.analyze()
    };
    let quads = |analysis: &Analysis| {
        find(
            analysis,
            Rule::VolumeBelowMin,
            Subject::Muscle(Muscle::Quadriceps),
        )
        .cloned()
        .unwrap()
    };
    // 4 + 60 min × 0.75 / 15 = 7: estimated, but under half.
    let some = quads(&build(4, 60));
    assert!(some.estimated);
    assert_eq!(some.input(InputKey::EstimatedVolume), Some(3_000));
    assert_eq!((some.confidence, some.notify), (Confidence::Moderate, true));
    // 2 + 5 estimated: mostly estimate, one level lower, no notification.
    let mostly = quads(&build(2, 100));
    assert!(mostly.estimated);
    assert_eq!((mostly.confidence, mostly.notify), (Confidence::Low, false));
    // Resistance only: not an estimate.
    let mut plain = Scenario::new();
    plain.history(4);
    let sets = hard(&plain.gym.squat, 4);
    plain.session(0, 0, sets);
    assert!(!quads(&plain.analyze()).estimated);
    // Session rules never count estimates.
    let long = build(0, 300);
    assert!(!fires(&long, Rule::SessionCeiling));
}

/// A check-in that reads as low capacity (energy 1).
fn low_day(day: Date) -> DayAvailability {
    let mut check_in = DailyCheckIn::new(day);
    check_in.energy = Some(Score::MIN);
    AvailabilityModel::V1.assess(day, Some(&check_in), None)
}

/// A check-in that reads as reduced capacity (short sleep only).
fn reduced_day(day: Date) -> DayAvailability {
    let mut check_in = DailyCheckIn::new(day);
    check_in.sleep = Some(Duration::from_secs(5 * 3600));
    AvailabilityModel::V1.assess(day, Some(&check_in), None)
}

#[test]
fn low_capacity_days_soften_then_drop_deficits() {
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 7);
    scenario.session(0, 0, sets);
    let plain = chest_deficit(&scenario.analyze()).unwrap().clone();
    assert_eq!(plain.confidence, Confidence::Moderate);

    // One low day and two reduced ones: 2 day-equivalents, softened.
    scenario.availability = vec![
        low_day(monday(0)),
        reduced_day(monday(0).checked_add(1.days()).unwrap()),
        reduced_day(monday(0).checked_add(2.days()).unwrap()),
        // Outside the week: ignored.
        low_day(monday(1)),
    ];
    let analysis = scenario.analyze();
    let soft = chest_deficit(&analysis).unwrap();
    assert_eq!(soft.confidence, Confidence::Low);
    assert!(!soft.notify);
    assert_eq!(soft.input(InputKey::LowCapacityDays), Some(1));
    assert_eq!(soft.input(InputKey::ReducedCapacityDays), Some(2));
    // Excess and balance rules do not read capacity.
    assert!(
        analysis
            .findings
            .iter()
            .filter(|finding| !finding.rule.counts_capacity())
            .all(|finding| finding.input(InputKey::LowCapacityDays).is_none())
    );

    // Four low days: a mostly-hard week is not a deficit.
    scenario.availability = (0..4)
        .map(|offset| low_day(monday(0).checked_add(offset.days()).unwrap()))
        .collect();
    let analysis = scenario.analyze();
    assert!(
        analysis
            .findings
            .iter()
            .all(|finding| !finding.rule.counts_capacity())
    );
}

#[test]
fn capacity_applied_again_on_the_device_never_lowers_twice() {
    use myos_core::analysis::adjust_for_capacity;
    let mut scenario = Scenario::new();
    scenario.history(4);
    let sets = hard(&scenario.gym.bench, 7);
    scenario.session(0, 0, sets);
    // Stored: two low check-in days, softened once.
    let checked_in = vec![
        low_day(monday(0)),
        low_day(monday(0).checked_add(1.days()).unwrap()),
    ];
    scenario.availability = checked_in.clone();
    let analysis = scenario.analyze();
    let stored = chest_deficit(&analysis).unwrap().clone();
    assert_eq!(stored.confidence, Confidence::Low);
    // On the device a third low day (the cycle) joins: same confidence, the
    // counts are replaced, not added.
    let mut device = checked_in;
    device.push(low_day(monday(0).checked_add(2.days()).unwrap()));
    let adjusted = adjust_for_capacity(analysis.findings.clone(), analysis.week, &device);
    let shown = chest_deficit_in(&adjusted).unwrap();
    assert_eq!(shown.confidence, Confidence::Low);
    assert_eq!(shown.input(InputKey::LowCapacityDays), Some(3));
    assert_eq!(
        shown
            .inputs
            .iter()
            .filter(|input| input.key == InputKey::LowCapacityDays)
            .count(),
        1
    );
    // A fourth drops it.
    device.push(low_day(monday(0).checked_add(3.days()).unwrap()));
    let adjusted = adjust_for_capacity(analysis.findings, analysis.week, &device);
    assert!(chest_deficit_in(&adjusted).is_none());
}

#[test]
fn effort_rising_at_the_same_load_suggests_a_lighter_week() {
    let mut scenario = Scenario::new();
    let rated = |exercise: &Exercise, rir: u8| -> Vec<SetRecord> {
        (0..3)
            .map(|_| {
                SetRecord::new(exercise.id)
                    .with_lift(Mass::from_kg(80.0).unwrap(), 5)
                    .with_effort(Effort::Rir(Rir::new(rir).unwrap()))
            })
            .collect()
    };
    for back in 1..=3 {
        let squat = rated(&scenario.gym.squat, 3);
        scenario.session(back, 0, squat);
        let bench = rated(&scenario.gym.bench, 3);
        scenario.session(back, 2, bench);
    }
    let squat = rated(&scenario.gym.squat, 1);
    scenario.session(0, 0, squat);
    let bench = rated(&scenario.gym.bench, 1);
    scenario.session(0, 2, bench);
    let analysis = scenario.analyze();
    let finding = find(&analysis, Rule::EffortRising, Subject::Week).unwrap();
    assert_eq!(finding.kind, SuggestionKind::Deload);
    assert_eq!(
        (finding.basis, finding.confidence, finding.notify),
        (Basis::Conventional, Confidence::Low, false)
    );
    assert_eq!(finding.input(InputKey::LiftsRising), Some(2));
    assert_eq!(finding.input(InputKey::RirThisWeek), Some(1_000));
    assert_eq!(finding.input(InputKey::RirBefore), Some(3_000));

    // The user turned the earlier deload off: nothing proposed.
    scenario.effort_deload = false;
    assert!(!fires(&scenario.analyze(), Rule::EffortRising));

    // Heavier this week: harder sets are expected, no finding.
    let mut heavier = Scenario::new();
    for back in 1..=3 {
        let squat = rated(&heavier.gym.squat, 3);
        heavier.session(back, 0, squat);
    }
    let squat: Vec<SetRecord> = (0..3)
        .map(|_| {
            SetRecord::new(heavier.gym.squat.id)
                .with_lift(Mass::from_kg(90.0).unwrap(), 5)
                .with_effort(Effort::Rir(Rir::new(1).unwrap()))
        })
        .collect();
    heavier.session(0, 0, squat);
    assert!(!fires(&heavier.analyze(), Rule::EffortRising));
}
