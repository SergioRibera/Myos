//! Sync between devices through an in-memory server that follows the
//! server rules: one revision per row version, LWW on `(hlc, node)`, deletes
//! win unless restored, receipts by `op_id`.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use jiff::Timestamp;
use jiff::civil::date;
use myos_core::code::Code;
use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile, EquipmentSet};
use myos_core::exercise::{Exercise, Modality};
use myos_core::id::Id;
use myos_core::movement::{MovementPattern, MovementSet};
use myos_core::muscle::{Muscle, MuscleRole, MuscleTarget};
use myos_core::profile::{Goal, GoalPeriod, Level, Preferences, Profile, Theme};
use myos_core::session::{Effort, Rir, SessionOrigin, SetRecord};
use myos_core::units::Mass;
use myos_core::volume::DaySpan;
use myos_store::ExerciseDraft;
use myos_store::tlv::Tlv;
use myos_store::{
    DatabaseKey, Entity, Error, PullPage, PushBatch, PushOutcome, PushResponse, PushResult,
    RemoteRow, SessionDraft, Store, Transport,
};
use myos_sync_wire::merge::{self, Outcome, Version};
use uuid::Uuid;

#[derive(Debug, Clone)]
struct Stored {
    op: u16,
    hlc: u64,
    node: i64,
    rev: i64,
    payload_ver: u16,
    payload: Vec<u8>,
}

#[derive(Debug, Default)]
struct Server {
    rows: HashMap<(u16, Uuid), Stored>,
    rev: i64,
    receipts: HashMap<Uuid, PushResult>,
    min_proto: u32,
    fail_next_push: bool,
    /// Entity whose ops the server rejects.
    reject_entity: Option<u16>,
    /// The next op is refused with this code (no receipt kept).
    reject_once: Option<u16>,
    /// The data epoch answers carry (`None`: like an older server).
    epoch: Option<Uuid>,
    /// Set by a pull whose cursor was above the server's revision.
    cursor_ahead: Option<i64>,
    /// Page size the server caps pulls at (0 = no cap).
    page_size: usize,
}

impl Server {
    fn apply(&mut self, op: &myos_store::PushOp) -> PushResult {
        if let Some(receipt) = self.receipts.get(&op.op_id) {
            return *receipt;
        }
        if self.reject_entity == Some(op.entity) {
            return PushResult::Rejected { code: 7 };
        }
        if let Some(code) = self.reject_once.take() {
            return PushResult::Rejected { code };
        }
        let key = (op.entity, op.row_id);
        let incoming_payload = Tlv::decode(&op.payload, 1 << 20).unwrap();
        // The same rules the server runs: `myos_sync_wire::merge`.
        let decided = self.rows.get(&key).map(|stored| {
            let stored_payload = Tlv::decode(&stored.payload, 1 << 20).unwrap();
            let outcome = merge::resolve(
                &Version {
                    op: stored.op,
                    hlc: stored.hlc,
                    node: stored.node,
                    payload: &stored_payload,
                },
                &Version {
                    op: op.op,
                    hlc: op.hlc,
                    node: op.node,
                    payload: &incoming_payload,
                },
            )
            .unwrap();
            let op_code = merge::op_after(
                &Version {
                    op: stored.op,
                    hlc: stored.hlc,
                    node: stored.node,
                    payload: &stored_payload,
                },
                &Version {
                    op: op.op,
                    hlc: op.hlc,
                    node: op.node,
                    payload: &incoming_payload,
                },
            );
            (outcome, stored.rev, op_code)
        });
        let (op_code, hlc, node, payload, merged) = match decided {
            Some((Outcome::KeepStored, rev, _)) => {
                let result = PushResult::Superseded { server_rev: rev };
                self.receipts.insert(op.op_id, result);
                return result;
            }
            None => (op.op, op.hlc, op.node, op.payload.clone(), false),
            Some((Outcome::TakeIncoming, _, op_code)) => {
                (op_code, op.hlc, op.node, op.payload.clone(), false)
            }
            Some((Outcome::Merged { payload, hlc, node }, _, _)) => (
                myos_sync_wire::protocol::op::UPSERT,
                hlc,
                node,
                payload.encode(),
                true,
            ),
        };
        self.rev += 1;
        self.rows.insert(
            key,
            Stored {
                op: op_code,
                hlc,
                node,
                rev: self.rev,
                payload_ver: op.payload_ver,
                payload,
            },
        );
        let result = if merged {
            PushResult::Merged {
                server_rev: self.rev,
            }
        } else {
            PushResult::Applied {
                server_rev: self.rev,
            }
        };
        self.receipts.insert(op.op_id, result);
        result
    }
}

#[derive(Debug)]
struct Offline;

impl std::fmt::Display for Offline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("offline")
    }
}

impl std::error::Error for Offline {}

#[derive(Clone)]
struct Link(Rc<RefCell<Server>>);

impl Transport for Link {
    type Error = Offline;

    fn push(&mut self, batch: &PushBatch) -> Result<PushResponse, Offline> {
        let mut server = self.0.borrow_mut();
        if server.fail_next_push {
            server.fail_next_push = false;
            // The server applied the batch but the answer was lost.
            for op in &batch.ops {
                server.apply(op);
            }
            return Err(Offline);
        }
        let outcomes = batch
            .ops
            .iter()
            .map(|op| PushOutcome {
                op_id: op.op_id,
                result: server.apply(op),
            })
            .collect();
        Ok(PushResponse {
            outcomes,
            server_time_ms: Timestamp::now().as_millisecond(),
            min_proto: server.min_proto,
        })
    }

    fn marks(&self) -> myos_store::ServerMarks {
        let server = self.0.borrow();
        myos_store::ServerMarks {
            epoch: server.epoch,
            cursor_ahead: server.cursor_ahead,
        }
    }

