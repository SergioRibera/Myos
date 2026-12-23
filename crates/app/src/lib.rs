//! Myos use cases: what every screen of the mobile app, the desktop app and
//! the professional panel calls.
//!
//! The UI only renders state and dispatches intents:
//! - **Reads** return view models (plain data, no UI types, no user-facing
//!   text) wrapped in a [`Screen`] or [`Remote`] that names every state the
//!   screen can be in.
//! - **Intents** are methods; device writes return at once, server calls
//!   run on the shell's [`Executor`] and report through observables.
//! - **Observables** ([`Observable`]) tell screens when to re-read: local
//!   data ([`App::changes`]), sign-in ([`App::auth_state`]), sync
//!   ([`App::sync_status`]) and each remote resource.
//!
//! Platform services (credential store, sign-in, notifications, health
//! data, database files, clock, threads) come from the shell through the
//! traits in [`platform`] and [`health`]; failures carry message ids
//! ([`ErrorId`]) for the shell's translations.

pub mod account;
pub mod auth;
pub mod backend;
pub mod body;
pub mod catalog;
pub mod consent;
pub mod data_export;
pub mod day_load;
pub mod db;
pub mod diet;
pub mod error;
#[cfg(test)]
mod fakes;
pub mod health;
pub mod imports;
pub mod insights;
pub mod links;
pub mod observe;
pub mod orgs;
pub mod plan;
pub mod platform;
pub mod pro;
pub mod push;
pub mod quantity;
pub mod reminders;
pub mod settings;
pub mod sharing;
pub mod state;
pub mod strava;
pub mod sync;
#[cfg(test)]
mod tests;
pub mod training;
pub mod wellbeing;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use myos_api::auth::DeviceInfo;
use myos_core::volume::DaySpan;
use myos_store::Store;

pub use auth::{AccountView, AuthState, Session, SignInStep};
pub use backend::{Backend, HttpBackend};
pub use db::Database;
pub use error::{AppError, ErrorId, Param, PlatformError, UserError};
pub use observe::{Observable, Subscription};
pub use state::{Action, Empty, Remote, Screen};
pub use sync::{SyncPhase, SyncStatus, Syncer};

use crate::platform::{
    Clock, Executor, KeyValue, Notifier, PushService, SecretStore, SignInMethod, SignInProvider,
    StoreOpener,
};

/// The platform services the shell provides.
#[derive(Clone)]
pub struct Platform {
    /// Credential store (istmo secure storage / the vault).
    pub secrets: Arc<dyn SecretStore>,
    /// Non-secret device settings (istmo data store).
    pub settings: Arc<dyn KeyValue>,
    /// Native sign-in (istmo google-sign-in, Sign in with Apple, web-auth).
    pub sign_in: Arc<dyn SignInProvider>,
    /// Local notifications (istmo notifications).
    pub notifier: Arc<dyn Notifier>,
    /// Remote push (istmo notifications, UnifiedPush).
    pub push: Arc<dyn PushService>,
    /// Health data (istmo health).
    pub health: Arc<dyn health::HealthSource>,
    /// Database files and their lifecycle.
    pub stores: Arc<dyn StoreOpener>,
    /// Clock and time zone.
    pub clock: Arc<dyn Clock>,
    /// Worker threads.
    pub executor: Arc<dyn Executor>,
    /// This device, as sessions list it.
    pub device: DeviceInfo,
}

impl std::fmt::Debug for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Platform")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

/// Device settings that belong to the account on this device and go with
/// it on sign-out and erase.
pub(crate) const ACCOUNT_SETTINGS: &[&str] = &[
    health::ANCHORS_KEY,
    sharing::FOLLOWED_KEY,
    settings::ONBOARDING_KEY,
    strava::CURSOR_KEY,
    strava::IMPORTED_KEY,
    push::SENT_KEY,
];

