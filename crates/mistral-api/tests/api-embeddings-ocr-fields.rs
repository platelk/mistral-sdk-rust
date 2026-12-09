//! Acceptance tests for the v3.11.0 request-field completion of
//! `POST /v1/embeddings` (`metadata`, `encoding_format`) and `POST /v1/ocr`
//! (`image_limit`, `image_min_size`, `bbox_annotation_format`,
//! `document_annotation_format`, `document_annotation_prompt`,
//! `extract_header`, `extract_footer`, `include_blocks`,
//! `confidence_scores_granularity`).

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

use mistral_api::embeddings::{EmbeddingInput, EmbeddingRequest, EncodingFormat};
use mistral_api::ocr::{ConfidenceScoresGranularity, OcrDocument, OcrRequest};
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
async fn embeddings_sends_metadata_and_encoding_format() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "e1", "object": "list", "data": [], "model": "mistral-embed", "usage": {}}),
    )])
    .await;
    let mut req = EmbeddingRequest::new("mistral-embed", EmbeddingInput::One("hi".to_owned()));
    let mut metadata = serde_json::Map::new();
    metadata.insert("trace".to_owned(), json!("t1"));
    req.metadata = Nullable::Value(metadata);
    req.encoding_format = Some(EncodingFormat::Base64);
    client(&stub.base_url())
        .embeddings()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap();
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/embeddings");
    assert_eq!(body["metadata"], json!({"trace": "t1"}));
    assert_eq!(body["encoding_format"], json!("base64"));
}

#[tokio::test]
async fn embeddings_rejects_an_extra_key_naming_a_new_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = EmbeddingRequest::new("mistral-embed", EmbeddingInput::One("hi".to_owned()));
    req.extra
        .insert("encoding_format".to_owned(), json!("float"));
    let err = client(&stub.base_url())
        .embeddings()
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
async fn ocr_sends_the_v3_11_fields() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"pages": [], "model": "mistral-ocr-latest", "usage": {}}),
    )])
    .await;
    let mut req = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::DocumentUrl {
            document_url: "https://example.com/doc.pdf".to_owned(),
            document_name: None,
        },
    );
    req.image_limit = Nullable::Value(4);
    req.image_min_size = Nullable::Value(64);
    req.document_annotation_prompt = Nullable::Value("summarise".to_owned());
    req.extract_header = Some(true);
    req.extract_footer = Some(false);
    req.include_blocks = Some(true);
    req.confidence_scores_granularity = Nullable::Value(ConfidenceScoresGranularity::Word);
    client(&stub.base_url())
        .ocr()
        .process(&req, &RequestOptions::default())
        .await
        .unwrap();
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/ocr");
    assert_eq!(body["image_limit"], json!(4));
    assert_eq!(body["image_min_size"], json!(64));
    assert_eq!(body["document_annotation_prompt"], json!("summarise"));
    assert_eq!(body["extract_header"], json!(true));
    assert_eq!(body["extract_footer"], json!(false));
    assert_eq!(body["include_blocks"], json!(true));
    assert_eq!(body["confidence_scores_granularity"], json!("word"));
    assert!(body.get("bbox_annotation_format").is_none());
}

#[tokio::test]
async fn ocr_rejects_an_extra_key_naming_a_new_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::File {
            file_id: "f1".to_owned(),
        },
    );
    req.extra.insert("image_limit".to_owned(), json!(1));
    let err = client(&stub.base_url())
        .ocr()
        .process(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}