    fn pull(&mut self, _stream: u16, after: i64, limit: u32) -> Result<PullPage, Offline> {
        {
            let mut server = self.0.borrow_mut();
            server.cursor_ahead = (after > server.rev).then_some(server.rev);
        }
        let server = self.0.borrow();
        let mut rows: Vec<RemoteRow> = server
            .rows
            .iter()
            .filter(|(_, stored)| stored.rev > after)
            .map(|((entity, row_id), stored)| RemoteRow {
                entity: *entity,
                row_id: *row_id,
                op: stored.op,
                hlc: stored.hlc,
                node: stored.node,
                server_rev: stored.rev,
                payload_ver: stored.payload_ver,
                payload: stored.payload.clone(),
            })
            .collect();
        rows.sort_by_key(|row| row.server_rev);
        let limit = match server.page_size {
            0 => limit as usize,
            cap => cap.min(limit as usize),
        };
        let more = rows.len() > limit;
        rows.truncate(limit);
        Ok(PullPage {
            next: rows.last().map_or(after, |row| row.server_rev),
            rows,
            more,
            server_time_ms: Timestamp::now().as_millisecond(),
            min_proto: server.min_proto,
            horizon: 0,
        })
    }
}

const ACCOUNT_KEY: [u8; 32] = [42; 32];

fn device(account: Uuid) -> Store {
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    store
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
        .unwrap();
    store
}

fn pair() -> (Store, Store, Link) {
    let account = Uuid::now_v7();
    (
        device(account),
        device(account),
        Link(Rc::new(RefCell::new(Server::default()))),
    )
}

fn bench() -> Exercise {
    Exercise {
        id: Id::generate(),
        modality: Modality::Strength,
        activity: None,
        targets: vec![MuscleTarget::new(Muscle::Chest, MuscleRole::Primary)],
        movement: MovementSet::EMPTY,
        equipment: EquipmentSet::EMPTY,
        level: None,
    }
}

fn session(store: &mut Store) -> myos_core::session::SessionId {
    store
        .start_session(SessionDraft {
            started_at: Timestamp::from_second(1_795_000_000).unwrap(),
            day: date(2026, 11, 18),
            tz_offset_min: 0,
            origin: SessionOrigin::Manual,
        })
        .unwrap()
}

fn set(exercise: &Exercise, kg: f64) -> SetRecord {
    SetRecord::new(exercise.id)
        .with_lift(Mass::from_kg(kg).unwrap(), 8)
        .with_effort(Effort::Rir(Rir::new(2).unwrap()))
}

fn week() -> DaySpan {
    DaySpan::iso_week(date(2026, 11, 18))
}

#[test]
fn sync_requires_an_account() {
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    let mut link = Link(Rc::new(RefCell::new(Server::default())));
    assert!(matches!(store.sync_once(&mut link), Err(Error::NoAccount)));
}

#[test]
fn two_devices_converge() {
    let (mut phone, mut tablet, mut link) = pair();
    let bench = bench();
    let today = date(2026, 11, 20);
    let id = session(&mut phone);
    phone.log_set(id, &set(&bench, 80.0)).unwrap();
    phone.log_set(id, &set(&bench, 85.0)).unwrap();
    phone
        .set_profile(
            &Profile {
                birth_year: Some(1990),
                ..Profile::default()
            },
            today,
        )
        .unwrap();
    phone
        .set_goal(GoalPeriod {
            from: date(2026, 1, 1),
            goal: Goal::Strength,
            level: Level::Intermediate,
        })
        .unwrap();
    let exercise = phone
        .create_custom_exercise(
            &ExerciseDraft::new("Fondos", Modality::Calisthenics)
                .with_targets([MuscleTarget::new(Muscle::Triceps, MuscleRole::Primary)].to_vec()),
        )
        .unwrap();

    let report = phone.sync_once(&mut link).unwrap();
    assert_eq!(report.pushed, 6);
    assert_eq!(phone.pending_outbox(10).unwrap(), []);
    let report = tablet.sync_once(&mut link).unwrap();
    assert_eq!(report.applied, 6);

    assert_eq!(
        tablet.sessions_in(week()).unwrap(),
        phone.sessions_in(week()).unwrap()
    );
    assert_eq!(tablet.profile().unwrap(), phone.profile().unwrap());
    assert_eq!(
        tablet.goal_on(today).unwrap(),
        phone.goal_on(today).unwrap()
    );
    let shared = tablet.custom_exercises(false).unwrap();
    assert_eq!(shared[0].exercise.id, exercise);
    assert_eq!(shared[0].exercise.targets[0].muscle, Muscle::Triceps);
    // The phone's own rows coming back change nothing.
    assert_eq!(phone.sync_once(&mut link).unwrap().applied, 0);
}

#[test]
fn session_feeling_syncs_and_merges_with_other_fields() {
    use myos_core::session::Feeling;
    let (mut phone, mut tablet, mut link) = pair();
    let id = session(&mut phone);
    phone.set_session_feeling(id, Some(Feeling::Hard)).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(
        tablet.sessions_in(week()).unwrap().feelings.get(&id),
        Some(&Feeling::Hard)
    );
    // One device ends the session while the other changes the answer: per
    // field merge keeps both.
    tablet
        .set_session_feeling(id, Some(Feeling::AtLimit))
        .unwrap();
    let end = Timestamp::from_second(1_795_003_600).unwrap();
    phone.end_session(id, end).unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    for store in [&phone, &tablet] {
        assert_eq!(
            store.sessions_in(week()).unwrap().feelings.get(&id),
            Some(&Feeling::AtLimit)
        );
        assert_eq!(store.session_times(id).unwrap().ended_at, Some(end));
    }
    // Clearing the answer travels too.
    phone.set_session_feeling(id, None).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    assert!(tablet.sessions_in(week()).unwrap().feelings.is_empty());
}

