//! Fakes of every platform trait and of the server, for the unit tests.
#![expect(
    clippy::unwrap_used,
    clippy::significant_drop_in_scrutinee,
    clippy::significant_drop_tightening,
    reason = "test fakes: a panic is the failure report, locks are short"
)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use myos_api::Secret;
use myos_api::account::{AccountInfo, DeletionScheduled};
use myos_api::auth::{
    DeviceInfo, EmailStart, EmailStarted, EmailVerify, IdTokenSignIn, NonceResponse,
    Platform as Os, SignedIn, TokenPair,
};
use myos_api::deliveries::DeliveryInfo;
use myos_api::links::{AcceptLink, ClientEntry, GrantInfo, LinkInfo};
use myos_api::shares::RedeemedShare;
use myos_api::summary::PublishSummary;
use myos_api::{Bytes, ErrorCode};
use myos_store::{
    DatabaseKey, PullPage, PushBatch, PushOutcome, PushResponse, PushResult, RemoteRow, Store,
    SyncReport, Transport,
};
use myos_sync_http::api::ApiError;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::backend::{Backend, SyncFailure};
use crate::error::PlatformError;
use crate::health::{
    ChangesPage, HealthAvailability, HealthError, HealthKind, HealthPlatform, HealthSource,
    HealthWrite,
};
use crate::platform::{
    Clock, Credential, CredentialRequest, Distributor, InlineExecutor, KeyValue, Notification,
    NotificationPermission, Notifier, PushAvailability, PushRegisterError, PushRegistration,
    PushService, SecretStore, SignInError, SignInMethod, SignInProvider, StoreOpener,
};
use crate::{App, Platform};

pub(crate) fn server_error(status: u16, code: Option<ErrorCode>) -> ApiError {
    ApiError::Server { status, code }
}

/// A connection failure, as when the device is offline.
pub(crate) fn offline() -> ApiError {
    ApiError::Request(ureq::Error::ConnectionFailed)
}

