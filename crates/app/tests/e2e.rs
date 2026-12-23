//! The use cases against the real server over a throwaway `PostgreSQL`
//! cluster: a client signs in with an ID token, logs data and syncs; a
//! professional invites them, the client shares, and the professional reads
//! the shared rows through the audited API and sends a routine the client
//! keeps. Needs `initdb` / `pg_ctl` on PATH (the nix devshell has them);
//! skipped otherwise.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use myos_api::GrantCategory;
use myos_api::auth::{DeviceInfo, Platform as Os, Provider};
use myos_api::orgs::{ProfessionalKind, ProfessionalProfile};
use myos_app::consent::GrantChoice;
use myos_app::health::NoHealth;
use myos_app::platform::{
    Credential, CredentialRequest, InlineExecutor, KeyValue, Notification, NotificationPermission,
    Notifier, SecretStore, SignInError, SignInMethod, SignInProvider, StoreOpener, SystemClock,
};
use myos_app::{Action, App, AuthState, HttpBackend, Observable, Platform, PlatformError, Remote};
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_core::id::Id;
use myos_core::routine::{Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem};
use myos_core::session::SetRecord;
use myos_core::units::Mass;
use myos_server::auth::SessionAuth;
use myos_server::db::{Db, DbTls};
use myos_server::http::{AppState, HttpConfig, router};
use myos_server::identity::Identity;
use myos_server::limit::{Rate, Rates};
use myos_server::mail::MemoryMailer;
use myos_server::oidc::{CodeExchange, ExchangeFuture, Jwk, OidcError, StaticKeys, Verifier};
use myos_store::{DatabaseKey, Store};
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair, RsaPublicKeyComponents};
use uuid::Uuid;
use zeroize::Zeroizing;

const GOOGLE_CLIENT: &str = "test-client.apps.googleusercontent.com";
const TEST_KEY: &[u8] = include_bytes!("../../server/tests/fixtures/oidc-test-rsa.pk8");

struct Cluster {
    dir: PathBuf,
}

impl Cluster {
    fn start() -> Option<Self> {
        if Command::new("initdb").arg("--version").output().is_err() {
            eprintln!("skipping: initdb not on PATH");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("myos-app-pg-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("data");
        let ok = Command::new("initdb")
            .args([
                "-D",
                data.to_str().unwrap(),
                "-U",
                "postgres",
                "--auth=trust",
                "-E",
                "UTF8",
            ])
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "initdb failed");
        let options = format!("-k {} -c listen_addresses=''", dir.display());
        let ok = Command::new("pg_ctl")
            .args([
                "-D",
                data.to_str().unwrap(),
                "-o",
                &options,
                "-l",
                dir.join("log").to_str().unwrap(),
                "-w",
                "start",
            ])
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "pg_ctl start failed");
        let cluster = Self { dir };
        for sql in [
            "CREATE ROLE myos_owner LOGIN",
            "CREATE ROLE myos_runtime NOLOGIN",
            "CREATE ROLE myos_app LOGIN IN ROLE myos_runtime",
            "CREATE DATABASE myos OWNER myos_owner",
        ] {
            let ok = Command::new("psql")
                .args([
                    "-h",
                    cluster.dir.to_str().unwrap(),
                    "-U",
                    "postgres",
                    "-d",
                    "postgres",
                    "-c",
                    sql,
                ])
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "psql failed: {sql}");
        }
        Some(cluster)
    }

    fn config_as(&self, user: &str) -> tokio_postgres::Config {
        let mut config = tokio_postgres::Config::new();
        config.host_path(&self.dir).user(user).dbname("myos");
        config
    }
}

impl Drop for Cluster {
    fn drop(&mut self) {
        let _stopped = Command::new("pg_ctl")
            .args([
                "-D",
                self.dir.join("data").to_str().unwrap(),
                "-m",
                "immediate",
                "stop",
            ])
            .output();
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

struct NoExchange;

impl CodeExchange for NoExchange {
    fn exchange<'a>(
        &'a self,
        _: Provider,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> ExchangeFuture<'a> {
        Box::pin(async { Err(OidcError::Claim("code")) })
    }
}

fn key_pair() -> RsaKeyPair {
    RsaKeyPair::from_pkcs8(TEST_KEY).unwrap()
}

fn id_token(sub: &str, nonce: &str) -> String {
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    let header = serde_json::json!({ "alg": "RS256", "kid": "test" });
    let claims = serde_json::json!({
        "iss": "https://accounts.google.com", "aud": GOOGLE_CLIENT, "sub": sub,
        "nonce": nonce, "iat": now, "exp": now + 600,
    });
    let signing = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let key = key_pair();
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        signing.as_bytes(),
        &mut signature,
    )
    .unwrap();
    format!("{signing}.{}", URL_SAFE_NO_PAD.encode(signature))
}

struct Server {
    runtime: tokio::runtime::Runtime,
    base: String,
    _cluster: Cluster,
}