/// State every use case shares.
pub(crate) struct Core<B> {
    pub(crate) db: Arc<Database>,
    pub(crate) session: Arc<Session<B>>,
    pub(crate) platform: Platform,
    pub(crate) sync_status: Observable<SyncStatus>,
    pub(crate) mirrors: pro::Mirrors,
    /// Start the sync thread when an account is connected (tests drive
    /// rounds by hand instead).
    autosync: bool,
    syncer: Mutex<Option<Syncer>>,
    language: Mutex<String>,
    pub(crate) push_state: Observable<push::PushState>,
    pub(crate) push_runs: Mutex<push::PushRuns>,
}

impl<B> std::fmt::Debug for Core<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Core")
            .field("db", &self.db)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<B: Backend> Core<B> {
    pub(crate) fn clock(&self) -> &dyn Clock {
        self.platform.clock.as_ref()
    }

    /// Bring the derived caches (volume, records, weight trend) up to date
    /// with the user's data; cheap when nothing changed.
    /// Bring the derived caches up to date and return the catalog they were
    /// built with. When the catalog the caches were built with is gone (a
    /// file that no longer attaches), the caches stay as they are and the
    /// empty catalog comes back: screens show their no-catalog state
    /// instead of failing.
    pub(crate) fn refresh_derived(&self) -> Result<myos_store::catalog::Catalog, AppError> {
        self.db.refresh("refresh derived data", |store| {
            let catalog = store.catalog()?;
            match store.refresh_derived(&catalog, catalog.version) {
                Ok(_) => {}
                Err(myos_store::Error::NotFound("catalog")) => {
                    log::warn!("catalog unavailable: derived data kept as last built");
                }
                Err(error) => return Err(error),
            }
            Ok(catalog)
        })
    }

    /// The day the user's weeks start on.
    pub(crate) fn week_start(&self) -> Result<jiff::civil::Weekday, AppError> {
        self.db
            .read("read the week's first day", myos_store::Store::week_start)
    }

    pub(crate) fn language(&self) -> String {
        lock(&self.language).clone()
    }

    /// Run `job` on a worker thread.
    pub(crate) fn spawn(
        self: &Arc<Self>,
        name: &'static str,
        job: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) {
        let core = Arc::clone(self);
        self.platform
            .executor
            .spawn(name, Box::new(move || job(&core)));
    }

    /// Fetch `call` into `slot` on a worker thread, keeping the last answer
    /// on screen meanwhile.
    pub(crate) fn fetch<T: Clone + Send + 'static>(
        self: &Arc<Self>,
        slot: &Observable<Remote<T>>,
        call: impl FnOnce(&Arc<Self>) -> Result<T, AppError> + Send + 'static,
    ) {
        if self.session.user().is_none() {
            slot.set(Remote::SignInRequired);
            return;
        }
        slot.update(|state| *state = state.loading());
        let slot = slot.clone();
        self.spawn("myos-fetch", move |core| {
            let result = call(core);
            let now = core.clock().now_ms();
            slot.update(|state| *state = state.settle(result, now));
        });
    }

    /// Run a command on a worker thread and report it in `action`.
    pub(crate) fn act(
        self: &Arc<Self>,
        action: &Observable<Action>,
        command: impl FnOnce(&Arc<Self>) -> Result<(), AppError> + Send + 'static,
    ) {
        action.set(Action::Running);
        let action = action.clone();
        self.spawn("myos-action", move |core| {
            action.set(match command(core) {
                Ok(()) => Action::Done,
                Err(error) => {
                    log::warn!("{error}");
                    Action::Failed(error.user_error())
                }
            });
        });
    }

    /// Attach the signed-in account to the database (natural ids are
    /// rewritten under the account key once) and start syncing.
    pub(crate) fn connect(self: &Arc<Self>) -> Result<(), AppError> {
        let Some(attach) = self.session.attach() else {
            return Err(AppError::SignedOut);
        };
        match self.db.write("attach account", |store| {
            store.attach_account(attach.user, &attach.key, attach.origin)
        }) {
            Ok(()) => {}
            Err(AppError::Store {
                source: myos_store::Error::AccountMismatch,
                ..
            }) => {
                self.session.set_state(AuthState::AccountMismatch {
                    user_id: attach.user,
                });
                return Err(AppError::store(
                    "attach account",
                    myos_store::Error::AccountMismatch,
                ));
            }
            Err(error) => return Err(error),
        }
        self.start_sync(attach.user)?;
        push::refresh(self);
        Ok(())
    }

    /// Change the session's account through `sign_in`. The running sync
    /// stops first, so no round pushes or pulls one account's rows with
    /// another account's tokens; when the attempt fails and the previous
    /// account is still signed in, its sync starts again.
    pub(crate) fn switch_account<T>(
        self: &Arc<Self>,
        sign_in: impl FnOnce(&Session<B>) -> Result<T, AppError>,
    ) -> Result<(), AppError> {
        let previous = self.session.user();
        self.stop_sync();
        // Clients' data read under the previous account stays with it.
        self.mirrors.clear();
        match sign_in(&self.session) {
            Ok(_) => self.connect(),
            Err(error) => {
                if previous.is_some()
                    && self.session.user() == previous
                    && self.db.is_open()
                    && let Err(restart) = self.connect()
                {
                    log::warn!("sync not restarted: {restart}");
                }
                Err(error)
            }
        }
    }

    fn start_sync(self: &Arc<Self>, account: uuid::Uuid) -> Result<(), AppError> {
        self.stop_sync();
        if !self.autosync {
            return Ok(());
        }
        let syncer = Syncer::start(
            account,
            Arc::clone(&self.session),
            Arc::clone(&self.db),
            Arc::clone(&self.platform.clock),
            self.sync_status.clone(),
        )?;
        *lock(&self.syncer) = Some(syncer);
        Ok(())
    }

    pub(crate) fn stop_sync(&self) {
        let syncer = lock(&self.syncer).take();
        if let Some(syncer) = syncer {
            // The sync thread itself may report the account deleted: it ends
            // on its own and must not wait for itself.
            if std::thread::current().name() == Some("myos-sync") {
                syncer.detach();
            } else {
                syncer.stop();
            }
        }
        self.sync_status
            .update(|status| status.phase = SyncPhase::NotSignedIn);
    }

    pub(crate) fn with_syncer(&self, act: impl FnOnce(&Syncer)) {
        if let Some(syncer) = lock(&self.syncer).as_ref() {
            act(syncer);
        }
    }

    /// One sync round now, on this thread, for the signed-in account (the
    /// last chance for local changes before an erase). Failures are logged:
    /// what did not go is counted by [`Core::local_changes`].
    fn final_round(&self) {
        let Some(account) = self.session.user() else {
            return;
        };
        let attached = self.db.read(
            "read the attached account",
            myos_store::Store::attached_account,
        );
        if !matches!(attached, Ok(Some(user)) if user == account) {
            return;
        }
        let mut store = match self.db.open_secondary() {
            Ok(store) => store,
            Err(error) => {
                log::warn!("final sync not run: {error}");
                return;
            }
        };
        let mut api = match self.session.fork() {
            Ok(api) => api,
            Err(error) => {
                log::warn!("final sync not run: {error}");
                return;
            }
        };
        let round = sync::run_round(&self.session, &mut api, &mut store, account);
        log::info!("final sync: {round:?}");
        if matches!(round, sync::Round::Synced { applied, .. } if applied > 0) {
            self.db.touched();
        }
    }

    /// Local changes not on the server.
    pub(crate) fn local_changes(&self) -> Result<LocalChanges, AppError> {
        let (pending, failed) = self.db.read("count local changes", |store| {
            Ok(sync::outbox_counts(store))
        })?;
        Ok(LocalChanges { pending, failed })
    }

    /// Erase local data and the account's device settings; scheduled
    /// notifications (they name the erased data: cycle, reminders) and the
    /// copies of clients' data go with it. A notifier that cannot cancel
    /// (no backend on this platform) never stops the erase.
    pub(crate) fn erase_local(&self) -> Result<(), AppError> {
        self.stop_sync();
        self.mirrors.clear();
        self.cancel_notifications();
        for key in ACCOUNT_SETTINGS {
            self.platform.settings.remove(key)?;
        }
        sharing::forget_follow_tokens(
            self.platform.secrets.as_ref(),
            self.platform.settings.as_ref(),
        );
        let reset = self.db.reset();
        // Anything scheduled while the data was going (a screen reacting
        // to the erase) goes too.
        self.cancel_notifications();
        reset
    }

    /// Cancel every scheduled notification, logging a failure.
    fn cancel_notifications(&self) {
        if let Err(error) = reminders::cancel_all(self.platform.notifier.as_ref()) {
            log::warn!("scheduled notifications not cancelled: {error}");
        }
    }
}

