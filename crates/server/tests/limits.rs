//! Rate limits behind a reverse proxy: forged `X-Forwarded-For` entries
//! never buy fresh buckets. Run with `--features dev-auth`.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::time::Duration;

use common::{Server, generous};
use myos_server::auth::DevTokens;
use myos_server::limit::{Cidr, Rate, TrustedProxies};

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into()
}

fn health(agent: &ureq::Agent, base: &str, forwarded: &[&str]) -> u16 {
    let mut request = agent.get(&format!("{base}/health"));
    for line in forwarded {
        request = request.header("X-Forwarded-For", *line);
    }
    request.call().unwrap().status().as_u16()
}

#[test]
fn forged_forwarded_entries_share_the_real_clients_bucket() {
    let rates = myos_server::limit::Rates {
        address: Rate {
            burst: 5,
            per_minute: 1,
        },
        ..generous()
    };
    let loopback: Cidr = "127.0.0.0/8".parse().unwrap();
    let Some(server) = Server::start_behind_proxy(
        DevTokens::default(),
        rates,
        TrustedProxies::from(vec![loopback]),
    ) else {
        return;
    };
    let agent = agent();
    // The attacker rotates the leftmost entry; the proxy appended the real
    // address last.
    let statuses: Vec<u16> = (0..8)
        .map(|n| {
            let forged = format!("198.51.100.{n}, 203.0.113.9");
            health(&agent, &server.base, &[forged.as_str()])
        })
        .collect();
    assert_eq!(&statuses[..5], &[200; 5]);
    assert!(
        statuses[5..].iter().all(|status| *status == 429),
        "{statuses:?}"
    );
    // A second header line cannot hide the appended address either.
    assert_eq!(
        health(&agent, &server.base, &["198.51.100.77", "203.0.113.9"]),
        429
    );
    // Another client behind the same proxy has its own bucket.
    assert_eq!(health(&agent, &server.base, &["203.0.113.10"]), 200);
    // IPv6 clients are keyed by their /64.
    for n in 0..5 {
        let address = format!("2001:db8:aa:bb::{n:x}");
        assert_eq!(health(&agent, &server.base, &[address.as_str()]), 200);
    }
    assert_eq!(health(&agent, &server.base, &["2001:db8:aa:bb::ffff"]), 429);
}

#[test]
fn anonymous_requests_past_their_slots_are_refused_not_queued() {
    let user = uuid::Uuid::now_v7();
    let Some(server) = Server::start_with_http(
        DevTokens::default().with("dev", user),
        myos_server::http::HttpConfig {
            rates: generous(),
            anonymous_slots: 0,
            ..myos_server::http::HttpConfig::default()
        },
    ) else {
        return;
    };
    let agent = agent();
    let nonce = agent
        .post(&format!("{}/v1/auth/nonce", server.base))
        .send_empty()
        .unwrap();
    assert_eq!(nonce.status().as_u16(), 429);
    // Signed-in traffic and health checks are not affected.
    server.dev("dev").account().unwrap();
    assert_eq!(health(&agent, &server.base, &[]), 200);
}

#[test]
fn a_slow_anonymous_body_holds_no_slot() {
    use std::io::Write as _;
    let Some(server) = Server::start_with_http(
        DevTokens::default(),
        myos_server::http::HttpConfig {
            rates: generous(),
            anonymous_slots: 1,
            ..myos_server::http::HttpConfig::default()
        },
    ) else {
        return;
    };
    // A client announces a body and sends it a byte at a time.
    let address = server.base.trim_start_matches("http://");
    let mut slow = std::net::TcpStream::connect(address).unwrap();
    write!(
        slow,
        "POST /v1/auth/email/start HTTP/1.1\r\nHost: {address}\r\n\
         Content-Type: application/json\r\nContent-Length: 64\r\n\r\n{{"
    )
    .unwrap();
    slow.flush().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    // Everyone else still gets the one slot.
    let agent = agent();
    let nonce = agent
        .post(&format!("{}/v1/auth/nonce", server.base))
        .send_empty()
        .unwrap();
    assert_eq!(nonce.status().as_u16(), 200);
    drop(slow);
}
