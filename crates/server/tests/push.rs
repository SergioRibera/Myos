//! Remote push end to end against a fake UnifiedPush endpoint that
//! decrypts what it receives (RFC 8291, as a device would): registration
//! per session, the events that send (deliveries, requests, new client
//! alerts, deletion reminders), topics turned off, events that die before
//! they are sent, retries, gone endpoints, endpoints moving between
//! accounts, sign-out, and what a hostile caller cannot do.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes as Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{Server, code};
use myos_api::deliveries::{CreateDelivery, DeliveryKind};
use myos_api::links::{AcceptLink, CreateClientInvite, GrantRequest, RequestAccess};
use myos_api::push::{PushLanguage, PushProvider, PushTopic, RegisterPush};
use myos_api::summary::{Alert, AlertKind, PublishSummary};
use myos_api::{Bytes, ErrorCode, GrantCategory, Secret};
use myos_server::auth::DevTokens;
use myos_sync_http::api::ApiClient;
use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use uuid::Uuid;

struct Len(usize);

impl KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn hkdf(salt: &[u8], ikm: &[u8], info: &[&[u8]], out: &mut [u8]) {
    Salt::new(HKDF_SHA256, salt)
        .extract(ikm)
        .expand(info, Len(out.len()))
        .unwrap()
        .fill(out)
        .unwrap();
}

/// RFC 8291 decryption on the device side.
fn decrypt(body: &[u8], private: EphemeralPrivateKey, public: &[u8], auth: &[u8]) -> Vec<u8> {
    let salt = &body[..16];
    let id_len = usize::from(body[20]);
    let server_public = &body[21..21 + id_len];
    let record = &body[21 + id_len..];
    let secret = agree_ephemeral(
        private,
        &UnparsedPublicKey::new(&ECDH_P256, server_public),
        <[u8]>::to_vec,
    )
    .unwrap();
    let mut ikm = [0; 32];
    hkdf(
        auth,
        &secret,
        &[b"WebPush: info\0", public, server_public],
        &mut ikm,
    );
    let mut cek = [0; 16];
    hkdf(salt, &ikm, &[b"Content-Encoding: aes128gcm\0"], &mut cek);
    let mut nonce = [0; 12];
    hkdf(salt, &ikm, &[b"Content-Encoding: nonce\0"], &mut nonce);
    let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &cek).unwrap());
    let mut record = record.to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut record,
        )
        .unwrap();
    assert_eq!(plain.last(), Some(&2), "last-record delimiter");
    plain[..plain.len() - 1].to_vec()
}

/// A device key: ring's ECDH keys are single use, so each expected
/// message gets its own endpoint and key.
struct DeviceKey {
    private: EphemeralPrivateKey,
    public: Vec<u8>,
    auth: [u8; 16],
}

/// The fake push service: endpoints `/ep/<name>`, each answering the
/// statuses queued for it (201 when none) and decrypting what it accepts.
#[derive(Default)]
struct Fake {
    keys: HashMap<String, DeviceKey>,
    statuses: HashMap<String, VecDeque<u16>>,
    received: Vec<(String, Value)>,
    posts: usize,
}

type Shared = Arc<Mutex<Fake>>;

async fn endpoint(State(fake): State<Shared>, Path(name): Path<String>, body: Body) -> StatusCode {
    let status = {
        let mut fake = fake.lock().unwrap();
        fake.posts += 1;
        let status = fake
            .statuses
            .get_mut(&name)
            .and_then(VecDeque::pop_front)
            .unwrap_or(201);
        if status == 201 {
            let key = fake.keys.remove(&name).expect("one message per key");
            let plain = decrypt(&body, key.private, &key.public, &key.auth);
            fake.received
                .push((name, serde_json::from_slice(&plain).unwrap()));
        }
        status
    };
    StatusCode::from_u16(status).unwrap()
}

struct World {
    server: Server,
    fake: Shared,
    base: String,
    next: usize,
}

