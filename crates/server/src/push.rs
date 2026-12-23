//! Remote push: the worker that sends queued events to the devices'
//! UnifiedPush and Web Push endpoints (`istmo-push-sender`).
//!
//! Texts are neutral and lock-screen safe: they say a professional sent
//! something, asked for data, a client has an alert or the deletion is
//! near, never what it is (no names, no health data). Web Push bodies are
//! encrypted to the device; the tap opens a [`PushDestination`] and the
//! app reads the details from the server.
//!
//! Endpoints come from devices, so the HTTP client refuses to connect to
//! anything but public addresses (also after DNS resolution) and never
//! follows redirects.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use istmo_push_sender::{
    Alert, EndpointPolicy, Message, ReqwestTransport, SendError, Sender, Subscription, Target,
    VapidKey, Visibility, WebPushClient,
};
use myos_api::push::{PushDestination, PushLanguage, PushProvider};
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::db::{Db, DbError, PushEventKind, PushJob};

/// Jobs claimed per round.
const BATCH: i32 = 64;
/// Wait between rounds when nothing wakes the worker (scheduled deliveries
/// and deletion reminders come due on their own).
const POLL: Duration = Duration::from_secs(60);
/// Sends tried before a job is given up.
const MAX_ATTEMPTS: i16 = 8;
/// Longest wait between two attempts.
const MAX_BACKOFF_S: u32 = 6 * 3600;
/// How long a push service keeps a message for an offline device.
const TTL: Duration = Duration::from_secs(4 * 24 * 3600);

/// Why push cannot start.
#[derive(Debug, thiserror::Error)]
pub enum PushSetupError {
    /// The VAPID key is not a PKCS#8 P-256 key.
    #[error("the VAPID key cannot be used")]
    Key(#[source] istmo_push_sender::CredentialsError),
    /// The contact or the HTTP client was refused.
    #[error("the push sender cannot be built")]
    Sender(#[source] SendError),
    /// The HTTP client cannot be built.
    #[error("the push HTTP client cannot be built")]
    Client(#[source] reqwest::Error),
}

/// The VAPID key and the contact push services may reach.
#[derive(Clone)]
pub struct PushSettings {
    /// PKCS#8 PEM of the VAPID private key.
    pub vapid_key_pem: String,
    /// `mailto:` or `https:` contact.
    pub contact: String,
}

impl std::fmt::Debug for PushSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushSettings")
            .field("contact", &self.contact)
            .finish_non_exhaustive()
    }
}

/// Whether `ip` is a global unicast address: not loopback, private,
/// link-local, CGNAT (`100.64.0.0/10`), benchmarking (`198.18.0.0/15`),
/// reserved (`240.0.0.0/4`), IETF protocol assignments (`192.0.0.0/24`),
/// unique local, documentation, discard-only (`100::/64`), mapped or
/// translated IPv4 (`::ffff:0:0/96`, NAT64 `64:ff9b::/96` and
/// `64:ff9b:1::/48`, 6to4 `2002::/16`, Teredo `2001::/32`), all of which
/// could lead back into a private network.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_documentation()
                || ip.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..20).contains(&b))
                || (a == 192 && b == 0 && c == 0))
        }
        IpAddr::V6(ip) => {
            let segments = ip.segments();
            let first = segments[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || ip.to_ipv4_mapped().is_some()
                || ip.to_ipv4().is_some()
                || first == 0x2002
                || (first == 0x2001 && segments[1] == 0)
                || (first == 0x2001 && segments[1] == 0x0db8)
                || (first == 0x0064 && segments[1] == 0xff9b)
                || (first == 0x0100 && segments[1..4] == [0, 0, 0]))
        }
    }
}

/// Resolves endpoint hosts and keeps only public addresses, so a host name
/// pointing at the server's own network is never reached.
#[derive(Debug, Clone, Copy)]
struct PublicResolver {
    /// Tests post to a fake endpoint on the loopback address.
    allow_private: bool,
}

impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allow_private = self.allow_private;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|address| allow_private || is_public(address.ip()))
                .collect();
            if addresses.is_empty() {
                return Err("no public address".into());
            }
            let addresses: reqwest::dns::Addrs = Box::new(addresses.into_iter());
            Ok(addresses)
        })
    }
}

/// Sends queued push events.
pub struct Pusher {
    sender: Sender<ReqwestTransport>,
    public_key: String,
    /// Wakes the worker: a delivery, request or alert was queued.
    pub wake: Notify,
}

impl std::fmt::Debug for Pusher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pusher")
            .field("public_key", &self.public_key)
            .finish_non_exhaustive()
    }
}

/// What to do with a job after a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// Sent, or never sendable: forget the job.
    Done,
    /// The endpoint is gone: delete the target.
    DropTarget,
    /// Try again in this many seconds.
    Retry(u32),
}

impl Pusher {
    /// A sender posting to public `https` endpoints only.
    pub fn new(settings: &PushSettings) -> Result<Self, PushSetupError> {
        Self::build(settings, false)
    }

    /// A sender that also posts to `http` and private addresses: tests
    /// with a local fake endpoint only.
    pub fn new_for_local_tests(settings: &PushSettings) -> Result<Self, PushSetupError> {
        Self::build(settings, true)
    }

    fn build(settings: &PushSettings, local: bool) -> Result<Self, PushSetupError> {
        let key = VapidKey::from_pkcs8_pem(&settings.vapid_key_pem).map_err(PushSetupError::Key)?;
        let public_key = key.public_key_base64url();
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            // A proxy from the environment would resolve hosts itself and
            // skip the address check.
            .no_proxy()
            .dns_resolver(Arc::new(PublicResolver {
                allow_private: local,
            }))
            .build()
            .map_err(PushSetupError::Client)?;
        let web = WebPushClient::with_transport(ReqwestTransport::from_client(client))
            .with_vapid(key, settings.contact.clone())
            .map_err(PushSetupError::Sender)?
            .with_endpoint_policy(if local {
                EndpointPolicy::Any
            } else {
                EndpointPolicy::Public
            });
        Ok(Self {
            sender: Sender::default().with_web_push(web),
            public_key,
            wake: Notify::new(),
        })
    }

    /// The VAPID public key devices subscribe with (base64url).
    #[must_use]
    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    /// Send queued events until the process ends.
    pub async fn run(self: Arc<Self>, db: Db) {
        loop {
            match Arc::clone(&self).round(&db).await {
                Ok(claimed) if claimed == usize::try_from(BATCH).unwrap_or(usize::MAX) => continue,
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "push round failed"),
            }
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(POLL) => {}
            }
        }
    }

    /// One round: claim due jobs, send them at once, settle each. Returns
    /// how many were claimed.
    pub async fn round(self: Arc<Self>, db: &Db) -> Result<usize, DbError> {
        let jobs = db.claim_push_jobs(BATCH).await?;
        let claimed = jobs.len();
        let mut sends = JoinSet::new();
        for job in jobs {
            let pusher = Arc::clone(&self);
            sends.spawn(async move {
                let next = pusher.send(&job).await;
                (job, next)
            });
        }
        while let Some(sent) = sends.join_next().await {
            let Ok((job, next)) = sent else {
                // A panicked send keeps its lease and is claimed again.
                tracing::error!("a push send panicked");
                continue;
            };
            match next {
                Next::Done => db.finish_push_job(job.id).await?,
                Next::DropTarget => db.drop_push_target(job.session).await?,
                Next::Retry(after_s) => db.retry_push_job(job.id, after_s).await?,
            }
        }
        Ok(claimed)
    }

    async fn send(&self, job: &PushJob) -> Next {
        let subscription = match Subscription::from_raw(
            job.endpoint.clone(),
            job.p256dh.clone(),
            job.auth.clone(),
        ) {
            Ok(subscription) => subscription,
            Err(error) => {
                tracing::warn!(%error, "push target unusable");
                return Next::DropTarget;
            }
        };
        let target = match job.provider {
            PushProvider::UnifiedPush => Target::UnifiedPush(&subscription),
            PushProvider::WebPush => Target::WebPush(&subscription),
        };
        match self.sender.send(target, &message(job)).await {
            Ok(_) => Next::Done,
            Err(error) => settle(&error, job.attempts),
        }
    }
}

