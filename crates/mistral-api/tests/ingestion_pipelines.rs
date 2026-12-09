//! Acceptance tests for RAG ingestion pipeline configurations
//! (`/v1/rag/ingestion_pipeline_configurations*`) against a stub server.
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

use mistral_api::ingestion_pipelines::{RegisterPipelineRequest, UpdateRunInfoRequest};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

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
async fn list_register_and_update_run_info_send_the_right_wire() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!([
            {"id": "p1", "author_id": "u1", "name": "default", "created_at": "2026-01-01T00:00:00Z", "modified_at": null, "last_run_time": null, "last_run_chunks_count": 0, "total_chunks_count": 42, "pipeline_composition": {"ingest": "ip1"}, "weird": 5}
        ])),
        Reply::json(200, json!({"id": "p1", "name": "default", "pipeline_composition": {"ingest": "ip1"}})),
        Reply::json(200, json!({"id": "p1", "last_run_time": "2026-12-09T19:00:00Z", "last_run_chunks_count": 7})),
    ])
    .await;
    let c = client(&stub.base_url());
    let opts = RequestOptions::default();
    let ip = c.ingestion_pipelines();

    let all = ip.list(&opts).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id.as_deref(), Some("p1"));
    assert_eq!(all[0].total_chunks_count, Some(42));
    assert_eq!(all[0].modified_at, Nullable::Null);
    assert_eq!(
        all[0].pipeline_composition,
        Nullable::Value(json!({"ingest": "ip1"}))
    );
    assert_eq!(all[0].extra.get("weird"), Some(&json!(5)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/rag/ingestion_pipeline_configurations");

    let mut reg = RegisterPipelineRequest::new("default");
    reg.pipeline_composition = Nullable::Value(json!({"ingest": "ip1"}));
    let registered = ip.register(&reg, &opts).await.unwrap();
    assert_eq!(registered.name.as_deref(), Some("default"));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "PUT");
    assert_eq!(reqs[1].path, "/v1/rag/ingestion_pipeline_configurations");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("default"));
    assert_eq!(body["pipeline_composition"], json!({"ingest": "ip1"}));

    let run_info = UpdateRunInfoRequest::new("2026-12-09T19:00:00Z", 7);
    let updated = ip.update_run_info("p1", &run_info, &opts).await.unwrap();
    assert_eq!(updated.last_run_chunks_count, Some(7));
    let reqs = stub.requests();
    assert_eq!(reqs[2].method, "PUT");
    assert_eq!(
        reqs[2].path,
        "/v1/rag/ingestion_pipeline_configurations/p1/run_info"
    );
    let body = reqs[2].body.clone().unwrap();
    assert_eq!(body["execution_time"], json!("2026-12-09T19:00:00Z"));
    assert_eq!(body["chunks_count"], json!(7));

    // guards: extra key naming a typed field, and a bad id, reject before
    // any request
    let stub2 = StubServer::start(Vec::new()).await;
    let c2 = client(&stub2.base_url());
    let mut bad = RegisterPipelineRequest::new("x");
    bad.extra.insert("name".to_owned(), json!("y"));
    let err = c2
        .ingestion_pipelines()
        .register(&bad, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));
    let err = c2
        .ingestion_pipelines()
        .update_run_info("..", &run_info, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "id" }));
    assert!(stub2.requests().is_empty());
}
