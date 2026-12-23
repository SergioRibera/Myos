//! A throwaway `PostgreSQL` cluster and a server on a random local port,
//! with test identity providers (a fixed RSA key signs ID tokens) and an
//! in-memory mailer. Needs `initdb` / `pg_ctl` on PATH (the nix devshell
//! has them); tests skip otherwise.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use myos_api::auth::{DeviceInfo, IdTokenSignIn, Platform, Provider, SignedIn};
use myos_api::{ErrorCode, Secret};
use myos_server::auth::{DevTokens, SessionAuth};
use myos_server::db::{Db, DbTls};
use myos_server::http::{AppState, HttpConfig, router};
use myos_server::identity::Identity;
use myos_server::limit::{Rate, Rates};
use myos_server::mail::MemoryMailer;
use myos_server::oidc::{CodeExchange, ExchangeFuture, Jwk, OidcError, StaticKeys, Verifier};
use myos_sync_http::api::{ApiClient, ApiError};
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair, RsaPublicKeyComponents};
use uuid::Uuid;

/// Google audience the test server accepts.
pub(crate) const GOOGLE_CLIENT: &str = "test-client.apps.googleusercontent.com";
/// Apple audience the test server accepts.
pub(crate) const APPLE_CLIENT: &str = "com.example.myos";

const TEST_KEY: &[u8] = include_bytes!("../fixtures/oidc-test-rsa.pk8");

/// A `PostgreSQL` cluster on a unix socket in a temporary directory.
pub(crate) struct Cluster {
    dir: PathBuf,
}

impl Cluster {
    /// Start one, or `None` without the tools.
    pub(crate) fn start() -> Option<Self> {
        let available = Command::new("initdb").arg("--version").output().is_ok();
        if !available {
            eprintln!("skipping: initdb not on PATH");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("myos-pg-{}", Uuid::now_v7()));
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
        // The schema belongs to the migration role; the server runs as an
        // ordinary member of `myos_runtime`: superusers and table owners
        // escape row-level security, which these tests also check.
        cluster.psql("CREATE ROLE myos_owner LOGIN");
        cluster.psql("CREATE ROLE myos_runtime NOLOGIN");
        cluster.psql("CREATE ROLE myos_app LOGIN IN ROLE myos_runtime");
        cluster.psql("CREATE DATABASE myos OWNER myos_owner");
        Some(cluster)
    }

    /// Run `sql` as the superuser on the `postgres` database.
    pub(crate) fn psql(&self, sql: &str) {
        self.psql_on("postgres", sql);
    }

