//! Every screen in each of its states, in both appearances, at the three
//! width classes, and the phone at 200 % text, rendered headless over a real
//! database. Nothing may panic, no message id may show untranslated, and
//! with `MYOS_UI_SNAPSHOT=<dir>` each render is written as
//! `<screen>-<state>-<theme>-<width>.png` for a look against the Penpot
//! boards.

mod support;

use freya_testing::TestingRunner;
use myos_app::settings::OnboardingStep;
use myos_app::training::LibraryFilter;
use myos_core::muscle::Muscle;
use myos_core::profile::{Goal, GoalPeriod, Level, Preferences, Theme};
use myos_ui::nav::{LibraryPurpose, Nav, Route, Sheet, Tab};
use support::{CatalogFile, Harness, Seed, exercise, start, start_in, today};

/// The widths a screen is drawn at.
const SIZES: [(&str, (f32, f32)); 3] = [
    ("compact", (390., 844.)),
    ("medium", (820., 1180.)),
    ("expanded", (1440., 900.)),
];

fn set_theme(harness: &Harness, theme: Theme) {
    let settings = harness.core.settings();
    let mut preferences = settings
        .view()
        .data()
        .map_or_else(Preferences::default, |view| view.preferences.clone());
    preferences.theme = theme;
    // A database that cannot open keeps the default (dark first) theme.
    let _ = settings.set_preferences(&preferences);
}

/// Whether `text` looks like a message id that was never translated.
fn untranslated(text: &str) -> bool {
    let mut parts = text.split('-');
    let first = parts.next().unwrap_or_default();
    !first.is_empty()
        && parts.next().is_some()
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && first.chars().all(|c| c.is_ascii_lowercase())
}

fn check(test: &mut TestingRunner, name: &str) {
    let texts = test.find_many(|node, _| node.text());
    for text in &texts {
        assert!(!untranslated(text), "{name}: untranslated message {text:?}");
    }
    let png = test.render();
    assert!(!png.is_empty(), "{name} renders");
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), png.as_bytes()).expect("snapshot");
    }
}

/// Draw `nav` over `harness` in both themes and every width, and the phone
/// at 200 % text.
fn draw(harness: &Harness, name: &str, nav: &Nav) {
    draw_with(harness, name, nav, false);
}

/// [`draw`] with reduced motion: a sheet is drawn at rest instead of
/// rising.
fn draw_settled(harness: &Harness, name: &str, nav: &Nav) {
    draw_with(harness, name, nav, true);
}

fn draw_with(harness: &Harness, name: &str, nav: &Nav, settled: bool) {
    let calm = |mut environment: myos_uikit::Environment| {
        environment.reduced_motion = settled;
        environment
    };
    for theme in [Theme::Dark, Theme::Light] {
        set_theme(harness, theme);
        let theme_name = if theme == Theme::Dark {
            "dark"
        } else {
            "light"
        };
        for (width, size) in SIZES {
            let environment = calm(if width == "expanded" {
                support::desktop()
            } else {
                support::phone(1.)
            });
            let mut test = support::window(harness, nav.clone(), environment, size);
            check(&mut test, &format!("{name}-{theme_name}-{width}"));
        }
    }
    set_theme(harness, Theme::Dark);
    let mut test = support::window(harness, nav.clone(), calm(support::phone(2.)), (390., 844.));
    check(&mut test, &format!("{name}-dark-compact-200"));
}

fn at(tab: Tab, routes: &[Route]) -> Nav {
    let mut nav = Nav::default();
    nav.select(tab);
    for route in routes {
        nav.push(route.clone());
    }
    nav
}

fn with_sheet(tab: Tab, sheet: Sheet) -> Nav {
    let mut nav = at(tab, &[]);
    nav.open(sheet);
    nav
}

