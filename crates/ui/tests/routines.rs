//! Routines end to end over a real database: a routine built in the
//! editor with two days and a superset, reordered and saved; unsaved
//! changes asked about before leaving; a day started from the list and its
//! sets tied to the routine's items; sharing a routine and turning the link
//! off, and a professional's routine added from the list, against a small
//! loopback server.

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya::prelude::{Key, NamedKey};
use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_api::account::AccountInfo;
use myos_api::auth::{SignedIn, TokenPair};
use myos_api::common::{Bytes, Secret};
use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_api::shares::{ShareLimit, ShareUses};
use myos_app::Observable;
use myos_app::state::Action;
use myos_app::training::RoutineOrigin;
use myos_core::profile::Theme;
use myos_core::routine::BlockKind;
use myos_ui::nav::{Nav, Route, Tab};
use myos_ui::platform::Recorded;
use support::{Seed, exercise, start, start_with_server};

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

fn shows(test: &TestingRunner, label: &str) -> bool {
    test.query(&find::text(label)).count() > 0
}

fn press(test: &mut TestingRunner, label: &str) {
    press_nth(test, label, 0);
}

/// Press the `nth` text reading `label` (a dialog's confirm repeats the
/// action's name).
fn press_nth(test: &mut TestingRunner, label: &str, nth: usize) {
    // Below the fold (a sheet's last actions): scroll it into view first.
    for _ in 0..12 {
        let center = test
            .query(&find::text(label))
            .all()
            .get(nth)
            .map(freya_testing::TestingNode::center);
        match center {
            Some(at) if at.y > 700. => test.scroll_at((at.x, 400.), (0., -150.)),
            Some(at) if at.y < 40. => test.scroll_at((at.x, 400.), (0., 150.)),
            _ => break,
        }
        settle(test);
    }
    let found = test.query(&find::text(label)).all();
    let texts = test.find_many(|node, _| node.text());
    let at = found.get(nth).map_or_else(
        || panic!("{label:?} #{nth} is on screen: {texts:?}"),
        freya_testing::TestingNode::center,
    );
    test.click_at(at);
    settle(test);
}

/// Write the window as `<name>.png` when `MYOS_UI_SNAPSHOT` is set.
fn snap(test: &mut TestingRunner, name: &str) {
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), test.render().as_bytes())
            .expect("snapshot");
    }
}

fn routines_nav() -> Nav {
    let mut nav = Nav::default();
    nav.open_routines();
    nav
}

#[test]
fn a_routine_with_two_days_and_a_superset_is_built_reordered_and_saved() {
    let harness = start("routine-editor", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, routines_nav(), support::phone(1.), (390., 844.));
    assert!(shows(&test, "No routines yet"), "the list starts empty");
    press(&mut test, "Create");
    assert!(shows(&test, "New routine"), "the editor opened");

    press(&mut test, "Save");
    assert!(
        shows(&test, "Give the routine a name."),
        "a missing name is shown at the field"
    );
    assert!(shows(&test, "This day has no exercises yet."));

    press(&mut test, "Push / Pull / Legs");
    test.write_text("Test PPL");
    settle(&mut test);

    press(&mut test, "Add exercise");
    for name in ["Dominada", "Elevación lateral", "Peso muerto rumano"] {
        press(&mut test, name);
    }
    press(&mut test, "Add 3 exercises");
    assert!(shows(&test, "Elevación lateral"), "back in the editor");

    // A second day with a bench press.
    press(&mut test, "Day");
    assert!(shows(&test, "Day B"), "day B added and shown");
    press(&mut test, "Add exercise");
    press(&mut test, "Press de banca");
    press(&mut test, "Add 1 exercise");

    // Day A: lateral raise and RDL as a superset, the pull-up after them.
    press(&mut test, "Day A");
    press(&mut test, "Elevación lateral");
    press(&mut test, "Superset with the next one");
    press(&mut test, "Done");
    assert!(
        shows(&test, "Superset"),
        "the superset is marked: {:?}",
        test.find_many(|node, _| node.text())
    );
    press(&mut test, "Dominada");
    press(&mut test, "Move down");
    press(&mut test, "Done");

    press(&mut test, "Save");
    let training = harness.core.training();
    let list = training.routine_list().data().cloned().expect("saved");
    let card = list.cards.first().expect("one routine").clone();
    assert_eq!(card.name, "Test PPL");
    assert!(shows(&test, "Test PPL"), "back on the list");
    let content = training
        .routine(card.id)
        .data()
        .cloned()
        .expect("routine")
        .routine
        .content;
    assert_eq!(content.days.len(), 2);
    let day_a: Vec<(BlockKind, Vec<_>)> = content.days[0]
        .blocks
        .iter()
        .map(|block| {
            (
                block.kind,
                block.items.iter().map(|item| item.exercise).collect(),
            )
        })
        .collect();
    assert_eq!(
        day_a,
        [
            (
                BlockKind::Superset,
                vec![exercise(support::LATERAL), exercise(support::RDL)]
            ),
            (BlockKind::Single, vec![exercise(support::PULL_UP)]),
        ],
        "superset first, the pull-up moved past it"
    );
    assert_eq!(content.days[1].items().count(), 1);
}

