//! Server settings from the environment (`docs/server.md` lists them).

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::db::OrgDefaults;
use crate::http::SiteAssociation;
use crate::oidc::{AppleClient, GoogleClient};

/// Bundle id and Android package of the app when `MYOS_APP_ID` is unset.
pub const DEFAULT_APP_ID: &str = "rs.sergioribera.myos";

/// A setting is missing or malformed.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A required variable is not set.
    #[error("{0} is not set")]
    Missing(&'static str),
    /// A variable does not parse.
    #[error("{0} is invalid")]
    Invalid(&'static str),
    /// A file named by a variable cannot be read.
    #[error("cannot read the file named by {name}")]
    File {
        /// The variable.
        name: &'static str,
        /// Why.
        #[source]
        source: std::io::Error,
    },
}

/// Everything the server reads at start.
pub struct Config {
    /// Runtime role connection (`MYOS_DATABASE_URL`).
    pub database_url: String,
    /// Migration role connection (`MYOS_MIGRATE_URL`).
    pub migrate_url: Option<String>,
    /// Extra CA for the database (`MYOS_DATABASE_CA`).
    pub database_ca: Option<PathBuf>,
    /// Listen address (`MYOS_LISTEN`).
    pub listen: String,
    /// Oldest client protocol allowed to write (`MYOS_MIN_PROTO`).
    pub min_proto: u32,
    /// Key of address and code hashes (`MYOS_AUTH_SECRET`, base64, ≥ 32
    /// bytes).
    pub auth_secret: Vec<u8>,
    /// Google client ids accepted as audience (`MYOS_GOOGLE_CLIENT_IDS`).
    pub google_audiences: Vec<String>,
    /// Apple client ids accepted as audience (`MYOS_APPLE_CLIENT_IDS`).
    pub apple_audiences: Vec<String>,
    /// Google web client for code exchange.
    pub google_client: Option<GoogleClient>,
    /// Apple services id and key for code exchange.
    pub apple_client: Option<AppleClient>,
    /// SMTP URL and sender (`MYOS_SMTP_URL`, `MYOS_MAIL_FROM`).
    pub smtp: Option<(String, String)>,
    /// Proxies whose `X-Forwarded-For` is believed
    /// (`MYOS_TRUSTED_PROXIES`).
    pub trusted_proxies: crate::limit::TrustedProxies,
    /// Seats and clients of new organizations (`MYOS_ORG_SEATS`,
    /// `MYOS_ORG_CLIENTS`).
    pub org_defaults: OrgDefaults,
    /// Days tombstones are kept (`MYOS_TOMBSTONE_DAYS`).
    pub tombstone_days: i32,
    /// Seconds between job runs (`MYOS_JOB_INTERVAL_S`).
    pub job_interval_s: u64,
    /// Who opens the public host's links (`MYOS_APP_ID`,
    /// `MYOS_APPLE_TEAM_ID`, `MYOS_ANDROID_CERT_SHA256`).
    pub site: SiteAssociation,
    /// The public base `https://<host>` (`MYOS_PUBLIC_URL`): the Strava
    /// webhook's callback is `<base>/strava/webhook`, mailed client
    /// invitations link to `<base>/i/<token>`.
    pub public_url: Option<String>,
    /// The Strava client (`MYOS_STRAVA_CLIENT_ID`,
    /// `MYOS_STRAVA_CLIENT_SECRET`, `MYOS_STRAVA_VERIFY_TOKEN`,
    /// `MYOS_STRAVA_TOKEN_KEY`, `MYOS_STRAVA_WEBHOOK_SECRET`, then
    /// `MYOS_STRAVA_SUBSCRIPTION_ID` and `MYOS_STRAVA_BASE`); the first
    /// four all or none.
    pub strava: Option<crate::strava::StravaConfig>,
    /// Remote push (`MYOS_PUSH_VAPID_KEY_FILE`, `MYOS_PUSH_CONTACT`; both
    /// or none).
    pub push: Option<crate::push::PushSettings>,
    /// Connections of the runtime pool (`MYOS_DB_POOL`, default 16).
    pub db_pool: usize,
    /// What one account may store (`MYOS_QUOTA_ROWS`, default 250 000;
    /// `MYOS_QUOTA_BYTES`, default 512 MiB).
    pub quota: crate::db::Quota,
    /// Seconds in-flight requests get to finish after `SIGTERM`
    /// (`MYOS_SHUTDOWN_GRACE_S`, default 25).
    pub shutdown_grace_s: u64,
}

/// How log lines are written (`MYOS_LOG_FORMAT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// Human-readable lines, coloured only on a terminal.
    Text,
    /// One JSON object per line, never coloured (log collectors).
    Json,
}

