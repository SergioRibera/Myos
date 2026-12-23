//! Sign-in, tokens and the account's lifecycle on this device.
//!
//! - Sign-in: the server issues a nonce, the shell's [`SignInProvider`]
//!   returns an ID token or a browser flow's code bound to it, the server
//!   answers with tokens and the account. The mailed-code flow skips the
//!   provider.
//! - Tokens: the refresh token and the account key live in the
//!   [`SecretStore`]; the 15-minute access token only in memory. A refresh
//!   rotates the refresh token, which is stored before it is used again.
//! - An expired or stolen refresh token ends in
//!   [`AuthState::SignInRequired`] with local data intact; `410` means the
//!   account was deleted and the app erases its local data.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use myos_api::ErrorCode;
use myos_api::Secret;
use myos_api::account::AccountInfo;
use myos_api::auth::{CodeSignIn, DeviceInfo, EmailStart, EmailVerify, IdTokenSignIn, SignedIn};
use myos_sync_http::api::{ApiError, apple_nonce};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::platform::{
    Clock, Credential, CredentialRequest, SecretStore, SignInMethod, SignInProvider,
};

/// Credential-store entry of the signed-in account.
pub(crate) const ACCOUNT_SECRET: &str = "account";
/// Access tokens are renewed this long before they expire.
const ACCESS_MARGIN_MS: i64 = 30_000;

/// Where sign-in stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthState {
    /// No account on this device (the app works offline without one).
    SignedOut,
    /// A sign-in is running.
    SigningIn(SignInStep),
    /// A code was mailed to `email`; waiting for the user to type it.
    CodeSent {
        /// Where the code went (typed by the user, kept so the code screen
        /// survives the sheet closing).
        email: String,
    },
    /// Signed in.
    SignedIn(AccountView),
    /// The account signed in, but this device holds another account's
    /// data: the user chooses to erase it or to cancel.
    AccountMismatch {
        /// The account that signed in.
        user_id: Uuid,
    },
    /// The session ended (refresh token expired or revoked): sign in again;
    /// local data is kept.
    SignInRequired {
        /// The account that was signed in.
        user_id: Uuid,
    },
    /// The account was deleted on the server; local data was erased.
    AccountDeleted,
}

/// Progress of a running sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInStep {
    /// Asking the server for a nonce.
    Starting,
    /// The provider's dialog is open.
    WaitingForProvider(SignInMethod),
    /// The server is checking the token or code.
    Verifying,
}

/// The signed-in account, as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountView {
    /// Account id.
    pub user_id: Uuid,
    /// The account was created by this sign-in (onboarding continues).
    pub created: bool,
    /// A deletion is pending and purges the account then (Unix ms).
    pub deletion_due_at_ms: Option<i64>,
}

/// What the credential store keeps.
struct Stored {
    user: Uuid,
    session: Uuid,
    id_epoch: i32,
    refresh: Zeroizing<String>,
    key: Zeroizing<[u8; 32]>,
}

impl Stored {
    fn encode(&self) -> Zeroizing<String> {
        let mut text = Zeroizing::new(format!(
            "v1\n{}\n{}\n{}\n{}\n",
            self.user, self.session, self.id_epoch, *self.refresh
        ));
        for byte in self.key.iter() {
            let _infallible = write!(text, "{byte:02x}");
        }
        text
    }

    fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != "v1" {
            return None;
        }
        let user = lines.next()?.parse().ok()?;
        let session = lines.next()?.parse().ok()?;
        let id_epoch = lines.next()?.parse().ok()?;
        let refresh = Zeroizing::new(lines.next()?.to_owned());
        let key = parse_key(lines.next()?)?;
        Some(Self {
            user,
            session,
            id_epoch,
            refresh,
            key,
        })
    }
}

