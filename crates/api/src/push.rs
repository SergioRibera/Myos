//! Remote push: what a signed-in device registers so the server can wake
//! it when the app is closed, and where a tapped notification leads.
//!
//! One target per session (`PUT /v1/push/target`): the provider, its
//! endpoint and encryption keys, the topics the user turned on and the
//! language of the texts. The server sends a neutral, lock-screen safe
//! text with a [`PushDestination`]; the app fetches the details when it
//! opens. Signing out, ending the session and deleting the account remove
//! the target.

use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::{ErrorCode, Secret, check};

/// Longest endpoint URL accepted.
pub const ENDPOINT_MAX: usize = 2048;

/// A push service the server sends through. Both speak Web Push (RFC
/// 8030 / 8291 / 8292): UnifiedPush through a distributor app on Android,
/// Web Push in a browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushProvider {
    /// A UnifiedPush distributor (ntfy, Sunup, ...).
    UnifiedPush,
    /// A browser's push service.
    WebPush,
}

impl PushProvider {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::UnifiedPush => 1,
            Self::WebPush => 2,
        }
    }

    /// From [`Self::code`].
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::UnifiedPush),
            2 => Some(Self::WebPush),
            _ => None,
        }
    }
}

/// What a notification is about, as the user turns it on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushTopic {
    /// Routines, plans, comments, reports and requests from professionals.
    Professionals,
    /// New alerts on a client's card (professionals).
    ClientAlerts,
}

impl PushTopic {
    /// Every topic.
    pub const ALL: [Self; 2] = [Self::Professionals, Self::ClientAlerts];

    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Professionals => 1,
            Self::ClientAlerts => 2,
        }
    }

    /// From [`Self::code`].
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Professionals),
            2 => Some(Self::ClientAlerts),
            _ => None,
        }
    }
}

/// Language of the notification texts (the interface languages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushLanguage {
    /// English.
    En,
    /// Spanish.
    Es,
}

impl PushLanguage {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::En => 1,
            Self::Es => 2,
        }
    }

    /// From [`Self::code`].
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::En),
            2 => Some(Self::Es),
            _ => None,
        }
    }

    /// From a BCP 47 tag (`es-419`); English for anything else.
    #[must_use]
    pub fn of_tag(tag: &str) -> Self {
        let primary = tag.split(['-', '_']).next().unwrap_or_default();
        if primary.eq_ignore_ascii_case("es") {
            Self::Es
        } else {
            Self::En
        }
    }
}

/// `GET /v1/push/config`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushConfig {
    /// The server sends push messages.
    pub available: bool,
    /// The server's VAPID public key (uncompressed P-256 point,
    /// base64url): the key distributors and browsers subscribe with.
    pub vapid_public_key: Option<String>,
}

/// `PUT /v1/push/target`: the push target of the calling session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterPush {
    /// Provider.
    pub provider: PushProvider,
    /// Endpoint URL: a bearer capability, never logged.
    pub endpoint: Secret,
    /// The device's P-256 public key (65 bytes, base64url).
    pub p256dh: String,
    /// The device's authentication secret (16 bytes, base64url).
    pub auth: String,
    /// Topics the user turned on.
    pub topics: Vec<PushTopic>,
    /// Language of the texts.
    pub language: PushLanguage,
}

/// Decode base64url with or without padding.
fn decode_url(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| URL_SAFE.decode(text))
        .ok()
}

impl RegisterPush {
    /// The decoded keys: a 65-byte uncompressed P-256 point and a 16-byte
    /// secret.
    pub fn keys(&self) -> Result<([u8; 65], [u8; 16]), ErrorCode> {
        let p256dh: [u8; 65] = decode_url(&self.p256dh)
            .and_then(|bytes| bytes.try_into().ok())
            .filter(|key: &[u8; 65]| key[0] == 4)
            .ok_or(ErrorCode::InvalidRequest)?;
        let auth: [u8; 16] = decode_url(&self.auth)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(ErrorCode::InvalidRequest)?;
        Ok((p256dh, auth))
    }

    /// Check the limits: an `https` (or `http`) endpoint, valid keys, no
    /// topic twice.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        let endpoint = self.endpoint.expose();
        check(
            (1..=ENDPOINT_MAX).contains(&endpoint.len())
                && (endpoint.starts_with("https://") || endpoint.starts_with("http://"))
                && !endpoint.contains(char::is_whitespace),
        )?;
        self.keys()?;
        let mut topics = self.topics.clone();
        topics.sort_by_key(|topic| topic.code());
        topics.dedup();
        check(topics.len() == self.topics.len())
    }
}

