//! Server binary. Settings come from the environment (`docs/server.md`);
//! with the `dev-auth` feature, `MYOS_DEV_TOKENS` (`token=uuid,…`) adds
//! static development tokens.
//!
//! `myos-server migrate` applies pending migrations as the migration role
//! (`MYOS_MIGRATE_URL`, and `MYOS_DATABASE_CA` when needed) and exits: the
//! deployment runs it as a job before new server pods start, which never
//! get the migration role.
//!
//! On `SIGTERM` (or Ctrl-C) the server stops accepting connections, answers
//! `/ready` with `503`, and gives in-flight requests
//! `MYOS_SHUTDOWN_GRACE_S` seconds to finish.
//!
//! `myos-server wait-migrated` waits (up to `MYOS_WAIT_S` seconds, default
//! 600) until the database carries this build's schema, reading only
//! `MYOS_DATABASE_URL` (and `MYOS_DATABASE_CA`): an init container, so new
//! pods start once the migration job finished instead of crash-looping.
//! A schema newer than the build (a rollback across a migration) fails at
//! once.
//!
//! `myos-server rotate-epoch` (migration role) gives the data a new epoch
//! after a restore from backup, so devices send their rows again.
//!
//! `myos-server vapid-key` prints a new VAPID key pair for remote push
//! (the PKCS#8 PEM to keep as a secret, then the public key) and exits.
//!
//! `myos-server strava-subscription create|show|delete <id>` manages the
//! Strava webhook subscription (one per application) and exits; `create`
//! needs the server running at `MYOS_PUBLIC_URL`, since Strava calls its
//! handshake while the subscription is made.

use std::collections::HashMap;
use std::future::IntoFuture as _;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use myos_api::auth::Provider;
use myos_server::auth::SessionAuth;
use myos_server::config::{Config, ConfigError, Env, LogFormat, Source as _};
use myos_server::db::{Db, DbTls, PoolSettings};
use myos_server::http::{AppState, HttpConfig, router};
use myos_server::identity::Identity;
use myos_server::mail::{Mailer, NoMailer, SmtpMailer};
use myos_server::oidc::{HttpExchange, HttpKeys, Verifier};

