//! Sign-in, tokens, sessions and linked identities.
//!
//! Sign-in takes an `OpenID` Connect ID token (Sign in with Apple, Google)
//! obtained on the device, or an authorization code from a browser flow
//! (RFC 8252, with PKCE) the server exchanges, or a one-time code mailed to
//! an address. Either way the ID token must carry a nonce the server issued
//! ([`NonceResponse`]): Google gets it as is, Apple as its SHA-256 (hex),
//! both are accepted. The server answers with its own short-lived access
//! token and a refresh token that rotates on every use.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::account::AccountInfo;
use crate::common::{ErrorCode, Secret, check, valid_text};

/// Longest accepted ID token, authorization code or refresh token.
pub const TOKEN_MAX: usize = 8 * 1024;
/// Longest e-mail address.
pub const EMAIL_MAX: usize = 254;
/// Longest device name.
pub const DEVICE_NAME_MAX: usize = 64;
/// Characters of a mailed one-time code (Crockford base 32, 40 bits),
/// shown as two groups of four (`K7QM-2XPA`).
pub const CODE_LEN: usize = 8;
/// How long a re-check of the session's owner counts for the actions that
/// need one (linking or removing identities, asking for deletion).
pub const REAUTH_TTL_S: u32 = 10 * 60;

/// An `OpenID` Connect provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    /// Sign in with Apple.
    Apple,
    /// Google.
    Google,
}

/// How an account proves who it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityKind {
    /// Sign in with Apple.
    Apple,
    /// Google.
    Google,
    /// A one-time code mailed to an address (the server keeps only a
    /// keyed hash of the address).
    Email,
}

impl IdentityKind {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Apple => 1,
            Self::Google => 2,
            Self::Email => 3,
        }
    }

    /// Kind of `code`.
    #[must_use]
    pub const fn from_code(code: i16) -> Option<Self> {
        match code {
            1 => Some(Self::Apple),
            2 => Some(Self::Google),
            3 => Some(Self::Email),
            _ => None,
        }
    }
}

impl From<Provider> for IdentityKind {
    fn from(provider: Provider) -> Self {
        match provider {
            Provider::Apple => Self::Apple,
            Provider::Google => Self::Google,
        }
    }
}

/// Platform of a signed-in device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    /// Android.
    Android,
    /// iOS / iPadOS.
    Ios,
    /// macOS.
    Macos,
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// Anything else.
    Other,
}

impl Platform {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Android => 1,
            Self::Ios => 2,
            Self::Macos => 3,
            Self::Windows => 4,
            Self::Linux => 5,
            Self::Other => 6,
        }
    }

    /// Platform of `code` (unknown codes read as [`Platform::Other`]).
    #[must_use]
    pub const fn from_code(code: i16) -> Self {
        match code {
            1 => Self::Android,
            2 => Self::Ios,
            3 => Self::Macos,
            4 => Self::Windows,
            5 => Self::Linux,
            _ => Self::Other,
        }
    }
}

/// The device a session belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// The device's sync id (`sync_state.device_id`).
    pub device_id: Uuid,
    /// Name the user gives the device, shown in the session list.
    pub name: Option<String>,
    /// Platform.
    pub platform: Platform,
}

impl DeviceInfo {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            self.name
                .as_deref()
                .is_none_or(|name| valid_text(name, DEVICE_NAME_MAX)),
        )
    }
}

/// `POST /v1/auth/nonce` answer: a single-use nonce for the next sign-in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NonceResponse {
    /// Pass it to the provider (Apple: its SHA-256 in hex).
    pub nonce: Secret,
    /// Seconds it stays valid.
    pub expires_in_s: u32,
}

/// `POST /v1/auth/oidc`: sign in with an ID token obtained on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdTokenSignIn {
    /// Who issued the token.
    pub provider: Provider,
    /// The signed ID token.
    pub id_token: Secret,
    /// The nonce from [`NonceResponse`] (as issued, not hashed).
    pub nonce: Secret,
    /// The signing-in device.
    pub device: DeviceInfo,
}

impl IdTokenSignIn {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(token_ok(&self.id_token) && token_ok(&self.nonce))?;
        self.device.validate()
    }
}

/// `POST /v1/auth/oidc/code`: sign in with an authorization code from a
/// browser flow (e.g. `istmo-web-auth`); the server exchanges it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSignIn {
    /// Who issued the code.
    pub provider: Provider,
    /// The authorization code.
    pub code: Secret,
    /// The PKCE verifier of the flow.
    pub code_verifier: Secret,
    /// The redirect URI the flow used.
    pub redirect_uri: String,
    /// The nonce from [`NonceResponse`] put in the authorization URL.
    pub nonce: Secret,
    /// The signing-in device.
    pub device: DeviceInfo,
}

