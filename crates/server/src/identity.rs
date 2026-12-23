//! Sign-in: ID tokens and codes of `OpenID` Connect providers, one-time codes
//! mailed to an address, sessions with rotating refresh tokens, linked
//! identities.

use std::sync::Arc;

use myos_api::ErrorCode;
use myos_api::auth::{
    CodeSignIn, EmailCode, EmailStart, EmailStarted, EmailVerify, IdTokenSignIn, IdentityKind,
    LinkEmail, LinkIdToken, NonceResponse, Provider, ReauthCode, ReauthEmail, ReauthIdToken,
    Reauthenticated, SignedIn, TokenPair,
};
use uuid::Uuid;

use crate::db::{CodeCheck, Db, DbError, Refreshed};
use crate::limit::ClientKey;
use crate::mail::{MailLanguage, Mailer};
use crate::oidc::{CodeExchange, OidcError, Verifier};
use crate::secret::{Keyed, Token, constant_eq, email_code, hex, normalise_email, sha256};

const fn refusal(error: OidcError) -> DbError {
    DbError::Refused(match error {
        OidcError::NotConfigured => ErrorCode::ProviderNotConfigured,
        OidcError::Unavailable => ErrorCode::ProviderUnavailable,
        OidcError::Malformed | OidcError::Signature | OidcError::Claim(_) => {
            ErrorCode::InvalidToken
        }
    })
}

/// Everything sign-in needs.
pub struct Identity {
    db: Db,
    keyed: Keyed,
    verifier: Verifier,
    exchange: Arc<dyn CodeExchange>,
    mailer: Arc<dyn Mailer>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("verifier", &self.verifier)
            .finish_non_exhaustive()
    }
}

/// A new pair of tokens for a session.
struct Fresh {
    access: Token,
    refresh: Token,
}

impl Fresh {
    fn generate() -> Result<Self, DbError> {
        Ok(Self {
            access: Token::generate()?,
            refresh: Token::generate()?,
        })
    }

    fn pair(self, session: Uuid) -> TokenPair {
        TokenPair {
            access_token: myos_api::Secret(self.access.text),
            access_expires_in_s: crate::db::ACCESS_TTL_S,
            refresh_token: myos_api::Secret(self.refresh.text),
            refresh_expires_in_s: crate::db::REFRESH_TTL_S,
            session_id: session,
        }
    }
}

impl Identity {
    /// Sign-in over `db`; `secret` keys the hashes of addresses and codes
    /// (at least 32 bytes, kept across restarts).
    #[must_use]
    pub fn new(
        db: Db,
        secret: &[u8],
        verifier: Verifier,
        exchange: Arc<dyn CodeExchange>,
        mailer: Arc<dyn Mailer>,
    ) -> Self {
        Self {
            db,
            keyed: Keyed::new(secret),
            verifier,
            exchange,
            mailer,
        }
    }

    /// Stored form of a client invitation's short code.
    #[must_use]
    pub fn invite_code_hash(&self, code: &myos_api::links::InviteCode) -> [u8; 32] {
        self.keyed.invite_code(code.as_str())
    }

