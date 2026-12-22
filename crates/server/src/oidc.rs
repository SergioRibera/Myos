//! `OpenID` Connect ID tokens of Sign in with Apple and Google.
//!
//! Only RS256 is accepted (both providers sign with it); the key comes from
//! the provider's JWKS by `kid`, cached and refetched (at most once a
//! minute) when an unknown `kid` shows up. Checked claims: `iss` (exact),
//! `aud` (one of the configured client ids), `exp` and `iat` (60 s of skew),
//! `sub`; the nonce is checked by the caller against its own records.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use myos_api::auth::Provider;
use ring::signature::{self, RsaPublicKeyComponents};
use serde::Deserialize;

/// Allowed clock difference with the provider.
const SKEW_S: i64 = 60;
/// How long fetched keys are reused.
const KEYS_TTL: Duration = Duration::from_secs(6 * 3600);
/// Shortest time between two fetches forced by an unknown key id.
const REFETCH_GAP: Duration = Duration::from_secs(60);
/// Largest JWKS or token response read.
const RESPONSE_LIMIT: u64 = 64 * 1024;

/// Why an ID token or a code was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OidcError {
    /// The server has no client id for this provider.
    #[error("provider not configured")]
    NotConfigured,
    /// The token is not a well-formed JWT.
    #[error("malformed token")]
    Malformed,
    /// Not signed by a current key of the provider.
    #[error("bad signature")]
    Signature,
    /// A claim does not match.
    #[error("claim `{0}` rejected")]
    Claim(&'static str),
    /// The provider could not be reached or answered badly.
    #[error("provider unavailable")]
    Unavailable,
}

/// One RSA key of a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jwk {
    /// Key id.
    pub kid: String,
    /// Modulus, big endian.
    pub n: Vec<u8>,
    /// Exponent, big endian.
    pub e: Vec<u8>,
}

/// The future of [`KeySource::keys`].
pub type KeyFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Arc<Vec<Jwk>>, OidcError>> + Send + 'a>>;

/// Where provider keys come from.
pub trait KeySource: Send + Sync + 'static {
    /// Keys of `provider`; `refresh` asks for a new fetch (an unknown `kid`).
    fn keys(&self, provider: Provider, refresh: bool) -> KeyFuture<'_>;
}

const fn jwks_url(provider: Provider) -> &'static str {
    match provider {
        Provider::Apple => "https://appleid.apple.com/auth/keys",
        Provider::Google => "https://www.googleapis.com/oauth2/v3/certs",
    }
}

const fn issuers(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::Apple => &["https://appleid.apple.com"],
        Provider::Google => &["https://accounts.google.com", "accounts.google.com"],
    }
}

#[derive(Deserialize)]
struct JwkSet {
    keys: Vec<RawJwk>,
}

#[derive(Deserialize)]
struct RawJwk {
    kty: String,
    kid: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

fn parse_jwks(set: JwkSet) -> Vec<Jwk> {
    set.keys
        .into_iter()
        .filter(|key| key.kty == "RSA")
        .filter_map(|key| {
            Some(Jwk {
                kid: key.kid?,
                n: URL_SAFE_NO_PAD.decode(key.n?).ok()?,
                e: URL_SAFE_NO_PAD.decode(key.e?).ok()?,
            })
        })
        .collect()
}

struct Cached {
    fetched: Instant,
    keys: Arc<Vec<Jwk>>,
}

/// Keys fetched over HTTPS from the providers, cached.
pub struct HttpKeys {
    agent: ureq::Agent,
    cache: Mutex<HashMap<Provider, Cached>>,
}

impl std::fmt::Debug for HttpKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpKeys").finish_non_exhaustive()
    }
}

impl Default for HttpKeys {
    fn default() -> Self {
        Self {
            agent: agent(),
            cache: Mutex::default(),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(true)
            .build(),
    )
}

impl HttpKeys {
    fn cached(&self, provider: Provider, refresh: bool) -> Option<Arc<Vec<Jwk>>> {
        let (age, keys) = self
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&provider)
            .map(|entry| (entry.fetched.elapsed(), Arc::clone(&entry.keys)))?;
        let fresh = age < KEYS_TTL && !(refresh && age >= REFETCH_GAP);
        fresh.then_some(keys)
    }
}