impl World {
    fn start(tokens: DevTokens) -> Option<Self> {
        let server = Server::start_push(tokens)?;
        let fake = Shared::default();
        let listener = server
            .runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new()
            .route("/ep/{name}", post(endpoint))
            .with_state(Arc::clone(&fake));
        server.runtime.spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        Some(Self {
            server,
            fake,
            base: format!("http://{address}/ep"),
            next: 0,
        })
    }

    /// Register a fresh endpoint and key for `api`'s session; returns the
    /// endpoint's name.
    fn register(&mut self, api: &ApiClient, topics: Vec<PushTopic>) -> String {
        self.next += 1;
        let name = format!("d{}", self.next);
        let rng = SystemRandom::new();
        let private = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let public = private.compute_public_key().unwrap().as_ref().to_vec();
        let mut auth = [0_u8; 16];
        rng.fill(&mut auth).unwrap();
        api.register_push(&RegisterPush {
            provider: PushProvider::UnifiedPush,
            endpoint: Secret(format!("{}/{name}", self.base)),
            p256dh: URL_SAFE_NO_PAD.encode(&public),
            auth: URL_SAFE_NO_PAD.encode(auth),
            topics,
            language: PushLanguage::Es,
        })
        .unwrap();
        self.fake.lock().unwrap().keys.insert(
            name.clone(),
            DeviceKey {
                private,
                public,
                auth,
            },
        );
        name
    }

    /// Run one send round; the messages received since the last call.
    fn round(&self) -> Vec<(String, Value)> {
        let push = Arc::clone(self.server.push.as_ref().unwrap());
        self.server
            .runtime
            .block_on(push.round(&self.server.db))
            .unwrap();
        std::mem::take(&mut self.fake.lock().unwrap().received)
    }

    fn sql(&self, sql: &str) -> String {
        self.server.cluster.scalar(sql)
    }
}

fn link(coach: &ApiClient, client: &ApiClient, categories: Vec<GrantCategory>) {
    let token = coach
        .create_client_invite(&CreateClientInvite {
            org_id: None,
            categories: categories.clone(),
            cycle_level: None,
            expires_in_hours: 24,
        })
        .unwrap()
        .token;
    client
        .accept_link(&AcceptLink {
            client_name: None,
            token,
            grants: categories
                .into_iter()
                .map(|category| GrantRequest {
                    category,
                    cycle_level: None,
                    data_from_day: None,
                    expires_at_ms: None,
                })
                .collect(),
            terms_version: 1,
        })
        .unwrap();
}

fn routine(title: &str, deliver_at_ms: Option<i64>) -> CreateDelivery {
    CreateDelivery {
        deliver_at_ms,
        follow: false,
        kind: DeliveryKind::Routine,
        title: title.into(),
        content: Bytes(vec![0x0a, 0x00]),
        about_entity: None,
        about_id: None,
    }
}

