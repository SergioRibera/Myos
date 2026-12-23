//! Sync protocol, client side: push the outbox, pull the change feed.
//!
//! Rules (docs/db/schema.md §8, §10):
//! - Nothing is pushed before an account is attached: natural-key ids minted
//!   under the device key are rewritten with the account key first.
//! - The server is the authority. A pulled row whose local copy has no
//!   unpushed change is applied as is. With an unpushed change, the server's
//!   rules decide: deletes win unless restored, otherwise the greater
//!   `(hlc, node)` wins; when the remote wins, the local entry is dropped.
//! - Each pulled row is applied in its own savepoint: a row this build cannot
//!   store goes to `sync_quarantine` and the cursor still advances.

use std::time::Duration;

use myos_core::code::Code;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use uuid::Uuid;

use crate::payload::{self, Columns, RowStamp};
use crate::spec::{self, TableSpec};
use crate::sync::{Entity, Op, sql_hlc};
use crate::tlv::Tlv;
use crate::{Error, Hlc, Store, ids};
use myos_sync_wire::merge::{self, Outcome, Version};

pub use myos_sync_wire::protocol::{
    PAYLOAD_VERSION, PROTO, PullPage, PushBatch, PushOp, PushOutcome, PushResponse, PushResult,
    RemoteRow, STREAM_OWN, reject,
};

/// Largest push batch.
const PUSH_BATCH: u32 = 500;
/// Byte budget of one push batch.
const PUSH_BYTES: usize = 4 * 1024 * 1024;
/// Largest pull page requested.
const PULL_PAGE: u32 = 500;
/// Bound on push / pull rounds in one [`Store::sync_once`].
const MAX_ROUNDS: usize = 64;
/// Largest accepted clock offset from the server.
const MAX_OFFSET_MS: i64 = 24 * 3600 * 1000;
/// Remote clocks further ahead than this are not adopted locally.
const MAX_AHEAD_MS: u64 = 5 * 60 * 1000;
/// Longest retry delay.
const MAX_BACKOFF: Duration = Duration::from_secs(3600);
/// Shortest wait before an op refused for a clock ahead of the server's is
/// sent again.
const FUTURE_CLOCK_RETRY_MS: i64 = 60_000;
/// Refusals for a clock ahead of the server's after which the row gets a
/// fresh clock from the server's time (the device's clock came back from
/// the future: waiting for the server to catch up could take years).
const FUTURE_CLOCK_RESTAMP_AFTER: i64 = 3;

/// `sync_outbox.state` of entries kept for the UI.
const FAILED: i64 = 2;

/// `sync_outbox.error_code` for rows a newer build wrote (quarantined).
const ERROR_NEEDS_UPDATE: i64 = 1;

/// Quarantine reasons.
const UNKNOWN_ENTITY: i64 = 1;
const UNDECODABLE: i64 = 2;
const CONSTRAINT: i64 = 3;

/// The network side of sync.
pub trait Transport {
    /// Transport failure.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Send a batch.
    fn push(&mut self, batch: &PushBatch) -> Result<PushResponse, Self::Error>;

    /// Read the feed of `stream` after revision `after`.
    fn pull(&mut self, stream: u16, after: i64, limit: u32) -> Result<PullPage, Self::Error>;

    /// What the last answer said about the server's data (its epoch, a
    /// cursor ahead of its revision). Transports that cannot tell keep
    /// the default: no rollback is ever detected.
    fn marks(&self) -> ServerMarks {
        ServerMarks::default()
    }
}

/// What a sync answer says about the server's data, beyond its body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerMarks {
    /// The server's data epoch; a new one means it was restored from a
    /// backup.
    pub epoch: Option<Uuid>,
    /// Set on a pull whose cursor was above the account's revision: the
    /// server's latest revision.
    pub cursor_ahead: Option<i64>,
}

/// What one sync round did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Ops acknowledged as applied.
    pub pushed: u32,
    /// Ops the server superseded.
    pub superseded: u32,
    /// Ops the server rejected for good (kept as failed).
    pub rejected: u32,
    /// Ops the server refused for a passing reason, queued again.
    pub retried: u32,
    /// Remote rows written locally.
    pub applied: u32,
    /// Remote rows set aside for a newer build.
    pub quarantined: u32,
    /// The server requires a newer app: local writes are refused.
    pub read_only: bool,
    /// The server lost writes it had confirmed (restored from a backup):
    /// every local row was queued again and the feed read from the start.
    pub rolled_back: bool,
    /// Ops refused again and again for a clock ahead of the server's whose
    /// rows took a fresh clock from the server's time, queued again.
    pub restamped: u32,
}

/// Local copy of a row, for the merge decision.
struct Local {
    hlc: i64,
    node: i64,
    day: Option<i64>,
    server_rev: Option<i64>,
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Retry delay after `attempts` failures: exponential, capped, with jitter.
fn backoff(attempts: i64) -> Result<i64, Error> {
    let exponent = u32::try_from(attempts.clamp(0, 12)).unwrap_or(12);
    let base = Duration::from_secs(1 << exponent).min(MAX_BACKOFF);
    let jitter = u64::from(getrandom::u32().map_err(Error::Random)? % 1000);
    i64::try_from(base.as_millis() + u128::from(jitter)).map_err(|_| Error::OutOfRange("backoff"))
}

/// Return in-flight entries to the queue: dropped when a newer pending entry
/// for the same row exists (carrying an explicit restore over), otherwise
/// pending again with a later retry time.
fn requeue_in_flight(tx: &Transaction<'_>, delay: Option<i64>) -> Result<(), Error> {
    tx.execute(
        "UPDATE sync_outbox SET op = 3
         WHERE state = 0 AND op = 1 AND EXISTS (
           SELECT 1 FROM sync_outbox f
           WHERE f.state = 1 AND f.op = 3 AND f.entity = sync_outbox.entity
             AND f.row_id = sync_outbox.row_id)",
        [],
    )?;
    tx.execute(
        "DELETE FROM sync_outbox WHERE state = 1 AND EXISTS (
           SELECT 1 FROM sync_outbox p
           WHERE p.state = 0 AND p.entity = sync_outbox.entity AND p.row_id = sync_outbox.row_id)",
        [],
    )?;
    match delay {
        Some(delay) => {
            let mut statement =
                tx.prepare_cached("SELECT seq, attempts FROM sync_outbox WHERE state = 1")?;
            let entries: Vec<(i64, i64)> = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (seq, attempts) in entries {
                tx.execute(
                    "UPDATE sync_outbox SET state = 0, attempts = ?2, next_attempt_at = ?3
                     WHERE seq = ?1",
                    params![
                        seq,
                        attempts + 1,
                        now_ms() + delay.max(backoff(attempts + 1)?)
                    ],
                )?;
            }
        }
        None => {
            tx.execute("UPDATE sync_outbox SET state = 0 WHERE state = 1", [])?;
        }
    }
    Ok(())
}

/// Move natural-key rows of `table` to the ids `account_key` mints for
/// their key parts. When the new id is already taken, the newer row by
/// `(hlc, node)` stays. `table` is a literal of this module.
fn rewrite_natural_ids(
    tx: &rusqlite::Transaction<'_>,
    account_key: &[u8; 32],
    table: &'static str,
    entity: Entity,
    rows: Vec<([u8; 16], Vec<Vec<u8>>)>,
) -> Result<(), Error> {
    for (old, parts) in rows {
        let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
        let new = ids::natural(account_key, entity, &parts);
        if new.as_bytes() == &old {
            continue;
        }
        // Another row may already hold the new id: keep the newer.
        tx.execute(
            &format!(
                "DELETE FROM {table} WHERE id = ?1 AND (hlc, node) < (
                   SELECT hlc, node FROM {table} WHERE id = ?2)"
            ),
            params![new.as_bytes().as_slice(), old.as_slice()],
        )?;
        let taken: bool = tx.query_row(
            &format!("SELECT count(*) > 0 FROM {table} WHERE id = ?1"),
            [new.as_bytes().as_slice()],
            |row| row.get(0),
        )?;
        if taken {
            tx.execute(
                &format!("DELETE FROM {table} WHERE id = ?1"),
                [old.as_slice()],
            )?;
        } else {
            tx.execute(
                &format!("UPDATE {table} SET id = ?2 WHERE id = ?1"),
                params![old.as_slice(), new.as_bytes().as_slice()],
            )?;
        }
        tx.execute(
            "UPDATE sync_outbox SET row_id = ?2 WHERE entity = ?3 AND row_id = ?1",
            params![old.as_slice(), new.as_bytes().as_slice(), entity.code()],
        )?;
    }
    Ok(())
}

