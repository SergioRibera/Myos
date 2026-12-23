//! Sync scheduling: when the outbox is pushed and the feed pulled.
//!
//! A `myos-sync` thread owns a second database connection and its own
//! server client. It syncs
//! - at once when started, when the app comes to the foreground and when
//!   the network comes back;
//! - shortly after local writes (debounced, so a set logged every few
//!   seconds does not cost a request each);
//! - every five minutes while in the foreground;
//! - after a failure, with exponential backoff (30 s up to 30 min).
//!
//! Offline it waits for the network instead of retrying.

use std::sync::Arc;
use std::time::Duration;

use myos_store::Store;
use uuid::Uuid;

use crate::auth::{AuthState, Session};
use crate::backend::{Backend, SyncFailure};
use crate::db::Database;
use crate::error::{AppError, UserError};
use crate::observe::Observable;
use crate::platform::Clock;

/// Pause between rounds while everything works and the app is in front.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// Delay after a local write, so bursts of writes share one round.
const DEBOUNCE: Duration = Duration::from_secs(2);
/// First retry delay after a failure.
const RETRY_FIRST: Duration = Duration::from_secs(30);
/// Longest retry delay.
const RETRY_MAX: Duration = Duration::from_secs(30 * 60);
/// Outbox entries counted for the "changes waiting" badge.
const PENDING_CAP: u32 = 1000;

/// What sync is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SyncPhase {
    /// No account: nothing syncs (the app works offline).
    #[default]
    NotSignedIn,
    /// Waiting for the next round.
    Idle,
    /// A round is running.
    Syncing,
    /// The device is offline; sync resumes with the network.
    Offline,
    /// The last round failed; retrying at `retry_at_ms`.
    Failing {
        /// What the UI shows.
        error: UserError,
        /// When the next attempt runs.
        retry_at_ms: i64,
    },
    /// The server needs a newer app: local writes are refused until it
    /// updates.
    UpdateRequired,
    /// The session ended: sign in again to resume.
    SignInRequired,
}

/// Sync status for the UI (badge, settings, banners).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncStatus {
    /// Current phase.
    pub phase: SyncPhase,
    /// When a round last succeeded (Unix ms).
    pub last_synced_at_ms: Option<i64>,
    /// Local changes not on the server yet (capped at 1000).
    pub pending_changes: u32,
    /// Local changes the server refused for good or that wait for an app
    /// update (capped at 1000): they are not on the server and will not get
    /// there by waiting.
    pub failed_changes: u32,
    /// The account's storage on the server is full: local changes wait on
    /// this device until there is room.
    pub storage_full: bool,
}

/// What one round ended in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Round {
    /// Synced; `applied` remote rows changed local data.
    Synced { applied: u32, read_only: bool },
    /// The server was unreachable.
    Offline,
    /// The session ended.
    SignInRequired,
    /// The account is gone (local data erased by the session hook).
    AccountDeleted,
    /// The session or the database no longer belongs to the account the
    /// round was started for: nothing was sent.
    AccountChanged,
    /// Anything else.
    Failed(UserError),
}

/// One sync round of `store` through `api` for `account`, refreshing the
/// access token once when the server refuses it. Nothing is sent unless both
/// the session and the database belong to `account`: one account's rows
/// never travel with another account's tokens.
pub(crate) fn run_round<B: Backend>(
    session: &Session<B>,
    api: &mut B,
    store: &mut Store,
    account: Uuid,
) -> Round {
    let mut retried = false;
    loop {
        if session.user() != Some(account) {
            return Round::AccountChanged;
        }
        match store.attached_account() {
            Ok(Some(attached)) if attached == account => {}
            Ok(_) => return Round::AccountChanged,
            Err(error) => return Round::Failed(AppError::store("sync", error).user_error()),
        }
        if let Err(error) = session.authorize(api, retried) {
            return match error {
                AppError::SignedOut | AppError::SignInRequired => Round::SignInRequired,
                AppError::AccountDeleted => Round::AccountDeleted,
                error if error.is_offline() => Round::Offline,
                error => Round::Failed(error.user_error()),
            };
        }
        match api.sync(store) {
            Ok(report) => {
                return Round::Synced {
                    applied: report.applied,
                    read_only: report.read_only,
                };
            }
            Err(SyncFailure::Unauthorized) if !retried => retried = true,
            Err(SyncFailure::Unauthorized) => return Round::SignInRequired,
            Err(SyncFailure::AccountDeleted) => {
                session.account_deleted();
                return Round::AccountDeleted;
            }
            Err(SyncFailure::Offline(error)) => {
                log::info!("sync offline: {error}");
                return Round::Offline;
            }
            Err(SyncFailure::Failed(error)) => {
                log::warn!("sync failed: {error}");
                return Round::Failed(AppError::store("sync", error).user_error());
            }
        }
    }
}

