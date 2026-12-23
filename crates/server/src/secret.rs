//! Random tokens, hashes and keyed hashes.
//!
//! Tokens the server hands out are 32 random bytes, unpadded base64url; only
//! their SHA-256 is stored. E-mail addresses and one-time codes are stored
//! as HMAC-SHA256 under the server's auth key, so a database dump alone
//! reveals neither (a short code would fall to a plain hash at once).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::{digest, hmac};

/// The system random generator failed.
#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("system random generator failed")]
pub struct RandomError;

/// `N` random bytes.
pub fn random<const N: usize>() -> Result<[u8; N], RandomError> {
    let mut bytes = [0_u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| RandomError)?;
    Ok(bytes)
}

/// SHA-256 of `bytes`.
#[must_use]
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut out = [0_u8; 32];
    out.copy_from_slice(digest::digest(&digest::SHA256, bytes).as_ref());
    out
}

/// Lowercase hex.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _infallible = write!(out, "{byte:02x}");
            out
        })
}

/// A fresh secret token and the hash the server stores.
#[derive(Clone)]
pub struct Token {
    /// What the client receives.
    pub text: String,
    /// SHA-256 of `text`.
    pub hash: [u8; 32],
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(..)")
    }
}

impl Token {
    /// 32 random bytes as unpadded base64url.
    pub fn generate() -> Result<Self, RandomError> {
        let text = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let hash = Self::hash_of(&text);
        Ok(Self { text, hash })
    }

    /// The stored hash of a token a client presents.
    #[must_use]
    pub fn hash_of(text: &str) -> [u8; 32] {
        sha256(text.as_bytes())
    }
}

/// Decode unpadded base64url of exactly `N` bytes.
#[must_use]
pub fn decode_fixed<const N: usize>(text: &str) -> Option<[u8; N]> {
    let bytes = URL_SAFE_NO_PAD.decode(text.as_bytes()).ok()?;
    bytes.try_into().ok()
}

/// Constant-time equality of two byte strings (length is not secret).
#[must_use]
pub fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0_u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// HMAC-SHA256 under the server's auth key.
#[derive(Clone)]
pub struct Keyed {
    key: hmac::Key,
}

impl std::fmt::Debug for Keyed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keyed(..)")
    }
}

impl Keyed {
    /// Key from `secret` (at least 32 bytes).
    #[must_use]
    pub fn new(secret: &[u8]) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret),
        }
    }

    fn tag(&self, domain: &[u8], parts: &[&[u8]]) -> [u8; 32] {
        let mut context = hmac::Context::with_key(&self.key);
        context.update(domain);
        for part in parts {
            context.update(&u32::try_from(part.len()).unwrap_or(u32::MAX).to_be_bytes());
            context.update(part);
        }
        let mut out = [0_u8; 32];
        out.copy_from_slice(context.sign().as_ref());
        out
    }

    /// Lookup key of a normalised e-mail address.
    #[must_use]
    pub fn email(&self, normalised: &str) -> [u8; 32] {
        self.tag(b"myos.email.v1", &[normalised.as_bytes()])
    }

    /// Stored form of a one-time code sent to `email`.
    #[must_use]
    pub fn code(&self, email: &[u8; 32], code: &str) -> [u8; 32] {
        self.tag(b"myos.code.v1", &[email, code.as_bytes()])
    }

    /// Keyed form of the address block a request came from (per-source
    /// limits without keeping addresses).
    #[must_use]
    pub fn source(&self, key: crate::limit::ClientKey) -> [u8; 32] {
        self.tag(b"myos.source.v1", &[key.to_string().as_bytes()])
    }

    /// Stored form of a client invitation's short code (normalised by
    /// `myos_api::links::InviteCode`): 40 bits would fall to a plain hash.
    #[must_use]
    pub fn invite_code(&self, code: &str) -> [u8; 32] {
        self.tag(b"myos.invite-code.v1", &[code.as_bytes()])
    }

    /// Whether `code` matches a stored `mac`, in constant time.
    #[must_use]
    pub fn code_matches(&self, email: &[u8; 32], code: &str, mac: &[u8]) -> bool {
        constant_eq(&self.code(email, code), mac)
    }
}

/// A uniformly random mailed code (eight characters of 32: each random
/// byte taken modulo 32, which 256 divides, so unbiased).
pub fn email_code() -> Result<myos_api::auth::EmailCode, RandomError> {
    Ok(myos_api::auth::EmailCode::from_random(random()?))
}

/// Normalise an e-mail address: trimmed, lowercase, one `@` between two
/// non-empty parts, no blanks or control characters, at most 254 bytes.
#[must_use]
pub fn normalise_email(input: &str) -> Option<String> {
    let email = input.trim().to_lowercase();
    let (local, domain) = email.split_once('@')?;
    let valid = email.len() <= myos_api::auth::EMAIL_MAX
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    valid.then_some(email)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_distinct_and_hash_consistently() {
        let a = Token::generate().expect("random");
        let b = Token::generate().expect("random");
        assert_ne!(a.text, b.text);
        assert_eq!(a.text.len(), 43);
        assert_eq!(Token::hash_of(&a.text), a.hash);
        assert_eq!(format!("{a:?}"), "Token(..)");
    }

    #[test]
    fn codes_and_addresses() {
        let code = email_code().expect("random");
        assert_eq!(code.as_str().len(), myos_api::auth::CODE_LEN);
        assert_eq!(
            myos_api::auth::EmailCode::parse(&code.display()).as_ref(),
            Some(&code)
        );
        assert_eq!(
            normalise_email("  Ana@Example.COM ").as_deref(),
            Some("ana@example.com")
        );
        for bad in [
            "",
            "ana",
            "@example.com",
            "ana@",
            "ana@com",
            "a b@x.io",
            "a@b@c.io",
        ] {
            assert!(normalise_email(bad).is_none(), "{bad}");
        }
        let keyed = Keyed::new(&[7; 32]);
        let email = keyed.email("ana@example.com");
        let mac = keyed.code(&email, "123456");
        assert!(keyed.code_matches(&email, "123456", &mac));
        assert!(!keyed.code_matches(&email, "123457", &mac));
        assert_ne!(Keyed::new(&[8; 32]).email("ana@example.com"), email);
    }

    #[test]
    fn constant_time_compare() {
        assert!(constant_eq(b"abc", b"abc"));
        assert!(!constant_eq(b"abc", b"abd"));
        assert!(!constant_eq(b"abc", b"ab"));
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
        assert_eq!(decode_fixed::<2>("AQI"), Some([1, 2]));
        assert_eq!(decode_fixed::<3>("AQI"), None);
    }
}
