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
use myos_ui::nav::{EditorDraft, LibraryPurpose, Nav, Route, Section, Sheet, Tab};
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
fn onboarding_connect_states() {
    use myos_app::health::HealthAvailability;
    let harness = start("onboarding-connect", Seed::Fresh, Theme::Dark);
    for step in OnboardingStep::ALL {
        if step != OnboardingStep::Connect {
            harness.core.settings().pass_step(step).expect("passed");
        }
    }
    for (state, name) in [
        (HealthAvailability::NotInstalled, "missing"),
        (HealthAvailability::UpdateRequired, "update"),
        (HealthAvailability::Available, "ready"),
    ] {
        harness.health.set(state);
        draw(
            &harness,
            &format!("onboarding-connect-{name}"),
            &Nav::default(),
        );
    }
    harness.core.health().connect().expect("connected");
    harness.core.reminders().remind_check_in().expect("on");
    draw(&harness, "onboarding-connect-connected", &Nav::default());
}

#[test]
fn today_with_the_check_in_answered() {
    let harness = start("today-check-in", Seed::Trained, Theme::Dark);
    let mut check_in = myos_core::wellbeing::DailyCheckIn::new(today());
    check_in.energy = myos_core::wellbeing::Score::new(4);
    harness
        .core
        .wellbeing()
        .save_check_in(&check_in)
        .expect("saved");
    draw(&harness, "today-check-in-answered", &Nav::default());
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
fn today_on_a_harder_day() {
    use myos_core::wellbeing::{DailyCheckIn, Score};

    let harness = start("today-day-load", Seed::Routines, Theme::Dark);
    let mut low = DailyCheckIn::new(support::today());
    low.energy = Score::new(1);
    harness
        .core
        .wellbeing()
        .save_check_in(&low)
        .expect("the check-in");
    let lighter = || {
        harness
            .core
            .plan()
            .day_load()
            .expect("read")
            .map(|day| day.lighter)
    };
    assert_eq!(lighter(), Some(true));
    draw(&harness, "today-day-load", &Nav::default());
    harness
        .core
        .plan()
        .choose_day_load(false)
        .expect("the whole one");
    assert_eq!(lighter(), Some(false));
    draw(&harness, "today-day-load-whole", &Nav::default());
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
    // A database that did not open replaces every screen with its retry.
    let locked = start("database-locked", Seed::Broken, Theme::Dark);
    draw(&locked, "database-locked", &Nav::default());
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
    fresh.core.training().start_session().expect("session");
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
    let mut adding = at(Tab::Progress, &[Route::Exercise(exercise(support::SQUAT))]);
    adding.open(Sheet::AddToRoutine(exercise(support::SQUAT)));
    draw_settled(&trained, "exercise-add-to-routine-none", &adding);
    let routines = start("library-routines", Seed::Routines, Theme::Dark);
    draw_settled(&routines, "exercise-add-to-routine", &adding);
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

/// The editor's draft of `routine` as saved, showing day `day`.
fn draft_of(harness: &Harness, routine: myos_core::routine::RoutineId, day: usize) -> EditorDraft {
    let view = harness
        .core
        .training()
        .routine(routine)
        .data()
        .cloned()
        .expect("routine");
    let mut draft = EditorDraft::new(Some(routine), view.routine.name, view.routine.content);
    draft.day = day;
    draft
}

fn own_routine(harness: &Harness) -> myos_core::routine::RoutineId {
    harness
        .core
        .training()
        .routine_list()
        .data()
        .and_then(|view| {
            view.cards
                .iter()
                .find(|card| card.origin == myos_app::training::RoutineOrigin::Own)
                .map(|card| card.id)
        })
        .expect("own routine")
}

fn routines_at() -> Nav {
    let mut nav = Nav::default();
    nav.open_routines();
    nav
}

#[test]
fn routines_list_and_sheets() {
    let harness = start("routines", Seed::Routines, Theme::Dark);
    draw(&harness, "routines-list", &routines_at());
    let own = own_routine(&harness);
    let mut actions = routines_at();
    actions.open(Sheet::RoutineActions(own));
    draw_settled(&harness, "routines-actions", &actions);
    let mut link = routines_at();
    link.open(Sheet::RoutineLink);
    draw_settled(&harness, "routines-link", &link);
    // DB2 with a routine chosen beside the list.
    let mut desk = routines_at();
    desk.adopt(draft_of(&harness, own, 1));
    draw(&harness, "routines-desk", &desk);
    let empty = start("routines-empty", Seed::FirstDay, Theme::Dark);
    draw(&empty, "routines-empty", &routines_at());
}

#[test]
fn routine_editor_states() {
    let harness = start("routine-editor", Seed::Routines, Theme::Dark);
    let own = own_routine(&harness);
    let mut editor = routines_at();
    editor.edit(draft_of(&harness, own, 1));
    draw(&harness, "routine-editor", &editor);
    let item = support::own_routine().days[1].blocks[1].items[0].id;
    let mut item_sheet = editor.clone();
    item_sheet.open(Sheet::RoutineItem(item));
    draw_settled(&harness, "routine-editor-item", &item_sheet);
    let mut day_sheet = editor.clone();
    day_sheet.open(Sheet::RoutineDay(support::own_routine().days[1].id));
    draw_settled(&harness, "routine-editor-day", &day_sheet);
    let mut discard = editor;
    if let Some(draft) = discard.editor_mut() {
        draft.name.push_str(" 2");
    }
    discard.back();
    assert!(discard.confirm_discard(), "unsaved changes are asked about");
    draw(&harness, "routine-editor-discard", &discard);
    // A new routine saved without a name or exercises.
    let mut problems = routines_at();
    let mut draft = EditorDraft::new(
        None,
        String::new(),
        myos_core::routine::RoutineContent {
            days: vec![myos_core::routine::RoutineDay::new("")],
        },
    );
    draft.show_problems = true;
    problems.edit(draft);
    draw(&harness, "routine-editor-problems", &problems);
    let mut pick = routines_at();
    pick.edit(draft_of(&harness, own, 0));
    pick.push(Route::Library(LibraryPurpose::PickForRoutine));
    draw(&harness, "routine-library-pick", &pick);
}

#[test]
fn routine_share_signed_out_and_live_day() {
    let harness = start("routine-share", Seed::RoutineLive, Theme::Dark);
    let own = own_routine(&harness);
    let mut share = routines_at();
    share.push(Route::RoutineShare(own));
    draw(&harness, "routine-share-signed-out", &share);
    draw(
        &harness,
        "live-routine-day",
        &at(Tab::Today, &[Route::Live]),
    );
    let live = harness
        .core
        .training()
        .live_session()
        .expect("read")
        .expect("live");
    harness.core.training().end_session(live.id).expect("ended");
    draw(
        &harness,
        "summary-routine-day",
        &at(Tab::Today, &[Route::Summary(live.id, live.day)]),
    );
    // Hoy starts the active routine's next day.
    draw(&harness, "today-routine-active", &Nav::default());
}

fn plan_at(routes: &[Route]) -> Nav {
    let mut nav = Nav::default();
    nav.open_plan();
    for route in routes {
        nav.push(route.clone());
    }
    nav
}

const fn day(month: i8, day: i8) -> jiff::civil::Date {
    let year = if month < 6 { 2027 } else { 2026 };
    jiff::civil::date(year, month, day)
}

const fn phase(
    kind: myos_core::plan::PhaseKind,
    from: jiff::civil::Date,
    to: jiff::civil::Date,
) -> myos_core::plan::Phase {
    myos_core::plan::Phase {
        starts_on: from,
        ends_on: to,
        kind,
        volume: myos_core::plan::Multiplier::NEUTRAL,
        intensity: myos_core::plan::Multiplier::NEUTRAL,
    }
}

fn event(
    name: &str,
    kind: myos_core::plan::EventKind,
    priority: myos_core::plan::EventPriority,
    on: jiff::civil::Date,
    ends_on: Option<jiff::civil::Date>,
) -> myos_core::plan::Event {
    myos_core::plan::Event {
        on,
        ends_on,
        kind,
        priority,
        name: name.into(),
    }
}

/// The P1 plan: calibration done, accumulation in its third week, a
/// deload, intensification and a taper toward a fight; a trip, a later
/// race nothing is planned for yet (a proposal) and a past test.
fn seed_plan(harness: &Harness) -> (myos_core::plan::PhaseId, myos_core::plan::EventId) {
    use myos_core::plan::{EventKind, EventPriority, PhaseKind};
    let plan = harness.core.plan();
    plan.add_phase(phase(PhaseKind::Calibration, day(10, 21), day(11, 3)))
        .expect("phase");
    let current = plan
        .add_phase(phase(PhaseKind::Accumulation, day(11, 4), day(12, 1)))
        .expect("phase");
    plan.add_phase(phase(PhaseKind::Deload, day(12, 2), day(12, 8)))
        .expect("phase");
    plan.add_phase(phase(PhaseKind::Intensification, day(12, 9), day(1, 12)))
        .expect("phase");
    plan.add_phase(phase(PhaseKind::Taper, day(1, 13), day(1, 20)))
        .expect("phase");
    let fight = plan
        .save_event(
            None,
            &event(
                "Pelea amateur",
                EventKind::Fight,
                EventPriority::High,
                day(1, 20),
                None,
            ),
            &[],
        )
        .expect("fight");
    plan.save_event(
        None,
        &event(
            "Viaje a la costa",
            EventKind::Travel,
            EventPriority::Medium,
            day(12, 27),
            Some(day(12, 31)),
        ),
        &[],
    )
    .expect("trip");
    plan.save_event(
        None,
        &event(
            "Carrera 10K",
            EventKind::Race,
            EventPriority::Medium,
            day(3, 14),
            None,
        ),
        &[],
    )
    .expect("race");
    harness
        .core
        .plan()
        .save_event(
            Some(
                plan.save_event(
                    None,
                    &event(
                        "Test de fuerza",
                        EventKind::Test,
                        EventPriority::Low,
                        today(),
                        None,
                    ),
                    &[],
                )
                .expect("test"),
            ),
            &event(
                "Test de fuerza",
                EventKind::Test,
                EventPriority::Low,
                day(11, 7),
                None,
            ),
            &[],
        )
        .expect("moved into the past");
    (current, fight)
}

#[test]
fn plan_screen_states() {
    use myos_core::plan::PhaseKind;
    let empty = start("plan-empty", Seed::Trained, Theme::Dark);
    draw(&empty, "plan-empty", &plan_at(&[]));
    let phases = start("plan-phases", Seed::Trained, Theme::Dark);
    phases
        .core
        .plan()
        .add_phase(phase(PhaseKind::Calibration, day(11, 2), day(11, 15)))
        .expect("phase");
    phases
        .core
        .plan()
        .add_phase(phase(PhaseKind::Accumulation, day(11, 16), day(12, 13)))
        .expect("phase");
    draw(&phases, "plan-without-events", &plan_at(&[]));
    let full = start("plan", Seed::Trained, Theme::Dark);
    let (current, _) = seed_plan(&full);
    let view = full.core.plan().overview();
    let view = view.data().expect("plan");
    assert_eq!((view.current.week, view.current.weeks), (3, Some(4)));
    assert_eq!(view.proposals.len(), 1, "the race is proposed");
    assert!(view.events.iter().any(|row| row.past), "a past event");
    draw(&full, "plan", &plan_at(&[]));
    let mut actions = plan_at(&[]);
    actions.open(Sheet::PlanActions);
    draw_settled(&full, "plan-actions", &actions);
    let mut edit = plan_at(&[]);
    edit.open(Sheet::Phase(Some(current)));
    draw_settled(&full, "plan-phase-sheet", &edit);
    let mut new = plan_at(&[]);
    new.open(Sheet::Phase(None));
    draw_settled(&full, "plan-phase-new", &new);
    let mut why = plan_at(&[]);
    why.open(Sheet::TaperWhy);
    draw_settled(&full, "plan-taper-why", &why);
    draw(&full, "me-with-plan-chip", &at(Tab::Me, &[]));
}

#[test]
fn plan_event_states() {
    let harness = start("plan-event", Seed::Trained, Theme::Dark);
    let (_, fight) = seed_plan(&harness);
    draw(&harness, "event-new", &plan_at(&[Route::Event(None)]));
    let fresh = start("plan-event-fresh", Seed::Trained, Theme::Dark);
    draw(
        &fresh,
        "event-new-proposal",
        &plan_at(&[Route::Event(None)]),
    );
    draw(
        &harness,
        "event-edit",
        &plan_at(&[Route::Event(Some(fight))]),
    );
    let plan = harness.core.plan();
    let past = plan
        .overview()
        .data()
        .and_then(|view| view.events.iter().find(|row| row.past).map(|row| row.id))
        .expect("past event");
    draw(
        &harness,
        "event-in-the-past",
        &plan_at(&[Route::Event(Some(past))]),
    );
    draw(
        &harness,
        "event-gone",
        &plan_at(&[Route::Event(Some(myos_core::plan::EventId::generate()))]),
    );
}

#[test]
fn today_follows_the_plan() {
    use myos_core::plan::{EventKind, EventPriority, PhaseKind};
    let week = || phase(PhaseKind::Calibration, day(11, 16), day(11, 29));
    let calibrating = start("today-calibration", Seed::Routines, Theme::Dark);
    calibrating.core.plan().add_phase(week()).expect("phase");
    calibrating
        .core
        .plan()
        .record_attempt(
            exercise(support::BENCH),
            myos_core::plan::CalibrationProtocol::WorkingLoad,
            myos_core::calibration::Attempt {
                load: myos_core::units::Mass::from_kg(60.0),
                reps: 10,
                rir: myos_core::session::Rir::new(2).expect("rir"),
            },
        )
        .expect("attempt");
    calibrating
        .core
        .plan()
        .finish_calibration()
        .expect("finished");
    draw(&calibrating, "today-calibration", &Nav::default());
    let nothing = start("today-calibration-none", Seed::FirstDay, Theme::Dark);
    nothing.core.plan().add_phase(week()).expect("phase");
    draw(&nothing, "today-calibration-no-routine", &Nav::default());

    let deload = start("today-deload", Seed::Routines, Theme::Dark);
    deload
        .core
        .plan()
        .add_phase(phase(PhaseKind::Deload, day(11, 16), day(11, 22)))
        .expect("phase");
    draw(&deload, "today-deload", &Nav::default());
    draw_settled(
        &deload,
        "check-in-sheet",
        &with_sheet(Tab::Today, Sheet::CheckIn(support::today())),
    );
    deload
        .core
        .wellbeing()
        .save_check_in(&myos_core::wellbeing::DailyCheckIn {
            day: today(),
            energy: myos_core::wellbeing::Score::new(4),
            mood: None,
            stress: None,
            soreness: myos_core::wellbeing::Score::new(2),
            sleep_quality: None,
            sleep: None,
            source: myos_core::wellbeing::CheckInSource::Manual,
            note: None,
        })
        .expect("check-in");
    draw(&deload, "today-deload-checked-in", &Nav::default());
    let alone = start("today-deload-alone", Seed::Trained, Theme::Dark);
    alone
        .core
        .plan()
        .add_phase(phase(PhaseKind::Deload, day(11, 16), day(11, 22)))
        .expect("phase");
    draw(&alone, "today-deload-no-routine", &Nav::default());
    let taper = start("today-taper", Seed::Trained, Theme::Dark);
    taper
        .core
        .plan()
        .add_event(&event(
            "Pelea",
            EventKind::Fight,
            EventPriority::High,
            day(11, 28),
            None,
        ))
        .expect("event");
    draw(&taper, "today-taper-from-event", &Nav::default());

    for (name, seed) in [
        ("today-professional", Seed::Professional),
        ("today-professional-unnamed", Seed::ProfessionalUnnamed),
    ] {
        let harness = start(name, seed, Theme::Dark);
        draw(&harness, name, &Nav::default());
    }
}

#[test]
fn calibration_test_states() {
    use myos_core::plan::PhaseKind;
    let harness = start("calibration-test", Seed::Routines, Theme::Dark);
    harness
        .core
        .plan()
        .add_phase(phase(PhaseKind::Calibration, day(11, 16), day(11, 29)))
        .expect("phase");
    let test_of = |id| at(Tab::Today, &[Route::Calibration(exercise(id))]);
    draw(&harness, "calibration-test", &test_of(support::BENCH));
    for (kg, rir) in [(40.0, 4), (60.0, 2)] {
        harness
            .core
            .plan()
            .record_attempt(
                exercise(support::BENCH),
                myos_core::plan::CalibrationProtocol::WorkingLoad,
                myos_core::calibration::Attempt {
                    load: myos_core::units::Mass::from_kg(kg),
                    reps: 10,
                    rir: myos_core::session::Rir::new(rir).expect("rir"),
                },
            )
            .expect("attempt");
    }
    draw(
        &harness,
        "calibration-test-attempts",
        &test_of(support::BENCH),
    );
    draw(
        &harness,
        "calibration-test-bodyweight",
        &test_of(support::PULL_UP),
    );
    draw(&harness, "calibration-test-unknown", &test_of(0xdead));
    draw(
        &harness,
        "library-calibrate",
        &at(Tab::Today, &[Route::Library(LibraryPurpose::Calibrate)]),
    );
}

fn diet_at(routes: &[Route]) -> Nav {
    let mut nav = Nav::default();
    nav.open_diet();
    for route in routes {
        nav.push(route.clone());
    }
    nav
}

fn draft_with(
    harness: &Harness,
    mode: myos_ui::nav::MealMode,
    foods: &[u128],
) -> myos_ui::nav::MealDraft {
    let mut draft = myos_ui::nav::MealDraft::new(today(), 17 * 60, mode);
    for food in foods {
        let choice = harness
            .core
            .diet()
            .choice(&support::food(*food))
            .expect("read")
            .expect("catalog food");
        draft.add(choice);
    }
    draft
}

fn with_meal(draft: myos_ui::nav::MealDraft) -> Nav {
    let mut nav = diet_at(&[]);
    nav.log_meal(draft);
    nav
}

#[test]
fn diet_day_states() {
    let diet = start("diet", Seed::Diet, Theme::Dark);
    draw(&diet, "diet-day", &diet_at(&[]));
    let yesterday = today().yesterday().expect("day");
    draw(
        &diet,
        "diet-yesterday",
        &diet_at(&[Route::Diet(Some(yesterday))]),
    );
    let mut picker = diet_at(&[]);
    picker.open(Sheet::DietDay(today()));
    draw_settled(&diet, "diet-day-picker", &picker);
    let own = start("diet-own", Seed::DietOwn, Theme::Dark);
    draw(&own, "diet-day-without-plan", &diet_at(&[]));
    let first = start("diet-empty", Seed::FirstDay, Theme::Dark);
    draw(&first, "diet-day-empty", &diet_at(&[]));
}

#[test]
fn meal_editor_states() {
    use myos_ui::nav::MealMode;
    let diet = start("meal", Seed::Diet, Theme::Dark);
    let mut detailed = draft_with(&diet, MealMode::Detailed, &[support::EGG, support::TOAST]);
    detailed.slot = Some(myos_core::diet::MealSlot::Snack);
    detailed.items[0].grams_mg = 100_000;
    let egg = detailed.items[0].clone();
    draw(&diet, "meal-detailed", &with_meal(detailed.clone()));
    let mut amount = with_meal(detailed);
    amount.open(Sheet::FoodAmount(Box::new(egg.clone())));
    draw_settled(&diet, "food-amount-in-meal", &amount);
    let mut grams = with_meal(draft_with(&diet, MealMode::Detailed, &[]));
    let mut item = egg;
    item.portion = None;
    grams.open(Sheet::FoodAmount(Box::new(item)));
    draw_settled(&diet, "food-amount-grams", &grams);
    let fresh = draft_with(&diet, MealMode::Detailed, &[]);
    draw(&diet, "meal-detailed-recent", &with_meal(fresh.clone()));
    let mut problems = fresh;
    problems.show_problems = true;
    draw(&diet, "meal-detailed-nothing-added", &with_meal(problems));
    let mut quick = draft_with(&diet, MealMode::Quick, &[]);
    quick.protein = Some(myos_core::diet::ProteinLevel::High);
    draw(&diet, "meal-quick", &with_meal(quick));
    let first = start("meal-first", Seed::FirstDay, Theme::Dark);
    let mut unknown = draft_with(&first, MealMode::Quick, &[]);
    unknown.show_problems = true;
    draw(&first, "meal-quick-no-estimate", &with_meal(unknown));
    // Editing the breakfast logged today.
    let Some(myos_app::Screen::Ready(view)) = Some(diet.core.diet().day_view(today())) else {
        panic!("a day");
    };
    let id = view
        .rows
        .iter()
        .find_map(|row| match row {
            myos_app::diet::MealRow::Logged(meal) => Some(meal.id),
            myos_app::diet::MealRow::Planned(_) => None,
        })
        .expect("breakfast");
    let mut edit = draft_with(&diet, MealMode::Detailed, &[support::OATS]);
    edit.meal = Some(id);
    edit.title = Some("Desayuno".into());
    draw(&diet, "meal-edit", &with_meal(edit.clone()));
    let mut time = with_meal(edit.clone());
    time.open(Sheet::MealTime);
    draw_settled(&diet, "meal-time-sheet", &time);
    let mut barcode = with_meal(edit.clone());
    barcode.open(Sheet::Barcode);
    draw_settled(&diet, "barcode-sheet", &barcode);
    let mut custom = with_meal(edit);
    custom.open(Sheet::CustomFood(Some("7790001000024".into())));
    draw_settled(&diet, "custom-food-sheet", &custom);
}

#[test]
fn nutrition_plan_states() {
    let diet = start("plan-nutrition", Seed::Diet, Theme::Dark);
    draw(
        &diet,
        "nutrition-plan-professional",
        &diet_at(&[Route::NutritionPlan]),
    );
    // The same plan by weekday: today a training day, then today free.
    let weekdays = start("plan-nutrition-weekdays", Seed::Diet, Theme::Dark);
    let view = weekdays
        .core
        .diet()
        .plan_view()
        .data()
        .cloned()
        .expect("plan");
    let today = usize::try_from(support::today().weekday().to_monday_zero_offset()).expect("day");
    for (name, today_kind) in [
        (
            "nutrition-plan-weekdays",
            Some(myos_core::nutrition::DayKind::Training),
        ),
        ("nutrition-plan-weekdays-free", None),
    ] {
        use myos_core::nutrition::DayKind::{Rest, Training};
        let mut week = [
            Some(Training),
            Some(Training),
            Some(Rest),
            Some(Training),
            Some(Training),
            None,
            Some(Rest),
        ];
        week[today] = today_kind;
        let mut content = view.stored.content.clone();
        content.schedule = Some(myos_core::nutrition::WeekSchedule(week));
        weekdays
            .core
            .diet()
            .save_plan(view.plan.id, &content)
            .expect("schedule saved");
        draw(&weekdays, name, &diet_at(&[Route::NutritionPlan]));
    }
    let own = start("plan-nutrition-own", Seed::DietOwn, Theme::Dark);
    draw(
        &own,
        "nutrition-plan-empty",
        &diet_at(&[Route::NutritionPlan]),
    );
    draw(
        &own,
        "nutrition-plan-editor-new",
        &diet_at(&[Route::NutritionPlan, Route::NutritionPlanEditor]),
    );
    own.core
        .diet()
        .create_plan(
            &myos_core::nutrition::PlanHeader {
                name: "Mi plan".into(),
                starts_on: None,
                ends_on: None,
                default_mode: None,
            },
            &myos_core::nutrition::PlanContent {
                days: vec![myos_core::nutrition::DayPlan {
                    kind: myos_core::nutrition::DayKind::Any,
                    targets: myos_core::nutrition::DayTargets {
                        energy_kcal: Some(2_300),
                        protein_g: Some(150),
                        carbohydrate_g: None,
                        fat_g: None,
                    },
                    meals: vec![myos_core::nutrition::PlannedMeal {
                        id: myos_core::id::Id::generate(),
                        slot: Some(myos_core::diet::MealSlot::Breakfast),
                        name: "Desayuno".into(),
                        time: Some(8 * 60),
                        foods: vec![myos_core::nutrition::PlannedFood {
                            food: support::food(support::OATS),
                            grams_mg: 60_000,
                            name: "Avena".into(),
                        }],
                    }],
                }],
                schedule: None,
                swaps: Vec::new(),
            },
        )
        .expect("own plan");
    draw(
        &own,
        "nutrition-plan-own",
        &diet_at(&[Route::NutritionPlan]),
    );
    draw(
        &own,
        "nutrition-plan-editor",
        &diet_at(&[Route::NutritionPlan, Route::NutritionPlanEditor]),
    );
    let mine = own
        .core
        .diet()
        .plan_view()
        .data()
        .cloned()
        .expect("own plan");
    let mut content = mine.stored.content.clone();
    content.schedule = Some(myos_core::nutrition::WeekSchedule(
        [Some(myos_core::nutrition::DayKind::Any); 7],
    ));
    if let Some(saturday) = content.schedule.as_mut().and_then(|week| week.0.get_mut(5)) {
        *saturday = None;
    }
    own.core
        .diet()
        .save_plan(mine.plan.id, &content)
        .expect("schedule saved");
    draw(
        &own,
        "nutrition-plan-editor-weekdays",
        &diet_at(&[Route::NutritionPlan, Route::NutritionPlanEditor]),
    );
}

#[test]
fn projection_states() {
    let diet = start("projection", Seed::Diet, Theme::Dark);
    draw(&diet, "projection-ready", &diet_at(&[Route::Projection]));
    let mut goal = diet_at(&[Route::Projection]);
    goal.open(Sheet::WeightGoal);
    draw_settled(&diet, "weight-goal-sheet", &goal);
    let trained = start("projection-few", Seed::Trained, Theme::Dark);
    draw(
        &trained,
        "projection-not-enough",
        &diet_at(&[Route::Projection]),
    );
    let first = start("projection-none", Seed::FirstDay, Theme::Dark);
    draw(&first, "projection-no-data", &diet_at(&[Route::Projection]));
    let stale = start("projection-stale", Seed::FirstDay, Theme::Dark);
    for back in [40_i64, 37, 34, 31, 28, 25, 22, 19, 16] {
        let day = today()
            .checked_sub(jiff::Span::new().days(back))
            .expect("day");
        stale
            .core
            .body()
            .record(&myos_core::body::BodyMeasurement {
                kind: myos_core::body::MeasurementKind::Weight,
                side: None,
                method: myos_core::body::MeasurementMethod::Scale,
                value: 80_000 - back * 20,
                measured_at: jiff::tz::Offset::UTC
                    .to_timestamp(day.at(7, 0, 0, 0))
                    .expect("instant"),
                day,
                source: myos_core::body::MeasurementSource::Manual,
                note: None,
            })
            .expect("weigh-in");
    }
    draw(&stale, "projection-stale", &diet_at(&[Route::Projection]));
}

#[test]
fn me_with_body_and_diet() {
    let diet = start("me-diet", Seed::Diet, Theme::Dark);
    draw(&diet, "me-body-and-diet", &at(Tab::Me, &[]));
    draw_settled(
        &diet,
        "weigh-in-sheet",
        &with_sheet(Tab::Me, Sheet::WeighIn),
    );
    draw_settled(
        &diet,
        "register-sheet-diet",
        &with_sheet(Tab::Today, Sheet::Register),
    );
}

fn settings_at(section: Option<Section>) -> Nav {
    let mut nav = Nav::default();
    nav.open_settings(section);
    nav
}

fn settings_sheet(section: Section, sheet: Sheet) -> Nav {
    let mut nav = settings_at(Some(section));
    nav.open(sheet);
    nav
}

#[test]
fn settings_index_and_general() {
    let trained = start("settings-general", Seed::Trained, Theme::Dark);
    draw(&trained, "settings-index", &settings_at(None));
    for section in [Section::Appearance, Section::Language, Section::Units] {
        let name = format!("settings-{section:?}").to_lowercase();
        draw(&trained, &name, &settings_at(Some(section)));
    }
    let settings = trained.core.settings();
    let mut preferences = settings
        .view()
        .data()
        .expect("settings")
        .preferences
        .clone();
    preferences.mass_unit = myos_core::profile::MassUnit::Pound;
    preferences.length_unit = myos_core::profile::LengthUnit::Inch;
    preferences.swim_unit = myos_core::profile::SwimUnit::Yard;
    settings.set_preferences(&preferences).expect("units");
    draw(
        &trained,
        "settings-units-imperial",
        &settings_at(Some(Section::Units)),
    );
}

#[test]
fn settings_notifications_every_permission() {
    use myos_app::platform::NotificationPermission as P;
    use myos_core::reminder::{Reminder, ReminderKind, Schedule};
    let trained = start("settings-notifications", Seed::Trained, Theme::Dark);
    draw(
        &trained,
        "settings-notifications-empty",
        &settings_at(Some(Section::Notifications)),
    );
    let at = jiff::civil::time(18, 30, 0, 0);
    let id = trained
        .core
        .reminders()
        .add(&Reminder {
            kind: ReminderKind::Workout,
            schedule: Schedule::Weekly {
                days: vec![
                    jiff::civil::Weekday::Tuesday,
                    jiff::civil::Weekday::Thursday,
                    jiff::civil::Weekday::Saturday,
                ],
                at,
            },
            enabled: true,
        })
        .expect("reminder");
    trained
        .core
        .reminders()
        .add(&Reminder {
            kind: ReminderKind::WeighIn,
            schedule: Schedule::Daily(jiff::civil::time(7, 0, 0, 0)),
            enabled: false,
        })
        .expect("reminder");
    for (permission, name) in [
        (P::NotDetermined, "asking"),
        (P::Granted, "granted"),
        (P::Denied, "denied"),
        (P::Unsupported, "unsupported"),
    ] {
        trained.notifications.set(permission);
        draw(
            &trained,
            &format!("settings-notifications-{name}"),
            &settings_at(Some(Section::Notifications)),
        );
    }
    draw_settled(
        &trained,
        "settings-reminder-new",
        &settings_sheet(Section::Notifications, Sheet::Reminder(None)),
    );
    draw_settled(
        &trained,
        "settings-reminder-edit",
        &settings_sheet(Section::Notifications, Sheet::Reminder(Some(id))),
    );
}

#[test]
fn settings_training_sections() {
    use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile};
    let trained = start("settings-training", Seed::Trained, Theme::Dark);
    for section in [
        Section::Goal,
        Section::Body,
        Section::Equipment,
        Section::Ranges,
        Section::Cycle,
    ] {
        let name = format!("settings-{section:?}").to_lowercase();
        draw(&trained, &name, &settings_at(Some(section)));
    }
    let settings = trained.core.settings();
    settings
        .add_equipment(&EquipmentProfile {
            name: "Casa".into(),
            is_default: false,
            items: vec![
                EquipmentItem {
                    equipment: Equipment::Dumbbell,
                    max_load: myos_core::units::Mass::from_kg(24.0),
                },
                EquipmentItem {
                    equipment: Equipment::Bands,
                    max_load: None,
                },
            ],
        })
        .expect("equipment");
    settings
        .set_range(
            myos_core::muscle::Muscle::Chest,
            myos_core::ranges::VolumeRange::from_milli(10_000, 14_000, 18_000).expect("range"),
        )
        .expect("override");
    draw(
        &trained,
        "settings-equipment-two",
        &settings_at(Some(Section::Equipment)),
    );
    draw(
        &trained,
        "settings-ranges-custom",
        &settings_at(Some(Section::Ranges)),
    );
    draw_settled(
        &trained,
        "settings-range-sheet",
        &settings_sheet(
            Section::Ranges,
            Sheet::Range(myos_core::muscle::Muscle::Chest),
        ),
    );
    draw_settled(
        &trained,
        "settings-equipment-new",
        &settings_sheet(Section::Equipment, Sheet::NewEquipment),
    );
    let fresh = start("settings-no-goal", Seed::FirstDay, Theme::Dark);
    fresh
        .core
        .settings()
        .set_goal(GoalPeriod {
            from: today(),
            goal: Goal::Recomposition,
            level: Level::Beginner,
        })
        .expect("goal");
    draw(
        &fresh,
        "settings-goal-recomposition",
        &settings_at(Some(Section::Goal)),
    );
}

#[test]
fn settings_cycle_female() {
    use myos_core::cycle::{CycleSettings, Toggle};
    use myos_core::profile::{Profile, Sex};
    let trained = start("settings-cycle", Seed::Trained, Theme::Dark);
    trained
        .core
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1994),
            sex: Some(Sex::Female),
            ..Profile::default()
        })
        .expect("profile");
    draw(&trained, "settings-index-female", &settings_at(None));
    draw(
        &trained,
        "settings-cycle-off",
        &settings_at(Some(Section::Cycle)),
    );
    draw(&trained, "cycle-screen-off", &at(Tab::Me, &[Route::Cycle]));
    trained
        .core
        .wellbeing()
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            typical_cycle_days: Some(29),
            typical_period_days: Some(5),
            ..CycleSettings::default()
        })
        .expect("tracking");
    draw(
        &trained,
        "settings-cycle-on",
        &settings_at(Some(Section::Cycle)),
    );
    draw(&trained, "cycle-screen", &at(Tab::Me, &[Route::Cycle]));
}

