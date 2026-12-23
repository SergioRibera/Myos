//! Errors of the use cases and what the UI shows for them.
//!
//! [`AppError`] keeps the cause for logs; [`AppError::user_error`] turns it
//! into a [`UserError`]: a message id from the app's translation catalog
//! plus typed parameters. No user-facing text is built here.

use jiff::civil::Date;
use myos_api::ErrorCode;
use myos_sync_http::api::ApiError;

/// Message ids of everything that can go wrong, as the UI catalogs name
/// them (`error-<id>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorId {
    /// The server cannot be reached; the action can be retried online.
    Offline,
    /// The server failed or answered something unreadable.
    ServerUnavailable,
    /// Too many requests: wait a moment.
    RateLimited,
    /// The session ended: sign in again.
    SignInRequired,
    /// The user closed the provider's sign-in.
    SignInCancelled,
    /// The provider refused or failed the sign-in.
    SignInFailed,
    /// The provider (or the mail server) did not answer.
    ProviderUnavailable,
    /// The mailed code is wrong, expired or used up.
    InvalidCode,
    /// An invitation, share or link token is not valid.
    InvalidLink,
    /// The account was deleted; local data was erased.
    AccountDeleted,
    /// The account is scheduled for deletion: changes are frozen.
    DeletionPending,
    /// The caller may not do this.
    Forbidden,
    /// It no longer exists.
    NotFound,
    /// It conflicts with the current state (reload).
    Conflict,
    /// The organization has no free professional seat.
    SeatLimit,
    /// The organization has no room for another client.
    ClientLimit,
    /// The link with that professional ended.
    LinkInactive,
    /// No consent covers that data.
    NoGrant,
    /// The share link expired or was revoked.
    ShareUnavailable,
    /// The share link reached its use limit.
    ShareExhausted,
    /// The identity belongs to another account.
    IdentityInUse,
    /// The last way to sign in cannot be removed.
    LastIdentity,
    /// A value is out of range or malformed (parameter `field`).
    InvalidInput,
    /// This app version is too old: update it.
    UpdateRequired,
    /// The database cannot be opened (no credential store, disk failure).
    DatabaseUnavailable,
    /// The device holds another account's data.
    AccountMismatch,
    /// The change needs a fresh confirmation of who owns the session
    /// (adding or removing a way to sign in, asking for deletion).
    ReauthRequired,
    /// The confirmation used a way to sign in of another account.
    NotThisAccount,
    /// Local changes are not on the server (parameters `pending` and
    /// `failed`): erasing now would lose them.
    UnsyncedChanges,
    /// The file was imported before.
    AlreadyImported,
    /// The file is not a CSV this build reads.
    ImportUnreadable,
    /// The file has no date or exercise column: not a known export.
    ImportUnknownFormat,
    /// The file is larger than an import takes.
    ImportTooLarge,
    /// Saving failed (disk, database).
    StorageFailed,
    /// The platform refused a permission (health data, notifications).
    PermissionDenied,
    /// The platform service is missing (no health store, no notifications).
    PlatformUnavailable,
    /// Anything else.
    Unexpected,
}

impl ErrorId {
    /// The catalog id of the message.
    #[must_use]
    pub const fn message_id(self) -> &'static str {
        match self {
            Self::Offline => "error-offline",
            Self::ServerUnavailable => "error-server-unavailable",
            Self::RateLimited => "error-rate-limited",
            Self::SignInRequired => "error-sign-in-required",
            Self::SignInCancelled => "error-sign-in-cancelled",
            Self::SignInFailed => "error-sign-in-failed",
            Self::ProviderUnavailable => "error-provider-unavailable",
            Self::InvalidCode => "error-invalid-code",
            Self::InvalidLink => "error-invalid-link",
            Self::AccountDeleted => "error-account-deleted",
            Self::DeletionPending => "error-deletion-pending",
            Self::Forbidden => "error-forbidden",
            Self::NotFound => "error-not-found",
            Self::Conflict => "error-conflict",
            Self::SeatLimit => "error-seat-limit",
            Self::ClientLimit => "error-client-limit",
            Self::LinkInactive => "error-link-inactive",
            Self::NoGrant => "error-no-grant",
            Self::ShareUnavailable => "error-share-unavailable",
            Self::ShareExhausted => "error-share-exhausted",
            Self::IdentityInUse => "error-identity-in-use",
            Self::LastIdentity => "error-last-identity",
            Self::InvalidInput => "error-invalid-input",
            Self::UpdateRequired => "error-update-required",
            Self::DatabaseUnavailable => "error-database-unavailable",
            Self::AccountMismatch => "error-account-mismatch",
            Self::UnsyncedChanges => "error-unsynced-changes",
            Self::ReauthRequired => "error-reauth-required",
            Self::NotThisAccount => "error-not-this-account",
            Self::AlreadyImported => "error-already-imported",
            Self::ImportUnreadable => "error-import-unreadable",
            Self::ImportUnknownFormat => "error-import-unknown-format",
            Self::ImportTooLarge => "error-import-too-large",
            Self::StorageFailed => "error-storage-failed",
            Self::PermissionDenied => "error-permission-denied",
            Self::PlatformUnavailable => "error-platform-unavailable",
            Self::Unexpected => "error-unexpected",
        }
    }

    /// Whether trying again later can succeed without the user changing
    /// anything (the UI offers "retry").
    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Self::Offline | Self::ServerUnavailable | Self::RateLimited | Self::ProviderUnavailable
        )
    }
}

