//! Contract tests for W3C `traceparent` injection (W2-5) against a stub
//! server: default mode injects on workflow execute paths (header + JSON
//! body field), a caller-set header always wins, `All` injects everywhere
//! and `Off` never injects.
//!
//! Deterministic: zero backoff base, no sleeps, loopback stub only.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::{
    ApiKey, Client, RawRequest, RequestOptions, RetryPolicy, Traceparent, TraceparentMode,
};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

fn client(base: &str, mode: TraceparentMode) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .traceparent_mode(mode)
        .build()
        .unwrap()
}

#[tokio::test]
async fn execute_only_injects_header_and_body_on_execute_paths() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let req = RawRequest::post_json("/v1/workflows/my-wf/execute", json!({"input": {"x": 1}}));
    client(&stub.base_url(), TraceparentMode::ExecuteOnly)
        .send(req, &RequestOptions::default())
        .await
        .unwrap();
    let recorded = &stub.requests()[0];
    let header = recorded.header("traceparent").expect("traceparent header");
    let parsed = Traceparent::parse(header).expect("valid traceparent");
    assert!(parsed.is_sampled());
    // The same value is injected into the JSON body field.
    let body: serde_json::Value = serde_json::from_str(&recorded.body_text()).unwrap();
    assert_eq!(body["traceparent"].as_str(), Some(header));
    assert_eq!(body["input"]["x"], 1);
}

#[tokio::test]
async fn execute_only_leaves_other_paths_alone() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let req = RawRequest::post_json(
        "/v1/chat/completions",
        json!({"model": "m", "messages": []}),
    );
    client(&stub.base_url(), TraceparentMode::ExecuteOnly)
        .send(req, &RequestOptions::default())
        .await
        .unwrap();
    let recorded = &stub.requests()[0];
    assert!(recorded.header("traceparent").is_none());
    let body: serde_json::Value = serde_json::from_str(&recorded.body_text()).unwrap();
    assert!(body.get("traceparent").is_none());
}

#[tokio::test]
async fn caller_traceparent_header_wins_and_is_propagated_to_the_body() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let caller = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let mut req = RawRequest::post_json("/v1/workflows/my-wf/execute", json!({"input": {}}));
    req.headers
        .push(("traceparent".to_owned(), caller.to_owned()));
    client(&stub.base_url(), TraceparentMode::ExecuteOnly)
        .send(req, &RequestOptions::default())
        .await
        .unwrap();
    let recorded = &stub.requests()[0];
    assert_eq!(recorded.header("traceparent"), Some(caller));
    let body: serde_json::Value = serde_json::from_str(&recorded.body_text()).unwrap();
    assert_eq!(body["traceparent"].as_str(), Some(caller));
}

#[tokio::test]
async fn body_traceparent_wins_over_generated_one() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let body_tp = "00-11111111111111111111111111111111-2222222222222222-01";
    let req = RawRequest::post_json(
        "/v1/workflows/my-wf/execute",
        json!({"traceparent": body_tp}),
    );
    client(&stub.base_url(), TraceparentMode::ExecuteOnly)
        .send(req, &RequestOptions::default())
        .await
        .unwrap();
    let recorded = &stub.requests()[0];
    // The body value is authoritative: the header carries it too.
    assert_eq!(recorded.header("traceparent"), Some(body_tp));
    let body: serde_json::Value = serde_json::from_str(&recorded.body_text()).unwrap();
    assert_eq!(body["traceparent"].as_str(), Some(body_tp));
}

#[tokio::test]
async fn all_mode_injects_on_every_request() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"models": []}))]).await;
    client(&stub.base_url(), TraceparentMode::All)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap();
    let requests = stub.requests();
    let header = requests[0].header("traceparent").expect("header");
    assert!(Traceparent::parse(header).is_some());
}

#[tokio::test]
async fn off_mode_never_injects() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let req = RawRequest::post_json("/v1/workflows/my-wf/execute", json!({"input": {}}));
    client(&stub.base_url(), TraceparentMode::Off)
        .send(req, &RequestOptions::default())
        .await
        .unwrap();
    let recorded = &stub.requests()[0];
    assert!(recorded.header("traceparent").is_none());
    let body: serde_json::Value = serde_json::from_str(&recorded.body_text()).unwrap();
    assert!(body.get("traceparent").is_none());
}

#[tokio::test]
async fn default_mode_is_execute_only() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"ok": true})),
        Reply::json(200, json!({"models": []})),
    ])
    .await;
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    client
        .send(
            RawRequest::post_json("/v1/workflows/w/execute", json!({})),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    client
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap();
    let requests = stub.requests();
    assert!(requests[0].header("traceparent").is_some());
    assert!(requests[1].header("traceparent").is_none());
}
