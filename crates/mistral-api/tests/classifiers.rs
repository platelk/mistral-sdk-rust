//! Acceptance tests for moderations and classifications
//! (`POST /v1/moderations`, `POST /v1/classifications`) against a stub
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

use mistral_api::classifiers::{ClassificationRequest, ClassifierInput, ModerationRequest};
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
async fn moderate_posts_input_and_decodes_results() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "modr-1",
            "model": "mistral-moderation-latest",
            "results": [
                {"categories": {"sexual": false, "hate": false}, "category_scores": {"sexual": 0.01, "hate": 0.02}, "future": 1}
            ],
        }),
    )])
    .await;
    let mut req = ModerationRequest::new(
        "mistral-moderation-latest",
        ClassifierInput::Many(vec!["hello".to_owned(), "bye".to_owned()]),
    );
    let mut queries = std::collections::BTreeMap::new();
    queries.insert("q1".to_owned(), "is it rude?".to_owned());
    req.queries = Nullable::Value(queries);
    let resp = client(&stub.base_url())
        .classifiers()
        .moderate(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.id.as_deref(), Some("modr-1"));
    assert_eq!(resp.results.len(), 1);
    assert_eq!(
        resp.results[0]
            .categories
            .as_ref()
            .and_then(|c| c.get("hate")),
        Some(&false)
    );
    // Lenient round-trip: the unmodelled result field survives.
    assert_eq!(
        serde_json::to_value(&resp).unwrap()["results"][0]["future"],
        json!(1)
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/moderations");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("mistral-moderation-latest"));
    assert_eq!(body["input"], json!(["hello", "bye"]));
    assert_eq!(body["queries"], json!({"q1": "is it rude?"}));
}

#[tokio::test]
async fn classify_posts_input_and_decodes_scores() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "cls-1",
            "model": "my-classifier",
            "results": [{"intent": {"scores": {"question": 0.9, "statement": 0.1}}}]
        }),
    )])
    .await;
    let req = ClassificationRequest::new("my-classifier", ClassifierInput::One("hi".to_owned()));
    let resp = client(&stub.base_url())
        .classifiers()
        .classify(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.results.len(), 1);
    let scores = &resp.results[0]["intent"].scores;
    assert_eq!(scores.get("question"), Some(&0.9));

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/classifications");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["input"], json!("hi"));
}

#[tokio::test]
async fn extra_key_naming_a_typed_field_is_rejected() {
    let stub = StubServer::start(vec![]).await;
    let mut req = ModerationRequest::new("m", ClassifierInput::One("x".to_owned()));
    req.extra.insert("input".to_owned(), json!("y"));
    let err = client(&stub.base_url())
        .classifiers()
        .moderate(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}