/// Let a sheet slide in, or out and the next one in: a press lands where
/// its controls end up.
fn slide(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 70);
    test.sync_and_update();
}

/// Press the control named `name` for assistive technology.
fn press_named(test: &mut TestingRunner, name: &str) {
    let at = test
        .find_many(|node, element| {
            (element.accessibility().builder.label() == Some(name)).then(|| node.center())
        })
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("a control named {name:?}"));
    test.click_at(at);
    settle(test);
}

#[test]
fn how_an_exercise_is_done_shows_while_building_a_routine_and_loses_nothing() {
    let harness = start("routine-guide", Seed::Trained, Theme::Dark);
    let mut test = support::window(&harness, routines_nav(), support::phone(1.), (390., 844.));
    press(&mut test, "Create");
    press(&mut test, "Add exercise");
    press(&mut test, "Dominada");
    snap(&mut test, "flow-guide-picker");
    press_named(&mut test, "How it's done");
    snap(&mut test, "flow-guide-over-picker");
    assert!(shows(&test, "Done"), "the guide is over the list");
    press(&mut test, "Done");
    assert!(!shows(&test, "Done"), "the guide closed");
    assert!(
        shows(&test, "Add 1 exercise"),
        "only the marked exercise is still marked"
    );
    press(&mut test, "Add 1 exercise");

    // From the exercise's own sheet, and back to it.
    press(&mut test, "Dominada");
    slide(&mut test);
    snap(&mut test, "flow-guide-item");
    press(&mut test, "How");
    snap(&mut test, "flow-guide-over-item");
    assert!(
        !shows(&test, "Remove from the day"),
        "the guide took its place"
    );
    test.press_key(Key::Named(NamedKey::Escape));
    slide(&mut test);
    snap(&mut test, "flow-guide-back-to-item");
    assert!(shows(&test, "How"), "back in the exercise's sheet");
    press(&mut test, "Done");
    assert!(shows(&test, "Dominada"), "back in the editor");
}

#[test]
fn unsaved_changes_are_asked_about_before_leaving_the_editor() {
    let harness = start("routine-discard", Seed::Routines, Theme::Dark);
    let mut test = support::window(&harness, routines_nav(), support::phone(1.), (390., 844.));
    press_nth(&mut test, "Empuje / Tirón / Piernas", 1);
    press(&mut test, "Edit");
    press(&mut test, "Day");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    assert!(shows(&test, "Discard your changes?"), "back asks first");
    press(&mut test, "Keep editing");
    assert!(shows(&test, "Edit routine"), "still editing");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    press(&mut test, "Discard");
    assert!(shows(&test, "Routines"), "back on the list");
    let training = harness.core.training();
    let list = training.routine_list().data().cloned().expect("list");
    let own = list
        .cards
        .iter()
        .find(|card| card.origin == RoutineOrigin::Own)
        .expect("own routine");
    assert_eq!(own.days.len(), 3, "nothing was saved");
}

