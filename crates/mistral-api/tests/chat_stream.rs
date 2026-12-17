//! Acceptance tests for streaming chat completions
//! (`POST /v1/chat/completions` with `"stream": true`, SSE) and the
//! v3.11.0 request-field parity of `ChatRequest`.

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

use futures_util::StreamExt;
use mistral_api::chat::{
    ChatRequest, CompletionChunk, DeltaContent, DeltaContentPart, GuardrailConfig, Message,
    Prediction, PromptMode, ServiceTier,
};
use mistral_api::{ApiKey, Client, Error, RetryPolicy, StreamOptions};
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

/// One SSE frame.
fn frame(payload: &str) -> Vec<u8> {
    format!("data: {payload}\n\n").into_bytes()
}

#[tokio::test]
async fn stream_sends_stream_true_and_accept_sse_and_decodes_chunks() {
    let body: Vec<Vec<u8>> = vec![
        frame(
            r#"{"id":"cmpl-1","object":"chat.completion.chunk","created":1,"model":"mistral-small-latest","choices":[{"index":0,"delta":{"role":"assistant","content":"Hel"}}]}"#,
        ),
        frame(
            r#"{"id":"cmpl-1","object":"chat.completion.chunk","created":1,"model":"mistral-small-latest","choices":[{"index":0,"delta":{"content":[{"type":"thinking","thinking":[{"type":"text","text":"hmm"}],"signature":"sig"}]}}]}"#,
        ),
        frame(
            r#"{"id":"cmpl-1","object":"chat.completion.chunk","created":1,"model":"mistral-small-latest","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"f","arguments":"{\"a\":"}}]}}]}"#,
        ),
        frame(
            r#"{"id":"cmpl-1","object":"chat.completion.chunk","created":1,"model":"mistral-small-latest","choices":[{"index":0,"delta":{"content":"lo"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#,
        ),
        frame("[DONE]"),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;

    let req = ChatRequest::new("mistral-small-latest", vec![Message::user("hi")]);
    let mut stream = client(&stub.base_url())
        .chat()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);

    let mut chunks: Vec<CompletionChunk> = Vec::new();
    while let Some(item) = stream.next().await {
        chunks.push(item.unwrap());
    }
    assert_eq!(chunks.len(), 4, "the [DONE] sentinel ends the stream");

    assert_eq!(
        chunks[0].choices[0]
            .delta
            .as_ref()
            .unwrap()
            .text()
            .as_deref(),
        Some("Hel")
    );
    let DeltaContent::Parts(parts) = chunks[1].choices[0]
        .delta
        .as_ref()
        .unwrap()
        .content
        .as_ref()
        .unwrap()
    else {
        panic!("expected parts");
    };
    let DeltaContentPart::Thinking { signature, .. } = &parts[0] else {
        panic!("expected thinking part");
    };
    assert_eq!(signature.as_deref(), Some("sig"));
    let calls = chunks[2].choices[0]
        .delta
        .as_ref()
        .unwrap()
        .tool_calls
        .as_ref()
        .unwrap();
    assert_eq!(calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(
        calls[0]
            .function
            .as_ref()
            .unwrap()
            .arguments
            .as_ref()
            .unwrap(),
        &mistral_api::chat::Arguments::String("{\"a\":".to_owned())
    );
    assert_eq!(
        chunks[3].choices[0].finish_reason,
        Some(mistral_api::chat::FinishReason::Stop)
    );
    assert_eq!(chunks[3].usage.as_ref().unwrap().total_tokens, Some(5));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/chat/completions");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    let body: Value = reqs[0].body.clone().unwrap();
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["model"], json!("mistral-small-latest"));
    assert!(!body.as_object().unwrap().contains_key("temperature"));
}

#[tokio::test]
async fn stream_surfaces_a_non_2xx_before_the_status_line() {
    let stub = StubServer::start(vec![Reply::json(422, json!({"detail": "bad"}))]).await;
    let req = ChatRequest::new("m", vec![Message::user("hi")]);
    let err = client(&stub.base_url())
        .chat()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 422, .. }), "{err:?}");
}

