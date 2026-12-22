//! Daily check-in, training availability and the menstrual cycle forecast.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::time::Duration;

use jiff::ToSpan;
use jiff::civil::{Date, date};
use myos_core::code::Code;
use myos_core::cycle::{
    Contraception, CycleContext, CycleDayLog, CycleRules, CycleSettings, DayState,
    FertileExplanation, FertileOutlook, FertileWindow, Flow, LifeStage, NoFertileWindow,
    NoForecast, Outlook, Period, PeriodSource, Regularity, Symptom, Toggle,
};
use myos_core::ranges::Confidence;
use myos_core::wellbeing::{
    AvailabilityModel, Capacity, CapacityReason, CheckInError, CheckInSource, DailyCheckIn, Score,
    capacity_days,
};

fn pinned<T: Code + PartialEq + std::fmt::Debug>(table: &[(T, u16)]) {
    for &(variant, code) in table {
        assert_eq!(variant.code(), code, "{variant:?}");
        assert_eq!(T::from_code(code), Some(variant), "{code}");
    }
    assert_eq!(T::from_code(0), None);
}

#[test]
fn codes_are_pinned() {
    pinned(&[
        (CheckInSource::Manual, 1),
        (CheckInSource::Wearable, 2),
        (CheckInSource::Import, 3),
    ]);
    pinned(&[
        (Capacity::Usual, 1),
        (Capacity::Reduced, 2),
        (Capacity::Low, 3),
    ]);
    pinned(&[
        (CapacityReason::LowEnergy, 1),
        (CapacityReason::PoorSleep, 2),
        (CapacityReason::ShortSleep, 3),
        (CapacityReason::HighStress, 4),
        (CapacityReason::Soreness, 5),
        (CapacityReason::LowMood, 6),
        (CapacityReason::CycleSymptoms, 7),
    ]);
    pinned(&[(AvailabilityModel::V1, 1)]);
    pinned(&[(Toggle::On, 1), (Toggle::Off, 2)]);
    pinned(&[
        (Contraception::NonHormonal, 1),
        (Contraception::CombinedPill, 2),
        (Contraception::ProgestinPill, 3),
        (Contraception::HormonalIud, 4),
        (Contraception::CopperIud, 5),
        (Contraception::Implant, 6),
        (Contraception::Injection, 7),
        (Contraception::Ring, 8),
        (Contraception::Patch, 9),
        (Contraception::Other, 10),
    ]);
    pinned(&[
        (Regularity::Regular, 1),
        (Regularity::Irregular, 2),
        (Regularity::Absent, 3),
    ]);
    pinned(&[
        (LifeStage::Menstruating, 1),
        (LifeStage::Pregnant, 2),
        (LifeStage::Postpartum, 3),
        (LifeStage::Breastfeeding, 4),
        (LifeStage::Perimenopause, 5),
        (LifeStage::Menopause, 6),
    ]);
    pinned(&[
        (PeriodSource::Manual, 1),
        (PeriodSource::Backfill, 2),
        (PeriodSource::Import, 3),
    ]);
    pinned(&[
        (Flow::Dry, 1),
        (Flow::Spotting, 2),
        (Flow::Light, 3),
        (Flow::Medium, 4),
        (Flow::Heavy, 5),
    ]);
    pinned(&[
        (Symptom::Cramps, 1),
        (Symptom::Headache, 2),
        (Symptom::Bloating, 3),
        (Symptom::BreastTenderness, 4),
        (Symptom::Fatigue, 5),
        (Symptom::Acne, 6),
        (Symptom::BackPain, 7),
        (Symptom::Nausea, 8),
        (Symptom::MoodChanges, 9),
        (Symptom::Cravings, 10),
        (Symptom::Insomnia, 11),
        (Symptom::Dizziness, 12),
    ]);
    pinned(&[
        (DayState::Usual, 1),
        (DayState::Period, 2),
        (DayState::PeriodExpected, 3),
    ]);
    pinned(&[
        (CycleRules::V1, 1),
        (CycleRules::V2, 2),
        (CycleRules::V3, 3),
    ]);
    assert_eq!(CycleRules::default(), CycleRules::V3);
}

