//! Sign-in end to end: ID tokens, browser codes, mailed codes, sessions,
//! refresh rotation and reuse, linked identities, rate limits. Each
//! authorization rule has a test that plays the attacker.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use common::{Server, code, device, id_token, now_s, sign_token, status};
use myos_api::auth::{
    CodeSignIn, EmailCode, EmailStart, EmailVerify, IdTokenSignIn, IdentityKind, LinkEmail,
    LinkIdToken, Provider, ReauthCode, ReauthEmail, ReauthIdToken,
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
fn an_apple_account_confirms_with_a_browser_code() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let mut client = server.client();
    let nonce = client.nonce().unwrap().nonce;
    server.exchange.register(
        "sign-in-code",
        "verifier",
        id_token(Provider::Apple, "apple-only", nonce.expose()),
    );
    let signed = client
        .sign_in_code(&CodeSignIn {
            provider: Provider::Apple,
            code: Secret("sign-in-code".into()),
            code_verifier: Secret("verifier".into()),
            redirect_uri: "https://myos.example/callback".into(),
            nonce,
            device: device(),
        })
        .unwrap();
    client.set_access_token(&signed.tokens.access_token);
    server.cluster.psql_on(
        "myos",
        &format!(
            "UPDATE auth_session SET verified_at = now() - interval '1 hour' WHERE id = '{}'",
            signed.tokens.session_id
        ),
    );
    assert_eq!(status(client.schedule_deletion()), 403);
    let reauth = |code: &str, subject: &str| {
        let nonce = client.nonce().unwrap().nonce;
        server.exchange.register(
            code,
            "verifier",
            id_token(Provider::Apple, subject, nonce.expose()),
        );
        client.reauth_code(&ReauthCode {
            provider: Provider::Apple,
            code: Secret(code.into()),
            code_verifier: Secret("verifier".into()),
            redirect_uri: "https://myos.example/callback".into(),
            nonce,
        })
    };
    // Another Apple account's code does not confirm this one.
    assert_eq!(
        code(reauth("stranger-code", "apple-stranger")),
        ErrorCode::Forbidden
    );
    reauth("owner-code", "apple-only").unwrap();
    client.schedule_deletion().unwrap();
}

/// Ask a code for `email`: the attempt and the code mailed.
fn mail_code(server: &Server, client: &ApiClient, email: &str) -> (Secret, String) {
    let started = client
        .email_start_attempt(&EmailStart {
            email: Secret(email.to_owned()),
            locale: Some("es".into()),
        })
        .unwrap();
    let mailed = server.mailer.last_code(email).unwrap();
    (started.attempt, mailed)
}

/// Ask a code for `email` as if from `source` (behind the trusted proxy):
/// the attempt and the code mailed, or the error code.
fn mail_code_from(
    server: &Server,
    email: &str,
    source: &str,
) -> Result<(Secret, String), ErrorCode> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let mut answer = agent
        .post(&format!("{}/v1/auth/email/start", server.base))
        .header("X-Forwarded-For", source)
        .send_json(&EmailStart {
            email: Secret(email.to_owned()),
            locale: None,
        })
        .unwrap();
    if answer.status().as_u16() != 202 {
        let body: myos_api::ErrorBody = answer.body_mut().read_json().unwrap();
        return Err(body.error);
    }
    let started: myos_api::auth::EmailStarted = answer.body_mut().read_json().unwrap();
    Ok((started.attempt, server.mailer.last_code(email).unwrap()))
}

/// A well-formed code that is not `mailed`.
fn other_code(mailed: &str) -> &'static str {
    if EmailCode::parse(mailed) == EmailCode::parse("0000-0000") {
        "1111-1111"
    } else {
        "0000-0000"
    }
}

fn verify(email: &str, code: &str, attempt: Option<&Secret>) -> EmailVerify {
    EmailVerify {
        email: Secret(email.to_owned()),
        code: Secret(code.to_owned()),
        device: device(),
        attempt: attempt.cloned(),
    }
}