#[derive(Default)]
pub(crate) struct MemorySecrets(pub(crate) Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, PlatformError> {
        Ok(self.0.lock().unwrap().get(key).cloned().map(Zeroizing::new))
    }
    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct MemorySettings(pub(crate) Mutex<HashMap<String, String>>);

impl KeyValue for MemorySettings {
    fn get(&self, key: &str) -> Result<Option<String>, PlatformError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<(), PlatformError> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

/// A provider that answers with an ID token for the nonce it was given.
#[derive(Default)]
pub(crate) struct FakeProvider {
    /// Runs while the provider's dialog would be open.
    pub(crate) during: Mutex<Option<Box<dyn Fn() + Send>>>,
    pub(crate) refuse: Mutex<Option<SignInError>>,
    pub(crate) seen: Mutex<Vec<CredentialRequest>>,
    pub(crate) subject: Mutex<String>,
}

impl SignInProvider for FakeProvider {
    fn methods(&self) -> Vec<SignInMethod> {
        vec![SignInMethod::Google, SignInMethod::AppleBrowser]
    }
    fn credential(&self, request: &CredentialRequest) -> Result<Credential, SignInError> {
        self.seen.lock().unwrap().push(request.clone());
        if let Some(during) = self.during.lock().unwrap().as_ref() {
            during();
        }
        if let Some(error) = self.refuse.lock().unwrap().take() {
            return Err(error);
        }
        let subject = self.subject.lock().unwrap().clone();
        let token = Secret(format!("{subject}|{}", request.nonce.expose()));
        Ok(match request.method {
            SignInMethod::AppleBrowser | SignInMethod::GoogleBrowser => {
                Credential::AuthorizationCode {
                    code: token,
                    verifier: Secret("verifier".into()),
                    redirect_uri: "https://myos.example/auth/callback".into(),
                }
            }
            SignInMethod::Apple | SignInMethod::Google => Credential::IdToken(token),
        })
    }
    fn authorize(
        &self,
        request: &crate::platform::AuthorizeRequest,
    ) -> Result<crate::platform::AuthorizationGrant, SignInError> {
        if let Some(error) = self.refuse.lock().unwrap().take() {
            return Err(error);
        }
        assert_eq!(request.scope, myos_api::strava::SCOPE);
        Ok(crate::platform::AuthorizationGrant {
            code: Secret("strava-code".into()),
            redirect_uri: "https://myos.example/strava/callback".into(),
            scope: "read,activity:read_all".into(),
        })
    }
}

#[derive(Default)]
pub(crate) struct FakeNotifier {
    pub(crate) scheduled: Mutex<Vec<Notification>>,
    pub(crate) denied: Mutex<bool>,
    /// No notification backend (cancelling fails).
    pub(crate) missing: Mutex<bool>,
}

impl Notifier for FakeNotifier {
    fn permission(&self) -> NotificationPermission {
        if *self.denied.lock().unwrap() {
            NotificationPermission::Denied
        } else {
            NotificationPermission::Granted
        }
    }
    fn request_permission(&self) -> NotificationPermission {
        self.permission()
    }
    fn schedule(&self, notification: &Notification) -> Result<(), PlatformError> {
        self.scheduled.lock().unwrap().push(notification.clone());
        Ok(())
    }
    fn cancel_prefixed(&self, prefix: &str) -> Result<(), PlatformError> {
        if *self.missing.lock().unwrap() {
            return Err(PlatformError::Unavailable {
                service: "notifications",
            });
        }
        self.scheduled
            .lock()
            .unwrap()
            .retain(|n| !n.id.starts_with(prefix));
        Ok(())
    }
    fn cancel(&self, id: &str) -> Result<(), PlatformError> {
        self.scheduled.lock().unwrap().retain(|n| n.id != id);
        Ok(())
    }
}

/// A push service with a settable availability and endpoint.
pub(crate) struct FakePush {
    pub(crate) availability: Mutex<PushAvailability>,
    pub(crate) endpoint: Mutex<String>,
    pub(crate) registered: Mutex<u32>,
    pub(crate) vapid: Mutex<Option<String>>,
}

impl Default for FakePush {
    fn default() -> Self {
        Self {
            availability: Mutex::new(PushAvailability::Available),
            endpoint: Mutex::new("https://ntfy.example/upA".to_owned()),
            registered: Mutex::new(0),
            vapid: Mutex::new(None),
        }
    }
}

impl PushService for FakePush {
    fn availability(&self) -> PushAvailability {
        *self.availability.lock().unwrap()
    }
    fn register(&self, vapid_key: &str) -> Result<PushRegistration, PushRegisterError> {
        match self.availability() {
            PushAvailability::Available => {}
            PushAvailability::NoDistributor => return Err(PushRegisterError::NoDistributor),
            PushAvailability::Unsupported => return Err(PushRegisterError::Unsupported),
        }
        *self.registered.lock().unwrap() += 1;
        *self.vapid.lock().unwrap() = Some(vapid_key.to_owned());
        Ok(PushRegistration {
            provider: myos_api::push::PushProvider::UnifiedPush,
            endpoint: Secret(self.endpoint.lock().unwrap().clone()),
            p256dh: {
                use base64::Engine as _;
                let mut point = [7_u8; 65];
                point[0] = 4;
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(point)
            },
            auth: {
                use base64::Engine as _;
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([1_u8; 16])
            },
        })
    }
    fn distributors(&self) -> Vec<Distributor> {
        vec![Distributor {
            name: "ntfy".to_owned(),
            f_droid: "https://f-droid.org/en/packages/io.heckel.ntfy/".to_owned(),
            google_play: Some(
                "https://play.google.com/store/apps/details?id=io.heckel.ntfy".to_owned(),
            ),
        }]
    }
}

/// A health store with scripted pages per kind.
#[derive(Default)]
pub(crate) struct FakeHealth {
    pub(crate) pages: Mutex<HashMap<HealthKind, Vec<Result<ChangesPage, HealthError>>>>,
    pub(crate) anchors_seen: Mutex<Vec<(HealthKind, Option<Vec<u8>>)>>,
    pub(crate) written: Mutex<Vec<HealthWrite>>,
    /// The user refuses everything.
    pub(crate) refused: Mutex<bool>,
}

impl HealthSource for FakeHealth {
    fn platform(&self) -> Option<HealthPlatform> {
        Some(HealthPlatform::HealthConnect)
    }
    fn availability(&self) -> HealthAvailability {
        HealthAvailability::Available
    }
    fn request_access(&self, kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError> {
        self.granted(kinds)
    }
    fn granted(&self, kinds: &[HealthKind]) -> Result<Vec<HealthKind>, HealthError> {
        Ok(if *self.refused.lock().unwrap() {
            Vec::new()
        } else {
            kinds.to_vec()
        })
    }
    fn open_provider(&self) -> Result<(), HealthError> {
        Ok(())
    }
    fn changes(
        &self,
        kind: HealthKind,
        anchor: Option<&[u8]>,
        _limit: u32,
    ) -> Result<ChangesPage, HealthError> {
        self.anchors_seen
            .lock()
            .unwrap()
            .push((kind, anchor.map(<[u8]>::to_vec)));
        let mut pages = self.pages.lock().unwrap();
        pages
            .get_mut(&kind)
            .filter(|queue| !queue.is_empty())
            .map_or_else(
                || {
                    Ok(ChangesPage {
                        changes: Vec::new(),
                        anchor: anchor.map_or_else(|| vec![0], <[u8]>::to_vec),
                        has_more: false,
                    })
                },
                |queue| queue.remove(0),
            )
    }
    fn write_weights(&self, records: &[HealthWrite]) -> Result<(), HealthError> {
        self.written.lock().unwrap().extend_from_slice(records);
        Ok(())
    }
}

/// Database files in a temporary directory.
pub(crate) struct TempStores {
    pub(crate) dir: PathBuf,
    key: DatabaseKey,
    /// Connections that had their reference files attached.
    pub(crate) attached: AtomicU32,
    /// The reference files no longer attach (damaged or newer).
    pub(crate) unreadable: AtomicBool,
}

impl TempStores {
    pub(crate) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("myos-app-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            key: DatabaseKey::generate().unwrap(),
            attached: AtomicU32::new(0),
            unreadable: AtomicBool::new(false),
        }
    }

    pub(crate) fn open(&self) -> Store {
        Store::open(self.dir.join("user.db"), &self.key).unwrap()
    }
}

impl Drop for TempStores {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

impl StoreOpener for TempStores {
    fn open_secondary(&self) -> Result<Store, myos_store::Error> {
        Store::open(self.dir.join("user.db"), &self.key)
    }
    fn reset(&self, store: Store) -> Result<Store, myos_store::Error> {
        store.wipe()?;
        Store::open(self.dir.join("user.db"), &self.key)
    }
    fn attach_references(&self, _store: &mut Store) -> Result<(), myos_store::Error> {
        self.attached.fetch_add(1, Ordering::SeqCst);
        if self.unreadable.load(Ordering::SeqCst) {
            return Err(myos_store::Error::ReferenceUnreadable);
        }
        Ok(())
    }
    fn open_primary(&self) -> Result<Store, myos_store::Error> {
        Store::open(self.dir.join("user.db"), &self.key)
    }
}

/// A clock the test moves.
pub(crate) struct FakeClock(pub(crate) AtomicI64);

impl FakeClock {
    pub(crate) fn at(text: &str) -> Self {
        Self(AtomicI64::new(
            text.parse::<Timestamp>().unwrap().as_millisecond(),
        ))
    }
    pub(crate) fn advance_minutes(&self, minutes: i64) {
        self.0.fetch_add(minutes * 60_000, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_millisecond(self.0.load(Ordering::SeqCst)).unwrap()
    }
    fn offset_min(&self) -> i16 {
        0
    }
}

/// What the fake server does on sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncScript {
    Serve,
    Unauthorized,
    Deleted,
    Offline,
}

/// Server state shared by every client fork.
/// The owner's confirmation the fake server asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reauth {
    NotNeeded,
    Needed,
    Given,
}

pub(crate) struct ServerState {
    pub(crate) user: Uuid,
    pub(crate) refresh: String,
    pub(crate) access: String,
    pub(crate) issued: u32,
    pub(crate) refreshes: u32,
    pub(crate) refresh_answer: Option<ApiError>,
    pub(crate) reject_access_once: bool,
    pub(crate) account_deleted: bool,
    pub(crate) sync_script: Vec<SyncScript>,
    pub(crate) rows: BTreeMap<(u16, Uuid), RemoteRow>,
    pub(crate) rev: i64,
    pub(crate) links: Vec<LinkInfo>,
    pub(crate) deliveries: Vec<DeliveryInfo>,
    pub(crate) accepted: Vec<Uuid>,
    pub(crate) shares: HashMap<String, RedeemedShare>,
    pub(crate) summaries: Vec<PublishSummary>,
    pub(crate) clients: Vec<ClientEntry>,
    /// The caller's professional profile.
    pub(crate) profile: Option<myos_api::orgs::ProfessionalProfile>,
    /// Deliveries the caller sent, as asked.
    pub(crate) sent: Vec<(Uuid, myos_api::deliveries::CreateDelivery)>,
    /// Invitations mailed, as asked.
    pub(crate) mailed: Vec<myos_api::links::EmailInvites>,
    pub(crate) calls: Vec<&'static str>,
    /// Strava: linked with this code, the activities read for the device.
    pub(crate) strava_code: Option<String>,
    pub(crate) strava_linked: bool,
    pub(crate) strava_activities: Vec<myos_api::strava::StravaActivity>,
    /// The server's VAPID key; `None`: the server does not push.
    pub(crate) push_vapid: Option<String>,
    /// Push targets registered, in order.
    pub(crate) push_targets: Vec<myos_api::push::RegisterPush>,
    /// Whether asking for deletion needs a fresh confirmation of the
    /// owner, and whether it was given.
    pub(crate) reauth: Reauth,
}

impl ServerState {
    fn new(user: Uuid) -> Self {
        Self {
            user,
            refresh: String::new(),
            access: String::new(),
            issued: 0,
            refreshes: 0,
            refresh_answer: None,
            reject_access_once: false,
            account_deleted: false,
            sync_script: Vec::new(),
            rows: BTreeMap::new(),
            rev: 0,
            links: Vec::new(),
            deliveries: Vec::new(),
            accepted: Vec::new(),
            shares: HashMap::new(),
            summaries: Vec::new(),
            clients: Vec::new(),
            profile: None,
            sent: Vec::new(),
            mailed: Vec::new(),
            strava_code: None,
            strava_linked: false,
            strava_activities: Vec::new(),
            calls: Vec::new(),
            push_vapid: Some("vapid-public".to_owned()),
            push_targets: Vec::new(),
            reauth: Reauth::NotNeeded,
        }
    }

    fn pair(&mut self) -> TokenPair {
        self.issued += 1;
        self.access = format!("access-{}", self.issued);
        self.refresh = format!("refresh-{}", self.issued);
        TokenPair {
            access_token: Secret(self.access.clone()),
            access_expires_in_s: 900,
            refresh_token: Secret(self.refresh.clone()),
            refresh_expires_in_s: 60 * 86_400,
            session_id: Uuid::from_u128(u128::from(self.issued)),
        }
    }

    fn signed(&mut self) -> SignedIn {
        SignedIn {
            tokens: self.pair(),
            account: AccountInfo {
                user_id: self.user,
                account_key: Bytes(vec![9; 32]),
                id_epoch: 1,
                created_at_ms: 0,
                deletion_due_at_ms: None,
            },
            created: true,
        }
    }
}

/// The fake server, as a backend; forks share its state.
#[derive(Clone)]
pub(crate) struct FakeBackend {
    pub(crate) state: Arc<Mutex<ServerState>>,
    token: Option<String>,
}

impl FakeBackend {
    /// Another client of the same server (a second device).
    pub(crate) fn another_device(&self) -> Self {
        Self {
            state: Arc::clone(&self.state),
            token: None,
        }
    }

    pub(crate) fn new(user: Uuid) -> Self {
        Self {
            state: Arc::new(Mutex::new(ServerState::new(user))),
            token: None,
        }
    }

    fn authorized(
        &self,
        call: &'static str,
    ) -> Result<std::sync::MutexGuard<'_, ServerState>, ApiError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(call);
        if state.account_deleted {
            return Err(server_error(410, Some(ErrorCode::AccountDeleted)));
        }
        if state.reject_access_once {
            state.reject_access_once = false;
            return Err(server_error(401, Some(ErrorCode::Unauthorized)));
        }
        if self.token.as_deref() != Some(state.access.as_str()) {
            return Err(server_error(401, Some(ErrorCode::Unauthorized)));
        }
        Ok(state)
    }
}

struct FakeTransport<'a>(&'a mut ServerState);

