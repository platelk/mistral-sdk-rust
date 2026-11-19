//! Tests for the stub server itself, speaking raw HTTP over a `TcpStream`
//! (the stub crate has no HTTP client dependency).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_test_support::{Reply, StubServer};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Sends one raw HTTP request to the stub and returns the raw response
/// bytes (status line, headers and body), reading until EOF.
async fn raw_request(base: &str, request: &[u8]) -> Vec<u8> {
    let addr = base.strip_prefix("http://").unwrap_or(base);
    let mut socket = TcpStream::connect(addr).await.unwrap();
    socket.write_all(request).await.unwrap();
    socket.shutdown().await.unwrap();
    let mut response = Vec::new();
    socket.read_to_end(&mut response).await.unwrap();
    response
}

/// A minimal GET request with no body.
fn get(path: &str) -> Vec<u8> {
    format!("GET {path} HTTP/1.1\r\nhost: stub\r\nconnection: close\r\n\r\n").into_bytes()
}

/// A POST request with a body and an explicit content-length.
fn post(path: &str, body: &[u8]) -> Vec<u8> {
    format!(
        "POST {path} HTTP/1.1\r\nhost: stub\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes()
    .into_iter()
    .chain(body.iter().copied())
    .collect()
}

/// The body of a raw response: everything after the `\r\n\r\n`.
fn response_body(response: &[u8]) -> &[u8] {
    let pos = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response has a header terminator");
    &response[pos + 4..]
}

/// The status code of a raw response.
fn response_status(response: &[u8]) -> u16 {
    let line = String::from_utf8_lossy(&response[..response.len().min(64)]);
    let code = line.split_whitespace().nth(1).expect("status code");
    code.parse().expect("numeric status code")
}

#[tokio::test]
async fn records_method_path_headers_and_json_body() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    raw_request(&stub.base_url(), &post("/v1/echo?a=1", br#"{"a":1}"#)).await;
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/echo?a=1");
    assert_eq!(reqs[0].header("content-length"), Some("7"));
    assert_eq!(reqs[0].body, Some(json!({"a": 1})));
    assert_eq!(reqs[0].body_raw, br#"{"a":1}"#.to_vec());
    assert_eq!(reqs[0].body_text(), r#"{"a":1}"#);
}

#[tokio::test]
async fn records_binary_bodies_verbatim() {
    let stub = StubServer::start(vec![Reply::bytes(200, vec![0, 159, 146, 150])]).await;
    let body: Vec<u8> = (0..=255_u8).collect();
    raw_request(&stub.base_url(), &post("/v1/files", &body)).await;
    let req = &stub.requests()[0];
    assert_eq!(req.body_raw, body, "binary body kept byte for byte");
    assert_eq!(req.body, None, "binary is not JSON");
    assert_eq!(req.body_text(), String::from_utf8_lossy(&body).into_owned());
}

#[tokio::test]
async fn unscripted_requests_get_a_500_with_body_unscripted() {
    let stub = StubServer::start(vec![]).await;
    let response = raw_request(&stub.base_url(), &get("/v1/models")).await;
    assert_eq!(response_status(&response), 500);
    assert_eq!(response_body(&response), b"unscripted");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn max_concurrent_counts_overlapping_delayed_replies() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})).with_delay(Duration::from_secs(1)),
        Reply::json(200, json!({})).with_delay(Duration::from_secs(1)),
    ])
    .await;
    let base = stub.base_url();
    let req_a = get("/a");
    let req_b = get("/b");
    let (a, b) = tokio::join!(raw_request(&base, &req_a), raw_request(&base, &req_b));
    assert_eq!(response_status(&a), 200);
    assert_eq!(response_status(&b), 200);
    assert_eq!(stub.max_concurrent(), 2, "both requests were in flight");
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn json_reply_answers_status_headers_and_body() {
    let stub = StubServer::start(vec![
        Reply::json(201, json!({"id": "f1"})).with_header("x-trace", "t1"),
    ])
    .await;
    let response = raw_request(&stub.base_url(), &get("/v1/files")).await;
    assert_eq!(response_status(&response), 201);
    let head = String::from_utf8_lossy(&response[..response.len().min(256)]).into_owned();
    assert!(head.contains("x-trace: t1"), "{head}");
    assert!(head.contains("content-length:"), "{head}");
    assert_eq!(response_body(&response), br#"{"id":"f1"}"#);
}

#[tokio::test]
async fn bytes_reply_answers_raw_bytes() {
    let stub = StubServer::start(vec![Reply::bytes(200, vec![0, 159, 146, 150])]).await;
    let response = raw_request(&stub.base_url(), &get("/v1/x")).await;
    assert_eq!(response_status(&response), 200);
    assert_eq!(response_body(&response), &[0, 159, 146, 150]);
}

#[tokio::test]
async fn chunks_reply_uses_chunked_encoding_one_frame_per_chunk() {
    let stub = StubServer::start(vec![Reply::chunks(
        200,
        vec![b"data: 1\n".to_vec(), b"\ndata: 2\n\n".to_vec()],
    )])
    .await;
    let response = raw_request(&stub.base_url(), &get("/v1/s")).await;
    assert_eq!(response_status(&response), 200);
    let head = String::from_utf8_lossy(&response).into_owned();
    assert!(head.contains("transfer-encoding: chunked"), "{head}");
    // Two frames of 8 and 9 bytes, then the terminating zero frame.
    assert!(head.contains("8\r\ndata: 1\n\r\n"), "{head}");
    assert!(head.contains("a\r\n\ndata: 2\n\n\r\n"), "{head}");
    assert!(head.contains("0\r\n\r\n"), "{head}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn stall_reply_writes_chunks_then_stalls() {
    let stub = StubServer::start(vec![Reply::stall(200, vec![b"first".to_vec()])]).await;
    let addr = stub.base_url();
    let addr = addr.strip_prefix("http://").unwrap_or(&addr).to_owned();
    let mut socket = TcpStream::connect(&addr).await.unwrap();
    socket.write_all(&get("/v1/x")).await.unwrap();
    let mut buf = Vec::new();
    // The first chunk arrives, then nothing more within 5 s of paused time.
    let read = tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut buf)).await;
    assert!(read.is_err(), "the stalled connection never ends by itself");
    let text = String::from_utf8_lossy(&buf).into_owned();
    assert!(text.contains("5\r\nfirst\r\n"), "{text}");
    assert!(!text.contains("0\r\n\r\n"), "no terminating chunk: {text}");
}