#[test]
fn length_and_swim_units_sync_with_the_preferences() {
    use myos_core::profile::{LengthUnit, SwimUnit};
    let (mut phone, mut tablet, mut link) = pair();
    phone
        .set_preferences(&Preferences {
            length_unit: LengthUnit::Inch,
            swim_unit: SwimUnit::Yard,
            ..Preferences::default()
        })
        .unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    let synced = tablet.preferences().unwrap();
    assert_eq!(
        (synced.length_unit, synced.swim_unit),
        (LengthUnit::Inch, SwimUnit::Yard)
    );
}

#[test]
fn training_habits_sync_with_the_preferences() {
    use myos_core::code::CodeSet;
    use myos_core::exercise::Modality;
    use myos_core::profile::TrainingHabits;
    let (mut phone, mut tablet, mut link) = pair();
    let habits = TrainingHabits {
        modalities: CodeSet::default().with(Modality::Cardio),
        days_per_week: 4,
    };
    phone
        .set_preferences(&Preferences {
            habits: Some(habits),
            ..Preferences::default()
        })
        .unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.preferences().unwrap().habits, Some(habits));
    // The theme changed on one device and the habits on the other: per
    // field merge keeps both.
    let mut themed = tablet.preferences().unwrap();
    themed.theme = Theme::Light;
    tablet.set_preferences(&themed).unwrap();
    let moved = TrainingHabits {
        days_per_week: 6,
        ..habits
    };
    phone
        .set_preferences(&Preferences {
            habits: Some(moved),
            ..phone.preferences().unwrap()
        })
        .unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    for store in [&phone, &tablet] {
        let preferences = store.preferences().unwrap();
        assert_eq!(preferences.habits, Some(moved));
        assert_eq!(preferences.theme, Theme::Light);
    }
}

#[test]
fn equipment_and_exercise_tags_reach_other_devices() {
    let (mut phone, mut tablet, mut link) = pair();
    let profile = EquipmentProfile {
        name: "Casa".into(),
        is_default: true,
        items: vec![EquipmentItem {
            equipment: Equipment::Dumbbell,
            max_load: Some(Mass::from_grams(24_000)),
        }],
    };
    let home = phone.create_equipment_profile(&profile).unwrap();
    let exercise = phone
        .create_custom_exercise(
            &ExerciseDraft::new("Press con mancuernas", Modality::Strength)
                .with_movement(MovementSet::EMPTY.with(MovementPattern::VerticalPush))
                .with_equipment(EquipmentSet::EMPTY.with(Equipment::Dumbbell))
                .with_level(Level::Intermediate),
        )
        .unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.equipment_profiles().unwrap(), [(home, profile)]);
    let shared = &tablet.custom_exercises(false).unwrap()[0].exercise;
    assert_eq!(shared.id, exercise);
    assert_eq!(
        shared.movement.iter().collect::<Vec<_>>(),
        [MovementPattern::VerticalPush]
    );
    assert_eq!(
        shared.equipment.iter().collect::<Vec<_>>(),
        [Equipment::Dumbbell]
    );
    assert_eq!(shared.level, Some(Level::Intermediate));
}

#[test]
fn newer_edit_wins_on_both_devices() {
    let (mut phone, mut tablet, mut link) = pair();
    let bench = bench();
    let id = session(&mut phone);
    let set_id = phone.log_set(id, &set(&bench, 80.0)).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    phone.update_set(set_id, &set(&bench, 82.5)).unwrap();
    // Distinct milliseconds: otherwise the node tiebreak picks the winner.
    std::thread::sleep(std::time::Duration::from_millis(5));
    tablet.update_set(set_id, &set(&bench, 90.0)).unwrap();
    // The tablet wrote last (higher hlc) and syncs second.
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    phone.sync_once(&mut link).unwrap();

    let on_phone = phone.sets_of(id).unwrap().sets;
    let on_tablet = tablet.sets_of(id).unwrap().sets;
    assert_eq!(on_phone, on_tablet);
    assert_eq!(on_phone[0].record.load, Mass::from_kg(90.0));
}

#[test]
fn delete_beats_a_concurrent_edit() {
    let (mut phone, mut tablet, mut link) = pair();
    let bench = bench();
    let id = session(&mut phone);
    let set_id = phone.log_set(id, &set(&bench, 80.0)).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    phone.delete_set(set_id).unwrap();
    tablet.update_set(set_id, &set(&bench, 100.0)).unwrap();
    tablet.sync_once(&mut link).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    assert_eq!(phone.sets_of(id).unwrap().sets, []);
    assert_eq!(tablet.sets_of(id).unwrap().sets, []);
}

#[test]
fn a_lost_answer_is_retried_without_duplicates() {
    let (mut phone, mut tablet, mut link) = pair();
    let id = session(&mut phone);
    phone.log_set(id, &set(&bench(), 80.0)).unwrap();
    link.0.borrow_mut().fail_next_push = true;
    assert!(matches!(
        phone.sync_once(&mut link),
        Err(Error::Transport(_))
    ));
    assert_eq!(phone.pending_outbox(10).unwrap().len(), 2);
    // Retried after the backoff: the pending entries are not ready yet.
    assert_eq!(phone.sync_once(&mut link).unwrap().pushed, 0);
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(
        tablet.sessions_in(week()).unwrap().sessions[0].sets.len(),
        1
    );
}