#[test]
fn settings_connections_and_data_signed_out() {
    let trained = start("settings-data", Seed::Trained, Theme::Dark);
    for section in [
        Section::Account,
        Section::Health,
        Section::Professionals,
        Section::Export,
        Section::DeleteAccount,
        Section::About,
    ] {
        let name = format!("settings-{section:?}-signed-out").to_lowercase();
        draw(&trained, &name, &settings_at(Some(section)));
    }
    draw_settled(
        &trained,
        "settings-link-email-sheet",
        &settings_sheet(Section::Account, Sheet::LinkEmail),
    );
    for (availability, name) in [
        (myos_app::health::HealthAvailability::Available, "available"),
        (
            myos_app::health::HealthAvailability::NotInstalled,
            "not-installed",
        ),
        (
            myos_app::health::HealthAvailability::UpdateRequired,
            "update",
        ),
        (
            myos_app::health::HealthAvailability::Restricted,
            "restricted",
        ),
    ] {
        trained.health.set(availability);
        draw(
            &trained,
            &format!("settings-health-{name}"),
            &settings_at(Some(Section::Health)),
        );
    }
    draw_settled(
        &trained,
        "settings-code-sheet",
        &settings_sheet(Section::Professionals, Sheet::Code),
    );
    trained.recorder.without_scanner();
    draw_settled(
        &trained,
        "settings-code-sheet-desktop",
        &settings_sheet(Section::Professionals, Sheet::Code),
    );
}