/// Whether the account being attached was created by the sign-in that
/// attaches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountOrigin {
    /// Created by this sign-in: the device's settings are the account's
    /// first and keep their clocks.
    Created,
    /// It existed before: the device's settings yield to the account's.
    Existing,
}

/// The profile and preferences written before an existing account is
/// attached (onboarding on a new device, defaults) yield to the account's:
/// their field clocks go to zero, so every field the account already holds
/// wins the per-field merge on the server and here, and only fields the
/// account never had keep this device's values. A new account keeps them
/// as they are: they are its real values and must beat the defaults of the
/// devices that sign in later.
fn yield_settings_to_account(tx: &rusqlite::Transaction<'_>) -> Result<(), Error> {
    for (entity, id) in [
        (Entity::Profile, ids::PROFILE),
        (Entity::Preferences, ids::PREFERENCES),
    ] {
        let Some(spec) = spec::of(entity) else {
            continue;
        };
        let Some(record) = payload::build_record(tx, spec, id)? else {
            continue;
        };
        let clocks: std::collections::BTreeMap<u16, merge::FieldClock> =
            merge::read_clocks(&record)?
                .into_iter()
                .map(|(tag, clock)| {
                    (
                        tag,
                        merge::FieldClock {
                            hlc: 0,
                            node: 0,
                            hash: clock.hash,
                        },
                    )
                })
                .collect();
        tx.execute(
            &format!("UPDATE {} SET field_hlc = ?2 WHERE id = ?1", spec.table),
            params![
                id.as_bytes().as_slice(),
                merge::write_clocks(&clocks).encode()
            ],
        )?;
    }
    Ok(())
}

/// Rewrite every natural-key row to the ids `account_key` mints.
#[expect(clippy::too_many_lines, reason = "one block per natural key")]
fn rewrite_all_natural_ids(
    tx: &rusqlite::Transaction<'_>,
    account_key: &[u8; 32],
) -> Result<(), Error> {
    let goals: Vec<([u8; 16], Vec<Vec<u8>>)> = tx
        .prepare("SELECT id, from_day FROM profile_goal")?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                vec![row.get::<_, i64>(1)?.to_be_bytes().to_vec()],
            ))
        })?
        .collect::<Result<_, _>>()?;
    rewrite_natural_ids(tx, account_key, "profile_goal", Entity::ProfileGoal, goals)?;
    let overrides: Vec<([u8; 16], Vec<Vec<u8>>)> = tx
        .prepare("SELECT id, muscle, goal, level FROM volume_range_override")?
        .query_map([], |row| {
            let code = |at| -> rusqlite::Result<Vec<u8>> {
                Ok(u16::try_from(row.get::<_, i64>(at)?)
                    .unwrap_or(0)
                    .to_be_bytes()
                    .to_vec())
            };
            Ok((row.get(0)?, vec![code(1)?, code(2)?, code(3)?]))
        })?
        .collect::<Result<_, _>>()?;
    rewrite_natural_ids(
        tx,
        account_key,
        "volume_range_override",
        Entity::VolumeRangeOverride,
        overrides,
    )?;
    // Day-keyed rows: the day as i64 BE, like goals.
    for (table, entity, column) in [
        ("daily_checkin", Entity::DailyCheckIn, "day"),
        ("cycle_context", Entity::CycleContext, "from_day"),
        ("cycle_period", Entity::CyclePeriod, "start_day"),
        ("cycle_day", Entity::CycleDay, "day"),
        ("cycle_status", Entity::CycleStatus, "day"),
    ] {
        let rows: Vec<([u8; 16], Vec<Vec<u8>>)> = tx
            .prepare(&format!("SELECT id, {column} FROM {table}"))?
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    vec![row.get::<_, i64>(1)?.to_be_bytes().to_vec()],
                ))
            })?
            .collect::<Result<_, _>>()?;
        rewrite_natural_ids(tx, account_key, table, entity, rows)?;
    }
    let week_ranges: Vec<([u8; 16], Vec<Vec<u8>>)> = tx
        .prepare("SELECT id, week_day, muscle FROM week_range")?
        .query_map([], |row| {
            let muscle = u16::try_from(row.get::<_, i64>(2)?).unwrap_or(0);
            Ok((
                row.get(0)?,
                vec![
                    row.get::<_, i64>(1)?.to_be_bytes().to_vec(),
                    muscle.to_be_bytes().to_vec(),
                ],
            ))
        })?
        .collect::<Result<_, _>>()?;
    rewrite_natural_ids(
        tx,
        account_key,
        "week_range",
        Entity::WeekRange,
        week_ranges,
    )?;
    let body_goals: Vec<([u8; 16], Vec<Vec<u8>>)> = tx
        .prepare("SELECT id, kind, from_day FROM body_goal")?
        .query_map([], |row| {
            let kind = u16::try_from(row.get::<_, i64>(1)?).unwrap_or(0);
            Ok((
                row.get(0)?,
                vec![
                    kind.to_be_bytes().to_vec(),
                    row.get::<_, i64>(2)?.to_be_bytes().to_vec(),
                ],
            ))
        })?
        .collect::<Result<_, _>>()?;
    rewrite_natural_ids(tx, account_key, "body_goal", Entity::BodyGoal, body_goals)?;
    let activities: Vec<([u8; 16], Vec<Vec<u8>>)> = tx
        .prepare("SELECT id, source, external_id FROM external_activity")?
        .query_map([], |row| {
            let source = u16::try_from(row.get::<_, i64>(1)?).unwrap_or(0);
            Ok((
                row.get(0)?,
                vec![
                    source.to_be_bytes().to_vec(),
                    row.get::<_, String>(2)?.into_bytes(),
                ],
            ))
        })?
        .collect::<Result<_, _>>()?;
    rewrite_natural_ids(
        tx,
        account_key,
        "external_activity",
        Entity::ExternalActivity,
        activities,
    )?;
    rewrite_starter_routine(tx, account_key)
}

