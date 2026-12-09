//! Acceptance tests for watermark detection (`POST
//! /v1/watermarking/detect`, JSON and multipart forms) against a stub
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

use mistral_api::watermarking::DetectionRequest;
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
async fn detect_text_sends_json_and_decodes_the_verdicts() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "watermarked": "true",
            "watermarked_reason": "watermark detected",
            "metadata_valid": null,
            "metadata_reason": "not tested",
            "weird": 1
        }),
    )])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();

    let req = DetectionRequest {
        text: "hello world".to_owned(),
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    };
    let res = client.watermarking().detect(&req, &opts).await.unwrap();
    assert_eq!(res.watermarked, Nullable::Value("true".to_owned()));
    assert_eq!(
        res.watermarked_reason,
        Nullable::Value("watermark detected".to_owned())
    );
    assert_eq!(res.metadata_valid, Nullable::Null);
    assert_eq!(
        res.metadata_reason,
        Nullable::Value("not tested".to_owned())
    );
    assert_eq!(res.extra.get("weird"), Some(&json!(1)));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/watermarking/detect");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["text"], json!("hello world"));
    assert_eq!(body["custom"], json!(true));
}

#[tokio::test]
async fn detect_file_sends_multipart_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "watermarked": "false",
            "watermarked_reason": null,
            "metadata_valid": "true",
            "metadata_reason": "ok"
        }),
    )])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();

    let res = client
        .watermarking()
        .detect_file("sample.txt", b"some bytes".to_vec().into(), &opts)
        .await
        .unwrap();
    assert_eq!(res.watermarked, Nullable::Value("false".to_owned()));
    assert_eq!(res.watermarked_reason, Nullable::Null);
    assert_eq!(res.metadata_valid, Nullable::Value("true".to_owned()));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/watermarking/detect");
    let ct = reqs[0].header("content-type").unwrap();
    assert!(ct.starts_with("multipart/form-data; boundary="), "{ct}");
    let body = reqs[0].body_text();
    assert!(body.contains("name=\"file\""), "{body}");
    assert!(body.contains("filename=\"sample.txt\""), "{body}");
    assert!(body.contains("some bytes"), "{body}");
}

#[tokio::test]
async fn invalid_file_names_and_extra_keys_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let wm = client.watermarking();

    for bad in ["a\"b", "a\rb", "a\nb"] {
        let err = wm
            .detect_file(bad, b"x".to_vec().into(), &opts)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "file_name" }),
            "{err:?}"
        );
    }

    let req = DetectionRequest {
        extra: Map::from_iter([("text".to_owned(), json!("x"))]),
        ..DetectionRequest::default()
    };
    let err = wm.detect(&req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn response_round_trips_through_extra() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "watermarked": "true",
            "future_field": {"nested": [1, 2]}
        }),
    )])
    .await;
    let client = client(&stub.base_url());
    let res = client
        .watermarking()
        .detect(
            &DetectionRequest {
                text: "t".to_owned(),
                extra: Map::new(),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let wire = serde_json::to_value(&res).unwrap();
    assert_eq!(wire["future_field"], json!({"nested": [1, 2]}));
    assert_eq!(wire["watermarked"], json!("true"));
}