#[test]
fn onboarding_every_step() {
    let harness = start("onboarding", Seed::Fresh, Theme::Dark);
    let settings = harness.core.settings();
    for step in OnboardingStep::ALL {
        let name = format!("onboarding-{step:?}").to_lowercase();
        draw(&harness, &name, &Nav::default());
        settings.pass_step(step).expect("step passed");
    }
}

#[test]
fn onboarding_goal_recomposition() {
    let harness = start("onboarding-recomposition", Seed::Fresh, Theme::Dark);
    let settings = harness.core.settings();
    settings
        .pass_step(OnboardingStep::Welcome)
        .expect("welcome passed");
    settings
        .set_goal(GoalPeriod {
            from: today(),
            goal: Goal::Recomposition,
            level: Level::Beginner,
        })
        .expect("goal saved");
    draw(&harness, "onboarding-goal-recomposition", &Nav::default());
}

#[test]
fn starter_routine() {
    let offered = start("starter", Seed::FirstDay, Theme::Dark);
    draw_settled(
        &offered,
        "starter-sheet-offer",
        &with_sheet(Tab::Today, Sheet::Starter),
    );
    let starter = offered.core.training().starter();
    let Some(myos_app::training::StarterView::Offer(offer)) = starter.data() else {
        panic!("a starter routine is offered: {starter:?}");
    };
    let plan = offer.plan.clone();
    offered
        .core
        .training()
        .create_starter("Starter", &|day| {
            myos_ui::screens::starter::day_name(&plan, day)
        })
        .expect("saved");
    draw(&offered, "today-first-day-starter-created", &Nav::default());
    draw_settled(
        &offered,
        "starter-sheet-created",
        &with_sheet(Tab::Today, Sheet::Starter),
    );

    // Nothing in the catalog fits an empty equipment profile.
    let empty = start("starter-nothing", Seed::FirstDay, Theme::Dark);
    empty
        .core
        .settings()
        .add_equipment(&myos_core::equipment::EquipmentProfile {
            name: "None".into(),
            is_default: true,
            items: Vec::new(),
        })
        .expect("profile");
    draw(&empty, "today-first-day-nothing-fits", &Nav::default());
}

#[test]
fn today_tab() {
    let first = start("today-first", Seed::FirstDay, Theme::Dark);
    draw(&first, "today-first-day", &Nav::default());
    let trained = start("today", Seed::Trained, Theme::Dark);
    let _ = trained.core.insights().evaluate_week();
    draw(&trained, "today-ready", &Nav::default());
    draw(
        &trained,
        "register-sheet",
        &with_sheet(Tab::Today, Sheet::Register),
    );
    if let Some(card) = trained
        .core
        .insights()
        .suggestions()
        .data()
        .and_then(|cards| cards.first().cloned())
    {
        draw(
            &trained,
            "why-sheet",
            &with_sheet(Tab::Today, Sheet::Why(card.id)),
        );
    }
    let live = start("today-live", Seed::Live, Theme::Dark);
    draw(&live, "today-live-session", &Nav::default());
    let broken = start("today-broken", Seed::Broken, Theme::Dark);
    draw(&broken, "today-failed", &Nav::default());
}

#[test]
fn map_and_muscles() {
    let first = start("map-first", Seed::FirstDay, Theme::Dark);
    draw(&first, "map-empty", &at(Tab::Map, &[]));
    draw(&first, "missing-empty", &at(Tab::Map, &[Route::Missing]));
    let trained = start("map", Seed::Trained, Theme::Dark);
    let _ = trained.core.insights().evaluate_week();
    draw(&trained, "map-week", &at(Tab::Map, &[]));
    draw(&trained, "missing-ready", &at(Tab::Map, &[Route::Missing]));
    draw(
        &trained,
        "muscle-hamstrings",
        &at(Tab::Map, &[Route::Muscle(Muscle::Hamstrings)]),
    );
    draw(
        &trained,
        "muscle-chest",
        &at(Tab::Map, &[Route::Muscle(Muscle::Chest)]),
    );
    let broken = start("map-broken", Seed::Broken, Theme::Dark);
    draw(&broken, "map-failed", &at(Tab::Map, &[]));
}

