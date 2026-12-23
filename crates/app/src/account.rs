//! The account: signed-in devices, ways to sign in, what the server keeps
//! (export), an encrypted export of the device's data, deletion with its
//! grace period, and the summary professionals see.

use std::path::Path;
use std::sync::Arc;

use myos_api::Secret;
use myos_api::account::{AccountExport, DeletionScheduled};
use myos_api::auth::{
    EmailStart, IdentityInfo, LinkEmail, LinkIdToken, ReauthCode, ReauthEmail, ReauthIdToken,
    Reauthenticated, SessionInfo,
};
use myos_api::summary::{Alert, AlertKind, MapCell, PublishSummary};
use myos_core::volume::DaySpan;
use myos_sync_http::api::apple_nonce;
use uuid::Uuid;

use crate::Core;
use crate::auth::AuthState;
use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::platform::{Credential, CredentialRequest, SignInMethod};
use crate::state::Remote;

/// Days since 1970-01-01 of a date, as the API counts them.
pub(crate) fn day_number(day: jiff::civil::Date) -> Option<i32> {
    day.since(jiff::civil::date(1970, 1, 1))
        .ok()
        .map(|span| span.get_days())
}

/// The wire kind of a device alert.
const fn wire_alert(kind: myos_core::alerts::AlertKind) -> AlertKind {
    use myos_core::alerts::AlertKind as Device;
    match kind {
        Device::NoTraining => AlertKind::NoTraining,
        Device::Imbalance => AlertKind::Imbalance,
        Device::WeightOffTrack => AlertKind::WeightOffTrack,
        Device::EffortRising => AlertKind::EffortRising,
        Device::DietOffPlan => AlertKind::DietOffPlan,
    }
}

