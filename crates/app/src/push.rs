//! Remote push: register this device with the server so professionals'
//! deliveries and requests, new client alerts and deletion reminders
//! reach it while the app is closed (`docs/api.md`, Push).
//!
//! The device registers on sign-in, when the app comes to the
//! foreground, when the language or the notification switches change,
//! and when the push service hands out a new endpoint. The server keeps
//! one target per session, so signing out drops it there; what was sent
//! last is remembered here so a foreground does not register again for
//! nothing.

use std::sync::Arc;

use myos_api::push::{PushLanguage, PushTopic, RegisterPush};
use myos_core::reminder::NotificationKind;
use sha2::Digest as _;

use crate::backend::Backend;
use crate::error::AppError;
use crate::observe::Observable;
use crate::platform::{
    Distributor, NotificationPermission, PushAvailability, PushRegisterError, PushRegistration,
};
use crate::{Core, UserError, lock};

/// Device setting: what was registered last (`<account>|<digest hex>|<ms>`).
pub(crate) const SENT_KEY: &str = "push-sent";

/// A registration the server already has is sent again after this long
/// (the server may have dropped it).
const RESEND_MS: i64 = 12 * 3600 * 1000;

/// Where remote push stands on this device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PushState {
    /// Not looked at yet.
    #[default]
    Unknown,
    /// No account: nothing to register.
    SignedOut,
    /// Registering.
    Checking,
    /// The server does not send push.
    ServerOff,
    /// This device has no push service (desktop: notices arrive while the
    /// app runs).
    Unsupported,
    /// Android without a distributor app: suggest one.
    NoDistributor,
    /// The distributor needs the user (pick one or finish its setup).
    ActionRequired,
    /// Registered, but the app may not show notifications.
    PermissionNeeded,
    /// Registered: notices arrive with the app closed.
    Registered,
    /// Registering failed.
    Failed(UserError),
}

/// Runs of [`Push::refresh`]: one at a time, a request during a run makes
/// it run again once it ends.
#[derive(Debug, Default)]
pub(crate) struct PushRuns {
    running: bool,
    again: bool,
}

/// What a registration says, hashed (the endpoint never stays in the
/// settings in the clear).
fn digest_of(request: &RegisterPush) -> String {
    let mut text = format!(
        "{}|{}|{}|{}|{}",
        request.provider.code(),
        request.endpoint.expose(),
        request.p256dh,
        request.auth,
        request.language.code()
    );
    for topic in &request.topics {
        text.push('|');
        text.push_str(&topic.code().to_string());
    }
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            use std::fmt::Write as _;
            let _infallible = write!(hex, "{byte:02x}");
            hex
        })
}

/// The topics the user allows, from the synced notification switches.
fn topics(allowed: myos_core::reminder::NotificationSet) -> Vec<PushTopic> {
    PushTopic::ALL
        .into_iter()
        .filter(|topic| {
            allowed.contains(match topic {
                PushTopic::Professionals => NotificationKind::Professionals,
                PushTopic::ClientAlerts => NotificationKind::ClientAlerts,
            })
        })
        .collect()
}

/// Remote push of this device.
pub struct Push<B> {
    core: Arc<Core<B>>,
}

impl<B> std::fmt::Debug for Push<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Push").finish_non_exhaustive()
    }
}

impl<B: Backend> Push<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Where push stands.
    #[must_use]
    pub fn state(&self) -> Observable<PushState> {
        self.core.push_state.clone()
    }

    /// Distributors to suggest when none is installed.
    #[must_use]
    pub fn distributors(&self) -> Vec<Distributor> {
        self.core.platform.push.distributors()
    }

    /// Register again on a worker (the endpoint, the language or the
    /// switches may have changed); cheap when nothing did.
    pub fn refresh(&self) {
        refresh(&self.core);
    }

    /// The push service handed out a new endpoint: register it now.
    pub fn endpoint_changed(&self) {
        if let Err(error) = self.core.platform.settings.remove(SENT_KEY) {
            log::warn!("push: {error}");
        }
        refresh(&self.core);
    }
}

/// Register on a worker, coalescing requests made while one runs.
pub(crate) fn refresh<B: Backend>(core: &Arc<Core<B>>) {
    {
        let mut runs = lock(&core.push_runs);
        if runs.running {
            runs.again = true;
            return;
        }
        runs.running = true;
    }
    core.spawn("myos-push", |core| {
        loop {
            let state = match register(core) {
                Ok(state) => state,
                Err(error) => {
                    log::warn!("push: {error}");
                    PushState::Failed(error.user_error())
                }
            };
            core.push_state.set(state);
            if !again(&core.push_runs) {
                return;
            }
        }
    });
}

/// Whether a request came during the run (then the run goes on), else
/// the run ends.
fn again(runs: &std::sync::Mutex<PushRuns>) -> bool {
    let mut runs = lock(runs);
    let again = std::mem::take(&mut runs.again);
    if !again {
        runs.running = false;
    }
    again
}

/// One registration round; the state it ends in.
fn register<B: Backend>(core: &Arc<Core<B>>) -> Result<PushState, AppError> {
    let Some(account) = core.session.user() else {
        return Ok(PushState::SignedOut);
    };
    let service = &core.platform.push;
    match service.availability() {
        PushAvailability::Unsupported => return Ok(PushState::Unsupported),
        PushAvailability::NoDistributor => return Ok(PushState::NoDistributor),
        PushAvailability::Available => {}
    }
    core.push_state.set(PushState::Checking);
    let config = core.session.call("push config", B::push_config)?;
    let Some(vapid) = config.vapid_public_key.filter(|_| config.available) else {
        return Ok(PushState::ServerOff);
    };
    let registration: PushRegistration = match service.register(&vapid) {
        Ok(registration) => registration,
        Err(PushRegisterError::NoDistributor) => return Ok(PushState::NoDistributor),
        Err(PushRegisterError::Unsupported) => return Ok(PushState::Unsupported),
        Err(PushRegisterError::ActionRequired) => return Ok(PushState::ActionRequired),
        Err(PushRegisterError::Failed(message)) => {
            return Err(AppError::Platform(crate::PlatformError::Failed {
                service: "push",
                message,
            }));
        }
    };
    let allowed = core
        .db
        .read("read preferences", myos_store::Store::preferences)?
        .notifications;
    let request = RegisterPush {
        provider: registration.provider,
        endpoint: registration.endpoint,
        p256dh: registration.p256dh,
        auth: registration.auth,
        topics: topics(allowed),
        language: PushLanguage::of_tag(&core.language()),
    };
    let now = core.clock().now_ms();
    let sent = format!("{account}|{}", digest_of(&request));
    let fresh = core
        .platform
        .settings
        .get(SENT_KEY)?
        .and_then(|stored| {
            let (what, at) = stored.rsplit_once('|')?;
            (what == sent).then(|| at.parse::<i64>().ok()).flatten()
        })
        .is_some_and(|at| now.saturating_sub(at) < RESEND_MS);
    if !fresh {
        core.session
            .call("register push", |api| api.register_push(&request))?;
        core.platform
            .settings
            .set(SENT_KEY, &format!("{sent}|{now}"))?;
    }
    Ok(
        if core.platform.notifier.permission() == NotificationPermission::Granted {
            PushState::Registered
        } else {
            PushState::PermissionNeeded
        },
    )
}