#[tokio::test]
async fn stream_yields_one_error_item_on_a_bad_frame_then_continues() {
    let body: Vec<Vec<u8>> = vec![
        frame("not json"),
        frame(r#"{"choices":[{"index":0,"delta":{"content":"ok"}}]}"#),
        frame("[DONE]"),
    ];
    let stub = StubServer::start(vec![Reply::chunks(200, body)]).await;
    let req = ChatRequest::new("m", vec![Message::user("hi")]);
    let mut stream = client(&stub.base_url())
        .chat()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap();
    let first = stream.next().await.unwrap();
    assert!(matches!(first, Err(Error::Stream { .. })), "{first:?}");
    let second = stream.next().await.unwrap().unwrap();
    assert_eq!(
        second.choices[0].delta.as_ref().unwrap().text().as_deref(),
        Some("ok")
    );
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn new_request_fields_serialise_to_the_wire_body() {
    let stub = StubServer::start(vec![Reply::json(200, json!({
        "id": "x", "object": "chat.completion", "model": "m",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "{}"}, "finish_reason": "stop"}]
    }))])
    .await;
    let mut req = ChatRequest::new("m", vec![Message::user("hi")]);
    req.metadata = Some(serde_json::Map::from_iter([("k".to_owned(), json!(1))]));
    req.presence_penalty = Some(0.5);
    req.frequency_penalty = Some(-1.0);
    req.min_tokens = Some(10);
    req.repetition_penalty = Some(1.1);
    req.top_k = Some(40);
    req.logprobs = Some(true);
    req.top_logprobs = Some(3);
    req.prompt_logprobs = Some(true);
    req.top_prompt_logprobs = Some(2);
    req.n = Some(2);
    req.prediction = Some(Prediction::content("expected"));
    req.prompt_mode = Some(PromptMode::Reasoning);
    req.guardrails = Some(vec![GuardrailConfig {
        block_on_error: Some(true),
        extra: serde_json::Map::new(),
    }]);
    req.prompt_cache_key = Some("cache-1".to_owned());
    req.service_tier = Some(ServiceTier::Priority);
    req.watermarking = Some(true);
    req.safe_prompt = Some(true);
    client(&stub.base_url())
        .chat()
        .create(&req, &mistral_api::RequestOptions::default())
        .await
        .unwrap();

    let body: Value = stub.requests()[0].body.clone().unwrap();
    let expected = json!({
        "model": "m",
        "messages": [{"role": "user", "content": "hi"}],
        "metadata": {"k": 1},
        "presence_penalty": 0.5,
        "frequency_penalty": -1,
        "min_tokens": 10,
        "repetition_penalty": 1.1,
        "top_k": 40,
        "logprobs": true,
        "top_logprobs": 3,
        "prompt_logprobs": true,
        "top_prompt_logprobs": 2,
        "n": 2,
        "prediction": {"type": "content", "content": "expected"},
        "prompt_mode": "reasoning",
        "guardrails": [{"block_on_error": true}],
        "prompt_cache_key": "cache-1",
        "service_tier": "priority",
        "watermarking": true,
        "safe_prompt": true
    });
    assert_eq!(body, expected);
    assert!(!body.as_object().unwrap().contains_key("stream"));
}

#[tokio::test]
async fn extra_key_colliding_with_a_new_typed_field_is_rejected() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let mut req = ChatRequest::new("m", vec![Message::user("hi")]);
    req.extra.insert("safe_prompt".to_owned(), json!(true));
    let err = client(&stub.base_url())
        .chat()
        .create(&req, &mistral_api::RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty(), "rejected before any request");
}

#[tokio::test]
async fn collect_response_assembles_chunks_into_a_chat_response() {
    let body: Vec<Vec<u8>> = vec![
        frame(
            r#"{"id":"cmpl-9","object":"chat.completion.chunk","created":7,"model":"m","choices":[{"index":0,"delta":{"role":"assistant","content":"Hel"}}]}"#,
        ),
        frame(
            r#"{"id":"cmpl-9","object":"chat.completion.chunk","created":7,"model":"m","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"get_","arguments":"{\"city\":"}}]}}]}"#,
        ),
        frame(
            r#"{"id":"cmpl-9","object":"chat.completion.chunk","created":7,"model":"m","choices":[{"index":0,"delta":{"content":"lo","tool_calls":[{"index":0,"function":{"name":"weather","arguments":"\"Paris\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#,
        ),
        frame("[DONE]"),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;

    let req = ChatRequest::new("m", vec![Message::user("hi")]);
    let response = client(&stub.base_url())
        .chat()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap()
        .collect_response()
        .await
        .unwrap();

    assert_eq!(response.id.as_deref(), Some("cmpl-9"));
    assert_eq!(response.object.as_deref(), Some("chat.completion"));
    assert_eq!(response.model.as_deref(), Some("m"));
    assert_eq!(response.created, Some(7));
    assert_eq!(response.usage.as_ref().unwrap().total_tokens, Some(5));
    assert_eq!(response.choices.len(), 1);
    let choice = &response.choices[0];
    assert_eq!(choice.index, Some(0));
    assert_eq!(
        choice.finish_reason,
        Some(mistral_api::chat::FinishReason::ToolCalls)
    );
    let message = choice.message.as_ref().unwrap();
    assert_eq!(message.role.as_deref(), Some("assistant"));
    assert_eq!(message.text().as_deref(), Some("Hello"));
    let tool_calls = message.tool_calls.as_ref().unwrap();
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].id.as_deref(), Some("call_1"));
    assert_eq!(tool_calls[0].function.name.as_deref(), Some("get_weather"));
    assert_eq!(
        tool_calls[0].function.arguments.as_ref().unwrap(),
        &mistral_api::chat::Arguments::String("{\"city\":\"Paris\"}".to_owned())
    );
    assert_eq!(tool_calls[0].extra.get("type"), Some(&json!("function")));
}

#[tokio::test]
async fn collect_response_returns_the_first_stream_error() {
    let body: Vec<Vec<u8>> = vec![
        frame("not json"),
        frame(r#"{"choices":[{"index":0,"delta":{"content":"ok"}}]}"#),
        frame("[DONE]"),
    ];
    let stub = StubServer::start(vec![Reply::chunks(200, body)]).await;
    let req = ChatRequest::new("m", vec![Message::user("hi")]);
    let err = client(&stub.base_url())
        .chat()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap()
        .collect_response()
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Stream { .. }), "{err:?}");
}

#[tokio::test]
async fn non_finite_penalty_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let mut req = ChatRequest::new("m", vec![Message::user("hi")]);
    req.presence_penalty = Some(f64::NAN);
    let err = client(&stub.base_url())
        .chat()
        .create(&req, &mistral_api::RequestOptions::default())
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
    assert!(stub.requests().is_empty(), "rejected before any request");
}
