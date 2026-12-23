//! Sign-in providers.
//!
//! - **Google on Android and iOS**: native (`istmo-google-sign-in`), an ID
//!   token bound to the server's nonce.
//! - **Google on desktop**: the system browser and a loopback redirect
//!   (`istmo-web-auth`), an authorization code the server exchanges.
//! - **Sign in with Apple on iOS and macOS**: native
//!   (`istmo-apple-sign-in`), an identity token whose `nonce` claim is the
//!   SHA-256 of the server's nonce (the plugin hashes it). Offered when the
//!   platform reports it available (macOS: a signed bundle with the
//!   capability).
//! - **Sign in with Apple on Android**: the browser (`istmo-web-auth`).
//!   Apple only returns to `https` URLs, so the callback is the App Link
//!   `<public base>/auth/apple/callback` (`[[app.associated_domain]]`),
//!   checked against the platform's capabilities when used. Never on
//!   Linux or Windows desktops (loopback and app-scheme callbacks only).
//!
//! Google and the Apple browser flow are offered only when their client id
//! is configured ([`crate::config`]).

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use istmo::Runtime;
use istmo_web_auth::{
    CallbackSpec, HttpsCallback, SignInOptions, WebAuthClient, WebAuthClientExt as _, WebAuthError,
};
use myos_api::Secret;
use myos_app::platform::{
    AuthorizationGrant, AuthorizeProvider, AuthorizeRequest, Credential, CredentialRequest,
    SignInError, SignInMethod, SignInProvider,
};

use super::block_on;
use crate::config::Config;

/// Loopback path of the desktop Google flow.
const LOOPBACK_PATH: &str = "/oauth/callback";
/// How long a browser sign-in may take.
const BROWSER_WAIT: Duration = Duration::from_secs(10 * 60);

/// A provider of the browser flows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowserProvider {
    Google,
    Apple,
}

impl BrowserProvider {
    const fn authorize_endpoint(self) -> &'static str {
        match self {
            Self::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Self::Apple => "https://appleid.apple.com/auth/authorize",
        }
    }

    const fn issuer(self) -> &'static str {
        match self {
            Self::Google => "https://accounts.google.com",
            Self::Apple => "https://appleid.apple.com",
        }
    }

    /// The authorization URL of one flow.
    fn authorize_url(self, flow: &FlowParams<'_>) -> String {
        let mut url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&state={}&nonce={}\
             &code_challenge={}&code_challenge_method=S256",
            self.authorize_endpoint(),
            encode(flow.client_id),
            encode(flow.redirect_uri),
            encode(flow.state),
            encode(flow.nonce),
            encode(flow.challenge),
        );
        match self {
            // ID token only: no profile scopes, so the code comes back in
            // the query (Apple wants a form post when it sends a name).
            Self::Google => url.push_str("&scope=openid&prompt=select_account"),
            Self::Apple => url.push_str("&response_mode=query"),
        }
        url
    }
}

/// What an authorization URL carries.
struct FlowParams<'a> {
    client_id: &'a str,
    redirect_uri: &'a str,
    state: &'a str,
    nonce: &'a str,
    challenge: &'a str,
}

/// Percent-encode a query value (RFC 3986 unreserved characters stay).
fn encode(value: &str) -> String {
    use std::fmt::Write as _;
    value.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _infallible = write!(out, "%{byte:02X}");
        }
        out
    })
}

fn web_auth_error(error: WebAuthError) -> SignInError {
    match error {
        WebAuthError::Cancelled => SignInError::Cancelled,
        WebAuthError::NoBrowser
        | WebAuthError::PresentationUnavailable
        | WebAuthError::CallbackNotRegistered
        | WebAuthError::Unsupported(_) => SignInError::Unavailable,
        other => SignInError::Failed(other.to_string()),
    }
}

/// Sign-in through the istmo plugins.
#[derive(Debug)]
pub struct IstmoSignIn {
    runtime: Arc<Runtime>,
    config: Config,
    /// Whether native Sign in with Apple works here, asked once.
    apple_native: OnceLock<bool>,
}