#[test]
fn the_spread_is_rounded_once_from_exact_values() {
    // Lengths 26, 28, 31, 33: median 29.5, deviations 3.5, 1.5, 1.5, 3.5,
    // MAD 2.5, 1.5 × 2.5 = 3.75 → 4 days.
    let days = starts(&[26, 28, 31, 33]);
    let last = *days.last().unwrap();
    let today = last.checked_add(10.days()).unwrap();
    let v2 = forecast(CycleRules::V2.outlook(&tracking(), &[], &periods(&days), today));
    assert_eq!((v2.spread_days, v2.rules), (4, CycleRules::V2));
    // v1 rounded the median to 30 and the MAD to 3 first: 5 days.
    let v1 = forecast(CycleRules::V1.outlook(&tracking(), &[], &periods(&days), today));
    assert_eq!((v1.spread_days, v1.rules), (5, CycleRules::V1));
    assert_eq!(v1.median_days, v2.median_days);
}

#[test]
fn check_in_signals_set_the_capacity() {
    let day = date(2026, 12, 1);
    let model = AvailabilityModel::V1;
    assert_eq!(model.assess(day, None, None).capacity, Capacity::Usual);
    let mut check = DailyCheckIn::new(day);
    check.energy = Some(Score::new(4).unwrap());
    check.sleep = Some(Duration::from_secs(8 * 3600));
    assert_eq!(
        model.assess(day, Some(&check), None).capacity,
        Capacity::Usual
    );
    check.stress = Some(Score::new(4).unwrap());
    let one = model.assess(day, Some(&check), None);
    assert_eq!(one.capacity, Capacity::Reduced);
    assert_eq!(one.reasons, [CapacityReason::HighStress]);
    check.sleep = Some(Duration::from_secs(5 * 3600));
    check.sleep_quality = Some(Score::new(2).unwrap());
    let three = model.assess(day, Some(&check), None);
    assert_eq!(three.capacity, Capacity::Low);
    // One severe signal is enough.
    let mut severe = DailyCheckIn::new(day);
    severe.soreness = Some(Score::MAX);
    assert_eq!(
        model.assess(day, Some(&severe), None).capacity,
        Capacity::Low
    );
    // Cycle symptoms add their own capacity and reason.
    let cycle = model.assess(day, None, Some(Capacity::Reduced));
    assert_eq!(cycle.capacity, Capacity::Reduced);
    assert_eq!(cycle.reasons, [CapacityReason::CycleSymptoms]);
    assert_eq!(capacity_days(&[three.clone(), three, one]), (1, 0));
}

#[test]
fn check_ins_are_validated() {
    let mut check = DailyCheckIn::new(date(2026, 12, 1));
    assert!(check.is_empty());
    check.sleep = Some(Duration::from_secs(25 * 3600));
    assert_eq!(check.validate(), Err(CheckInError::Sleep));
    check.sleep = None;
    check.note = Some("x".repeat(501));
    assert_eq!(check.validate(), Err(CheckInError::Note));
    assert!(Score::new(0).is_none() && Score::new(6).is_none());
}

fn tracking() -> CycleSettings {
    CycleSettings {
        tracking: Some(Toggle::On),
        ..CycleSettings::default()
    }
}

fn periods(starts: &[Date]) -> Vec<Period> {
    starts
        .iter()
        .map(|&start| Period {
            end: Some(start.checked_add(4.days()).unwrap()),
            ..Period::starting(start)
        })
        .collect()
}

/// Starts `lengths` apart from 2026-01-05.
fn starts(lengths: &[i64]) -> Vec<Date> {
    let mut day = date(2026, 1, 5);
    let mut out = vec![day];
    for &length in lengths {
        day = day.checked_add(length.days()).unwrap();
        out.push(day);
    }
    out
}

fn forecast(outlook: Outlook) -> myos_core::cycle::Forecast {
    match outlook {
        Outlook::Forecast(forecast) => forecast,
        Outlook::None(reason) => panic!("no forecast: {reason:?}"),
    }
}