impl Transport for FakeTransport<'_> {
    type Error = std::io::Error;

    fn push(&mut self, batch: &PushBatch) -> Result<PushResponse, std::io::Error> {
        let outcomes = batch
            .ops
            .iter()
            .map(|op| {
                self.0.rev += 1;
                let rev = self.0.rev;
                self.0.rows.insert(
                    (op.entity, op.row_id),
                    RemoteRow {
                        entity: op.entity,
                        row_id: op.row_id,
                        op: op.op,
                        hlc: op.hlc,
                        node: op.node,
                        server_rev: rev,
                        payload_ver: op.payload_ver,
                        payload: op.payload.clone(),
                    },
                );
                PushOutcome {
                    op_id: op.op_id,
                    result: PushResult::Applied { server_rev: rev },
                }
            })
            .collect();
        Ok(PushResponse {
            outcomes,
            server_time_ms: Timestamp::now().as_millisecond(),
            min_proto: 1,
        })
    }

    fn pull(&mut self, _stream: u16, after: i64, limit: u32) -> Result<PullPage, std::io::Error> {
        Ok(self.0.page(after, limit))
    }
}

impl ServerState {
    pub(crate) fn page(&self, after: i64, limit: u32) -> PullPage {
        let mut rows: Vec<RemoteRow> = self
            .rows
            .values()
            .filter(|row| row.server_rev > after)
            .cloned()
            .collect();
        rows.sort_by_key(|row| row.server_rev);
        let limit = limit as usize;
        let more = rows.len() > limit;
        rows.truncate(limit);
        PullPage {
            next: rows.last().map_or(after, |row| row.server_rev),
            rows,
            more,
            server_time_ms: Timestamp::now().as_millisecond(),
            min_proto: 1,
            horizon: 0,
        }
    }
}

