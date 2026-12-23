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
            .any(|text| text.starts_with("Objetivo: 4 × 6–8"))
    );
}
