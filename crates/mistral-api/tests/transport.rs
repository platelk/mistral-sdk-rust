//! Transport tests against the stub server: retry timing under paused time,
//! admission permit lifetime, stream semantics, error mapping, and builder
//! validation. Deterministic: `start_paused` tokio time only, no real sleeps.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use mistral_api::{
    Admission, ApiKey, Client, Error, Idempotency, LocPart, MultipartSpec, RawRequest,
    RequestOptions, RetryPolicy, StreamOptions,
};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

/// A client for paused-time tests whose replies come back promptly: the
/// per-attempt timeout is far beyond every timer that must fire, so only the
/// intended timers (stub delays, backoff sleeps) drive the auto-advance.
fn slow_client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .timeout(Duration::from_hours(1))
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

/// A short stub delay: a timer well below any client timeout, so paused-time
/// auto-advance is driven by the stub before it reaches a client timer.
const TICK: Duration = Duration::from_millis(1);

/// A 1 ms repeating timer that caps every paused-clock auto-advance at 1 ms,
/// so the clock can never jump straight to a long client timer before the
/// stub's short timers are registered.
async fn heartbeat() {
    loop {
        tokio::time::sleep(TICK).await;
    }
}

/// Spawns the heartbeat for a paused-time test.
fn tick() -> tokio::task::JoinHandle<()> {
    tokio::spawn(heartbeat())
}

/// Waits (bounded) until the stub has recorded at least `n` requests: under
/// paused time the stub's reads are polled between clock advances, so a
/// request whose connection the client already dropped is recorded a few
/// ticks after the call returned.
async fn wait_for_requests(stub: &StubServer, n: usize) {
    for _ in 0..1000 {
        if stub.requests().len() >= n {
            return;
        }
        tokio::time::sleep(TICK).await;
    }
}

fn post(path: &str) -> RawRequest {
    RawRequest::post_json(path, json!({}))
}

// (a) Retry-After sleeps: an HTTP-date sleeps date - now, integer 120 sleeps
// the 30 s cap. Measured with the paused tokio clock.