#[test]
fn singletons_and_natural_keys_merge_across_devices() {
    let (mut phone, mut tablet, mut link) = pair();
    let goal = |level| GoalPeriod {
        from: date(2026, 6, 1),
        goal: Goal::Hypertrophy,
        level,
    };
    phone.set_goal(goal(Level::Beginner)).unwrap();
    tablet.set_goal(goal(Level::Advanced)).unwrap();
    phone
        .set_preferences(&Preferences {
            theme: Theme::Dark,
            ..Preferences::default()
        })
        .unwrap();
    tablet
        .set_preferences(&Preferences {
            theme: Theme::Light,
            ..Preferences::default()
        })
        .unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    let day = date(2026, 11, 20);
    // Both devices minted the same id for the same start day: one row, one
    // winner by (hlc, node), the same on both.
    assert_eq!(phone.goal_on(day).unwrap(), tablet.goal_on(day).unwrap());
    assert!(phone.goal_on(day).unwrap().is_some());
    assert_eq!(phone.preferences().unwrap(), tablet.preferences().unwrap());
}

#[test]
fn unknown_entities_and_tags_from_a_newer_build() {
    let (mut phone, mut tablet, mut link) = pair();
    let id = session(&mut phone);
    phone.log_set(id, &set(&bench(), 80.0)).unwrap();
    phone.sync_once(&mut link).unwrap();
    {
        let mut server = link.0.borrow_mut();
        // A table this build does not know.
        server.rev += 1;
        let rev = server.rev;
        server.rows.insert(
            (999, Uuid::now_v7()),
            Stored {
                op: 1,
                hlc: 1,
                node: 1,
                rev,
                payload_ver: 2,
                payload: vec![],
            },
        );
        // A field this build does not know on a known row (tag 98).
        server.rev += 1;
        let rev = server.rev;
        let session_row = server
            .rows
            .values_mut()
            .find(|stored| stored.payload.len() > 30)
            .unwrap();
        let mut record = Tlv::decode(&session_row.payload, 1 << 20).unwrap();
        record.put_uint(98, 7);
        session_row.payload = record.encode();
        session_row.rev = rev;
    }
    let report = tablet.sync_once(&mut link).unwrap();
    assert_eq!(report.quarantined, 1);
    assert!(report.applied >= 2);
    assert_eq!(tablet.sessions_in(week()).unwrap().sessions.len(), 1);
}

#[test]
fn a_newer_protocol_makes_old_builds_read_only() {
    let (mut phone, _tablet, mut link) = pair();
    link.0.borrow_mut().min_proto = myos_store::PROTO + 1;
    let id = session(&mut phone);
    let report = phone.sync_once(&mut link).unwrap();
    assert!(report.read_only);
    assert!(matches!(
        phone.log_set(id, &set(&bench(), 80.0)),
        Err(Error::ReadOnly)
    ));
    link.0.borrow_mut().min_proto = myos_store::PROTO;
    assert!(!phone.sync_once(&mut link).unwrap().read_only);
    phone.log_set(id, &set(&bench(), 80.0)).unwrap();
}

#[test]
fn a_rejected_local_write_does_not_block_remote_versions() {
    let (mut phone, mut tablet, mut link) = pair();
    let bench = bench();
    let id = session(&mut phone);
    let set_id = phone.log_set(id, &set(&bench, 80.0)).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    // The server refuses the phone's edit of the set …
    link.0.borrow_mut().reject_entity = Some(myos_store::Entity::SetEntry.code());
    phone.update_set(set_id, &set(&bench, 999.0)).unwrap();
    assert_eq!(phone.sync_once(&mut link).unwrap().rejected, 1);
    link.0.borrow_mut().reject_entity = None;
    // … so the tablet's later edit must still reach it.
    tablet.update_set(set_id, &set(&bench, 85.0)).unwrap();
    tablet.sync_once(&mut link).unwrap();
    phone.sync_once(&mut link).unwrap();
    assert_eq!(
        phone.sets_of(id).unwrap().sets[0].record.load,
        Mass::from_kg(85.0)
    );
}

#[test]
fn pulls_page_through_the_feed() {
    let (mut phone, mut tablet, mut link) = pair();
    let bench = bench();
    let id = session(&mut phone);
    for kg in 1..=7 {
        phone
            .log_set(id, &set(&bench, f64::from(kg) * 10.0))
            .unwrap();
    }
    phone.sync_once(&mut link).unwrap();
    link.0.borrow_mut().page_size = 3;
    let report = tablet.sync_once(&mut link).unwrap();
    assert_eq!(report.applied, 8);
    assert_eq!(tablet.sets_of(id).unwrap().sets.len(), 7);
}

#[test]
fn attaching_an_account_rewrites_natural_keys_once() {
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    let goal = GoalPeriod {
        from: date(2026, 1, 1),
        goal: Goal::Health,
        level: Level::Beginner,
    };
    store.set_goal(goal).unwrap();
    let before = store.pending_outbox(10).unwrap()[0].row_id;
    let account = Uuid::now_v7();
    store
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
        .unwrap();
    let after = store.pending_outbox(10).unwrap()[0].row_id;
    assert_ne!(
        before, after,
        "device-key id replaced by the account-key id"
    );
    assert_eq!(store.goal_on(date(2026, 2, 1)).unwrap(), Some(goal));
    // Same account again: nothing changes. Another account: refused.
    store
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
        .unwrap();
    assert_eq!(store.pending_outbox(10).unwrap()[0].row_id, after);
    assert!(matches!(
        store.attach_account(
            Uuid::now_v7(),
            &[1; 32],
            myos_store::AccountOrigin::Existing
        ),
        Err(Error::AccountMismatch)
    ));
    // A second device of the same account mints the same id.
    let mut other = device(account);
    other.set_goal(goal).unwrap();
    assert_eq!(other.pending_outbox(10).unwrap()[0].row_id, after);
}

