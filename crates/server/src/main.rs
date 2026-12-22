//! Sync server binary.
//!
//! Environment: `MYOS_DATABASE_URL` (libpq style; the runtime role, a member
//! of `myos_runtime`), `MYOS_MIGRATE_URL` (optional; the role that owns the
//! schema: migrations run with it at start), `MYOS_DATABASE_CA` (optional
//! PEM file of a private certificate authority), `MYOS_LISTEN` (default
//! `127.0.0.1:8080`), `MYOS_MIN_PROTO` (default 1), `RUST_LOG`; with the
//! `dev-auth` feature, `MYOS_DEV_TOKENS` (`token=uuid,…`). A database on
//! another host is always reached over verified TLS.

use std::sync::Arc;
use std::time::Duration;

use myos_server::auth::Authenticator;
use myos_server::db::{Db, DbTls};
use myos_server::http::{AppState, router};

#[derive(Debug, thiserror::Error)]
enum StartError {
    #[error("MYOS_DATABASE_URL is not set")]
    NoDatabase,
    #[error("MYOS_DATABASE_URL is invalid")]
    DatabaseUrl(#[source] tokio_postgres::Error),
    #[error("MYOS_MIGRATE_URL is invalid")]
    MigrateUrl(#[source] tokio_postgres::Error),
    #[error("database setup failed")]
    Database(#[from] myos_server::db::DbError),
    #[error("no authenticator configured (build with an identity provider or `dev-auth`)")]
    NoAuth,
    #[error("cannot listen")]
    Listen(#[source] std::io::Error),
}

fn authenticator() -> Result<Arc<dyn Authenticator>, StartError> {
    #[cfg(feature = "dev-auth")]
    if let Ok(spec) = std::env::var("MYOS_DEV_TOKENS") {
        tracing::warn!("development tokens enabled");
        return Ok(Arc::new(myos_server::auth::DevTokens::parse(&spec)));
    }
    Err(StartError::NoAuth)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let ca = std::env::var_os("MYOS_DATABASE_CA").map(std::path::PathBuf::from);
    let tls = DbTls::new(ca.as_deref()).map_err(StartError::Database)?;
    if let Ok(url) = std::env::var("MYOS_MIGRATE_URL") {
        let config = url.parse().map_err(StartError::MigrateUrl)?;
        let owner = Db::new(config, 1, &tls).map_err(StartError::Database)?;
        owner.migrate().await.map_err(StartError::Database)?;
    }
    let url = std::env::var("MYOS_DATABASE_URL").map_err(|_| StartError::NoDatabase)?;
    let config = url.parse().map_err(StartError::DatabaseUrl)?;
    let db = Db::new(config, 16, &tls).map_err(StartError::Database)?;
    db.check_runtime().await.map_err(StartError::Database)?;
    let min_proto = std::env::var("MYOS_MIN_PROTO")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1);
    let state = AppState::new(db.clone(), authenticator()?, min_proto);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            if let Err(error) = db.purge_receipts().await {
                tracing::warn!(%error, "receipt purge failed");
            }
        }
    });
    let listen = std::env::var("MYOS_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".to_owned());
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(StartError::Listen)?;
    tracing::info!(%listen, "myos server listening");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _signal = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(StartError::Listen)?;
    Ok(())
}