impl LogFormat {
    /// The format named by `MYOS_LOG_FORMAT` (`text`, the default, or
    /// `json`). Read before the other settings so their errors are logged
    /// in it.
    pub fn from_source(source: &impl Source) -> Result<Self, ConfigError> {
        match source.get("MYOS_LOG_FORMAT").as_deref().map(str::trim) {
            None | Some("text") => Ok(Self::Text),
            Some("json") => Ok(Self::Json),
            Some(_) => Err(ConfigError::Invalid("MYOS_LOG_FORMAT")),
        }
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("listen", &self.listen)
            .field("min_proto", &self.min_proto)
            .finish_non_exhaustive()
    }
}

/// Reads variables (the process environment, or a map in tests).
pub trait Source {
    /// Value of `name`, if set and not empty.
    fn get(&self, name: &str) -> Option<String>;
}

/// The process environment.
#[derive(Debug, Clone, Copy, Default)]
pub struct Env;

impl Source for Env {
    fn get(&self, name: &str) -> Option<String> {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    }
}

impl<S: std::hash::BuildHasher> Source for std::collections::HashMap<&str, &str, S> {
    fn get(&self, name: &str) -> Option<String> {
        Self::get(self, name).map(|value| (*value).to_owned())
    }
}

fn list(source: &impl Source, name: &str) -> Vec<String> {
    source
        .get(name)
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn number<T: std::str::FromStr>(
    source: &impl Source,
    name: &'static str,
    default: T,
) -> Result<T, ConfigError> {
    source.get(name).map_or(Ok(default), |value| {
        value.trim().parse().map_err(|_| ConfigError::Invalid(name))
    })
}

impl Config {
    /// Read every setting from `source`.
    pub fn from_source(source: &impl Source) -> Result<Self, ConfigError> {
        let secret = source
            .get("MYOS_AUTH_SECRET")
            .ok_or(ConfigError::Missing("MYOS_AUTH_SECRET"))?;
        let auth_secret = STANDARD
            .decode(secret.trim())
            .ok()
            .filter(|bytes| bytes.len() >= 32)
            .ok_or(ConfigError::Invalid("MYOS_AUTH_SECRET"))?;
        let google_client = match (
            source.get("MYOS_GOOGLE_WEB_CLIENT_ID"),
            source.get("MYOS_GOOGLE_CLIENT_SECRET"),
        ) {
            (Some(client_id), Some(client_secret)) => Some(GoogleClient {
                client_id,
                client_secret,
            }),
            (None, None) => None,
            _ => return Err(ConfigError::Invalid("MYOS_GOOGLE_CLIENT_SECRET")),
        };
        let apple_client = match source.get("MYOS_APPLE_KEY_FILE") {
            None => None,
            Some(path) => {
                let pem = std::fs::read_to_string(&path).map_err(|source| ConfigError::File {
                    name: "MYOS_APPLE_KEY_FILE",
                    source,
                })?;
                let der = pem_body(&pem).ok_or(ConfigError::Invalid("MYOS_APPLE_KEY_FILE"))?;
                Some(
                    AppleClient::new(
                        source
                            .get("MYOS_APPLE_SERVICES_ID")
                            .ok_or(ConfigError::Missing("MYOS_APPLE_SERVICES_ID"))?,
                        source
                            .get("MYOS_APPLE_TEAM_ID")
                            .ok_or(ConfigError::Missing("MYOS_APPLE_TEAM_ID"))?,
                        source
                            .get("MYOS_APPLE_KEY_ID")
                            .ok_or(ConfigError::Missing("MYOS_APPLE_KEY_ID"))?,
                        &der,
                    )
                    .map_err(|_| ConfigError::Invalid("MYOS_APPLE_KEY_FILE"))?,
                )
            }
        };
        let smtp = match (source.get("MYOS_SMTP_URL"), source.get("MYOS_MAIL_FROM")) {
            (Some(url), Some(from)) => Some((url, from)),
            (None, None) => None,
            _ => return Err(ConfigError::Invalid("MYOS_MAIL_FROM")),
        };
        let defaults = OrgDefaults::default();
        let site = SiteAssociation::new(
            &source
                .get("MYOS_APP_ID")
                .unwrap_or_else(|| DEFAULT_APP_ID.to_owned()),
            source.get("MYOS_APPLE_TEAM_ID").as_deref(),
            &list(source, "MYOS_ANDROID_CERT_SHA256"),
        )
        .map_err(|error| match error {
            crate::http::SiteError::TeamId(_) => ConfigError::Invalid("MYOS_APPLE_TEAM_ID"),
            crate::http::SiteError::Fingerprint(_) => {
                ConfigError::Invalid("MYOS_ANDROID_CERT_SHA256")
            }
            crate::http::SiteError::AppId(_) => ConfigError::Invalid("MYOS_APP_ID"),
        })?;
        Ok(Self {
            push: push(source)?,
            public_url: public_url(source)?,
            strava: strava(source)?,
            database_url: source
                .get("MYOS_DATABASE_URL")
                .ok_or(ConfigError::Missing("MYOS_DATABASE_URL"))?,
            migrate_url: source.get("MYOS_MIGRATE_URL"),
            database_ca: source.get("MYOS_DATABASE_CA").map(PathBuf::from),
            listen: source
                .get("MYOS_LISTEN")
                .unwrap_or_else(|| "127.0.0.1:8080".to_owned()),
            min_proto: number(source, "MYOS_MIN_PROTO", 1)?,
            auth_secret,
            google_audiences: list(source, "MYOS_GOOGLE_CLIENT_IDS"),
            apple_audiences: list(source, "MYOS_APPLE_CLIENT_IDS"),
            google_client,
            apple_client,
            smtp,
            trusted_proxies: trusted_proxies(source)?,
            org_defaults: OrgDefaults {
                seats: number(source, "MYOS_ORG_SEATS", defaults.seats)?,
                clients: number(source, "MYOS_ORG_CLIENTS", defaults.clients)?,
            },
            tombstone_days: number(source, "MYOS_TOMBSTONE_DAYS", 400)?,
            db_pool: db_pool(source)?,
            quota: quota(source)?,
            shutdown_grace_s: number(source, "MYOS_SHUTDOWN_GRACE_S", 25)?,
            job_interval_s: number(source, "MYOS_JOB_INTERVAL_S", 600)?,
            site,
        })
    }
}

/// Proxy ranges (`10.42.0.0/16`, single addresses) whose
/// `X-Forwarded-For` entries are believed.
fn trusted_proxies(source: &impl Source) -> Result<crate::limit::TrustedProxies, ConfigError> {
    Ok(list(source, "MYOS_TRUSTED_PROXIES")
        .iter()
        .map(|range| range.parse())
        .collect::<Result<Vec<crate::limit::Cidr>, _>>()
        .map_err(|_| ConfigError::Invalid("MYOS_TRUSTED_PROXIES"))?
        .into())
}

/// The per-account storage quota.
fn quota(source: &impl Source) -> Result<crate::db::Quota, ConfigError> {
    let defaults = crate::db::Quota::default();
    let rows = number(source, "MYOS_QUOTA_ROWS", defaults.rows)?;
    let bytes = number(source, "MYOS_QUOTA_BYTES", defaults.bytes)?;
    if rows <= 0 {
        return Err(ConfigError::Invalid("MYOS_QUOTA_ROWS"));
    }
    if bytes <= 0 {
        return Err(ConfigError::Invalid("MYOS_QUOTA_BYTES"));
    }
    Ok(crate::db::Quota { rows, bytes })
}

/// Connections of the runtime pool, at least one.
fn db_pool(source: &impl Source) -> Result<usize, ConfigError> {
    match number(source, "MYOS_DB_POOL", 16_usize)? {
        0 => Err(ConfigError::Invalid("MYOS_DB_POOL")),
        connections => Ok(connections),
    }
}

/// The push settings: none, or the VAPID key file and the contact. The key
/// is checked here so a bad one stops the start.
fn push(source: &impl Source) -> Result<Option<crate::push::PushSettings>, ConfigError> {
    const KEY: &str = "MYOS_PUSH_VAPID_KEY_FILE";
    const CONTACT: &str = "MYOS_PUSH_CONTACT";
    match (source.get(KEY), source.get(CONTACT)) {
        (None, None) => Ok(None),
        (Some(path), Some(contact)) => {
            let vapid_key_pem = std::fs::read_to_string(&path)
                .map_err(|source| ConfigError::File { name: KEY, source })?;
            istmo_push_sender::VapidKey::from_pkcs8_pem(&vapid_key_pem)
                .map_err(|_| ConfigError::Invalid(KEY))?;
            if !(contact.starts_with("mailto:") || contact.starts_with("https://")) {
                return Err(ConfigError::Invalid(CONTACT));
            }
            Ok(Some(crate::push::PushSettings {
                vapid_key_pem,
                contact,
            }))
        }
        (None, Some(_)) => Err(ConfigError::Missing(KEY)),
        (Some(_), None) => Err(ConfigError::Missing(CONTACT)),
    }
}

/// The public base, `https` only.
fn public_url(source: &impl Source) -> Result<Option<String>, ConfigError> {
    let url = source
        .get("MYOS_PUBLIC_URL")
        .map(|url| url.trim_end_matches('/').to_owned());
    if url
        .as_deref()
        .is_some_and(|url| !url.starts_with("https://"))
    {
        return Err(ConfigError::Invalid("MYOS_PUBLIC_URL"));
    }
    Ok(url)
}

/// The Strava settings: none, or every required one.
fn strava(source: &impl Source) -> Result<Option<crate::strava::StravaConfig>, ConfigError> {
    let (Some(client_id), Some(client_secret), Some(verify_token), Some(key)) = (
        source.get("MYOS_STRAVA_CLIENT_ID"),
        source.get("MYOS_STRAVA_CLIENT_SECRET"),
        source.get("MYOS_STRAVA_VERIFY_TOKEN"),
        source.get("MYOS_STRAVA_TOKEN_KEY"),
    ) else {
        let any = [
            "MYOS_STRAVA_CLIENT_ID",
            "MYOS_STRAVA_CLIENT_SECRET",
            "MYOS_STRAVA_VERIFY_TOKEN",
            "MYOS_STRAVA_TOKEN_KEY",
        ]
        .into_iter()
        .find(|name| source.get(name).is_some());
        return match any {
            Some(_) => Err(ConfigError::Missing("MYOS_STRAVA_* (all four)")),
            None => Ok(None),
        };
    };
    let token_key: [u8; 32] = STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(ConfigError::Invalid("MYOS_STRAVA_TOKEN_KEY"))?;
    if verify_token.len() < 16 {
        return Err(ConfigError::Invalid("MYOS_STRAVA_VERIFY_TOKEN"));
    }
    let webhook_secret = source
        .get("MYOS_STRAVA_WEBHOOK_SECRET")
        .filter(|secret| {
            secret.len() >= 24
                && secret
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .ok_or(ConfigError::Invalid("MYOS_STRAVA_WEBHOOK_SECRET"))?;
    let subscription_id = source
        .get("MYOS_STRAVA_SUBSCRIPTION_ID")
        .map(|id| id.trim().parse())
        .transpose()
        .map_err(|_| ConfigError::Invalid("MYOS_STRAVA_SUBSCRIPTION_ID"))?;
    let base = source
        .get("MYOS_STRAVA_BASE")
        .unwrap_or_else(|| "https://www.strava.com".to_owned());
    let loopback = base.starts_with("http://127.0.0.1") || base.starts_with("http://[::1]");
    if !(base.starts_with("https://") || loopback) {
        return Err(ConfigError::Invalid("MYOS_STRAVA_BASE"));
    }
    Ok(Some(crate::strava::StravaConfig {
        client_id,
        client_secret,
        verify_token,
        webhook_secret,
        subscription_id,
        token_key,
        base,
    }))
}

/// The DER bytes of a PEM file's single block.
fn pem_body(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----") && !line.is_empty())
        .collect();
    STANDARD.decode(body).ok()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn reads_lists_defaults_and_refuses_weak_secrets() {
        let secret = STANDARD.encode([3_u8; 32]);
        let source = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "host=/run/postgresql dbname=myos"),
            ("MYOS_GOOGLE_CLIENT_IDS", "a.apps.googleusercontent.com, b"),
            ("MYOS_TRUSTED_PROXIES", "10.0.0.1, 10.42.0.0/16"),
        ]);
        let config = Config::from_source(&source).expect("valid");
        assert_eq!(
            config.google_audiences,
            ["a.apps.googleusercontent.com", "b"]
        );
        assert_eq!(config.tombstone_days, 400);
        assert_eq!(config.listen, "127.0.0.1:8080");
        assert!(config.smtp.is_none());
        assert_eq!(config.db_pool, 16);
        assert_eq!(config.quota, crate::db::Quota::default());
        assert_eq!(config.shutdown_grace_s, 25);
        let proxy = "10.42.3.4".parse().expect("address");
        assert_eq!(
            config
                .trusted_proxies
                .client_address(proxy, ["203.0.113.9"]),
            "203.0.113.9".parse::<std::net::IpAddr>().expect("address")
        );
        assert_eq!(
            LogFormat::from_source(&source).expect("format"),
            LogFormat::Text
        );
        let json = HashMap::from([("MYOS_LOG_FORMAT", "json")]);
        assert_eq!(
            LogFormat::from_source(&json).expect("format"),
            LogFormat::Json
        );
        let bad = HashMap::from([("MYOS_LOG_FORMAT", "xml")]);
        assert!(LogFormat::from_source(&bad).is_err());
        let zero_pool = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "x"),
            ("MYOS_DB_POOL", "0"),
        ]);
        assert!(Config::from_source(&zero_pool).is_err());
        let bad_proxy = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "x"),
            ("MYOS_TRUSTED_PROXIES", "10.0.0.0/40"),
        ]);
        assert!(Config::from_source(&bad_proxy).is_err());
        let weak = HashMap::from([("MYOS_AUTH_SECRET", "c2hvcnQ="), ("MYOS_DATABASE_URL", "x")]);
        assert!(matches!(
            Config::from_source(&weak),
            Err(ConfigError::Invalid("MYOS_AUTH_SECRET"))
        ));
        let half_smtp = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "x"),
            ("MYOS_SMTP_URL", "smtps://h"),
        ]);
        assert!(Config::from_source(&half_smtp).is_err());
        assert!(config.push.is_none());
        let half_push = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "x"),
            ("MYOS_PUSH_CONTACT", "mailto:ops@example.com"),
        ]);
        assert!(matches!(
            Config::from_source(&half_push),
            Err(ConfigError::Missing("MYOS_PUSH_VAPID_KEY_FILE"))
        ));
    }

    #[test]
    fn push_reads_a_vapid_key_file() {
        let secret = STANDARD.encode([3_u8; 32]);
        let generated = istmo_push_sender::VapidKey::generate().expect("key");
        let path = std::env::temp_dir().join(format!("myos-vapid-{}.pem", std::process::id()));
        std::fs::write(&path, &generated.pkcs8_pem).expect("write");
        let path_text = path.to_string_lossy().into_owned();
        let source = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "x"),
            ("MYOS_PUSH_VAPID_KEY_FILE", path_text.as_str()),
            ("MYOS_PUSH_CONTACT", "mailto:ops@example.com"),
        ]);
        let push = Config::from_source(&source)
            .expect("valid")
            .push
            .expect("push");
        assert_eq!(push.contact, "mailto:ops@example.com");
        let bad_contact = HashMap::from([
            ("MYOS_AUTH_SECRET", secret.as_str()),
            ("MYOS_DATABASE_URL", "x"),
            ("MYOS_PUSH_VAPID_KEY_FILE", path_text.as_str()),
            ("MYOS_PUSH_CONTACT", "ops@example.com"),
        ]);
        assert!(Config::from_source(&bad_contact).is_err());
        std::fs::remove_file(&path).expect("remove");
    }
}