#[test]
fn a_day_started_from_the_list_plans_its_items_and_ties_the_sets() {
    let harness = start("routine-day", Seed::Routines, Theme::Dark);
    let mut test = support::window(&harness, routines_nav(), support::phone(1.), (390., 844.));
    assert!(
        shows(&test, "ACTIVE · WEEK 1"),
        "the routine trained last is active"
    );
    assert!(shows(&test, "Next up: B"), "after day A comes B");
    press(&mut test, "Start B · Tirón");
    let training = harness.core.training();
    let live = training
        .live_session()
        .expect("read")
        .expect("a session started");
    let day = support::own_routine().days[1].clone();
    assert_eq!(live.routine_day, Some(day.id), "it follows day B");
    assert!(shows(&test, "Tirón"), "the day names the session");
    assert!(shows(&test, "EXERCISE 1 OF 3"), "the day's three exercises");
    assert!(shows(
        &test,
        "Do 4 sets of 6 to 8 reps. Stop when you feel you could do 2 more. Rest 2 min between sets."
    ));
    assert!(
        shows(&test, "Agarre prono, bajada controlada"),
        "the item's note"
    );

    press(&mut test, "Set done");
    let view = training
        .session(live.id, live.day)
        .data()
        .cloned()
        .expect("session");
    let plan = view.plan.expect("a planned day");
    assert_eq!(plan.items[0].done, 1, "the set counts for its item");
    let alarm = harness
        .recorder
        .calls()
        .into_iter()
        .find_map(|call| match call {
            Recorded::RestAlarm(alarm) => Some(alarm),
            _ => None,
        })
        .expect("rest alarm");
    let rest = alarm.at.duration_since(harness.core.now());
    assert!(
        rest.as_secs() > 100 && rest.as_secs() <= 120,
        "the item's two minutes of rest, not the default"
    );

    press(&mut test, "Finish");
    press_nth(&mut test, "Finish", 1);
    assert!(
        shows(&test, "B · Tirón"),
        "the summary shows the routine day"
    );
    assert!(shows(&test, "1 of 10 sets"), "and how much of it was done");
}

/// `(method path, body)` of every request.
type Requests = Arc<Mutex<Vec<(String, String)>>>;

fn answer(path: &str) -> (u16, String) {
    let body = if path.ends_with("/v1/auth/email/verify") {
        serde_json::to_string(&SignedIn {
            tokens: TokenPair {
                access_token: Secret("access".into()),
                access_expires_in_s: 3_600,
                refresh_token: Secret("refresh".into()),
                refresh_expires_in_s: 86_400,
                session_id: uuid::Uuid::from_u128(7),
            },
            account: AccountInfo {
                user_id: uuid::Uuid::from_u128(8),
                account_key: Bytes(vec![3; 32]),
                id_epoch: 1,
                created_at_ms: 0,
                deletion_due_at_ms: None,
            },
            created: false,
        })
    } else if path.starts_with("GET /v1/shares/") && path.ends_with("/uses") {
        serde_json::to_string(&ShareUses {
            uses: 2,
            max_uses: None,
        })
    } else if path.starts_with("PUT /v1/shares/") || path.contains("/accept") {
        return (204, String::new());
    } else if path == "GET /v1/deliveries" {
        let content = myos_store::transfer::routine_to_bytes(&support::own_routine())
            .expect("routine encodes");
        serde_json::to_string(&vec![DeliveryInfo {
            deliver_at_ms: None,
            follow: false,
            id: uuid::Uuid::from_u128(0x6000),
            professional_id: uuid::Uuid::from_u128(0x5000),
            client_id: uuid::Uuid::from_u128(8),
            kind: DeliveryKind::Routine,
            title: "Hipertrofia de Marta".into(),
            content: Bytes(content),
            about_entity: None,
            about_id: None,
            state: DeliveryState::Pending,
            created_at_ms: 0,
            answered_at_ms: None,
        }])
    } else {
        return (500, String::new());
    };
    (200, body.expect("answers serialize"))
}

