//! Acceptance tests for Wave 2 unit W2-4: structured outputs
//! (`Chat::parse` / `Chat::parse_stream`, feature `schemars`) against a stub
//! server — the strict `json_schema` response format generated from `T`'s
//! schema, and the per-choice parsing of the response content.
//! Deterministic: zero backoff base, no sleeps, loopback stub only.
#![cfg(feature = "schemars")]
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
use mistral_api::chat::{ChatRequest, Message, ParsedChatResponse};
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Joke {
    setup: String,
    punchline: String,
}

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

fn request() -> ChatRequest {
    ChatRequest::new(
        "mistral-small-latest",
        vec![Message::user("Tell me a joke")],
    )
}

fn envelope(content: Value) -> Value {
    json!({
        "id": "cmpl-1",
        "object": "chat.completion",
        "model": "mistral-small-latest",
        "created": 1_702_256_327,
        "usage": {"prompt_tokens": 5, "completion_tokens": 9, "total_tokens": 14},
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content, "prefix": false},
            "finish_reason": "stop"
        }]
    })
}

#[tokio::test]
async fn parse_sends_strict_json_schema_and_parses_the_choice() {
    let joke = json!({"setup": "Why?", "punchline": "Because."});
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!(joke.to_string())))]).await;
    let parsed: ParsedChatResponse<Joke> = client(&stub.base_url())
        .chat()
        .parse(&request(), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(parsed.id.as_deref(), Some("cmpl-1"));
    assert_eq!(parsed.choices.len(), 1);
    let message = parsed.choices[0].message.as_ref().unwrap();
    assert_eq!(
        message.parsed,
        Some(Joke {
            setup: "Why?".to_owned(),
            punchline: "Because.".to_owned(),
        })
    );

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/v1/chat/completions");
    let body = reqs[0].body.clone().unwrap();
    let format = body.get("response_format").unwrap();
    assert_eq!(format.get("type"), Some(&json!("json_schema")));
    let json_schema = format.get("json_schema").unwrap();
    assert_eq!(json_schema.get("name"), Some(&json!("Joke")));
    assert_eq!(json_schema.get("strict"), Some(&json!(true)));
    let schema = json_schema.get("schema").unwrap();
    let properties = schema.get("properties").unwrap();
    assert!(properties.get("setup").is_some());
    assert!(properties.get("punchline").is_some());
    // W8: the schema is made strict recursively (`additionalProperties:
    // false` on every object schema), like client-python's
    // `rec_strict_json_schema`.
    assert_eq!(schema.get("additionalProperties"), Some(&json!(false)));
    // `stream` is never sent by parse.
    assert!(body.get("stream").is_none());
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Explanation {
    explanation: String,
    output: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
struct MathDemonstration {
    steps: Vec<Explanation>,
    final_answer: String,
}

#[tokio::test]
async fn parse_makes_nested_defs_strict_too() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        envelope(json!(
            json!({
                "final_answer": "x = -4",
                "steps": [{"explanation": "Start", "output": "8x + 7 = -23"}],
            })
            .to_string()
        )),
    )])
    .await;
    let parsed: ParsedChatResponse<MathDemonstration> = client(&stub.base_url())
        .chat()
        .parse(&request(), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(
        parsed.choices[0]
            .message
            .as_ref()
            .unwrap()
            .parsed
            .as_ref()
            .unwrap()
            .steps
            .len(),
        1
    );

    let body = stub.requests()[0].body.clone().unwrap();
    let schema = body.pointer("/response_format/json_schema/schema").unwrap();
    assert_eq!(schema.get("additionalProperties"), Some(&json!(false)));
    assert_eq!(
        schema.pointer("/$defs/Explanation/additionalProperties"),
        Some(&json!(false))
    );
    // Non-object schemas (the string properties) are untouched.
    assert_eq!(
        schema.pointer("/properties/final_answer"),
        Some(&json!({"type": "string"}))
    );
}

