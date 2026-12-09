//! Acceptance tests for realtime client sessions (`POST
//! /v1/client/sessions`) against a stub server.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::realtime_sessions::CreateSessionRequest;
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Map, json};

fn client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

#[tokio::test]
async fn create_session_sends_the_right_wire_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        201,
        json!({
            "purpose": "realtime",
            "expires_at": "2026-12-10T00:00:00Z",
            "client_secret": {"value": "sk-rt", "expires_at": "2026-12-10T00:00:00Z"},
            "object": "client.session",
            "weird": 3
        }),
    )])
    .await;
    let c = client(&stub.base_url());
    let opts = RequestOptions::default();

    let mut req = CreateSessionRequest::new("mistral-large-latest");
    req.ttl_seconds = Nullable::Value(3600);
    req.metadata = Nullable::Value(Map::from_iter([("k".to_owned(), json!("v"))]));
    req.extra.insert("future".to_owned(), json!(true));
    let session = c.realtime_sessions().create(&req, &opts).await.unwrap();
    assert_eq!(session.purpose.as_deref(), Some("realtime"));
    assert_eq!(
        session.expires_at,
        Nullable::Value("2026-12-10T00:00:00Z".to_owned())
    );
    assert_eq!(session.object.as_deref(), Some("client.session"));
    let secret = session.client_secret.unwrap();
    assert_eq!(secret.value.as_deref(), Some("sk-rt"));
    assert_eq!(session.extra.get("weird"), Some(&json!(3)));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/client/sessions");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["purpose"], json!("realtime"));
    assert_eq!(body["ttl_seconds"], json!(3600));
    assert_eq!(body["metadata"], json!({"k": "v"}));
    assert_eq!(body["future"], json!(true));

    // extra key naming a typed field is rejected before any request
    let stub2 = StubServer::start(Vec::new()).await;
    let client2 = client(&stub2.base_url());
    let mut bad = CreateSessionRequest::new("m");
    bad.extra.insert("model".to_owned(), json!("x"));
    let err = client2
        .realtime_sessions()
        .create(&bad, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));
    assert!(stub2.requests().is_empty());
}