#[tokio::test(start_paused = true)]
async fn http_date_retry_after_sleeps_date_minus_now() {
    // One fixed wall-clock instant on a whole second: the HTTP-date is built
    // from it and the client reads it as "now", so the wait is exactly 10 s
    // of paused time, independent of real time and machine load.
    fn fixed_now() -> jiff::Timestamp {
        jiff::Timestamp::from_second(1_800_000_000).unwrap()
    }
    let _hb = tick();
    let date = fixed_now() + jiff::SignedDuration::from_secs(10);
    let value = date.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let stub = StubServer::start(vec![
        Reply::json(429, json!({}))
            .with_header("retry-after", value)
            .with_delay(TICK),
        Reply::json(200, json!({})).with_delay(TICK),
    ])
    .await;
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .timeout(Duration::from_hours(1))
        .retry(RetryPolicy {
            max_retries: 1,
            backoff_base: Duration::ZERO,
        })
        .wall_clock(fixed_now)
        .build()
        .unwrap();
    let start = tokio::time::Instant::now();
    let resp = client
        .send(RawRequest::get("/v1/x"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let elapsed = start.elapsed();
    // With the wall clock pinned, `date - now` is exactly 10 s, so the wait
    // can never be shorter (the old 9 s bound absorbed real-clock drift).
    // Paused time also advances by the stub's 1 ms heartbeat while sockets
    // wait on real I/O, so the upper side stays the 30 s cap: it separates
    // "honoured the date" from "fell back to the cap".
    assert!(
        elapsed >= Duration::from_secs(10) && elapsed < Duration::from_secs(30),
        "HTTP-date Retry-After slept {elapsed:?}"
    );
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn integer_retry_after_120_sleeps_the_30s_cap() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::json(429, json!({}))
            .with_header("retry-after", "120")
            .with_delay(TICK),
        Reply::json(200, json!({})).with_delay(TICK),
    ])
    .await;
    let start = tokio::time::Instant::now();
    let resp = slow_client(&stub.base_url(), 1)
        .send(RawRequest::get("/v1/x"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let elapsed = start.elapsed();
    assert!(
        elapsed >= Duration::from_secs(30),
        "integer Retry-After 120 must sleep the 30 s cap, slept {elapsed:?}"
    );
    assert_eq!(stub.requests().len(), 2);
}

// (b) Without Retry-After, each backoff wait stays within [0, min(base *
// 2^(n-1), 8 s)]: two retries with a 4 s base never wait more than 4 + 8 s.

#[tokio::test(start_paused = true)]
async fn backoff_without_retry_after_stays_under_the_per_retry_caps() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})).with_delay(TICK),
        Reply::json(503, json!({})).with_delay(TICK),
        Reply::json(200, json!({})).with_delay(TICK),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .timeout(Duration::from_hours(1))
        .retry(RetryPolicy {
            max_retries: 2,
            backoff_base: Duration::from_secs(4),
        })
        .build()
        .unwrap();
    let start = tokio::time::Instant::now();
    let resp = c
        .send(RawRequest::get("/v1/x"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let elapsed = start.elapsed();
    assert!(
        elapsed <= Duration::from_secs(12) + Duration::from_millis(500),
        "waits over the caps (4 s + 8 s): {elapsed:?}"
    );
    assert_eq!(stub.requests().len(), 3);
}

// (c) One WARN per retried 429 naming every rate-limit header; the final 429
// is not logged.

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test(start_paused = true)]
async fn retried_429_logs_all_rate_limit_headers_once_and_the_final_429_not_at_all() {
    let _hb = tick();
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(capture.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let stub = StubServer::start(vec![
        Reply::json(429, json!({}))
            .with_header("retry-after", "0")
            .with_header("x-ratelimit-limit", "10")
            .with_header("x-ratelimit-remaining", "0")
            .with_header("ratelimit-reset", "30")
            .with_delay(TICK),
        Reply::json(429, json!({}))
            .with_header("retry-after", "0")
            .with_header("x-ratelimit-limit", "99")
            .with_delay(TICK),
    ])
    .await;
    let err = slow_client(&stub.base_url(), 1)
        .send(RawRequest::get("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { attempts: 2, .. }),
        "{err:?}"
    );
    let logs = String::from_utf8_lossy(
        &capture
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
    )
    .into_owned();
    let warn_lines = logs.lines().filter(|l| l.contains("WARN")).count();
    assert_eq!(
        warn_lines, 1,
        "exactly one WARN for the retried 429: {logs}"
    );
    for header in [
        "x-ratelimit-limit=10",
        "x-ratelimit-remaining=0",
        "ratelimit-reset=30",
    ] {
        assert!(logs.contains(header), "{header} missing from: {logs}");
    }
    assert!(
        !logs.contains("x-ratelimit-limit=99"),
        "the final 429 must not be logged: {logs}"
    );
}

// (d) The admission permit is dropped before the backoff sleep: a second
// admitted call completes while the first sleeps out its Retry-After.

#[tokio::test(start_paused = true)]
async fn admission_permit_is_not_held_during_the_backoff_sleep() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::json(429, json!({}))
            .with_header("retry-after", "60")
            .with_delay(TICK),
        Reply::json(200, json!({})).with_delay(TICK),
        Reply::json(200, json!({})).with_delay(TICK),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .timeout(Duration::from_hours(1))
        .retry(RetryPolicy {
            max_retries: 1,
            backoff_base: Duration::ZERO,
        })
        .admission(Admission::new(1, 1000).unwrap())
        .build()
        .unwrap();
    let admit = RequestOptions {
        admit: true,
        ..RequestOptions::default()
    };
    let first = {
        let c = c.clone();
        let admit = admit.clone();
        tokio::spawn(async move { c.send(RawRequest::get("/v1/a"), &admit).await })
    };
    // Let the first call take the permit, reach the stub and get its 429.
    for _ in 0..100 {
        if !stub.requests().is_empty() {
            break;
        }
        tokio::time::sleep(TICK).await;
    }
    assert_eq!(stub.requests().len(), 1);
    let start = tokio::time::Instant::now();
    let second = c.send(RawRequest::get("/v1/b"), &admit).await.unwrap();
    let second_elapsed = start.elapsed();
    assert_eq!(second.status, 200);
    assert!(
        second_elapsed < Duration::from_secs(5),
        "the second call waited out the 30 s backoff: {second_elapsed:?}"
    );
    let first = first.await.unwrap().unwrap();
    assert_eq!(first.status, 200);
    assert_eq!(stub.requests().len(), 3);
    assert_eq!(stub.max_concurrent(), 1, "one permit in flight at a time");
}

// (e) A stream failure after the 2xx status line is not retried and yields one
// Transport item. A tiny one-shot server answers 200 with a partial chunked
// body and closes without the terminating chunk.

#[tokio::test(start_paused = true)]
async fn stream_failure_after_2xx_yields_transport_and_is_not_retried() {
    let _hb = tick();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits2 = Arc::clone(&hits);
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 4096];
        let _ = socket.read(&mut buf).await;
        tokio::time::sleep(TICK).await;
        let _ = socket
            .write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n")
            .await;
        let _ = socket.shutdown().await;
        hits2.fetch_add(1, Ordering::SeqCst);
    });
    let base = format!("http://{addr}");
    let mut s = client(&base, 3)
        .stream(RawRequest::get("/v1/x"), &StreamOptions::default())
        .await
        .unwrap();
    assert_eq!(s.status(), 200);
    assert_eq!(&s.next().await.unwrap().unwrap()[..], b"hello");
    assert!(
        matches!(s.next().await, Some(Err(Error::Transport { .. }))),
        "one transport error item after the 2xx"
    );
    assert!(
        s.next().await.is_none(),
        "the stream ends after the failure"
    );
    for _ in 0..1000 {
        if hits.load(Ordering::SeqCst) >= 1 {
            break;
        }
        tokio::time::sleep(TICK).await;
    }
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "never retried after the status line"
    );
}

