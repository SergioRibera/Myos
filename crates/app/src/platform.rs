//! What the app shell provides.
//!
//! Platform services behind traits, so the use cases run the same on every target and in tests. The shell implements
//! them with istmo plugins (secure storage, sign-in, notifications, health
//! data, data store) and its own database paths.

use std::sync::atomic::{AtomicI16, Ordering};

use jiff::Timestamp;
use jiff::civil::Date;
use myos_api::Secret;
use myos_api::auth::Provider;
use myos_core::reminder::ReminderKind;
use myos_core::session::SessionId;
use myos_store::Store;
use zeroize::Zeroizing;

use crate::error::PlatformError;

/// Secrets of the signed-in account (refresh token, account key, follow
/// tokens of received routines), in the platform credential store.
pub trait SecretStore: Send + Sync {
    /// The secret under `key`, if any.
    fn get(&self, key: &str) -> Result<Option<Zeroizing<String>>, PlatformError>;
    /// Store `value` under `key`, replacing what was there.
    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError>;
    /// Delete `key` (no error when absent).
    fn remove(&self, key: &str) -> Result<(), PlatformError>;
}

/// Small non-secret settings of this device (health import anchors, last
/// sync time, onboarding progress), in the platform's key-value store.
pub trait KeyValue: Send + Sync {
    /// The value under `key`, if any.
    fn get(&self, key: &str) -> Result<Option<String>, PlatformError>;
    /// Store `value` under `key`.
    fn set(&self, key: &str, value: &str) -> Result<(), PlatformError>;
    /// Delete `key` (no error when absent).
    fn remove(&self, key: &str) -> Result<(), PlatformError>;
}

/// A way to sign in the shell offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignInMethod {
    /// Native Google sign-in (`istmo-google-sign-in`): yields an ID token.
    Google,
    /// Native Sign in with Apple (Apple platforms): yields an ID token.
    Apple,
    /// Google in the system browser (`istmo-web-auth`, desktop): yields an
    /// authorization code.
    GoogleBrowser,
    /// Apple in the system browser (`istmo-web-auth`, Android and desktop):
    /// yields an authorization code.
    AppleBrowser,
}

impl SignInMethod {
    /// The identity provider behind the method.
    #[must_use]
    pub const fn provider(self) -> Provider {
        match self {
            Self::Google | Self::GoogleBrowser => Provider::Google,
            Self::Apple | Self::AppleBrowser => Provider::Apple,
        }
    }
}

/// What the provider must bind its token to.
#[derive(Debug, Clone)]
pub struct CredentialRequest {
    /// The method chosen.
    pub method: SignInMethod,
    /// The server's single-use nonce. Google and browser flows take it as
    /// is; native Sign in with Apple takes [`CredentialRequest::apple_nonce`].
    pub nonce: Secret,
    /// SHA-256 (hex) of the nonce, for native Sign in with Apple.
    pub apple_nonce: String,
}

/// What the provider returned.
#[derive(Debug, Clone)]
pub enum Credential {
    /// An `OpenID` Connect ID token obtained on the device.
    IdToken(Secret),
    /// A browser flow's callback, with the PKCE verifier and redirect URI
    /// it used.
    AuthorizationCode {
        /// The callback's code.
        code: Secret,
        /// The flow's PKCE verifier.
        verifier: Secret,
        /// The redirect URI the flow registered.
        redirect_uri: String,
    },
}

/// Why the provider gave no credential.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SignInError {
    /// The user closed the dialog.
    #[error("sign-in cancelled")]
    Cancelled,
    /// The method is not available on this device.
    #[error("sign-in method unavailable")]
    Unavailable,
    /// The provider failed (message for logs).
    #[error("sign-in failed: {0}")]
    Failed(String),
}

/// An authorization a third party asks the user for in the browser (an
/// OAuth authorization code flow whose code the server exchanges).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizeRequest {
    /// Which provider (its return link).
    pub provider: AuthorizeProvider,
    /// The authorization endpoint (web); a phone may use the provider's
    /// mobile endpoint, which hands over to its app.
    pub endpoint: String,
    /// The client id.
    pub client_id: String,
    /// Scopes asked for.
    pub scope: String,
}

/// A provider the browser flow returns from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorizeProvider {
    /// Strava: back through `<public host>/strava/callback` on phones, a
    /// loopback address on desktops.
    Strava,
}

/// What the browser returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationGrant {
    /// The authorization code.
    pub code: Secret,
    /// The redirect URI it was issued for.
    pub redirect_uri: String,
    /// Scopes granted (the return link's `scope`).
    pub scope: String,
}