fn summary(alerts: Vec<AlertKind>) -> PublishSummary {
    PublishSummary {
        week_first_day: None,
        goal: None,
        adherence_weeks: Vec::new(),
        map: Vec::new(),
        kinds: Vec::new(),
        last_session_day: Some(20_400),
        week_adherence_bp: Some(8_000),
        alerts: alerts
            .into_iter()
            .map(|kind| Alert {
                kind,
                value: 9,
                detail: None,
                since_ms: None,
            })
            .collect(),
    }
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn events_reach_the_devices_that_want_them_and_nothing_else() {
    let Some(mut world) = World::start(DevTokens::default().with("dev", Uuid::now_v7())) else {
        return;
    };
    let config = world.server.dev("dev").push_config().unwrap();
    assert!(config.available);
    assert_eq!(config.vapid_public_key.as_ref().map(String::len), Some(87));
    // Development tokens have no session to hang a target on.
    let mut point = [7_u8; 65];
    point[0] = 4;
    let request = RegisterPush {
        provider: PushProvider::UnifiedPush,
        endpoint: Secret(format!("{}/x", world.base)),
        p256dh: URL_SAFE_NO_PAD.encode(point),
        auth: URL_SAFE_NO_PAD.encode([1_u8; 16]),
        topics: vec![PushTopic::Professionals],
        language: PushLanguage::En,
    };
    assert_eq!(
        code(world.server.dev("dev").register_push(&request)),
        ErrorCode::Forbidden
    );

    let (coach, _) = world.server.professional("coach", "Coach Ana");
    let (client, signed) = world.server.google("client");
    let client_id = signed.account.user_id;
    link(&coach, &client, vec![GrantCategory::Training]);
    let mut bad = request;
    bad.auth = URL_SAFE_NO_PAD.encode([1_u8; 3]);
    assert_eq!(code(client.register_push(&bad)), ErrorCode::InvalidRequest);

    // A delivery: one neutral, encrypted message to the client.
    let device = world.register(&client, vec![PushTopic::Professionals]);
    let sent = coach
        .send_delivery(client_id, &routine("Fuerza secreta", None))
        .unwrap();
    let received = world.round();
    assert_eq!(received.len(), 1);
    let (name, message) = &received[0];
    assert_eq!(name, &device);
    assert_eq!(message["istmo.v"], "1");
    assert_eq!(message["istmo.title"], "Tu profesional te envió algo");
    assert_eq!(message["istmo.url"], "myos://open/professionals");
    assert_eq!(message["istmo.channel"], "professionals");
    assert_eq!(message["istmo.vis"], "private");
    assert!(
        !message.to_string().contains("Fuerza secreta"),
        "no content in the push"
    );
    // Sent once: another round sends nothing.
    assert_eq!(world.round().len(), 0);
    assert_eq!(world.sql("SELECT count(*) FROM push_event"), "0");
    client.accept_delivery(sent.id).unwrap();

    // A request for more data.
    world.register(&client, vec![PushTopic::Professionals]);
    coach
        .request_access(
            client_id,
            &RequestAccess {
                category: GrantCategory::Body,
                cycle_level: None,
            },
        )
        .unwrap();
    let received = world.round();
    assert_eq!(received.len(), 1);
    assert_eq!(
        received[0].1["istmo.title"],
        "Tu profesional te pide más datos"
    );

    // Withdrawn before the round: nothing goes.
    let withdrawn = coach
        .send_delivery(client_id, &routine("Otra", None))
        .unwrap();
    coach.withdraw_delivery(withdrawn.id).unwrap();
    assert_eq!(world.round().len(), 0);
    assert_eq!(world.sql("SELECT count(*) FROM push_event"), "0");

    // Scheduled: sent when it is due, not before.
    world.register(&client, vec![PushTopic::Professionals]);
    let later = myos_server::db::now_ms() + 3_600_000;
    coach
        .send_delivery(client_id, &routine("Luego", Some(later)))
        .unwrap();
    assert_eq!(world.round().len(), 0);
    world.sql("UPDATE push_event SET due_at = now() RETURNING 1");
    assert_eq!(world.round().len(), 1);

    // The topic turned off: nothing reaches the device.
    world.register(&client, Vec::new());
    coach
        .send_delivery(client_id, &routine("Sin aviso", None))
        .unwrap();
    assert_eq!(world.round().len(), 0);

    // A professional with client alerts on gets each new alert once.
    let pro_device = world.register(&coach, vec![PushTopic::ClientAlerts]);
    client
        .publish_summary(&summary(vec![AlertKind::NoTraining]))
        .unwrap();
    let received = world.round();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].0, pro_device);
    assert_eq!(
        received[0].1["istmo.url"],
        format!("myos://open/client/{client_id}")
    );
    assert_eq!(
        received[0].1["istmo.title"],
        "Un cliente tiene una alerta nueva"
    );
    world.register(&coach, vec![PushTopic::ClientAlerts]);
    client
        .publish_summary(&summary(vec![AlertKind::NoTraining]))
        .unwrap();
    assert_eq!(world.round().len(), 0, "the same alert again: no push");
    // An alert of a category the professional has no grant for: none.
    client
        .publish_summary(&summary(vec![
            AlertKind::NoTraining,
            AlertKind::WeightOffTrack,
        ]))
        .unwrap();
    assert_eq!(world.round().len(), 0);
}