impl IstmoSignIn {
    /// Providers for `config`'s client ids.
    #[must_use]
    pub const fn new(runtime: Arc<Runtime>, config: Config) -> Self {
        Self {
            runtime,
            config,
            apple_native: OnceLock::new(),
        }
    }

    /// The methods `config` enables on this target; `apple_native` says
    /// whether the platform has native Sign in with Apple.
    fn offered(config: &Config, apple_native: bool) -> Vec<SignInMethod> {
        let mobile = cfg!(any(target_os = "android", target_os = "ios"));
        let mut methods = Vec::new();
        // On a Mac, Sign in with Apple waits for the services id like the
        // other non-iOS platforms: the account's Apple setup is deployed
        // together with it.
        if apple_native && (cfg!(target_os = "ios") || config.apple_services_id.is_some()) {
            methods.push(SignInMethod::Apple);
        }
        if mobile && config.google_server_client_id.is_some() {
            methods.push(SignInMethod::Google);
        }
        if !mobile && config.google_browser_client_id.is_some() {
            methods.push(SignInMethod::GoogleBrowser);
        }
        if cfg!(target_os = "android") && config.apple_services_id.is_some() {
            methods.push(SignInMethod::AppleBrowser);
        }
        methods
    }

    /// Whether native Sign in with Apple is available (iOS, a signed macOS
    /// bundle).
    fn apple_native(&self) -> bool {
        *self.apple_native.get_or_init(|| {
            if !cfg!(any(target_os = "ios", target_os = "macos")) {
                return false;
            }
            istmo_apple_sign_in::AppleSignInClient::from_runtime(&self.runtime).is_ok_and(
                |client| {
                    matches!(
                        block_on(client.availability()),
                        Ok(istmo_apple_sign_in::AppleSignInAvailability::Available)
                    )
                },
            )
        })
    }