impl Server {
    fn start() -> Option<Self> {
        let cluster = Cluster::start()?;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let tls = DbTls::new(None).unwrap();
        let owner = Db::new(cluster.config_as("myos_owner"), 1, &tls).unwrap();
        runtime.block_on(owner.migrate()).unwrap();
        let db = Db::new(cluster.config_as("myos_app"), 8, &tls).unwrap();
        runtime.block_on(db.check_runtime()).unwrap();
        let components = RsaPublicKeyComponents::<Vec<u8>>::from(key_pair().public());
        let jwk = Jwk {
            kid: "test".to_owned(),
            n: components.n,
            e: components.e,
        };
        let verifier = Verifier::new(
            Arc::new(StaticKeys::default().with(Provider::Google, vec![jwk])),
            HashMap::from([(Provider::Google, vec![GOOGLE_CLIENT.to_owned()])]),
        );
        let identity = Identity::new(
            db.clone(),
            &[5; 32],
            verifier,
            Arc::new(NoExchange),
            Arc::new(MemoryMailer::default()),
        );
        let rate = Rate {
            burst: 100_000,
            per_minute: 100_000,
        };
        let state = AppState::new(
            db.clone(),
            Arc::new(SessionAuth::new(db)),
            Arc::new(identity),
            HttpConfig {
                rates: Rates {
                    address: rate,
                    sensitive: rate,
                    account: rate,
                    codes: rate,
                },
                ..HttpConfig::default()
            },
        );
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let address = listener.local_addr().unwrap();
        runtime.spawn(async move {
            axum::serve(
                listener,
                router(state).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        Some(Self {
            runtime,
            base: format!("http://{address}"),
            _cluster: cluster,
        })
    }
}

#[derive(Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl SecretStore for Memory {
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

impl KeyValue for Memory {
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

/// Google sign-in of one subject: an ID token signed by the test key.
struct Google(String);

impl SignInProvider for Google {
    fn methods(&self) -> Vec<SignInMethod> {
        vec![SignInMethod::Google]
    }
    fn credential(&self, request: &CredentialRequest) -> Result<Credential, SignInError> {
        Ok(Credential::IdToken(myos_api::Secret(id_token(
            &self.0,
            request.nonce.expose(),
        ))))
    }
}

struct Silent;

impl Notifier for Silent {
    fn permission(&self) -> NotificationPermission {
        NotificationPermission::Unsupported
    }
    fn request_permission(&self) -> NotificationPermission {
        NotificationPermission::Unsupported
    }
    fn schedule(&self, _notification: &Notification) -> Result<(), PlatformError> {
        Ok(())
    }
    fn cancel_prefixed(&self, _prefix: &str) -> Result<(), PlatformError> {
        Ok(())
    }
    fn cancel(&self, _id: &str) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct Files {
    dir: PathBuf,
    key: DatabaseKey,
}

impl Files {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("myos-app-e2e-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            key: DatabaseKey::generate().unwrap(),
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.dir);
    }
}

impl StoreOpener for Files {
    fn open_secondary(&self) -> Result<Store, myos_store::Error> {
        Store::open(self.dir.join("user.db"), &self.key)
    }
    fn reset(&self, store: Store) -> Result<Store, myos_store::Error> {
        store.wipe()?;
        self.open_secondary()
    }
    fn attach_references(&self, _store: &mut Store) -> Result<(), myos_store::Error> {
        Ok(())
    }
}

fn device_app(server: &Server, subject: &str) -> (App<HttpBackend>, Arc<Files>) {
    let files = Arc::new(Files::new());
    let platform = Platform {
        secrets: Arc::new(Memory::default()),
        settings: Arc::new(Memory::default()),
        sign_in: Arc::new(Google(subject.to_owned())),
        notifier: Arc::new(Silent),
        push: Arc::new(myos_app::platform::NoPush),
        health: Arc::new(NoHealth),
        stores: files.clone(),
        clock: Arc::new(SystemClock::default()),
        executor: Arc::new(InlineExecutor),
        device: DeviceInfo {
            device_id: Uuid::now_v7(),
            name: Some("Test".into()),
            platform: Os::Linux,
        },
    };
    let store = files.open_secondary().unwrap();
    let app = App::start(
        HttpBackend::new(&server.base).unwrap(),
        Some(store),
        platform,
        "en",
    );
    let action = Observable::new(Action::Idle);
    app.sign_in(SignInMethod::Google, &action);
    assert_eq!(action.get(), Action::Done, "sign-in of {subject}");
    (app, files)
}

/// Sync now and wait until nothing is waiting to be pushed.
fn synced(app: &App<HttpBackend>) {
    let status = app.sync_status();
    let mut changes = status.subscribe();
    let asked = Instant::now();
    app.sync_now();
    let deadline = asked + Duration::from_secs(20);
    loop {
        let now = status.get();
        let after = now
            .last_synced_at_ms
            .is_some_and(|at| at >= i64::try_from(asked.elapsed().as_millis()).unwrap_or(0));
        if after && now.pending_changes == 0 && now.phase == myos_app::SyncPhase::Idle {
            return;
        }
        assert!(Instant::now() < deadline, "sync did not finish: {now:?}");
        changes.wait(Duration::from_millis(250));
    }
}

fn base_routine() -> RoutineContent {
    RoutineContent {
        days: vec![RoutineDay {
            id: myos_core::id::Id::generate(),
            name: "A".into(),
            weekdays: myos_core::routine::Weekdays::default(),
            blocks: vec![RoutineBlock {
                items: vec![RoutineItem {
                    id: Id::generate(),
                    exercise: Id::generate(),
                    sets: 3,
                    reps: Some((8, 12)),
                    effort: None,
                    rest: None,
                    load: None,
                    progression: Progression::None,
                    step: None,
                    note: None,
                }],
                ..RoutineBlock::default()
            }],
        }],
    }
}

/// Log a weigh-in and a session.
fn log_day(client: &App<HttpBackend>) {
    let today = myos_app::platform::Clock::today(&SystemClock::default());
    let measured_at = jiff::Timestamp::now();
    client
        .body()
        .record(&BodyMeasurement {
            kind: MeasurementKind::Weight,
            side: None,
            method: MeasurementMethod::Scale,
            value: 72_500,
            measured_at,
            day: today,
            source: MeasurementSource::Manual,
            note: None,
        })
        .unwrap();
    let training = client.training();
    let session = training.start_session().unwrap();
    training
        .log_set(
            session,
            &SetRecord::new(Id::generate()).with_lift(Mass::from_kg(60.0).unwrap(), 8),
            None,
        )
        .unwrap();
}

#[test]
fn a_client_signs_in_syncs_and_shares_and_the_professional_reads_and_sends() {
    let Some(server) = Server::start() else {
        return;
    };
    let (client, _client_files) = device_app(&server, "client-sub");
    let AuthState::SignedIn(account) = client.auth_state().get() else {
        panic!("client signed in");
    };

    log_day(&client);
    synced(&client);

    // The professional invites; the client shares body and training.
    let (pro_app, _pro_files) = device_app(&server, "coach-sub");
    let pro = pro_app.pro();
    assert_eq!(pro.profile().unwrap(), None, "not a professional yet");
    pro.set_profile(&ProfessionalProfile {
        display_name: "Coach Ana".into(),
        kind: ProfessionalKind::Trainer,
    })
    .unwrap();
    let invite = pro
        .invite_client(
            vec![GrantCategory::Body, GrantCategory::Training],
            None,
            None,
            24,
            "https://myos.example/i",
        )
        .unwrap();
    let preview = client.consent().preview(&invite.url).unwrap();
    assert_eq!(preview.professional_name, "Coach Ana");
    let link = client
        .consent()
        .accept(
            &invite.url,
            &preview,
            &[
                GrantChoice::of(GrantCategory::Body),
                GrantChoice::of(GrantCategory::Training),
            ],
        )
        .unwrap();
    assert_eq!(link.grants.len(), 2);

    // The professional reads the shared rows through the audited API.
    let detail = Observable::new(Remote::Idle);
    pro.load_client(account.user_id, &detail);
    let shown = detail.get();
    let data = shown
        .data()
        .unwrap_or_else(|| panic!("client detail: {shown:?}"));
    assert_eq!(data.weight.as_ref().map(Vec::len), Some(1));
    assert_eq!(data.sessions.as_ref().map(Vec::len), Some(1));
    assert!(data.check_ins.is_none(), "wellbeing not shared");
    let audit = Observable::new(Remote::Idle);
    client.consent().load_audit(&audit);
    assert!(
        audit
            .get()
            .data()
            .is_some_and(|entries| !entries.is_empty()),
        "the read was audited"
    );

    // A routine sent by the professional is kept by the client.
    let content = base_routine();
    let routine = pro_app.training().create_routine("Base", &content).unwrap();
    pro.send_routine(account.user_id, routine).unwrap();
    let inbox = Observable::new(Remote::Idle);
    client.consent().load_deliveries(&inbox);
    let delivery = inbox.get().data().unwrap()[0].clone();
    client.consent().accept_delivery(&delivery).unwrap();
    let routines = client.training().routines();
    assert_eq!(routines.data().map(Vec::len), Some(1));

    // Revoking training hides it at the next read.
    let body_only = link
        .grants
        .iter()
        .find(|grant| grant.category == GrantCategory::Training)
        .unwrap()
        .id;
    client.consent().revoke(body_only).unwrap();
    pro.load_client(account.user_id, &detail);
    let data = detail.get().data().cloned().unwrap();
    assert!(data.sessions.is_none());
    assert_eq!(data.weight.map(|points| points.len()), Some(1));

    let action = Observable::new(Action::Idle);
    client.sign_out(false, myos_app::LocalData::Erase, &action);
    assert_eq!(action.get(), Action::Done);
    assert_eq!(client.auth_state().get(), AuthState::SignedOut);
    drop(server.runtime);
}