impl Backend for FakeBackend {
    fn set_access_token(&mut self, token: &Secret) {
        self.token = Some(token.expose().to_owned());
    }
    fn clear_access_token(&mut self) {
        self.token = None;
    }
    fn fork(&self) -> Result<Self, ApiError> {
        Ok(self.clone())
    }
    fn sync(&mut self, store: &mut Store) -> Result<SyncReport, SyncFailure> {
        let mut state = match self.authorized("sync") {
            Ok(state) => state,
            Err(ApiError::Server { status: 410, .. }) => {
                return Err(SyncFailure::AccountDeleted);
            }
            Err(_) => return Err(SyncFailure::Unauthorized),
        };
        let script = if state.sync_script.is_empty() {
            SyncScript::Serve
        } else {
            state.sync_script.remove(0)
        };
        match script {
            SyncScript::Serve => store
                .sync_once(&mut FakeTransport(&mut state))
                .map_err(SyncFailure::Failed),
            SyncScript::Unauthorized => Err(SyncFailure::Unauthorized),
            SyncScript::Deleted => Err(SyncFailure::AccountDeleted),
            SyncScript::Offline => Err(SyncFailure::Offline(myos_store::Error::NoAccount)),
        }
    }
    fn nonce(&mut self) -> Result<NonceResponse, ApiError> {
        Ok(NonceResponse {
            nonce: Secret(format!("nonce-{}", Uuid::now_v7())),
            expires_in_s: 300,
        })
    }
    fn sign_in_id_token(&mut self, request: &IdTokenSignIn) -> Result<SignedIn, ApiError> {
        if !request.id_token.expose().ends_with(request.nonce.expose()) {
            return Err(server_error(401, Some(ErrorCode::InvalidNonce)));
        }
        let mut state = self.state.lock().unwrap();
        if let Some(subject) = request.id_token.expose().split('|').next()
            && let Ok(user) = subject.parse()
        {
            state.user = user;
        }
        Ok(state.signed())
    }
    fn email_start_attempt(&mut self, _request: &EmailStart) -> Result<EmailStarted, ApiError> {
        Ok(EmailStarted {
            attempt: Secret("attempt-1".into()),
            expires_in_s: 600,
        })
    }
    fn email_verify(&mut self, request: &EmailVerify) -> Result<SignedIn, ApiError> {
        if request.attempt.as_ref().map(Secret::expose) != Some("attempt-1") {
            return Err(server_error(401, Some(ErrorCode::InvalidCode)));
        }
        if request.code.expose() != "K7QM2XPA" {
            return Err(server_error(401, Some(ErrorCode::InvalidCode)));
        }
        Ok(self.state.lock().unwrap().signed())
    }
    fn refresh(&mut self, refresh_token: &Secret) -> Result<TokenPair, ApiError> {
        let mut state = self.state.lock().unwrap();
        state.refreshes += 1;
        if let Some(error) = state.refresh_answer.take() {
            return Err(error);
        }
        if state.account_deleted {
            return Err(server_error(410, Some(ErrorCode::AccountDeleted)));
        }
        if refresh_token.expose() != state.refresh {
            return Err(server_error(401, Some(ErrorCode::InvalidToken)));
        }
        Ok(state.pair())
    }
    fn sign_out(&mut self) -> Result<(), ApiError> {
        self.authorized("sign out").map(drop)
    }
    fn account(&mut self) -> Result<AccountInfo, ApiError> {
        let state = self.authorized("account")?;
        Ok(AccountInfo {
            user_id: state.user,
            account_key: Bytes(vec![9; 32]),
            id_epoch: 1,
            created_at_ms: 0,
            deletion_due_at_ms: None,
        })
    }
    fn schedule_deletion(&mut self) -> Result<DeletionScheduled, ApiError> {
        let state = self.authorized("schedule deletion")?;
        if state.reauth == Reauth::Needed {
            return Err(server_error(403, Some(ErrorCode::ReauthRequired)));
        }
        Ok(DeletionScheduled { due_at_ms: 42 })
    }
    fn reauth_id_token(
        &mut self,
        request: &myos_api::auth::ReauthIdToken,
    ) -> Result<myos_api::auth::Reauthenticated, ApiError> {
        let mut state = self.authorized("reauth")?;
        // The provider's subject is the account's user id in these tests.
        let subject = request
            .id_token
            .expose()
            .split('|')
            .next()
            .unwrap_or_default();
        if subject != state.user.to_string() {
            return Err(server_error(403, Some(ErrorCode::Forbidden)));
        }
        state.reauth = Reauth::Given;
        Ok(myos_api::auth::Reauthenticated { valid_for_s: 600 })
    }
    fn reauth_code(
        &mut self,
        request: &myos_api::auth::ReauthCode,
    ) -> Result<myos_api::auth::Reauthenticated, ApiError> {
        let mut state = self.authorized("reauth")?;
        // The code carries the subject and the nonce it was asked with.
        let code = request.code.expose();
        let subject = code.split('|').next().unwrap_or_default();
        if !code.ends_with(request.nonce.expose()) || subject != state.user.to_string() {
            return Err(server_error(403, Some(ErrorCode::Forbidden)));
        }
        state.reauth = Reauth::Given;
        Ok(myos_api::auth::Reauthenticated { valid_for_s: 600 })
    }
    fn reauth_email(
        &mut self,
        request: &myos_api::auth::ReauthEmail,
    ) -> Result<myos_api::auth::Reauthenticated, ApiError> {
        let mut state = self.authorized("reauth")?;
        if request.attempt.expose() != "attempt-1" || request.code.expose() != "K7QM2XPA" {
            return Err(server_error(401, Some(ErrorCode::InvalidCode)));
        }
        state.reauth = Reauth::Given;
        Ok(myos_api::auth::Reauthenticated { valid_for_s: 600 })
    }
    fn push_config(&mut self) -> Result<myos_api::push::PushConfig, ApiError> {
        let state = self.authorized("push config")?;
        Ok(myos_api::push::PushConfig {
            available: state.push_vapid.is_some(),
            vapid_public_key: state.push_vapid.clone(),
        })
    }
    fn register_push(&mut self, request: &myos_api::push::RegisterPush) -> Result<(), ApiError> {
        request.validate().map_err(|code| ApiError::Server {
            status: 400,
            code: Some(code),
        })?;
        self.authorized("register push")?
            .push_targets
            .push(request.clone());
        Ok(())
    }
    fn publish_summary(&mut self, summary: &PublishSummary) -> Result<(), ApiError> {
        self.authorized("publish summary")?
            .summaries
            .push(summary.clone());
        Ok(())
    }
    fn links(&mut self) -> Result<Vec<LinkInfo>, ApiError> {
        Ok(self.authorized("links")?.links.clone())
    }
    fn accept_link(&mut self, request: &AcceptLink) -> Result<LinkInfo, ApiError> {
        let mut state = self.authorized("accept link")?;
        if request.token.expose() != "invite-ok" {
            return Err(server_error(401, Some(ErrorCode::InvalidToken)));
        }
        let link = LinkInfo {
            archived: false,
            client_name: None,
            requests: Vec::new(),
            id: Uuid::now_v7(),
            client_id: state.user,
            professional_id: Uuid::from_u128(77),
            professional_name: Some("Coach".into()),
            org_id: None,
            org_name: None,
            created_at_ms: 0,
            ended_at_ms: None,
            grants: request
                .grants
                .iter()
                .map(|grant| GrantInfo {
                    id: Uuid::now_v7(),
                    category: grant.category,
                    cycle_level: grant.cycle_level,
                    data_from_day: grant.data_from_day,
                    expires_at_ms: grant.expires_at_ms,
                    granted_at_ms: 0,
                    revoked_at_ms: None,
                })
                .collect(),
        };
        state.links.push(link.clone());
        Ok(link)
    }
    fn deliveries(&mut self) -> Result<Vec<DeliveryInfo>, ApiError> {
        Ok(self.authorized("deliveries")?.deliveries.clone())
    }
    fn accept_delivery(&mut self, delivery: Uuid) -> Result<(), ApiError> {
        self.authorized("accept delivery")?.accepted.push(delivery);
        Ok(())
    }
    fn redeem_share(&mut self, token: &Secret) -> Result<RedeemedShare, ApiError> {
        let state = self.authorized("redeem share")?;
        state
            .shares
            .get(token.expose())
            .cloned()
            .ok_or_else(|| server_error(404, Some(ErrorCode::ShareUnavailable)))
    }
    fn professional_profile(&mut self) -> Result<myos_api::orgs::ProfessionalProfile, ApiError> {
        self.authorized("professional profile")?
            .profile
            .clone()
            .ok_or_else(|| server_error(404, Some(ErrorCode::NotFound)))
    }
    fn send_delivery(
        &mut self,
        client: Uuid,
        request: &myos_api::deliveries::CreateDelivery,
    ) -> Result<DeliveryInfo, ApiError> {
        let mut state = self.authorized("send delivery")?;
        state.sent.push((client, request.clone()));
        Ok(DeliveryInfo {
            id: Uuid::now_v7(),
            professional_id: state.user,
            client_id: client,
            kind: request.kind,
            title: request.title.clone(),
            content: request.content.clone(),
            about_entity: request.about_entity,
            about_id: request.about_id,
            follow: request.follow,
            deliver_at_ms: request.deliver_at_ms,
            state: myos_api::deliveries::DeliveryState::Pending,
            created_at_ms: 0,
            answered_at_ms: None,
        })
    }
    fn email_client_invites(
        &mut self,
        request: &myos_api::links::EmailInvites,
    ) -> Result<myos_api::links::EmailInvitesSent, ApiError> {
        let mut state = self.authorized("mail invitations")?;
        state.mailed.push(request.clone());
        Ok(myos_api::links::EmailInvitesSent {
            results: request
                .recipients
                .iter()
                .map(|_| Ok(Uuid::now_v7()))
                .collect(),
        })
    }
    fn pro_clients(&mut self) -> Result<Vec<ClientEntry>, ApiError> {
        Ok(self.authorized("clients")?.clients.clone())
    }
    fn pro_client_rows(
        &mut self,
        _client: Uuid,
        after: i64,
        limit: u32,
    ) -> Result<PullPage, ApiError> {
        Ok(self.authorized("client rows")?.page(after, limit))
    }
    fn archive_client(&mut self, _client: Uuid) -> Result<(), ApiError> {
        self.authorized("archive")?.calls.push("archive");
        Ok(())
    }
    fn request_access(
        &mut self,
        _client: Uuid,
        _request: &myos_api::links::RequestAccess,
    ) -> Result<Uuid, ApiError> {
        self.authorized("request")?.calls.push("request");
        Ok(Uuid::from_u128(9))
    }
    fn resolve_alert(
        &mut self,
        _client: Uuid,
        _kind: myos_api::summary::AlertKind,
        _resolved: bool,
    ) -> Result<(), ApiError> {
        self.authorized("resolve")?.calls.push("resolve");
        Ok(())
    }
    fn strava_available(&mut self) -> Result<myos_api::strava::StravaAvailability, ApiError> {
        Ok(myos_api::strava::StravaAvailability { available: true })
    }
    fn strava_status(&mut self) -> Result<myos_api::strava::StravaStatus, ApiError> {
        let state = self.authorized("strava status")?;
        Ok(strava_status(&state))
    }
    fn link_strava(
        &mut self,
        link: &myos_api::strava::StravaLink,
    ) -> Result<myos_api::strava::StravaStatus, ApiError> {
        let mut state = self.authorized("link strava")?;
        if state.strava_code.as_deref() != Some(link.code.expose()) {
            return Err(server_error(401, Some(ErrorCode::InvalidToken)));
        }
        state.strava_linked = true;
        Ok(strava_status(&state))
    }
    fn unlink_strava(&mut self) -> Result<(), ApiError> {
        let mut state = self.authorized("unlink strava")?;
        state.strava_linked = false;
        state.strava_activities.clear();
        Ok(())
    }
    fn strava_activities(
        &mut self,
        after: i64,
        limit: u32,
    ) -> Result<myos_api::strava::StravaActivities, ApiError> {
        let state = self.authorized("strava activities")?;
        let activities: Vec<_> = state
            .strava_activities
            .iter()
            .filter(|activity| activity.rev > after)
            .take(limit as usize)
            .cloned()
            .collect();
        let next = activities.last().map_or(after, |activity| activity.rev);
        Ok(myos_api::strava::StravaActivities { activities, next })
    }
}