fn check_in(energy: u8, sleep_hours: u64) -> myos_core::wellbeing::DailyCheckIn {
    use myos_core::wellbeing::{DailyCheckIn, Score};
    DailyCheckIn {
        energy: Score::new(energy),
        mood: Score::new(4),
        stress: Score::new(2),
        soreness: Score::new(3),
        sleep_quality: Score::new(3),
        sleep: Some(std::time::Duration::from_secs(sleep_hours * 3600)),
        note: Some("Mucho trabajo".to_owned()),
        ..DailyCheckIn::new(today())
    }
}

#[test]
fn check_in_every_state() {
    use myos_core::wellbeing::{CheckInSource, DailyCheckIn};
    let trained = start("check-in", Seed::Trained, Theme::Dark);
    draw(&trained, "today-check-in-not-yet", &Nav::default());
    draw_settled(
        &trained,
        "check-in-sheet-not-yet",
        &with_sheet(Tab::Today, Sheet::CheckIn(today())),
    );
    draw(
        &trained,
        "check-in-history-empty",
        &at(Tab::Today, &[Route::CheckIns]),
    );
    let wellbeing = trained.core.wellbeing();
    // Imported sleep alone: the night from the health store.
    wellbeing
        .save_check_in(&DailyCheckIn {
            sleep: Some(std::time::Duration::from_secs(6 * 3600 + 1800)),
            source: CheckInSource::Wearable,
            ..DailyCheckIn::new(today())
        })
        .expect("imported sleep");
    draw(&trained, "today-check-in-imported", &Nav::default());
    draw_settled(
        &trained,
        "check-in-sheet-imported",
        &with_sheet(Tab::Today, Sheet::CheckIn(today())),
    );
    wellbeing.save_check_in(&check_in(4, 7)).expect("today");
    for (days_ago, energy, hours) in [(1_i64, 1_u8, 5_u64), (2, 3, 8), (4, 5, 9)] {
        let day = today()
            .checked_sub(jiff::Span::new().days(days_ago))
            .expect("day");
        wellbeing
            .save_check_in(&DailyCheckIn {
                day,
                ..check_in(energy, hours)
            })
            .expect("earlier day");
    }
    draw(&trained, "today-check-in-done", &Nav::default());
    draw_settled(
        &trained,
        "check-in-sheet-done",
        &with_sheet(Tab::Today, Sheet::CheckIn(today())),
    );
    draw(
        &trained,
        "check-in-history",
        &at(Tab::Today, &[Route::CheckIns]),
    );
    let yesterday = today().yesterday().expect("yesterday");
    let mut nav = at(Tab::Today, &[Route::CheckIns]);
    nav.open(Sheet::CheckIn(yesterday));
    draw_settled(&trained, "check-in-sheet-earlier", &nav);
}

