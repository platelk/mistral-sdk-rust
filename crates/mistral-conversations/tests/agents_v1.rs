//! Acceptance tests for v1 agent completions (`POST /v1/agents/completions`
//! + stream) against a stub server.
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
use mistral_api::chat::Message;
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_conversations::{AgentCompletionRequest, AgentsV1};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

fn agents(base: &str) -> AgentsV1 {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    AgentsV1::new(client)
}

fn chat_response_json() -> serde_json::Value {
    json!({
        "id": "cmpl-1",
        "object": "chat.completion",
        "created": 1_767_000_000,
        "model": "mistral-large-latest",
        "choices": [
            {
                "index": 0,
                "message": {"role": "assistant", "content": "hi there"},
                "finish_reason": "stop",
            }
        ],
        "usage": {"prompt_tokens": 2, "completion_tokens": 2, "total_tokens": 4},
    })
}

#[tokio::test]
async fn complete_posts_agent_id_and_messages_and_decodes_chat_response() {
    let stub = StubServer::start(vec![Reply::json(200, chat_response_json())]).await;
    let mut req = AgentCompletionRequest::new(
        "ag1",
        vec![Message::User {
            content: mistral_api::chat::MessageContent::Text("hello".to_owned()),
        }],
    );
    req.max_tokens = Nullable::Value(128);
    let resp = agents(&stub.base_url())
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.id.as_deref(), Some("cmpl-1"));
    assert_eq!(resp.choices.len(), 1);

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/agents/completions");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["agent_id"], json!("ag1"));
    assert_eq!(body["messages"][0]["role"], json!("user"));
    assert_eq!(body["messages"][0]["content"], json!("hello"));
    assert_eq!(body["max_tokens"], json!(128));
    assert!(body.get("stream").is_none(), "complete never sends stream");
    assert!(
        body.get("model").is_none(),
        "agent completions carry no model"
    );
}

#[tokio::test]
async fn complete_rejects_an_extra_key_naming_a_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = AgentCompletionRequest::new("ag1", vec![]);
    req.extra.insert("agent_id".to_owned(), json!("other"));
    let err = agents(&stub.base_url())
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn complete_rejects_a_non_finite_penalty_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let mut req = AgentCompletionRequest::new("ag1", vec![]);
    req.presence_penalty = Nullable::Value(f64::NAN);
    let err = agents(&stub.base_url())
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::InvalidConfig {
                field: "presence_penalty"
            }
        ),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn stream_injects_stream_true_and_decodes_chunks_until_done() {
    let body: Vec<Vec<u8>> = vec![
        b"data: {\"id\":\"cmpl-1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"}}]}\n\n".to_vec(),
        b"data: {\"id\":\"cmpl-1\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo\"}}]}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = agents(&stub.base_url())
        .stream(
            &AgentCompletionRequest::new("ag1", vec![]),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.id.as_deref(), Some("cmpl-1"));
    let second = stream.next().await.unwrap().unwrap();
    assert_eq!(second.choices.len(), 1);
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/agents/completions");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(reqs[0].body.clone().unwrap()["stream"], json!(true));
    assert_eq!(reqs[0].body.clone().unwrap()["agent_id"], json!("ag1"));
}