/// Local changes not on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalChanges {
    /// Waiting to be sent (capped at 1000).
    pub pending: u32,
    /// Refused by the server or waiting for an app update (capped at
    /// 1000).
    pub failed: u32,
}

impl LocalChanges {
    /// Whether everything local is on the server.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.pending == 0 && self.failed == 0
    }
}

/// What signing out does with this device's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalData {
    /// Keep it for the next sign-in of the same account.
    Keep,
    /// Erase it once a last sync round leaves nothing off the server.
    EraseIfSynced,
    /// Erase it, whatever was not synced (the user confirmed the loss).
    Erase,
}

/// The app: every use case, sharing one database, session and sync thread.
pub struct App<B> {
    core: Arc<Core<B>>,
}

impl<B> std::fmt::Debug for App<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App").field("core", &self.core).finish()
    }
}

impl<B> Clone for App<B> {
    fn clone(&self) -> Self {
        Self {
            core: Arc::clone(&self.core),
        }
    }
}

impl<B: Backend> App<B> {
    /// Start the app on `store` (`None` when the database could not be
    /// opened: every screen then reports it). A stored account is restored
    /// without network and starts syncing.
    pub fn start(backend: B, store: Option<Store>, platform: Platform, language: &str) -> Self {
        Self::start_with(backend, store, platform, language, true)
    }

