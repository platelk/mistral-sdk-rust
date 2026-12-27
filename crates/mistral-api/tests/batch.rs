//! Acceptance tests for batch jobs (`/v1/batch/jobs*`) against a stub
//! server.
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

use mistral_api::batch::{
    ApiEndpoint, BatchJobOrderBy, BatchJobStatus, BatchRequest, CreateBatchJobRequest,
    GetBatchJobQuery, ListBatchJobs,
};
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

fn batch_job_json() -> serde_json::Value {
    json!({
        "object": "batch",
        "id": "bj-1",
        "input_files": ["file-1"],
        "endpoint": "/v1/chat/completions",
        "errors": [{"message": "boom", "count": 2}],
        "status": "RUNNING",
        "created_at": 1_767_000_000,
        "total_requests": 10,
        "completed_requests": 4,
        "succeeded_requests": 3,
        "failed_requests": 1,
        "metadata": {"team": "core"},
        "model": "mistral-large-latest",
        "output_file": null,
        "custom": "kept",
    })
}

#[tokio::test]
async fn create_posts_the_body_and_decodes_the_job() {
    let stub = StubServer::start(vec![Reply::json(200, batch_job_json())]).await;
    let mut req = CreateBatchJobRequest::new(ApiEndpoint::ChatCompletions);
    req.input_files = Nullable::Value(vec!["file-1".to_owned()]);
    req.model = Nullable::Value("mistral-large-latest".to_owned());
    req.timeout_hours = Some(24);
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert("team".to_owned(), "core".to_owned());
    req.metadata = Nullable::Value(metadata);
    let job = client(&stub.base_url())
        .batch()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(job.id.as_deref(), Some("bj-1"));
    assert_eq!(job.status, Some(BatchJobStatus::Running));
    assert_eq!(job.errors.len(), 1);
    assert_eq!(job.errors[0].count, Some(2));
    assert_eq!(job.extra.get("custom"), Some(&json!("kept")));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/batch/jobs");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["endpoint"], json!("/v1/chat/completions"));
    assert_eq!(body["input_files"], json!(["file-1"]));
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["timeout_hours"], json!(24));
    assert_eq!(body["metadata"], json!({"team": "core"}));
    assert!(body.get("requests").is_none());
}

#[tokio::test]
async fn create_with_inline_requests_serialises_them() {
    let stub = StubServer::start(vec![Reply::json(200, batch_job_json())]).await;
    let mut body = serde_json::Map::new();
    body.insert("max_tokens".to_owned(), json!(100));
    let mut request = BatchRequest {
        body,
        ..Default::default()
    };
    request.custom_id = Nullable::Value("0".to_owned());
    let mut req = CreateBatchJobRequest::new(ApiEndpoint::Ocr);
    req.requests = Nullable::Value(vec![request]);
    client(&stub.base_url())
        .batch()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap();
    let sent = stub.requests()[0].body.clone().unwrap();
    assert_eq!(
        sent["requests"],
        json!([{"body": {"max_tokens": 100}, "custom_id": "0"}])
    );
}

#[tokio::test]
async fn create_rejects_an_extra_key_naming_a_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = CreateBatchJobRequest::new(ApiEndpoint::Embeddings);
    req.extra.insert("endpoint".to_owned(), json!("/v1/ocr"));
    let err = client(&stub.base_url())
        .batch()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn list_sends_the_filters_as_query_and_decodes_the_page() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "list", "total": 1, "data": [batch_job_json()]}),
    )])
    .await;
    let mut metadata = serde_json::Map::new();
    metadata.insert("team".to_owned(), json!("core"));
    let query = ListBatchJobs {
        page: Some(1),
        page_size: Some(50),
        model: Some("mistral-large-latest".to_owned()),
        agent_id: Some("ag-1".to_owned()),
        metadata: Some(metadata),
        created_after: Some("2026-12-01T00:00:00Z".to_owned()),
        created_by_me: Some(true),
        status: Some(vec![BatchJobStatus::Queued, BatchJobStatus::Running]),
        order_by: Some(BatchJobOrderBy::DescCreated),
    };
    let page = client(&stub.base_url())
        .batch()
        .list(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.total, Some(1));
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].id.as_deref(), Some("bj-1"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/batch/jobs?"), "{path}");
    for pair in [
        "page=1",
        "page_size=50",
        "model=mistral-large-latest",
        "agent_id=ag-1",
        "team=core",
        "created_after=2026-12-01T00%3A00%3A00Z",
        "created_by_me=true",
        "status=QUEUED",
        "status=RUNNING",
        "order_by=-created",
    ] {
        assert!(path.contains(pair), "{path} missing {pair}");
    }
    assert!(
        !path.contains("metadata%5B"),
        "{path} keeps the bracket form"
    );
}