impl CodeSignIn {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            token_ok(&self.code)
                && token_ok(&self.code_verifier)
                && token_ok(&self.nonce)
                && (1..=2048).contains(&self.redirect_uri.len()),
        )?;
        self.device.validate()
    }
}

/// A mailed one-time code as typed: case, blanks and dashes do not
/// matter, O reads as 0, I and L as 1 (the same reading as invitation
/// codes, [`crate::links::InviteCode`]).
#[derive(Clone, PartialEq, Eq)]
pub struct EmailCode(crate::links::InviteCode);

impl EmailCode {
    /// The code from eight random values (each taken modulo 32).
    #[must_use]
    pub fn from_random(bytes: [u8; CODE_LEN]) -> Self {
        Self(crate::links::InviteCode::from_random(bytes))
    }

    /// What was typed, as a code; `None` when it cannot be one.
    #[must_use]
    pub fn parse(typed: &str) -> Option<Self> {
        crate::links::InviteCode::parse(typed).map(Self)
    }

    /// The normalised code (what the server keys).
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// As shown to people: two groups of four.
    #[must_use]
    pub fn display(&self) -> String {
        self.0.display()
    }
}

impl std::fmt::Debug for EmailCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EmailCode(..)")
    }
}

/// `POST /v1/auth/email/start`: mail a one-time code. Always answers
/// `202` with an [`EmailStarted`], so the answer does not tell whether an
/// account exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailStart {
    /// The address.
    pub email: Secret,
    /// BCP 47 language of the mail (`es`, `en`); English by default.
    pub locale: Option<String>,
}

/// `POST /v1/auth/email/start` answer: the attempt the mailed code belongs
/// to.
///
/// Keep it until the code is typed and send it back with the code
/// ([`EmailVerify::attempt`], [`LinkEmail::attempt`],
/// [`ReauthEmail::attempt`]): a code is only accepted together with the
/// attempt that asked for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailStarted {
    /// Single-use secret of this attempt.
    pub attempt: Secret,
    /// Seconds the code stays valid.
    pub expires_in_s: u32,
}

/// `POST /v1/auth/email/verify`: sign in with the mailed code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailVerify {
    /// The address the code went to.
    pub email: Secret,
    /// The code.
    pub code: Secret,
    /// The signing-in device.
    pub device: DeviceInfo,
    /// The attempt from [`EmailStarted`]; required (a missing one answers
    /// [`ErrorCode::InvalidCode`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<Secret>,
}

impl EmailVerify {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            code_ok(&self.code)
                && self.email.0.len() <= EMAIL_MAX
                && self.attempt.as_ref().is_none_or(token_ok),
        )?;
        self.device.validate()
    }
}

/// `POST /v1/auth/refresh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshRequest {
    /// The current refresh token (single use).
    pub refresh_token: Secret,
}

/// Tokens issued at sign-in and on refresh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenPair {
    /// Bearer token for every authenticated request.
    pub access_token: Secret,
    /// Seconds the access token stays valid.
    pub access_expires_in_s: u32,
    /// Exchange for a new pair before it expires; using an old one again
    /// ends the session.
    pub refresh_token: Secret,
    /// Seconds the refresh token stays valid.
    pub refresh_expires_in_s: u32,
    /// The session these tokens belong to.
    pub session_id: Uuid,
}

/// Sign-in answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedIn {
    /// Tokens of the new session.
    pub tokens: TokenPair,
    /// The account (and its key, for the natural-id rewrite).
    pub account: AccountInfo,
    /// Whether this sign-in created the account.
    pub created: bool,
}

/// A signed-in device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    /// Session id.
    pub id: Uuid,
    /// Device id.
    pub device_id: Uuid,
    /// Device name.
    pub device_name: Option<String>,
    /// Platform.
    pub platform: Platform,
    /// Signed in at.
    pub created_at_ms: i64,
    /// Last request (minute precision).
    pub last_seen_at_ms: i64,
    /// Whether it is the session making the request.
    pub current: bool,
}

/// An identity linked to the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityInfo {
    /// Identity id.
    pub id: Uuid,
    /// Kind.
    pub kind: IdentityKind,
    /// Linked at.
    pub created_at_ms: i64,
    /// Last sign-in with it.
    pub last_used_at_ms: i64,
}

/// `POST /v1/auth/identities/oidc`: link another provider account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkIdToken {
    /// Who issued the token.
    pub provider: Provider,
    /// The signed ID token.
    pub id_token: Secret,
    /// A fresh server nonce.
    pub nonce: Secret,
}