#[test]
fn forecast_is_a_window_around_the_median() {
    let rules = CycleRules::V1;
    let days = starts(&[28, 30, 29, 28, 31, 29]);
    let last = *days.last().unwrap();
    let today = last.checked_add(10.days()).unwrap();
    let result = forecast(rules.outlook(&tracking(), &[], &periods(&days), today));
    assert_eq!(result.cycles, 6);
    assert_eq!(result.median_days, 29);
    // Deviations 0,0,1,1,1,2 → MAD 1 → spread 2 (the minimum).
    assert_eq!(result.spread_days, 2);
    assert_eq!(result.period_days, 5);
    assert_eq!(result.confidence, Confidence::High);
    assert_eq!(result.next_from, last.checked_add(27.days()).unwrap());
    assert_eq!(result.next_to, last.checked_add(31.days()).unwrap());
    assert!(!result.seeded);

    // Two cycles: low confidence and a wider window.
    let few = starts(&[28, 30]);
    let result = forecast(rules.outlook(&tracking(), &[], &periods(&few), today));
    assert_eq!(
        (result.confidence, result.spread_days),
        (Confidence::Low, 4)
    );

    // Gaps outside 15..=90 days are not cycles (missed logs, spotting).
    let gappy = starts(&[28, 120, 29, 10, 30]);
    let result = forecast(rules.outlook(&tracking(), &[], &periods(&gappy), date(2026, 12, 1)));
    assert_eq!(result.cycles, 3);
}

#[test]
fn no_forecast_outside_a_natural_tracked_cycle() {
    let rules = CycleRules::V1;
    let today = date(2026, 6, 1);
    let logged = periods(&starts(&[28, 28, 28]));
    assert_eq!(
        rules.outlook(&CycleSettings::default(), &[], &logged, today),
        Outlook::None(NoForecast::NotTracking)
    );
    assert_eq!(
        rules.outlook(&tracking(), &[], &[], today),
        Outlook::None(NoForecast::NotEnoughData)
    );
    let context = |contraception, life_stage, regularity| CycleContext {
        from: date(2025, 1, 1),
        contraception,
        regularity,
        life_stage,
    };
    for (ctx, reason) in [
        (
            context(Some(Contraception::CombinedPill), None, None),
            NoForecast::HormonalContraception,
        ),
        (
            context(None, Some(LifeStage::Pregnant), None),
            NoForecast::LifeStage,
        ),
        (
            context(None, Some(LifeStage::Menopause), None),
            NoForecast::NoCycles,
        ),
        (
            context(None, None, Some(Regularity::Absent)),
            NoForecast::NoCycles,
        ),
    ] {
        assert_eq!(
            rules.outlook(&tracking(), &[ctx], &logged, today),
            Outlook::None(reason)
        );
    }
    // A copper IUD is not hormonal.
    let copper = context(Some(Contraception::CopperIud), None, None);
    assert!(matches!(
        rules.outlook(&tracking(), &[copper], &logged, today),
        Outlook::Forecast(_)
    ));
}

#[test]
fn declared_length_seeds_a_low_confidence_forecast() {
    let settings = CycleSettings {
        typical_cycle_days: Some(32),
        typical_period_days: Some(6),
        ..tracking()
    };
    let one = vec![Period::starting(date(2026, 3, 1))];
    let result = forecast(CycleRules::V1.outlook(&settings, &[], &one, date(2026, 3, 10)));
    assert!(result.seeded);
    assert_eq!(result.cycles, 0);
    assert_eq!((result.median_days, result.spread_days), (32, 4));
    assert_eq!(result.period_days, 6);
    assert_eq!(result.confidence, Confidence::Low);
}

#[test]
fn cycles_under_another_context_are_not_compared() {
    let days = starts(&[28, 28, 40, 40, 40]);
    // The pill was stopped on the third start: earlier cycles do not mix.
    let contexts = [
        CycleContext {
            from: date(2025, 1, 1),
            contraception: Some(Contraception::CombinedPill),
            regularity: None,
            life_stage: None,
        },
        CycleContext {
            from: days[2],
            contraception: Some(Contraception::NonHormonal),
            regularity: None,
            life_stage: None,
        },
    ];
    let result = forecast(CycleRules::V1.outlook(
        &tracking(),
        &contexts,
        &periods(&days),
        date(2026, 12, 1),
    ));
    assert_eq!((result.cycles, result.median_days), (3, 40));
}