#[test]
fn failures_retry_drop_gone_endpoints_and_targets_follow_sessions() {
    let Some(mut world) = World::start(DevTokens::default()) else {
        return;
    };
    let (coach, _) = world.server.professional("coach", "Coach Ana");
    let (mut client, signed) = world.server.google("client");
    let client_id = signed.account.user_id;
    link(&coach, &client, vec![GrantCategory::Training]);

    // A busy push service: retried later, then delivered.
    let device = world.register(&client, vec![PushTopic::Professionals]);
    world
        .fake
        .lock()
        .unwrap()
        .statuses
        .insert(device, VecDeque::from([503]));
    coach
        .send_delivery(client_id, &routine("Uno", None))
        .unwrap();
    assert_eq!(world.round().len(), 0);
    assert_eq!(world.sql("SELECT attempts FROM push_job"), "1");
    assert_eq!(world.round().len(), 0, "not before its time");
    world.sql("UPDATE push_job SET next_at = now() RETURNING 1");
    assert_eq!(world.round().len(), 1);

    // A gone endpoint: the target is deleted.
    let gone = world.register(&client, vec![PushTopic::Professionals]);
    world
        .fake
        .lock()
        .unwrap()
        .statuses
        .insert(gone, VecDeque::from([410]));
    coach
        .send_delivery(client_id, &routine("Dos", None))
        .unwrap();
    assert_eq!(world.round().len(), 0);
    assert_eq!(world.sql("SELECT count(*) FROM push_target"), "0");
    assert_eq!(world.sql("SELECT count(*) FROM push_job"), "0");

    // An endpoint registered by another account's session leaves the
    // first account: the device now belongs to someone else.
    let taken = world.register(&client, vec![PushTopic::Professionals]);
    let (other, _) = world.server.google("other");
    let endpoint = format!("{}/{taken}", world.base);
    let mut point = [7_u8; 65];
    point[0] = 4;
    other
        .register_push(&RegisterPush {
            provider: PushProvider::UnifiedPush,
            endpoint: Secret(endpoint),
            p256dh: URL_SAFE_NO_PAD.encode(point),
            auth: URL_SAFE_NO_PAD.encode([1_u8; 16]),
            topics: vec![PushTopic::Professionals],
            language: PushLanguage::En,
        })
        .unwrap();
    assert_eq!(
        world.sql(&format!(
            "SELECT count(*) FROM push_target WHERE user_id = '{client_id}'"
        )),
        "0"
    );
    coach
        .send_delivery(client_id, &routine("Tres", None))
        .unwrap();
    assert_eq!(world.round().len(), 0, "nothing for the client reaches it");

    // The export lists targets without their endpoints.
    world.register(&client, vec![PushTopic::Professionals]);
    let export = client.export().unwrap();
    assert_eq!(export.push_targets.len(), 1);
    assert!(!format!("{export:?}").contains(&world.base));

    // Removing the target, then signing out, leaves nothing.
    client.unregister_push().unwrap();
    assert_eq!(code(client.unregister_push()), ErrorCode::NotFound);
    world.register(&client, vec![PushTopic::Professionals]);
    client.sign_out().unwrap();
    assert_eq!(
        world.sql(&format!(
            "SELECT count(*) FROM push_target WHERE user_id = '{client_id}'"
        )),
        "0"
    );
}