fn serve() -> (String, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let requests = Requests::default();
    let seen = Arc::clone(&requests);
    std::thread::Builder::new()
        .name("myos-test-server".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                reader.read_line(&mut line).expect("request line");
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_owned();
                let path = parts.next().unwrap_or_default().to_owned();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("header");
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("body");
                let request = format!("{method} {path}");
                seen.lock()
                    .expect("lock")
                    .push((request.clone(), String::from_utf8_lossy(&body).into_owned()));
                let (status, reply) = answer(&request);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n",
                    reply.len()
                );
                let _closed = stream
                    .write_all(head.as_bytes())
                    .and_then(|()| stream.write_all(reply.as_bytes()));
            }
        })
        .expect("server thread");
    (base, requests)
}

fn signed_in(name: &str) -> (support::Harness, Requests) {
    let (base, requests) = serve();
    let harness = start_with_server(name, Seed::Routines, Theme::Dark, &base);
    let action = Observable::new(Action::Idle);
    harness
        .core
        .verify_email_code("ana@example.com".into(), "K7QM-2XPA".into(), &action);
    assert_eq!(action.get(), Action::Done, "signed in");
    (harness, requests)
}

fn own_routine(harness: &support::Harness) -> myos_core::routine::RoutineId {
    harness
        .core
        .training()
        .routine_list()
        .data()
        .and_then(|view| {
            view.cards
                .iter()
                .find(|card| card.origin == RoutineOrigin::Own)
                .map(|card| card.id)
        })
        .expect("own routine")
}

#[test]
fn sharing_needs_an_account() {
    let harness = start("routine-share-out", Seed::Routines, Theme::Dark);
    let routine = own_routine(&harness);
    let mut nav = routines_nav();
    nav.push(Route::RoutineShare(routine));
    let test = support::window(&harness, nav, support::phone(1.), (390., 844.));
    assert!(shows(&test, "Sign in to share"));
    assert!(!shows(&test, "Create link"));
}

#[test]
fn a_shared_link_is_shown_once_copied_limited_and_turned_off() {
    let (harness, requests) = signed_in("routine-share");
    let routine = own_routine(&harness);
    let mut nav = routines_nav();
    nav.push(Route::RoutineShare(routine));
    let mut test = support::window(&harness, nav, support::phone(1.), (390., 844.));
    snap(&mut test, "routine-share-dark-compact");
    press(&mut test, "Follow your routine");
    press(&mut test, "Create link");
    snap(&mut test, "routine-share-created-dark-compact");
    let shares = harness
        .core
        .sharing()
        .shares(routine)
        .data()
        .cloned()
        .expect("one share");
    assert_eq!(shares.len(), 1);
    assert!(shows(&test, "Share link"), "the link is shown");
    press(&mut test, "Copy");
    press(&mut test, "Share link");
    let calls = harness.recorder.calls();
    let copied = calls
        .iter()
        .find_map(|call| match call {
            Recorded::Copied(url) => Some(url.clone()),
            _ => None,
        })
        .expect("copied");
    assert!(copied.starts_with("https://myos.example/r/"), "{copied}");
    assert!(calls.iter().any(|call| matches!(
        call,
        Recorded::SharedLink(subject, url) if subject == "Empuje / Tirón / Piernas" && *url == copied
    )));

    test.wait_until(Duration::from_secs(5), |test| {
        test.query(&find::text("Used by 2 accounts")).count() > 0
    });
    assert!(
        shows(&test, "Used by 2 accounts"),
        "uses read from the server"
    );
    snap(&mut test, "routine-share-links-dark-compact");
    press(&mut test, "5 uses");
    let limited = requests
        .lock()
        .expect("lock")
        .iter()
        .find(|(request, _)| request.starts_with("PUT /v1/shares/"))
        .map(|(_, body)| body.clone())
        .expect("limit sent");
    let limit: ShareLimit = serde_json::from_str(&limited).expect("limit body");
    assert_eq!(limit.max_uses, Some(5));

    // The copy's toast leaves before the button under it is pressed.
    test.wait_until(Duration::from_secs(10), |test| {
        test.query(&find::text("Link copied")).count() == 0
    });
    press(&mut test, "Turn off");
    assert!(
        shows(&test, "Turn off this link?"),
        "{:?}",
        test.find_many(|node, _| node.text())
    );
    let last = test.query(&find::text("Turn off")).count() - 1;
    press_nth(&mut test, "Turn off", last);
    let shares = harness
        .core
        .sharing()
        .shares(routine)
        .data()
        .cloned()
        .expect("share");
    assert!(shares[0].1.revoked_at.is_some(), "revoked");
    assert!(shows(&test, "Turned off"));
}