/// A typed message parameter; the UI formats it for the locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Param {
    /// A count.
    Count(i64),
    /// A calendar day.
    Day(Date),
    /// An instant, Unix milliseconds.
    Instant(i64),
    /// A machine name (a field id), never free text for the user.
    Key(&'static str),
}

/// What the UI shows for a failure: message id and named parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserError {
    /// Which message.
    pub id: ErrorId,
    /// Its parameters, by name.
    pub params: Vec<(&'static str, Param)>,
}

impl UserError {
    /// A message without parameters.
    #[must_use]
    pub const fn new(id: ErrorId) -> Self {
        Self {
            id,
            params: Vec::new(),
        }
    }

    /// Add a parameter.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: Param) -> Self {
        self.params.push((name, value));
        self
    }
}

impl From<ErrorId> for UserError {
    fn from(id: ErrorId) -> Self {
        Self::new(id)
    }
}

/// A failed platform service the app shell provides (credential store,
/// notifications, health data).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    /// The service is missing on this device.
    #[error("{service} is unavailable")]
    Unavailable {
        /// Which service.
        service: &'static str,
    },
    /// The user or the system refused the permission it needs.
    #[error("{service}: permission denied")]
    Denied {
        /// Which service.
        service: &'static str,
    },
    /// The service failed.
    #[error("{service} failed: {message}")]
    Failed {
        /// Which service.
        service: &'static str,
        /// The platform's description, for logs.
        message: String,
    },
}