/// Account use cases.
#[derive(Debug)]
pub struct Account<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> Account<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    pub(crate) fn core(&self) -> &Core<B> {
        &self.core
    }

    /// Fetch the signed-in devices into `slot`.
    pub fn load_sessions(&self, slot: &Observable<Remote<Vec<SessionInfo>>>) {
        self.core.fetch(slot, |core| {
            core.session.call("read sessions", Backend::sessions)
        });
    }

    /// Sign another device out.
    pub fn end_session(&self, session: Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("end session", |api| api.end_session(session))
    }

    /// Fetch the ways to sign in into `slot`.
    pub fn load_identities(&self, slot: &Observable<Remote<Vec<IdentityInfo>>>) {
        self.core.fetch(slot, |core| {
            core.session.call("read identities", Backend::identities)
        });
    }

    /// Add a provider account as a way to sign in (native methods: the
    /// browser flows give a code the server only takes for sign-in).
    pub fn link_provider(&self, method: SignInMethod) -> Result<Vec<IdentityInfo>, AppError> {
        let session = &self.core.session;
        let nonce = session.call_public("sign-in nonce", Backend::nonce)?.nonce;
        let request = CredentialRequest {
            method,
            apple_nonce: apple_nonce(&nonce),
            nonce: nonce.clone(),
        };
        let credential = self
            .core
            .platform
            .sign_in
            .credential(&request)
            .map_err(AppError::Provider)?;
        let Credential::IdToken(id_token) = credential else {
            return Err(AppError::Invalid {
                field: "sign_in_method",
            });
        };
        let link = LinkIdToken {
            provider: method.provider(),
            id_token,
            nonce,
        };
        session.call("link identity", |api| api.link_id_token(&link))
    }

    /// Mail a code to add `email` as a way to sign in.
    pub fn start_link_email(&self, email: &str) -> Result<(), AppError> {
        let request = EmailStart {
            email: Secret(email.trim().to_owned()),
            locale: Some(self.core.language()),
        };
        let started = self
            .core
            .session
            .call_public("mail code", |api| api.email_start_attempt(&request))?;
        self.core.session.remember_attempt(email, started.attempt);
        Ok(())
    }

    /// Add `email` with the mailed code.
    pub fn link_email(&self, email: &str, code: &str) -> Result<Vec<IdentityInfo>, AppError> {
        let request = LinkEmail {
            email: Secret(email.trim().to_owned()),
            code: Secret(
                myos_api::auth::EmailCode::parse(code)
                    .ok_or(AppError::Invalid { field: "code" })?
                    .as_str()
                    .to_owned(),
            ),
            attempt: self.core.session.attempt_for(email),
        };
        self.core
            .session
            .call("link address", |api| api.link_email(&request))
    }

    /// Confirm who owns the session with a provider: a native method's ID
    /// token, or a browser method's code the server exchanges (Apple on
    /// Android and desktop). Opens adding or removing ways to sign in and
    /// asking for deletion for a few minutes.
    pub fn reauthenticate_provider(&self, method: SignInMethod) -> Result<(), AppError> {
        let session = &self.core.session;
        let nonce = session.call_public("sign-in nonce", Backend::nonce)?.nonce;
        let request = CredentialRequest {
            method,
            apple_nonce: apple_nonce(&nonce),
            nonce: nonce.clone(),
        };
        let credential = self
            .core
            .platform
            .sign_in
            .credential(&request)
            .map_err(AppError::Provider)?;
        let provider = method.provider();
        match credential {
            Credential::IdToken(id_token) => {
                let request = ReauthIdToken {
                    provider,
                    id_token,
                    nonce,
                };
                not_this_account(
                    session.call("confirm identity", |api| api.reauth_id_token(&request)),
                )
            }
            Credential::AuthorizationCode {
                code,
                verifier,
                redirect_uri,
            } => {
                let request = ReauthCode {
                    provider,
                    code,
                    code_verifier: verifier,
                    redirect_uri,
                    nonce,
                };
                not_this_account(session.call("confirm identity", |api| api.reauth_code(&request)))
            }
        }
    }

    /// Mail a code to `email` (a way to sign in of this account) to confirm
    /// who owns the session.
    pub fn start_reauth_email(&self, email: &str) -> Result<(), AppError> {
        self.start_link_email(email)
    }

    /// Confirm who owns the session with the code mailed to `email`.
    pub fn reauthenticate_email(&self, email: &str, code: &str) -> Result<(), AppError> {
        let code =
            myos_api::auth::EmailCode::parse(code).ok_or(AppError::Invalid { field: "code" })?;
        let attempt = self
            .core
            .session
            .attempt_for(email)
            .ok_or(AppError::Invalid { field: "code" })?;
        let request = ReauthEmail {
            email: Secret(email.trim().to_owned()),
            code: Secret(code.as_str().to_owned()),
            attempt,
        };
        not_this_account(
            self.core
                .session
                .call("confirm identity", |api| api.reauth_email(&request)),
        )
    }

    /// Remove a way to sign in (never the last).
    pub fn unlink(&self, identity: Uuid) -> Result<(), AppError> {
        self.core
            .session
            .call("unlink identity", |api| api.unlink_identity(identity))
    }

    /// Fetch what the server keeps about the account into `slot`.
    pub fn load_server_export(&self, slot: &Observable<Remote<AccountExport>>) {
        self.core.fetch(slot, |core| {
            core.session.call("export account", Backend::export)
        });
    }

    /// Write an encrypted export of this device's data to `dest`, locked
    /// with `passphrase` (works without an account). Returns its size in
    /// bytes.
    pub fn export_local(&self, dest: &Path, passphrase: &str) -> Result<u64, AppError> {
        if passphrase.chars().count() < myos_store::MIN_PASSPHRASE_CHARS {
            return Err(AppError::Invalid {
                field: "passphrase",
            });
        }
        self.core
            .db
            .read("export data", |store| store.export_to(dest, passphrase))?;
        std::fs::metadata(dest)
            .map(|meta| meta.len())
            .map_err(|source| AppError::File {
                operation: "read the export",
                source,
            })
    }

    /// Ask for the account's deletion: purged after the grace period;
    /// links with professionals end now and changes are frozen.
    pub fn schedule_deletion(&self) -> Result<DeletionScheduled, AppError> {
        let scheduled = self
            .core
            .session
            .call("schedule deletion", Backend::schedule_deletion)?;
        self.core.session.state().update(|state| {
            if let AuthState::SignedIn(view) = state {
                view.deletion_due_at_ms = Some(scheduled.due_at_ms);
            }
        });
        Ok(scheduled)
    }

    /// Keep the account after all.
    pub fn cancel_deletion(&self) -> Result<(), AppError> {
        self.core
            .session
            .call("cancel deletion", Backend::cancel_deletion)?;
        self.core.session.state().update(|state| {
            if let AuthState::SignedIn(view) = state {
                view.deletion_due_at_ms = None;
            }
        });
        Ok(())
    }

    /// The summary professionals see, computed on the device: last session
    /// day, the week's routine adherence and the alerts.
    pub fn summary(&self) -> Result<PublishSummary, AppError> {
        let today = self.core.clock().today();
        self.core
            .db
            .refresh("compute summary", |store| compute_summary(store, today))
    }

    /// Publish [`Account::summary`] (after sync, when linked to a
    /// professional).
    pub fn publish_summary(&self) -> Result<(), AppError> {
        let summary = self.summary()?;
        self.core
            .session
            .call("publish summary", |api| api.publish_summary(&summary))
    }
}

