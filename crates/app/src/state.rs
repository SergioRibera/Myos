//! Every state a screen can be in, so the UI renders each one explicitly.
//!
//! - [`Screen`]: data read from the device. Reads are immediate, so there
//!   is no loading state; a screen is ready, empty for a known reason, or
//!   failed.
//! - [`Remote`]: data that comes from the server (consent, the professional
//!   panel, organizations). It loads, can be served from the last answer
//!   while offline, and can need a new sign-in.

use crate::error::{AppError, ErrorId, UserError};

/// Why a screen has nothing to show; each reason has its own empty state
/// (illustration, call to action).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Empty {
    /// Nothing logged yet (first use).
    NothingYet,
    /// Nothing in the chosen period.
    NothingInPeriod,
    /// The exercise catalog is not installed yet.
    NoCatalog,
    /// No goal is set, so there are no ranges to compare with.
    NoGoal,
    /// The feature is off for this profile (cycle tracking).
    NotEnabled,
    /// Not signed in: the feature needs an account.
    SignedOut,
    /// A professional with no clients yet.
    NoClients,
    /// The client shared none of that data.
    NotShared,
}

/// A screen fed from the device database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen<T> {
    /// The data.
    Ready(T),
    /// Nothing to show, and why.
    Empty(Empty),
    /// The read failed.
    Failed(UserError),
}

impl<T> Screen<T> {
    /// The data, if ready.
    pub const fn data(&self) -> Option<&T> {
        match self {
            Self::Ready(data) => Some(data),
            Self::Empty(_) | Self::Failed(_) => None,
        }
    }

    /// `Ready` from a result.
    pub fn from_result(result: Result<T, AppError>) -> Self {
        match result {
            Ok(data) => Self::Ready(data),
            Err(error) => Self::Failed(error.user_error()),
        }
    }

    /// `Ready` unless `empty` says why there is nothing.
    pub fn from_result_or_empty(
        result: Result<T, AppError>,
        empty: impl FnOnce(&T) -> Option<Empty>,
    ) -> Self {
        match result {
            Ok(data) => empty(&data).map_or_else(|| Self::Ready(data), Self::Empty),
            Err(error) => Self::Failed(error.user_error()),
        }
    }
}

/// Server data and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Remote<T> {
    /// Never asked for.
    #[default]
    Idle,
    /// Being fetched; `previous` is the last answer, shown meanwhile.
    Loading {
        /// Last answer.
        previous: Option<T>,
    },
    /// The answer.
    Ready {
        /// What the server said.
        data: T,
        /// When, Unix milliseconds.
        fetched_at_ms: i64,
    },
    /// The server is unreachable; `previous` is shown as of `fetched_at_ms`.
    Offline {
        /// Last answer.
        previous: Option<T>,
        /// When the last answer arrived.
        fetched_at_ms: Option<i64>,
    },
    /// The call failed for another reason.
    Failed {
        /// What the UI shows.
        error: UserError,
        /// Last answer.
        previous: Option<T>,
    },
    /// Not signed in, or the session ended.
    SignInRequired,
}

impl<T: Clone> Remote<T> {
    /// The freshest data available, whatever the state.
    pub const fn data(&self) -> Option<&T> {
        match self {
            Self::Ready { data, .. } => Some(data),
            Self::Loading { previous }
            | Self::Offline { previous, .. }
            | Self::Failed { previous, .. } => previous.as_ref(),
            Self::Idle | Self::SignInRequired => None,
        }
    }

    /// The loading state that keeps what is shown.
    #[must_use]
    pub fn loading(&self) -> Self {
        Self::Loading {
            previous: self.data().cloned(),
        }
    }

    /// The state after a call answered `result` at `now_ms`.
    #[must_use]
    pub fn settle(&self, result: Result<T, AppError>, now_ms: i64) -> Self {
        match result {
            Ok(data) => Self::Ready {
                data,
                fetched_at_ms: now_ms,
            },
            Err(AppError::SignedOut | AppError::SignInRequired | AppError::AccountDeleted) => {
                Self::SignInRequired
            }
            Err(error) if error.is_offline() => Self::Offline {
                previous: self.data().cloned(),
                fetched_at_ms: self.fetched_at_ms(),
            },
            Err(error) => {
                let error = error.user_error();
                if error.id == ErrorId::SignInRequired {
                    Self::SignInRequired
                } else {
                    Self::Failed {
                        error,
                        previous: self.data().cloned(),
                    }
                }
            }
        }
    }

    const fn fetched_at_ms(&self) -> Option<i64> {
        match self {
            Self::Ready { fetched_at_ms, .. } => Some(*fetched_at_ms),
            Self::Offline { fetched_at_ms, .. } => *fetched_at_ms,
            Self::Idle | Self::Loading { .. } | Self::Failed { .. } | Self::SignInRequired => None,
        }
    }
}

/// Progress of a one-off command the user started (send, accept, revoke):
/// the button shows a spinner while `Running` and the error after.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Action {
    /// Nothing running.
    #[default]
    Idle,
    /// Running.
    Running,
    /// Finished.
    Done,
    /// Failed.
    Failed(UserError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use myos_sync_http::api::ApiError;

    #[test]
    fn remote_keeps_the_last_answer_through_failures() {
        let ready = Remote::Idle.settle(Ok(vec![1]), 10);
        assert_eq!(ready.data(), Some(&vec![1]));
        let loading = ready.loading();
        assert_eq!(loading.data(), Some(&vec![1]));
        let failed = loading.settle(
            Err(AppError::api(
                "links",
                ApiError::Server {
                    status: 500,
                    code: None,
                },
            )),
            20,
        );
        assert!(matches!(failed, Remote::Failed { .. }));
        assert_eq!(failed.data(), Some(&vec![1]));
        assert_eq!(
            failed.settle(Err(AppError::SignInRequired), 30),
            Remote::SignInRequired
        );
    }

    #[test]
    fn screens_report_why_they_are_empty() {
        let screen = Screen::from_result_or_empty(Ok(Vec::<u8>::new()), |rows| {
            rows.is_empty().then_some(Empty::NothingYet)
        });
        assert_eq!(screen, Screen::Empty(Empty::NothingYet));
        let failed: Screen<u8> =
            Screen::from_result(Err(AppError::store("read", myos_store::Error::WrongKey)));
        assert!(
            matches!(failed, Screen::Failed(error) if error.id == ErrorId::DatabaseUnavailable)
        );
    }
}