#[test]
fn a_professionals_routine_is_added_from_the_list() {
    let (harness, requests) = signed_in("routine-delivery");
    let mut test = support::window(&harness, routines_nav(), support::phone(1.), (390., 844.));
    press(&mut test, "Assigned");
    test.wait_until(Duration::from_secs(5), |test| {
        test.query(&find::text("Hipertrofia de Marta")).count() > 0
    });
    assert!(shows(&test, "WAITING FOR YOU"));
    snap(&mut test, "routines-assigned-pending-dark-compact");
    press(&mut test, "Add");
    test.wait_until(Duration::from_secs(5), |test| {
        test.query(&find::text("WAITING FOR YOU")).count() == 0
            || test.query(&find::text("Hipertrofia de Marta")).count() > 1
    });
    assert!(
        requests
            .lock()
            .expect("lock")
            .iter()
            .any(|(request, _)| request.ends_with("/accept")),
        "the server was told"
    );
    let list = harness
        .core
        .training()
        .routine_list()
        .data()
        .cloned()
        .expect("list");
    assert!(list.cards.iter().any(|card| {
        card.name == "Hipertrofia de Marta" && card.origin == RoutineOrigin::Professional
    }));
    let _ = Tab::Me;
}

#[test]
fn weekdays_set_in_the_editor_plan_the_day_and_lead_hoy() {
    let harness = start("routine-weekdays", Seed::Routines, Theme::Dark);
    let mut test = support::window(&harness, routines_nav(), support::phone(1.), (390., 844.));
    press_nth(&mut test, "Empuje / Tirón / Piernas", 1);
    press(&mut test, "Edit");
    // Day A (Empuje, shown first) is planned on Monday: add Thursday, drop
    // Monday.
    press(&mut test, "Thu");
    press(&mut test, "Mon");
    assert!(shows(
        &test,
        "Marked on your week; on another day the next one in order comes up."
    ));
    press(&mut test, "Save");
    let training = harness.core.training();
    let list = training.routine_list().data().cloned().expect("list");
    let own = list
        .cards
        .iter()
        .find(|card| card.origin == RoutineOrigin::Own)
        .expect("own routine");
    let thursday: myos_core::routine::Weekdays =
        myos_core::routine::Weekdays::default().with(jiff::civil::Weekday::Thursday);
    assert_eq!(own.days[0].weekdays, thursday, "saved with the routine");

    // Hoy (a Wednesday) leads with Tirón, planned for today, and the week
    // plans Thursday and Friday ahead.
    let focus = harness.core.plan().today_focus().data().cloned();
    let Some(myos_app::plan::TodayFocus::Own(day)) = focus else {
        panic!("the own routine leads Hoy: {focus:?}");
    };
    assert_eq!(day.name, "Tirón");
    assert!(day.planned.contains(jiff::civil::Weekday::Thursday));
    assert!(!day.planned.contains(jiff::civil::Weekday::Monday));
    let mut hoy = support::window(&harness, Nav::default(), support::phone(1.), (390., 844.));
    settle(&mut hoy);
    assert!(shows(&hoy, "Day B · Tirón") && shows(&hoy, "Start Day B · Tirón"));
}

