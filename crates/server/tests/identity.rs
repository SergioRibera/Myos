//! Sign-in end to end: ID tokens, browser codes, mailed codes, sessions,
//! refresh rotation and reuse, linked identities, rate limits. Each
//! authorization rule has a test that plays the attacker.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use common::{Server, code, device, id_token, now_s, sign_token, status};
use myos_api::auth::{
    CodeSignIn, EmailStart, EmailVerify, IdTokenSignIn, IdentityKind, LinkEmail, LinkIdToken,
    Provider,
};
use myos_api::{ErrorCode, Secret};
use myos_server::auth::DevTokens;
use myos_server::limit::{Rate, Rates};
use myos_sync_http::api::{ApiClient, apple_nonce};
use uuid::Uuid;

/// Builds a token for a nonce.
type MakeToken<'a> = Box<dyn Fn(&str) -> String + 'a>;

fn sign_in(
    client: &mut ApiClient,
    provider: Provider,
    token: String,
    nonce: Secret,
) -> Result<myos_api::auth::SignedIn, myos_sync_http::api::ApiError> {
    client.sign_in_id_token(&IdTokenSignIn {
        provider,
        id_token: Secret(token),
        nonce,
        device: device(),
    })
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn id_tokens_sign_in_and_every_claim_is_checked() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    // First sign-in creates the account with its key; the next finds it.
    let (client, first) = server.google("google-sub-1");
    assert!(first.created);
    assert_eq!(first.account.account_key.0.len(), 32);
    let (_, again) = server.google("google-sub-1");
    assert!(!again.created);
    assert_eq!(again.account.user_id, first.account.user_id);
    assert_eq!(client.account().unwrap().user_id, first.account.user_id);

    // Apple carries the SHA-256 of the nonce.
    let mut apple = server.client();
    let nonce = apple.nonce().unwrap().nonce;
    let signed = sign_in(
        &mut apple,
        Provider::Apple,
        id_token(Provider::Apple, "apple-sub", &apple_nonce(&nonce)),
        nonce,
    )
    .unwrap();
    assert!(signed.created);

    // A nonce works once.
    let mut replay = server.client();
    let nonce = replay.nonce().unwrap().nonce;
    let token = id_token(Provider::Google, "google-sub-2", nonce.expose());
    sign_in(&mut replay, Provider::Google, token.clone(), nonce.clone()).unwrap();
    assert_eq!(
        code(sign_in(&mut replay, Provider::Google, token, nonce)),
        ErrorCode::InvalidNonce
    );
    // A nonce the server never issued.
    let forged = Secret("made-up-nonce".into());
    let token = id_token(Provider::Google, "google-sub-3", forged.expose());
    assert_eq!(
        code(sign_in(&mut replay, Provider::Google, token, forged)),
        ErrorCode::InvalidNonce
    );
    // A token carrying another nonce than the one presented.
    let nonce = replay.nonce().unwrap().nonce;
    let other = replay.nonce().unwrap().nonce;
    let token = id_token(Provider::Google, "google-sub-3", other.expose());
    assert_eq!(
        code(sign_in(&mut replay, Provider::Google, token, nonce)),
        ErrorCode::InvalidNonce
    );

    // Wrong audience, issuer, expiry, algorithm, key: all refused.
    let now = now_s();
    let header = serde_json::json!({ "alg": "RS256", "kid": "test" });
    let claims = |iss: &str, aud: &str, exp: i64, nonce: &str| {
        serde_json::json!({
            "iss": iss, "aud": aud, "sub": "attacker", "nonce": nonce,
            "iat": now, "exp": exp,
        })
    };
    let google = "https://accounts.google.com";
    let audience = common::GOOGLE_CLIENT;
    let bad: Vec<MakeToken<'_>> = vec![
        Box::new(move |nonce| {
            sign_token(&header, &claims(google, "someone-else", now + 600, nonce))
        }),
        Box::new(move |nonce| {
            sign_token(
                &serde_json::json!({ "alg": "RS256", "kid": "test" }),
                &claims("https://evil.example", audience, now + 600, nonce),
            )
        }),
        Box::new(move |nonce| {
            sign_token(
                &serde_json::json!({ "alg": "RS256", "kid": "test" }),
                &claims(google, audience, now - 3600, nonce),
            )
        }),
        Box::new(move |nonce| {
            sign_token(
                &serde_json::json!({ "alg": "HS256", "kid": "test" }),
                &claims(google, audience, now + 600, nonce),
            )
        }),
        Box::new(move |nonce| {
            sign_token(
                &serde_json::json!({ "alg": "RS256", "kid": "unknown" }),
                &claims(google, audience, now + 600, nonce),
            )
        }),
        Box::new(move |nonce| {
            // Signed, then the claims swapped for others.
            let good = sign_token(
                &serde_json::json!({ "alg": "RS256", "kid": "test" }),
                &claims(google, audience, now + 600, nonce),
            );
            let forged = sign_token(
                &serde_json::json!({ "alg": "RS256", "kid": "test" }),
                &serde_json::json!({ "iss": google, "aud": audience, "sub": "victim",
                                     "nonce": nonce, "iat": now, "exp": now + 600 }),
            );
            let mut parts: Vec<&str> = good.split('.').collect();
            parts[1] = forged.split('.').nth(1).unwrap();
            parts.join(".")
        }),
    ];
    for (index, make) in bad.iter().enumerate() {
        let nonce = replay.nonce().unwrap().nonce;
        let token = make(nonce.expose());
        assert_eq!(
            code(sign_in(&mut replay, Provider::Google, token, nonce)),
            ErrorCode::InvalidToken,
            "case {index}"
        );
    }
    // A Google token presented as Apple.
    let nonce = replay.nonce().unwrap().nonce;
    let token = id_token(Provider::Google, "google-sub-4", nonce.expose());
    assert_eq!(
        code(sign_in(&mut replay, Provider::Apple, token, nonce)),
        ErrorCode::InvalidToken
    );
}

