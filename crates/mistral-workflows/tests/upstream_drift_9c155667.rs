//! Acceptance tests for the routes added for the client-python
//! `9c155667` upstream sync (PR #664) against a stub server: trigger
//! activate/deactivate and the run-history SSE stream.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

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

use futures_util::StreamExt;
use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::Workflows;
use mistral_workflows::runs_events::StreamRunHistory;
use serde_json::json;

fn workflows(base: &str) -> Workflows {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    Workflows::new(client)
}

#[tokio::test]
async fn trigger_activate_deactivate_send_empty_body_posts() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"id": "t1", "title": "T", "state": "active"})),
        Reply::json(200, json!({"id": "t1", "title": "T", "state": "inactive"})),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    let activated = wf.activate_trigger("t1", &opts).await.unwrap();
    assert_eq!(activated.id.as_deref(), Some("t1"));
    let deactivated = wf.deactivate_trigger("t1", &opts).await.unwrap();
    assert_eq!(deactivated.id.as_deref(), Some("t1"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/triggers/t1/activate");
    assert!(reqs[0].body_raw.is_empty());
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/triggers/t1/deactivate");
    assert!(reqs[1].body_raw.is_empty());
}

#[tokio::test]
async fn stream_run_history_decodes_sse_frames_until_done() {
    let frames = vec![
        b"data: {\"event\":{\"type\":\"x\"},\"id\":\"7\",\"retry\":1000,\"data\":{\"a\":1}}\n\n"
            .to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let query = StreamRunHistory {
        decode_payloads: Some(true),
        last_event_id_query_parameter: Nullable::Value("5".to_owned()),
        last_event_id: Nullable::Value("6".to_owned()),
    };

    let mut stream = wf
        .stream_run_history("run1", &query, &StreamOptions::default())
        .await
        .unwrap();
    let frame = stream.next().await.unwrap().unwrap();
    assert_eq!(frame.id.as_deref(), Some("7"));
    assert_eq!(frame.retry, Some(1000));
    assert_eq!(frame.data, Some(json!({"a": 1})));
    assert!(stream.next().await.is_none());

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert!(
        reqs[0]
            .path
            .starts_with("/v1/workflows/runs/run1/history/stream?")
    );
    assert!(reqs[0].path.contains("decode_payloads=true"));
    assert!(reqs[0].path.contains("last_event_id=5"));
    assert_eq!(reqs[0].header("last-event-id"), Some("6"));
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
}