/// Delay before the next round after `round`, given `failures` in a row
/// before it; `None` waits for a nudge (offline, signed out, in the
/// background).
pub(crate) fn next_delay(round: &Round, failures: u32, foreground: bool) -> Option<Duration> {
    match round {
        Round::Synced {
            read_only: true, ..
        }
        | Round::SignInRequired
        | Round::AccountDeleted
        | Round::AccountChanged
        | Round::Offline => None,
        Round::Synced { .. } => foreground.then_some(IDLE),
        Round::Failed(_) => {
            let exponent = failures.min(10);
            Some(RETRY_FIRST.saturating_mul(1 << exponent).min(RETRY_MAX))
        }
    }
}

/// Why the thread wakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    /// Sync now.
    Now,
    /// A local write: sync soon.
    Wrote,
    /// The app moved to the foreground (`true`) or background.
    Foreground(bool),
    /// The network came back (`true`) or went away.
    Online(bool),
}

/// The running sync thread. Dropping it stops the thread after its round.
#[derive(Debug)]
pub struct Syncer {
    commands: flume::Sender<Command>,
    status: Observable<SyncStatus>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct Worker<B> {
    account: Uuid,
    session: Arc<Session<B>>,
    db: Arc<Database>,
    clock: Arc<dyn Clock>,
    status: Observable<SyncStatus>,
    commands: flume::Receiver<Command>,
}

impl Syncer {
    /// Start syncing `account`; the thread stops at its first round once
    /// the session or the database belongs to another account.
    pub(crate) fn start<B: Backend>(
        account: Uuid,
        session: Arc<Session<B>>,
        db: Arc<Database>,
        clock: Arc<dyn Clock>,
        status: Observable<SyncStatus>,
    ) -> Result<Self, AppError> {
        let (commands, received) = flume::unbounded();
        let worker = Worker {
            account,
            session,
            db,
            clock,
            status: status.clone(),
            commands: received,
        };
        let thread = std::thread::Builder::new()
            .name("myos-sync".into())
            .spawn(move || worker.run())
            .map_err(|_| AppError::Invalid {
                field: "sync thread",
            })?;
        Ok(Self {
            commands,
            status,
            thread: Some(thread),
        })
    }

    /// Sync now (pull to refresh, app resume).
    pub fn sync_now(&self) {
        let _stopped = self.commands.send(Command::Now);
    }

    /// Local data changed.
    pub(crate) fn wrote(&self) {
        let _stopped = self.commands.send(Command::Wrote);
    }

    /// The app moved to the foreground or the background.
    pub fn set_foreground(&self, foreground: bool) {
        let _stopped = self.commands.send(Command::Foreground(foreground));
    }

    /// The network state changed (istmo network state).
    pub fn set_online(&self, online: bool) {
        let _stopped = self.commands.send(Command::Online(online));
    }

    /// Current status.
    #[must_use]
    pub fn status(&self) -> Observable<SyncStatus> {
        self.status.clone()
    }

    /// Stop and wait for the running round.
    pub fn stop(mut self) {
        self.join();
    }

    /// Let the thread end on its own (called from the thread itself).
    pub(crate) fn detach(mut self) {
        drop(self.thread.take());
    }

    fn join(&mut self) {
        let (closed, _) = flume::bounded(0);
        // Replacing the sender drops the thread's last one.
        self.commands = closed;
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::warn!("sync thread panicked");
        }
    }
}

impl Drop for Syncer {
    fn drop(&mut self) {
        self.join();
    }
}

impl<B: Backend> Worker<B> {
    fn run(self) {
        let mut store = match self.db.open_secondary() {
            Ok(store) => store,
            Err(error) => {
                log::warn!("sync unavailable: {error}");
                return self.set_phase(SyncPhase::Failing {
                    error: error.user_error(),
                    retry_at_ms: i64::MAX,
                });
            }
        };
        let mut api = match self.session.fork() {
            Ok(api) => api,
            Err(error) => {
                return self.set_phase(SyncPhase::Failing {
                    error: error.user_error(),
                    retry_at_ms: i64::MAX,
                });
            }
        };
        let mut foreground = true;
        let mut online = true;
        let mut failures = 0_u32;
        let mut published: Option<myos_api::summary::PublishSummary> = None;
        // Sync at once on start.
        let mut wait: Option<Duration> = Some(Duration::ZERO);
        loop {
            let command = match wait {
                Some(delay) => match self.commands.recv_timeout(delay) {
                    Ok(command) => Some(command),
                    Err(flume::RecvTimeoutError::Timeout) => None,
                    Err(flume::RecvTimeoutError::Disconnected) => return,
                },
                None => match self.commands.recv() {
                    Ok(command) => Some(command),
                    Err(flume::RecvError::Disconnected) => return,
                },
            };
            match command {
                Some(Command::Wrote) => {
                    self.refresh_pending(&store);
                    // Writes keep coming: wait for a quiet moment.
                    wait = Some(DEBOUNCE);
                    continue;
                }
                Some(Command::Foreground(now)) => {
                    foreground = now;
                    if !now {
                        wait = None;
                        continue;
                    }
                }
                Some(Command::Online(now)) => {
                    online = now;
                    if !now {
                        self.set_phase(SyncPhase::Offline);
                        wait = None;
                        continue;
                    }
                }
                Some(Command::Now) | None => {}
            }
            if !online {
                wait = None;
                continue;
            }
            self.set_phase(SyncPhase::Syncing);
            self.db.follow(&mut store);
            let round = run_round(&self.session, &mut api, &mut store, self.account);
            if matches!(round, Round::AccountChanged) {
                // The status belongs to whichever sync runs for the new
                // account.
                log::warn!("sync stopped: the account changed");
                return;
            }
            failures = if matches!(round, Round::Failed(_)) {
                failures.saturating_add(1)
            } else {
                0
            };
            wait = next_delay(&round, failures.saturating_sub(1), foreground);
            if matches!(
                round,
                Round::Synced {
                    read_only: false,
                    ..
                }
            ) {
                self.publish_summary(&mut api, &mut store, &mut published);
            }
            self.report(&round, &store, wait);
            if matches!(round, Round::AccountDeleted) {
                return;
            }
        }
    }

