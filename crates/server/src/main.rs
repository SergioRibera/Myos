//! Server binary. Settings come from the environment (`docs/server.md`);
//! with the `dev-auth` feature, `MYOS_DEV_TOKENS` (`token=uuid,…`) adds
//! static development tokens.
//!
//! `myos-server vapid-key` prints a new VAPID key pair for remote push
//! (the PKCS#8 PEM to keep as a secret, then the public key) and exits.
//!
//! `myos-server strava-subscription create|show|delete <id>` manages the
//! Strava webhook subscription (one per application) and exits; `create`
//! needs the server running at `MYOS_PUBLIC_URL`, since Strava calls its
//! handshake while the subscription is made.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use myos_api::auth::Provider;
use myos_server::auth::SessionAuth;
use myos_server::config::{Config, Env};
use myos_server::db::{Db, DbTls};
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
    #[error("usage: myos-server vapid-key | strava-subscription create|show|delete <id>")]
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
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    // The key generator needs no other setting.
    if std::env::args().nth(1).as_deref() == Some("vapid-key") {
        return Ok(print_vapid_key()?);
    }
    let mut config = Config::from_source(&Env).map_err(StartError::Config)?;
    let mut args = std::env::args().skip(1);
    if let Some(command) = args.next() {
        match command.as_str() {
            "strava-subscription" => strava_subscription(&config, args).await?,
            _ => return Err(StartError::Usage.into()),
        }
        return Ok(());
    }
    let tls = DbTls::new(config.database_ca.as_deref()).map_err(StartError::Database)?;
    if let Some(url) = &config.migrate_url {
        let owner = Db::new(url.parse().map_err(StartError::MigrateUrl)?, 1, &tls)
            .map_err(StartError::Database)?;
        owner.migrate().await.map_err(StartError::Database)?;
    }
    let db = Db::new(
        config
            .database_url
            .parse()
            .map_err(StartError::DatabaseUrl)?,
        16,
        &tls,
    )
    .map_err(StartError::Database)?;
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
            match db.run_jobs(tombstone_days).await {
                Ok(report) => tracing::info!(?report, "jobs ran"),
                Err(error) => tracing::warn!(%error, "jobs failed"),
            }
        }
    });

    let listener = tokio::net::TcpListener::bind(&config.listen)
        .await
        .map_err(StartError::Listen)?;
    tracing::info!(listen = %config.listen, "myos server listening");
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _signal = tokio::signal::ctrl_c().await;
    })
    .await
    .map_err(StartError::Listen)?;
    Ok(())
}