    pub(crate) fn start_with(
        backend: B,
        store: Option<Store>,
        platform: Platform,
        language: &str,
        autosync: bool,
    ) -> Self {
        let db = Arc::new(Database::new(store, Arc::clone(&platform.stores)));
        let mut platform = platform;
        platform.settings = Arc::new(db::NotifyingSettings::new(
            Arc::clone(&platform.settings),
            Arc::downgrade(&db),
        ));
        let session = Arc::new(Session::restore(
            backend,
            Arc::clone(&platform.secrets),
            Arc::clone(&platform.sign_in),
            Arc::clone(&platform.clock),
            platform.device.clone(),
        ));
        let core = Arc::new(Core {
            db,
            session,
            platform,
            sync_status: Observable::default(),
            mirrors: pro::Mirrors::default(),
            autosync,
            syncer: Mutex::new(None),
            language: Mutex::new(language.to_owned()),
            push_state: Observable::default(),
            push_runs: Mutex::default(),
        });
        let weak = Arc::downgrade(&core);
        core.db.on_write(move || {
            if let Some(core) = weak.upgrade() {
                core.with_syncer(Syncer::wrote);
            }
        });
        let weak = Arc::downgrade(&core);
        core.session.on_account_deleted(move || {
            if let Some(core) = weak.upgrade()
                && let Err(error) = core.erase_local()
            {
                log::warn!("cannot erase local data of the deleted account: {error}");
            }
        });
        settings::move_device_habits(&core);
        if core.session.user().is_some()
            && core.db.is_open()
            && let Err(error) = core.connect()
        {
            log::warn!("sync not started: {error}");
        }
        Self { core }
    }