#[tokio::test(start_paused = true)]
async fn hang_reply_never_answers() {
    let stub = StubServer::start(vec![Reply::hang()]).await;
    let addr = stub.base_url();
    let addr = addr.strip_prefix("http://").unwrap_or(&addr).to_owned();
    let mut socket = TcpStream::connect(&addr).await.unwrap();
    socket.write_all(&get("/v1/x")).await.unwrap();
    let mut buf = [0_u8; 64];
    let read = tokio::time::timeout(Duration::from_secs(5), socket.read(&mut buf)).await;
    assert!(read.is_err(), "no response within 5 s of paused time");
    // The request was still read and recorded.
    assert_eq!(stub.requests().len(), 1);
    assert_eq!(stub.requests()[0].path, "/v1/x");
}

#[tokio::test]
async fn close_reply_closes_without_answering() {
    let stub = StubServer::start(vec![Reply::close()]).await;
    let response = raw_request(&stub.base_url(), &get("/v1/x")).await;
    assert!(response.is_empty(), "no bytes at all: {response:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn with_delay_waits_before_answering() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})).with_delay(Duration::from_secs(3)),
    ])
    .await;
    let start = tokio::time::Instant::now();
    let response = raw_request(&stub.base_url(), &get("/v1/x")).await;
    assert_eq!(response_status(&response), 200);
    assert!(
        start.elapsed() >= Duration::from_secs(3),
        "answered after {}s, expected at least 3s",
        start.elapsed().as_secs()
    );
}
