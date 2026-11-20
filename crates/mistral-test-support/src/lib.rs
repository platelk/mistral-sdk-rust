//! A minimal HTTP/1.1 stub server for tests: a plain `tokio` `TcpListener`
//! on 127.0.0.1:0 that reads each request (headers to `\r\n\r\n`, then
//! `Content-Length` bytes of body), records it, and answers from a scripted
//! list of [`Reply`]s. A request past the script gets a 500 with the body
//! `unscripted`.
//!
//! The stub speaks raw HTTP so tests can control exactly what goes on the
//! wire: chunked transfer encoding with one write per chunk, a response that
//! stalls after its status line, a connection that hangs or closes without
//! answering, and arbitrary extra headers.
//!
//! ```no_run
//! # async fn demo() {
//! use mistral_test_support::{Reply, StubServer};
//! use serde_json::json;
//!
//! let stub = StubServer::start(vec![
//!     Reply::json(429, json!({})).with_header("retry-after", "0"),
//!     Reply::json(200, json!({"ok": true})),
//! ])
//! .await;
//! assert_eq!(stub.base_url().starts_with("http://127.0.0.1:"), true);
//! # }
//! ```

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// One recorded request.
#[derive(Clone, Debug)]
pub struct Recorded {
    /// The method (`GET`, `POST`, …).
    pub method: String,
    /// The request path, including the query string (`/v1/files?page=2`).
    pub path: String,
    /// The headers, names lowercased, in arrival order (duplicates kept).
    pub headers: Vec<(String, String)>,
    /// The raw body bytes.
    pub body_raw: Vec<u8>,
    /// The body parsed as JSON, when it is JSON.
    pub body: Option<serde_json::Value>,
}

impl Recorded {
    /// The value of the (lowercased) header `name`, first occurrence.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The body as lossy UTF-8 text.
    #[must_use]
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body_raw).into_owned()
    }
}

/// What the stub answers one request with.
///
/// Every constructor takes the HTTP status; [`Reply::with_header`] adds an
/// extra response header and [`Reply::with_delay`] makes the stub wait that
/// long (a `tokio` sleep, so paused test time applies) before answering.
#[derive(Clone, Debug)]
pub struct Reply {
    inner: Script,
}

#[derive(Clone, Debug)]
struct Script {
    delay: Duration,
    status: u16,
    headers: Vec<(String, String)>,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    /// A `Content-Length` body, then the connection closes.
    Raw(Vec<u8>),
    /// Chunked transfer encoding, one write per chunk, then the terminating
    /// chunk and close.
    Chunks(Vec<Vec<u8>>),
    /// Chunked transfer encoding: the status line, headers and chunks are
    /// written, but the terminating chunk never is; the connection stays
    /// open until the client disconnects.
    Stall(Vec<Vec<u8>>),
    /// The request is read and recorded, then never answered; the connection
    /// stays open until the client disconnects.
    Hang,
    /// The request is read and recorded, then the connection is closed
    /// without any response.
    Close,
}

impl Reply {
    /// A response with a JSON body (serialised compactly).
    #[must_use]
    pub fn json(status: u16, body: impl Into<serde_json::Value>) -> Self {
        Self::raw(status, body.into().to_string().into_bytes())
    }

    /// A response with raw bytes as body.
    #[must_use]
    pub fn bytes(status: u16, body: Vec<u8>) -> Self {
        Self::raw(status, body)
    }

    /// A chunked response: each chunk is written as one chunked-encoding
    /// frame, then the terminating chunk ends the response.
    #[must_use]
    pub fn chunks(status: u16, chunks: Vec<Vec<u8>>) -> Self {
        Self {
            inner: Script {
                delay: Duration::ZERO,
                status,
                headers: Vec::new(),
                kind: Kind::Chunks(chunks),
            },
        }
    }

    /// A chunked response that stalls: the status line, headers and chunks
    /// are written, then the connection stays open without the terminating
    /// chunk until the client disconnects.
    #[must_use]
    pub fn stall(status: u16, chunks: Vec<Vec<u8>>) -> Self {
        Self {
            inner: Script {
                delay: Duration::ZERO,
                status,
                headers: Vec::new(),
                kind: Kind::Stall(chunks),
            },
        }
    }