#[test]
fn the_editor_comes_back_with_its_unsaved_changes_after_a_restart() {
    let harness = start("routine-restore", Seed::Routines, Theme::Dark);
    let routine = own_routine(&harness);
    let stored = harness
        .core
        .training()
        .routine(routine)
        .data()
        .cloned()
        .expect("routine")
        .routine;
    let mut nav = routines_nav();
    nav.edit(myos_ui::nav::EditorDraft::new(
        Some(routine),
        stored.name.clone(),
        stored.content,
    ));
    if let Some(draft) = nav.editor_mut() {
        draft.name = "PPL de invierno".to_owned();
        draft.content.days.truncate(2);
    }
    // What the shell stores and hands back when the app starts again.
    let restored = Nav::decode(&nav.encode());
    let mut test = support::window(&harness, restored, support::phone(1.), (390., 844.));
    assert!(shows(&test, "Edit routine"), "the editor is open");
    assert!(shows(&test, "PPL de invierno"), "with the name typed");
    assert!(!shows(&test, "C · Piernas"), "and the day removed");
    test.press_key(Key::Named(NamedKey::Escape));
    settle(&mut test);
    assert!(shows(&test, "Discard your changes?"), "still unsaved");
}

#[test]
fn the_desktop_editor_renames_the_routine_in_its_title() {
    let harness = start("routine-desk-title", Seed::Routines, Theme::Dark);
    let mut environment = support::desktop();
    environment.reduced_motion = true;
    let mut test = support::window(&harness, routines_nav(), environment, (1440., 900.));
    settle(&mut test);
    // The row under "Your routines" (the active routine's card leads).
    press_nth(&mut test, "Empuje / Tirón / Piernas", 1);
    assert_eq!(
        test.query(&find::text("Empuje / Tirón / Piernas")).count(),
        3,
        "the active card, the list row and the editor's title"
    );
    assert!(!shows(&test, "Name"), "DB2 has no separate name field");
    snap(&mut test, "flow-routine-desk-title");
    assert!(
        shows(&test, "Share"),
        "Compartir beside the title: {:?}",
        test.find_many(|node, _| node.text())
    );
    // Empty the title and save: the name is still required.
    press_nth(&mut test, "Empuje / Tirón / Piernas", 2);
    test.press_key(Key::Named(NamedKey::End));
    for _ in 0..30 {
        test.press_key(Key::Named(NamedKey::Backspace));
    }
    settle(&mut test);
    press(&mut test, "Save");
    assert!(
        shows(&test, "Give the routine a name."),
        "the empty name is shown under the title"
    );
    snap(&mut test, "flow-routine-desk-title-empty");
    press(&mut test, "New routine");
    test.write_text("Torso y piernas");
    settle(&mut test);
    press(&mut test, "Save");
    let list = harness
        .core
        .training()
        .routine_list()
        .data()
        .cloned()
        .expect("list");
    assert!(
        list.cards.iter().any(|card| card.name == "Torso y piernas"),
        "renamed: {:?}",
        list.cards.iter().map(|card| &card.name).collect::<Vec<_>>()
    );
    assert!(!shows(&test, "Give the routine a name."));
}

#[test]
fn an_exercise_is_added_to_a_routine_day_from_its_desktop_sheet() {
    let harness = start("routine-add-exercise", Seed::Routines, Theme::Dark);
    let routine = own_routine(&harness);
    let mut environment = support::desktop();
    environment.reduced_motion = true;
    let mut nav = Nav::default();
    nav.select(Tab::Progress);
    nav.push(Route::Exercise(exercise(support::LATERAL)));
    let mut test = support::window(&harness, nav, environment, (1440., 900.));
    settle(&mut test);
    press(&mut test, "Add to routine");
    assert!(
        shows(&test, "EMPUJE / TIRÓN / PIERNAS"),
        "the own routine is listed"
    );
    snap(&mut test, "flow-exercise-add-to-routine");
    press(&mut test, "A · Empuje");
    assert!(
        !shows(&test, "EMPUJE / TIRÓN / PIERNAS"),
        "the sheet closed"
    );
    let view = harness
        .core
        .training()
        .routine(routine)
        .data()
        .cloned()
        .expect("routine");
    let day = &view.routine.content.days[0];
    let last = day.blocks.last().expect("a block");
    assert_eq!(last.items.len(), 1);
    assert_eq!(last.items[0].exercise, exercise(support::LATERAL));
    assert_eq!(last.items[0].reps, Some((8, 12)), "the usual targets");
}
