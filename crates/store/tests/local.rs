//! Preferences, share links, reminders and attachments.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use jiff::Timestamp;
use jiff::civil::{Time, Weekday};
use myos_core::id::Id;
use myos_core::profile::Preferences;
use myos_core::reminder::{
    NotificationKind, NotificationSet, Reminder, ReminderKind, Schedule, all_notifications,
};
use myos_core::routine::{
    BlockKind, Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem, ShareMode,
};
use myos_core::units::Mass;
use myos_store::{AttachmentOwner, Category, DatabaseKey, Entity, Error, Store};
use uuid::Uuid;

fn store() -> Store {
    Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap()
}

#[test]
fn notifications_default_to_all_and_round_trip() {
    let mut store = store();
    let preferences = store.preferences().unwrap();
    assert_eq!(preferences.notifications, all_notifications());
    assert!(!preferences.gym_mode);
    let quiet = Preferences {
        notifications: NotificationSet::EMPTY.with(NotificationKind::SyncProblems),
        gym_mode: true,
        ..Preferences::default()
    };
    store.set_preferences(&quiet).unwrap();
    assert_eq!(store.preferences().unwrap(), quiet);
}

fn content() -> RoutineContent {
    RoutineContent {
        days: vec![RoutineDay {
            id: myos_core::id::Id::generate(),
            name: "A".to_owned(),
            weekdays: myos_core::routine::Weekdays::default(),
            blocks: vec![RoutineBlock {
                kind: BlockKind::Single,
                rest: None,
                items: vec![RoutineItem {
                    id: Id::generate(),
                    exercise: Id::generate(),
                    sets: 3,
                    reps: Some((6, 8)),
                    effort: None,
                    rest: None,
                    load: Mass::from_kg(80.0),
                    progression: Progression::LinearLoad,
                    step: Mass::from_kg(2.5),
                    note: None,
                }],
            }],
        }],
    }
}

#[test]
fn share_links_hand_out_the_routine_and_can_be_revoked() {
    let mut store = store();
    let routine = store.create_routine("Fuerza", &content()).unwrap();
    let (link, token) = store
        .share_routine(routine, ShareMode::Follow, false, None)
        .unwrap();
    assert_eq!(format!("{token:?}"), "ShareToken(..)");
    let now = Timestamp::now();
    let shared = store.shared_content(link, now).unwrap();
    let item = &shared.days[0].blocks[0].items[0];
    assert_eq!((item.load, item.step, item.sets), (None, None, 3));
    let (with_loads, _) = store
        .share_routine(routine, ShareMode::Copy, true, None)
        .unwrap();
    assert_eq!(
        store.shared_content(with_loads, now).unwrap(),
        content_of(&store, routine)
    );
    let links = store.routine_shares(routine).unwrap();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|(_, share)| share.is_active(now)));
    store.revoke_share(link).unwrap();
    assert!(matches!(
        store.shared_content(link, now),
        Err(Error::NotFound(_))
    ));
    assert!(store.revoke_share(link).is_err());
    // Expiry in the past is refused.
    assert!(
        store
            .share_routine(routine, ShareMode::Copy, true, Some(Timestamp::UNIX_EPOCH))
            .is_err()
    );
    assert!(
        store
            .pending_outbox(100)
            .unwrap()
            .iter()
            .any(|entry| entry.entity == Some(Entity::RoutineShare))
    );
}

fn content_of(store: &Store, routine: myos_core::routine::RoutineId) -> RoutineContent {
    store.routine(routine).unwrap().content
}

#[test]
fn reminders_store_their_schedule_as_a_rule() {
    let mut store = store();
    let at = Time::new(7, 30, 0, 0).unwrap();
    let weekly = Reminder {
        kind: ReminderKind::Workout,
        schedule: Schedule::Weekly {
            days: vec![Weekday::Monday, Weekday::Thursday],
            at,
        },
        enabled: true,
    };
    assert_eq!(
        weekly.schedule.to_rule().unwrap(),
        "FREQ=WEEKLY;BYDAY=MO,TH;BYHOUR=7;BYMINUTE=30"
    );
    let id = store.add_reminder(&weekly).unwrap();
    let period = Reminder {
        kind: ReminderKind::PeriodSoon,
        schedule: Schedule::BeforePeriod { days: 2, at },
        enabled: false,
    };
    store.add_reminder(&period).unwrap();
    assert_eq!(
        store
            .reminders()
            .unwrap()
            .into_iter()
            .map(|(_, r)| r)
            .collect::<Vec<_>>(),
        [weekly.clone(), period]
    );
    let daily = Reminder {
        schedule: Schedule::Daily(at),
        ..weekly
    };
    store.update_reminder(id, &daily).unwrap();
    assert_eq!(store.reminders().unwrap()[0].1, daily);
    store.delete_reminder(id).unwrap();
    assert_eq!(store.reminders().unwrap().len(), 1);
    // Reminders are local: nothing queued.
    assert_eq!(store.pending_outbox(10).unwrap(), []);
    let empty = Reminder {
        kind: ReminderKind::Workout,
        schedule: Schedule::Weekly { days: vec![], at },
        enabled: true,
    };
    assert!(matches!(
        store.add_reminder(&empty),
        Err(Error::Schedule(_))
    ));
}

