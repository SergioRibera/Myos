//! Who is calling: bearer access tokens of signed-in sessions, plus static
//! development tokens behind the `dev-auth` feature.

use std::future::Future;
use std::pin::Pin;

use uuid::Uuid;

#[cfg(feature = "dev-auth")]
use crate::db::AccountState;
use crate::db::{Access, Db, DbError};
use crate::secret::Token;

/// An authenticated caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Principal {
    /// Account.
    pub user: Uuid,
    /// Session, for signed-in devices (development tokens have none).
    pub session: Option<Uuid>,
}

/// What a bearer token is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authenticated {
    /// A caller.
    User(Principal),
    /// The token belonged to a deleted account (`410`: wipe the device).
    Deleted,
    /// Not valid (`401`).
    Invalid,
}

/// The future of [`Authenticator::authenticate`].
pub type AuthFuture<'a> = Pin<Box<dyn Future<Output = Result<Authenticated, DbError>> + Send + 'a>>;

/// Maps a bearer token to its caller.
pub trait Authenticator: Send + Sync + 'static {
    /// The caller of `token`.
    fn authenticate<'a>(&'a self, token: &'a str) -> AuthFuture<'a>;
}

/// Access tokens of sessions in the database.
#[derive(Debug, Clone)]
pub struct SessionAuth {
    db: Db,
    #[cfg(feature = "dev-auth")]
    dev: DevTokens,
}

impl SessionAuth {
    /// Sessions of `db`.
    #[must_use]
    #[cfg_attr(
        not(feature = "dev-auth"),
        expect(
            clippy::missing_const_for_fn,
            reason = "not const with development tokens"
        )
    )]
    pub fn new(db: Db) -> Self {
        Self {
            db,
            #[cfg(feature = "dev-auth")]
            dev: DevTokens::default(),
        }
    }

    /// Also accept static development tokens.
    #[cfg(feature = "dev-auth")]
    #[must_use]
    pub fn with_dev_tokens(mut self, dev: DevTokens) -> Self {
        self.dev = dev;
        self
    }
}

impl Authenticator for SessionAuth {
    fn authenticate<'a>(&'a self, token: &'a str) -> AuthFuture<'a> {
        Box::pin(async move {
            #[cfg(feature = "dev-auth")]
            if let Some(user) = self.dev.user(token) {
                self.db.ensure_account(user).await?;
                return Ok(match self.db.account_state(user).await? {
                    AccountState::Deleted => Authenticated::Deleted,
                    AccountState::Active | AccountState::PendingDeletion => {
                        Authenticated::User(Principal {
                            user,
                            session: None,
                        })
                    }
                });
            }
            Ok(
                match self.db.resolve_access(&Token::hash_of(token)).await? {
                    Access::User { user, session } => Authenticated::User(Principal {
                        user,
                        session: Some(session),
                    }),
                    Access::Deleted => Authenticated::Deleted,
                    Access::Invalid => Authenticated::Invalid,
                },
            )
        })
    }
}

/// Static tokens for development and tests, from `MYOS_DEV_TOKENS`
/// (`token=uuid,token=uuid`). Never enabled in release builds.
#[cfg(feature = "dev-auth")]
#[derive(Debug, Default, Clone)]
pub struct DevTokens {
    tokens: std::collections::HashMap<String, Uuid>,
}

#[cfg(feature = "dev-auth")]
impl DevTokens {
    /// Parse `token=uuid` pairs separated by commas; malformed pairs are
    /// skipped.
    #[must_use]
    pub fn parse(spec: &str) -> Self {
        let tokens = spec
            .split(',')
            .filter_map(|pair| {
                let (token, user) = pair.split_once('=')?;
                Some((token.trim().to_owned(), user.trim().parse().ok()?))
            })
            .collect();
        Self { tokens }
    }

    /// Add one token.
    #[must_use]
    pub fn with(mut self, token: &str, user: Uuid) -> Self {
        self.tokens.insert(token.to_owned(), user);
        self
    }

    fn user(&self, token: &str) -> Option<Uuid> {
        self.tokens.get(token).copied()
    }
}