/// A female profile with cycle tracking on.
fn tracking(name: &str) -> Harness {
    use myos_core::cycle::{CycleSettings, Toggle};
    use myos_core::profile::{Profile, Sex};
    let harness = start(name, Seed::Trained, Theme::Dark);
    harness
        .core
        .settings()
        .set_profile(&Profile {
            birth_year: Some(1994),
            sex: Some(Sex::Female),
            ..Profile::default()
        })
        .expect("profile");
    harness
        .core
        .wellbeing()
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            typical_cycle_days: Some(29),
            ..CycleSettings::default()
        })
        .expect("tracking");
    harness
}

fn days_ago(days: i64) -> jiff::civil::Date {
    today()
        .checked_sub(jiff::Span::new().days(days))
        .expect("day")
}

#[test]
fn cycle_every_state() {
    use myos_core::cycle::{Contraception, CycleContext, CycleDayLog, Flow, Period, Symptom};
    let cycle = |nav_sheet: Option<Sheet>| {
        let mut nav = at(Tab::Me, &[Route::Cycle]);
        if let Some(sheet) = nav_sheet {
            nav.open(sheet);
        }
        nav
    };
    // First cycle: nothing logged, no usual length.
    let first = tracking("cycle-first");
    draw(&first, "cycle-first", &cycle(None));
    draw_settled(
        &first,
        "cycle-period-new",
        &cycle(Some(Sheet::Period(None))),
    );
    draw_settled(
        &first,
        "cycle-day-sheet-empty",
        &cycle(Some(Sheet::CycleDay(today()))),
    );

    // One period: a forecast with low confidence, ongoing today.
    let low = tracking("cycle-low");
    let wellbeing = low.core.wellbeing();
    wellbeing
        .record_period(&Period::starting(days_ago(2)))
        .expect("period");
    let mut log = CycleDayLog::new(today());
    log.flow = Some(Flow::Medium);
    log.pain = myos_core::wellbeing::Score::new(3);
    log.symptoms = vec![Symptom::Cramps, Symptom::Fatigue];
    wellbeing.log_day(&log).expect("day log");
    draw(&low, "cycle-low-confidence", &cycle(None));
    draw_settled(
        &low,
        "cycle-day-sheet",
        &cycle(Some(Sheet::CycleDay(today()))),
    );
    draw_settled(
        &low,
        "cycle-period-saved",
        &cycle(Some(Sheet::Period(Some(days_ago(2))))),
    );
    draw_settled(
        &low,
        "cycle-context-sheet",
        &cycle(Some(Sheet::CycleContext)),
    );

    // Four cycles: the forecast and the estimated fertile window.
    let forecast = tracking("cycle-forecast");
    let wellbeing = forecast.core.wellbeing();
    for start in [100, 72, 43, 15] {
        wellbeing
            .record_period(&Period {
                end: Some(days_ago(start - 4)),
                ..Period::starting(days_ago(start))
            })
            .expect("period");
    }
    draw(&forecast, "cycle-forecast", &cycle(None));

    // Hormonal contraception: no forecast and no fertile window.
    wellbeing
        .set_cycle_context(&CycleContext {
            from: today(),
            contraception: Some(Contraception::CombinedPill),
            regularity: None,
            life_stage: None,
        })
        .expect("context");
    draw(&forecast, "cycle-no-forecast", &cycle(None));
}

