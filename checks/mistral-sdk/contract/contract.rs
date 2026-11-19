//! Lead-written acceptance test for unit `contract` (plan mistral-sdk).
//! Copied into crates/mistral-api/tests/contract.rs by
//! checks/mistral-sdk/contract.sh. Deterministic: Retry-After 0 and a zero
//! backoff base, so no test sleeps.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::{ApiKey, Client, Error, Idempotency, RawRequest, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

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

#[test]
fn api_key_debug_is_redacted() {
    assert_eq!(
        format!("{:?}", ApiKey::new("secret".to_owned())),
        "ApiKey(***)"
    );
}

#[test]
fn base_url_must_be_http_or_https() {
    let err = Client::builder(ApiKey::new("k".to_owned()))
        .base_url("ftp://example.com")
        .build()
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "base_url" }),
        "{err:?}"
    );
}

#[test]
fn plain_http_to_a_remote_host_needs_opt_in() {
    let err = Client::builder(ApiKey::new("k".to_owned()))
        .base_url("http://example.com")
        .build()
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "base_url" }),
        "{err:?}"
    );
    assert!(
        Client::builder(ApiKey::new("k".to_owned()))
            .base_url("http://example.com")
            .allow_insecure_http(true)
            .build()
            .is_ok()
    );
}

#[tokio::test]
async fn retries_429_honouring_retry_after_then_succeeds() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({"message": "slow down"})).with_header("retry-after", "0"),
        Reply::json(200, json!({"ok": true})),
    ])
    .await;
    let resp = client(&stub.base_url(), 3)
        .send(
            RawRequest::post_json("/v1/echo", json!({"a": 1})),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(body, json!({"ok": true}));
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/echo");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
    assert_eq!(reqs[1].body, Some(json!({"a": 1})));
}

#[tokio::test]
async fn exhausted_429_is_rate_limited_with_its_retry_after() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(429, json!({})).with_header("retry-after", "0"),
    ])
    .await;
    let err = client(&stub.base_url(), 2)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    match err {
        Error::RateLimited {
            attempts,
            retry_after,
        } => {
            assert_eq!(attempts, 3);
            assert_eq!(retry_after, Some(Duration::ZERO));
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn status_422_with_detail_is_validation_other_4xx_is_api() {
    let stub = StubServer::start(vec![
        Reply::json(
            422,
            json!({"detail": [{"loc": ["body", "model"], "msg": "field required", "type": "missing"}]}),
        ),
        Reply::json(400, json!({"message": "bad"})),
    ])
    .await;
    let c = client(&stub.base_url(), 3);
    let err = c
        .send(
            RawRequest::post_json("/v1/x", json!({})),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    match err {
        Error::Validation { detail, .. } => assert_eq!(detail.len(), 1),
        other => panic!("expected Validation, got {other:?}"),
    }
    let err = c
        .send(
            RawRequest::post_json("/v1/x", json!({})),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 400, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 2, "4xx is never retried");
}

#[tokio::test]
async fn safe_requests_retry_5xx() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, json!({"ok": true})),
    ])
    .await;
    let resp = client(&stub.base_url(), 3)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn unsafe_requests_do_not_retry_5xx_and_report_ambiguous() {
    let stub = StubServer::start(vec![
        Reply::json(500, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let req = RawRequest::post_json("/v1/files", json!({})).idempotency(Idempotency::Unsafe);
    let err = client(&stub.base_url(), 3)
        .send(req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert!(!err.is_transient());
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn paths_cannot_leave_the_configured_origin() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url(), 0);
    for path in [
        "//evil.example/x",
        "https://evil.example/x",
        "v1/no-leading-slash",
    ] {
        let err = c
            .send(RawRequest::get(path), &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "path" }),
            "{path}: {err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[test]
fn admission_rejects_zero_limits() {
    assert!(mistral_api::Admission::new(0, 1).is_err());
    assert!(mistral_api::Admission::new(1, 0).is_err());
    assert!(mistral_api::Admission::new(4, 10).is_ok());
}