    fn apple(&self, request: &CredentialRequest) -> Result<Credential, SignInError> {
        use istmo_apple_sign_in::{
            AppleIdRequest, AppleIdScope, AppleSignInClient, AppleSignInError as Apple,
        };

        let client =
            AppleSignInClient::from_runtime(&self.runtime).map_err(|_| SignInError::Unavailable)?;
        // The plugin sends the SHA-256 of the server's nonce; the token's
        // `nonce` claim echoes it and the server compares it with the
        // hash of the nonce it issued.
        let apple_request = AppleIdRequest::default()
            .with_scope(AppleIdScope::Email)
            .with_nonce(request.nonce.expose());
        let credential =
            block_on(client.sign_in_checked(apple_request)).map_err(|error| match error {
                Apple::Cancelled => SignInError::Cancelled,
                Apple::Unavailable(_) | Apple::NotHandled | Apple::NotInteractive => {
                    SignInError::Unavailable
                }
                other => SignInError::Failed(other.to_string()),
            })?;
        Ok(Credential::IdToken(Secret(credential.identity_token)))
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn google_native(&self, request: &CredentialRequest) -> Result<Credential, SignInError> {
        use istmo_google_sign_in::{SignInClient, SignInConfig, SignInError as Google, SignInMode};

        let client_id = self
            .config
            .google_server_client_id
            .as_deref()
            .ok_or(SignInError::Unavailable)?;
        let config = SignInConfig::builder(client_id)
            .nonce(request.nonce.expose())
            .build();
        let account = block_on(async {
            let client = SignInClient::from_runtime_with(&self.runtime, config).await?;
            client.sign_in_owned(SignInMode::Interactive).await
        })
        .map_err(Google::from)
        .map_err(|error| match error {
            Google::UserCancelled => SignInError::Cancelled,
            Google::NoCredentialAvailable | Google::InvalidConfiguration(_) => {
                SignInError::Unavailable
            }
            other => SignInError::Failed(other.to_string()),
        })?;
        Ok(Credential::IdToken(Secret(account.id_token)))
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[expect(
        clippy::unused_self,
        reason = "the mobile version reads the runtime and the client id"
    )]
    const fn google_native(&self, _request: &CredentialRequest) -> Result<Credential, SignInError> {
        Err(SignInError::Unavailable)
    }

    fn browser(
        &self,
        provider: BrowserProvider,
        request: &CredentialRequest,
    ) -> Result<Credential, SignInError> {
        let client_id = match provider {
            BrowserProvider::Google => self.config.google_browser_client_id.as_deref(),
            BrowserProvider::Apple => self.config.apple_services_id.as_deref(),
        }
        .ok_or(SignInError::Unavailable)?;
        let auth = WebAuthClient::from_runtime(&self.runtime)
            .map_err(|err| SignInError::Failed(err.to_string()))?;
        block_on(async {
            let callback = match provider {
                BrowserProvider::Google => CallbackSpec::loopback(LOOPBACK_PATH),
                BrowserProvider::Apple => {
                    let capabilities = auth.capabilities().await.map_err(WebAuthError::from)?;
                    if !capabilities.https_callbacks {
                        return Err(WebAuthError::Unsupported("https callbacks".into()));
                    }
                    let (host, path) = self.config.apple_callback();
                    CallbackSpec::Https(HttpsCallback {
                        host: host.to_owned(),
                        path: path.to_owned(),
                    })
                }
            };
            let flow = auth.begin(callback).await?;
            let url = provider.authorize_url(&FlowParams {
                client_id,
                redirect_uri: flow.redirect_uri(),
                state: flow.state(),
                nonce: request.nonce.expose(),
                challenge: flow.pkce().challenge(),
            });
            let callback = flow
                .complete(
                    url,
                    SignInOptions {
                        timeout: Some(BROWSER_WAIT),
                        expected_issuer: Some(provider.issuer().to_owned()),
                        ..SignInOptions::default()
                    },
                )
                .await?;
            if let Some(refused) = callback.provider_error() {
                // `access_denied` (Google) and `user_cancelled_authorize`
                // (Apple): the user said no.
                return Err(
                    if refused.error == "access_denied" || refused.error.contains("cancel") {
                        WebAuthError::Cancelled
                    } else {
                        WebAuthError::Backend(refused.error)
                    },
                );
            }
            Ok(Credential::AuthorizationCode {
                code: Secret(callback.code()?.to_owned()),
                verifier: Secret(flow.pkce().verifier().to_owned()),
                redirect_uri: flow.redirect_uri().to_owned(),
            })
        })
        .map_err(web_auth_error)
    }
}

impl IstmoSignIn {
    /// A third party's authorization in the system browser: back through
    /// the public host's App Link on phones (with https callbacks), a
    /// loopback address on desktops. The flow's `state` is checked by
    /// istmo-web-auth; Strava documents no PKCE, so none is sent.
    fn third_party(&self, request: &AuthorizeRequest) -> Result<AuthorizationGrant, SignInError> {
        let auth = WebAuthClient::from_runtime(&self.runtime)
            .map_err(|err| SignInError::Failed(err.to_string()))?;
        block_on(async {
            let callback = if cfg!(any(target_os = "android", target_os = "ios")) {
                let capabilities = auth.capabilities().await.map_err(WebAuthError::from)?;
                if !capabilities.https_callbacks {
                    return Err(WebAuthError::Unsupported("https callbacks".into()));
                }
                let (host, path) = match request.provider {
                    AuthorizeProvider::Strava => self.config.strava_callback(),
                };
                CallbackSpec::Https(HttpsCallback {
                    host: host.to_owned(),
                    path: path.to_owned(),
                })
            } else {
                CallbackSpec::loopback(match request.provider {
                    AuthorizeProvider::Strava => crate::config::STRAVA_CALLBACK_PATH,
                })
            };
            let flow = auth.begin(callback).await?;
            // Strava's mobile endpoint opens the Strava app when installed.
            let endpoint = match request.provider {
                AuthorizeProvider::Strava
                    if cfg!(any(target_os = "android", target_os = "ios")) =>
                {
                    "https://www.strava.com/oauth/mobile/authorize"
                }
                AuthorizeProvider::Strava => request.endpoint.as_str(),
            };
            let url = format!(
                "{endpoint}?client_id={}&redirect_uri={}&response_type=code&approval_prompt=auto\
                 &scope={}&state={}",
                encode(&request.client_id),
                encode(flow.redirect_uri()),
                encode(&request.scope),
                encode(flow.state()),
            );
            let callback = flow
                .complete(
                    url,
                    SignInOptions {
                        timeout: Some(BROWSER_WAIT),
                        ..SignInOptions::default()
                    },
                )
                .await?;
            if let Some(refused) = callback.provider_error() {
                return Err(if refused.error == "access_denied" {
                    WebAuthError::Cancelled
                } else {
                    WebAuthError::Backend(refused.error)
                });
            }
            Ok(AuthorizationGrant {
                code: Secret(callback.code()?.to_owned()),
                redirect_uri: flow.redirect_uri().to_owned(),
                scope: callback.param("scope").unwrap_or_default().to_owned(),
            })
        })
        .map_err(web_auth_error)
    }
}

impl SignInProvider for IstmoSignIn {
    fn methods(&self) -> Vec<SignInMethod> {
        Self::offered(&self.config, self.apple_native())
    }

    fn authorize(&self, request: &AuthorizeRequest) -> Result<AuthorizationGrant, SignInError> {
        self.third_party(request)
    }

    fn credential(&self, request: &CredentialRequest) -> Result<Credential, SignInError> {
        if !self.methods().contains(&request.method) {
            return Err(SignInError::Unavailable);
        }
        match request.method {
            SignInMethod::Google => self.google_native(request),
            SignInMethod::GoogleBrowser => self.browser(BrowserProvider::Google, request),
            SignInMethod::AppleBrowser => self.browser(BrowserProvider::Apple, request),
            SignInMethod::Apple => self.apple(request),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(
            encode("http://127.0.0.1:4000/oauth/callback"),
            "http%3A%2F%2F127.0.0.1%3A4000%2Foauth%2Fcallback"
        );
        assert_eq!(encode("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(encode("a b+c"), "a%20b%2Bc");
    }

    #[test]
    fn authorization_urls_carry_the_flow_and_the_server_nonce() {
        let params = FlowParams {
            client_id: "web.client",
            redirect_uri: "https://fit.example/auth/apple/callback",
            state: "st",
            nonce: "server nonce",
            challenge: "ch",
        };
        let apple = BrowserProvider::Apple.authorize_url(&params);
        assert!(apple.starts_with("https://appleid.apple.com/auth/authorize?response_type=code"));
        assert!(apple.contains("&nonce=server%20nonce&"));
        assert!(apple.contains("&code_challenge=ch&code_challenge_method=S256"));
        assert!(apple.ends_with("&response_mode=query"));
        assert!(apple.contains("redirect_uri=https%3A%2F%2Ffit.example%2Fauth%2Fapple%2Fcallback"));
        let google = BrowserProvider::Google.authorize_url(&params);
        assert!(google.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(google.contains("&scope=openid"));
    }

    #[test]
    fn methods_follow_the_configured_client_ids() {
        let (mut config, _) = Config::load();
        config.google_server_client_id = None;
        config.google_browser_client_id = None;
        config.apple_services_id = None;
        assert_eq!(IstmoSignIn::offered(&config, false), Vec::new());
        if cfg!(target_os = "ios") {
            assert_eq!(IstmoSignIn::offered(&config, true), [SignInMethod::Apple]);
        } else {
            assert_eq!(IstmoSignIn::offered(&config, true), Vec::new());
        }
        config.google_server_client_id = Some("server".into());
        config.google_browser_client_id = Some("browser".into());
        config.apple_services_id = Some("services".into());
        let offered = IstmoSignIn::offered(&config, false);
        if cfg!(target_os = "android") {
            assert_eq!(offered, [SignInMethod::Google, SignInMethod::AppleBrowser]);
        } else if cfg!(target_os = "ios") {
            assert_eq!(offered, [SignInMethod::Google]);
        } else {
            assert_eq!(offered, [SignInMethod::GoogleBrowser]);
        }
    }
}