fn strava_status(state: &ServerState) -> myos_api::strava::StravaStatus {
    myos_api::strava::StravaStatus {
        available: true,
        client_id: Some("1234".into()),
        connection: state
            .strava_linked
            .then(|| myos_api::strava::StravaConnection {
                connected_at_ms: 0,
                can_read: true,
                backfilled: true,
                activities: u32::try_from(state.strava_activities.len()).unwrap_or(0),
                last_read_at_ms: None,
            }),
    }
}

/// An app over fakes, with handles to them.
pub(crate) struct Harness {
    pub(crate) app: App<FakeBackend>,
    pub(crate) server: Arc<Mutex<ServerState>>,
    pub(crate) secrets: Arc<MemorySecrets>,
    pub(crate) settings: Arc<MemorySettings>,
    pub(crate) provider: Arc<FakeProvider>,
    pub(crate) notifier: Arc<FakeNotifier>,
    pub(crate) push: Arc<FakePush>,
    pub(crate) health: Arc<FakeHealth>,
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) stores: Arc<TempStores>,
}

pub(crate) struct Parts {
    pub(crate) server: FakeBackend,
    pub(crate) secrets: Arc<MemorySecrets>,
    pub(crate) settings: Arc<MemorySettings>,
    pub(crate) stores: Arc<TempStores>,
    pub(crate) clock: Arc<FakeClock>,
}