impl KeySource for HttpKeys {
    fn keys(&self, provider: Provider, refresh: bool) -> KeyFuture<'_> {
        Box::pin(async move {
            if let Some(keys) = self.cached(provider, refresh) {
                return Ok(keys);
            }
            let agent = self.agent.clone();
            let fetched = tokio::task::spawn_blocking(move || {
                agent
                    .get(jwks_url(provider))
                    .call()
                    .ok()?
                    .into_body()
                    .into_with_config()
                    .limit(RESPONSE_LIMIT)
                    .read_json::<JwkSet>()
                    .ok()
            })
            .await
            .ok()
            .flatten()
            .ok_or(OidcError::Unavailable)?;
            let keys = Arc::new(parse_jwks(fetched));
            self.cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(
                    provider,
                    Cached {
                        fetched: Instant::now(),
                        keys: Arc::clone(&keys),
                    },
                );
            Ok(keys)
        })
    }
}

/// Fixed keys (tests, air-gapped setups).
#[derive(Debug, Clone, Default)]
pub struct StaticKeys {
    keys: HashMap<Provider, Arc<Vec<Jwk>>>,
}

impl StaticKeys {
    /// Add the keys of `provider`.
    #[must_use]
    pub fn with(mut self, provider: Provider, keys: Vec<Jwk>) -> Self {
        self.keys.insert(provider, Arc::new(keys));
        self
    }
}

impl KeySource for StaticKeys {
    fn keys(&self, provider: Provider, _refresh: bool) -> KeyFuture<'_> {
        let keys = self.keys.get(&provider).cloned();
        Box::pin(async move { keys.ok_or(OidcError::Unavailable) })
    }
}

/// Claims of an accepted ID token.
#[derive(Clone, PartialEq, Eq)]
pub struct Claims {
    /// Stable subject id at the provider.
    pub sub: String,
    /// Nonce, if present.
    pub nonce: Option<String>,
}

impl std::fmt::Debug for Claims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Claims(..)")
    }
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct RawClaims {
    iss: String,
    aud: Audience,
    exp: i64,
    iat: i64,
    sub: String,
    nonce: Option<String>,
}

/// Verifies ID tokens against the configured client ids.
pub struct Verifier {
    keys: Arc<dyn KeySource>,
    audiences: HashMap<Provider, Vec<String>>,
}

impl std::fmt::Debug for Verifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Verifier")
            .field("providers", &self.audiences.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Verifier {
    /// Verifier with `keys` and the client ids (`aud`) accepted per
    /// provider; a provider without client ids is refused.
    #[must_use]
    pub fn new(keys: Arc<dyn KeySource>, audiences: HashMap<Provider, Vec<String>>) -> Self {
        Self { keys, audiences }
    }

    /// Check `token` of `provider` at Unix time `now_s`.
    pub async fn verify(
        &self,
        provider: Provider,
        token: &str,
        now_s: i64,
    ) -> Result<Claims, OidcError> {
        let audiences = self
            .audiences
            .get(&provider)
            .filter(|ids| !ids.is_empty())
            .ok_or(OidcError::NotConfigured)?;
        let mut parts = token.split('.');
        let (Some(head), Some(body), Some(sig), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(OidcError::Malformed);
        };
        let decode = |part: &str| {
            URL_SAFE_NO_PAD
                .decode(part)
                .map_err(|_| OidcError::Malformed)
        };
        let header: Header =
            serde_json::from_slice(&decode(head)?).map_err(|_| OidcError::Malformed)?;
        if header.alg != "RS256" {
            return Err(OidcError::Signature);
        }
        let kid = header.kid.ok_or(OidcError::Malformed)?;
        let signature_bytes = decode(sig)?;
        let mut key = find(&self.keys.keys(provider, false).await?, &kid);
        if key.is_none() {
            key = find(&self.keys.keys(provider, true).await?, &kid);
        }
        let key = key.ok_or(OidcError::Signature)?;
        let signed = &token.as_bytes()[..head.len() + 1 + body.len()];
        RsaPublicKeyComponents {
            n: &key.n,
            e: &key.e,
        }
        .verify(
            &signature::RSA_PKCS1_2048_8192_SHA256,
            signed,
            &signature_bytes,
        )
        .map_err(|_| OidcError::Signature)?;
        let claims: RawClaims =
            serde_json::from_slice(&decode(body)?).map_err(|_| OidcError::Malformed)?;
        if !issuers(provider).contains(&claims.iss.as_str()) {
            return Err(OidcError::Claim("iss"));
        }
        let audience_ok = match &claims.aud {
            Audience::One(aud) => audiences.contains(aud),
            Audience::Many(auds) => auds.iter().any(|aud| audiences.contains(aud)),
        };
        if !audience_ok {
            return Err(OidcError::Claim("aud"));
        }
        if claims.exp + SKEW_S <= now_s {
            return Err(OidcError::Claim("exp"));
        }
        if claims.iat > now_s + SKEW_S {
            return Err(OidcError::Claim("iat"));
        }
        if claims.sub.is_empty() || claims.sub.len() > 255 {
            return Err(OidcError::Claim("sub"));
        }
        Ok(Claims {
            sub: claims.sub,
            nonce: claims.nonce,
        })
    }
}

fn find(keys: &[Jwk], kid: &str) -> Option<Jwk> {
    keys.iter().find(|key| key.kid == kid).cloned()
}

/// The future of [`CodeExchange::exchange`].
pub type ExchangeFuture<'a> = Pin<Box<dyn Future<Output = Result<String, OidcError>> + Send + 'a>>;

/// Exchanges an authorization code (browser flow with PKCE) for an ID
/// token at the provider.
pub trait CodeExchange: Send + Sync + 'static {
    /// The ID token for `code`.
    fn exchange<'a>(
        &'a self,
        provider: Provider,
        code: &'a str,
        verifier: &'a str,
        redirect_uri: &'a str,
    ) -> ExchangeFuture<'a>;
}