/// The summary professionals see, computed from `store` on `today`: last
/// session day, routine adherence of this week and the seven before, the
/// week's body map, alerts, goal and kinds trained.
pub(crate) fn compute_summary(
    store: &mut myos_store::Store,
    today: jiff::civil::Date,
) -> Result<PublishSummary, myos_store::Error> {
    let week = store.week_of(today)?;
    let catalog = store.catalog()?;
    store.refresh_derived(&catalog, catalog.version)?;
    let first = today
        .checked_sub(jiff::Span::new().days(365))
        .unwrap_or(today);
    let span = DaySpan::new(first, today).ok_or(myos_store::Error::OutOfRange("span"))?;
    let last = store
        .sessions_in(span)?
        .sessions
        .iter()
        .map(|session| session.day)
        .max();
    let mut adherence: Option<u32> = None;
    for routine in store.routines()? {
        let version = store.routine(routine.id)?.version;
        let progress = store.routine_adherence(version, week)?;
        if progress.days_done > 0 {
            let bp = u32::from(progress.sets_bp).min(10_000);
            adherence = Some(adherence.map_or(bp, |best| best.max(bp)));
        }
    }
    let mut alerts: Vec<Alert> = Vec::new();
    for alert in store.client_alerts(today, &catalog)? {
        let kind = wire_alert(alert.kind);
        if !alerts.iter().any(|known| known.kind == kind) {
            alerts.push(Alert {
                kind,
                value: alert.value,
                detail: alert.rule.map(myos_core::code::Code::code),
                since_ms: None,
            });
        }
    }
    alerts.truncate(myos_api::summary::ALERTS_MAX);
    // Eight of the user's weeks, oldest first: the best routine's adherence (the
    // panel shows four and compares them with the four before).
    let weeks = i64::try_from(myos_api::summary::WEEKS_MAX).unwrap_or(8);
    let mut adherence_weeks = Vec::with_capacity(myos_api::summary::WEEKS_MAX);
    for back in (0..weeks).rev() {
        let day = today
            .checked_sub(jiff::Span::new().weeks(back))
            .unwrap_or(today);
        let span = store.week_of(day)?;
        let mut best: Option<u32> = None;
        for routine in store.routines()? {
            let version = store.routine(routine.id)?.version;
            let progress = store.routine_adherence(version, span)?;
            if progress.days_done > 0 {
                let bp = u32::from(progress.sets_bp).min(10_000);
                best = Some(best.map_or(bp, |known| known.max(bp)));
            }
        }
        adherence_weeks.push(best);
    }
    let analysis = store.analyze_week(today, today, &catalog)?;
    let report = store.cached_week(today)?;
    let map = crate::training::muscle_loads(report.as_ref(), &analysis)
        .iter()
        .map(|load| MapCell {
            muscle: myos_core::code::Code::code(load.muscle),
            level: map_level(load),
        })
        .take(myos_api::summary::MAP_MAX)
        .collect();
    let goal = store
        .goal_on(today)?
        .map(|period| myos_core::code::Code::code(period.goal));
    let kinds = store
        .preferences()?
        .habits
        .map(|habits| {
            habits
                .modalities
                .iter()
                .map(myos_core::code::Code::code)
                .take(8)
                .collect()
        })
        .unwrap_or_default();
    Ok(PublishSummary {
        last_session_day: last.and_then(day_number),
        week_first_day: day_number(week.first()),
        week_adherence_bp: adherence,
        alerts,
        goal,
        adherence_weeks,
        map,
        kinds,
    })
}

/// A muscle's level on a summary's map (`MapCell::level`).
fn map_level(load: &crate::training::MuscleLoad) -> u8 {
    use crate::training::RangeStatus;
    if load.volume <= 0.0 {
        return 0;
    }
    match (load.status, load.range) {
        (RangeStatus::Below, Some((min, _, _))) if load.volume < min / 2.0 => 1,
        (RangeStatus::Below, _) => 2,
        (RangeStatus::Within | RangeStatus::NoRange, _) => 3,
        (RangeStatus::Above, _) => 4,
    }
}

/// A confirmation refused as `forbidden` used another account's way to
/// sign in.
fn not_this_account(result: Result<Reauthenticated, AppError>) -> Result<(), AppError> {
    match result {
        Ok(_) => Ok(()),
        Err(AppError::Api {
            source:
                myos_sync_http::api::ApiError::Server {
                    code: Some(myos_api::ErrorCode::Forbidden),
                    ..
                },
            ..
        }) => Err(AppError::NotThisAccount),
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_count_from_the_epoch() {
        assert_eq!(day_number(jiff::civil::date(1970, 1, 2)), Some(1));
        assert_eq!(
            wire_alert(myos_core::alerts::AlertKind::DietOffPlan),
            AlertKind::DietOffPlan
        );
    }
}