/// Move the starter routine (natural key, see `routines::starter_id`) to
/// the id `account_key` mints, with its versions and shares. Runs before
/// the device key is replaced.
fn rewrite_starter_routine(
    tx: &rusqlite::Transaction<'_>,
    account_key: &[u8; 32],
) -> Result<(), Error> {
    let device_key = crate::profile::user_key(tx)?;
    let old = crate::routines::starter_id(&device_key);
    let new = crate::routines::starter_id(account_key);
    if old == new {
        return Ok(());
    }
    let exists: bool = tx.query_row(
        "SELECT count(*) > 0 FROM routine WHERE id = ?1",
        [old.as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(());
    }
    rewrite_natural_ids(
        tx,
        account_key,
        "routine",
        Entity::Routine,
        vec![(*old.as_bytes(), vec![crate::routines::STARTER_KEY.to_vec()])],
    )?;
    for table in ["routine_version", "routine_share"] {
        tx.execute(
            &format!("UPDATE {table} SET routine_id = ?2 WHERE routine_id = ?1"),
            params![old.as_bytes().as_slice(), new.as_bytes().as_slice()],
        )?;
    }
    tx.execute(
        "UPDATE routine SET upstream_id = ?2 WHERE upstream_id = ?1",
        params![old.as_bytes().as_slice(), new.as_bytes().as_slice()],
    )?;
    Ok(())
}

impl Store {
    /// Return entries a crash left in flight to the queue (run at open).
    pub(crate) fn recover_in_flight(conn: &mut Connection) -> Result<(), Error> {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        requeue_in_flight(&tx, None)?;
        tx.commit()?;
        Ok(())
    }

    /// The account this database is attached to, if any.
    pub fn attached_account(&self) -> Result<Option<Uuid>, Error> {
        let current: Option<[u8; 16]> =
            self.conn()
                .query_row("SELECT user_id FROM sync_state WHERE k = 1", [], |row| {
                    row.get(0)
                })?;
        Ok(current.map(Uuid::from_bytes))
    }

    /// Attach the account: natural-key ids minted under the device key are
    /// rewritten with `account_key` (so every device of the account mints
    /// the same ids), settings yield to an [`AccountOrigin::Existing`]
    /// account's, then sync is allowed.
    pub fn attach_account(
        &mut self,
        user_id: Uuid,
        account_key: &[u8; 32],
        origin: AccountOrigin,
    ) -> Result<(), Error> {
        let current: Option<[u8; 16]> =
            self.conn()
                .query_row("SELECT user_id FROM sync_state WHERE k = 1", [], |row| {
                    row.get(0)
                })?;
        match current {
            Some(current) if current == *user_id.as_bytes() => return Ok(()),
            // Another account's data is on this device: it has to be wiped
            // (logout) first, never mixed.
            Some(_) => return Err(Error::AccountMismatch),
            None => {}
        }
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        rewrite_all_natural_ids(&tx, account_key)?;
        match origin {
            AccountOrigin::Created => {}
            AccountOrigin::Existing => yield_settings_to_account(&tx)?,
        }
        tx.execute(
            "UPDATE sync_state SET user_id = ?1, user_key = ?2, id_epoch = id_epoch + 1
             WHERE k = 1",
            params![user_id.as_bytes().as_slice(), account_key.as_slice()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Push the outbox, then pull and apply the change feed.
    pub fn sync_once<T: Transport>(&mut self, transport: &mut T) -> Result<SyncReport, Error> {
        let (account, read_only): (Option<Vec<u8>>, bool) = self.conn().query_row(
            "SELECT user_id, read_only FROM sync_state WHERE k = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if account.is_none() {
            return Err(Error::NoAccount);
        }
        let mut report = SyncReport {
            read_only,
            ..SyncReport::default()
        };
        // A failing push (rejected batch, server error) must not keep the
        // device from receiving changes: pull anyway, report the push error.
        let mut push_error = None;
        if !read_only {
            // Rows set aside by an older build, and the local changes they
            // held back, get another chance before anything is pushed.
            self.replay_quarantine(&mut report)?;
            for _ in 0..MAX_ROUNDS {
                match self.push_round(transport, &mut report) {
                    Ok(true) if !report.read_only => {}
                    Ok(_) => break,
                    Err(error) => {
                        push_error = Some(error);
                        break;
                    }
                }
            }
        }
        for _ in 0..MAX_ROUNDS {
            if !self.pull_round(transport, &mut report)? || report.read_only {
                break;
            }
        }
        // After a rollback the queued rows go back at once.
        if report.rolled_back && !report.read_only && push_error.is_none() {
            for _ in 0..MAX_ROUNDS {
                match self.push_round(transport, &mut report) {
                    Ok(true) if !report.read_only => {}
                    Ok(_) => break,
                    Err(error) => {
                        push_error = Some(error);
                        break;
                    }
                }
            }
        }
        push_error.map_or(Ok(report), Err)
    }

    /// One push batch; `false` when nothing was pending.
    fn push_round<T: Transport>(
        &mut self,
        transport: &mut T,
        report: &mut SyncReport,
    ) -> Result<bool, Error> {
        let Some(batch) = self.take_batch()? else {
            return Ok(false);
        };
        if batch.ops.is_empty() {
            return Ok(true);
        }
        let sent = now_ms();
        let response = match transport.push(&batch) {
            Ok(response) => response,
            Err(err) => {
                let tx = self
                    .conn_mut()
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                requeue_in_flight(&tx, Some(0))?;
                tx.commit()?;
                return Err(Error::Transport(Box::new(err)));
            }
        };
        self.acknowledge(&batch, &response, sent, report)?;
        self.follow_marks(transport.marks(), report)?;
        Ok(true)
    }

    /// Mark the next ready entries in flight and build their ops; `None`
    /// when nothing is ready.
    fn take_batch(&mut self) -> Result<Option<PushBatch>, Error> {
        type Entry = (i64, [u8; 16], i64, [u8; 16], i64, i64);
        let (device, node): (Vec<u8>, i64) = self.conn().query_row(
            "SELECT device_id, node FROM sync_state WHERE k = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Anything still in flight here was left by a failed acknowledgement.
        requeue_in_flight(&tx, None)?;
        let entries: Vec<Entry> = tx
            .prepare_cached(
                "SELECT seq, op_id, entity, row_id, op, hlc FROM sync_outbox
                 WHERE state = 0 AND (next_attempt_at IS NULL OR next_attempt_at <= ?1)
                 ORDER BY seq LIMIT ?2",
            )?
            .query_map(params![now_ms(), PUSH_BATCH], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        if entries.is_empty() {
            return Ok(None);
        }
        let mut ops = Vec::with_capacity(entries.len());
        let mut bytes = 0_usize;
        for (seq, op_id, entity, row_id, op, hlc) in entries {
            let row_id = Uuid::from_bytes(row_id);
            let spec = u16::try_from(entity)
                .ok()
                .and_then(Entity::from_code)
                .and_then(spec::of);
            let payload = match spec {
                Some(spec) => payload::build(&tx, spec, row_id)?,
                None => None,
            };
            let Some(payload) = payload else {
                // The row is gone or the entity unknown: nothing to send.
                tx.execute("DELETE FROM sync_outbox WHERE seq = ?1", [seq])?;
                continue;
            };
            // Byte budget: the rest waits for the next round.
            if !ops.is_empty() && bytes + payload.len() > PUSH_BYTES {
                break;
            }
            bytes += payload.len();
            tx.execute("UPDATE sync_outbox SET state = 1 WHERE seq = ?1", [seq])?;
            ops.push(PushOp {
                op_id: Uuid::from_bytes(op_id),
                entity: u16::try_from(entity).map_err(|_| Error::OutOfRange("entity"))?,
                row_id,
                op: u16::try_from(op).map_err(|_| Error::OutOfRange("op"))?,
                hlc: u64::try_from(hlc).map_err(|_| Error::OutOfRange("hlc"))?,
                node,
                payload_ver: PAYLOAD_VERSION,
                payload,
            });
        }
        tx.commit()?;
        Ok(Some(PushBatch {
            device_id: Uuid::from_slice(&device).map_err(|_| Error::OutOfRange("device"))?,
            proto: PROTO,
            ops,
        }))
    }

    /// Apply the server's answers to a pushed batch.
    fn acknowledge(
        &mut self,
        batch: &PushBatch,
        response: &PushResponse,
        sent: i64,
        report: &mut SyncReport,
    ) -> Result<(), Error> {
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for outcome in &response.outcomes {
            let Some(op) = batch.ops.iter().find(|op| op.op_id == outcome.op_id) else {
                continue;
            };
            let op_id = op.op_id.as_bytes().as_slice();
            match outcome.result {
                // Stored as sent: the revision is ours, so an older feed
                // entry never reverts the row.
                PushResult::Applied { server_rev } => {
                    tx.execute("DELETE FROM sync_outbox WHERE op_id = ?1", [op_id])?;
                    if let Some(spec) = Entity::from_code(op.entity).and_then(spec::of) {
                        tx.execute(
                            &format!(
                                "UPDATE {} SET server_rev = ?2 WHERE id = ?1
                                 AND (server_rev IS NULL OR server_rev < ?2)",
                                spec.table
                            ),
                            params![op.row_id.as_bytes().as_slice(), server_rev],
                        )?;
                    }
                    report.pushed += 1;
                }
                // Merged with fields of other devices: the stored version
                // differs from ours and comes back by pull.
                PushResult::Merged { .. } => {
                    tx.execute("DELETE FROM sync_outbox WHERE op_id = ?1", [op_id])?;
                    report.pushed += 1;
                }
                PushResult::Superseded { .. } => {
                    tx.execute("DELETE FROM sync_outbox WHERE op_id = ?1", [op_id])?;
                    report.superseded += 1;
                }
                PushResult::Rejected {
                    code: code @ (reject::FUTURE_CLOCK | reject::STORED_UNREADABLE | reject::QUOTA),
                } => {
                    let attempts: i64 = tx.query_row(
                        "SELECT attempts FROM sync_outbox WHERE op_id = ?1",
                        [op_id],
                        |row| row.get(0),
                    )?;
                    if code == reject::FUTURE_CLOCK && attempts + 1 >= FUTURE_CLOCK_RESTAMP_AFTER {
                        restamp_ahead(&tx, op, response.server_time_ms)?;
                        report.restamped += 1;
                        continue;
                    }
                    let floor = if code == reject::FUTURE_CLOCK {
                        FUTURE_CLOCK_RETRY_MS
                    } else {
                        0
                    };
                    tx.execute(
                        "UPDATE sync_outbox SET state = 0, attempts = ?2, next_attempt_at = ?3,
                           error_code = ?4
                         WHERE op_id = ?1",
                        params![
                            op_id,
                            attempts + 1,
                            now_ms() + floor.max(backoff(attempts + 1)?),
                            code
                        ],
                    )?;
                    report.retried += 1;
                }
                // The id carries other content on the server (an answer
                // lost before the row changed): the row goes again under a
                // fresh id.
                PushResult::Rejected {
                    code: reject::REPLAYED,
                } => {
                    tx.execute(
                        "UPDATE sync_outbox SET state = 0, op_id = ?2 WHERE op_id = ?1",
                        params![op_id, Uuid::now_v7().as_bytes().as_slice()],
                    )?;
                    report.retried += 1;
                }
                PushResult::Rejected { code } => {
                    tx.execute(
                        "UPDATE sync_outbox SET state = 2, error_code = ?2 WHERE op_id = ?1",
                        params![op_id, code],
                    )?;
                    report.rejected += 1;
                }
            }
        }
        // Ops the server did not answer go back to the queue, with backoff.
        requeue_in_flight(&tx, Some(0))?;
        update_clock(
            &tx,
            response.server_time_ms,
            sent,
            response.min_proto,
            report,
        )?;
        tx.commit()?;
        Ok(())
    }

    /// One pull page; `false` when the feed is drained.
    fn pull_round<T: Transport>(
        &mut self,
        transport: &mut T,
        report: &mut SyncReport,
    ) -> Result<bool, Error> {
        let resync = self.resync_state()?;
        let cursor: i64 = self
            .conn()
            .query_row(
                "SELECT cursor FROM sync_cursor WHERE stream = ?1",
                [STREAM_OWN],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let sent = now_ms();
        let page = transport
            .pull(STREAM_OWN, cursor, PULL_PAGE)
            .map_err(|err| Error::Transport(Box::new(err)))?;
        if self.follow_marks(transport.marks(), report)? {
            // Read again from the start (nothing local is erased for not
            // coming back: the server lost it, the device still has it).
            return Ok(true);
        }
        if cursor > 0 && page.horizon > cursor {
            // Deletes between the cursor and the horizon were purged on the
            // server: start over from 0 and drop what does not come back.
            self.start_resync(page.horizon)?;
            return Ok(true);
        }
        let mut tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        update_clock(&tx, page.server_time_ms, sent, page.min_proto, report)?;
        if report.read_only {
            // An old build stops applying rows it may misread.
            tx.commit()?;
            return Ok(false);
        }
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        let mut local_seq: i64 =
            tx.query_row("SELECT local_seq FROM sync_state WHERE k = 1", [], |row| {
                row.get(0)
            })?;
        let mut newest = 0_u64;
        for row in &page.rows {
            newest = newest.max(row.hlc);
            if resync.is_some() {
                tx.execute(
                    "INSERT INTO temp.resync_seen (entity, id) VALUES (?1, ?2)
                     ON CONFLICT DO NOTHING",
                    params![row.entity, row.row_id.as_bytes().as_slice()],
                )?;
            }
            let savepoint = tx.savepoint()?;
            match apply_remote(&savepoint, row, &mut local_seq) {
                Ok(true) => {
                    savepoint.commit()?;
                    report.applied += 1;
                }
                Ok(false) => savepoint.commit()?,
                Err(ApplyError::Quarantine(reason)) => {
                    drop(savepoint);
                    quarantine(&tx, row, reason)?;
                    report.quarantined += 1;
                }
                // The page is rolled back and the cursor stays: retried later.
                Err(ApplyError::Fatal(error)) => return Err(error),
            }
        }
        if let Some(horizon) = resync
            && !page.more
        {
            erase_unseen(&mut tx, horizon, &mut local_seq)?;
            tx.execute("DELETE FROM sync_cursor WHERE stream = ?1", [RESYNC_STREAM])?;
            tx.execute("DELETE FROM temp.resync_seen", [])?;
        }
        receive_clock(&tx, newest)?;
        tx.execute(
            "UPDATE sync_state SET local_seq = ?1 WHERE k = 1",
            [local_seq],
        )?;
        tx.execute(
            "INSERT INTO sync_cursor (stream, cursor, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (stream) DO UPDATE SET cursor = excluded.cursor,
               updated_at = excluded.updated_at",
            params![STREAM_OWN, page.next.max(cursor), now_ms()],
        )?;
        tx.commit()?;
        Ok(page.more)
    }

    /// The horizon of a resync in progress. A resync whose record of seen
    /// rows was lost (the app restarted) starts over.
    fn resync_state(&mut self) -> Result<Option<i64>, Error> {
        let horizon: Option<i64> = self
            .conn()
            .query_row(
                "SELECT cursor FROM sync_cursor WHERE stream = ?1",
                [RESYNC_STREAM],
                |row| row.get(0),
            )
            .optional()?;
        let Some(horizon) = horizon else {
            return Ok(None);
        };
        let tracked: bool = self.conn().query_row(
            "SELECT count(*) > 0 FROM temp.sqlite_master WHERE name = 'resync_seen'",
            [],
            |row| row.get(0),
        )?;
        if !tracked {
            self.start_resync(horizon)?;
        }
        Ok(Some(horizon))
    }

    /// Follow what the server said about its data: remember its epoch, and
    /// when it changed (or a pull's cursor was ahead of the server) treat
    /// the server as restored from a backup: [`Store::resend_everything`].
    /// `true` when that happened.
    fn follow_marks(&mut self, marks: ServerMarks, report: &mut SyncReport) -> Result<bool, Error> {
        let known: Option<[u8; 16]> = self.conn().query_row(
            "SELECT server_epoch FROM sync_state WHERE k = 1",
            [],
            |row| row.get(0),
        )?;
        let changed = matches!(
            (known, marks.epoch),
            (Some(known), Some(epoch)) if known != *epoch.as_bytes()
        );
        if !changed && marks.cursor_ahead.is_none() {
            if let Some(epoch) = marks.epoch
                && known != Some(*epoch.as_bytes())
            {
                self.conn().execute(
                    "UPDATE sync_state SET server_epoch = ?1 WHERE k = 1",
                    [epoch.as_bytes().as_slice()],
                )?;
            }
            return Ok(false);
        }
        self.resend_everything(marks.epoch)?;
        report.rolled_back = true;
        Ok(true)
    }

    /// Queue every row again (live ones as upserts, tombstones as deletes:
    /// a delete the server kept still wins), forget the revisions the server
    /// gave, and read the feed from the start. The server's new `epoch` is
    /// kept in the same transaction: a resend that fails leaves the old
    /// one, so the next round detects the restore again.
    fn resend_everything(&mut self, epoch: Option<Uuid>) -> Result<(), Error> {
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = now_ms();
        if let Some(epoch) = epoch {
            tx.execute(
                "UPDATE sync_state SET server_epoch = ?1 WHERE k = 1",
                [epoch.as_bytes().as_slice()],
            )?;
        }
        for spec in spec::TABLES {
            let entity = spec.entity.code();
            let rows: Vec<([u8; 16], i64, bool)> = tx
                .prepare(&format!(
                    "SELECT t.id, t.hlc, t.deleted_at IS NOT NULL FROM {} t
                     WHERE NOT EXISTS (SELECT 1 FROM sync_outbox o
                       WHERE o.entity = ?1 AND o.row_id = t.id AND o.state = 0)",
                    spec.table
                ))?
                .query_map([entity], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<Result<_, _>>()?;
            for (id, hlc, deleted) in rows {
                let op = if deleted { Op::Delete } else { Op::Upsert };
                tx.execute(
                    "INSERT INTO sync_outbox (op_id, entity, row_id, op, hlc, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        Uuid::now_v7().as_bytes().as_slice(),
                        entity,
                        id.as_slice(),
                        op.code(),
                        hlc,
                        now
                    ],
                )?;
            }
            tx.execute(&format!("UPDATE {} SET server_rev = NULL", spec.table), [])?;
        }
        tx.execute(
            "INSERT INTO sync_cursor (stream, cursor, updated_at) VALUES (?1, 0, ?2)
             ON CONFLICT (stream) DO UPDATE SET cursor = 0, updated_at = excluded.updated_at",
            params![STREAM_OWN, now],
        )?;
        tx.execute("DELETE FROM sync_cursor WHERE stream = ?1", [RESYNC_STREAM])?;
        tx.commit()?;
        Ok(())
    }

    /// Apply the rows set aside for a newer build that this build reads
    /// (it was updated), in revision order; their held-back local changes
    /// compete in the merge. Rows still unreadable stay. Held-back changes
    /// of rows no longer set aside are queued again.
    fn replay_quarantine(&mut self, report: &mut SyncReport) -> Result<(), Error> {
        let rows: Vec<RemoteRow> = self
            .conn()
            .prepare_cached(
                "SELECT entity, row_id, op, hlc, node, server_rev, payload_ver, payload
                 FROM sync_quarantine WHERE stream = ?1 ORDER BY server_rev",
            )?
            .query_map([STREAM_OWN], |row| {
                Ok(RemoteRow {
                    entity: row.get(0)?,
                    row_id: Uuid::from_bytes(row.get(1)?),
                    op: row.get(2)?,
                    hlc: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                    node: row.get(4)?,
                    server_rev: row.get(5)?,
                    payload_ver: row.get(6)?,
                    payload: row.get::<_, Option<Vec<u8>>>(7)?.unwrap_or_default(),
                })
            })?
            .collect::<Result<_, _>>()?;
        let mut tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        let mut local_seq: i64 =
            tx.query_row("SELECT local_seq FROM sync_state WHERE k = 1", [], |row| {
                row.get(0)
            })?;
        for row in &rows {
            let savepoint = tx.savepoint()?;
            match apply_remote(&savepoint, row, &mut local_seq) {
                Ok(applied) => {
                    savepoint.commit()?;
                    tx.execute(
                        "DELETE FROM sync_quarantine WHERE stream = ?1 AND server_rev = ?2",
                        params![STREAM_OWN, row.server_rev],
                    )?;
                    if applied {
                        report.applied += 1;
                    }
                }
                Err(ApplyError::Quarantine(_)) => drop(savepoint),
                Err(ApplyError::Fatal(error)) => return Err(error),
            }
        }
        // Held back for a version that is no longer set aside: a pending
        // entry of the row already carries its current content, otherwise
        // the entry is queued again.
        let orphan = "state = ?1 AND error_code = ?2 AND NOT EXISTS (
               SELECT 1 FROM sync_quarantine q
               WHERE q.entity = sync_outbox.entity AND q.row_id = sync_outbox.row_id)";
        tx.execute(
            &format!(
                "DELETE FROM sync_outbox WHERE {orphan} AND EXISTS (
                   SELECT 1 FROM sync_outbox p WHERE p.state = 0
                     AND p.entity = sync_outbox.entity AND p.row_id = sync_outbox.row_id)"
            ),
            params![FAILED, ERROR_NEEDS_UPDATE],
        )?;
        tx.execute(
            &format!("UPDATE sync_outbox SET state = 0, error_code = NULL WHERE {orphan}"),
            params![FAILED, ERROR_NEEDS_UPDATE],
        )?;
        tx.execute(
            "UPDATE sync_state SET local_seq = ?1 WHERE k = 1",
            [local_seq],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Restart the own stream from 0, remembering `horizon` and every row
    /// pulled until the feed ends.
    fn start_resync(&mut self, horizon: i64) -> Result<(), Error> {
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS resync_seen (
               entity INTEGER NOT NULL, id BLOB NOT NULL, PRIMARY KEY (entity, id)
             ) WITHOUT ROWID;
             DELETE FROM temp.resync_seen;",
        )?;
        let now = now_ms();
        for (stream, cursor) in [(STREAM_OWN, 0), (RESYNC_STREAM, horizon)] {
            tx.execute(
                "INSERT INTO sync_cursor (stream, cursor, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (stream) DO UPDATE SET cursor = excluded.cursor,
                   updated_at = excluded.updated_at",
                params![stream, cursor, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// `sync_cursor` row that marks a resync in progress; its cursor is the
/// horizon that started it.
const RESYNC_STREAM: u16 = 1001;

/// After a resync pulled the whole feed: synced rows at or below `horizon`
/// that did not come back were deleted on the server and their tombstones
/// purged since; erase them like a pulled tombstone (server node 0, a clock
/// past the local one, revision `horizon`).
fn erase_unseen(tx: &mut Transaction<'_>, horizon: i64, local_seq: &mut i64) -> Result<(), Error> {
    let wall = u64::try_from(now_ms()).unwrap_or(0) << 16;
    for spec in spec::TABLES {
        let entity = spec.entity.code();
        let unseen: Vec<([u8; 16], i64)> = tx
            .prepare(&format!(
                "SELECT t.id, t.hlc FROM {} t
                 WHERE t.server_rev IS NOT NULL AND t.server_rev < ?1 AND t.deleted_at IS NULL
                   AND NOT EXISTS (SELECT 1 FROM temp.resync_seen s
                                   WHERE s.entity = ?2 AND s.id = t.id)",
                spec.table
            ))?
            .query_map(params![horizon, entity], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        for (id, hlc) in unseen {
            let row_id = Uuid::from_bytes(id);
            let local = payload::build_record(tx, spec, row_id)?.unwrap_or_default();
            let clock = wall.max(u64::try_from(hlc).unwrap_or(0).saturating_add(1));
            let tombstone = merge::erase(&local, now_ms(), clock, 0);
            let row = RemoteRow {
                entity,
                row_id,
                op: Op::Delete.code(),
                hlc: clock,
                node: 0,
                server_rev: horizon,
                payload_ver: PAYLOAD_VERSION,
                payload: tombstone.encode(),
            };
            let savepoint = tx.savepoint()?;
            match apply_remote(&savepoint, &row, local_seq) {
                Ok(_) => savepoint.commit()?,
                Err(ApplyError::Quarantine(_)) => drop(savepoint),
                Err(ApplyError::Fatal(error)) => return Err(error),
            }
        }
    }
    Ok(())
}

/// Server clock offset (bounded) and protocol gate.
fn update_clock(
    tx: &Transaction<'_>,
    server_time_ms: i64,
    sent_ms: i64,
    min_proto: u32,
    report: &mut SyncReport,
) -> Result<(), Error> {
    let midpoint = sent_ms + (now_ms() - sent_ms) / 2;
    let offset = server_time_ms
        .saturating_sub(midpoint)
        .clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
    report.read_only = min_proto > PROTO;
    tx.execute(
        "UPDATE sync_state SET server_offset_ms = ?1, read_only = ?2 WHERE k = 1",
        params![offset, report.read_only],
    )?;
    Ok(())
}

/// Give the row of `op` a clock from the server's time `server_ms` (the
/// device's own clock, `hlc_last`, goes back too when it is ahead): the row
/// clock and every field clock ahead of the server, then queue it again at
/// once with the new clock. The server never stored the clocks dropped.
fn restamp_ahead(tx: &Transaction<'_>, op: &PushOp, server_ms: i64) -> Result<(), Error> {
    let wall = u64::try_from(server_ms).unwrap_or(0);
    let (last, node): (i64, i64) = tx.query_row(
        "SELECT hlc_last, node FROM sync_state WHERE k = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let ahead = Hlc::default().tick(wall.saturating_add(MAX_AHEAD_MS)).get();
    let last = u64::try_from(last).unwrap_or(0);
    let base = if last > ahead {
        Hlc::default()
    } else {
        Hlc::from_raw(last)
    };
    let hlc = base.tick(wall);
    tx.execute(
        "UPDATE sync_state SET hlc_last = ?1 WHERE k = 1",
        [sql_hlc(hlc)?],
    )?;
    let row_id = op.row_id.as_bytes().as_slice();
    if let Some(spec) = Entity::from_code(op.entity).and_then(spec::of) {
        tx.execute(
            &format!(
                "UPDATE {} SET hlc = ?2, node = ?3 WHERE id = ?1",
                spec.table
            ),
            params![row_id, sql_hlc(hlc)?, node],
        )?;
        if spec.per_field
            && let Some(record) = payload::build_record(tx, spec, op.row_id)?
        {
            let clocks: std::collections::BTreeMap<u16, merge::FieldClock> =
                merge::read_clocks(&record)?
                    .into_iter()
                    .map(|(tag, clock)| {
                        let clock = if clock.hlc > ahead {
                            merge::FieldClock {
                                hlc: hlc.get(),
                                node,
                                hash: clock.hash,
                            }
                        } else {
                            clock
                        };
                        (tag, clock)
                    })
                    .collect();
            tx.execute(
                &format!("UPDATE {} SET field_hlc = ?2 WHERE id = ?1", spec.table),
                params![row_id, merge::write_clocks(&clocks).encode()],
            )?;
        }
    }
    tx.execute(
        "UPDATE sync_outbox SET state = 0, hlc = ?2, attempts = 0, next_attempt_at = NULL,
           error_code = NULL
         WHERE op_id = ?1",
        params![op.op_id.as_bytes().as_slice(), sql_hlc(hlc)?],
    )?;
    Ok(())
}

/// HLC receive rule, bounded: never adopt a clock far ahead of ours.
fn receive_clock(tx: &Transaction<'_>, remote: u64) -> Result<(), Error> {
    let (last, offset): (i64, i64) = tx.query_row(
        "SELECT hlc_last, server_offset_ms FROM sync_state WHERE k = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let wall = u64::try_from(now_ms().saturating_add(offset)).unwrap_or(0);
    let remote = Hlc::from_raw(remote);
    if remote.millis() > wall.saturating_add(MAX_AHEAD_MS) {
        return Ok(());
    }
    let merged = Hlc::from_raw(u64::try_from(last).unwrap_or(0)).receive(remote, wall);
    tx.execute(
        "UPDATE sync_state SET hlc_last = ?1 WHERE k = 1",
        [sql_hlc(merged)?],
    )?;
    Ok(())
}

/// Why a remote row was not written.
enum ApplyError {
    /// This build cannot store it: set it aside, keep going.
    Quarantine(i64),
    /// The database failed (busy, I/O, …): abort the page, keep the cursor.
    Fatal(Error),
}

impl From<rusqlite::Error> for ApplyError {
    fn from(error: rusqlite::Error) -> Self {
        // Only a row the schema refuses is quarantined; anything else is the
        // database failing, and skipping the row would lose it.
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
            Self::Quarantine(CONSTRAINT)
        } else {
            Self::Fatal(Error::Sqlite(error))
        }
    }
}

impl From<Error> for ApplyError {
    fn from(error: Error) -> Self {
        match error {
            Error::Sqlite(error) => error.into(),
            Error::Payload(_) => Self::Quarantine(UNDECODABLE),
            other => Self::Fatal(other),
        }
    }
}

/// Write a remote row when the rules say so. `Ok(false)`: kept the local
/// version.
fn apply_remote(
    conn: &Connection,
    row: &RemoteRow,
    local_seq: &mut i64,
) -> Result<bool, ApplyError> {
    let spec = Entity::from_code(row.entity)
        .and_then(spec::of)
        .ok_or(ApplyError::Quarantine(UNKNOWN_ENTITY))?;
    let columns = Columns::of(conn, spec.table)?;
    let member_columns = match spec.members {
        Some(members) => Some(Columns::of(conn, members.table)?),
        None => None,
    };
    let remote_record = Tlv::decode(&row.payload, payload::PAYLOAD_LIMIT)
        .map_err(|_| ApplyError::Quarantine(UNDECODABLE))?;
    let mut decoded = payload::decode(&row.payload, spec, &columns, member_columns.as_ref())?;
    let mut hlc = i64::try_from(row.hlc).map_err(|_| ApplyError::Quarantine(UNDECODABLE))?;
    let mut node = row.node;
    Op::from_code(row.op).ok_or(ApplyError::Quarantine(UNDECODABLE))?;

    // This build reads the row: local changes held back because an
    // unreadable version of it was set aside compete again.
    conn.execute(
        "UPDATE sync_outbox SET state = 0, error_code = NULL
         WHERE entity = ?1 AND row_id = ?2 AND state = ?3 AND error_code = ?4",
        params![
            row.entity,
            row.row_id.as_bytes().as_slice(),
            FAILED,
            ERROR_NEEDS_UPDATE
        ],
    )?;
    let local = read_local(conn, spec, row.row_id)?;
    // Rejected entries do not compete: the server refused them.
    let pending: Option<u16> = conn
        .query_row(
            "SELECT op FROM sync_outbox WHERE entity = ?1 AND row_id = ?2 AND state < 2
             ORDER BY state = 0 DESC, seq DESC LIMIT 1",
            params![row.entity, row.row_id.as_bytes().as_slice()],
            |row| row.get(0),
        )
        .optional()?;

    // Whether a local change survives the merge and still has to be pushed.
    let mut keep_outbox = false;
    if let Some(local) = &local {
        if local
            .server_rev
            .is_some_and(|known| row.server_rev <= known)
        {
            // An older revision than the one already applied.
            return Ok(false);
        }
        let local_record = payload::build_record(conn, spec, row.row_id)?.unwrap_or_default();
        if local_record == remote_record {
            // Our own write coming back (or a no-op): record the revision.
            conn.execute(
                &format!("UPDATE {} SET server_rev = ?2 WHERE id = ?1", spec.table),
                params![row.row_id.as_bytes().as_slice(), row.server_rev],
            )?;
            return Ok(false);
        }
        if let Some(pending) = pending {
            // An unpushed local change: the shared rules decide.
            let stored = Version {
                op: pending,
                hlc: u64::try_from(local.hlc).unwrap_or(0),
                node: local.node,
                payload: &local_record,
            };
            let incoming = Version {
                op: row.op,
                hlc: row.hlc,
                node: row.node,
                payload: &remote_record,
            };
            match merge::resolve(&stored, &incoming)
                .map_err(|_| ApplyError::Quarantine(UNDECODABLE))?
            {
                Outcome::KeepStored => return Ok(false),
                Outcome::Merged {
                    payload: merged,
                    hlc: merged_hlc,
                    node: merged_node,
                } if !same_values(&merged, &remote_record) => {
                    decoded =
                        payload::decode(&merged.encode(), spec, &columns, member_columns.as_ref())?;
                    hlc = i64::try_from(merged_hlc)
                        .map_err(|_| ApplyError::Quarantine(UNDECODABLE))?;
                    node = merged_node;
                    keep_outbox = true;
                }
                // A merge with the same values (other clocks) leaves nothing
                // of ours to push.
                Outcome::TakeIncoming | Outcome::Merged { .. } => {}
            }
        }
        // Without an unpushed change the server version is the truth.
    }

    *local_seq += 1;
    payload::write(
        conn,
        spec,
        row.row_id,
        &decoded,
        RowStamp {
            hlc,
            node,
            server_rev: row.server_rev,
            local_seq: *local_seq,
        },
    )?;
    settle_outbox(conn, row, keep_outbox.then_some(hlc))?;
    after_apply(conn, spec, row, &decoded, local.and_then(|local| local.day))?;
    Ok(true)
}

/// Outbox of a row after a remote version was written. `merged_hlc`: the
/// merge kept local fields the server lacks, so the merged row is pushed as
/// a new op (the queued one may already hold a receipt for the older
/// payload) and its clock never goes back. `None`: the remote version won and
/// unpushed local changes of the row are moot.
fn settle_outbox(
    conn: &Connection,
    row: &RemoteRow,
    merged_hlc: Option<i64>,
) -> Result<(), rusqlite::Error> {
    let row_id = row.row_id.as_bytes().as_slice();
    match merged_hlc {
        Some(hlc) => conn.execute(
            "UPDATE sync_outbox SET hlc = max(hlc, ?3),
               op_id = CASE WHEN seq = (SELECT max(seq) FROM sync_outbox
                 WHERE entity = ?1 AND row_id = ?2 AND state < 2) THEN ?4 ELSE op_id END
             WHERE entity = ?1 AND row_id = ?2 AND state < 2",
            params![
                row.entity,
                row_id,
                hlc,
                Uuid::now_v7().as_bytes().as_slice()
            ],
        )?,
        None => conn.execute(
            "DELETE FROM sync_outbox WHERE entity = ?1 AND row_id = ?2 AND state < 2",
            params![row.entity, row_id],
        )?,
    };
    Ok(())
}

/// Whether two payloads carry the same values (field clocks aside).
fn same_values(a: &Tlv, b: &Tlv) -> bool {
    let values = |payload: &Tlv| {
        let mut values = payload.clone();
        values.remove(spec::TAG_FIELD_HLC);
        values
    };
    values(a) == values(b)
}

/// Bookkeeping after a remote row was written: quarantine, derived-data
/// days, exercise index.
fn after_apply(
    conn: &Connection,
    spec: &TableSpec,
    row: &RemoteRow,
    decoded: &payload::Decoded,
    old_day: Option<i64>,
) -> Result<(), ApplyError> {
    // Older quarantined versions of the row must never be replayed.
    conn.execute(
        "DELETE FROM sync_quarantine WHERE entity = ?1 AND row_id = ?2 AND server_rev < ?3",
        params![row.entity, row.row_id.as_bytes().as_slice(), row.server_rev],
    )?;
    // Derived data of the day the row left.
    if let Some(old_day) = old_day
        && decoded.value(spec, "day") != Some(&Value::Integer(old_day))
    {
        conn.execute(
            "INSERT OR IGNORE INTO derived_touched_day (day) VALUES (?1)",
            [old_day],
        )?;
    }
    if decoded.deleted_at != Value::Null {
        return Ok(());
    }
    if let Some(Value::Blob(exercise)) = match spec.entity {
        Entity::SetEntry => decoded.value(spec, "exercise_id").cloned(),
        Entity::CustomExercise => Some(Value::Blob(row.row_id.as_bytes().to_vec())),
        _ => None,
    } {
        let source = match Uuid::from_slice(&exercise).map(|id| id.get_version_num()) {
            Ok(5) => 1,
            Ok(7) => 2,
            _ => 0,
        };
        conn.execute(
            "INSERT INTO exercise_ref (id, src) VALUES (?1, ?2) ON CONFLICT (id) DO NOTHING",
            params![exercise, source],
        )?;
    }
    Ok(())
}

fn read_local(conn: &Connection, spec: &TableSpec, id: Uuid) -> Result<Option<Local>, Error> {
    let has_day = spec.columns.contains(&"day");
    let sql = format!(
        "SELECT hlc, node, {}, server_rev FROM {} WHERE id = ?1",
        if has_day { "day" } else { "NULL" },
        spec.table
    );
    Ok(conn
        .query_row(&sql, [id.as_bytes().as_slice()], |row| {
            Ok(Local {
                hlc: row.get(0)?,
                node: row.get(1)?,

                day: row.get(2)?,
                server_rev: row.get(3)?,
            })
        })
        .optional()?)
}

/// Set a row aside for a newer build; its unpushed local changes would
/// overwrite data this build cannot see, so they fail as "needs update".
fn quarantine(tx: &Transaction<'_>, row: &RemoteRow, reason: i64) -> Result<(), Error> {
    tx.execute(
        "DELETE FROM sync_quarantine WHERE entity = ?1 AND row_id = ?2 AND server_rev < ?3",
        params![row.entity, row.row_id.as_bytes().as_slice(), row.server_rev],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO sync_quarantine
           (stream, server_rev, entity, row_id, op, hlc, node, payload_ver, payload, reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            STREAM_OWN,
            row.server_rev,
            row.entity,
            row.row_id.as_bytes().as_slice(),
            row.op,
            i64::try_from(row.hlc).unwrap_or(i64::MAX),
            row.node,
            row.payload_ver,
            row.payload,
            reason,
        ],
    )?;
    tx.execute(
        "UPDATE sync_outbox SET state = ?3, error_code = ?4 WHERE entity = ?1 AND row_id = ?2",
        params![
            row.entity,
            row.row_id.as_bytes().as_slice(),
            FAILED,
            ERROR_NEEDS_UPDATE
        ],
    )?;
    Ok(())
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]
mod tests {
    use jiff::Timestamp;
    use jiff::civil::date;
    use myos_core::session::SessionOrigin;

    use super::*;
    use crate::{DatabaseKey, SessionDraft};

    /// A server with nothing new: pushes are applied, the feed is empty.
    struct Quiet {
        pushed: Vec<PushOp>,
    }

    impl Transport for Quiet {
        type Error = std::io::Error;

        fn push(&mut self, batch: &PushBatch) -> Result<PushResponse, Self::Error> {
            let outcomes = batch
                .ops
                .iter()
                .map(|op| PushOutcome {
                    op_id: op.op_id,
                    result: PushResult::Applied { server_rev: 100 },
                })
                .collect();
            self.pushed.extend(batch.ops.iter().cloned());
            Ok(PushResponse {
                outcomes,
                server_time_ms: now_ms(),
                min_proto: PROTO,
            })
        }

        fn pull(&mut self, _stream: u16, after: i64, _limit: u32) -> Result<PullPage, Self::Error> {
            Ok(PullPage {
                rows: Vec::new(),
                next: after,
                more: false,
                server_time_ms: now_ms(),
                min_proto: PROTO,
                horizon: 0,
            })
        }
    }

    /// [`Quiet`] behind a server that reports a data epoch.
    struct WithEpoch {
        quiet: Quiet,
        epoch: Uuid,
    }

    impl Transport for WithEpoch {
        type Error = std::io::Error;

        fn push(&mut self, batch: &PushBatch) -> Result<PushResponse, Self::Error> {
            self.quiet.push(batch)
        }

        fn pull(&mut self, stream: u16, after: i64, limit: u32) -> Result<PullPage, Self::Error> {
            self.quiet.pull(stream, after, limit)
        }

        fn marks(&self) -> ServerMarks {
            ServerMarks {
                epoch: Some(self.epoch),
                cursor_ahead: None,
            }
        }
    }

    /// A server that refuses ops whose clock is more than a minute ahead
    /// of its own.
    struct StrictClock {
        quiet: Quiet,
        refused: u32,
    }

    impl Transport for StrictClock {
        type Error = std::io::Error;

        fn push(&mut self, batch: &PushBatch) -> Result<PushResponse, Self::Error> {
            let limit = u64::try_from(now_ms() + 60_000).unwrap();
            let (ahead, fine): (Vec<PushOp>, Vec<PushOp>) = batch
                .ops
                .iter()
                .cloned()
                .partition(|op| Hlc::from_raw(op.hlc).millis() > limit);
            self.refused += u32::try_from(ahead.len()).unwrap();
            let mut response = self.quiet.push(&PushBatch {
                ops: fine,
                ..batch.clone()
            })?;
            response.outcomes.extend(ahead.iter().map(|op| PushOutcome {
                op_id: op.op_id,
                result: PushResult::Rejected {
                    code: reject::FUTURE_CLOCK,
                },
            }));
            Ok(response)
        }

        fn pull(&mut self, stream: u16, after: i64, limit: u32) -> Result<PullPage, Self::Error> {
            self.quiet.pull(stream, after, limit)
        }
    }

    #[test]
    fn a_row_stamped_by_a_clock_from_the_future_gets_a_fresh_clock() {
        let mut store = device();
        // The device's clock ran a day ahead when the session was written.
        let ahead = Hlc::default()
            .tick(u64::try_from(now_ms() + 86_400_000).unwrap())
            .get();
        store
            .conn()
            .execute(
                "UPDATE sync_state SET hlc_last = ?1 WHERE k = 1",
                [i64::try_from(ahead).unwrap()],
            )
            .unwrap();
        store
            .start_session(SessionDraft {
                started_at: Timestamp::from_second(1_795_000_000).unwrap(),
                day: date(2026, 11, 18),
                tz_offset_min: 0,
                origin: SessionOrigin::Manual,
            })
            .unwrap();
        let mut server = StrictClock {
            quiet: Quiet { pushed: Vec::new() },
            refused: 0,
        };
        let mut restamped = 0;
        for _ in 0..=u32::try_from(FUTURE_CLOCK_RESTAMP_AFTER).unwrap() {
            // Skip the backoff between rounds.
            store
                .conn()
                .execute("UPDATE sync_outbox SET next_attempt_at = NULL", [])
                .unwrap();
            restamped += store.sync_once(&mut server).unwrap().restamped;
        }
        assert_eq!(restamped, 1);
        assert_eq!(
            server.refused,
            u32::try_from(FUTURE_CLOCK_RESTAMP_AFTER).unwrap()
        );
        assert_eq!(server.quiet.pushed.len(), 1, "sent with its fresh clock");
        assert_eq!(store.pending_outbox(10).unwrap().len(), 0);
        let last: i64 = store
            .conn()
            .query_row("SELECT hlc_last FROM sync_state WHERE k = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(
            Hlc::from_raw(u64::try_from(last).unwrap()).millis()
                <= u64::try_from(now_ms() + 60_000).unwrap(),
            "the device's clock came back too"
        );
    }

    #[test]
    fn a_restore_seen_while_resending_fails_is_seen_again() {
        let mut store = device();
        store
            .start_session(SessionDraft {
                started_at: Timestamp::from_second(1_795_000_000).unwrap(),
                day: date(2026, 11, 18),
                tz_offset_min: 0,
                origin: SessionOrigin::Manual,
            })
            .unwrap();
        let mut server = WithEpoch {
            quiet: Quiet { pushed: Vec::new() },
            epoch: Uuid::from_u128(1),
        };
        store.sync_once(&mut server).unwrap();
        // The server comes back from a backup; queueing the rows again
        // fails (a full disk).
        server.epoch = Uuid::from_u128(2);
        store
            .conn()
            .execute_batch(
                "CREATE TEMP TRIGGER full BEFORE INSERT ON sync_outbox
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;",
            )
            .unwrap();
        assert!(store.sync_once(&mut server).is_err());
        store.conn().execute_batch("DROP TRIGGER full;").unwrap();
        let report = store.sync_once(&mut server).unwrap();
        assert!(report.rolled_back, "the restore is still detected");
    }

    fn device() -> Store {
        let mut store = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
        store
            .attach_account(Uuid::now_v7(), &[42; 32], AccountOrigin::Existing)
            .unwrap();
        store
    }

    #[test]
    fn rows_set_aside_by_an_older_build_are_replayed_and_free_held_back_changes() {
        let mut store = device();
        let session = store
            .start_session(SessionDraft {
                started_at: Timestamp::from_second(1_795_000_000).unwrap(),
                day: date(2026, 11, 18),
                tz_offset_min: 0,
                origin: SessionOrigin::Manual,
            })
            .unwrap();
        let row_id = session.uuid();
        let entity = Entity::WorkoutSession.code();
        let payload = store
            .row_payload(Entity::WorkoutSession, row_id)
            .unwrap()
            .unwrap();
        let local_hlc: i64 = store
            .conn()
            .query_row(
                "SELECT hlc FROM workout_session WHERE id = ?1",
                [row_id.as_bytes().as_slice()],
                |row| row.get(0),
            )
            .unwrap();
        // An older build set a remote version of the session aside and held
        // the local change back as "needs update".
        store
            .conn()
            .execute(
                "INSERT INTO sync_quarantine
                   (stream, server_rev, entity, row_id, op, hlc, node, payload_ver, payload, reason)
                 VALUES (?1, 7, ?2, ?3, 1, ?4, 99, ?5, ?6, ?7)",
                params![
                    STREAM_OWN,
                    entity,
                    row_id.as_bytes().as_slice(),
                    local_hlc - 1,
                    PAYLOAD_VERSION,
                    payload,
                    UNKNOWN_ENTITY
                ],
            )
            .unwrap();
        store
            .conn()
            .execute(
                "UPDATE sync_outbox SET state = ?1, error_code = ?2",
                params![FAILED, ERROR_NEEDS_UPDATE],
            )
            .unwrap();
        assert_eq!(store.failed_outbox(10).unwrap(), 1);

        let mut server = Quiet { pushed: Vec::new() };
        store.sync_once(&mut server).unwrap();
        let left: i64 = store
            .conn()
            .query_row("SELECT count(*) FROM sync_quarantine", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0, "the row this build reads is no longer set aside");
        assert_eq!(store.failed_outbox(10).unwrap(), 0);
        // The newer local change won the merge and reached the server.
        assert!(
            server
                .pushed
                .iter()
                .any(|op| op.row_id == row_id && op.entity == entity),
            "the held-back change was pushed"
        );
    }
}