    /// Whether the user database is open (it is not when the secret store
    /// holding its key was locked or unreachable at start).
    #[must_use]
    pub fn database_open(&self) -> bool {
        self.core.db.is_open()
    }

    /// Bring the derived caches (volume, records, weight trend) up to date
    /// now, so the first screens find them ready instead of computing them
    /// while they draw. Cheap when nothing changed; call it off the UI
    /// thread, after the reference files are attached.
    pub fn refresh_caches(&self) {
        if !self.core.db.is_open() {
            return;
        }
        if let Err(error) = self.core.refresh_derived() {
            log::warn!("derived data not refreshed: {error}");
        }
    }

    /// Try to open the database again ([`App::database_open`] was false);
    /// a signed-in account starts syncing once it opens.
    pub fn reopen_database(&self) -> Result<(), AppError> {
        if self.core.db.is_open() {
            return Ok(());
        }
        self.core.db.reopen()?;
        settings::move_device_habits(&self.core);
        if self.core.session.user().is_some()
            && let Err(error) = self.core.connect()
        {
            log::warn!("sync not started: {error}");
        }
        Ok(())
    }

    /// Local data changed: re-read device screens.
    #[must_use]
    pub fn changes(&self) -> Observable<u64> {
        self.core.db.changes()
    }

    /// Sign-in state.
    #[must_use]
    pub fn auth_state(&self) -> Observable<AuthState> {
        self.core.session.state()
    }

    /// Sync state.
    #[must_use]
    pub fn sync_status(&self) -> Observable<SyncStatus> {
        self.core.sync_status.clone()
    }

    /// The language for catalog names (BCP 47 primary tag, `es`).
    pub fn set_language(&self, language: &str) {
        language.clone_into(&mut lock(&self.core.language));
        self.core.db.touched();
        // Notification texts come in the interface language.
        push::refresh(&self.core);
    }

    /// The region's first day of the week (istmo-i18n's formats, from the
    /// system): weeks start on it while the user has chosen none in the
    /// preferences.
    pub fn set_region_week_start(&self, start: jiff::civil::Weekday) {
        self.core.db.set_region_week_start(start);
    }

    /// The day the user's weeks start on (the preference, else the
    /// region's).
    pub fn week_start(&self) -> Result<jiff::civil::Weekday, AppError> {
        self.core.week_start()
    }

    /// The user's week containing `day` (weeks from Monday while the
    /// database cannot be read: the screens report that).
    #[must_use]
    pub fn week_of(&self, day: jiff::civil::Date) -> DaySpan {
        DaySpan::week_of(
            day,
            self.core
                .week_start()
                .unwrap_or(jiff::civil::Weekday::Monday),
        )
    }

    /// The app moved to the foreground: sync now and keep syncing.
    pub fn set_foreground(&self, foreground: bool) {
        self.core
            .with_syncer(|syncer| syncer.set_foreground(foreground));
        if foreground {
            push::refresh(&self.core);
            // What the system decides while the app is away (permissions, the
            // health store's app) is read again.
            self.core.db.touched();
            // Two weeks are scheduled ahead: opening the app moves them on.
            self.core.spawn("myos-reminders", |core| {
                if let Err(error) = reminders::Reminders::new(Arc::clone(core)).reschedule() {
                    log::warn!("reminders not scheduled: {error}");
                }
            });
        }
        // What Strava sent while the app was away.
        if foreground && self.strava().linked_here().unwrap_or(false) {
            self.core.spawn("myos-strava", |core| {
                if let Err(error) = strava::Strava::new(Arc::clone(core)).import() {
                    log::warn!("Strava import failed: {error}");
                }
            });
        }
    }

    /// The network came back or went away.
    pub fn set_online(&self, online: bool) {
        self.core.with_syncer(|syncer| syncer.set_online(online));
    }

    /// Sync now (pull to refresh).
    pub fn sync_now(&self) {
        self.core.with_syncer(Syncer::sync_now);
    }