#[test]
fn mailed_codes_are_hashed_bound_to_their_attempt_and_single_use() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let mut client = server.client();
    let (attempt, mailed) = mail_code(&server, &client, "ana@example.com");
    assert!(
        EmailCode::parse(&mailed).is_some() && mailed.len() == 9,
        "eight characters in two groups: {mailed}"
    );
    // Nothing readable is stored: no address, no code, no attempt.
    server.runtime.block_on(async {
        let (pg, connection) = server
            .cluster
            .config_as("postgres")
            .connect(tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        let row = pg
            .query_one("SELECT code_mac, attempt_hash FROM email_code", &[])
            .await
            .unwrap();
        let mac: Vec<u8> = row.get(0);
        let stored_attempt: Vec<u8> = row.get(1);
        let normal = EmailCode::parse(&mailed).unwrap();
        assert!(
            !mac.windows(8)
                .any(|window| window == normal.as_str().as_bytes())
        );
        assert_ne!(stored_attempt, attempt.expose().as_bytes());
    });
    let email = "ana@example.com";
    // Without the attempt, or with another one, the right code is refused.
    assert_eq!(
        code(client.email_verify(&verify(email, &mailed, None))),
        ErrorCode::InvalidCode
    );
    let (foreign, _) = mail_code(&server, &server.client(), email);
    let stolen = myos_api::Secret("not-this-attempt".into());
    for wrong_attempt in [&stolen, &foreign] {
        assert_eq!(
            code(client.email_verify(&verify(email, &mailed, Some(wrong_attempt)))),
            ErrorCode::InvalidCode
        );
    }
    // A wrong guess counts; the right code (typed any way) signs in once.
    assert_eq!(
        code(client.email_verify(&verify(email, other_code(&mailed), Some(&attempt)))),
        ErrorCode::InvalidCode
    );
    let typed = mailed.replace('-', " ").to_lowercase();
    let signed = client
        .email_verify(&verify(email, &typed, Some(&attempt)))
        .unwrap();
    assert!(signed.created);
    assert_eq!(client.identities().unwrap()[0].kind, IdentityKind::Email);
    assert_eq!(
        code(client.email_verify(&verify(email, &mailed, Some(&attempt)))),
        ErrorCode::InvalidCode
    );

    // Five wrong guesses end a code, even for the right one after.
    let (attempt, mailed) = mail_code(&server, &client, email);
    for _ in 0..5 {
        assert_eq!(
            code(client.email_verify(&verify(email, other_code(&mailed), Some(&attempt)))),
            ErrorCode::InvalidCode
        );
    }
    assert_eq!(
        code(client.email_verify(&verify(email, &mailed, Some(&attempt)))),
        ErrorCode::InvalidCode
    );

    // Five codes an hour per address from one source (three asked so far).
    for _ in 0..2 {
        client
            .email_start_attempt(&EmailStart {
                email: Secret(email.into()),
                locale: None,
            })
            .unwrap();
    }
    assert_eq!(
        code(client.email_start_attempt(&EmailStart {
            email: Secret(email.into()),
            locale: None,
        })),
        ErrorCode::RateLimited
    );
    // Other addresses are not affected; a malformed one is refused.
    client
        .email_start_attempt(&EmailStart {
            email: Secret("bob@example.com".into()),
            locale: None,
        })
        .unwrap();
    assert_eq!(
        code(client.email_start_attempt(&EmailStart {
            email: Secret("not-an-address".into()),
            locale: None,
        })),
        ErrorCode::InvalidRequest
    );
}

#[test]
fn guessing_locks_the_address_but_not_its_owner() {
    let loopback: myos_server::limit::Cidr = "127.0.0.0/8".parse().unwrap();
    let Some(server) = Server::start_behind_proxy(
        DevTokens::default(),
        common::generous(),
        myos_server::limit::TrustedProxies::from(vec![loopback]),
    ) else {
        return;
    };
    let email = "target@example.com";
    let mut client = server.client();
    // The attacker asks codes from several sources and guesses: ten wrong
    // codes lock the address.
    for source in ["198.51.100.1", "198.51.100.2"] {
        let (attempt, mailed) = mail_code_from(&server, email, source).unwrap();
        for _ in 0..5 {
            assert_eq!(
                code(client.email_verify(&verify(email, other_code(&mailed), Some(&attempt)))),
                ErrorCode::InvalidCode
            );
        }
    }
    // An attempt that already failed is refused while locked, even with
    // its right code.
    let (attempt, mailed) = mail_code_from(&server, email, "198.51.100.9").unwrap();
    assert_eq!(
        code(client.email_verify(&verify(email, other_code(&mailed), Some(&attempt)))),
        ErrorCode::InvalidCode
    );
    assert_eq!(
        code(client.email_verify(&verify(email, &mailed, Some(&attempt)))),
        ErrorCode::RateLimited
    );
    assert_eq!(
        server
            .cluster
            .scalar("SELECT (locked_until > now())::text FROM email_guard"),
        "true"
    );
    // The owner asks a fresh code and types it right: signed in.
    let (attempt, mailed) = mail_code_from(&server, email, "203.0.113.9").unwrap();
    client
        .email_verify(&verify(email, &mailed, Some(&attempt)))
        .unwrap();
    assert_eq!(
        server
            .cluster
            .scalar("SELECT coalesce(locked_until > now(), false)::text FROM email_guard"),
        "false",
        "a right code clears the lock"
    );
}

