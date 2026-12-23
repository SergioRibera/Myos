//! The server binary: `migrate` as its own step, start-up refusing an
//! unmigrated database, `SIGTERM` draining and exiting. Run with
//! `--features dev-auth` (for the shared cluster helper).
#![cfg(all(feature = "dev-auth", unix))]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::Cluster;

const BIN: &str = env!("CARGO_BIN_EXE_myos-server");

fn url(cluster: &Cluster, user: &str) -> String {
    format!(
        "host={} user={user} dbname=myos",
        cluster.socket_dir().display()
    )
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn server(cluster: &Cluster, port: u16) -> Command {
    let mut command = Command::new(BIN);
    command
        .env_clear()
        .env("MYOS_DATABASE_URL", url(cluster, "myos_app"))
        .env("MYOS_AUTH_SECRET", STANDARD.encode([7_u8; 32]))
        .env("MYOS_LISTEN", format!("127.0.0.1:{port}"))
        .env("MYOS_SHUTDOWN_GRACE_S", "5")
        .env("MYOS_LOG_FORMAT", "json")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn get(port: u16, path: &str) -> Option<u16> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    agent
        .get(&format!("http://127.0.0.1:{port}{path}"))
        .call()
        .ok()
        .map(|response| response.status().as_u16())
}

fn wait_healthy(child: &mut Child, port: u16) {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(20) {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("server exited early: {status}");
        }
        if get(port, "/health") == Some(200) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("server never answered");
}

fn wait_exit(child: &mut Child, within: Duration) -> std::process::ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(started.elapsed() < within, "server did not stop in time");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn migrate_is_its_own_step_and_sigterm_drains() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let port = free_port();

    // Unmigrated: the runtime refuses to start.
    let mut early = server(&cluster, port).spawn().unwrap();
    let status = wait_exit(&mut early, Duration::from_secs(20));
    assert!(!status.success(), "an unmigrated database stops the start");

    // `wait-migrated` gives up after its deadline while nothing migrates.
    let waited = Command::new(BIN)
        .env_clear()
        .env("MYOS_DATABASE_URL", url(&cluster, "myos_app"))
        .env("MYOS_WAIT_S", "1")
        .arg("wait-migrated")
        .status()
        .unwrap();
    assert!(!waited.success());
    // Waiting while the migration runs: it returns once it is done.
    let mut waiting = Command::new(BIN)
        .env_clear()
        .env("MYOS_DATABASE_URL", url(&cluster, "myos_app"))
        .env("MYOS_WAIT_S", "60")
        .arg("wait-migrated")
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(waiting.try_wait().unwrap().is_none(), "still waiting");

    // `migrate` needs only the migration settings and exits.
    let migrated = Command::new(BIN)
        .env_clear()
        .env("MYOS_MIGRATE_URL", url(&cluster, "myos_owner"))
        .arg("migrate")
        .output()
        .unwrap();
    assert!(migrated.status.success(), "{migrated:?}");
    assert_ne!(cluster.scalar("SELECT count(*) FROM schema_version"), "0");
    let waited = wait_exit(&mut waiting, Duration::from_secs(20));
    assert!(waited.success(), "the waiter sees the migration");
    // Again: nothing to do.
    let again = Command::new(BIN)
        .env_clear()
        .env("MYOS_MIGRATE_URL", url(&cluster, "myos_owner"))
        .arg("migrate")
        .status()
        .unwrap();
    assert!(again.success());
    let missing = Command::new(BIN)
        .env_clear()
        .arg("migrate")
        .status()
        .unwrap();
    assert!(!missing.success(), "migrate without its URL fails");

    let mut child = server(&cluster, port).spawn().unwrap();
    wait_healthy(&mut child, port);
    assert_eq!(get(port, "/ready"), Some(200));
    let killed = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = wait_exit(&mut child, Duration::from_secs(10));
    assert!(status.success(), "SIGTERM is a clean stop: {status}");
    let output = child.wait_with_output().unwrap();
    let logs = String::from_utf8_lossy(&output.stdout);
    assert!(logs.contains("draining"), "{logs}");
    assert!(
        logs.lines().all(|line| line.starts_with('{')),
        "JSON logs only: {logs}"
    );
    assert!(!logs.contains('\u{1b}'), "no colours in logs");
}

#[test]
fn a_member_of_the_owner_role_is_refused_at_start() {
    let Some(cluster) = Cluster::start() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _db = cluster.db(&runtime, 1);
    let tls = myos_server::db::DbTls::new(None).unwrap();
    // Inheriting the owner's privileges, or only able to SET ROLE to it.
    cluster.psql("CREATE ROLE myos_heir LOGIN IN ROLE myos_runtime, myos_owner");
    cluster.psql("CREATE ROLE myos_sneaky LOGIN IN ROLE myos_runtime");
    cluster.psql("GRANT myos_owner TO myos_sneaky WITH INHERIT FALSE");
    for role in ["myos_heir", "myos_sneaky"] {
        let db = myos_server::db::Db::new(cluster.config_as(role), 1, &tls).unwrap();
        let refused = runtime.block_on(db.check_runtime());
        assert!(
            matches!(refused, Err(myos_server::db::DbError::UnsafeRole(_))),
            "{role}: {refused:?}"
        );
    }
}