    /// Mail a client invitation (link and code) to `to`; the address is
    /// checked and never kept or logged.
    pub async fn mail_invitation(
        &self,
        to: &str,
        language: MailLanguage,
        professional: &str,
        link: &str,
        code: &str,
        hours: u32,
    ) -> Result<(), myos_api::links::EmailInviteFailure> {
        let to = normalise_email(to).ok_or(myos_api::links::EmailInviteFailure::InvalidAddress)?;
        let (subject, body) = language.compose_invitation(professional, link, code, hours);
        self.mailer
            .send_text(&to, &subject, &body)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "invitation mail not sent");
                match error {
                    crate::mail::MailError::Recipient => {
                        myos_api::links::EmailInviteFailure::InvalidAddress
                    }
                    crate::mail::MailError::Build
                    | crate::mail::MailError::Smtp
                    | crate::mail::MailError::Config => {
                        myos_api::links::EmailInviteFailure::NotSent
                    }
                }
            })
    }

    /// A single-use nonce for the next ID token.
    pub async fn nonce(&self) -> Result<NonceResponse, DbError> {
        let token = Token::generate()?;
        self.db.store_nonce(&token.hash).await?;
        Ok(NonceResponse {
            nonce: myos_api::Secret(token.text),
            expires_in_s: crate::db::NONCE_TTL_S,
        })
    }

    /// The provider subject of a valid ID token carrying a live nonce of
    /// ours (as issued, or its SHA-256 in hex as Apple carries it). The
    /// nonce is used up.
    async fn subject(
        &self,
        provider: Provider,
        id_token: &str,
        nonce: &str,
    ) -> Result<String, DbError> {
        let now_s = crate::db::now_ms() / 1000;
        let claims = self
            .verifier
            .verify(provider, id_token, now_s)
            .await
            .map_err(refusal)?;
        let carried = claims.nonce.unwrap_or_default();
        let matches = constant_eq(carried.as_bytes(), nonce.as_bytes())
            || constant_eq(
                carried.as_bytes(),
                hex(&sha256(nonce.as_bytes())).as_bytes(),
            );
        if !matches || !self.db.take_nonce(&Token::hash_of(nonce)).await? {
            return Err(DbError::Refused(ErrorCode::InvalidNonce));
        }
        Ok(claims.sub)
    }

    async fn finish(
        &self,
        kind: IdentityKind,
        subject: &str,
        device: &myos_api::auth::DeviceInfo,
    ) -> Result<SignedIn, DbError> {
        let fresh = Fresh::generate()?;
        let (user, created, session) = self
            .db
            .sign_in(kind, subject, device, &fresh.access, &fresh.refresh)
            .await?;
        Ok(SignedIn {
            tokens: fresh.pair(session),
            account: self.db.account(user).await?,
            created,
        })
    }

    /// Sign in with an ID token obtained on the device.
    pub async fn sign_in_id_token(&self, request: &IdTokenSignIn) -> Result<SignedIn, DbError> {
        let subject = self
            .subject(
                request.provider,
                request.id_token.expose(),
                request.nonce.expose(),
            )
            .await?;
        self.finish(request.provider.into(), &subject, &request.device)
            .await
    }

    /// Sign in with an authorization code from a browser flow.
    pub async fn sign_in_code(&self, request: &CodeSignIn) -> Result<SignedIn, DbError> {
        let id_token = self
            .exchange
            .exchange(
                request.provider,
                request.code.expose(),
                request.code_verifier.expose(),
                &request.redirect_uri,
            )
            .await
            .map_err(refusal)?;
        let subject = self
            .subject(request.provider, &id_token, request.nonce.expose())
            .await?;
        self.finish(request.provider.into(), &subject, &request.device)
            .await
    }

    /// Mail a one-time code for a new attempt (a few an hour per address
    /// and asking address block, a few dozen a day per address). The
    /// answer carries the attempt's secret: the code only works with it.
    pub async fn email_start(
        &self,
        request: &EmailStart,
        source: ClientKey,
    ) -> Result<EmailStarted, DbError> {
        let email = normalise_email(request.email.expose())
            .ok_or(DbError::Refused(ErrorCode::InvalidRequest))?;
        let hash = self.keyed.email(&email);
        let code = email_code()?;
        let attempt = Token::generate()?;
        self.db
            .issue_code(
                &hash,
                &attempt.hash,
                &self.keyed.source(source),
                &self.keyed.code(&hash, code.as_str()),
            )
            .await?
            .map_err(|_| DbError::Refused(ErrorCode::RateLimited))?;
        let minutes = crate::db::CODE_TTL_S / 60;
        let language = MailLanguage::from_tag(request.locale.as_deref());
        self.mailer
            .send_code(&email, &code.display(), language, minutes)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "sign-in code not sent");
                DbError::Refused(ErrorCode::ProviderUnavailable)
            })?;
        Ok(EmailStarted {
            attempt: myos_api::Secret(attempt.text),
            expires_in_s: crate::db::CODE_TTL_S,
        })
    }

    /// The identity subject of a correct mailed code of `attempt` (the
    /// code is used up). A missing attempt, a wrong code and a locked
    /// address all answer [`ErrorCode::InvalidCode`] or
    /// [`ErrorCode::RateLimited`], never which part was wrong.
    async fn email_subject(
        &self,
        email: &str,
        code: &str,
        attempt: Option<&str>,
    ) -> Result<String, DbError> {
        let invalid = DbError::Refused(ErrorCode::InvalidCode);
        let email = normalise_email(email).ok_or(DbError::Refused(ErrorCode::InvalidCode))?;
        let (Some(code), Some(attempt)) = (EmailCode::parse(code), attempt) else {
            return Err(invalid);
        };
        let hash = self.keyed.email(&email);
        match self
            .db
            .check_code(&self.keyed, &hash, &Token::hash_of(attempt), code.as_str())
            .await?
        {
            CodeCheck::Valid => Ok(hex(&hash)),
            CodeCheck::Wrong => Err(invalid),
            CodeCheck::Locked => Err(DbError::Refused(ErrorCode::RateLimited)),
        }
    }

    /// Sign in with a mailed code.
    pub async fn email_verify(&self, request: &EmailVerify) -> Result<SignedIn, DbError> {
        let subject = self
            .email_subject(
                request.email.expose(),
                request.code.expose(),
                request.attempt.as_ref().map(myos_api::Secret::expose),
            )
            .await?;
        self.finish(IdentityKind::Email, &subject, &request.device)
            .await
    }

    /// Rotate a refresh token.
    pub async fn refresh(&self, token: &str) -> Result<TokenPair, DbError> {
        let fresh = Fresh::generate()?;
        match self
            .db
            .refresh(&Token::hash_of(token), &fresh.access, &fresh.refresh)
            .await?
        {
            Refreshed::Rotated { session, .. } => Ok(fresh.pair(session)),
            Refreshed::Reused => {
                tracing::warn!("refresh token reused: session ended");
                Err(DbError::Refused(ErrorCode::InvalidToken))
            }
            Refreshed::Invalid => Err(DbError::Refused(ErrorCode::InvalidToken)),
            Refreshed::Deleted => Err(DbError::Refused(ErrorCode::AccountDeleted)),
        }
    }

    /// Link a provider account to `user`; the account's devices are told.
    pub async fn link_id_token(&self, user: Uuid, request: &LinkIdToken) -> Result<(), DbError> {
        let subject = self
            .subject(
                request.provider,
                request.id_token.expose(),
                request.nonce.expose(),
            )
            .await?;
        self.db
            .link_identity(user, request.provider.into(), &subject)
            .await?;
        self.db
            .security_notice(user, crate::db::SECURITY_IDENTITY_LINKED)
            .await
    }

    /// Link an address to `user`; the account's devices are told.
    pub async fn link_email(&self, user: Uuid, request: &LinkEmail) -> Result<(), DbError> {
        let subject = self
            .email_subject(
                request.email.expose(),
                request.code.expose(),
                request.attempt.as_ref().map(myos_api::Secret::expose),
            )
            .await?;
        self.db
            .link_identity(user, IdentityKind::Email, &subject)
            .await?;
        self.db
            .security_notice(user, crate::db::SECURITY_IDENTITY_LINKED)
            .await
    }

    /// `session` of `user` proves its owner again with an ID token of one
    /// of the account's identities.
    pub async fn reauth_id_token(
        &self,
        user: Uuid,
        session: Uuid,
        request: &ReauthIdToken,
    ) -> Result<Reauthenticated, DbError> {
        let subject = self
            .subject(
                request.provider,
                request.id_token.expose(),
                request.nonce.expose(),
            )
            .await?;
        self.db
            .reverify(user, session, request.provider.into(), &subject)
            .await?;
        Ok(Reauthenticated {
            valid_for_s: myos_api::auth::REAUTH_TTL_S,
        })
    }

    /// The same with a browser flow's authorization code (exchanged once
    /// for the ID token).
    pub async fn reauth_code(
        &self,
        user: Uuid,
        session: Uuid,
        request: &ReauthCode,
    ) -> Result<Reauthenticated, DbError> {
        let id_token = self
            .exchange
            .exchange(
                request.provider,
                request.code.expose(),
                request.code_verifier.expose(),
                &request.redirect_uri,
            )
            .await
            .map_err(refusal)?;
        let subject = self
            .subject(request.provider, &id_token, request.nonce.expose())
            .await?;
        self.db
            .reverify(user, session, request.provider.into(), &subject)
            .await?;
        Ok(Reauthenticated {
            valid_for_s: myos_api::auth::REAUTH_TTL_S,
        })
    }

    /// The same with a code mailed to one of the account's addresses.
    pub async fn reauth_email(
        &self,
        user: Uuid,
        session: Uuid,
        request: &ReauthEmail,
    ) -> Result<Reauthenticated, DbError> {
        let subject = self
            .email_subject(
                request.email.expose(),
                request.code.expose(),
                Some(request.attempt.expose()),
            )
            .await?;
        self.db
            .reverify(user, session, IdentityKind::Email, &subject)
            .await?;
        Ok(Reauthenticated {
            valid_for_s: myos_api::auth::REAUTH_TTL_S,
        })
    }
}