/// Native sign-in. Blocking: the use cases call it on a worker thread.
pub trait SignInProvider: Send + Sync {
    /// The methods this device offers, in the order the UI lists them.
    fn methods(&self) -> Vec<SignInMethod>;
    /// Run `request.method` and return what it yields.
    fn credential(&self, request: &CredentialRequest) -> Result<Credential, SignInError>;
    /// Ask the user to authorize a third party in the browser.
    fn authorize(&self, _request: &AuthorizeRequest) -> Result<AuthorizationGrant, SignInError> {
        Err(SignInError::Unavailable)
    }
}

/// The user database and its lifecycle, which the shell owns (paths, keys,
/// backup exclusion).
pub trait StoreOpener: Send + Sync {
    /// A second connection to the open database, for background sync.
    fn open_secondary(&self) -> Result<Store, myos_store::Error>;
    /// Erase `store` (files and key) and open a fresh, empty database: sign
    /// out with local erase, and the account deleted on the server.
    fn reset(&self, store: Store) -> Result<Store, myos_store::Error>;
    /// Attach the reference files (catalog) to another connection: the
    /// sync connection (it rebuilds derived caches for the published
    /// summary) and the in-memory copy of a client's shared data the
    /// professional panel reads. Without it volume cannot be mapped to
    /// muscles.
    fn attach_references(&self, store: &mut Store) -> Result<(), myos_store::Error>;
    /// Open the main database again after it could not be opened at start
    /// (a secret store that was locked or unreachable), with its reference
    /// files attached. Openers that cannot retry keep the default.
    fn open_primary(&self) -> Result<Store, myos_store::Error> {
        Err(myos_store::Error::NotFound("database"))
    }
}

/// The device clock and the user's time zone.
pub trait Clock: Send + Sync {
    /// Now.
    fn now(&self) -> Timestamp;
    /// Offset of the user's clock from UTC, minutes.
    fn offset_min(&self) -> i16;
    /// Today on the user's clock.
    fn today(&self) -> Date {
        let offset = jiff::tz::Offset::from_seconds(i32::from(self.offset_min()) * 60)
            .unwrap_or(jiff::tz::Offset::UTC);
        offset.to_datetime(self.now()).date()
    }
    /// Now in Unix milliseconds.
    fn now_ms(&self) -> i64 {
        self.now().as_millisecond()
    }
}

/// The system clock with the offset the shell reads from the platform
/// (istmo system info) and updates when the zone changes.
#[derive(Debug, Default)]
pub struct SystemClock {
    offset_min: AtomicI16,
}

impl SystemClock {
    /// A clock at `offset_min` minutes from UTC.
    #[must_use]
    pub const fn with_offset(offset_min: i16) -> Self {
        Self {
            offset_min: AtomicI16::new(offset_min),
        }
    }

    /// The user's zone changed.
    pub fn set_offset(&self, offset_min: i16) {
        self.offset_min.store(offset_min, Ordering::Relaxed);
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn offset_min(&self) -> i16 {
        self.offset_min.load(Ordering::Relaxed)
    }
}

/// A job for a worker.
pub type Job = Box<dyn FnOnce() + Send + 'static>;

/// Runs blocking work (network calls, imports) off the UI thread.
pub trait Executor: Send + Sync {
    /// Run `job`; `name` names the thread for diagnostics.
    fn spawn(&self, name: &'static str, job: Job);
}

/// A named thread per job.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadExecutor;

impl Executor for ThreadExecutor {
    fn spawn(&self, name: &'static str, job: Job) {
        // The job is lost with the thread; its state stays as it was and the
        // UI can retry.
        if let Err(err) = std::thread::Builder::new().name(name.into()).spawn(job) {
            log::warn!("cannot start thread {name}: {err}");
        }
    }
}

/// Runs every job at once on the caller's thread: tests and command-line
/// tools.
#[derive(Debug, Default, Clone, Copy)]
pub struct InlineExecutor;

impl Executor for InlineExecutor {
    fn spawn(&self, _name: &'static str, job: Job) {
        job();
    }
}

/// A scheduled local notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// Stable id: scheduling it again replaces it.
    pub id: String,
    /// What it is about; the shell picks the translated text by it.
    pub topic: Topic,
    /// When it fires.
    pub at: Timestamp,
}

/// What a local notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    /// A reminder the user set.
    Reminder(ReminderKind),
    /// Monday morning: the week's suggestions are there to look at.
    WeeklySuggestions,
    /// Sunday evening: the week's summary is there to look at.
    WeeklySummary,
    /// A finished session nobody said how it felt.
    SessionFeeling {
        /// The session.
        session: SessionId,
        /// Its training day.
        day: Date,
    },
}

impl Topic {
    /// Where tapping the notification leads; `None` just opens the app.
    #[must_use]
    pub const fn destination(self) -> Option<LocalDestination> {
        match self {
            Self::Reminder(ReminderKind::CheckIn) => Some(LocalDestination::CheckIn),
            Self::SessionFeeling { session, day } => {
                Some(LocalDestination::Summary { session, day })
            }
            Self::Reminder(
                ReminderKind::Workout
                | ReminderKind::Meals
                | ReminderKind::WeighIn
                | ReminderKind::PeriodSoon,
            )
            | Self::WeeklySuggestions
            | Self::WeeklySummary => None,
        }
    }
}