#[test]
fn suggestions_every_state() {
    use myos_app::insights::Reply;
    use myos_core::plan::ResponseReason;
    let harness = start("suggestions", Seed::Suggestions, Theme::Dark);
    let open: Vec<_> = harness
        .core
        .insights()
        .suggestions()
        .data()
        .map(|cards| {
            cards
                .iter()
                .map(|card| (card.id, card.suggestion.muscle))
                .collect()
        })
        .unwrap_or_default();
    assert!(open.len() >= 4, "open suggestions");
    let missing = at(Tab::Map, &[Route::Missing]);
    draw(&harness, "today-suggestions", &Nav::default());
    draw(&harness, "missing-open", &missing);
    if let Some(muscle) = open.iter().find_map(|(_, muscle)| *muscle) {
        draw(
            &harness,
            "muscle-with-suggestion",
            &at(Tab::Map, &[Route::Muscle(muscle)]),
        );
    }
    let mut snooze = missing.clone();
    snooze.open(Sheet::Snooze(open[0].0));
    draw_settled(&harness, "suggestion-snooze-sheet", &snooze);
    let mut not_applicable = missing.clone();
    not_applicable.open(Sheet::NotApplicable(open[0].0));
    draw_settled(&harness, "suggestion-not-applicable-sheet", &not_applicable);
    // The answered tab, empty and then with each kind of answer.
    let insights = harness.core.insights();
    let tomorrow = today().tomorrow().expect("tomorrow");
    insights.answer(open[0].0, Reply::Accept).expect("accept");
    insights
        .answer(open[1].0, Reply::Ignore(None))
        .expect("ignore");
    insights
        .answer(open[2].0, Reply::SnoozeUntilDay(tomorrow))
        .expect("snooze");
    insights
        .answer(
            open[3].0,
            Reply::NotApplicable(Some(ResponseReason::TrainedElsewhere)),
        )
        .expect("not applicable");
    draw_answered(&harness, "missing-answered");
    let mut answered_why = missing.clone();
    answered_why.open(Sheet::Why(open[3].0));
    draw_settled(&harness, "why-sheet-answered", &answered_why);
    for (id, _) in &open[4..] {
        insights.answer(*id, Reply::Accept).expect("accept");
    }
    draw(&harness, "missing-all-answered", &missing);
    let fresh = start("suggestions-none", Seed::FirstDay, Theme::Dark);
    draw_answered(&fresh, "missing-answered-empty");
}

