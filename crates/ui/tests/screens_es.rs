//! Screens in Spanish: the interface language is process-wide, so the
//! Spanish renders live in a test binary of their own. Phone width, both
//! appearances and 200 % text; with `MYOS_UI_SNAPSHOT=<dir>` each render is
//! written as `<screen>-es-<theme>-compact[-200].png`.

mod support;

use myos_app::settings::OnboardingStep;
use myos_core::profile::{Goal, GoalPeriod, Level, Preferences, Theme};
use myos_ui::nav::{Nav, Route, Sheet, Tab};
use support::{CatalogFile, Harness, Seed, exercise, start_in};

fn set_theme(harness: &Harness, theme: Theme) {
    let settings = harness.core.settings();
    let mut preferences = settings
        .view()
        .data()
        .map_or_else(Preferences::default, |view| view.preferences.clone());
    preferences.theme = theme;
    let _ = settings.set_preferences(&preferences);
}

/// Draw `nav` at phone width in both appearances and at 200 % text, and
/// return every text shown.
fn draw(harness: &Harness, name: &str, nav: &Nav) -> Vec<String> {
    let mut shown = Vec::new();
    for (theme, theme_name, scale) in [
        (Theme::Dark, "dark", 1.),
        (Theme::Light, "light", 1.),
        (Theme::Dark, "dark", 2.),
    ] {
        set_theme(harness, theme);
        let mut environment = support::phone(scale);
        environment.reduced_motion = true;
        let mut test = support::window(harness, nav.clone(), environment, (390., 844.));
        shown.extend(test.find_many(|node, _| node.text()));
        let png = test.render();
        assert!(!png.is_empty(), "{name} renders");
        if let Some(dir) = support::snapshot_dir() {
            std::fs::create_dir_all(&dir).expect("snapshot dir");
            let suffix = if scale > 1. { "-200" } else { "" };
            std::fs::write(
                dir.join(format!("{name}-es-{theme_name}-compact{suffix}.png")),
                png.as_bytes(),
            )
            .expect("snapshot");
        }
    }
    shown
}

#[test]
fn technique_in_spanish() {
    support::interface_language("es");
    let harness = start_in(
        "technique-es",
        Seed::Live,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );

    let mut how = Nav::default();
    how.select(Tab::Progress);
    how.push(Route::Exercise(exercise(support::RDL)));
    let shown = draw(&harness, "exercise-how-steps", &how);
    for text in [
        "Cómo se hace",
        "Músculos",
        "Tu historial",
        "Peso muerto rumano",
    ] {
        assert!(shown.iter().any(|shown| shown == text), "{text} on R4");
    }
    assert!(
        shown
            .iter()
            .any(|text| text.starts_with("Lleva la cadera atrás")),
        "the Spanish steps"
    );

    let mut english_only = Nav::default();
    english_only.select(Tab::Progress);
    english_only.push(Route::Exercise(exercise(support::BENCH)));
    let shown = draw(&harness, "exercise-how-in-english", &english_only);
    assert!(
        shown
            .iter()
            .any(|text| text == "Por ahora estos pasos están solo en inglés."),
        "the note over English steps"
    );

    let mut sheet = Nav::default();
    sheet.push(Route::Live);
    sheet.open(Sheet::Technique(exercise(support::ROW)));
    let shown = draw(&harness, "technique-sheet", &sheet);
    for text in [
        "Remo con mancuerna",
        "PASOS",
        "Tu última vez",
        "Cambiar",
        "Ver ficha",
    ] {
        assert!(shown.iter().any(|shown| shown == text), "{text} on R7");
    }
}

