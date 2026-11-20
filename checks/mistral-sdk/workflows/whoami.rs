//! Lead-written acceptance test for unit `workflows` (plan mistral-sdk):
//! whoami parsing and fetching through `mistral_api::Client` against a stub.
//! Copied into crates/mistral-workflows/tests/whoami.rs by
//! checks/mistral-sdk/workflows.sh. Deterministic: zero backoff base.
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

use mistral_api::{ApiKey, Client, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::whoami::{WhoamiError, WorkerInfo, fetch_worker_info, parse_worker_info};
use serde_json::json;

fn client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("sk-w".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

#[test]
fn parse_reads_the_three_fields_and_ignores_unknown_ones() {
    let info = parse_worker_info(
        br#"{"scheduler_url":"wf.example:443","namespace":"ns","tls":true,"extra":1}"#,
    )
    .unwrap();
    assert_eq!(
        info,
        WorkerInfo {
            scheduler_url: "wf.example:443".to_owned(),
            namespace: "ns".to_owned(),
            tls: true,
        }
    );
}

#[test]
fn parse_rejects_missing_fields_and_non_json() {
    let err = parse_worker_info(br#"{"scheduler_url":"x","namespace":"ns"}"#).unwrap_err();
    assert!(matches!(err, WhoamiError::Parse(_)), "{err:?}");
    assert!(err.to_string().starts_with("whoami parse error: "));
    let err = parse_worker_info(b"nope").unwrap_err();
    assert!(matches!(err, WhoamiError::Parse(_)), "{err:?}");
}

#[tokio::test]
async fn fetch_gets_whoami_with_bearer_auth() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"scheduler_url": "10.0.0.9:8443", "namespace": "ns", "tls": false}),
    )])
    .await;
    let info = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap();
    assert_eq!(info.scheduler_url, "10.0.0.9:8443");
    assert_eq!(info.namespace, "ns");
    assert!(!info.tls);
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/workflows/workers/whoami");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer sk-w"));
}

#[tokio::test]
async fn fetch_retries_a_5xx_through_the_client() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({"detail": "busy"})),
        Reply::json(
            200,
            json!({"scheduler_url": "s:443", "namespace": "ns", "tls": true}),
        ),
    ])
    .await;
    let info = fetch_worker_info(&client(&stub.base_url(), 2))
        .await
        .unwrap();
    assert!(info.tls);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn fetch_maps_an_error_status_to_status() {
    let stub = StubServer::start(vec![Reply::json(401, json!({"detail": "bad key"}))]).await;
    let err = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap_err();
    match &err {
        WhoamiError::Status { status, body } => {
            assert_eq!(*status, 401);
            assert!(body.contains("bad key"), "{body}");
        }
        other => panic!("expected Status, got {other:?}"),
    }
    assert!(err.to_string().starts_with("whoami HTTP status 401: "));
}

#[tokio::test]
async fn fetch_maps_a_bad_body_to_parse() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"namespace": "ns"}))]).await;
    let err = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap_err();
    assert!(matches!(err, WhoamiError::Parse(_)), "{err:?}");
}

#[tokio::test]
async fn fetch_maps_a_dropped_connection_to_transport() {
    let stub = StubServer::start(vec![Reply::close()]).await;
    let err = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap_err();
    assert!(matches!(err, WhoamiError::Transport(_)), "{err:?}");
    assert!(err.to_string().starts_with("whoami transport error: "));
}