/// Google web client credentials.
#[derive(Clone)]
pub struct GoogleClient {
    /// OAuth client id.
    pub client_id: String,
    /// OAuth client secret.
    pub client_secret: String,
}

impl std::fmt::Debug for GoogleClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleClient")
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// Sign in with Apple credentials for the token endpoint: the services id
/// and the team's private key, which signs the client secret.
pub struct AppleClient {
    /// Services id (the web client id).
    pub services_id: String,
    /// Team id.
    pub team_id: String,
    /// Key id.
    pub key_id: String,
    /// The `.p8` key (PKCS #8, P-256).
    pub key: signature::EcdsaKeyPair,
}

impl std::fmt::Debug for AppleClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppleClient")
            .field("services_id", &self.services_id)
            .finish_non_exhaustive()
    }
}

impl AppleClient {
    /// Read the `.p8` key (PEM or DER PKCS #8).
    pub fn new(
        services_id: String,
        team_id: String,
        key_id: String,
        pkcs8: &[u8],
    ) -> Result<Self, OidcError> {
        let key = signature::EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            pkcs8,
            &ring::rand::SystemRandom::new(),
        )
        .map_err(|_| OidcError::NotConfigured)?;
        Ok(Self {
            services_id,
            team_id,
            key_id,
            key,
        })
    }

    /// The short-lived ES256 client secret Apple's token endpoint asks for.
    pub fn client_secret(&self, now_s: i64) -> Result<String, OidcError> {
        let header = serde_json::json!({ "alg": "ES256", "kid": self.key_id });
        let claims = serde_json::json!({
            "iss": self.team_id,
            "iat": now_s,
            "exp": now_s + 300,
            "aud": "https://appleid.apple.com",
            "sub": self.services_id,
        });
        let signing = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature = self
            .key
            .sign(&ring::rand::SystemRandom::new(), signing.as_bytes())
            .map_err(|_| OidcError::NotConfigured)?;
        Ok(format!(
            "{signing}.{}",
            URL_SAFE_NO_PAD.encode(signature.as_ref())
        ))
    }
}

/// Code exchange over HTTPS with the configured credentials.
pub struct HttpExchange {
    agent: ureq::Agent,
    google: Option<GoogleClient>,
    apple: Option<Arc<AppleClient>>,
}

impl std::fmt::Debug for HttpExchange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpExchange")
            .field("google", &self.google.is_some())
            .field("apple", &self.apple.is_some())
            .finish_non_exhaustive()
    }
}