    /// A request that is read and recorded but never answered.
    #[must_use]
    pub fn hang() -> Self {
        Self {
            inner: Script {
                delay: Duration::ZERO,
                status: 0,
                headers: Vec::new(),
                kind: Kind::Hang,
            },
        }
    }

    /// A request that is read and recorded, then the connection is closed
    /// without any response.
    #[must_use]
    pub fn close() -> Self {
        Self {
            inner: Script {
                delay: Duration::ZERO,
                status: 0,
                headers: Vec::new(),
                kind: Kind::Close,
            },
        }
    }

    /// Adds an extra response header.
    #[must_use]
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.inner.headers.push((name.into(), value.into()));
        self
    }

    /// Makes the stub wait `delay` before answering.
    #[must_use]
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.inner.delay = delay;
        self
    }

    fn raw(status: u16, body: Vec<u8>) -> Self {
        Self {
            inner: Script {
                delay: Duration::ZERO,
                status,
                headers: Vec::new(),
                kind: Kind::Raw(body),
            },
        }
    }
}

/// The running stub: its address and the requests it has served so far.
#[derive(Clone)]
pub struct StubServer {
    addr: SocketAddr,
    requests: Arc<Mutex<Vec<Recorded>>>,
    max_concurrent: Arc<AtomicUsize>,
}

impl StubServer {
    /// Starts the stub on 127.0.0.1:0, answering request `i` (0-based) with
    /// `replies[i]`; requests past the script get a 500 with body
    /// `unscripted`. The accept loop is detached: it lives until the test
    /// process exits.
    ///
    /// # Panics
    ///
    /// Panics when binding or reading the listener's local address fails.
    pub async fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap_or_else(|e| {
            panic!("stub bind on 127.0.0.1:0 failed: {e}");
        });
        let addr = listener.local_addr().unwrap_or_else(|e| {
            panic!("stub local_addr failed: {e}");
        });
        let requests: Arc<Mutex<Vec<Recorded>>> = Arc::new(Mutex::new(Vec::new()));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_concurrent = Arc::new(AtomicUsize::new(0));
        // A 1 ms heartbeat timer: with paused test time, tokio auto-advances
        // the clock to the earliest pending timer whenever the runtime is
        // idle, so a long client timer (e.g. a 3600 s timeout) could win that
        // race and fire before this stub's own short delay timers are
        // registered. A timer at most 1 ms away always existing caps every
        // auto-advance at 1 ms, which keeps paused-time tests deterministic.
        tokio::spawn(async {
            loop {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });
        let shared = Arc::clone(&requests);
        let flight = Arc::clone(&in_flight);
        let max = Arc::clone(&max_concurrent);
        tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    return;
                };
                let replies = replies.clone();
                let requests = Arc::clone(&shared);
                let in_flight = Arc::clone(&flight);
                let max_concurrent = Arc::clone(&max);
                tokio::spawn(async move {
                    handle(socket, replies, requests, in_flight, max_concurrent).await;
                });
            }
        });
        StubServer {
            addr,
            requests,
            max_concurrent,
        }
    }

    /// The base URL of the stub, e.g. `http://127.0.0.1:12345`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The requests served so far, in order.
    #[must_use]
    pub fn requests(&self) -> Vec<Recorded> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The highest number of requests that were in flight at once (accepted
    /// but not yet answered).
    #[must_use]
    pub fn max_concurrent(&self) -> usize {
        self.max_concurrent.load(Ordering::SeqCst)
    }
}

/// Counts one in-flight request; released when the guard drops.
struct InFlight(Arc<AtomicUsize>);

