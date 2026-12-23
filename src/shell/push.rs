//! Remote push through `istmo-notifications` (feature `push-unifiedpush`:
//! UnifiedPush, no Google services).
//!
//! [`IstmoPush`] registers with the distributor the user installed and
//! hands the endpoint to the use cases, which send it to the server.
//! [`follow`] watches the plugin's streams: a new endpoint is registered
//! again at once, and a message that arrives while the app is on screen
//! leaves the notification shade for an in-app notice.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use istmo::{Runtime, StreamItem};
use istmo_notifications::push::{
    KNOWN_DISTRIBUTORS, PushAvailability as Availability, PushError, PushNotificationsClient,
    PushProvider, PushRegistrationEvent, PushRequest, PushUnavailable,
};
use myos_api::Secret;
use myos_api::push::PushDestination;
use myos_app::platform::{
    Distributor, Notifier as _, PushAvailability, PushRegisterError, PushRegistration, PushService,
};

use super::block_on;
use super::notifier::IstmoNotifier;

/// Remote push of this device.
pub struct IstmoPush {
    /// `None` where the plugin is not available.
    client: Option<PushNotificationsClient>,
    /// Creates the channels pushed messages are shown in.
    notifier: Arc<IstmoNotifier>,
}

impl std::fmt::Debug for IstmoPush {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IstmoPush")
            .field("available", &self.client.is_some())
            .finish_non_exhaustive()
    }
}

impl IstmoPush {
    /// Push through `runtime`.
    #[must_use]
    pub fn new(runtime: &Arc<Runtime>, notifier: Arc<IstmoNotifier>) -> Self {
        Self {
            client: PushNotificationsClient::from_runtime(runtime)
                .inspect_err(|err| log::info!("remote push unavailable: {err}"))
                .ok(),
            notifier,
        }
    }
}

impl PushService for IstmoPush {
    fn availability(&self) -> PushAvailability {
        let Some(client) = &self.client else {
            return PushAvailability::Unsupported;
        };
        let Ok(capabilities) = block_on(client.capabilities()) else {
            return PushAvailability::Unsupported;
        };
        let unified = capabilities
            .providers
            .iter()
            .find(|status| status.provider == PushProvider::UnifiedPush)
            .map(|status| status.availability);
        match unified {
            Some(Availability::Available) => PushAvailability::Available,
            Some(Availability::NoDistributor) => PushAvailability::NoDistributor,
            // Not compiled, services missing, not configured, unsupported,
            // and anything newer than this build.
            _ => PushAvailability::Unsupported,
        }
    }

    fn register(&self, vapid_key: &str) -> Result<PushRegistration, PushRegisterError> {
        let client = self.client.as_ref().ok_or(PushRegisterError::Unsupported)?;
        if let Err(err) = self.notifier.ensure_channels() {
            log::warn!("push channels not created: {err}");
        }
        let request = PushRequest::default()
            .with_providers([PushProvider::UnifiedPush])
            .with_vapid_key(vapid_key);
        let registration = block_on(client.register(request))
            .map_err(PushError::from)
            .map_err(|err| match err {
                PushError::Unavailable(PushUnavailable::NoDistributor) => {
                    PushRegisterError::NoDistributor
                }
                PushError::ActionRequired => PushRegisterError::ActionRequired,
                PushError::Unavailable(_) => PushRegisterError::Unsupported,
                other => PushRegisterError::Failed(other.to_string()),
            })?;
        let provider = match registration.provider {
            PushProvider::UnifiedPush => myos_api::push::PushProvider::UnifiedPush,
            PushProvider::WebPush => myos_api::push::PushProvider::WebPush,
            // APNs and FCM are not compiled in; the server does not send
            // through them.
            _ => return Err(PushRegisterError::Unsupported),
        };
        let keys = registration.keys.ok_or_else(|| {
            PushRegisterError::Failed("the distributor gave no encryption keys".to_owned())
        })?;
        Ok(PushRegistration {
            provider,
            endpoint: Secret(registration.token),
            p256dh: keys.p256dh,
            auth: keys.auth,
        })
    }

    fn distributors(&self) -> Vec<Distributor> {
        KNOWN_DISTRIBUTORS
            .iter()
            .map(|known| Distributor {
                name: known.name.to_owned(),
                f_droid: known.f_droid.to_owned(),
                google_play: known.google_play.map(str::to_owned),
            })
            .collect()
    }
}

/// Watch the plugin: new endpoints go to the server at once; messages
/// arriving while `foreground` go to `arrived` (their notification is
/// taken off the shade, the screen shows them instead).
pub fn follow(
    runtime: &Arc<Runtime>,
    core: &myos_app::App<myos_app::HttpBackend>,
    notifier: Arc<IstmoNotifier>,
    foreground: Arc<AtomicBool>,
    arrived: flume::Sender<myos_ui::PushNotice>,
) {
    let Ok(client) = PushNotificationsClient::from_runtime(runtime) else {
        return;
    };
    if let Ok(events) = client.registrations() {
        let core = core.clone();
        let spawned = std::thread::Builder::new()
            .name("myos-push-endpoints".into())
            .spawn(move || {
                while let Ok(StreamItem::Event(event)) = events.recv() {
                    match event {
                        PushRegistrationEvent::Changed(_) => core.push().endpoint_changed(),
                        PushRegistrationEvent::Removed(_) | PushRegistrationEvent::Failed(_) => {
                            core.push().refresh();
                        }
                        // Events newer than this build.
                        _ => {}
                    }
                }
            });
        if let Err(err) = spawned {
            log::warn!("new push endpoints are not followed: {err}");
        }
    }
    if let Ok(messages) = client.messages() {
        let spawned = std::thread::Builder::new()
            .name("myos-push-messages".into())
            .spawn(move || {
                while let Ok(StreamItem::Event(message)) = messages.recv() {
                    let Some(alert) = message.alert else {
                        continue;
                    };
                    if message.while_closed || !foreground.load(Ordering::Relaxed) {
                        continue;
                    }
                    if message.shown
                        && let Some(id) = &message.notification_id
                        && let Err(err) = notifier.cancel(id)
                    {
                        log::debug!("pushed notification stays in the shade: {err}");
                    }
                    let notice = myos_ui::PushNotice {
                        title: alert.title,
                        body: alert.body,
                        destination: alert.url.as_deref().and_then(PushDestination::parse),
                    };
                    if arrived.send(notice).is_err() {
                        return;
                    }
                }
            });
        if let Err(err) = spawned {
            log::warn!("pushed messages are not shown in the app: {err}");
        }
    }
}
