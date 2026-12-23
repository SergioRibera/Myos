//! A small HTTP/1.1 server on a loopback port for screen tests: one request
//! per connection, answered by a handler the test writes, every call
//! recorded. Stands in for the Myos server (and for any other service the
//! app reaches over HTTP).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A request as the handler sees it.
#[derive(Debug, Clone)]
pub struct Request {
    /// `GET`, `POST`, ….
    pub method: String,
    /// Path without the query.
    pub path: String,
    /// The query string, empty when none.
    pub query: String,
    /// The body.
    pub body: Vec<u8>,
}

impl Request {
    /// The body read as JSON.
    ///
    /// # Panics
    ///
    /// When the body is not `T` (a test failure).
    #[must_use]
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }
}

/// An answer: status, content type, body. `None` closes the connection
/// without answering (no network on the way).
pub type Reply = Option<(u16, &'static str, Vec<u8>)>;

/// A JSON answer.
///
/// # Panics
///
/// When `value` does not serialize.
#[must_use]
#[expect(
    clippy::unnecessary_wraps,
    reason = "handlers return `Reply`, `None` being the closed connection"
)]
pub fn json(value: &impl serde::Serialize) -> Reply {
    Some((
        200,
        "application/json",
        serde_json::to_vec(value).expect("answers serialize"),
    ))
}

/// An answer with no body.
#[must_use]
#[expect(
    clippy::unnecessary_wraps,
    reason = "handlers return `Reply`, `None` being the closed connection"
)]
pub const fn status(code: u16) -> Reply {
    Some((code, "application/json", Vec::new()))
}

/// An API error answer (`{"error": "<code>"}`).
#[must_use]
#[expect(
    clippy::unnecessary_wraps,
    reason = "handlers return `Reply`, `None` being the closed connection"
)]
pub fn error(code: u16, name: &str) -> Reply {
    Some((
        code,
        "application/json",
        format!("{{\"error\":\"{name}\"}}").into_bytes(),
    ))
}

type Handler = Box<dyn FnMut(&Request) -> Reply + Send>;

/// The server's state the test reads and steers.
pub struct Calls {
    /// Every request, in order.
    pub seen: Vec<Request>,
    /// Answers wait this long.
    pub delay: Duration,
}

/// A running loopback server.
#[derive(Clone)]
pub struct TestServer {
    /// `http://127.0.0.1:<port>`.
    pub base: String,
    calls: Arc<Mutex<Calls>>,
}

impl TestServer {
    /// Serve `handler` on a free loopback port.
    ///
    /// # Panics
    ///
    /// When no port or thread is available.
    #[must_use]
    pub fn start(handler: impl FnMut(&Request) -> Reply + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let calls = Arc::new(Mutex::new(Calls {
            seen: Vec::new(),
            delay: Duration::ZERO,
        }));
        let state = Arc::clone(&calls);
        let mut handler: Handler = Box::new(handler);
        std::thread::Builder::new()
            .name("myos-test-server".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let Some(request) = read(&stream) else {
                        continue;
                    };
                    let delay = {
                        let mut calls = state.lock().expect("lock");
                        calls.seen.push(request.clone());
                        calls.delay
                    };
                    let reply = handler(&request);
                    std::thread::sleep(delay);
                    let Some((code, kind, body)) = reply else {
                        continue;
                    };
                    let head = format!(
                        "HTTP/1.1 {code} X\r\nContent-Type: {kind}\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _closed = stream
                        .write_all(head.as_bytes())
                        .and_then(|()| stream.write_all(&body));
                }
            })
            .expect("server thread");
        Self { base, calls }
    }

    /// Whether `method path` was called.
    #[must_use]
    pub fn called(&self, method: &str, path: &str) -> bool {
        self.calls
            .lock()
            .expect("lock")
            .seen
            .iter()
            .any(|seen| seen.method == method && seen.path == path)
    }

    /// The requests to `method path`, oldest first.
    #[must_use]
    pub fn requests(&self, method: &str, path: &str) -> Vec<Request> {
        self.calls
            .lock()
            .expect("lock")
            .seen
            .iter()
            .filter(|seen| seen.method == method && seen.path == path)
            .cloned()
            .collect()
    }

    /// Make every answer wait `delay`.
    pub fn delay(&self, delay: Duration) {
        self.calls.lock().expect("lock").delay = delay;
    }
}

fn read(stream: &std::net::TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (target.clone(), String::new()),
    };
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        query,
        body,
    })
}