#[test]
fn browser_codes_are_exchanged_once() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let mut client = server.client();
    let nonce = client.nonce().unwrap().nonce;
    server.exchange.register(
        "auth-code",
        "verifier",
        id_token(Provider::Apple, "apple-web", nonce.expose()),
    );
    let request = CodeSignIn {
        provider: Provider::Apple,
        code: Secret("auth-code".into()),
        code_verifier: Secret("verifier".into()),
        redirect_uri: "https://myos.example/callback".into(),
        nonce,
        device: device(),
    };
    assert!(client.sign_in_code(&request).unwrap().created);
    // The code is gone; a wrong verifier never matched.
    assert_eq!(code(client.sign_in_code(&request)), ErrorCode::InvalidToken);
}

#[test]
fn mailed_codes_are_hashed_limited_and_single_use() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let mut client = server.client();
    let start = EmailStart {
        email: Secret(" Ana@Example.com ".into()),
        locale: Some("es".into()),
    };
    client.email_start(&start).unwrap();
    let mailed = server.mailer.last_code("ana@example.com").unwrap();
    let verify = |code: &str| EmailVerify {
        email: Secret("ana@example.com".into()),
        code: Secret(code.to_owned()),
        device: device(),
    };
    // Nothing readable is stored: no address, no code.
    server.runtime.block_on(async {
        let (pg, connection) = server
            .cluster
            .config_as("postgres")
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        let row = pg
            .query_one("SELECT code_mac FROM email_code", &[])
            .await
            .unwrap();
        let mac: Vec<u8> = row.get(0);
        assert_ne!(mac, mailed.as_bytes());
        assert!(!mac.windows(6).any(|window| window == mailed.as_bytes()));
    });
    // A wrong guess counts; the right code then signs in and is used up.
    let wrong = if mailed == "000000" {
        "111111"
    } else {
        "000000"
    };
    assert_eq!(
        code(client.email_verify(&verify(wrong))),
        ErrorCode::InvalidCode
    );
    let signed = client.email_verify(&verify(&mailed)).unwrap();
    assert!(signed.created);
    assert_eq!(client.identities().unwrap()[0].kind, IdentityKind::Email);
    assert_eq!(
        code(client.email_verify(&verify(&mailed))),
        ErrorCode::InvalidCode
    );

    // Five wrong guesses end a code, even for the right one after.
    client.email_start(&start).unwrap();
    let mailed = server.mailer.last_code("ana@example.com").unwrap();
    let wrong = if mailed == "000000" {
        "111111"
    } else {
        "000000"
    };
    for _ in 0..5 {
        assert_eq!(
            code(client.email_verify(&verify(wrong))),
            ErrorCode::InvalidCode
        );
    }
    assert_eq!(
        code(client.email_verify(&verify(&mailed))),
        ErrorCode::InvalidCode
    );

    // Five codes an hour per address.
    for _ in 0..3 {
        client.email_start(&start).unwrap();
    }
    assert_eq!(code(client.email_start(&start)), ErrorCode::RateLimited);
    // Other addresses are not affected; a malformed one is refused.
    client
        .email_start(&EmailStart {
            email: Secret("bob@example.com".into()),
            locale: None,
        })
        .unwrap();
    assert_eq!(
        code(client.email_start(&EmailStart {
            email: Secret("not-an-address".into()),
            locale: None,
        })),
        ErrorCode::InvalidRequest
    );
}