/// A use case failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AppError {
    /// The local database failed `operation`.
    #[error("{operation} failed")]
    Store {
        /// What was being done.
        operation: &'static str,
        /// The database error.
        #[source]
        source: myos_store::Error,
    },
    /// The server call `operation` failed.
    #[error("{operation} failed")]
    Api {
        /// What was being done.
        operation: &'static str,
        /// The client error.
        #[source]
        source: ApiError,
    },
    /// The call needs an account and none is signed in.
    #[error("not signed in")]
    SignedOut,
    /// The session can no longer be refreshed: sign in again.
    #[error("sign-in required")]
    SignInRequired,
    /// The account was deleted on the server; local data was erased.
    #[error("account deleted")]
    AccountDeleted,
    /// The sign-in provider failed.
    #[error("sign-in provider failed")]
    Provider(#[source] crate::platform::SignInError),
    /// A platform service failed.
    #[error(transparent)]
    Platform(#[from] PlatformError),
    /// An input is out of range or malformed.
    #[error("invalid {field}")]
    Invalid {
        /// Machine name of the field.
        field: &'static str,
    },
    /// The database could not be opened at start.
    #[error("database unavailable")]
    DatabaseUnavailable,
    /// A confirmation of who owns the session used a way to sign in that
    /// belongs to another account (or none).
    #[error("identity of another account")]
    NotThisAccount,
    /// Local changes did not reach the server: the erase that asked for
    /// it was not done.
    #[error("{pending} pending and {failed} failed local changes")]
    Unsynced {
        /// Changes still waiting to be sent.
        pending: u32,
        /// Changes the server refused or that wait for an app update.
        failed: u32,
    },
    /// A received payload (delivery, share, client row) is unreadable.
    #[error("unreadable {what}")]
    Unreadable {
        /// What it was.
        what: &'static str,
    },
    /// A file to import is not one this build reads.
    #[error("import file: {0:?}")]
    ImportFile(crate::imports::ImportFileProblem),
    /// A file on the device could not be written or read during
    /// `operation`.
    #[error("{operation} failed")]
    File {
        /// What was being done.
        operation: &'static str,
        /// The file error.
        #[source]
        source: std::io::Error,
    },
}

impl AppError {
    /// Wrap a store error with the operation that failed.
    #[must_use]
    pub const fn store(operation: &'static str, source: myos_store::Error) -> Self {
        Self::Store { operation, source }
    }

    /// Wrap an API error with the operation that failed.
    #[must_use]
    pub const fn api(operation: &'static str, source: ApiError) -> Self {
        Self::Api { operation, source }
    }

    /// Whether the failure was a connection problem (the device is
    /// offline or the server unreachable).
    #[must_use]
    pub const fn is_offline(&self) -> bool {
        matches!(
            self,
            Self::Api {
                source: ApiError::Request(_),
                ..
            }
        )
    }

    /// What the UI shows.
    #[must_use]
    pub fn user_error(&self) -> UserError {
        match self {
            Self::Store { source, .. } => store_error(source),
            Self::Api { source, .. } => api_error(source),
            Self::SignedOut | Self::SignInRequired => ErrorId::SignInRequired.into(),
            Self::AccountDeleted => ErrorId::AccountDeleted.into(),
            Self::Provider(error) => match error {
                crate::platform::SignInError::Cancelled => ErrorId::SignInCancelled.into(),
                crate::platform::SignInError::Unavailable => ErrorId::ProviderUnavailable.into(),
                crate::platform::SignInError::Failed(_) => ErrorId::SignInFailed.into(),
            },
            Self::Platform(PlatformError::Unavailable { service }) => {
                UserError::new(ErrorId::PlatformUnavailable).with("service", Param::Key(service))
            }
            Self::Platform(PlatformError::Denied { service }) => {
                UserError::new(ErrorId::PermissionDenied).with("service", Param::Key(service))
            }
            Self::Platform(PlatformError::Failed { service, .. }) => {
                UserError::new(ErrorId::Unexpected).with("service", Param::Key(service))
            }
            Self::Invalid { field } => {
                UserError::new(ErrorId::InvalidInput).with("field", Param::Key(field))
            }
            Self::DatabaseUnavailable => ErrorId::DatabaseUnavailable.into(),
            Self::NotThisAccount => ErrorId::NotThisAccount.into(),
            Self::Unsynced { pending, failed } => UserError::new(ErrorId::UnsyncedChanges)
                .with("pending", Param::Count(i64::from(*pending)))
                .with("failed", Param::Count(i64::from(*failed))),
            Self::Unreadable { what } => {
                UserError::new(ErrorId::Unexpected).with("what", Param::Key(what))
            }
            Self::File { .. } => ErrorId::StorageFailed.into(),
            Self::ImportFile(problem) => match problem {
                crate::imports::ImportFileProblem::Unreadable => ErrorId::ImportUnreadable.into(),
                crate::imports::ImportFileProblem::UnknownFormat => {
                    ErrorId::ImportUnknownFormat.into()
                }
                crate::imports::ImportFileProblem::TooLarge => ErrorId::ImportTooLarge.into(),
            },
        }
    }
}

fn store_error(error: &myos_store::Error) -> UserError {
    use myos_store::Error as E;
    match error {
        E::ReadOnly | E::NewerSchema { .. } => ErrorId::UpdateRequired.into(),
        E::WrongKey | E::DerivedUnreadable => ErrorId::DatabaseUnavailable.into(),
        E::AccountMismatch => ErrorId::AccountMismatch.into(),
        E::AlreadyImported => ErrorId::AlreadyImported.into(),
        E::NotFound(what) => UserError::new(ErrorId::NotFound).with("what", Param::Key(what)),
        E::OutOfRange(field) => {
            UserError::new(ErrorId::InvalidInput).with("field", Param::Key(field))
        }
        E::Profile(_) => UserError::new(ErrorId::InvalidInput).with("field", Param::Key("profile")),
        E::Measurement(_) => {
            UserError::new(ErrorId::InvalidInput).with("field", Param::Key("measurement"))
        }
        E::CheckIn(_) => {
            UserError::new(ErrorId::InvalidInput).with("field", Param::Key("check_in"))
        }
        E::Cycle(_) | E::CycleUnavailable(_) => {
            UserError::new(ErrorId::InvalidInput).with("field", Param::Key("cycle"))
        }
        E::Schedule(_) => {
            UserError::new(ErrorId::InvalidInput).with("field", Param::Key("schedule"))
        }
        E::Plan(_) => UserError::new(ErrorId::InvalidInput).with("field", Param::Key("plan")),
        E::Transport(_) => ErrorId::Offline.into(),
        E::NoAccount => ErrorId::SignInRequired.into(),
        _ => ErrorId::StorageFailed.into(),
    }
}

fn api_error(error: &ApiError) -> UserError {
    match error {
        ApiError::Request(_) => ErrorId::Offline.into(),
        ApiError::Server {
            code: Some(code), ..
        } => code_error(*code).into(),
        ApiError::Server { status, .. } => match status {
            401 => ErrorId::SignInRequired,
            410 => ErrorId::AccountDeleted,
            429 => ErrorId::RateLimited,
            _ => ErrorId::ServerUnavailable,
        }
        .into(),
        ApiError::NotSignedIn => ErrorId::SignInRequired.into(),
        _ => ErrorId::ServerUnavailable.into(),
    }
}

/// The message for a server error code.
#[must_use]
pub const fn code_error(code: ErrorCode) -> ErrorId {
    match code {
        ErrorCode::Unauthorized => ErrorId::SignInRequired,
        ErrorCode::ReauthRequired => ErrorId::ReauthRequired,
        ErrorCode::AccountDeleted => ErrorId::AccountDeleted,
        ErrorCode::Forbidden => ErrorId::Forbidden,
        ErrorCode::NotFound => ErrorId::NotFound,
        ErrorCode::Conflict => ErrorId::Conflict,
        ErrorCode::InvalidRequest | ErrorCode::TooLarge => ErrorId::InvalidInput,
        ErrorCode::RateLimited => ErrorId::RateLimited,
        ErrorCode::IdentityInUse => ErrorId::IdentityInUse,
        ErrorCode::LastIdentity => ErrorId::LastIdentity,
        ErrorCode::InvalidToken | ErrorCode::InvalidNonce => ErrorId::InvalidLink,
        ErrorCode::InvalidCode => ErrorId::InvalidCode,
        ErrorCode::ProviderUnavailable | ErrorCode::ProviderNotConfigured => {
            ErrorId::ProviderUnavailable
        }
        ErrorCode::DeletionPending => ErrorId::DeletionPending,
        ErrorCode::SeatLimit => ErrorId::SeatLimit,
        ErrorCode::ClientLimit => ErrorId::ClientLimit,
        ErrorCode::LinkInactive => ErrorId::LinkInactive,
        ErrorCode::NoGrant => ErrorId::NoGrant,
        ErrorCode::ShareUnavailable => ErrorId::ShareUnavailable,
        ErrorCode::ShareExhausted => ErrorId::ShareExhausted,
        ErrorCode::Internal => ErrorId::ServerUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_codes_become_message_ids() {
        let error = AppError::api(
            "accept link",
            ApiError::Server {
                status: 409,
                code: Some(ErrorCode::ClientLimit),
            },
        );
        assert_eq!(error.user_error().id, ErrorId::ClientLimit);
        assert_eq!(ErrorId::ClientLimit.message_id(), "error-client-limit");
        let bare = AppError::api(
            "x",
            ApiError::Server {
                status: 429,
                code: None,
            },
        );
        assert_eq!(bare.user_error().id, ErrorId::RateLimited);
        assert!(ErrorId::RateLimited.retryable());
        assert!(!ErrorId::Forbidden.retryable());
    }

    #[test]
    fn store_errors_name_the_field() {
        let error = AppError::store("log set", myos_store::Error::OutOfRange("reps"));
        assert_eq!(
            error.user_error(),
            UserError::new(ErrorId::InvalidInput).with("field", Param::Key("reps"))
        );
        let read_only = AppError::store("log set", myos_store::Error::ReadOnly);
        assert_eq!(read_only.user_error().id, ErrorId::UpdateRequired);
    }

    #[test]
    fn every_message_id_is_distinct() {
        use ErrorId as E;
        let all = [
            E::Offline,
            E::ServerUnavailable,
            E::RateLimited,
            E::SignInRequired,
            E::SignInCancelled,
            E::SignInFailed,
            E::ProviderUnavailable,
            E::InvalidCode,
            E::InvalidLink,
            E::AccountDeleted,
            E::DeletionPending,
            E::Forbidden,
            E::NotFound,
            E::Conflict,
            E::SeatLimit,
            E::ClientLimit,
            E::LinkInactive,
            E::NoGrant,
            E::ShareUnavailable,
            E::ShareExhausted,
            E::IdentityInUse,
            E::LastIdentity,
            E::InvalidInput,
            E::UpdateRequired,
            E::DatabaseUnavailable,
            E::AccountMismatch,
            E::UnsyncedChanges,
            E::ReauthRequired,
            E::NotThisAccount,
            E::AlreadyImported,
            E::StorageFailed,
            E::PermissionDenied,
            E::PlatformUnavailable,
            E::Unexpected,
        ];
        let ids: std::collections::HashSet<_> = all.iter().map(|id| id.message_id()).collect();
        assert_eq!(ids.len(), all.len());
    }
}