/// One render of a screen: theme, its name, the width's name, the
/// environment and the window size.
type Run = (
    Theme,
    &'static str,
    &'static str,
    myos_uikit::Environment,
    (f32, f32),
);

/// M6's answered tab (chosen by pressing it) in both themes, every width
/// and at 200 % text.
fn draw_answered(harness: &Harness, name: &str) {
    let nav = at(Tab::Map, &[Route::Missing]);
    let mut runs: Vec<Run> = Vec::new();
    for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
        for (width, size) in SIZES {
            let environment = if width == "expanded" {
                support::desktop()
            } else {
                support::phone(1.)
            };
            runs.push((theme, theme_name, width, environment, size));
        }
    }
    runs.push((
        Theme::Dark,
        "dark",
        "compact-200",
        support::phone(2.),
        (390., 844.),
    ));
    for (theme, theme_name, width, environment, size) in runs {
        set_theme(harness, theme);
        let mut test = support::window(harness, nav.clone(), environment, size);
        let tab = test
            .query(&freya_testing::find::text("Answered"))
            .all()
            .first()
            .map(freya_testing::TestingNode::center)
            .expect("the answered tab");
        test.click_at(tab);
        test.poll_n(std::time::Duration::from_millis(16), 8);
        test.sync_and_update();
        check(&mut test, &format!("{name}-{theme_name}-{width}"));
    }
    set_theme(harness, Theme::Dark);
}