#[test]
fn days_read_as_period_expected_or_late() {
    let rules = CycleRules::V1;
    let days = starts(&[28, 28, 28, 28]);
    let logged = periods(&days);
    let last = *days.last().unwrap();
    let outlook = rules.outlook(&tracking(), &[], &logged, last);
    let at = |offset: i64| last.checked_add(offset.days()).unwrap();
    let place = rules.day_in_cycle(&logged, &outlook, at(2));
    assert_eq!((place.state, place.cycle_day), (DayState::Period, Some(3)));
    assert_eq!(
        rules.day_in_cycle(&logged, &outlook, at(10)).state,
        DayState::Usual
    );
    assert_eq!(
        rules.day_in_cycle(&logged, &outlook, at(27)).state,
        DayState::PeriodExpected
    );
    let late = rules.day_in_cycle(&logged, &outlook, at(35));
    assert_eq!((late.state, late.late_days), (DayState::Usual, Some(5)));

    // Symptoms lower capacity only when the user asked for it.
    let mut log = CycleDayLog::new(at(1));
    log.pain = Some(Score::new(4).unwrap());
    log.flow = Some(Flow::Heavy);
    let status = rules.status(&tracking(), &logged, &outlook, Some(&log), at(1));
    assert_eq!(status.capacity, Capacity::Usual);
    let adjusting = CycleSettings {
        adjust_training: Some(Toggle::On),
        ..tracking()
    };
    let status = rules.status(&adjusting, &logged, &outlook, Some(&log), at(1));
    assert_eq!(
        (status.state, status.capacity),
        (DayState::Period, Capacity::Low)
    );
    log.pain = Some(Score::new(2).unwrap());
    assert_eq!(log.capacity(rules), Capacity::Reduced, "heavy flow");
}

#[test]
fn settings_and_periods_are_validated() {
    let bad = CycleSettings {
        typical_cycle_days: Some(5),
        ..CycleSettings::default()
    };
    assert!(bad.validate().is_err());
    let mut period = Period::starting(date(2026, 3, 10));
    period.end = Some(date(2026, 3, 9));
    assert!(period.validate().is_err());
    period.end = Some(date(2026, 3, 14));
    assert_eq!(period.days(), Some(5));
    assert!(period.validate().is_ok());
}

fn estimate(outlook: &Outlook) -> FertileWindow {
    match outlook.fertile() {
        FertileOutlook::Estimate(window) => window,
        FertileOutlook::Unavailable(reason) => panic!("no estimate: {reason:?}"),
    }
}

#[test]
fn v3_keeps_the_v2_forecast_and_adds_an_estimated_fertile_window() {
    let days = starts(&[28, 30, 29, 28, 31, 29]);
    let logged = periods(&days);
    let last = *days.last().unwrap();
    let today = last.checked_add(3.days()).unwrap();
    let v2 = CycleRules::V2.outlook(&tracking(), &[], &logged, today);
    let v3 = CycleRules::V3.outlook(&tracking(), &[], &logged, today);
    let (Outlook::Forecast(v2f), Outlook::Forecast(v3f)) = (v2, v3) else {
        panic!("forecasts");
    };
    assert_eq!(
        (v3f.median_days, v3f.spread_days, v3f.next_from, v3f.next_to),
        (v2f.median_days, v2f.spread_days, v2f.next_from, v2f.next_to),
        "the next-period window is unchanged"
    );
    assert_eq!(
        v2.fertile(),
        FertileOutlook::Unavailable(NoFertileWindow::RulesVersion)
    );
    assert_eq!(
        CycleRules::V1
            .outlook(&tracking(), &[], &logged, today)
            .fertile(),
        FertileOutlook::Unavailable(NoFertileWindow::RulesVersion)
    );

    // Median 29, spread 2: ovulation on cycle day 18 (29 − 12 + 1),
    // between days 15 and 21; the window opens five days earlier.
    let window = estimate(&v3);
    let at = |offset: i64| last.checked_add(offset.days()).unwrap();
    assert!(window.estimate);
    assert_eq!(window.explanation, FertileExplanation::CalendarEstimate);
    assert_eq!(
        window.explanation.template_id(),
        "cycle-fertile-estimate-notice"
    );
    assert_eq!(window.rules, CycleRules::V3);
    assert_eq!(window.ovulation_day, at(17));
    assert_eq!(
        (window.ovulation_from, window.ovulation_to),
        (at(13), at(21))
    );
    assert_eq!((window.from, window.to), (at(8), at(21)));
    // High forecast confidence is capped: the calendar alone cannot place
    // ovulation reliably.
    assert_eq!(v3f.confidence, Confidence::High);
    assert_eq!(window.confidence, Confidence::Moderate);

    // The day states professionals see do not change.
    for offset in 0..40 {
        let day = at(offset);
        assert_eq!(
            CycleRules::V3.day_in_cycle(&logged, &v3, day).state,
            CycleRules::V2.day_in_cycle(&logged, &v2, day).state
        );
    }
}