#[test]
fn concurrent_edits_of_different_fields_both_survive() {
    use myos_core::profile::{MassUnit, Sex};
    use myos_core::units::Length;

    let (mut phone, mut tablet, mut link) = pair();
    let today = date(2026, 11, 20);
    let base = Profile {
        birth_year: Some(1990),
        ..Profile::default()
    };
    phone.set_profile(&base, today).unwrap();
    phone.set_preferences(&Preferences::default()).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    // Offline, each device edits a different field of the same rows.
    phone
        .set_profile(
            &Profile {
                height: Some(Length::from_millimeters(1_750)),
                ..base
            },
            today,
        )
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    tablet
        .set_profile(
            &Profile {
                sex: Some(Sex::Female),
                ..base
            },
            today,
        )
        .unwrap();
    phone
        .set_preferences(&Preferences {
            theme: Theme::Dark,
            ..Preferences::default()
        })
        .unwrap();
    tablet
        .set_preferences(&Preferences {
            mass_unit: MassUnit::Pound,
            ..Preferences::default()
        })
        .unwrap();

    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    let expected = Profile {
        birth_year: Some(1990),
        sex: Some(Sex::Female),
        height: Some(Length::from_millimeters(1_750)),
        ..Profile::default()
    };
    assert_eq!(phone.profile().unwrap(), expected);
    assert_eq!(tablet.profile().unwrap(), expected);
    let preferences = phone.preferences().unwrap();
    assert_eq!(tablet.preferences().unwrap(), preferences);
    assert_eq!(
        (preferences.theme, preferences.mass_unit),
        (Theme::Dark, MassUnit::Pound)
    );
    assert_eq!(phone.pending_outbox(10).unwrap(), []);
    assert_eq!(tablet.pending_outbox(10).unwrap(), []);
}

#[test]
fn a_note_edit_does_not_undo_a_concurrent_item_replacement() {
    use myos_core::diet::{FoodRef, Meal, MealContent, MealItem, Nutrients};

    let (mut phone, mut tablet, mut link) = pair();
    let item = |name: &str| MealItem {
        food: FoodRef::Catalog(Id::generate()),
        grams_mg: 100_000,
        name: name.into(),
        brand: None,
        portion: None,
        density: Nutrients::default(),
    };
    let meal = Meal {
        eaten_at: Timestamp::from_second(1_795_000_000).unwrap(),
        day: date(2026, 11, 18),
        slot: None,
        plan_meal: None,
        content: MealContent::Detailed(vec![item("Arroz")]),
        note: None,
    };
    let id = phone.log_meal(&meal, 0).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    let replaced = Meal {
        content: MealContent::Detailed(vec![item("Pollo")]),
        ..meal.clone()
    };
    phone.replace_meal(id, &replaced, 0).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let noted = Meal {
        note: Some("sin sal".into()),
        ..meal
    };
    tablet.replace_meal(id, &noted, 0).unwrap();

    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    let on_phone = phone.meals_in(week()).unwrap();
    let on_tablet = tablet.meals_in(week()).unwrap();
    assert_eq!(on_phone, on_tablet);
    assert_eq!(on_phone.meals.len(), 1);
    let MealContent::Detailed(items) = &on_phone.meals[0].1.content else {
        panic!("detailed meal expected");
    };
    // One list (no doubled items); the note-only edit kept the generation,
    // so the item replacement and the note both survive.
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Pollo");
    assert_eq!(on_phone.meals[0].1.note.as_deref(), Some("sin sal"));
}

#[test]
fn range_overrides_rewrite_their_ids_and_reach_other_devices() {
    use myos_core::ranges::{OverrideAuthor, RangeOverride, VolumeRange};
    let entry = RangeOverride {
        muscle: Muscle::Chest,
        goal: Goal::Strength,
        level: Level::Advanced,
        range: VolumeRange::from_milli(6_000, 9_000, 15_000).unwrap(),
        author: OverrideAuthor::Professional(Uuid::from_u128(5)),
    };
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    store.set_range_override(&entry).unwrap();
    let before = store.pending_outbox(10).unwrap()[0].row_id;
    let account = Uuid::now_v7();
    store
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
        .unwrap();
    let after = store.pending_outbox(10).unwrap()[0].row_id;
    assert_ne!(before, after);
    assert_eq!(store.range_overrides().unwrap(), [entry]);
    // Another device of the account writes the same id.
    let mut other = device(account);
    other.set_range_override(&entry).unwrap();
    assert_eq!(other.pending_outbox(10).unwrap()[0].row_id, after);

    let mut link = Link(Rc::new(RefCell::new(Server::default())));
    store.sync_once(&mut link).unwrap();
    let mut tablet = device(account);
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.range_overrides().unwrap(), [entry]);
}