// (f) connect_timeout fires on a hanging server; Some(ZERO) disables the
// idle gap limit (nothing arrives even past the 60 s default).

#[tokio::test(start_paused = true)]
async fn stream_connect_timeout_fires_on_hang() {
    let _hb = tick();
    let stub = StubServer::start(vec![Reply::hang()]).await;
    let err = client(&stub.base_url(), 0)
        .stream(
            RawRequest::get("/v1/x"),
            &StreamOptions {
                connect_timeout: Some(Duration::from_secs(1)),
                ..StreamOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Timeout), "{err:?}");
    wait_for_requests(&stub, 1).await;
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn zero_idle_timeout_disables_the_idle_gap_limit() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::stall(200, vec![b"first".to_vec()]).with_delay(TICK),
    ])
    .await;
    let mut s = client(&stub.base_url(), 0)
        .stream(
            RawRequest::get("/v1/x"),
            &StreamOptions {
                idle_timeout: Some(Duration::ZERO),
                ..StreamOptions::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(&s.next().await.unwrap().unwrap()[..], b"first");
    // With the default 60 s idle timeout the stall would end the stream with
    // Err(Timeout) at 60 s; Some(ZERO) disables it, so nothing arrives even
    // past that.
    let item = tokio::time::timeout(Duration::from_secs(61), s.next()).await;
    assert!(item.is_err(), "the idle timeout fired despite Some(ZERO)");
    assert_eq!(stub.requests().len(), 1);
}

// A stream that stalls after the status line ends with one Timeout item.

#[tokio::test(start_paused = true)]
async fn stalled_after_status_ends_with_one_timeout_item() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::stall(200, vec![b"a".to_vec()]).with_delay(TICK),
    ])
    .await;
    let mut s = client(&stub.base_url(), 0)
        .stream(
            RawRequest::get("/v1/x"),
            &StreamOptions {
                idle_timeout: Some(Duration::from_secs(5)),
                ..StreamOptions::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(&s.next().await.unwrap().unwrap()[..], b"a");
    assert!(matches!(s.next().await, Some(Err(Error::Timeout))));
    assert!(s.next().await.is_none());
    assert_eq!(stub.requests().len(), 1);
}

// (g) Dropping a RawStream closes the connection: the stub's in-flight count
// drops, so a second stream never overlaps the first.

#[tokio::test(start_paused = true)]
async fn dropping_the_stream_closes_the_connection() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::stall(200, vec![b"a".to_vec()]).with_delay(TICK),
        Reply::stall(200, vec![b"b".to_vec()]).with_delay(TICK),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let opts = StreamOptions {
        idle_timeout: Some(Duration::ZERO),
        ..StreamOptions::default()
    };
    let mut s1 = c.stream(RawRequest::get("/v1/a"), &opts).await.unwrap();
    assert_eq!(&s1.next().await.unwrap().unwrap()[..], b"a");
    drop(s1);
    // Give the stub time to observe the disconnect.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut s2 = c.stream(RawRequest::get("/v1/b"), &opts).await.unwrap();
    assert_eq!(&s2.next().await.unwrap().unwrap()[..], b"b");
    assert_eq!(
        stub.max_concurrent(),
        1,
        "the first stream's connection was still open on drop"
    );
    assert_eq!(stub.requests().len(), 2);
}