#[tokio::test]
async fn parse_rejects_non_object_json_content_with_the_python_message() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("[1, 2]")))]).await;
    let err = client(&stub.base_url())
        .chat()
        .parse::<Joke>(&request(), &RequestOptions::default())
        .await
        .unwrap_err();
    let Error::Decode { source } = err else {
        panic!("expected Decode, got {err:?}");
    };
    let message = source.to_string();
    assert!(
        message.contains("Expected a JSON object to parse into")
            && message.contains("got a JSON array"),
        "{message}"
    );
}

#[tokio::test]
async fn parse_concatenates_text_parts_of_an_array_content() {
    let content = json!([
        {"type": "text", "text": "{\"setup\": \"Why?\", "},
        {"type": "thinking", "thinking": "skip me"},
        {"type": "text", "text": "\"punchline\": \"Because.\"}"}
    ]);
    let stub = StubServer::start(vec![Reply::json(200, envelope(content))]).await;
    let parsed: ParsedChatResponse<Joke> = client(&stub.base_url())
        .chat()
        .parse(&request(), &RequestOptions::default())
        .await
        .unwrap();
    let message = parsed.choices[0].message.as_ref().unwrap();
    assert_eq!(
        message.parsed.as_ref().map(|j| j.punchline.as_str()),
        Some("Because.")
    );
}

#[tokio::test]
async fn parse_leaves_parsed_none_without_text_content() {
    let stub = StubServer::start(vec![
        Reply::json(200, envelope(Value::Null)),
        Reply::json(
            200,
            envelope(json!([{"type": "image_url", "image_url": "…"}])),
        ),
        Reply::json(
            200,
            json!({"choices": [{"index": 0, "finish_reason": "stop"}]}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let chat = client.chat();
    for _ in 0..3 {
        let parsed: ParsedChatResponse<Joke> = chat
            .parse(&request(), &RequestOptions::default())
            .await
            .unwrap();
        let message = parsed.choices[0].message.as_ref();
        assert!(message.is_none() || message.unwrap().parsed.is_none());
    }
}

#[tokio::test]
async fn parse_maps_unparsable_text_to_decode_error() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("not json")))]).await;
    let err = client(&stub.base_url())
        .chat()
        .parse::<Joke>(&request(), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn parse_overrides_a_caller_set_response_format() {
    let mut req = request();
    req.response_format = Some(mistral_api::chat::ResponseFormat::json_schema(
        "other",
        json!({"type": "object"}),
    ));
    let stub = StubServer::start(vec![Reply::json(
        200,
        envelope(json!(json!({"setup": "a", "punchline": "b"}).to_string())),
    )])
    .await;
    let parsed: ParsedChatResponse<Joke> = client(&stub.base_url())
        .chat()
        .parse(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert!(parsed.choices[0].message.as_ref().unwrap().parsed.is_some());
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(
        body.pointer("/response_format/json_schema/name"),
        Some(&json!("Joke"))
    );
}

#[tokio::test]
async fn parse_stream_sends_the_schema_and_streams_chunks_unchanged() {
    let chunk = json!({
        "id": "cmpl-1",
        "object": "chat.completion.chunk",
        "choices": [{"index": 0, "delta": {"role": "assistant", "content": "{\"setup\":"}}]
    });
    let done = "data: [DONE]\n\n";
    let body = vec![
        format!("data: {chunk}\n\n").into_bytes(),
        done.as_bytes().to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .chat()
        .parse_stream::<Joke>(&request(), &StreamOptions::default())
        .await
        .unwrap();
    let mut chunks = 0;
    while let Some(item) = stream.next().await {
        item.unwrap();
        chunks += 1;
    }
    assert_eq!(chunks, 1);

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body.get("stream"), Some(&json!(true)));
    assert_eq!(
        body.pointer("/response_format/type"),
        Some(&json!("json_schema"))
    );
    assert_eq!(
        body.pointer("/response_format/json_schema/name"),
        Some(&json!("Joke"))
    );
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
}