    /// Publish the summary professionals read when it changed and the
    /// account shares with someone (a failure waits for the next round).
    fn publish_summary(
        &self,
        api: &mut B,
        store: &mut Store,
        published: &mut Option<myos_api::summary::PublishSummary>,
    ) {
        let today = self.clock.today();
        let summary = match crate::account::compute_summary(store, today) {
            Ok(summary) => summary,
            Err(error) => {
                log::warn!("summary not computed: {error}");
                return;
            }
        };
        if published.as_ref() == Some(&summary) {
            return;
        }
        let shares = api.links().is_ok_and(|links| {
            links
                .iter()
                .any(|link| link.ended_at_ms.is_none() && link.client_id == self.account)
        });
        if !shares {
            return;
        }
        match api.publish_summary(&summary) {
            Ok(()) => *published = Some(summary),
            Err(error) => log::info!("summary not published: {error}"),
        }
    }

    fn report(&self, round: &Round, store: &Store, wait: Option<Duration>) {
        let now = self.clock.now_ms();
        let (pending, failed) = outbox_counts(store);
        let storage_full = store.outbox_over_quota().unwrap_or(false);
        let phase = match round {
            Round::Synced { applied, read_only } => {
                if *applied > 0 {
                    self.db.touched();
                }
                if *read_only {
                    SyncPhase::UpdateRequired
                } else {
                    SyncPhase::Idle
                }
            }
            Round::Offline => SyncPhase::Offline,
            Round::SignInRequired => {
                if let Some(user_id) = self.session.user() {
                    self.session
                        .set_state(AuthState::SignInRequired { user_id });
                }
                SyncPhase::SignInRequired
            }
            Round::AccountDeleted | Round::AccountChanged => SyncPhase::NotSignedIn,
            Round::Failed(error) => SyncPhase::Failing {
                error: error.clone(),
                retry_at_ms: wait.map_or(i64::MAX, |delay| {
                    now.saturating_add(i64::try_from(delay.as_millis()).unwrap_or(i64::MAX))
                }),
            },
        };
        self.status.update(|status| {
            status.phase = phase;
            status.pending_changes = pending;
            status.failed_changes = failed;
            status.storage_full = storage_full;
            if matches!(round, Round::Synced { .. }) {
                status.last_synced_at_ms = Some(now);
            }
        });
    }

    fn refresh_pending(&self, store: &Store) {
        let (pending, failed) = outbox_counts(store);
        self.status.update(|status| {
            status.pending_changes = pending;
            status.failed_changes = failed;
        });
    }

    fn set_phase(&self, phase: SyncPhase) {
        self.status.update(|status| status.phase = phase);
    }
}

/// Local changes waiting for the server, and those that failed.
pub(crate) fn outbox_counts(store: &Store) -> (u32, u32) {
    let pending = store.pending_outbox(PENDING_CAP).map_or(0, |entries| {
        u32::try_from(entries.len()).unwrap_or(PENDING_CAP)
    });
    let failed = store.failed_outbox(PENDING_CAP).unwrap_or(0);
    (pending, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::error::ErrorId;

    #[test]
    fn delays_follow_the_outcome() {
        let synced = Round::Synced {
            applied: 0,
            read_only: false,
        };
        assert_eq!(next_delay(&synced, 0, true), Some(IDLE));
        assert_eq!(next_delay(&synced, 0, false), None, "background waits");
        assert_eq!(next_delay(&Round::Offline, 0, true), None);
        let failed = Round::Failed(UserError::new(ErrorId::ServerUnavailable));
        assert_eq!(next_delay(&failed, 0, true), Some(RETRY_FIRST));
        assert_eq!(next_delay(&failed, 1, true), Some(RETRY_FIRST * 2));
        assert_eq!(next_delay(&failed, 30, true), Some(RETRY_MAX));
        let read_only = Round::Synced {
            applied: 0,
            read_only: true,
        };
        assert_eq!(next_delay(&read_only, 0, true), None);
    }
}