#[test]
fn import_states() {
    use myos_ui::nav::ImportDraft;
    let harness = start("import", Seed::Trained, Theme::Dark);
    draw(
        &harness,
        "import-start",
        &at(Tab::Me, &[Route::Routines, Route::Import]),
    );
    let review = harness
        .core
        .imports()
        .review(include_bytes!("../../app/tests/fixtures/strong.csv").to_vec())
        .expect("a Strong export");
    let mut nav = at(Tab::Me, &[Route::Routines, Route::Import]);
    nav.set_import(ImportDraft::new(review.clone()));
    draw(&harness, "import-review", &nav);
    let mut sheet = nav.clone();
    sheet.open(Sheet::ImportMatch("Lat Pulldown (Cable)".to_owned()));
    draw_settled(&harness, "import-match", &sheet);
    let draft = ImportDraft::new(review);
    let report = harness
        .core
        .imports()
        .commit(&draft.review, &draft.chosen())
        .expect("imported");
    let mut done = at(Tab::Me, &[Route::Routines, Route::Import]);
    let mut finished = ImportDraft::new(
        harness
            .core
            .imports()
            .review(include_bytes!("../../app/tests/fixtures/strong.csv").to_vec())
            .expect("again"),
    );
    finished.report = Some(report);
    done.set_import(finished);
    draw(&harness, "import-done", &done);
}