    /// Today on the user's clock.
    #[must_use]
    pub fn today(&self) -> jiff::civil::Date {
        self.core.clock().today()
    }

    /// Now.
    #[must_use]
    pub fn now(&self) -> jiff::Timestamp {
        self.core.clock().now()
    }

    /// Minutes from UTC of the user's clock.
    #[must_use]
    pub fn offset_min(&self) -> i16 {
        self.core.clock().offset_min()
    }

    /// The signed-in account, if any.
    #[must_use]
    pub fn account_id(&self) -> Option<uuid::Uuid> {
        self.core.session.user()
    }

    /// Sign-in methods this device offers.
    #[must_use]
    pub fn sign_in_methods(&self) -> Vec<SignInMethod> {
        self.core.session.methods()
    }

    /// Sign in with a provider on a worker thread; progress and the result
    /// arrive through [`App::auth_state`] and `action`.
    pub fn sign_in(&self, method: SignInMethod, action: &Observable<Action>) {
        self.core.act(action, move |core| {
            core.switch_account(|session| session.sign_in(method))
        });
    }

    /// Mail a sign-in code.
    pub fn start_email_sign_in(&self, email: String, action: &Observable<Action>) {
        let locale = Some(self.core.language());
        self.core
            .act(action, move |core| core.session.start_email(&email, locale));
    }

    /// Leave the code screen: type another address.
    pub fn cancel_email_sign_in(&self) {
        self.core.session.cancel_email();
    }

    /// Sign in with the mailed code.
    pub fn verify_email_code(&self, email: String, code: String, action: &Observable<Action>) {
        self.core.act(action, move |core| {
            core.switch_account(|session| session.verify_email(&email, &code))
        });
    }

    /// The device holds another account's data: erase it and continue with
    /// the account that signed in.
    pub fn erase_and_continue(&self, action: &Observable<Action>) {
        self.core.act(action, |core| {
            let Some(user_id) = core.session.user() else {
                return Err(AppError::SignedOut);
            };
            core.erase_local()?;
            core.session.set_state(AuthState::SignedIn(AccountView {
                user_id,
                created: false,
                deletion_due_at_ms: None,
            }));
            core.connect()
        });
    }

    /// Local changes not on the server yet (pending and failed): what an
    /// erase would lose.
    pub fn local_changes(&self) -> Result<LocalChanges, AppError> {
        self.core.local_changes()
    }

    /// Sign out, doing with this device's data what `local` says. With
    /// [`LocalData::EraseIfSynced`] a last sync round runs first; when
    /// changes are still not on the server nothing is signed out or erased
    /// and the action fails with [`ErrorId::UnsyncedChanges`] (their
    /// counts as parameters) so the user can confirm with
    /// [`LocalData::Erase`]. Kept data stays for the next sign-in of the
    /// same account.
    pub fn sign_out(&self, everywhere: bool, local: LocalData, action: &Observable<Action>) {
        self.core.act(action, move |core| {
            core.stop_sync();
            if local == LocalData::EraseIfSynced {
                core.final_round();
                let changes = core.local_changes()?;
                if !changes.is_empty() {
                    if let Err(error) = core.connect() {
                        log::warn!("sync not restarted: {error}");
                    }
                    return Err(AppError::Unsynced {
                        pending: changes.pending,
                        failed: changes.failed,
                    });
                }
            }
            // The server drops the session's push target with the session.
            core.platform.settings.remove(push::SENT_KEY)?;
            core.session.sign_out(everywhere)?;
            core.push_state.set(push::PushState::SignedOut);
            core.mirrors.clear();
            match local {
                LocalData::Keep => {}
                LocalData::EraseIfSynced | LocalData::Erase => core.erase_local()?,
            }
            Ok(())
        });
    }