#[test]
fn deletion_reminders_are_scheduled_cancelled_and_purged() {
    let Some(mut world) = World::start(DevTokens::default()) else {
        return;
    };
    let (client, signed) = world.server.google("client");
    let user = signed.account.user_id;
    // Topics do not apply: account reminders always go.
    world.register(&client, Vec::new());
    client.schedule_deletion().unwrap();
    assert_eq!(
        world.sql(
            "SELECT string_agg(detail::text, ',' ORDER BY detail) FROM push_event WHERE kind = 4"
        ),
        "1,7"
    );
    // The devices hear at once that deletion was asked.
    let notice = world.round();
    assert_eq!(notice.len(), 1);
    assert_eq!(notice[0].1["istmo.title"], "Se pidió borrar tu cuenta");
    assert_eq!(notice[0].1["istmo.url"], myos_api::push::SECURITY_URL);
    assert_eq!(notice[0].1["istmo.channel"], "account");
    // Writes are frozen, but the push target can still be registered.
    world.register(&client, Vec::new());
    world.sql("UPDATE push_event SET due_at = now() WHERE kind = 4 AND detail = 7 RETURNING 1");
    let received = world.round();
    assert_eq!(received.len(), 1);
    assert_eq!(
        received[0].1["istmo.title"],
        "Tu cuenta se borrará en 7 días"
    );
    assert_eq!(received[0].1["istmo.url"], "myos://open/account-deletion");
    assert_eq!(received[0].1["istmo.channel"], "account");
    client.cancel_deletion().unwrap();
    assert_eq!(
        world.sql("SELECT count(*) FROM push_event WHERE kind = 4"),
        "0"
    );
    client.schedule_deletion().unwrap();
    world
        .server
        .runtime
        .block_on(world.server.db.purge_account(user))
        .unwrap();
    assert_eq!(world.sql("SELECT count(*) FROM push_event"), "0");
    assert_eq!(world.sql("SELECT count(*) FROM push_target"), "0");
}

#[test]
fn the_runtime_role_cannot_read_or_queue_push_rows_of_others() {
    let Some(mut world) = World::start(DevTokens::default()) else {
        return;
    };
    let (client, _) = world.server.google("client");
    world.register(&client, vec![PushTopic::Professionals]);
    let config = world.server.cluster.config();
    let db = world.server.runtime.block_on(async move {
        let (db, connection) = config.connect(tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        db
    });
    world.server.runtime.block_on(async {
        db.batch_execute(&format!("SET app.user_id = '{}'", Uuid::now_v7()))
            .await
            .unwrap();
        let seen: i64 = db
            .query_one("SELECT count(*) FROM push_target", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(seen, 0, "another account's targets are invisible");
        assert!(
            db.execute(
                "INSERT INTO push_event (recipient, kind, ref, due_at) VALUES ($1, 1, $1, now())",
                &[&Uuid::now_v7()],
            )
            .await
            .is_err(),
            "events are queued by the server's triggers only"
        );
        assert!(
            db.query("SELECT * FROM push_claim(10)", &[]).await.is_err(),
            "claiming needs the maintenance scope"
        );
    });
}

#[test]
fn a_public_sender_refuses_local_endpoints() {
    let Some(mut world) = World::start(DevTokens::default()) else {
        return;
    };
    let (coach, _) = world.server.professional("coach", "Coach Ana");
    let (client, signed) = world.server.google("client");
    link(&coach, &client, vec![GrantCategory::Training]);
    world.register(&client, vec![PushTopic::Professionals]);
    coach
        .send_delivery(signed.account.user_id, &routine("Uno", None))
        .unwrap();
    let key = istmo_push_sender::VapidKey::generate().unwrap();
    let public = Arc::new(
        myos_server::push::Pusher::new(&myos_server::push::PushSettings {
            vapid_key_pem: key.pkcs8_pem,
            contact: "mailto:ops@myos.example".to_owned(),
        })
        .unwrap(),
    );
    world
        .server
        .runtime
        .block_on(public.round(&world.server.db))
        .unwrap();
    assert_eq!(world.fake.lock().unwrap().posts, 0, "never posted to");
    assert_eq!(world.sql("SELECT count(*) FROM push_job"), "0", "given up");
    assert_eq!(
        world.sql("SELECT count(*) FROM push_target"),
        "0",
        "an endpoint it never posts to is dropped"
    );
}