#[tokio::test]
async fn get_delete_and_cancel_hit_the_job_path_with_an_encoded_id() {
    let stub = StubServer::start(vec![
        Reply::json(200, batch_job_json()),
        Reply::json(
            200,
            json!({"id": "bj 1", "object": "batch", "deleted": true}),
        ),
        Reply::json(200, batch_job_json()),
    ])
    .await;
    let client = client(&stub.base_url());
    let api = client.batch();
    let opts = RequestOptions::default();

    let job = api.get("bj 1", &opts).await.unwrap();
    assert_eq!(job.id.as_deref(), Some("bj-1"));
    let deleted = api.delete("bj 1", &opts).await.unwrap();
    assert_eq!(deleted.id.as_deref(), Some("bj 1"));
    assert_eq!(deleted.deleted, Some(true));
    let job = api.cancel("bj 1", &opts).await.unwrap();
    assert_eq!(job.status, Some(BatchJobStatus::Running));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/batch/jobs/bj%201");
    assert_eq!(reqs[1].method, "DELETE");
    assert_eq!(reqs[1].path, "/v1/batch/jobs/bj%201");
    assert_eq!(reqs[2].method, "POST");
    assert_eq!(reqs[2].path, "/v1/batch/jobs/bj%201/cancel");
}

#[tokio::test]
async fn empty_and_dot_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let api = client.batch();
    let opts = RequestOptions::default();
    for id in ["", ".", ".."] {
        let err = api.get(id, &opts).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{id}: {err:?}"
        );
        let err = api.cancel(id, &opts).await.unwrap_err();
        assert!(matches!(err, Error::InvalidConfig { field: "id" }));
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn batch_job_response_round_trips_through_json() {
    let stub = StubServer::start(vec![Reply::json(200, batch_job_json())]).await;
    let job = client(&stub.base_url())
        .batch()
        .get("bj-1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&job).unwrap();
    let decoded = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(job, decoded);
    assert_eq!(encoded["custom"], json!("kept"));
    assert_eq!(encoded["output_file"], serde_json::Value::Null);
    assert_eq!(encoded["status"], json!("RUNNING"));
}

#[tokio::test]
async fn get_with_sends_the_inline_query_param() {
    let stub = StubServer::start(vec![
        Reply::json(200, batch_job_json()),
        Reply::json(200, batch_job_json()),
        Reply::json(200, batch_job_json()),
    ])
    .await;
    let c = client(&stub.base_url());
    let api = c.batch();
    let opts = RequestOptions::default();

    let plain = api.get("bj-1", &opts).await.unwrap();
    assert_eq!(plain.id.as_deref(), Some("bj-1"));
    assert_eq!(stub.requests()[0].path, "/v1/batch/jobs/bj-1");

    let inline = api
        .get_with(
            "bj-1",
            &GetBatchJobQuery {
                inline: Nullable::Value(true),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(inline.id.as_deref(), Some("bj-1"));
    assert_eq!(stub.requests()[1].path, "/v1/batch/jobs/bj-1?inline=true");

    let absent = api
        .get_with("bj-1", &GetBatchJobQuery::default(), &opts)
        .await
        .unwrap();
    assert_eq!(absent.id.as_deref(), Some("bj-1"));
    assert_eq!(stub.requests()[2].path, "/v1/batch/jobs/bj-1");
}