impl HttpExchange {
    /// Exchange with whichever providers have credentials.
    #[must_use]
    pub fn new(google: Option<GoogleClient>, apple: Option<AppleClient>) -> Self {
        Self {
            agent: agent(),
            google,
            apple: apple.map(Arc::new),
        }
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: String,
}

impl CodeExchange for HttpExchange {
    fn exchange<'a>(
        &'a self,
        provider: Provider,
        code: &'a str,
        verifier: &'a str,
        redirect_uri: &'a str,
    ) -> ExchangeFuture<'a> {
        Box::pin(async move {
            let now_s = crate::db::now_ms() / 1000;
            let (url, client_id, secret) = match provider {
                Provider::Google => {
                    let google = self.google.as_ref().ok_or(OidcError::NotConfigured)?;
                    (
                        "https://oauth2.googleapis.com/token",
                        google.client_id.clone(),
                        google.client_secret.clone(),
                    )
                }
                Provider::Apple => {
                    let apple = self.apple.as_ref().ok_or(OidcError::NotConfigured)?;
                    (
                        "https://appleid.apple.com/auth/token",
                        apple.services_id.clone(),
                        apple.client_secret(now_s)?,
                    )
                }
            };
            let agent = self.agent.clone();
            let form = [
                ("grant_type", "authorization_code".to_owned()),
                ("code", code.to_owned()),
                ("code_verifier", verifier.to_owned()),
                ("redirect_uri", redirect_uri.to_owned()),
                ("client_id", client_id),
                ("client_secret", secret),
            ];
            tokio::task::spawn_blocking(move || {
                agent
                    .post(url)
                    .send_form(form.iter().map(|(key, value)| (*key, value.as_str())))
                    .ok()?
                    .into_body()
                    .into_with_config()
                    .limit(RESPONSE_LIMIT)
                    .read_json::<TokenResponse>()
                    .ok()
                    .map(|response| response.id_token)
            })
            .await
            .ok()
            .flatten()
            .ok_or(OidcError::Unavailable)
        })
    }
}

/// No code exchange configured: every exchange is refused.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoExchange;

impl CodeExchange for NoExchange {
    fn exchange<'a>(
        &'a self,
        _provider: Provider,
        _code: &'a str,
        _verifier: &'a str,
        _redirect_uri: &'a str,
    ) -> ExchangeFuture<'a> {
        Box::pin(async { Err(OidcError::NotConfigured) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwks_keeps_rsa_keys_with_ids() {
        let set: JwkSet = serde_json::from_str(
            r#"{"keys":[{"kty":"RSA","kid":"a","n":"AQAB","e":"AQAB","alg":"RS256"},
                        {"kty":"EC","kid":"b","x":"..","y":".."},
                        {"kty":"RSA","n":"AQAB","e":"AQAB"}]}"#,
        )
        .expect("parses");
        let keys = parse_jwks(set);
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].kid, "a");
    }

    #[test]
    fn apple_client_secret_is_a_signed_es256_jwt() {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = signature::EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &rng,
        )
        .expect("key");
        let apple = AppleClient::new(
            "com.example.web".into(),
            "TEAM".into(),
            "KEY".into(),
            pkcs8.as_ref(),
        )
        .expect("key loads");
        let secret = apple.client_secret(1_800_000_000).expect("signs");
        let parts: Vec<_> = secret.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).expect("b64")).expect("json");
        assert_eq!(claims["sub"], "com.example.web");
        assert_eq!(claims["iss"], "TEAM");
        let public = signature::UnparsedPublicKey::new(
            &signature::ECDSA_P256_SHA256_FIXED,
            ring::signature::KeyPair::public_key(&apple.key).as_ref(),
        );
        public
            .verify(
                format!("{}.{}", parts[0], parts[1]).as_bytes(),
                &URL_SAFE_NO_PAD.decode(parts[2]).expect("b64"),
            )
            .expect("valid signature");
    }

    #[tokio::test]
    async fn unconfigured_and_malformed_tokens_are_refused() {
        let verifier = Verifier::new(
            Arc::new(StaticKeys::default()),
            HashMap::from([(Provider::Google, vec!["web".to_owned()])]),
        );
        assert_eq!(
            verifier.verify(Provider::Apple, "a.b.c", 0).await,
            Err(OidcError::NotConfigured)
        );
        assert_eq!(
            verifier.verify(Provider::Google, "a.b", 0).await,
            Err(OidcError::Malformed)
        );
        let none_alg = format!(
            "{}.{}.",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"none","kid":"a"}"#),
            URL_SAFE_NO_PAD.encode("{}")
        );
        assert_eq!(
            verifier.verify(Provider::Google, &none_alg, 0).await,
            Err(OidcError::Signature)
        );
    }
}