/// Where a tapped local notification leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalDestination {
    /// Today's check-in.
    CheckIn,
    /// The summary of a session, where it asks how it felt.
    Summary {
        /// The session.
        session: SessionId,
        /// Its training day.
        day: Date,
    },
}

impl LocalDestination {
    /// The link the notification opens.
    #[must_use]
    pub fn url(self) -> String {
        match self {
            Self::CheckIn => "myos://open/check-in".to_owned(),
            Self::Summary { session, day } => {
                format!("myos://open/summary/{}/{day}", session.uuid())
            }
        }
    }

    /// The destination of `url` (written by [`Self::url`]); `None` for
    /// anything else.
    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.trim().strip_prefix("myos://open/")?;
        if rest == "check-in" {
            return Some(Self::CheckIn);
        }
        let (session, day) = rest.strip_prefix("summary/")?.split_once('/')?;
        Some(Self::Summary {
            session: uuid::Uuid::parse_str(session).ok()?.into(),
            day: day.parse().ok()?,
        })
    }
}

/// Whether the app may notify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationPermission {
    /// Allowed.
    Granted,
    /// Not asked yet.
    NotDetermined,
    /// Refused.
    Denied,
    /// The platform has no notifications.
    Unsupported,
}

/// Local notifications (istmo notifications).
pub trait Notifier: Send + Sync {
    /// Current permission.
    fn permission(&self) -> NotificationPermission;
    /// Ask for the permission.
    fn request_permission(&self) -> NotificationPermission;
    /// Schedule `notification`, replacing one with the same id.
    fn schedule(&self, notification: &Notification) -> Result<(), PlatformError>;
    /// Cancel every notification whose id starts with `prefix`.
    fn cancel_prefixed(&self, prefix: &str) -> Result<(), PlatformError>;
    /// Take back the notification `id`, scheduled or already shown.
    fn cancel(&self, id: &str) -> Result<(), PlatformError>;
}

/// What the device holds after registering for remote push: where the
/// server posts and the keys it encrypts to. The endpoint is a bearer
/// capability: it goes to the app's server only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushRegistration {
    /// The push service.
    pub provider: myos_api::push::PushProvider,
    /// Endpoint URL.
    pub endpoint: Secret,
    /// The device's P-256 public key (base64url).
    pub p256dh: String,
    /// The device's authentication secret (base64url).
    pub auth: String,
}

/// Whether this device can receive remote push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushAvailability {
    /// A push service is there.
    Available,
    /// Android without a UnifiedPush distributor app.
    NoDistributor,
    /// No push service on this platform or build (desktop: the app reads
    /// the server while it runs).
    Unsupported,
}

/// Why registering for remote push failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PushRegisterError {
    /// No distributor is installed.
    #[error("no push distributor installed")]
    NoDistributor,
    /// No push service here.
    #[error("push unsupported here")]
    Unsupported,
    /// The distributor needs the user to act (pick one, sign in).
    #[error("the push distributor needs the user")]
    ActionRequired,
    /// The provider failed (message for logs).
    #[error("push registration failed: {0}")]
    Failed(String),
}

/// A UnifiedPush distributor to suggest when none is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Distributor {
    /// Display name.
    pub name: String,
    /// Its F-Droid page.
    pub f_droid: String,
    /// Its Google Play page, when published there.
    pub google_play: Option<String>,
}

/// Remote push (istmo notifications, UnifiedPush). Blocking: the use cases
/// call it on a worker thread.
pub trait PushService: Send + Sync {
    /// Whether a push service is there.
    fn availability(&self) -> PushAvailability;
    /// Register (or return the current registration) with the server's
    /// VAPID public key.
    fn register(&self, vapid_key: &str) -> Result<PushRegistration, PushRegisterError>;
    /// Distributors to suggest when none is installed.
    fn distributors(&self) -> Vec<Distributor>;
}

/// A device without remote push.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPush;

impl PushService for NoPush {
    fn availability(&self) -> PushAvailability {
        PushAvailability::Unsupported
    }

    fn register(&self, _vapid_key: &str) -> Result<PushRegistration, PushRegisterError> {
        Err(PushRegisterError::Unsupported)
    }

    fn distributors(&self) -> Vec<Distributor> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_links_of_the_app_are_local_destinations() {
        assert_eq!(
            LocalDestination::parse(&LocalDestination::CheckIn.url()),
            Some(LocalDestination::CheckIn)
        );
        for other in [
            "https://open/check-in",
            "myos://open/other",
            "myos://open/summary/not-an-id/2027-03-03",
            "myos://open/summary/00000000-0000-0000-0000-000000000007/someday",
        ] {
            assert_eq!(LocalDestination::parse(other), None, "{other}");
        }
    }
}