/// Move every code of the address back by `minutes`.
fn age_codes(server: &Server, minutes: u32) {
    server.cluster.psql_on(
        "myos",
        &format!("UPDATE email_code SET created_at = created_at - interval '{minutes} minutes'"),
    );
}

#[test]
fn a_flood_of_codes_slows_new_sources_but_never_locks_the_owner_out() {
    let loopback: myos_server::limit::Cidr = "127.0.0.0/8".parse().unwrap();
    let Some(server) = Server::start_behind_proxy(
        DevTokens::default(),
        common::generous(),
        myos_server::limit::TrustedProxies::from(vec![loopback]),
    ) else {
        return;
    };
    let email = "victim@example.com";
    let owner = "203.0.113.9";
    // The owner signed in from their network before.
    let (attempt, mailed) = mail_code_from(&server, email, owner).unwrap();
    server
        .client()
        .email_verify(&verify(email, &mailed, Some(&attempt)))
        .unwrap();
    // An attacker asks codes from many sources: past the first few of the
    // day a source the address never signed in from waits between codes,
    // longer each time.
    for source in 1..myos_server::db::CODES_BEFORE_WAIT {
        mail_code_from(&server, email, &format!("192.0.2.{source}")).unwrap();
    }
    assert_eq!(
        mail_code_from(&server, email, "192.0.2.200").map(drop),
        Err(ErrorCode::RateLimited)
    );
    // The owner's network still gets a code at once and signs in.
    let (attempt, mailed) = mail_code_from(&server, email, owner).unwrap();
    server
        .client()
        .email_verify(&verify(email, &mailed, Some(&attempt)))
        .unwrap();
    // Nobody is refused for good: once the wait passed (two minutes now),
    // a new source gets a code too, and the next one waits longer.
    age_codes(&server, 3);
    mail_code_from(&server, email, "198.51.100.7").unwrap();
    assert_eq!(
        mail_code_from(&server, email, "198.51.100.8").map(drop),
        Err(ErrorCode::RateLimited)
    );
    age_codes(&server, 3);
    assert_eq!(
        mail_code_from(&server, email, "198.51.100.8").map(drop),
        Err(ErrorCode::RateLimited),
        "the wait doubles"
    );
    age_codes(&server, 2);
    mail_code_from(&server, email, "198.51.100.8").unwrap();

    // One source gets at most a few codes an hour and ten a day, known or
    // not.
    for _ in 0..3 {
        mail_code_from(&server, email, owner).unwrap();
    }
    assert_eq!(
        mail_code_from(&server, email, owner).map(drop),
        Err(ErrorCode::RateLimited)
    );
    age_codes(&server, 70);
    for _ in 0..5 {
        mail_code_from(&server, email, owner).unwrap();
    }
    age_codes(&server, 70);
    assert_eq!(
        mail_code_from(&server, email, owner).map(drop),
        Err(ErrorCode::RateLimited),
        "ten a day per source"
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
    let (attempt, mailed) = mail_code(&server, &client, "owner@example.com");
    let identities = client
        .link_email(&LinkEmail {
            email: Secret("owner@example.com".into()),
            code: Secret(mailed),
            attempt: Some(attempt),
        })
        .unwrap();
    assert_eq!(identities.len(), 2);
    let mut by_mail = server.client();
    let (attempt, mailed) = mail_code(&server, &by_mail, "owner@example.com");
    let again = by_mail
        .email_verify(&verify("owner@example.com", &mailed, Some(&attempt)))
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

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn identity_changes_need_a_recent_sign_in_and_tell_the_devices() {
    let Some(server) = Server::start(DevTokens::default()) else {
        return;
    };
    let (client, signed) = server.google("stepped-up");
    let user = signed.account.user_id;
    let session = signed.tokens.session_id;
    let age = |minutes: u32| {
        server.cluster.psql_on(
            "myos",
            &format!(
                "UPDATE auth_session SET verified_at = now() - interval '{minutes} minutes' \
                 WHERE id = '{session}'"
            ),
        );
    };
    let notices = || -> String {
        server.cluster.scalar(&format!(
            "SELECT string_agg(detail::text, ',' ORDER BY id) FROM push_event \
             WHERE recipient = '{user}' AND kind = 5"
        ))
    };
    // Fresh from sign-in: linking works and the devices are told.
    let (attempt, mailed) = mail_code(&server, &client, "stepped@example.com");
    client
        .link_email(&LinkEmail {
            email: Secret("stepped@example.com".into()),
            code: Secret(mailed),
            attempt: Some(attempt),
        })
        .unwrap();
    assert_eq!(notices(), "1");

    // A stolen access token is used an hour after its session signed in:
    // linking, unlinking and deletion are refused.
    age(60);
    let nonce = client.nonce().unwrap().nonce;
    let attacker_link = client.link_id_token(&LinkIdToken {
        provider: Provider::Apple,
        id_token: Secret(id_token(Provider::Apple, "attacker-apple", nonce.expose())),
        nonce,
    });
    assert_eq!(code(attacker_link), ErrorCode::ReauthRequired);
    assert_eq!(status(client.schedule_deletion()), 403);
    let email_identity = client
        .identities()
        .unwrap()
        .into_iter()
        .find(|identity| identity.kind == IdentityKind::Email)
        .unwrap()
        .id;
    assert_eq!(
        code(client.unlink_identity(email_identity)),
        ErrorCode::ReauthRequired
    );
    let (attempt, mailed) = mail_code(&server, &client, "attacker@example.com");
    assert_eq!(
        code(client.link_email(&LinkEmail {
            email: Secret("attacker@example.com".into()),
            code: Secret(mailed),
            attempt: Some(attempt),
        })),
        ErrorCode::ReauthRequired
    );
    // Re-checking with an identity of another account (or none) fails.
    let (_, _other) = server.google("someone-else");
    let nonce = client.nonce().unwrap().nonce;
    assert_eq!(
        code(client.reauth_id_token(&ReauthIdToken {
            provider: Provider::Google,
            id_token: Secret(id_token(Provider::Google, "someone-else", nonce.expose())),
            nonce,
        })),
        ErrorCode::Forbidden
    );
    let (attempt, mailed) = mail_code(&server, &client, "attacker@example.com");
    assert_eq!(
        code(client.reauth_email(&ReauthEmail {
            email: Secret("attacker@example.com".into()),
            code: Secret(mailed),
            attempt,
        })),
        ErrorCode::Forbidden
    );
    assert_eq!(notices(), "1", "nothing changed");

    // The owner proves it again (Google, or the linked address): the
    // changes go through for a while.
    let nonce = client.nonce().unwrap().nonce;
    let rechecked = client
        .reauth_id_token(&ReauthIdToken {
            provider: Provider::Google,
            id_token: Secret(id_token(Provider::Google, "stepped-up", nonce.expose())),
            nonce,
        })
        .unwrap();
    assert_eq!(rechecked.valid_for_s, myos_api::auth::REAUTH_TTL_S);
    client.unlink_identity(email_identity).unwrap();
    assert_eq!(notices(), "1,2");
    age(60);
    let (attempt, mailed) = mail_code(&server, &client, "stepped@example.com");
    assert_eq!(
        code(client.reauth_email(&ReauthEmail {
            email: Secret("stepped@example.com".into()),
            code: Secret(mailed),
            attempt,
        })),
        ErrorCode::Forbidden,
        "the address was unlinked"
    );
    // Another session's sign-in does not open this one.
    let (_laptop, _) = server.google("stepped-up");
    assert_eq!(status(client.schedule_deletion()), 403);
    let nonce = client.nonce().unwrap().nonce;
    client
        .reauth_id_token(&ReauthIdToken {
            provider: Provider::Google,
            id_token: Secret(id_token(Provider::Google, "stepped-up", nonce.expose())),
            nonce,
        })
        .unwrap();
    client.schedule_deletion().unwrap();
    assert_eq!(notices(), "1,2,3");
}