#[test]
fn goal_in_spanish() {
    support::interface_language("es");
    let harness = start_in(
        "goal-es",
        Seed::Fresh,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let settings = harness.core.settings();
    settings
        .pass_step(OnboardingStep::Welcome)
        .expect("welcome passed");
    settings
        .set_goal(GoalPeriod {
            from: support::today(),
            goal: Goal::Recomposition,
            level: Level::Beginner,
        })
        .expect("goal saved");
    let shown = draw(&harness, "onboarding-goal-recomposition", &Nav::default());
    for text in [
        "¿Qué buscas?",
        "Ganar músculo",
        "Perder grasa",
        "Recomposición",
        "Perder grasa y ganar músculo",
        "Rendimiento",
        "Salud general",
    ] {
        assert!(shown.iter().any(|shown| shown == text), "{text} on O2");
    }
    assert!(
        shown
            .iter()
            .any(|text| text.starts_with("Las mismas series que para ganar músculo")),
        "the recomposition guidance"
    );
}

#[test]
fn starter_in_spanish() {
    support::interface_language("es");
    let harness = start_in(
        "starter-es",
        Seed::FirstDay,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let shown = draw(&harness, "today-first-day", &Nav::default());
    for text in [
        "PARA EMPEZAR",
        "Cuerpo completo · intermedio",
        "Armada con tu objetivo y tu equipo.",
        "Empezar primera sesión",
    ] {
        assert!(shown.iter().any(|shown| shown == text), "{text} on E1");
    }
    let mut sheet = Nav::default();
    sheet.open(Sheet::Starter);
    let shown = draw(&harness, "starter-sheet-offer", &sheet);
    for text in ["Rutina para empezar", "Crear rutina"] {
        assert!(
            shown.iter().any(|shown| shown == text),
            "{text} on the preview"
        );
    }
}

#[test]
fn routines_in_spanish() {
    support::interface_language("es");
    let harness = start_in(
        "routines-es",
        Seed::RoutineLive,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let mut list = Nav::default();
    list.open_routines();
    let shown = draw(&harness, "routines-list", &list);
    assert!(shown.iter().any(|text| text == "Hoy toca C"), "{shown:?}");
    let own = harness
        .core
        .training()
        .routine_list()
        .data()
        .and_then(|view| {
            view.cards
                .iter()
                .find(|card| card.origin == myos_app::training::RoutineOrigin::Own)
                .map(|card| (card.id, card.name.clone()))
        })
        .expect("own routine");
    let content = harness
        .core
        .training()
        .routine(own.0)
        .data()
        .cloned()
        .expect("routine")
        .routine
        .content;
    let mut draft = myos_ui::nav::EditorDraft::new(Some(own.0), own.1, content);
    draft.day = 1;
    let mut editor = list.clone();
    editor.edit(draft);
    let shown = draw(&harness, "routine-editor", &editor);
    assert!(shown.iter().any(|text| text == "Superserie"));
    let mut item = editor.clone();
    item.open(Sheet::RoutineItem(
        support::own_routine().days[1].blocks[1].items[0].id,
    ));
    let shown = draw(&harness, "routine-editor-item", &item);
    assert!(
        shown
            .iter()
            .any(|text| text == "Superserie con el siguiente" || text == "Separar la superserie")
    );
    let mut actions = list.clone();
    actions.open(Sheet::RoutineActions(own.0));
    draw(&harness, "routines-actions", &actions);
    let mut share = list;
    share.push(Route::RoutineShare(own.0));
    let shown = draw(&harness, "routine-share-signed-out", &share);
    assert!(
        shown
            .iter()
            .any(|text| text == "Inicia sesión para compartir")
    );
    let shown = draw(&harness, "live-routine-day", &{
        let mut nav = Nav::default();
        nav.select(Tab::Today);
        nav.push(Route::Live);
        nav
    });
    assert!(
        shown
            .iter()
            .any(|text| text.starts_with("Haz 4 series de 6 a 8 repeticiones."))
    );
}

#[test]
fn plan_in_spanish() {
    use myos_core::plan::{
        CalibrationProtocol, Event, EventKind, EventPriority, Multiplier, Phase, PhaseKind,
    };
    support::interface_language("es");
    let phase = |kind, from: jiff::civil::Date, to: jiff::civil::Date| Phase {
        starts_on: from,
        ends_on: to,
        kind,
        volume: Multiplier::NEUTRAL,
        intensity: Multiplier::NEUTRAL,
    };
    let date = jiff::civil::date;
    let harness = start_in(
        "plan-es",
        Seed::Trained,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let plan = harness.core.plan();
    for (kind, from, to) in [
        (
            PhaseKind::Calibration,
            date(2026, 10, 21),
            date(2026, 11, 3),
        ),
        (
            PhaseKind::Accumulation,
            date(2026, 11, 4),
            date(2026, 12, 1),
        ),
        (PhaseKind::Deload, date(2026, 12, 2), date(2026, 12, 8)),
        (
            PhaseKind::Intensification,
            date(2026, 12, 9),
            date(2027, 1, 12),
        ),
        (PhaseKind::Taper, date(2027, 1, 13), date(2027, 1, 20)),
    ] {
        plan.add_phase(phase(kind, from, to)).expect("phase");
    }
    let fight = plan
        .save_event(
            None,
            &Event {
                on: date(2027, 1, 20),
                ends_on: None,
                kind: EventKind::Fight,
                priority: EventPriority::High,
                name: "Pelea amateur".into(),
            },
            &[],
        )
        .expect("event");
    let mut at_plan = Nav::default();
    at_plan.open_plan();
    let shown = draw(&harness, "plan", &at_plan);
    for text in [
        "Mi plan",
        "AHORA",
        "Acumulación · semana 3 de 4",
        "Descarga",
        "Puesta a punto",
    ] {
        assert!(shown.iter().any(|shown| shown == text), "{text} on P1");
    }
    let mut event = at_plan.clone();
    event.push(Route::Event(Some(fight)));
    let shown = draw(&harness, "event-edit", &event);
    assert!(
        shown.iter().any(|text| text == "Principal"),
        "priority on P2"
    );
    let fresh = start_in(
        "plan-es-new",
        Seed::Trained,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let mut new = Nav::default();
    new.open_plan();
    new.push(Route::Event(None));
    let shown = draw(&fresh, "event-new", &new);
    assert!(
        shown
            .iter()
            .any(|text| text == "Puesta a punto las últimas 2 semanas"),
        "the proposal on P2"
    );
    let mut why = at_plan.clone();
    why.open(Sheet::TaperWhy);
    draw(&harness, "plan-taper-why", &why);

    let calibrating = start_in(
        "plan-es-calibration",
        Seed::Routines,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    calibrating
        .core
        .plan()
        .add_phase(phase(
            PhaseKind::Calibration,
            date(2026, 11, 16),
            date(2026, 11, 29),
        ))
        .expect("phase");
    let shown = draw(&calibrating, "today-calibration", &Nav::default());
    assert!(
        shown
            .iter()
            .any(|text| text == "Estamos conociendo tu cuerpo")
    );
    calibrating
        .core
        .plan()
        .record_attempt(
            exercise(support::BENCH),
            CalibrationProtocol::WorkingLoad,
            myos_core::calibration::Attempt {
                load: myos_core::units::Mass::from_kg(60.0),
                reps: 10,
                rir: myos_core::session::Rir::new(2).expect("rir"),
            },
        )
        .expect("attempt");
    let mut test = Nav::default();
    test.push(Route::Calibration(exercise(support::BENCH)));
    let shown = draw(&calibrating, "calibration-test", &test);
    assert!(
        shown
            .iter()
            .any(|text| text == "¿Cuántas más podrías haber hecho?")
    );

    let deload = start_in(
        "plan-es-deload",
        Seed::Routines,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    deload
        .core
        .plan()
        .add_phase(phase(
            PhaseKind::Deload,
            date(2026, 11, 16),
            date(2026, 11, 22),
        ))
        .expect("phase");
    let shown = draw(&deload, "today-deload", &Nav::default());
    assert!(shown.iter().any(|text| text == "Tirón · versión descarga"));
    let mut check_in = Nav::default();
    check_in.open(Sheet::CheckIn(support::today()));
    draw(&deload, "check-in-sheet", &check_in);

    let professional = start_in(
        "plan-es-pro",
        Seed::Professional,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let shown = draw(&professional, "today-professional", &Nav::default());
    assert!(shown.iter().any(|text| text == "Martina"));
    assert!(shown.iter().any(|text| text == "Empezar Día A · Empuje"));
}

#[test]
fn diet_in_spanish() {
    support::interface_language("es");
    let harness = start_in(
        "diet-es",
        Seed::Diet,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let mut diet = Nav::default();
    diet.open_diet();
    let shown = draw(&harness, "diet-day", &diet);
    for text in [
        "Alimentación",
        "Plan de Ana López · nutricionista",
        "Lo comí",
        "Merienda",
    ] {
        assert!(
            shown.iter().any(|shown| shown == text),
            "{text:?} in {shown:?}"
        );
    }
    let mut quick = diet.clone();
    let mut draft =
        myos_ui::nav::MealDraft::new(support::today(), 17 * 60, myos_ui::nav::MealMode::Quick);
    draft.protein = Some(myos_core::diet::ProteinLevel::High);
    quick.log_meal(draft);
    let shown = draw(&harness, "meal-quick", &quick);
    for text in [
        "¿Cuánto comiste?",
        "Liviano",
        "Normal",
        "Abundante",
        "Mucha",
        "Listo",
    ] {
        assert!(
            shown.iter().any(|shown| shown == text),
            "{text:?} in {shown:?}"
        );
    }
    let mut detailed = diet.clone();
    let mut draft =
        myos_ui::nav::MealDraft::new(support::today(), 17 * 60, myos_ui::nav::MealMode::Detailed);
    for food in [support::EGG, support::TOAST] {
        let choice = harness
            .core
            .diet()
            .choice(&support::food(food))
            .expect("read")
            .expect("food");
        draft.add(choice);
    }
    draft.selected = Some(0);
    detailed.log_meal(draft);
    let shown = draw(&harness, "meal-detailed", &detailed);
    assert!(
        shown.iter().any(|shown| shown == "Huevo entero"),
        "{shown:?}"
    );
    let mut barcode = detailed.clone();
    barcode.open(Sheet::Barcode);
    draw(&harness, "barcode-sheet", &barcode);
    let mut plan = diet.clone();
    plan.push(Route::NutritionPlan);
    let shown = draw(&harness, "nutrition-plan", &plan);
    assert!(
        shown.iter().any(|shown| shown == "Plan nutricional"),
        "{shown:?}"
    );
    let mut projection = diet.clone();
    projection.push(Route::Projection);
    let shown = draw(&harness, "projection", &projection);
    assert!(
        shown.iter().any(|shown| shown == "SI SIGUES ASÍ"),
        "{shown:?}"
    );
    let mut me = Nav::default();
    me.select(Tab::Me);
    let shown = draw(&harness, "me", &me);
    assert!(
        shown.iter().any(|shown| shown == "DIETA DE HOY"),
        "{shown:?}"
    );
    let first = start_in(
        "diet-es-first",
        Seed::FirstDay,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let shown = draw(&first, "me-empty", &me);
    assert!(
        shown.iter().any(|shown| shown == "Sin comidas registradas"),
        "{shown:?}"
    );
    let mut weigh = me.clone();
    weigh.open(Sheet::WeighIn);
    draw(&first, "weigh-in", &weigh);
    let mut register = Nav::default();
    register.open(Sheet::Register);
    let shown = draw(&first, "register", &register);
    assert!(
        shown.iter().any(|shown| shown == "Peso y medidas"),
        "{shown:?}"
    );
}

#[test]
fn settings_in_spanish() {
    use myos_ui::nav::Section;
    support::interface_language("es");
    let harness = start_in(
        "settings-es",
        Seed::Trained,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    harness
        .core
        .reminders()
        .add(&myos_core::reminder::Reminder {
            kind: myos_core::reminder::ReminderKind::Workout,
            schedule: myos_core::reminder::Schedule::Weekly {
                days: vec![
                    jiff::civil::Weekday::Tuesday,
                    jiff::civil::Weekday::Thursday,
                    jiff::civil::Weekday::Saturday,
                ],
                at: jiff::civil::time(18, 30, 0, 0),
            },
            enabled: true,
        })
        .expect("reminder");
    let at = |section: Option<Section>| {
        let mut nav = Nav::default();
        nav.open_settings(section);
        nav
    };
    let index = draw(&harness, "settings-index", &at(None));
    for text in ["Ajustes", "Apariencia", "Unidades", "Borrar cuenta y datos"] {
        assert!(index.iter().any(|shown| shown == text), "{text} on M9");
    }
    let units = draw(&harness, "settings-units", &at(Some(Section::Units)));
    assert!(units.iter().any(|shown| shown == "Natación"), "A2");
    let reminders = draw(
        &harness,
        "settings-notifications",
        &at(Some(Section::Notifications)),
    );
    assert!(
        reminders
            .iter()
            .any(|shown| shown == "Recordatorio de entreno"),
        "A3"
    );
    for section in [
        Section::Appearance,
        Section::Goal,
        Section::Equipment,
        Section::Ranges,
        Section::Health,
        Section::Professionals,
        Section::Export,
        Section::DeleteAccount,
        Section::Account,
        Section::About,
    ] {
        let name = format!("settings-{section:?}").to_lowercase();
        draw(&harness, &name, &at(Some(section)));
    }
    let mut code = at(Some(Section::Professionals));
    code.open(Sheet::Code);
    let shown = draw(&harness, "settings-code", &code);
    assert!(
        shown.iter().any(|text| text == "Tengo un código"),
        "the code sheet"
    );
}

#[test]
fn wellbeing_in_spanish() {
    use myos_core::cycle::{CycleSettings, Period, Toggle};
    use myos_core::profile::{Profile, Sex};
    use myos_core::wellbeing::{DailyCheckIn, Score};
    support::interface_language("es");
    let harness = start_in(
        "wellbeing-es",
        Seed::Trained,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let today = support::today();
    let mut sheet = Nav::default();
    sheet.open(Sheet::CheckIn(today));
    let shown = draw(&harness, "check-in-sheet", &sheet);
    for text in [
        "¿Cómo amaneciste hoy?",
        "Energía",
        "Cómo dormiste",
        "Ánimo",
        "Estrés",
        "Dolor muscular",
    ] {
        assert!(
            shown.iter().any(|shown| shown == text),
            "{text} on the check-in"
        );
    }
    harness
        .core
        .wellbeing()
        .save_check_in(&DailyCheckIn {
            energy: Score::new(2),
            stress: Score::new(4),
            ..DailyCheckIn::new(today)
        })
        .expect("check-in");
    let shown = draw(&harness, "today-check-in", &Nav::default());
    assert!(shown.iter().any(|text| text == "Día más liviano"));
    let mut history = Nav::default();
    history.push(Route::CheckIns);
    draw(&harness, "check-in-history", &history);

    harness
        .core
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1994),
            sex: Some(Sex::Female),
            ..Profile::default()
        })
        .expect("profile");
    let wellbeing = harness.core.wellbeing();
    wellbeing
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            ..CycleSettings::default()
        })
        .expect("tracking");
    for start in [100_i64, 72, 43, 15] {
        let first = today
            .checked_sub(jiff::Span::new().days(start))
            .expect("start");
        wellbeing
            .record_period(&Period {
                end: first.checked_add(jiff::Span::new().days(4)).ok(),
                ..Period::starting(first)
            })
            .expect("period");
    }
    let mut cycle = Nav::default();
    cycle.select(Tab::Me);
    cycle.push(Route::Cycle);
    let shown = draw(&harness, "cycle", &cycle);
    for text in [
        "VENTANA FÉRTIL ESTIMADA",
        "Estimación",
        "Es una estimación, no un método anticonceptivo: no la uses para evitar ni para buscar un embarazo.",
    ] {
        assert!(
            shown.iter().any(|shown| shown == text),
            "{text} on the cycle"
        );
    }
    let mut day = cycle.clone();
    day.open(Sheet::CycleDay(today));
    draw(&harness, "cycle-day", &day);
    let mut period = cycle.clone();
    period.open(Sheet::Period(None));
    draw(&harness, "cycle-period", &period);
    let mut context = cycle;
    context.open(Sheet::CycleContext);
    draw(&harness, "cycle-context", &context);
}

#[test]
fn suggestions_in_spanish() {
    support::interface_language("es");
    let harness = start_in(
        "suggestions-es",
        Seed::Suggestions,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let open: Vec<_> = harness
        .core
        .insights()
        .suggestions()
        .data()
        .map(|cards| cards.iter().map(|card| card.id).collect())
        .unwrap_or_default();
    let mut missing = Nav::default();
    missing.select(Tab::Map);
    missing.push(Route::Missing);
    let shown = draw(&harness, "missing-open", &missing);
    for text in [
        "Lo hago",
        "Más tarde",
        "Ahora no",
        "No aplica",
        "Respondidas",
    ] {
        assert!(shown.iter().any(|shown| shown == text), "{text} on M6");
    }
    let mut snooze = missing.clone();
    snooze.open(Sheet::Snooze(open[0]));
    draw(&harness, "suggestion-snooze", &snooze);
    let mut reason = missing.clone();
    reason.open(Sheet::NotApplicable(open[0]));
    draw(&harness, "suggestion-not-applicable", &reason);
    let shown = draw(&harness, "today-suggestions", &Nav::default());
    assert!(
        shown.iter().any(|text| text.starts_with("Ver las ")),
        "Hoy links to every suggestion"
    );
}

/// Bounds, in px, of the pixels of the `top..bottom` rows of `png` that
/// differ from the color at `(1, top)` by more than a third of the channel
/// range.
fn ink_columns(png: freya::engine::prelude::SkData, top: f32, bottom: f32) -> Option<(f32, f32)> {
    use freya::engine::prelude::{AlphaType, ColorType, ImageInfo, SkImage, raster_n32_premul};
    let image = SkImage::from_encoded(png).expect("the runner encodes a valid PNG");
    let (width, height) = (image.width(), image.height());
    let mut surface = raster_n32_premul((width, height)).expect("a raster surface");
    surface.canvas().draw_image(&image, (0, 0), None);
    let info = ImageInfo::new(
        (width, height),
        ColorType::RGBA8888,
        AlphaType::Unpremul,
        None,
    );
    let width = usize::try_from(width).expect("positive width");
    let height = usize::try_from(height).expect("positive height");
    let mut data = vec![0_u8; width * height * 4];
    assert!(
        surface.read_pixels(&info, &mut data, width * 4, (0, 0)),
        "pixels are readable"
    );
    let row = |y: f32| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "frame rows are small and positive"
        )]
        let y = y.max(0.).round() as usize;
        y.min(height)
    };
    let (top, bottom) = (row(top), row(bottom));
    let pixel = |x: usize, y: usize| &data[(y * width + x) * 4..(y * width + x) * 4 + 3];
    let background = pixel(1, top).to_vec();
    let mut bounds: Option<(usize, usize)> = None;
    for y in top..bottom {
        for x in 0..width {
            let differs = pixel(x, y)
                .iter()
                .zip(&background)
                .any(|(a, b)| a.abs_diff(*b) > 85);
            if differs {
                bounds = Some(bounds.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
            }
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "frame columns are small")]
    bounds.map(|(a, b)| (a as f32, (b + 1) as f32))
}

/// The welcome screen centers its title, body and notes on a phone as wide
/// as a 1080 px screen at 2.75: their ink sits in the middle of the screen.
#[test]
fn welcome_texts_are_centered_on_a_phone() {
    support::interface_language("es");
    let harness = start_in(
        "welcome-centered-es",
        Seed::Fresh,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    let width = 1080. / 2.75;
    let mut environment = support::phone(1.);
    environment.reduced_motion = true;
    let mut test = support::window(&harness, Nav::default(), environment, (width, 1100.));
    let png = test.render();
    for text in [
        "Mira qué músculos estás trabajando.",
        "Registra fuerza, cardio, calistenia y natación. Myos te muestra el impacto en cada \
         músculo y qué te falta.",
        "Funciona sin cuenta y sin conexión.",
        "Myos da estimaciones, no consejo médico.",
    ] {
        let area = test
            .query(&freya_testing::find::text(text))
            .get()
            .layout()
            .area;
        let (left, right) = ink_columns(png.clone(), area.min_y(), area.max_y())
            .unwrap_or_else(|| panic!("{text} draws ink"));
        let offset = f32::midpoint(left, right) - width / 2.;
        assert!(
            offset.abs() <= 3.,
            "{text} is {offset} px off the middle of the screen (+ is right)"
        );
    }
}