#[test]
fn suggestions_carry_their_context_and_answers_to_other_devices() {
    use myos_core::analysis::{BalancePair, Subject};
    use myos_core::load::LoadModel;
    use myos_core::muscle::Share;
    use myos_core::plan::{
        Answer, FindingContext, PhaseKind, Response, Suggestion, SuggestionKind,
    };
    use myos_core::ranges::RangeModel;

    let (mut phone, mut tablet, mut link) = pair();
    let suggestion = Suggestion {
        created_at: Timestamp::from_second(1_795_000_000).unwrap(),
        rule: 6,
        rule_version: 1,
        model: LoadModel::WeightedV3,
        muscle: None,
        kind: SuggestionKind::Imbalance,
        confidence: Share::from_basis_points(4_000).unwrap(),
        inputs: vec![8, 1],
        context: Some(FindingContext {
            week: date(2026, 11, 16),
            subject: Subject::Pair(BalancePair::HorizontalPushPull),
            goal: Goal::Hypertrophy,
            level: Level::Intermediate,
            phase: PhaseKind::Accumulation,
            band: 2,
            ranges: RangeModel::ReferenceV1,
            notify: false,
            estimated: true,
        }),
    };
    let id = phone.record_suggestion(&suggestion).unwrap();
    let snooze = Answer {
        response: Response::Snoozed,
        reason: None,
        at: Timestamp::from_second(1_795_000_100).unwrap(),
        snooze_until: Some(Timestamp::from_second(1_795_300_000).unwrap()),
    };
    phone.answer_suggestion(id, snooze, 0).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    let since = Timestamp::from_second(1_794_000_000).unwrap();
    assert_eq!(
        tablet.suggestions_since(since).unwrap().rows,
        [(id, suggestion, Some(snooze))]
    );
    let answers = tablet.suggestion_answers(id).unwrap();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].0, snooze);
    assert_eq!(answers[0].1.unwrap().week, Some(date(2026, 11, 16)));
}

#[test]
fn check_ins_and_cycle_days_merge_field_by_field() {
    use myos_core::cycle::{CycleDayLog, CycleSettings, Flow, Toggle};
    use myos_core::profile::Sex;
    use myos_core::wellbeing::{DailyCheckIn, Score};
    let (mut phone, mut tablet, mut link) = pair();
    let female = Profile {
        sex: Some(Sex::Female),
        ..Profile::default()
    };
    let today = date(2026, 12, 1);
    phone.set_profile(&female, today).unwrap();
    phone
        .set_cycle_settings(&CycleSettings {
            tracking: Some(Toggle::On),
            ..CycleSettings::default()
        })
        .unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    // The tablet received the profile and settings: it may log too.
    assert!(tablet.cycle_unavailable().unwrap().is_none());

    // Same day, different fields on each device: one row with both.
    let mut energy = DailyCheckIn::new(today);
    energy.energy = Some(Score::new(2).unwrap());
    phone.set_check_in(&energy).unwrap();
    let mut flow = CycleDayLog::new(today);
    flow.flow = Some(Flow::Medium);
    phone.set_cycle_day(&flow).unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    let mut both = tablet.check_in(today).unwrap().unwrap();
    both.mood = Some(Score::new(4).unwrap());
    tablet.set_check_in(&both).unwrap();
    for _ in 0..2 {
        tablet.sync_once(&mut link).unwrap();
        phone.sync_once(&mut link).unwrap();
    }
    let span = DaySpan::new(today, today).unwrap();
    assert_eq!(phone.check_ins(span).unwrap().rows.len(), 1);
    let merged = phone.check_in(today).unwrap().unwrap();
    assert_eq!((merged.energy, merged.mood), (Score::new(2), Score::new(4)));
    assert_eq!(
        phone.cycle_days(span).unwrap().rows,
        tablet.cycle_days(span).unwrap().rows
    );
}

/// Payload tags of every server row of `entity`.
fn server_payloads(link: &Link, entity: Entity) -> Vec<Tlv> {
    link.0
        .borrow()
        .rows
        .iter()
        .filter(|((code, _), _)| *code == entity.code())
        .map(|(_, stored)| Tlv::decode(&stored.payload, 1 << 20).unwrap())
        .collect()
}

/// Only `deleted_at` (and field clocks) in a tombstone.
fn assert_scrubbed(payload: &Tlv) {
    let tags: Vec<u16> = payload.tags().collect();
    assert!(
        tags.iter()
            .all(|tag| *tag == merge::TAG_DELETED_AT || *tag == merge::TAG_FIELD_CLOCKS),
        "tombstone carries data: {tags:?}"
    );
    assert!(payload.contains(merge::TAG_DELETED_AT));
    assert!(merge::is_scrubbed(payload).unwrap());
}

#[test]
fn deletes_reach_the_server_without_data_and_take_children_along() {
    let (mut phone, mut tablet, mut link) = pair();
    let id = session(&mut phone);
    phone.log_set(id, &set(&bench(), 80.0)).unwrap();
    phone.log_set(id, &set(&bench(), 85.0)).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.sessions_in(week()).unwrap().sessions.len(), 1);

    phone.delete_session(id).unwrap();
    phone.sync_once(&mut link).unwrap();
    for entity in [Entity::WorkoutSession, Entity::SetEntry] {
        let payloads = server_payloads(&link, entity);
        assert_ne!(payloads.len(), 0);
        payloads.iter().for_each(assert_scrubbed);
    }
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.sessions_in(week()).unwrap().sessions, []);
    assert_eq!(tablet.sets_of(id).unwrap().sets, []);
}

#[test]
fn a_concurrent_field_edit_does_not_bring_deleted_data_back() {
    use myos_core::wellbeing::DailyCheckIn;
    let (mut phone, mut tablet, mut link) = pair();
    let day = date(2026, 11, 18);
    let mut check = DailyCheckIn::new(day);
    check.note = Some("knee hurts".to_owned());
    phone.set_check_in(&check).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();

    // The tablet edits the note after the phone erased the category, without
    // having seen the delete.
    phone
        .delete_category(myos_store::Category::Wellbeing)
        .unwrap();
    phone.sync_once(&mut link).unwrap();
    check.note = Some("knee still hurts".to_owned());
    tablet.set_check_in(&check).unwrap();
    tablet.sync_once(&mut link).unwrap();
    phone.sync_once(&mut link).unwrap();

    let payloads = server_payloads(&link, Entity::DailyCheckIn);
    assert_eq!(payloads.len(), 1);
    payloads.iter().for_each(assert_scrubbed);
    assert_eq!(phone.check_in(day).unwrap(), None);
    assert_eq!(tablet.check_in(day).unwrap(), None);
}