#[test]
fn logging() {
    let live = start("live", Seed::Live, Theme::Dark);
    draw(&live, "live-strength", &at(Tab::Today, &[Route::Live]));
    draw(
        &live,
        "library-add",
        &at(
            Tab::Today,
            &[
                Route::Live,
                Route::Library(LibraryPurpose::AddToSession(None)),
            ],
        ),
    );
    let mut cardio = at(Tab::Today, &[Route::Live]);
    cardio.plan(exercise(support::RUN));
    draw(&live, "live-cardio-planned", &cardio);
    let fresh = start("live-empty", Seed::Trained, Theme::Dark);
    fresh.core.training().start_session(None).expect("session");
    draw(&fresh, "live-empty", &at(Tab::Today, &[Route::Live]));
    let trained = start("summary", Seed::Trained, Theme::Dark);
    let monday = jiff::civil::date(2026, 11, 16);
    let week = myos_core::volume::DaySpan::iso_week(today());
    let card = trained
        .core
        .training()
        .history(week)
        .data()
        .and_then(|cards| cards.iter().find(|card| card.day == monday).cloned())
        .expect("monday's session");
    let summary = trained
        .core
        .training()
        .summary(card.id, monday)
        .data()
        .cloned()
        .expect("summary");
    let best = summary.records.first().expect("records");
    assert_eq!(
        best.record.key.kind,
        myos_core::records::RecordKind::HeaviestForReps,
        "a load record that beat an earlier one leads"
    );
    assert!(best.previous.is_some() && best.improvement_permille() > 0);
    draw(
        &trained,
        "summary",
        &at(Tab::Today, &[Route::Summary(card.id, monday)]),
    );
    trained
        .core
        .training()
        .set_feeling(card.id, Some(myos_core::session::Feeling::Hard))
        .expect("feeling saved");
    draw(
        &trained,
        "summary-answered",
        &at(Tab::Today, &[Route::Summary(card.id, monday)]),
    );
    let none = start("live-none", Seed::FirstDay, Theme::Dark);
    draw(&none, "live-none", &at(Tab::Today, &[Route::Live]));
}

#[test]
fn progress_and_history() {
    let first = start("progress-first", Seed::FirstDay, Theme::Dark);
    draw(&first, "progress-empty", &at(Tab::Progress, &[]));
    draw(
        &first,
        "history-empty",
        &at(Tab::Progress, &[Route::History]),
    );
    let trained = start("progress", Seed::Trained, Theme::Dark);
    draw(&trained, "progress-ready", &at(Tab::Progress, &[]));
    let monday = jiff::civil::date(2026, 11, 16);
    let card = trained
        .core
        .training()
        .history(myos_core::volume::DaySpan::iso_week(today()))
        .data()
        .and_then(|cards| cards.iter().find(|card| card.day == monday).cloned())
        .expect("monday's session");
    // One answered session next to unanswered ones.
    trained
        .core
        .training()
        .set_feeling(card.id, Some(myos_core::session::Feeling::Good))
        .expect("feeling saved");
    draw(
        &trained,
        "history-ready",
        &at(Tab::Progress, &[Route::History]),
    );
    draw(
        &trained,
        "session-detail",
        &at(
            Tab::Progress,
            &[Route::History, Route::Session(card.id, monday)],
        ),
    );
}