/// What a failed send leads to.
fn settle(error: &SendError, attempts: i16) -> Next {
    // Gone at the provider, or an endpoint this server never posts to (a
    // private address, plain `http`): either way the target is useless.
    if error.drop_token()
        || matches!(
            error,
            SendError::Message(istmo_push_sender::MessageError::BadTarget(_))
        )
    {
        return Next::DropTarget;
    }
    if error.is_retryable() && attempts < MAX_ATTEMPTS {
        let backoff =
            30_u32.saturating_mul(1 << u32::try_from(attempts.clamp(1, 12) - 1).unwrap_or(0));
        let asked = error
            .retry_after()
            .map(|after| u32::try_from(after.as_secs()).unwrap_or(MAX_BACKOFF_S));
        tracing::info!(%error, attempts, "push send will be retried");
        return Next::Retry(asked.unwrap_or(backoff).clamp(1, MAX_BACKOFF_S));
    }
    tracing::warn!(%error, attempts, "push send given up");
    Next::Done
}

/// Title and body of an event in `language`.
#[must_use]
pub fn texts(kind: PushEventKind, language: PushLanguage) -> (String, String) {
    match (kind, language) {
        (PushEventKind::Delivery, PushLanguage::En) => (
            "Your professional sent you something".to_owned(),
            "Open Myos to see it.".to_owned(),
        ),
        (PushEventKind::Delivery, PushLanguage::Es) => (
            "Tu profesional te envió algo".to_owned(),
            "Ábrelo en Myos para verlo.".to_owned(),
        ),
        (PushEventKind::AccessRequest, PushLanguage::En) => (
            "Your professional asks for more data".to_owned(),
            "Open Myos to answer.".to_owned(),
        ),
        (PushEventKind::AccessRequest, PushLanguage::Es) => (
            "Tu profesional te pide más datos".to_owned(),
            "Abre Myos para responder.".to_owned(),
        ),
        (PushEventKind::ClientAlert(_), PushLanguage::En) => (
            "A client has a new alert".to_owned(),
            "Open the panel in Myos to see it.".to_owned(),
        ),
        (PushEventKind::ClientAlert(_), PushLanguage::Es) => (
            "Un cliente tiene una alerta nueva".to_owned(),
            "Abre el panel en Myos para verla.".to_owned(),
        ),
        (PushEventKind::DeletionReminder(days), PushLanguage::En) => (
            if days <= 1 {
                "Your account will be deleted tomorrow".to_owned()
            } else {
                format!("Your account will be deleted in {days} days")
            },
            "Open Myos if you want to keep it.".to_owned(),
        ),
        (PushEventKind::DeletionReminder(days), PushLanguage::Es) => (
            if days <= 1 {
                "Tu cuenta se borrará mañana".to_owned()
            } else {
                format!("Tu cuenta se borrará en {days} días")
            },
            "Abre Myos si quieres conservarla.".to_owned(),
        ),
        (PushEventKind::Security(detail), PushLanguage::En) => (
            match detail {
                crate::db::SECURITY_IDENTITY_LINKED => "A sign-in method was added",
                crate::db::SECURITY_IDENTITY_REMOVED => "A sign-in method was removed",
                _ => "Your account's deletion was requested",
            }
            .to_owned(),
            "If it was not you, open Myos, end the other sessions and cancel it.".to_owned(),
        ),
        (PushEventKind::Security(detail), PushLanguage::Es) => (
            match detail {
                crate::db::SECURITY_IDENTITY_LINKED => "Se añadió una forma de entrar",
                crate::db::SECURITY_IDENTITY_REMOVED => "Se quitó una forma de entrar",
                _ => "Se pidió borrar tu cuenta",
            }
            .to_owned(),
            "Si no fuiste tú, abre Myos, cierra las otras sesiones y deshazlo.".to_owned(),
        ),
    }
}