#[test]
fn refresh_rotates_and_a_reused_token_ends_the_session() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (mut phone, signed) = server.google("rotating");
    let first = signed.tokens;
    let second = phone.refresh(&first.refresh_token).unwrap();
    assert_eq!(second.session_id, first.session_id);
    assert_ne!(second.refresh_token, first.refresh_token);
    phone.account().unwrap();
    // The old access token no longer works.
    let mut stale = server.client();
    stale.set_access_token(&first.access_token);
    assert_eq!(status(stale.account()), 401);
    // An attacker replays the first refresh token: refused, and the whole
    // session ends, the legitimate device included.
    let mut attacker = server.client();
    assert_eq!(
        code(attacker.refresh(&first.refresh_token)),
        ErrorCode::InvalidToken
    );
    assert_eq!(status(phone.account()), 401);
    assert_eq!(
        code(phone.refresh(&second.refresh_token)),
        ErrorCode::InvalidToken
    );
    // Garbage is refused.
    assert_eq!(
        code(attacker.refresh(&Secret("r.garbage".into()))),
        ErrorCode::InvalidToken
    );
}

#[test]
fn sessions_end_one_by_one_or_everywhere() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (mut phone, _) = server.google("multi");
    let (mut laptop, laptop_signed) = server.google("multi");
    let (tablet, _) = server.google("multi");
    let sessions = phone.sessions().unwrap();
    assert_eq!(sessions.len(), 3);
    assert_eq!(sessions.iter().filter(|session| session.current).count(), 1);
    // One device removes another.
    phone.end_session(laptop_signed.tokens.session_id).unwrap();
    assert_eq!(status(laptop.account()), 401);
    // Another account cannot end these sessions.
    let (stranger, _) = server.google("stranger");
    assert_eq!(
        code(stranger.end_session(phone.sessions().unwrap()[0].id)),
        ErrorCode::NotFound
    );
    phone.sign_out().unwrap();
    tablet.account().unwrap();
    let mut tablet = tablet;
    tablet.sign_out_everywhere().unwrap();
    assert!(matches!(
        phone.account(),
        Err(myos_sync_http::api::ApiError::NotSignedIn)
    ));
    let (fresh, _) = server.google("multi");
    assert_eq!(fresh.sessions().unwrap().len(), 1);
    assert_eq!(code(laptop.sign_out()), ErrorCode::Unauthorized);
}