fn parse_key(text: &str) -> Option<Zeroizing<[u8; 32]>> {
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = Zeroizing::new([0_u8; 32]);
    for (slot, pair) in key.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
        *slot = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

/// The account a sign-in produced, for the database to attach.
#[derive(Clone)]
pub(crate) struct Attach {
    pub(crate) user: Uuid,
    pub(crate) key: Zeroizing<[u8; 32]>,
    pub(crate) origin: myos_store::AccountOrigin,
}

#[derive(Default)]
struct Tokens {
    stored: Option<Stored>,
    access: Option<(Zeroizing<String>, i64)>,
    /// The sign-in of this run created the account (its first attach
    /// keeps the device's settings as the account's).
    created: bool,
}

type DeletedHook = Box<dyn Fn() + Send + Sync>;

/// The account session.
pub struct Session<B> {
    api: Mutex<B>,
    tokens: Mutex<Tokens>,
    secrets: Arc<dyn SecretStore>,
    provider: Arc<dyn SignInProvider>,
    clock: Arc<dyn Clock>,
    device: DeviceInfo,
    state: Observable<AuthState>,
    on_deleted: OnceLock<DeletedHook>,
    /// The address last mailed a code and the attempt the code belongs to
    /// (sign-in or adding the address): the server takes the code only
    /// with it.
    mailed: Mutex<std::collections::HashMap<String, Secret>>,
}

impl<B> std::fmt::Debug for Session<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("state", &self.state.get())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const fn is_invalid_code(error: &AppError) -> bool {
    matches!(
        error,
        AppError::Api {
            source: ApiError::Server {
                code: Some(ErrorCode::InvalidCode),
                ..
            },
            ..
        }
    )
}

const fn is_rate_limited(error: &AppError) -> bool {
    matches!(
        error,
        AppError::Api {
            source: ApiError::Server {
                code: Some(ErrorCode::RateLimited),
                ..
            },
            ..
        }
    )
}

const fn is_status(error: &ApiError, status: u16) -> bool {
    matches!(error, ApiError::Server { status: found, .. } if *found == status)
}

impl<B: Backend> Session<B> {
    /// The session of this device, restored from the credential store (no
    /// network: the access token is fetched on the first call).
    pub fn restore(
        api: B,
        secrets: Arc<dyn SecretStore>,
        provider: Arc<dyn SignInProvider>,
        clock: Arc<dyn Clock>,
        device: DeviceInfo,
    ) -> Self {
        let stored = match secrets.get(ACCOUNT_SECRET) {
            Ok(text) => text.and_then(|text| Stored::decode(&text)),
            Err(err) => {
                log::warn!("cannot read the account: {err}");
                None
            }
        };
        let state = stored.as_ref().map_or(AuthState::SignedOut, |stored| {
            AuthState::SignedIn(AccountView {
                user_id: stored.user,
                created: false,
                deletion_due_at_ms: None,
            })
        });
        Self {
            api: Mutex::new(api),
            tokens: Mutex::new(Tokens {
                stored,
                access: None,
                created: false,
            }),
            secrets,
            provider,
            clock,
            device,
            state: Observable::new(state),
            on_deleted: OnceLock::new(),
            mailed: Mutex::default(),
        }
    }

    /// Sign-in state.
    #[must_use]
    pub fn state(&self) -> Observable<AuthState> {
        self.state.clone()
    }

    /// The methods the shell offers.
    #[must_use]
    pub fn methods(&self) -> Vec<SignInMethod> {
        self.provider.methods()
    }

    /// The signed-in account id.
    #[must_use]
    pub fn user(&self) -> Option<Uuid> {
        lock(&self.tokens).stored.as_ref().map(|stored| stored.user)
    }

    /// The account to attach to the database (user and key).
    pub(crate) fn attach(&self) -> Option<Attach> {
        let tokens = lock(&self.tokens);
        let origin = if tokens.created {
            myos_store::AccountOrigin::Created
        } else {
            myos_store::AccountOrigin::Existing
        };
        tokens.stored.as_ref().map(|stored| Attach {
            user: stored.user,
            key: stored.key.clone(),
            origin,
        })
    }

    /// Run `hook` when the server says the account was deleted.
    pub(crate) fn on_account_deleted(&self, hook: impl Fn() + Send + Sync + 'static) {
        if self.on_deleted.set(Box::new(hook)).is_err() {
            log::warn!("account-deleted hook installed twice");
        }
    }

    pub(crate) fn set_state(&self, state: AuthState) {
        self.state.set(state);
    }

    /// Sign in with a provider (blocking: the provider's dialog and two
    /// server calls).
    pub fn sign_in(&self, method: SignInMethod) -> Result<AccountView, AppError> {
        self.state.set(AuthState::SigningIn(SignInStep::Starting));
        let result = self.sign_in_inner(method);
        self.after_sign_in(result)
    }

    fn sign_in_inner(&self, method: SignInMethod) -> Result<SignedIn, AppError> {
        // The provider's dialog runs without holding the client.
        let nonce = lock(&self.api)
            .nonce()
            .map_err(|err| AppError::api("sign-in nonce", err))?
            .nonce;
        self.state
            .set(AuthState::SigningIn(SignInStep::WaitingForProvider(method)));
        let request = CredentialRequest {
            method,
            apple_nonce: apple_nonce(&nonce),
            nonce: nonce.clone(),
        };
        let credential = self
            .provider
            .credential(&request)
            .map_err(AppError::Provider)?;
        self.state.set(AuthState::SigningIn(SignInStep::Verifying));
        let provider = method.provider();
        let mut api = lock(&self.api);
        let signed = match credential {
            Credential::IdToken(id_token) => api.sign_in_id_token(&IdTokenSignIn {
                provider,
                id_token,
                nonce,
                device: self.device.clone(),
            }),
            Credential::AuthorizationCode {
                code,
                verifier,
                redirect_uri,
            } => api.sign_in_code(&CodeSignIn {
                provider,
                code,
                code_verifier: verifier,
                redirect_uri,
                nonce,
                device: self.device.clone(),
            }),
        };
        drop(api);
        signed.map_err(|err| AppError::api("sign in", err))
    }

    /// Mail a sign-in code to `email`.
    pub fn start_email(&self, email: &str, locale: Option<String>) -> Result<(), AppError> {
        let email = email.trim();
        if email.is_empty() || email.len() > myos_api::auth::EMAIL_MAX || !email.contains('@') {
            return Err(AppError::Invalid { field: "email" });
        }
        self.state.set(AuthState::SigningIn(SignInStep::Starting));
        let result = lock(&self.api).email_start_attempt(&EmailStart {
            email: Secret(email.to_owned()),
            locale,
        });
        match result {
            Ok(started) => {
                self.remember_attempt(email, started.attempt);
                self.state.set(AuthState::CodeSent {
                    email: email.to_owned(),
                });
                Ok(())
            }
            Err(err) => {
                self.restore_state();
                Err(AppError::api("mail sign-in code", err))
            }
        }
    }

    /// Keep the attempt a code mailed to `email` belongs to (one per
    /// address: a sign-in confirmation may be mailed while an address is
    /// being added).
    pub(crate) fn remember_attempt(&self, email: &str, attempt: Secret) {
        let mut mailed = lock(&self.mailed);
        // A handful at most: forget old ones rather than grow.
        if mailed.len() >= 8 {
            mailed.clear();
        }
        mailed.insert(email.trim().to_lowercase(), attempt);
    }

    /// The attempt of the last code mailed to `email`.
    pub(crate) fn attempt_for(&self, email: &str) -> Option<Secret> {
        lock(&self.mailed)
            .get(&email.trim().to_lowercase())
            .cloned()
    }

    /// Leave the code screen (another address, or no code came): back to
    /// where sign-in started.
    pub fn cancel_email(&self) {
        if matches!(self.state.get(), AuthState::CodeSent { .. }) {
            self.restore_state();
        }
    }

    /// Sign in with the mailed `code`.
    pub fn verify_email(&self, email: &str, code: &str) -> Result<AccountView, AppError> {
        let Some(code) = myos_api::auth::EmailCode::parse(code) else {
            return Err(AppError::Invalid { field: "code" });
        };
        let code = code.as_str();
        self.state.set(AuthState::SigningIn(SignInStep::Verifying));
        let result = lock(&self.api)
            .email_verify(&EmailVerify {
                email: Secret(email.trim().to_owned()),
                code: Secret(code.to_owned()),
                device: self.device.clone(),
                attempt: self.attempt_for(email),
            })
            .map_err(|err| AppError::api("verify sign-in code", err));
        match result {
            // A wrong code keeps the code screen; so does a code locked
            // after too many tries (a new one is sent from there).
            Err(error) if is_invalid_code(&error) || is_rate_limited(&error) => {
                self.state.set(AuthState::CodeSent {
                    email: email.trim().to_owned(),
                });
                Err(error)
            }
            other => self.after_sign_in(other),
        }
    }

    fn after_sign_in(&self, result: Result<SignedIn, AppError>) -> Result<AccountView, AppError> {
        match result.and_then(|signed| self.complete(&signed)) {
            Ok(view) => {
                self.state.set(AuthState::SignedIn(view.clone()));
                Ok(view)
            }
            Err(error) => {
                self.restore_state();
                Err(error)
            }
        }
    }

    /// Back to what the stored account says after a failed attempt.
    fn restore_state(&self) {
        let state = self
            .user()
            .map_or(AuthState::SignedOut, |user_id| AuthState::SignInRequired {
                user_id,
            });
        let keep = matches!(self.state.get(), AuthState::SignedIn(_));
        if !keep {
            self.state.set(state);
        }
    }

    /// Keep the tokens and the account of a sign-in.
    fn complete(&self, signed: &SignedIn) -> Result<AccountView, AppError> {
        let key: [u8; 32] = signed
            .account
            .account_key
            .0
            .as_slice()
            .try_into()
            .map_err(|_| AppError::Unreadable {
                what: "account key",
            })?;
        let stored = Stored {
            user: signed.account.user_id,
            session: signed.tokens.session_id,
            id_epoch: signed.account.id_epoch,
            refresh: Zeroizing::new(signed.tokens.refresh_token.expose().to_owned()),
            key: Zeroizing::new(key),
        };
        self.secrets.set(ACCOUNT_SECRET, &stored.encode())?;
        let expires = self.clock.now_ms() + i64::from(signed.tokens.access_expires_in_s) * 1000;
        let access = Zeroizing::new(signed.tokens.access_token.expose().to_owned());
        *lock(&self.tokens) = Tokens {
            stored: Some(stored),
            access: Some((access, expires)),
            created: signed.created,
        };
        Ok(AccountView {
            user_id: signed.account.user_id,
            created: signed.created,
            deletion_due_at_ms: signed.account.deletion_due_at_ms,
        })
    }

    /// A valid access token, refreshing (and rotating the refresh token)
    /// when needed.
    fn access(&self, api: &mut B, force: bool) -> Result<Secret, AppError> {
        let mut tokens = lock(&self.tokens);
        let now = self.clock.now_ms();
        if !force
            && let Some((token, expires)) = &tokens.access
            && *expires - ACCESS_MARGIN_MS > now
        {
            return Ok(Secret(token.as_str().to_owned()));
        }
        let refresh = match &tokens.stored {
            Some(stored) => Secret(stored.refresh.as_str().to_owned()),
            None => return Err(AppError::SignedOut),
        };
        match api.refresh(&refresh) {
            Ok(pair) => {
                if let Some(stored) = &mut tokens.stored {
                    stored.refresh = Zeroizing::new(pair.refresh_token.expose().to_owned());
                    stored.session = pair.session_id;
                    // Stored before anything uses it: the old one is spent.
                    self.secrets.set(ACCOUNT_SECRET, &stored.encode())?;
                }
                let expires = now + i64::from(pair.access_expires_in_s) * 1000;
                tokens.access = Some((
                    Zeroizing::new(pair.access_token.expose().to_owned()),
                    expires,
                ));
                Ok(pair.access_token)
            }
            Err(err) if is_status(&err, 410) => {
                drop(tokens);
                self.account_deleted();
                Err(AppError::AccountDeleted)
            }
            Err(err) if is_status(&err, 401) => {
                tokens.access = None;
                let user = tokens.stored.as_ref().map(|stored| stored.user);
                drop(tokens);
                if let Some(user_id) = user {
                    self.state.set(AuthState::SignInRequired { user_id });
                }
                Err(AppError::SignInRequired)
            }
            Err(err) => Err(AppError::api("refresh session", err)),
        }
    }

    /// Run an authenticated call, refreshing the access token once when the
    /// server refuses it.
    pub fn call<T>(
        &self,
        operation: &'static str,
        mut call: impl FnMut(&mut B) -> Result<T, ApiError>,
    ) -> Result<T, AppError> {
        let mut api = lock(&self.api);
        self.call_with(&mut api, operation, &mut call)
    }

    /// A call that needs no account (share previews).
    pub fn call_public<T>(
        &self,
        operation: &'static str,
        call: impl FnOnce(&mut B) -> Result<T, ApiError>,
    ) -> Result<T, AppError> {
        let mut api = lock(&self.api);
        call(&mut api).map_err(|err| AppError::api(operation, err))
    }

    /// [`Session::call`] on another client of the server (the sync thread's).
    pub fn call_with<T>(
        &self,
        api: &mut B,
        operation: &'static str,
        mut call: impl FnMut(&mut B) -> Result<T, ApiError>,
    ) -> Result<T, AppError> {
        let mut force = false;
        loop {
            let token = self.access(api, force)?;
            api.set_access_token(&token);
            match call(api) {
                Ok(value) => return Ok(value),
                Err(err) if is_status(&err, 401) && !force => force = true,
                Err(err) if is_status(&err, 410) => {
                    self.account_deleted();
                    return Err(AppError::AccountDeleted);
                }
                Err(err) => return Err(AppError::api(operation, err)),
            }
        }
    }

    /// Make sure `api` carries a fresh access token (`force` after a
    /// refusal).
    pub(crate) fn authorize(&self, api: &mut B, force: bool) -> Result<(), AppError> {
        let token = self.access(api, force)?;
        api.set_access_token(&token);
        Ok(())
    }

    /// A second client for the sync thread.
    pub(crate) fn fork(&self) -> Result<B, AppError> {
        lock(&self.api)
            .fork()
            .map_err(|err| AppError::api("sync client", err))
    }

    /// The server deleted the account: forget it and let the app erase
    /// local data.
    pub(crate) fn account_deleted(&self) {
        // The caller may hold the client: only tokens and secrets go here,
        // and the access token it carries is refused by the server anyway.
        self.forget_tokens();
        if let Some(hook) = self.on_deleted.get() {
            hook();
        }
        self.state.set(AuthState::AccountDeleted);
    }

    /// The account record; updates the pending deletion shown.
    pub fn refresh_account(&self) -> Result<AccountInfo, AppError> {
        let info = self.call("read account", Backend::account)?;
        self.state.update(|state| {
            if let AuthState::SignedIn(view) = state {
                view.deletion_due_at_ms = info.deletion_due_at_ms;
            }
        });
        Ok(info)
    }

    /// End this device's session (or every session) on the server and
    /// forget the account here. Offline, the server session simply expires.
    pub fn sign_out(&self, everywhere: bool) -> Result<(), AppError> {
        if self.user().is_some() {
            let result = if everywhere {
                self.call("sign out everywhere", Backend::sign_out_everywhere)
            } else {
                self.call("sign out", Backend::sign_out)
            };
            match result {
                Ok(())
                | Err(AppError::SignInRequired | AppError::SignedOut | AppError::AccountDeleted) => {
                }
                Err(error) if error.is_offline() && !everywhere => {}
                Err(error) => return Err(error),
            }
        }
        self.forget();
        self.state.set(AuthState::SignedOut);
        Ok(())
    }

    /// Drop tokens and the stored account.
    pub(crate) fn forget(&self) {
        self.forget_tokens();
        lock(&self.api).clear_access_token();
    }

    fn forget_tokens(&self) {
        *lock(&self.tokens) = Tokens::default();
        if let Err(err) = self.secrets.remove(ACCOUNT_SECRET) {
            log::warn!("cannot forget the account: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_accounts_round_trip() {
        let stored = Stored {
            user: Uuid::from_u128(1),
            session: Uuid::from_u128(2),
            id_epoch: 3,
            refresh: Zeroizing::new("refresh".into()),
            key: Zeroizing::new([0xab; 32]),
        };
        let back = Stored::decode(&stored.encode()).expect("decodes");
        assert_eq!(
            (back.user, back.session, back.id_epoch),
            (stored.user, stored.session, 3)
        );
        assert_eq!(*back.key, [0xab; 32]);
        assert_eq!(back.refresh.as_str(), "refresh");
        assert!(Stored::decode("v0\n").is_none());
        assert!(parse_key("zz").is_none());
    }
}