impl Parts {
    pub(crate) fn new() -> Self {
        Self {
            server: FakeBackend::new(Uuid::from_u128(1)),
            secrets: Arc::default(),
            settings: Arc::default(),
            stores: Arc::new(TempStores::new()),
            clock: Arc::new(FakeClock::at("2027-03-03T10:00:00Z")),
        }
    }

    /// Start (or restart) the app over these parts; tests drive sync
    /// rounds by hand.
    pub(crate) fn start(&self) -> Harness {
        self.start_with(false)
    }

    /// Start the app, with the sync thread when `autosync`.
    pub(crate) fn start_with(&self, autosync: bool) -> Harness {
        self.start_over(Some(self.stores.open()), autosync)
    }

    /// Start the app on `store` (`None`: the database did not open).
    pub(crate) fn start_over(&self, store: Option<Store>, autosync: bool) -> Harness {
        let provider = Arc::new(FakeProvider::default());
        *provider.subject.lock().unwrap() = self.server.state.lock().unwrap().user.to_string();
        let notifier = Arc::new(FakeNotifier::default());
        let push = Arc::new(FakePush::default());
        let health = Arc::new(FakeHealth::default());
        let platform = Platform {
            secrets: self.secrets.clone(),
            settings: self.settings.clone(),
            sign_in: provider.clone(),
            notifier: notifier.clone(),
            push: push.clone(),
            health: health.clone(),
            stores: self.stores.clone(),
            clock: self.clock.clone(),
            executor: Arc::new(InlineExecutor),
            device: DeviceInfo {
                device_id: Uuid::from_u128(5),
                name: Some("Test".into()),
                platform: Os::Linux,
            },
        };
        let app = App::start_with(
            FakeBackend {
                state: self.server.state.clone(),
                token: None,
            },
            store,
            platform,
            "en",
            autosync,
        );
        Harness {
            app,
            server: self.server.state.clone(),
            secrets: self.secrets.clone(),
            settings: self.settings.clone(),
            provider,
            notifier,
            push,
            health,
            clock: self.clock.clone(),
            stores: self.stores.clone(),
        }
    }
}
