//! Acceptance tests for `GET /v1/files/{id}/url` (signed URL) and the
//! extended `ListFiles` query params.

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

use mistral_api::files::ListFiles;
use mistral_api::{ApiKey, Client, RequestOptions, RetryPolicy};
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
async fn signed_url_sends_expiry_and_decodes_url() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"url": "https://cdn.example.com/f?sig=abc"}),
    )])
    .await;
    let resp = client(&stub.base_url())
        .files()
        .signed_url("file-1", Some(48), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(
        resp.url.as_deref(),
        Some("https://cdn.example.com/f?sig=abc")
    );
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/files/file-1/url?expiry=48");
}

#[tokio::test]
async fn signed_url_without_expiry_sends_no_query() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"url": "u"}))]).await;
    client(&stub.base_url())
        .files()
        .signed_url("file-1", None, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/files/file-1/url");
}

#[tokio::test]
async fn list_sends_the_extended_query_params() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "list", "data": []}),
    )])
    .await;
    let query = ListFiles {
        page: Some(2),
        page_size: Some(10),
        include_total: Some(true),
        search: Some("report".to_owned()),
        sample_type: Some(vec!["pretrain".to_owned(), "batch".to_owned()]),
        source: Some(vec!["upload".to_owned()]),
        mimetypes: Some(vec!["application/pdf".to_owned()]),
        ..ListFiles::default()
    };
    client(&stub.base_url())
        .files()
        .list(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].path,
        "/v1/files?page=2&page_size=10&include_total=true&search=report&sample_type=pretrain&sample_type=batch&source=upload&mimetypes=application%2Fpdf"
    );
}