#[test]
fn the_fertile_window_is_not_estimated_when_the_calendar_cannot_place_it() {
    let rules = CycleRules::V3;
    let today = date(2026, 12, 1);
    let regular = periods(&starts(&[28, 28, 28, 28]));
    let context = |contraception, life_stage, regularity| CycleContext {
        from: date(2025, 1, 1),
        contraception,
        regularity,
        life_stage,
    };
    let reason =
        |contexts: &[CycleContext], logged: &[Period], settings: &CycleSettings| match rules
            .outlook(settings, contexts, logged, today)
            .fertile()
        {
            FertileOutlook::Unavailable(reason) => reason,
            FertileOutlook::Estimate(_) => panic!("estimated"),
        };
    assert_eq!(
        reason(&[], &regular, &CycleSettings::default()),
        NoFertileWindow::NotTracking
    );
    assert_eq!(
        reason(&[], &[], &tracking()),
        NoFertileWindow::NotEnoughData
    );
    for (ctx, expected) in [
        (
            context(Some(Contraception::HormonalIud), None, None),
            NoFertileWindow::HormonalContraception,
        ),
        (
            context(None, Some(LifeStage::Pregnant), None),
            NoFertileWindow::PregnancyOrPostpartum,
        ),
        (
            context(None, Some(LifeStage::Postpartum), None),
            NoFertileWindow::PregnancyOrPostpartum,
        ),
        (
            context(None, Some(LifeStage::Breastfeeding), None),
            NoFertileWindow::PregnancyOrPostpartum,
        ),
        (
            context(None, Some(LifeStage::Menopause), None),
            NoFertileWindow::NoCycles,
        ),
        (
            context(None, None, Some(Regularity::Absent)),
            NoFertileWindow::NoCycles,
        ),
        (
            context(None, None, Some(Regularity::Irregular)),
            NoFertileWindow::IrregularCycles,
        ),
        (
            context(None, Some(LifeStage::Perimenopause), None),
            NoFertileWindow::IrregularCycles,
        ),
    ] {
        assert_eq!(reason(&[ctx], &regular, &tracking()), expected, "{ctx:?}");
    }
    // A copper IUD does not stop ovulation.
    let copper = context(Some(Contraception::CopperIud), None, None);
    assert!(matches!(
        rules
            .outlook(&tracking(), &[copper], &regular, today)
            .fertile(),
        FertileOutlook::Estimate(_)
    ));

    // Two cycles, or only a declared length: too few.
    assert_eq!(
        reason(&[], &periods(&starts(&[28, 28])), &tracking()),
        NoFertileWindow::TooFewCycles
    );
    let declared = CycleSettings {
        typical_cycle_days: Some(28),
        ..tracking()
    };
    assert_eq!(
        reason(&[], &[Period::starting(date(2026, 11, 20))], &declared),
        NoFertileWindow::TooFewCycles
    );

    // Shortest and longest cycle 9 days apart: estimated; 10: irregular.
    assert!(matches!(
        rules
            .outlook(&tracking(), &[], &periods(&starts(&[25, 34, 28])), today)
            .fertile(),
        FertileOutlook::Estimate(_)
    ));
    assert_eq!(
        reason(&[], &periods(&starts(&[25, 35, 28])), &tracking()),
        NoFertileWindow::IrregularCycles
    );
}

#[test]
fn a_short_cycle_never_places_the_window_before_its_first_day() {
    let days = starts(&[17, 17, 17, 17]);
    let last = *days.last().unwrap();
    let outlook = CycleRules::V3.outlook(&tracking(), &[], &periods(&days), last);
    let window = estimate(&outlook);
    assert_eq!(window.from, last);
    assert!(window.ovulation_from >= last && window.ovulation_day >= window.ovulation_from);
    assert!(window.to >= window.ovulation_day);
}