impl InFlight {
    fn enter(in_flight: &Arc<AtomicUsize>, max_concurrent: &Arc<AtomicUsize>) -> Self {
        let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        max_concurrent.fetch_max(now, Ordering::SeqCst);
        InFlight(Arc::clone(in_flight))
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn handle(
    mut socket: TcpStream,
    replies: Vec<Reply>,
    requests: Arc<Mutex<Vec<Recorded>>>,
    in_flight: Arc<AtomicUsize>,
    max_concurrent: Arc<AtomicUsize>,
) {
    let guard = InFlight::enter(&in_flight, &max_concurrent);
    let Some(recorded) = read_request(&mut socket).await else {
        return;
    };
    let index = {
        let mut requests = requests.lock().unwrap_or_else(PoisonError::into_inner);
        let index = requests.len();
        requests.push(recorded);
        index
    };
    let reply = replies
        .get(index)
        .cloned()
        .unwrap_or_else(|| Reply::bytes(500, b"unscripted".to_vec()));
    let script = reply.inner;
    if !script.delay.is_zero() {
        tokio::time::sleep(script.delay).await;
    }
    match script.kind {
        Kind::Hang => {
            // Never answered: wait for the client to disconnect.
            wait_for_disconnect(&mut socket).await;
        }
        Kind::Close => {
            // Closed without answering; dropping the socket sends the FIN.
            drop(socket);
        }
        Kind::Raw(body) => {
            // Released before the response bytes are written, so a client
            // that can only proceed once it read the response never sees
            // this request still counted.
            drop(guard);
            let mut response = format!(
                "HTTP/1.1 {} {}\r\ncontent-length: {}\r\nconnection: close\r\n",
                script.status,
                reason_phrase(script.status),
                body.len()
            );
            for (name, value) in &script.headers {
                let _ = write!(response, "{name}: {value}\r\n");
            }
            response.push_str("\r\n");
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.write_all(&body).await;
            let _ = socket.shutdown().await;
        }
        Kind::Chunks(chunks) => {
            drop(guard);
            let mut head = format!(
                "HTTP/1.1 {} {}\r\ntransfer-encoding: chunked\r\nconnection: close\r\n",
                script.status,
                reason_phrase(script.status)
            );
            for (name, value) in &script.headers {
                let _ = write!(head, "{name}: {value}\r\n");
            }
            head.push_str("\r\n");
            let _ = socket.write_all(head.as_bytes()).await;
            for chunk in &chunks {
                let frame = format!("{:x}\r\n", chunk.len());
                let _ = socket.write_all(frame.as_bytes()).await;
                let _ = socket.write_all(chunk).await;
                let _ = socket.write_all(b"\r\n").await;
            }
            let _ = socket.write_all(b"0\r\n\r\n").await;
            let _ = socket.shutdown().await;
        }
        Kind::Stall(chunks) => {
            // The status line and chunks are written, but the response is
            // never completed: the request stays in flight until the client
            // disconnects.
            let mut head = format!(
                "HTTP/1.1 {} {}\r\ntransfer-encoding: chunked\r\n",
                script.status,
                reason_phrase(script.status)
            );
            for (name, value) in &script.headers {
                let _ = write!(head, "{name}: {value}\r\n");
            }
            head.push_str("\r\n");
            let _ = socket.write_all(head.as_bytes()).await;
            for chunk in &chunks {
                let frame = format!("{:x}\r\n", chunk.len());
                let _ = socket.write_all(frame.as_bytes()).await;
                let _ = socket.write_all(chunk).await;
                let _ = socket.write_all(b"\r\n").await;
            }
            let _ = socket.flush().await;
            wait_for_disconnect(&mut socket).await;
        }
    }
}

/// Reads one request: headers up to `\r\n\r\n`, then `Content-Length` bytes
/// of body. Returns `None` when the connection fails first.
async fn read_request(socket: &mut TcpStream) -> Option<Recorded> {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 8192];
    let head_end = loop {
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            break pos + 4;
        }
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    let mut content_length = 0_usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_lowercase();
            let value = value.trim().to_owned();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            headers.push((name, value));
        }
    }
    while buf.len() < head_end + content_length {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body_bytes = &buf[head_end..(head_end + content_length).min(buf.len())];
    let body_raw = body_bytes.to_vec();
    let body = serde_json::from_slice(&body_raw).ok();
    Some(Recorded {
        method,
        path,
        headers,
        body_raw,
        body,
    })
}

/// Reads until the peer disconnects (or the socket errors).
async fn wait_for_disconnect(socket: &mut TcpStream) {
    let mut chunk = [0_u8; 1024];
    loop {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        302 => "Found",
        400 => "Bad Request",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