// (h) 422 mapping: LocPart keys and indexes, a > 64 KiB 422 body is Api, a
// 2 KiB error body is truncated to 512 bytes, and exactly 64 KiB still parses.

#[tokio::test]
async fn validation_detail_parses_loc_keys_and_indexes() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{
            "loc": ["body", "model", 0],
            "msg": "field required",
            "type": "missing",
            "ctx": {"x": 1}
        }]}),
    )])
    .await;
    let err = client(&stub.base_url(), 0)
        .send(post("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    match err {
        Error::Validation { detail, body } => {
            assert_eq!(detail.len(), 1);
            assert_eq!(
                detail[0].loc,
                vec![
                    LocPart::Key("body".to_owned()),
                    LocPart::Key("model".to_owned()),
                    LocPart::Index(0)
                ]
            );
            assert_eq!(detail[0].msg, "field required");
            assert_eq!(detail[0].kind, "missing");
            assert_eq!(detail[0].extra.get("ctx"), Some(&json!({"x": 1})));
            assert!(body.contains("field required"), "{body}");
        }
        other => panic!("expected Validation, got {other:?}"),
    }
}

#[tokio::test]
async fn oversized_422_is_api_and_a_2kib_error_body_truncates_to_512() {
    let big = json!({"detail": [], "pad": "x".repeat(70_000)});
    let stub = StubServer::start(vec![Reply::json(422, big)]).await;
    let err = client(&stub.base_url(), 0)
        .send(post("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 422, .. }), "{err:?}");

    let stub = StubServer::start(vec![Reply::bytes(400, vec![b'e'; 2048])]).await;
    let err = client(&stub.base_url(), 0)
        .send(post("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    match err {
        Error::Api { status: 400, body } => assert_eq!(body.len(), 512, "{body:?}"),
        other => panic!("expected Api, got {other:?}"),
    }
}

#[tokio::test]
async fn a_422_body_of_exactly_64kib_still_parses() {
    let head = r#"{"detail":[{"loc":["body"],"msg":"m","type":"t"}],"pad":""#;
    let tail = r#""}"#;
    let pad = 65_536 - head.len() - tail.len();
    let body = format!("{head}{}{tail}", "x".repeat(pad));
    assert_eq!(body.len(), 65_536);
    let stub = StubServer::start(vec![Reply::bytes(422, body.into_bytes())]).await;
    let err = client(&stub.base_url(), 0)
        .send(post("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Validation { .. }), "{err:?}");
}

// (i) Builder defaults and validation.

#[tokio::test(start_paused = true)]
async fn default_timeout_is_30s_and_default_retries_are_3() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::hang(),
        Reply::hang(),
        Reply::hang(),
        Reply::hang(),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .build()
        .unwrap();
    let start = tokio::time::Instant::now();
    let err = c
        .send(RawRequest::get("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Timeout), "{err:?}");
    let elapsed = start.elapsed();
    wait_for_requests(&stub, 4).await;
    assert_eq!(stub.requests().len(), 4, "1 attempt + 3 retries");
    assert!(
        elapsed >= Duration::from_mins(2),
        "30 s per attempt: {elapsed:?}"
    );
}

#[tokio::test]
async fn default_max_body_bytes_is_64_mib() {
    let stub = StubServer::start(vec![Reply::bytes(200, vec![b'x'; 64 * 1024 * 1024 + 1])]).await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .build()
        .unwrap();
    let err = c
        .send(RawRequest::get("/v1/x"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::BodyTooLarge { limit: 67_108_864 }),
        "{err:?}"
    );
}

#[test]
fn builder_rejects_zero_timeout_and_11_retries_and_accepts_loopback_http() {
    let base = |b: &Client| b.base_url().to_owned();
    assert!(matches!(
        Client::builder(ApiKey::new("k".to_owned()))
            .timeout(Duration::ZERO)
            .build(),
        Err(Error::InvalidConfig { field: "timeout" })
    ));
    assert!(matches!(
        Client::builder(ApiKey::new("k".to_owned()))
            .retry(RetryPolicy {
                max_retries: 11,
                backoff_base: Duration::from_millis(1),
            })
            .build(),
        Err(Error::InvalidConfig {
            field: "max_retries"
        })
    ));
    assert!(matches!(
        Client::builder(ApiKey::new("k".to_owned()))
            .base_url("http://example.com")
            .build(),
        Err(Error::InvalidConfig { field: "base_url" })
    ));
    // Loopback http needs no opt-in.
    for host in [
        "http://127.0.0.1:9999",
        "http://localhost:9999",
        "http://[::1]:9999",
    ] {
        let c = Client::builder(ApiKey::new("k".to_owned()))
            .base_url(host)
            .build()
            .unwrap();
        assert_eq!(base(&c), host);
    }
    // One trailing slash is trimmed.
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url("http://127.0.0.1:9999/")
        .build()
        .unwrap();
    assert_eq!(c.base_url(), "http://127.0.0.1:9999");
}

#[tokio::test]
async fn per_call_options_are_validated_before_any_io() {
    let stub = StubServer::start(vec![]).await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .build()
        .unwrap();
    let err = c
        .send(
            RawRequest::get("/v1/x"),
            &RequestOptions {
                timeout: Some(Duration::ZERO),
                ..RequestOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "timeout" }),
        "{err:?}"
    );
    let err = c
        .send(
            RawRequest::get("/v1/x"),
            &RequestOptions {
                max_retries: Some(11),
                ..RequestOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::InvalidConfig {
                field: "max_retries"
            }
        ),
        "{err:?}"
    );
    let err = c
        .stream(
            RawRequest::get("/v1/x"),
            &StreamOptions {
                max_retries: Some(11),
                ..StreamOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::InvalidConfig {
                field: "max_retries"
            }
        ),
        "{err:?}"
    );
    assert!(stub.requests().is_empty(), "no I/O for invalid options");
}

// (j) RequestOptions overrides take effect per call.

#[tokio::test(start_paused = true)]
async fn request_options_override_the_client_values_per_call() {
    let _hb = tick();
    let stub = StubServer::start(vec![
        Reply::hang(),
        Reply::json(200, json!({})).with_delay(TICK),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .build()
        .unwrap();
    let start = tokio::time::Instant::now();
    let resp = c
        .send(
            RawRequest::get("/v1/x"),
            &RequestOptions {
                timeout: Some(Duration::from_secs(1)),
                max_retries: Some(1),
                ..RequestOptions::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let elapsed = start.elapsed();
    assert!(
        elapsed >= Duration::from_secs(1) && elapsed < Duration::from_secs(30),
        "the 1 s per-call timeout applied, not the 30 s default: {elapsed:?}"
    );
    assert_eq!(stub.requests().len(), 2, "the per-call max_retries applied");

    // A lower per-call max_retries wins too: 0 retries on a 503.
    let stub = StubServer::start(vec![Reply::json(503, json!({}))]).await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .build()
        .unwrap();
    let err = c
        .send(
            RawRequest::get("/v1/x"),
            &RequestOptions {
                max_retries: Some(0),
                ..RequestOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 503, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

// (k) A multipart body is rebuilt identically on a 429 retry.

#[tokio::test]
async fn multipart_body_is_rebuilt_identically_on_retry() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(200, json!({"id": "f1"})),
    ])
    .await;
    let spec = MultipartSpec {
        fields: vec![("purpose".to_owned(), "ocr".to_owned())],
        file_field: "file".to_owned(),
        file_name: "a.bin".to_owned(),
        bytes: bytes::Bytes::from_static(&[0, 159, 146, 150]),
        mime: Some("application/octet-stream".to_owned()),
    };
    client(&stub.base_url(), 3)
        .send(
            RawRequest::post_multipart("/v1/files", spec),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(
        reqs[0].body_raw, reqs[1].body_raw,
        "both attempts sent the identical multipart body"
    );
    assert!(reqs[0].body_raw.windows(4).any(|w| w == [0, 159, 146, 150]));
    assert_eq!(
        reqs[0].header("content-type"),
        reqs[1].header("content-type")
    );
}

// Extra guards: an invalid multipart mime and reserved headers are refused
// before any I/O; unsafe requests that time out are ambiguous.

#[tokio::test]
async fn invalid_mime_and_reserved_headers_are_refused_before_io() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url(), 0);
    let mut spec = MultipartSpec {
        fields: vec![],
        file_field: "file".to_owned(),
        file_name: "a.bin".to_owned(),
        bytes: bytes::Bytes::from_static(b"x"),
        mime: Some("not a mime".to_owned()),
    };
    let err = c
        .send(
            RawRequest::post_multipart("/v1/files", spec.clone()),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "mime" }),
        "{err:?}"
    );
    spec.mime = None;
    for (name, value) in [
        ("Host", "evil.example"),
        ("content-length", "0"),
        ("User-Agent", "spoof"),
        ("content-type", "text/plain"),
    ] {
        let err = c
            .send(
                RawRequest::get("/v1/x").header(name, value),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "headers" }),
            "{name}: {err:?}"
        );
    }
    // A header value with a control byte is invalid header bytes.
    let err = c
        .send(
            RawRequest::get("/v1/x").header("x-trace", "bad\nvalue"),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "headers" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty(), "no I/O for invalid requests");
}

#[tokio::test(start_paused = true)]
async fn unsafe_request_that_times_out_is_ambiguous() {
    let _hb = tick();
    let stub = StubServer::start(vec![Reply::hang()]).await;
    let err = client(&stub.base_url(), 3)
        .send(
            RawRequest::delete("/v1/files/f"),
            &RequestOptions {
                timeout: Some(Duration::from_secs(1)),
                ..RequestOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert!(!err.is_transient());
    wait_for_requests(&stub, 1).await;
    assert_eq!(stub.requests().len(), 1, "never retried");
}

#[test]
fn idempotency_classes_are_set_by_the_constructors() {
    assert_eq!(RawRequest::get("/a").idempotency, Idempotency::Safe);
    assert_eq!(
        RawRequest::post_json("/a", json!({})).idempotency,
        Idempotency::Safe
    );
    assert_eq!(RawRequest::delete("/a").idempotency, Idempotency::Unsafe);
    let spec = MultipartSpec {
        fields: vec![],
        file_field: "file".to_owned(),
        file_name: "a".to_owned(),
        bytes: bytes::Bytes::new(),
        mime: None,
    };
    assert_eq!(
        RawRequest::post_multipart("/a", spec).idempotency,
        Idempotency::Unsafe
    );
}