/// A push target as the account export lists it (never the endpoint or
/// its keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushTargetInfo {
    /// The session it belongs to.
    pub session_id: Uuid,
    /// Provider.
    pub provider: PushProvider,
    /// Topics turned on.
    pub topics: Vec<PushTopic>,
    /// Language of the texts.
    pub language: PushLanguage,
    /// Registered at.
    pub created_at_ms: i64,
    /// Last registered again at.
    pub updated_at_ms: i64,
}

/// Where a tapped account security notice leads (an identity linked or
/// removed, deletion requested): the account's sign-in methods and sessions.
pub const SECURITY_URL: &str = "myos://open/account-security";

/// Where a tapped notification leads (`myos://open/...`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PushDestination {
    /// What professionals sent and asked for (A8).
    Professionals,
    /// One report received.
    Report(Uuid),
    /// A client's card in the professional panel.
    Client(Uuid),
    /// The account's pending deletion.
    AccountDeletion,
    /// The account's ways to sign in and devices (an identity linked or
    /// removed, deletion requested): [`SECURITY_URL`].
    AccountSecurity,
}

impl PushDestination {
    /// The link the notification opens.
    #[must_use]
    pub fn url(self) -> String {
        match self {
            Self::Professionals => "myos://open/professionals".to_owned(),
            Self::Report(id) => format!("myos://open/report/{id}"),
            Self::Client(id) => format!("myos://open/client/{id}"),
            Self::AccountDeletion => "myos://open/account-deletion".to_owned(),
            Self::AccountSecurity => SECURITY_URL.to_owned(),
        }
    }

    /// The destination of `url` (written by [`Self::url`]); `None` for
    /// anything else.
    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.trim().strip_prefix("myos://open/")?;
        let mut parts = rest.split('/');
        let kind = parts.next()?;
        let id = parts.next();
        if parts.next().is_some() {
            return None;
        }
        match (kind, id) {
            ("professionals", None) => Some(Self::Professionals),
            ("account-deletion", None) => Some(Self::AccountDeletion),
            ("account-security", None) => Some(Self::AccountSecurity),
            ("report", Some(id)) => Uuid::parse_str(id).ok().map(Self::Report),
            ("client", Some(id)) => Uuid::parse_str(id).ok().map(Self::Client),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register() -> RegisterPush {
        let mut point = [7_u8; 65];
        point[0] = 4;
        RegisterPush {
            provider: PushProvider::UnifiedPush,
            endpoint: Secret("https://ntfy.sh/upAbC123".to_owned()),
            p256dh: URL_SAFE_NO_PAD.encode(point),
            auth: URL_SAFE_NO_PAD.encode([1_u8; 16]),
            topics: vec![PushTopic::Professionals],
            language: PushLanguage::Es,
        }
    }

    #[test]
    fn registrations_are_checked() {
        assert_eq!(register().validate(), Ok(()));
        let mut bad = register();
        bad.endpoint = Secret("ftp://x".to_owned());
        assert!(bad.validate().is_err());
        let mut bad = register();
        bad.auth = URL_SAFE_NO_PAD.encode([1_u8; 15]);
        assert!(bad.validate().is_err());
        let mut bad = register();
        bad.p256dh = URL_SAFE_NO_PAD.encode([4_u8; 33]);
        assert!(bad.validate().is_err());
        let mut bad = register();
        bad.topics = vec![PushTopic::Professionals, PushTopic::Professionals];
        assert!(bad.validate().is_err());
        let mut bad = register();
        bad.endpoint = Secret(format!("https://x/{}", "a".repeat(ENDPOINT_MAX)));
        assert!(bad.validate().is_err());
    }

    #[test]
    fn destinations_round_trip() {
        let id = Uuid::from_u128(42);
        for destination in [
            PushDestination::Professionals,
            PushDestination::Report(id),
            PushDestination::Client(id),
            PushDestination::AccountDeletion,
            PushDestination::AccountSecurity,
        ] {
            assert_eq!(
                PushDestination::parse(&destination.url()),
                Some(destination)
            );
        }
        assert_eq!(
            PushDestination::parse(SECURITY_URL),
            Some(PushDestination::AccountSecurity)
        );
        assert_eq!(PushDestination::parse("myos://open/report/nope"), None);
        assert_eq!(PushDestination::parse("myos://r/abc"), None);
        assert_eq!(PushDestination::parse("myos://open/professionals/x"), None);
    }

    #[test]
    fn codes_are_stable() {
        for topic in PushTopic::ALL {
            assert_eq!(PushTopic::from_code(topic.code()), Some(topic));
        }
        assert_eq!(PushProvider::UnifiedPush.code(), 1);
        assert_eq!(PushProvider::WebPush.code(), 2);
        assert_eq!(PushLanguage::of_tag("es-419"), PushLanguage::Es);
        assert_eq!(PushLanguage::of_tag("pt-BR"), PushLanguage::En);
    }
}