    /// Run `sql` as the superuser on `database`.
    pub(crate) fn psql_on(&self, database: &str, sql: &str) {
        let output = Command::new("psql")
            .args([
                "-h",
                self.dir.to_str().unwrap(),
                "-U",
                "postgres",
                "-d",
                database,
                "-c",
                sql,
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "psql failed: {sql}");
    }

    /// The single value `sql` returns, run as the superuser on `myos`.
    pub(crate) fn scalar(&self, sql: &str) -> String {
        let output = Command::new("psql")
            .args([
                "-h",
                self.dir.to_str().unwrap(),
                "-U",
                "postgres",
                "-d",
                "myos",
                "-tAc",
                sql,
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "psql failed: {sql}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// Connection settings of the runtime role.
    pub(crate) fn config(&self) -> tokio_postgres::Config {
        self.config_as("myos_app")
    }

    /// Connection settings of `user` on the `myos` database.
    pub(crate) fn config_as(&self, user: &str) -> tokio_postgres::Config {
        self.config_on(user, "myos")
    }

    /// Connection settings of `user` on `database`.
    pub(crate) fn config_on(&self, user: &str, database: &str) -> tokio_postgres::Config {
        let mut config = tokio_postgres::Config::new();
        config.host_path(&self.dir).user(user).dbname(database);
        config
    }

    /// Directory of the cluster's socket.
    pub(crate) fn socket_dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Migrate as the owner, then open the runtime pool (checked).
    pub(crate) fn db(&self, runtime: &tokio::runtime::Runtime, connections: usize) -> Db {
        let tls = DbTls::new(None).unwrap();
        let owner = Db::new(self.config_as("myos_owner"), 1, &tls).unwrap();
        runtime.block_on(owner.migrate()).unwrap();
        let db = Db::new(self.config(), connections, &tls).unwrap();
        runtime.block_on(db.check_runtime()).unwrap();
        db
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

/// Authorization codes the fake provider exchanges for ID tokens.
#[derive(Default)]
pub(crate) struct FakeExchange {
    codes: Mutex<HashMap<String, String>>,
}

impl FakeExchange {
    /// `code` (with verifier `verifier`) yields `id_token`.
    pub(crate) fn register(&self, code: &str, verifier: &str, id_token: String) {
        self.codes
            .lock()
            .unwrap()
            .insert(format!("{code}|{verifier}"), id_token);
    }
}

impl CodeExchange for FakeExchange {
    fn exchange<'a>(
        &'a self,
        _provider: Provider,
        code: &'a str,
        verifier: &'a str,
        _redirect_uri: &'a str,
    ) -> ExchangeFuture<'a> {
        let found = self
            .codes
            .lock()
            .unwrap()
            .remove(&format!("{code}|{verifier}"));
        Box::pin(async move { found.ok_or(OidcError::Claim("code")) })
    }
}

/// The key pair that signs test ID tokens.
pub(crate) fn key_pair() -> RsaKeyPair {
    RsaKeyPair::from_pkcs8(TEST_KEY).unwrap()
}

/// The public key as a JWK with id `kid`.
pub(crate) fn jwk(kid: &str) -> Jwk {
    let components = RsaPublicKeyComponents::<Vec<u8>>::from(key_pair().public());
    Jwk {
        kid: kid.to_owned(),
        n: components.n,
        e: components.e,
    }
}

/// Unix seconds now.
pub(crate) fn now_s() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

/// A signed ID token with these claims (`kid` "test").
pub(crate) fn sign_token(header: &serde_json::Value, claims: &serde_json::Value) -> String {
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

/// An ID token of `provider` for `sub` carrying `nonce`.
pub(crate) fn id_token(provider: Provider, sub: &str, nonce: &str) -> String {
    let (iss, aud) = match provider {
        Provider::Google => ("https://accounts.google.com", GOOGLE_CLIENT),
        Provider::Apple => ("https://appleid.apple.com", APPLE_CLIENT),
    };
    let now = now_s();
    sign_token(
        &serde_json::json!({ "alg": "RS256", "kid": "test" }),
        &serde_json::json!({
            "iss": iss, "aud": aud, "sub": sub, "nonce": nonce,
            "iat": now, "exp": now + 600,
        }),
    )
}

/// A device for sign-in requests.
pub(crate) fn device() -> DeviceInfo {
    DeviceInfo {
        device_id: Uuid::now_v7(),
        name: Some("Test phone".into()),
        platform: Platform::Android,
    }
}

/// A running server over a fresh cluster.
pub(crate) struct Server {
    /// Runtime of the server and the database calls.
    pub(crate) runtime: tokio::runtime::Runtime,
    /// Runtime database handle.
    pub(crate) db: Db,
    /// Base URL.
    pub(crate) base: String,
    /// Codes "mailed".
    pub(crate) mailer: MemoryMailer,
    /// Codes the fake provider exchanges.
    pub(crate) exchange: Arc<FakeExchange>,
    /// The push sender, when started with push (its rounds run by hand).
    pub(crate) push: Option<Arc<myos_server::push::Pusher>>,
    /// The cluster (dropped last).
    pub(crate) cluster: Cluster,
}

/// Rates high enough that tests never meet them.
pub(crate) const fn generous() -> Rates {
    let rate = Rate {
        burst: 100_000,
        per_minute: 100_000,
    };
    Rates {
        address: rate,
        sensitive: rate,
        account: rate,
        codes: rate,
    }
}

impl Server {
    /// Server with development `tokens` and generous rates.
    pub(crate) fn start(tokens: DevTokens) -> Option<Self> {
        Self::start_with(tokens, generous())
    }

    /// Server with development `tokens` and `rates`.
    pub(crate) fn start_with(tokens: DevTokens, rates: Rates) -> Option<Self> {
        Self::start_full(tokens, rates, None, false).map(|(server, _)| server)
    }

    /// Server with development `tokens` and these HTTP settings (the
    /// public URL is always set).
    pub(crate) fn start_with_http(tokens: DevTokens, http: HttpConfig) -> Option<Self> {
        Self::start_inner(tokens, http, None, false).map(|(server, _)| server)
    }

    /// Server with development `tokens`, `rates`, and `X-Forwarded-For`
    /// believed from `trusted` (the test client connects from loopback).
    pub(crate) fn start_behind_proxy(
        tokens: DevTokens,
        rates: Rates,
        trusted: myos_server::limit::TrustedProxies,
    ) -> Option<Self> {
        Self::start_inner(
            tokens,
            HttpConfig {
                rates,
                trusted_proxies: trusted,
                ..HttpConfig::default()
            },
            None,
            false,
        )
        .map(|(server, _)| server)
    }

    /// Server with development `tokens`, generous rates and remote push
    /// to local endpoints (no worker: tests run rounds).
    pub(crate) fn start_push(tokens: DevTokens) -> Option<Self> {
        Self::start_full(tokens, generous(), None, true).map(|(server, _)| server)
    }

    /// Server with development `tokens`, generous rates and Strava at
    /// `strava` (its worker running).
    pub(crate) fn start_strava(
        tokens: DevTokens,
        strava: myos_server::strava::StravaConfig,
    ) -> Option<(Self, Arc<myos_server::strava::Strava>)> {
        Self::start_full(tokens, generous(), Some(strava), false)
            .map(|(server, strava)| (server, strava.expect("configured")))
    }

    fn start_full(
        tokens: DevTokens,
        rates: Rates,
        strava: Option<myos_server::strava::StravaConfig>,
        push: bool,
    ) -> Option<(Self, Option<Arc<myos_server::strava::Strava>>)> {
        Self::start_inner(
            tokens,
            HttpConfig {
                rates,
                ..HttpConfig::default()
            },
            strava,
            push,
        )
    }

    fn start_inner(
        tokens: DevTokens,
        http: HttpConfig,
        strava: Option<myos_server::strava::StravaConfig>,
        push: bool,
    ) -> Option<(Self, Option<Arc<myos_server::strava::Strava>>)> {
        let cluster = Cluster::start()?;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let db = cluster.db(&runtime, 8);
        let verifier = Verifier::new(
            Arc::new(
                StaticKeys::default()
                    .with(Provider::Google, vec![jwk("test")])
                    .with(Provider::Apple, vec![jwk("test")]),
            ),
            HashMap::from([
                (Provider::Google, vec![GOOGLE_CLIENT.to_owned()]),
                (Provider::Apple, vec![APPLE_CLIENT.to_owned()]),
            ]),
        );
        let mailer = MemoryMailer::default();
        let exchange = Arc::new(FakeExchange::default());
        let identity = Identity::new(
            db.clone(),
            &[5; 32],
            verifier,
            exchange.clone(),
            Arc::new(mailer.clone()),
        );
        let state = AppState::new(
            db.clone(),
            Arc::new(SessionAuth::new(db.clone()).with_dev_tokens(tokens)),
            Arc::new(identity),
            HttpConfig {
                public_url: Some("https://myos.example".to_owned()),
                ..http
            },
        );
        let strava = strava
            .map(|config| Arc::new(myos_server::strava::Strava::new(config).expect("strava")));
        let state = match &strava {
            Some(strava) => {
                let _worker = runtime.spawn(Arc::clone(strava).run(db.clone()));
                state.with_strava(Arc::clone(strava))
            }
            None => state,
        };
        let push = push.then(|| {
            let key = istmo_push_sender::VapidKey::generate().unwrap();
            Arc::new(
                myos_server::push::Pusher::new_for_local_tests(&myos_server::push::PushSettings {
                    vapid_key_pem: key.pkcs8_pem,
                    contact: "mailto:ops@myos.example".to_owned(),
                })
                .unwrap(),
            )
        });
        let state = match &push {
            Some(push) => state.with_push(Arc::clone(push)),
            None => state,
        };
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
        Some((
            Self {
                runtime,
                db,
                base: format!("http://{address}"),
                mailer,
                exchange,
                push,
                cluster,
            },
            strava,
        ))
    }

    /// A client without a token.
    pub(crate) fn client(&self) -> ApiClient {
        ApiClient::new(&self.base).unwrap()
    }

    /// A client with development token `token`.
    pub(crate) fn dev(&self, token: &str) -> ApiClient {
        let mut client = self.client();
        client.set_access_token(&Secret(token.to_owned()));
        client
    }

    /// Sign in with a Google ID token for `sub`.
    pub(crate) fn google(&self, sub: &str) -> (ApiClient, SignedIn) {
        let mut client = self.client();
        let nonce = client.nonce().unwrap().nonce;
        let signed = client
            .sign_in_id_token(&IdTokenSignIn {
                provider: Provider::Google,
                id_token: Secret(id_token(Provider::Google, sub, nonce.expose())),
                nonce,
                device: device(),
            })
            .unwrap();
        (client, signed)
    }

    /// A signed-in professional with a profile named `name`.
    pub(crate) fn professional(&self, sub: &str, name: &str) -> (ApiClient, Uuid) {
        let (client, signed) = self.google(sub);
        client
            .set_professional_profile(&myos_api::orgs::ProfessionalProfile {
                display_name: name.to_owned(),
                kind: myos_api::orgs::ProfessionalKind::Trainer,
            })
            .unwrap();
        (client, signed.account.user_id)
    }
}

/// The error code of a failed call.
pub(crate) fn code<T: std::fmt::Debug>(result: Result<T, ApiError>) -> ErrorCode {
    match result {
        Err(ApiError::Server {
            code: Some(code), ..
        }) => code,
        other => panic!("expected an API error, got {other:?}"),
    }
}

/// The HTTP status of a failed call.
pub(crate) fn status<T: std::fmt::Debug>(result: Result<T, ApiError>) -> u16 {
    match result {
        Err(ApiError::Server { status, .. }) => status,
        other => panic!("expected an API error, got {other:?}"),
    }
}