#[test]
fn an_unscrubbed_tombstone_from_an_older_build_is_erased_on_arrival() {
    let (mut phone, mut tablet, mut link) = pair();
    let id = session(&mut phone);
    let set_id = phone.log_set(id, &set(&bench(), 80.0)).unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    {
        // A tombstone that still carries the whole row.
        let mut server = link.0.borrow_mut();
        server.rev += 1;
        let rev = server.rev;
        let stored = server
            .rows
            .get_mut(&(Entity::SetEntry.code(), set_id.uuid()))
            .unwrap();
        let mut payload = Tlv::decode(&stored.payload, 1 << 20).unwrap();
        payload.put_int(merge::TAG_DELETED_AT, 1_795_000_000_000);
        stored.payload = payload.encode();
        stored.op = myos_sync_wire::protocol::op::DELETE;
        stored.hlc += 1 << 16;
        stored.rev = rev;
    }
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.sets_of(id).unwrap().sets, []);
    // What the tablet would send back for that row is a clean tombstone.
    let rebuilt = tablet
        .row_payload(Entity::SetEntry, set_id.uuid())
        .unwrap()
        .unwrap();
    assert_scrubbed(&Tlv::decode(&rebuilt, 1 << 20).unwrap());
}

#[test]
fn the_starter_routine_is_made_once_per_user_on_every_device() {
    use myos_core::routine::{RoutineBlock, RoutineContent, RoutineDay, RoutineItem};
    use myos_store::StarterRoutine;

    let content = RoutineContent {
        days: vec![RoutineDay {
            id: myos_core::id::Id::generate(),
            name: "Full body A".into(),
            // Planned weekdays travel with the content.
            weekdays: [
                jiff::civil::Weekday::Monday,
                jiff::civil::Weekday::Wednesday,
            ]
            .into_iter()
            .collect(),
            blocks: vec![RoutineBlock {
                items: vec![RoutineItem {
                    id: Id::generate(),
                    exercise: bench().id,
                    sets: 3,
                    reps: Some((8, 12)),
                    effort: None,
                    rest: None,
                    load: None,
                    progression: myos_core::routine::Progression::DoubleProgression,
                    step: None,
                    note: None,
                }],
                ..RoutineBlock::default()
            }],
        }],
    };

    // Before an account: made on the device key, then moved with its
    // version when the account is attached.
    let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    assert_eq!(store.starter_routine().unwrap(), StarterRoutine::Absent);
    let id = store.create_starter_routine("Starter", &content).unwrap();
    assert_eq!(store.starter_routine().unwrap(), StarterRoutine::Live(id));
    assert_eq!(
        store.create_starter_routine("Starter", &content).unwrap(),
        id,
        "a second request returns the same routine"
    );
    assert_eq!(store.routines().unwrap().len(), 1);
    let account = Uuid::now_v7();
    store
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
        .unwrap();
    let StarterRoutine::Live(moved) = store.starter_routine().unwrap() else {
        panic!("the starter routine survives the attach");
    };
    assert_ne!(moved, id);
    assert_eq!(store.routine(moved).unwrap().content, content);

    // Another device of the account mints the same id: syncing both keeps
    // one routine.
    let mut link = Link(Rc::new(RefCell::new(Server::default())));
    let mut other = device(account);
    assert_eq!(
        other.create_starter_routine("Starter", &content).unwrap(),
        moved
    );
    store.sync_once(&mut link).unwrap();
    other.sync_once(&mut link).unwrap();
    store.sync_once(&mut link).unwrap();
    assert_eq!(store.routines().unwrap().len(), 1);
    assert_eq!(other.routines().unwrap().len(), 1);
    assert_eq!(other.routine(moved).unwrap().content, content);

    // Deleted by the user: never made again.
    store.delete_routine(moved).unwrap();
    assert_eq!(store.starter_routine().unwrap(), StarterRoutine::Deleted);
    assert!(matches!(
        store.create_starter_routine("Starter", &content),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn trips_and_professional_names_reach_other_devices() {
    use myos_core::plan::{Event, EventKind, EventPriority};
    let (mut phone, mut tablet, mut link) = pair();
    let trip = Event {
        on: jiff::civil::date(2026, 12, 27),
        ends_on: Some(jiff::civil::date(2026, 12, 31)),
        kind: EventKind::Travel,
        priority: EventPriority::Medium,
        name: "Costa".into(),
    };
    let event = phone.add_event(&trip).unwrap();
    let content = myos_core::routine::RoutineContent {
        days: vec![myos_core::routine::RoutineDay::new("A")],
    };
    let routine = phone
        .receive_delivered_routine(
            "Fuerza",
            uuid::Uuid::now_v7(),
            Some("Martina"),
            myos_core::id::Id::generate(),
            &content,
        )
        .unwrap();
    phone.sync_once(&mut link).unwrap();
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.event(event).unwrap(), Some(trip));
    let listed = tablet.routines().unwrap();
    assert_eq!(
        listed
            .iter()
            .find(|summary| summary.id == routine)
            .and_then(|summary| summary.owner_name.clone()),
        Some("Martina".to_owned())
    );
}

#[test]
fn passing_refusals_are_retried_and_lasting_ones_counted() {
    use myos_store::reject;
    // A clock ahead of the server's: queued again for later, not failed.
    let (mut phone, _tablet, mut link) = pair();
    session(&mut phone);
    link.0.borrow_mut().reject_once = Some(reject::FUTURE_CLOCK);
    let report = phone.sync_once(&mut link).unwrap();
    assert_eq!((report.retried, report.rejected), (1, 0));
    assert_eq!(phone.pending_outbox(10).unwrap().len(), 1);
    assert_eq!(phone.failed_outbox(10).unwrap(), 0);

    // An id the server knows with other content: sent again under a fresh
    // id in the same round.
    let (mut laptop, _tablet, mut link) = pair();
    let id = session(&mut laptop);
    link.0.borrow_mut().reject_once = Some(reject::REPLAYED);
    let report = laptop.sync_once(&mut link).unwrap();
    assert_eq!((report.retried, report.pushed), (1, 1));
    assert_eq!(laptop.pending_outbox(10).unwrap().len(), 0);
    assert_eq!(link.0.borrow().rows.len(), 1);

    // The account's storage is full: kept queued, and said so.
    let (mut tablet, _phone, mut full) = pair();
    session(&mut tablet);
    full.0.borrow_mut().reject_once = Some(reject::QUOTA);
    let report = tablet.sync_once(&mut full).unwrap();
    assert_eq!(report.retried, 1);
    assert!(tablet.outbox_over_quota().unwrap());
    assert_eq!(tablet.failed_outbox(10).unwrap(), 0);

    // Refused for good: kept and counted as failed.
    link.0.borrow_mut().reject_once = Some(reject::INVALID);
    laptop.log_set(id, &set(&bench(), 70.0)).unwrap();
    let report = laptop.sync_once(&mut link).unwrap();
    assert_eq!(report.rejected, 1);
    assert_eq!(laptop.failed_outbox(10).unwrap(), 1);
}

#[test]
fn a_new_device_signing_in_takes_the_accounts_settings_over_its_defaults() {
    use myos_core::profile::MassUnit;
    let (_, mut tablet, mut link) = pair();
    let account = tablet.attached_account().unwrap().unwrap();
    tablet
        .set_preferences(&Preferences {
            theme: Theme::Dark,
            mass_unit: MassUnit::Pound,
            ..Preferences::default()
        })
        .unwrap();
    tablet.sync_once(&mut link).unwrap();

    // Later, a new phone goes through onboarding offline (defaults written)
    // and only then signs in to the same account.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let mut phone = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    phone.set_preferences(&Preferences::default()).unwrap();
    phone
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
        .unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    for store in [&phone, &tablet] {
        let preferences = store.preferences().unwrap();
        assert_eq!(preferences.theme, Theme::Dark);
        assert_eq!(preferences.mass_unit, MassUnit::Pound);
    }

    // What the phone changes after signing in is a real choice: it wins.
    let mut changed = phone.preferences().unwrap();
    changed.theme = Theme::Light;
    phone.set_preferences(&changed).unwrap();
    for _ in 0..2 {
        phone.sync_once(&mut link).unwrap();
        tablet.sync_once(&mut link).unwrap();
    }
    assert_eq!(tablet.preferences().unwrap().theme, Theme::Light);
}

#[test]
fn settings_chosen_before_creating_the_account_beat_a_later_devices_defaults() {
    use myos_core::profile::MassUnit;
    let account = Uuid::now_v7();
    let mut link = Link(Rc::new(RefCell::new(Server::default())));
    // Onboarding on the first phone, then the sign-in creates the account.
    let mut first = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    // Values on either side of the defaults: whichever way a tie between
    // clocks would break, one of them would lose to a default.
    let chosen = Preferences {
        theme: Theme::Dark,
        mass_unit: MassUnit::Pound,
        gym_mode: true,
        effort_deload: false,
        ..Preferences::default()
    };
    first.set_preferences(&chosen).unwrap();
    first
        .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Created)
        .unwrap();
    first.sync_once(&mut link).unwrap();

    // A second device onboards with defaults and signs in to it.
    for theme in [Theme::Light, Theme::System] {
        let mut later = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
        later
            .set_preferences(&Preferences {
                theme,
                ..Preferences::default()
            })
            .unwrap();
        later
            .attach_account(account, &ACCOUNT_KEY, myos_store::AccountOrigin::Existing)
            .unwrap();
        for _ in 0..2 {
            later.sync_once(&mut link).unwrap();
            first.sync_once(&mut link).unwrap();
        }
        for store in [&first, &later] {
            assert_eq!(store.preferences().unwrap(), chosen);
        }
    }
}

#[test]
fn a_server_restored_from_a_backup_gets_every_row_again() {
    let (mut phone, mut tablet, mut link) = pair();
    let bench = bench();
    let id = session(&mut phone);
    phone.log_set(id, &set(&bench, 80.0)).unwrap();
    link.0.borrow_mut().epoch = Some(Uuid::from_u128(1));
    phone.sync_once(&mut link).unwrap();
    assert!(!link.0.borrow().rows.is_empty());

    // The server comes back from a backup taken before the phone's rows:
    // they are gone, its revision went back, and its epoch is new.
    {
        let mut server = link.0.borrow_mut();
        server.rows.clear();
        server.receipts.clear();
        server.rev = 0;
        server.epoch = Some(Uuid::from_u128(2));
    }
    let report = phone.sync_once(&mut link).unwrap();
    assert!(report.rolled_back);
    assert_eq!(
        phone.sets_of(id).unwrap().sets.len(),
        1,
        "nothing local was erased for not coming back"
    );
    assert!(!link.0.borrow().rows.is_empty(), "sent again");
    tablet.sync_once(&mut link).unwrap();
    assert_eq!(tablet.sets_of(id).unwrap().sets.len(), 1);

    // A server that kept its epoch but went back behind the cursor is a
    // rollback too.
    phone.sync_once(&mut link).unwrap();
    {
        let mut server = link.0.borrow_mut();
        server.rows.clear();
        server.receipts.clear();
        server.rev = 0;
    }
    assert!(phone.sync_once(&mut link).unwrap().rolled_back);
    assert!(!link.0.borrow().rows.is_empty());
}