#[test]
fn identities_link_to_one_account_only() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (client, signed) = server.google("owner-google");
    // Link an address, then sign in with it: same account.
    client
        .email_start(&EmailStart {
            email: Secret("owner@example.com".into()),
            locale: None,
        })
        .unwrap();
    let mailed = server.mailer.last_code("owner@example.com").unwrap();
    let identities = client
        .link_email(&LinkEmail {
            email: Secret("owner@example.com".into()),
            code: Secret(mailed),
        })
        .unwrap();
    assert_eq!(identities.len(), 2);
    let mut by_mail = server.client();
    by_mail
        .email_start(&EmailStart {
            email: Secret("owner@example.com".into()),
            locale: None,
        })
        .unwrap();
    let mailed = server.mailer.last_code("owner@example.com").unwrap();
    let again = by_mail
        .email_verify(&EmailVerify {
            email: Secret("owner@example.com".into()),
            code: Secret(mailed),
            device: device(),
        })
        .unwrap();
    assert_eq!(again.account.user_id, signed.account.user_id);
    assert!(!again.created);

    // Another account's Google identity cannot be taken over.
    let (_, victim) = server.google("victim-google");
    let nonce = client.nonce().unwrap().nonce;
    let taken = client.link_id_token(&LinkIdToken {
        provider: Provider::Google,
        id_token: Secret(id_token(Provider::Google, "victim-google", nonce.expose())),
        nonce,
    });
    assert_eq!(code(taken), ErrorCode::IdentityInUse);
    let (victim_client, _) = server.google("victim-google");
    assert_eq!(
        victim_client.account().unwrap().user_id,
        victim.account.user_id
    );

    // Unlink one; the last one stays.
    let google = identities
        .iter()
        .find(|identity| identity.kind == IdentityKind::Google)
        .unwrap()
        .id;
    client.unlink_identity(google).unwrap();
    let last = client.identities().unwrap()[0].id;
    assert_eq!(code(client.unlink_identity(last)), ErrorCode::LastIdentity);
    // Nobody unlinks another account's identity.
    assert_eq!(
        code(victim_client.unlink_identity(last)),
        ErrorCode::NotFound
    );
}

#[test]
fn sign_in_is_rate_limited_per_address() {
    let tight = Rate {
        burst: 3,
        per_minute: 1,
    };
    let Some(server) = Server::start_with(
        DevTokens::default(),
        Rates {
            sensitive: tight,
            ..common::generous()
        },
    ) else {
        return;
    };
    let client = server.client();
    for _ in 0..3 {
        client.nonce().unwrap();
    }
    assert_eq!(code(client.nonce()), ErrorCode::RateLimited);
    assert_eq!(status(client.nonce()), 429);
}

#[test]
fn requests_carry_ids_and_health_answers() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();
    let health = agent
        .get(format!("{}/health", server.base))
        .header("x-request-id", "client-chosen-id")
        .call()
        .unwrap();
    assert_eq!(health.status().as_u16(), 200);
    let id = health.headers()["x-request-id"].to_str().unwrap();
    assert!(Uuid::parse_str(id).is_ok(), "the server's own id");
    let ready = agent.get(format!("{}/ready", server.base)).call().unwrap();
    assert_eq!(ready.status().as_u16(), 200);
    // Errors are JSON with a code.
    let mut unauthorized = agent
        .get(format!("{}/v1/account", server.base))
        .call()
        .unwrap();
    assert_eq!(unauthorized.status().as_u16(), 401);
    let body: myos_api::ErrorBody = unauthorized.body_mut().read_json().unwrap();
    assert_eq!(body.error, ErrorCode::Unauthorized);
    // Oversized and malformed bodies are refused before any work.
    let big = vec![b'x'; 600 * 1024];
    let refused = agent
        .post(format!("{}/v1/auth/email/start", server.base))
        .header("Content-Type", "application/json")
        .send(&big[..])
        .unwrap();
    assert_eq!(refused.status().as_u16(), 413);
    let malformed = agent
        .post(format!("{}/v1/auth/oidc", server.base))
        .header("Content-Type", "application/json")
        .send("{\"provider\": \"myspace\"}")
        .unwrap();
    assert_eq!(malformed.status().as_u16(), 400);
}