/// Where the tap leads.
#[must_use]
pub fn destination(job: &PushJob) -> String {
    match job.kind {
        PushEventKind::Delivery | PushEventKind::AccessRequest => {
            PushDestination::Professionals.url()
        }
        PushEventKind::ClientAlert(_) => PushDestination::Client(job.reference).url(),
        PushEventKind::DeletionReminder(_) => PushDestination::AccountDeletion.url(),
        PushEventKind::Security(_) => myos_api::push::SECURITY_URL.to_owned(),
    }
}

/// The notification channel on the device (created by the app).
#[must_use]
pub const fn channel(kind: PushEventKind) -> &'static str {
    match kind {
        PushEventKind::Delivery | PushEventKind::AccessRequest => "professionals",
        PushEventKind::ClientAlert(_) => "client_alerts",
        PushEventKind::DeletionReminder(_) | PushEventKind::Security(_) => "account",
    }
}

/// The message of a job: one notification id per event, so a retry or a
/// second device replaces rather than repeats it.
fn message(job: &PushJob) -> Message {
    let (title, body) = texts(job.kind, job.language);
    Message::alert(
        Alert::new(title)
            .with_body(body)
            .with_channel(channel(job.kind))
            .with_url(destination(job))
            .with_visibility(Visibility::Private),
    )
    .with_id(format!("myos-push-{}", job.event))
    .with_ttl(TTL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_reached() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.1.2.3",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
            "198.18.0.1",
            "198.19.255.1",
            "240.0.0.1",
            "255.255.255.254",
            "192.0.0.8",
            "64:ff9b::a00:1",
            "64:ff9b:1::1",
            "2002:a00:1::1",
            "2001:0:4136:e378::1",
            "2001:db8::1",
            "100::1",
            "::10.0.0.1",
        ] {
            assert!(!is_public(private.parse().expect("ip")), "{private}");
        }
        for public in ["1.1.1.1", "159.69.0.1", "2a01:4f8::1"] {
            assert!(is_public(public.parse().expect("ip")), "{public}");
        }
    }

    #[test]
    fn every_event_has_text_in_every_language() {
        for kind in [
            PushEventKind::Delivery,
            PushEventKind::AccessRequest,
            PushEventKind::ClientAlert(1),
            PushEventKind::DeletionReminder(7),
            PushEventKind::DeletionReminder(1),
            PushEventKind::Security(crate::db::SECURITY_IDENTITY_LINKED),
            PushEventKind::Security(crate::db::SECURITY_IDENTITY_REMOVED),
            PushEventKind::Security(crate::db::SECURITY_DELETION_REQUESTED),
        ] {
            for language in [PushLanguage::En, PushLanguage::Es] {
                let (title, body) = texts(kind, language);
                assert!(!title.is_empty() && !body.is_empty());
            }
        }
        assert_eq!(
            texts(PushEventKind::DeletionReminder(7), PushLanguage::Es).0,
            "Tu cuenta se borrará en 7 días"
        );
    }

    #[test]
    fn failures_retry_back_off_or_drop() {
        let busy = SendError::Unavailable {
            provider: istmo_push_sender::Provider::UnifiedPush,
            status: 503,
            retry_after: None,
        };
        assert_eq!(settle(&busy, 1), Next::Retry(30));
        assert_eq!(settle(&busy, 3), Next::Retry(120));
        assert_eq!(settle(&busy, MAX_ATTEMPTS), Next::Done);
        let limited = SendError::RateLimited {
            provider: istmo_push_sender::Provider::UnifiedPush,
            retry_after: Some(Duration::from_secs(90)),
        };
        assert_eq!(settle(&limited, 1), Next::Retry(90));
        let gone = SendError::Gone {
            provider: istmo_push_sender::Provider::UnifiedPush,
            reason: "gone".to_owned(),
            since_ms: None,
        };
        assert_eq!(settle(&gone, 1), Next::DropTarget);
        let rejected = SendError::Rejected {
            provider: istmo_push_sender::Provider::UnifiedPush,
            status: 400,
            reason: None,
        };
        assert_eq!(settle(&rejected, 1), Next::Done);
    }
}