    /// Run a server intent (blocking calls of any service) on a worker
    /// thread, reporting progress and failure in `action`: the UI thread
    /// never waits for the network.
    pub fn perform(
        &self,
        action: &Observable<Action>,
        intent: impl FnOnce(&Self) -> Result<(), AppError> + Send + 'static,
    ) {
        let app = self.clone();
        self.core.act(action, move |_| intent(&app));
    }

    /// Run a server call on a worker thread and put its answer in `slot`
    /// (keeping the previous answer on screen meanwhile).
    pub fn load<T: Clone + Send + 'static>(
        &self,
        slot: &Observable<Remote<T>>,
        call: impl FnOnce(&Self) -> Result<T, AppError> + Send + 'static,
    ) {
        let app = self.clone();
        self.core.fetch(slot, move |_| call(&app));
    }

    /// Remote push of this device.
    #[must_use]
    pub fn push(&self) -> push::Push<B> {
        push::Push::new(Arc::clone(&self.core))
    }

    /// Training: home, logging, history, routines, exercises.
    #[must_use]
    pub fn training(&self) -> training::Training<B> {
        training::Training::new(Arc::clone(&self.core))
    }

    /// Suggestions and their reasons.
    #[must_use]
    pub fn insights(&self) -> insights::Insights<B> {
        insights::Insights::new(Arc::clone(&self.core))
    }

    /// Plans and periodization.
    #[must_use]
    pub fn plan(&self) -> plan::Planning<B> {
        plan::Planning::new(Arc::clone(&self.core))
    }

    /// Diet.
    #[must_use]
    pub fn diet(&self) -> diet::Diet<B> {
        diet::Diet::new(Arc::clone(&self.core))
    }

    /// Body measurements and weight.
    #[must_use]
    pub fn body(&self) -> body::Body<B> {
        body::Body::new(Arc::clone(&self.core))
    }

    /// Check-in and cycle.
    #[must_use]
    pub fn wellbeing(&self) -> wellbeing::Wellbeing<B> {
        wellbeing::Wellbeing::new(Arc::clone(&self.core))
    }

    /// Profile, preferences, units, onboarding.
    #[must_use]
    pub fn settings(&self) -> settings::Settings<B> {
        settings::Settings::new(Arc::clone(&self.core))
    }

    /// Routine share links.
    #[must_use]
    pub fn sharing(&self) -> sharing::Sharing<B> {
        sharing::Sharing::new(Arc::clone(&self.core))
    }

    /// The client's professionals, grants and deliveries.
    #[must_use]
    pub fn consent(&self) -> consent::Consent<B> {
        consent::Consent::new(Arc::clone(&self.core))
    }

    /// The professional panel.
    #[must_use]
    pub fn pro(&self) -> pro::Pro<B> {
        pro::Pro::new(Arc::clone(&self.core))
    }

    /// Organizations.
    #[must_use]
    pub fn orgs(&self) -> orgs::Orgs<B> {
        orgs::Orgs::new(Arc::clone(&self.core))
    }

    /// Account: sessions, identities, export, deletion.
    #[must_use]
    pub fn account(&self) -> account::Account<B> {
        account::Account::new(Arc::clone(&self.core))
    }

    /// Workout history from another app's file.
    #[must_use]
    pub fn imports(&self) -> imports::Imports<B> {
        imports::Imports::new(Arc::clone(&self.core))
    }

    /// Health data import and export.
    #[must_use]
    pub fn health(&self) -> health::Health<B> {
        health::Health::new(Arc::clone(&self.core))
    }

    /// Strava: link, import, unlink.
    #[must_use]
    pub fn strava(&self) -> strava::Strava<B> {
        strava::Strava::new(Arc::clone(&self.core))
    }

    /// Reminders.
    #[must_use]
    pub fn reminders(&self) -> reminders::Reminders<B> {
        reminders::Reminders::new(Arc::clone(&self.core))
    }

    /// Reference files (exercise and food catalog).
    #[must_use]
    pub fn catalog(&self) -> catalog::CatalogInfo<B> {
        catalog::CatalogInfo::new(Arc::clone(&self.core))
    }
}