impl LinkIdToken {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(token_ok(&self.id_token) && token_ok(&self.nonce))
    }
}

/// `POST /v1/auth/identities/email`: link an address (after
/// `email/start`). Needs a recent sign-in or re-check of the session
/// ([`REAUTH_TTL_S`]), else [`ErrorCode::ReauthRequired`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkEmail {
    /// The address.
    pub email: Secret,
    /// The mailed code.
    pub code: Secret,
    /// The attempt from [`EmailStarted`]; required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<Secret>,
}

impl LinkEmail {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            code_ok(&self.code)
                && self.email.0.len() <= EMAIL_MAX
                && self.attempt.as_ref().is_none_or(token_ok),
        )
    }
}

/// `POST /v1/auth/reauth/oidc`: the session's owner proves again who they
/// are.
///
/// With a fresh ID token of an identity linked to the account (with a
/// fresh server nonce). Answers [`Reauthenticated`]; an identity of
/// another account (or none) answers [`ErrorCode::Forbidden`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReauthIdToken {
    /// Who issued the token.
    pub provider: Provider,
    /// The signed ID token.
    pub id_token: Secret,
    /// A fresh server nonce.
    pub nonce: Secret,
}

impl ReauthIdToken {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(token_ok(&self.id_token) && token_ok(&self.nonce))
    }
}

/// `POST /v1/auth/reauth/code`: the same with a browser flow's
/// authorization code (where no native provider exists: Apple on Android
/// and desktop).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReauthCode {
    /// Who issued the code.
    pub provider: Provider,
    /// The authorization code.
    pub code: Secret,
    /// The PKCE verifier of the flow.
    pub code_verifier: Secret,
    /// The redirect URI the flow used.
    pub redirect_uri: String,
    /// A fresh server nonce, put in the authorization URL.
    pub nonce: Secret,
}

impl ReauthCode {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(
            token_ok(&self.code)
                && token_ok(&self.code_verifier)
                && token_ok(&self.nonce)
                && (1..=2048).contains(&self.redirect_uri.len()),
        )
    }
}

/// `POST /v1/auth/reauth/email`: the same with a code mailed to an address
/// linked to the account (after `email/start`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReauthEmail {
    /// The address.
    pub email: Secret,
    /// The mailed code.
    pub code: Secret,
    /// The attempt from [`EmailStarted`].
    pub attempt: Secret,
}

impl ReauthEmail {
    /// Check the limits.
    pub fn validate(&self) -> Result<(), ErrorCode> {
        check(code_ok(&self.code) && self.email.0.len() <= EMAIL_MAX && token_ok(&self.attempt))
    }
}

/// Answer of a re-check: the actions that need one are open for this long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reauthenticated {
    /// Seconds the re-check counts for.
    pub valid_for_s: u32,
}

fn token_ok(token: &Secret) -> bool {
    (1..=TOKEN_MAX).contains(&token.0.len())
}

/// A code as typed: the server reads it with [`EmailCode::parse`]; here only
/// its size is bounded.
fn code_ok(code: &Secret) -> bool {
    (1..=32).contains(&code.0.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for kind in [
            IdentityKind::Apple,
            IdentityKind::Google,
            IdentityKind::Email,
        ] {
            assert_eq!(IdentityKind::from_code(kind.code()), Some(kind));
        }
        assert_eq!(Platform::from_code(Platform::Ios.code()), Platform::Ios);
        assert_eq!(Platform::from_code(99), Platform::Other);
    }

    #[test]
    fn limits() {
        let device = DeviceInfo {
            device_id: Uuid::nil(),
            name: Some("Pixel".into()),
            platform: Platform::Android,
        };
        let verify = |code: &str| EmailVerify {
            email: Secret("a@b.c".into()),
            code: Secret(code.into()),
            device: device.clone(),
            attempt: Some(Secret("attempt".into())),
        };
        assert!(verify("K7QM-2XPA").validate().is_ok());
        assert!(verify("").validate().is_err());
        assert!(verify(&"x".repeat(33)).validate().is_err());
        assert_eq!(
            EmailCode::parse("k7qm 2xpa").map(|code| code.as_str().to_owned()),
            Some("K7QM2XPA".to_owned())
        );
        assert!(EmailCode::parse("123456").is_none(), "too short");
        assert_eq!(
            EmailCode::from_random([31; CODE_LEN]).display(),
            "ZZZZ-ZZZZ"
        );
        let long = IdTokenSignIn {
            provider: Provider::Google,
            id_token: Secret("x".repeat(TOKEN_MAX + 1)),
            nonce: Secret("n".into()),
            device,
        };
        assert!(long.validate().is_err());
    }
}