#[test]
fn library_and_exercise() {
    let trained = start("library", Seed::Trained, Theme::Dark);
    assert!(
        trained
            .core
            .training()
            .library(&LibraryFilter::default())
            .data()
            .is_some_and(|entries| entries.len() == support::CATALOG.len()),
        "the whole test catalog is listed"
    );
    draw(
        &trained,
        "library-browse",
        &at(Tab::Progress, &[Route::Library(LibraryPurpose::Browse)]),
    );
    draw(
        &trained,
        "library-for-muscle",
        &at(
            Tab::Map,
            &[Route::Library(LibraryPurpose::ForMuscle(
                Muscle::Hamstrings,
            ))],
        ),
    );
    draw(
        &trained,
        "library-none",
        &at(
            Tab::Map,
            &[Route::Library(LibraryPurpose::ForMuscle(Muscle::Neck))],
        ),
    );
    draw(
        &trained,
        "exercise-bench",
        &at(Tab::Progress, &[Route::Exercise(exercise(support::BENCH))]),
    );
    draw(
        &trained,
        "exercise-unknown",
        &at(Tab::Progress, &[Route::Exercise(exercise(0xdead))]),
    );
    let first = start("library-first", Seed::FirstDay, Theme::Dark);
    draw(
        &first,
        "exercise-no-history",
        &at(Tab::Progress, &[Route::Exercise(exercise(support::ROW))]),
    );
}

/// R4 "Cómo se hace" and the R7 technique sheet in every state: steps,
/// steps only in English, none for the exercise, a catalog from before
/// steps, an unknown exercise.
#[test]
fn technique_tab_and_sheet() {
    let english = start_in(
        "technique",
        Seed::Live,
        Theme::Dark,
        "en",
        CatalogFile::Current,
    );
    let how = |id| at(Tab::Progress, &[Route::Exercise(exercise(id))]);
    draw(&english, "exercise-how-steps", &how(support::RDL));
    draw(&english, "exercise-how-none", &how(support::SQUAT));
    draw(&english, "exercise-how-unknown", &how(0xdead));
    let sheet = |id| {
        let mut nav = at(Tab::Today, &[Route::Live]);
        nav.open(Sheet::Technique(exercise(id)));
        nav
    };
    draw_settled(&english, "technique-sheet", &sheet(support::ROW));
    draw_settled(&english, "technique-sheet-none", &sheet(support::SQUAT));
    draw_settled(&english, "technique-sheet-unknown", &sheet(0xdead));
    let spanish_names = start_in(
        "technique-es",
        Seed::Live,
        Theme::Dark,
        "es",
        CatalogFile::Current,
    );
    draw(
        &spanish_names,
        "exercise-how-in-english",
        &how(support::BENCH),
    );
    let old = start_in(
        "technique-old",
        Seed::Live,
        Theme::Dark,
        "en",
        CatalogFile::WithoutSteps,
    );
    draw(&old, "exercise-how-old-catalog", &how(support::RDL));
    draw_settled(&old, "technique-sheet-old-catalog", &sheet(support::ROW));
}

#[test]
fn me_and_sheets() {
    let first = start("me-first", Seed::FirstDay, Theme::Dark);
    draw(&first, "me-empty", &at(Tab::Me, &[]));
    let trained = start("me", Seed::Trained, Theme::Dark);
    draw(&trained, "me-ready", &at(Tab::Me, &[]));
    draw(
        &trained,
        "sign-in-sheet",
        &with_sheet(Tab::Me, Sheet::SignIn),
    );
    draw(
        &trained,
        "weigh-in-sheet",
        &with_sheet(Tab::Me, Sheet::WeighIn),
    );
    draw(
        &trained,
        "appearance-sheet",
        &with_sheet(Tab::Me, Sheet::Appearance),
    );
}

#[test]
fn links_offline() {
    let trained = start("links", Seed::Trained, Theme::Dark);
    for (kind, name) in [
        (myos_app::links::LinkKind::RoutineShare, "link-routine"),
        (
            myos_app::links::LinkKind::ClientInvitation,
            "link-invitation",
        ),
        (myos_app::links::LinkKind::MemberInvitation, "link-org"),
    ] {
        let mut nav = Nav::default();
        nav.open_link(kind, "AAAAAAAAAAAAAAAAAAAAAA".into());
        draw(&trained, name, &nav);
    }
}