/// Row pitches drawn now: from the sidebar's "Today" to "Map", and from
/// DB7's index "Language and region" to "Units".
fn desk_row_heights(test: &TestingRunner) -> (f32, f32) {
    let top = |label: &str| {
        test.query(&freya_testing::find::text(label))
            .all()
            .first()
            .map_or_else(
                || panic!("{label:?} is on screen"),
                |node| node.layout().area.min_y(),
            )
    };
    (
        top("Map") - top("Today"),
        top("Units") - top("Language and region"),
    )
}

#[test]
fn desktop_panels_in_both_densities() {
    use myos_app::settings::PanelDensity;
    let harness = start("density", Seed::Trained, Theme::Dark);
    let settings = harness.core.settings();
    let mut heights = Vec::new();
    for (density, density_name) in [
        (PanelDensity::Comfortable, "comfortable"),
        (PanelDensity::Compact, "compact"),
    ] {
        settings.set_panel_density(density).expect("density");
        for (theme, theme_name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
            set_theme(&harness, theme);
            for (screen, nav) in [
                ("today", at(Tab::Today, &[])),
                (
                    "settings-appearance",
                    settings_at(Some(Section::Appearance)),
                ),
            ] {
                let mut test = support::window(&harness, nav, support::desktop(), (1440., 900.));
                check(
                    &mut test,
                    &format!("density-{density_name}-{screen}-{theme_name}-expanded"),
                );
                if screen == "settings-appearance" && theme == Theme::Dark {
                    assert!(
                        test.query(&freya_testing::find::text(
                            if density == PanelDensity::Compact {
                                "Compact"
                            } else {
                                "Comfortable"
                            }
                        ))
                        .count()
                            > 0,
                        "DB7 names the density in force"
                    );
                    heights.push(desk_row_heights(&test));
                }
            }
        }
    }
    set_theme(&harness, Theme::Dark);
    let (comfortable, compact) = (heights[0], heights[1]);
    assert!(
        compact.0 < comfortable.0 && compact.1 < comfortable.1,
        "compact rows are tighter: {comfortable:?} then {compact:?}"
    );
    // A phone ignores the setting: its rows are the same as comfortable.
    let mut phone = support::window(
        &harness,
        settings_at(None),
        support::phone(1.),
        (390., 844.),
    );
    check(&mut phone, "density-compact-settings-index-dark-compact");
    let mut sheet = support::window(
        &harness,
        settings_sheet(Section::Appearance, Sheet::Density),
        {
            let mut environment = support::desktop();
            environment.reduced_motion = true;
            environment
        },
        (1440., 900.),
    );
    check(&mut sheet, "density-sheet-dark-expanded");
    settings
        .set_panel_density(PanelDensity::Comfortable)
        .expect("back");
}

#[test]
fn search_and_shortcuts_sheets() {
    let harness = start("search-sheets", Seed::Routines, Theme::Dark);
    draw_settled(
        &harness,
        "search-empty",
        &with_sheet(Tab::Today, Sheet::Search),
    );
    draw_settled(
        &harness,
        "shortcuts-list",
        &settings_sheet(Section::Appearance, Sheet::Shortcuts),
    );
}

#[test]
fn settings_week_start_moves_the_weekly_notices() {
    let trained = start("settings-week-start", Seed::Trained, Theme::Dark);
    let settings = trained.core.settings();
    let mut preferences = settings
        .view()
        .data()
        .expect("preferences")
        .preferences
        .clone();
    preferences.week_start = Some(jiff::civil::Weekday::Sunday);
    settings.set_preferences(&preferences).expect("saved");
    draw(
        &trained,
        "settings-language-week-sunday",
        &settings_at(Some(Section::Language)),
    );
    let mut test = support::window(
        &trained,
        settings_at(Some(Section::Notifications)),
        support::phone(1.),
        (390., 1400.),
    );
    test.poll_n(std::time::Duration::from_millis(16), 8);
    test.sync_and_update();
    let texts = test.find_many(|node, _| node.text());
    assert!(
        texts.iter().any(|text| text.starts_with("Sunday at 8:00")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Saturday at 8:00")),
        "{texts:?}"
    );
    check(&mut test, "settings-notifications-week-sunday");
}