#[derive(Debug, thiserror::Error)]
enum StartError {
    #[error("configuration")]
    Config(#[from] myos_server::config::ConfigError),
    #[error("MYOS_DATABASE_URL is invalid")]
    DatabaseUrl(#[source] tokio_postgres::Error),
    #[error("MYOS_MIGRATE_URL is invalid")]
    MigrateUrl(#[source] tokio_postgres::Error),
    #[error("database setup failed")]
    Database(#[from] myos_server::db::DbError),
    #[error("mail setup failed")]
    Mail(#[from] myos_server::mail::MailError),
    #[error("cannot listen")]
    Listen(#[source] std::io::Error),
    #[error("Strava setup failed")]
    Strava(#[from] myos_server::strava::StravaError),
    #[error(
        "usage: myos-server [migrate | wait-migrated | rotate-epoch | vapid-key | strava-subscription create|show|delete <id>]"
    )]
    Usage,
    #[error("push setup failed")]
    Push(#[from] myos_server::push::PushSetupError),
    #[error("cannot generate a VAPID key")]
    Vapid(#[source] istmo_push_sender::CredentialsError),
    #[error("{0} is required for this command")]
    Needs(&'static str),
}

/// `strava-subscription create|show|delete <id>`.
async fn strava_subscription(
    config: &Config,
    mut args: impl Iterator<Item = String>,
) -> Result<(), StartError> {
    use myos_server::strava::{Strava, Subscription};
    let strava = Strava::new(
        config
            .strava
            .clone()
            .ok_or(StartError::Needs("MYOS_STRAVA_*"))?,
    )?;
    let action = match args.next().as_deref() {
        Some("create") => {
            let strava = config
                .strava
                .as_ref()
                .ok_or(StartError::Needs("MYOS_STRAVA_*"))?;
            Subscription::Create(format!(
                "{}/strava/webhook/{}",
                config
                    .public_url
                    .as_deref()
                    .ok_or(StartError::Needs("MYOS_PUBLIC_URL"))?,
                strava.webhook_secret
            ))
        }
        Some("show") => Subscription::Show,
        Some("delete") => Subscription::Delete(args.next().ok_or(StartError::Usage)?),
        _ => return Err(StartError::Usage),
    };
    let answer = strava.subscription(action).await?;
    tracing::info!(answer = %answer, "Strava subscription");
    Ok(())
}

fn mailer(config: &Config) -> Result<Arc<dyn Mailer>, StartError> {
    if let Some((url, from)) = &config.smtp {
        return Ok(Arc::new(SmtpMailer::new(url, from)?));
    }
    tracing::warn!("no SMTP configured: sign-in by mail is unavailable");
    Ok(Arc::new(NoMailer))
}

/// `vapid-key`: a new key pair on standard output.
fn print_vapid_key() -> Result<(), StartError> {
    let generated = istmo_push_sender::VapidKey::generate().map_err(StartError::Vapid)?;
    #[expect(clippy::print_stdout, reason = "the command's output is the key")]
    {
        print!("{}", generated.pkcs8_pem);
        println!("public key: {}", generated.public_key);
    }
    Ok(())
}

/// The push worker, when a VAPID key is configured.
fn start_push(state: AppState, config: &Config, db: &Db) -> Result<AppState, StartError> {
    let Some(settings) = &config.push else {
        tracing::warn!("no VAPID key configured: remote push is off");
        return Ok(state);
    };
    let push = Arc::new(myos_server::push::Pusher::new(settings)?);
    tokio::spawn(Arc::clone(&push).run(db.clone()));
    Ok(state.with_push(push))
}

/// What the HTTP layer needs of the settings.
fn http_config(config: &Config) -> HttpConfig {
    HttpConfig {
        min_proto: config.min_proto,
        org_defaults: config.org_defaults,
        trusted_proxies: config.trusted_proxies.clone(),
        rates: myos_server::limit::Rates::default(),
        site: config.site.clone(),
        public_url: config.public_url.clone(),
        ..HttpConfig::default()
    }
}

/// Install the log subscriber: `RUST_LOG` filters (default `info`, so one
/// line per request), `MYOS_LOG_FORMAT` picks text or JSON. Colours only
/// on a terminal.
fn init_logs() -> Result<(), ConfigError> {
    use std::io::IsTerminal as _;
    let format = LogFormat::from_source(&Env)?;
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    match format {
        LogFormat::Json => builder
            .json()
            .flatten_event(true)
            .with_current_span(true)
            .with_span_list(false)
            .with_ansi(false)
            .init(),
        LogFormat::Text => builder.with_ansi(std::io::stdout().is_terminal()).init(),
    }
    Ok(())
}

/// Apply pending migrations as the migration role.
async fn migrate(url: &str, ca: Option<&std::path::Path>) -> Result<(), StartError> {
    let tls = DbTls::new(ca).map_err(StartError::Database)?;
    let owner = Db::new(url.parse().map_err(StartError::MigrateUrl)?, 1, &tls)
        .map_err(StartError::Database)?;
    owner.migrate().await.map_err(StartError::Database)?;
    Ok(())
}

/// The migration role's pool, from `MYOS_MIGRATE_URL` (and
/// `MYOS_DATABASE_CA`) only.
fn owner_db() -> Result<Db, StartError> {
    let url = Env
        .get("MYOS_MIGRATE_URL")
        .ok_or(StartError::Needs("MYOS_MIGRATE_URL"))?;
    let ca = Env.get("MYOS_DATABASE_CA").map(std::path::PathBuf::from);
    let tls = DbTls::new(ca.as_deref()).map_err(StartError::Database)?;
    Db::new(url.parse().map_err(StartError::MigrateUrl)?, 1, &tls).map_err(StartError::Database)
}

/// `migrate`: only the migration settings are read.
async fn migrate_command() -> Result<(), StartError> {
    owner_db()?.migrate().await.map_err(StartError::Database)?;
    tracing::info!("migrations applied");
    Ok(())
}

/// `wait-migrated`: poll the runtime check until the schema is this
/// build's, or fail at once on anything waiting cannot fix.
async fn wait_migrated_command() -> Result<(), StartError> {
    use myos_server::db::DbError;
    let url = Env
        .get("MYOS_DATABASE_URL")
        .ok_or(StartError::Needs("MYOS_DATABASE_URL"))?;
    let ca = Env.get("MYOS_DATABASE_CA").map(std::path::PathBuf::from);
    let wait_s: u64 = Env
        .get("MYOS_WAIT_S")
        .map_or(Ok(600), |value| value.trim().parse())
        .map_err(|_| StartError::Config(ConfigError::Invalid("MYOS_WAIT_S")))?;
    let tls = DbTls::new(ca.as_deref()).map_err(StartError::Database)?;
    let db = Db::new(url.parse().map_err(StartError::DatabaseUrl)?, 1, &tls)
        .map_err(StartError::Database)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_s);
    loop {
        match db.check_runtime().await {
            Ok(()) => {
                tracing::info!("schema is current");
                return Ok(());
            }
            // Not migrated yet, or the database is not up yet: wait.
            Err(
                error @ (DbError::NotMigrated { .. } | DbError::Pool(_) | DbError::Postgres(_)),
            ) => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(StartError::Database(error));
                }
                tracing::info!(%error, "waiting for the migration");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Err(error) => return Err(StartError::Database(error)),
        }
    }
}

/// `rotate-epoch`: after restoring the database from a backup, a new data
/// epoch tells devices to send their rows again.
async fn rotate_epoch_command() -> Result<(), StartError> {
    let epoch = owner_db()?
        .rotate_epoch()
        .await
        .map_err(StartError::Database)?;
    tracing::info!(%epoch, "data epoch rotated");
    Ok(())
}

/// Resolves on `SIGTERM` or Ctrl-C.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = terminate.recv() => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
            }
            Err(error) => {
                tracing::warn!(%error, "cannot listen for SIGTERM");
                let _signal = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _signal = tokio::signal::ctrl_c().await;
    }
}

/// Serve until `SIGTERM`, then drain: `/ready` turns `503`, no new
/// connections are taken, and in-flight requests get `grace_s` seconds.
async fn serve(state: AppState, listen: &str, grace_s: u64) -> Result<(), StartError> {
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(StartError::Listen)?;
    tracing::info!(listen, "myos server listening");
    let draining = state.clone();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let graceful = axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        tracing::info!("shutting down: draining requests");
        draining.start_draining();
        let _sent = stop_tx.send(());
    });
    let mut serving = tokio::spawn(graceful.into_future());
    tokio::select! {
        finished = &mut serving => {
            finished
                .map_err(|_| StartError::Listen(std::io::Error::other("server task failed")))?
                .map_err(StartError::Listen)?;
        }
        () = async {
            let _signalled = stop_rx.await;
            tokio::time::sleep(Duration::from_secs(grace_s)).await;
        } => {
            tracing::warn!(grace_s, "requests still running: stopping");
            serving.abort();
        }
    }
    Ok(())
}

impl StartError {
    /// The error and its causes, one line, without database messages
    /// (they may quote row values): database failures show their SQLSTATE.
    fn report(&self) -> String {
        let mut line = self.to_string();
        let mut source: Option<&(dyn std::error::Error + 'static)> = match self {
            Self::Database(error) => {
                line.push_str(": ");
                line.push_str(&error.to_string());
                None
            }
            other => std::error::Error::source(other),
        };
        while let Some(error) = source {
            line.push_str(": ");
            line.push_str(&error.to_string());
            source = error.source();
        }
        line
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    if let Err(error) = init_logs() {
        #[expect(clippy::print_stderr, reason = "no logger without its settings")]
        {
            eprintln!("{}", StartError::Config(error).report());
        }
        return std::process::ExitCode::FAILURE;
    }
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error = %error.report(), "myos-server stopped");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), StartError> {
    // Collected: `std::env::Args` is not `Send` across the awaits below.
    let mut args = std::env::args().skip(1).collect::<Vec<_>>().into_iter();
    let command = args.next();
    // These commands need no other setting.
    match command.as_deref() {
        Some("vapid-key") => return print_vapid_key(),
        Some("migrate") => return migrate_command().await,
        Some("rotate-epoch") => return rotate_epoch_command().await,
        Some("wait-migrated") => return wait_migrated_command().await,
        _ => {}
    }
    let mut config = Config::from_source(&Env).map_err(StartError::Config)?;
    if let Some(command) = command {
        match command.as_str() {
            "strava-subscription" => strava_subscription(&config, args).await?,
            _ => return Err(StartError::Usage),
        }
        return Ok(());
    }
    let tls = DbTls::new(config.database_ca.as_deref()).map_err(StartError::Database)?;
    if let Some(url) = &config.migrate_url {
        migrate(url, config.database_ca.as_deref()).await?;
    }
    let db = Db::with_settings(
        config
            .database_url
            .parse()
            .map_err(StartError::DatabaseUrl)?,
        &PoolSettings {
            max_size: config.db_pool,
            ..PoolSettings::default()
        },
        &tls,
    )
    .map_err(StartError::Database)?
    .with_quota(config.quota);
    db.check_runtime().await.map_err(StartError::Database)?;

    let verifier = Verifier::new(
        Arc::new(HttpKeys::default()),
        HashMap::from([
            (Provider::Google, config.google_audiences.clone()),
            (Provider::Apple, config.apple_audiences.clone()),
        ]),
    );
    let identity = Identity::new(
        db.clone(),
        &config.auth_secret,
        verifier,
        Arc::new(HttpExchange::new(
            config.google_client.clone(),
            config.apple_client.take(),
        )),
        mailer(&config)?,
    );
    let auth = SessionAuth::new(db.clone());
    #[cfg(feature = "dev-auth")]
    let auth = match std::env::var("MYOS_DEV_TOKENS") {
        Ok(spec) => {
            tracing::warn!("development tokens enabled");
            auth.with_dev_tokens(myos_server::auth::DevTokens::parse(&spec))
        }
        Err(_) => auth,
    };
    let state = AppState::new(
        db.clone(),
        Arc::new(auth),
        Arc::new(identity),
        http_config(&config),
    );

    let state = match config.strava.clone() {
        Some(strava) => {
            let strava = Arc::new(myos_server::strava::Strava::new(strava)?);
            tokio::spawn(Arc::clone(&strava).run(db.clone()));
            state.with_strava(strava)
        }
        None => state,
    };

    let state = start_push(state, &config, &db)?;

    let interval = Duration::from_secs(config.job_interval_s.max(60));
    let tombstone_days = config.tombstone_days;
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(interval);
        loop {
            tick.tick().await;
            let report = db.run_jobs(tombstone_days).await;
            tracing::info!(?report, "jobs ran");
        }
    });

    serve(state, &config.listen, config.shutdown_grace_s).await?;
    tracing::info!("stopped");
    Ok(())
}
