//! Acceptance tests for FIM completions (`POST /v1/fim/completions` + stream)
//! against a stub server.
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
use mistral_api::fim::{FimRequest, FimStop};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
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
async fn complete_posts_prompt_and_decodes_chat_response() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "f1",
            "object": "chat.completion",
            "created": 1_767_000_000,
            "model": "codestral-latest",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "def f():"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8},
        }),
    )])
    .await;
    let mut req = FimRequest::new("codestral-latest", "def ");
    req.suffix = Nullable::Value("pass".to_owned());
    req.max_tokens = Nullable::Value(64);
    req.stop = Nullable::Value(FimStop::List(vec!["\n\n".to_owned()]));
    let resp = client(&stub.base_url())
        .fim()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.id.as_deref(), Some("f1"));
    assert_eq!(resp.choices.len(), 1);

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/fim/completions");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("codestral-latest"));
    assert_eq!(body["prompt"], json!("def "));
    assert_eq!(body["suffix"], json!("pass"));
    assert_eq!(body["max_tokens"], json!(64));
    assert_eq!(body["stop"], json!(["\n\n"]));
    assert!(body.get("stream").is_none());
}

#[tokio::test]
async fn complete_rejects_extra_collision_and_non_finite_temperature() {
    let stub = StubServer::start(vec![]).await;
    let mut req = FimRequest::new("codestral-latest", "def ");
    req.extra.insert("prompt".to_owned(), json!("x"));
    let err = client(&stub.base_url())
        .fim()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let mut req = FimRequest::new("codestral-latest", "def ");
    req.temperature = Nullable::Value(f64::INFINITY);
    let err = client(&stub.base_url())
        .fim()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::InvalidConfig {
                field: "temperature"
            }
        ),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn stream_injects_stream_true_and_decodes_chunks_until_done() {
    let body: Vec<Vec<u8>> = vec![
        b"data: {\"id\":\"f1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"x\"}}]}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .fim()
        .stream(
            &FimRequest::new("codestral-latest", "def "),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let chunk = stream.next().await.unwrap().unwrap();
    assert_eq!(chunk.id.as_deref(), Some("f1"));
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/fim/completions");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(reqs[0].body.clone().unwrap()["stream"], json!(true));
}