#[test]
fn attachments_are_stored_once_and_checked() {
    let mut store = store();
    let owner = AttachmentOwner {
        entity: Entity::Meal,
        id: Uuid::now_v7(),
    };
    let photo = vec![7_u8; 1_000];
    let first = store.add_attachment(owner, "image/jpeg", &photo).unwrap();
    let second = store.add_attachment(owner, "image/jpeg", &photo).unwrap();
    let listed = store.attachments_of(owner).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].size, 1_000);
    assert_eq!(store.attachment_bytes(first).unwrap(), photo);
    store.delete_attachment(first).unwrap();
    // Still referenced by the second.
    assert_eq!(store.attachment_bytes(second).unwrap(), photo);
    store.delete_attachment(second).unwrap();
    assert!(store.attachment_bytes(second).is_err());
    assert!(store.add_attachment(owner, "jpeg", &photo).is_err());
    assert!(store.add_attachment(owner, "image/jpeg", &[]).is_err());
}

#[test]
fn professionals_keep_notes_about_clients() {
    let mut store = store();
    let client = Uuid::now_v7();
    let session = AttachmentOwner {
        entity: Entity::WorkoutSession,
        id: Uuid::now_v7(),
    };
    let general = store
        .add_client_note(client, None, "Lesión de hombro")
        .unwrap();
    store
        .add_client_note(client, Some(session), "Buena técnica")
        .unwrap();
    let notes = store.client_notes(client).unwrap();
    assert_eq!(notes.len(), 2);
    assert!(notes.iter().any(|(_, note)| note.about == Some(session)));
    store.update_client_note(general, "Hombro mejor").unwrap();
    store.delete_client_note(general).unwrap();
    assert_eq!(store.client_notes(client).unwrap().len(), 1);
    assert!(store.add_client_note(client, None, "").is_err());
    // Never exportable as client data: its own category.
    assert_eq!(
        Entity::ClientNote.category(),
        myos_store::Category::Practice
    );
    assert!(!myos_store::Category::Practice.shareable());
}

fn quick_meal(store: &mut Store, note: &str) -> Uuid {
    meal_on(store, jiff::civil::date(2026, 11, 18), note)
}

fn meal_on(store: &mut Store, day: jiff::civil::Date, note: &str) -> Uuid {
    use myos_core::diet::{Meal, MealContent, PortionSize, ProteinLevel};
    let meal = Meal {
        eaten_at: Timestamp::from_second(1_795_000_000).unwrap(),
        day,
        slot: None,
        plan_meal: None,
        content: MealContent::Quick {
            size: PortionSize::Medium,
            protein: ProteinLevel::High,
        },
        note: Some(note.to_owned()),
    };
    store.log_meal(&meal, 0).unwrap().uuid()
}

#[test]
fn deleting_a_row_drops_its_attachments_and_unused_bytes() {
    let mut store = store();
    let lunch = quick_meal(&mut store, "lunch");
    let dinner = quick_meal(&mut store, "dinner");
    let photo = vec![9_u8; 2_000];
    let shared = vec![3_u8; 500];
    let owner = |id| AttachmentOwner {
        entity: Entity::Meal,
        id,
    };
    let lunch_photo = store
        .add_attachment(owner(lunch), "image/jpeg", &photo)
        .unwrap();
    let lunch_shared = store
        .add_attachment(owner(lunch), "image/png", &shared)
        .unwrap();
    let dinner_shared = store
        .add_attachment(owner(dinner), "image/png", &shared)
        .unwrap();

    // Exported with the diet category, bytes included.
    let export = store.export_category(Category::Diet).unwrap();
    assert_eq!(export.attachments.len(), 3);
    assert!(export.attachments.iter().any(|file| file.bytes == photo));
    let table = export.tables.last().unwrap();
    assert_eq!((table.name, table.rows), ("attachment", 3));

    store.delete_meal(lunch.into()).unwrap();
    assert_eq!(store.attachments_of(owner(lunch)).unwrap(), []);
    assert!(matches!(
        store.attachment_bytes(lunch_photo),
        Err(Error::NotFound(_))
    ));
    assert!(store.attachment_bytes(lunch_shared).is_err());
    // The other meal still uses the same bytes.
    assert_eq!(store.attachment_bytes(dinner_shared).unwrap(), shared);

    assert_eq!(store.delete_category(Category::Diet).unwrap(), 1);
    assert_eq!(store.attachments_of(owner(dinner)).unwrap(), []);
    assert!(store.attachment_bytes(dinner_shared).is_err());
    assert_eq!(
        store
            .export_category(Category::Diet)
            .unwrap()
            .attachments
            .len(),
        0
    );
}

#[test]
fn an_export_of_a_period_keeps_dated_rows_from_its_first_day() {
    let mut store = store();
    let old = meal_on(&mut store, jiff::civil::date(2026, 8, 1), "old");
    meal_on(&mut store, jiff::civil::date(2026, 11, 18), "recent");
    store
        .add_attachment(
            AttachmentOwner {
                entity: Entity::Meal,
                id: old,
            },
            "image/png",
            &[1, 2, 3],
        )
        .unwrap();
    let rows = |export: &myos_store::CategoryExport, name: &str| {
        export
            .tables
            .iter()
            .find(|table| table.name == name)
            .map(|table| (table.rows, table.csv.clone()))
            .unwrap()
    };
    let all = store.export_category_since(Category::Diet, None).unwrap();
    assert_eq!(all, store.export_category(Category::Diet).unwrap());
    assert_eq!(rows(&all, "meal").0, 2);
    assert_eq!(all.attachments.len(), 1);
    let recent = store
        .export_category_since(Category::Diet, Some(jiff::civil::date(2026, 11, 1)))
        .unwrap();
    let (count, csv) = rows(&recent, "meal");
    assert_eq!(count, 1);
    assert!(csv.contains("recent") && !csv.contains("old"));
    assert_eq!(recent.attachments, [], "the old meal's photo stays out");
    assert_eq!(
        store.first_history_day(Category::Diet).unwrap(),
        Some(jiff::civil::date(2026, 8, 1))
    );
    assert_eq!(store.first_history_day(Category::Cycle).unwrap(), None);
}
