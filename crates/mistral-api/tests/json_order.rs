//! JSON key order is not part of the wire contract (the SDK no longer
//! enables `serde_json`'s `preserve_order`): a raw [`RawBody::Json`] body is
//! sent as exactly `serde_json::to_vec(&value)` — the order the caller's
//! own `serde_json` build gives, never re-sorted or rebuilt by the SDK — and
//! the typed endpoint bodies are `application/json` with exactly the
//! documented keys and values. Loopback stub server only, no real waits.
//!
//! [`RawBody::Json`]: mistral_api::RawBody::Json

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::chat::{ChatRequest, Message};
use mistral_api::embeddings::{EmbeddingInput, EmbeddingRequest};
use mistral_api::ocr::{OcrDocument, OcrRequest};
use mistral_api::{ApiKey, Client, RawRequest, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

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

fn opts() -> RequestOptions {
    RequestOptions::default()
}

#[tokio::test]
async fn raw_value_body_is_sent_as_serde_json_bytes() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    // `post_json` builds a `RawRequest` with `RawBody::Json(value)`.
    let value = json!({"model": "m", "messages": [], "temperature": 0, "top_p": 1});
    let expected_bytes = serde_json::to_vec(&value).unwrap();
    let resp = client(&stub.base_url())
        .send(RawRequest::post_json("/v1/echo", value), &opts())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/echo");
    assert_eq!(reqs[0].header("content-type"), Some("application/json"));
    // The received body bytes are exactly serde_json::to_vec of the Value
    // that was passed in.
    assert_eq!(reqs[0].body_raw, expected_bytes);
}

#[tokio::test]
async fn typed_bodies_are_application_json() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "hi"},
                "finish_reason": "stop"
            }]}),
        ),
        Reply::json(200, json!({"data": []})),
        Reply::json(200, json!({})),
    ])
    .await;
    let c = client(&stub.base_url());

    let chat = ChatRequest::new("m", vec![Message::user("hi")]);
    c.chat().create(&chat, &opts()).await.unwrap();

    let embeddings = EmbeddingRequest::new("m", EmbeddingInput::Many(vec!["a".to_owned()]));
    c.embeddings().create(&embeddings, &opts()).await.unwrap();

    let ocr = OcrRequest::new(
        "m",
        OcrDocument::DocumentUrl {
            document_url: "https://x/y.pdf".to_owned(),
            document_name: None,
        },
    );
    c.ocr().process(&ocr, &opts()).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    let expected = [
        (
            "/v1/chat/completions",
            json!({"model": "m", "messages": [{"role": "user", "content": "hi"}]}),
        ),
        ("/v1/embeddings", json!({"model": "m", "input": ["a"]})),
        (
            "/v1/ocr",
            json!({"model": "m", "document": {"type": "document_url", "document_url": "https://x/y.pdf"}}),
        ),
    ];
    for (req, (path, body)) in reqs.iter().zip(expected) {
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, path);
        assert_eq!(req.header("content-type"), Some("application/json"));
        // The body parses to exactly the documented keys and values (no
        // missing, no extra keys); key order is not asserted.
        assert_eq!(
            serde_json::from_slice::<Value>(&req.body_raw).unwrap(),
            body,
            "path {path}"
        );
    }
}
