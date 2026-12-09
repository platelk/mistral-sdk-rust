//! Acceptance tests for the Responses API (`POST /v1/responses` + SSE
//! stream, `POST /v1/responses/input_tokens`) against a stub server.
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
use mistral_api::responses::{
    ContentPart, CountInputTokensRequest, CreateResponseRequest, EasyInputMessage,
    EasyMessageContent, EasyRole, FunctionCallOutput, FunctionTool, FunctionToolCall, InputContent,
    InputItem, InputMessage, InputText, MessageRole, OutputItem, ReasoningConfig, ReasoningEffort,
    ResponseInput, ResponseStreamEvent, ResponseTool, ToolChoice, ToolChoiceMode, Truncation,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Map, Value, json};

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

fn response_json() -> Value {
    json!({
        "id": "resp_01",
        "object": "response",
        "created_at": 1_765_000_000.0,
        "model": "mistral-large-latest",
        "status": "completed",
        "parallel_tool_calls": true,
        "tool_choice": "auto",
        "tools": [{"type": "function", "name": "get_weather", "description": "Get weather"}],
        "output": [
            {
                "type": "reasoning",
                "id": "rs_01",
                "summary": [{"type": "summary_text", "text": "thinking"}],
                "content": [{"type": "reasoning_text", "text": "let me think"}],
                "status": "completed"
            },
            {
                "type": "message",
                "id": "msg_01",
                "role": "assistant",
                "status": "completed",
                "content": [
                    {
                        "type": "output_text",
                        "text": "It is sunny.",
                        "annotations": [
                            {"type": "url_citation", "start_index": 0, "end_index": 3, "title": "Sky", "url": "https://example.com/sky"}
                        ]
                    }
                ]
            },
            {
                "type": "function_call",
                "id": "fc_01",
                "call_id": "call_01",
                "name": "get_weather",
                "arguments": "{\"city\":\"Paris\"}",
                "status": "completed"
            }
        ],
        "usage": {
            "input_tokens": 12,
            "input_tokens_details": {"cached_tokens": 4, "cache_write_tokens": 2},
            "output_tokens": 7,
            "output_tokens_details": {"reasoning_tokens": 3}
        },
        "service_tier": "default",
        "prompt_cache_retention": "24h",
        "future_field": {"nested": true}
    })
}

fn full_request() -> CreateResponseRequest {
    let mut req = CreateResponseRequest::new(
        "mistral-large-latest",
        ResponseInput::items(vec![
            InputItem::EasyMessage(EasyInputMessage {
                content: EasyMessageContent::Text("Hi".to_owned()),
                role: EasyRole::User,
                phase: Nullable::Absent,
                item_type: None,
                extra: Map::new(),
            }),
            InputItem::Message(InputMessage {
                content: vec![InputContent::Text(InputText {
                    text: "with parts".to_owned(),
                    prompt_cache_breakpoint: Nullable::Absent,
                    content_type: None,
                    extra: Map::new(),
                })],
                role: MessageRole::Developer,
                status: Nullable::Absent,
                item_type: None,
                extra: Map::new(),
            }),
            InputItem::FunctionCallOutput(FunctionCallOutput {
                output: EasyMessageContent::Text("22C".to_owned()),
                call_id: "call_01".to_owned(),
                id: Nullable::Absent,
                caller: Nullable::Absent,
                name: Nullable::Absent,
                namespace: Nullable::Absent,
                status: Nullable::Absent,
                item_type: None,
                extra: Map::new(),
            }),
        ]),
    );
    req.instructions = Nullable::Value("Be brief.".to_owned());
    req.parallel_tool_calls = Some(true);
    req.truncation = Some(Truncation::Disabled);
    req.tools = Some(vec![ResponseTool::Function(FunctionTool {
        name: "get_weather".to_owned(),
        parameters: Nullable::Value(json!({"type": "object"}).as_object().unwrap().clone()),
        strict: Nullable::Value(true),
        allowed_callers: Nullable::Absent,
        async_: Nullable::Absent,
        defer_loading: Nullable::Absent,
        description: Nullable::Value("Get weather".to_owned()),
        output_schema: Nullable::Absent,
        tool_type: None,
        extra: Map::new(),
    })]);
    req.tool_choice = Some(ToolChoice::Mode(ToolChoiceMode::Auto));
    req.reasoning = Nullable::Value(ReasoningConfig {
        effort: Nullable::Value(ReasoningEffort::High),
        extra: Map::new(),
    });
    req.max_output_tokens = Nullable::Value(128);
    req.temperature = Nullable::Value(0.2);
    req.top_p = Nullable::Value(0.9);
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert("team".to_owned(), "sdk".to_owned());
    req.metadata = Nullable::Value(metadata);
    req.prompt_cache_key = Nullable::Value("cache-1".to_owned());
    req.max_tool_calls = Nullable::Value(2);
    req.extra.insert("custom_field".to_owned(), json!(42));
    req
}

#[tokio::test]
async fn create_posts_json_and_decodes_the_response_object() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let resp = client(&stub.base_url())
        .responses()
        .create(&full_request(), &RequestOptions::default())
        .await
        .unwrap();

    assert_eq!(resp.id.as_deref(), Some("resp_01"));
    assert_eq!(resp.object.as_deref(), Some("response"));
    assert_eq!(resp.model.as_deref(), Some("mistral-large-latest"));
    assert_eq!(
        resp.status,
        Nullable::Value(mistral_api::responses::ResponseStatus::Completed)
    );
    assert_eq!(resp.output.len(), 3);
    assert!(matches!(&resp.output[0], OutputItem::Reasoning(r) if r.id == "rs_01"));
    match &resp.output[1] {
        OutputItem::Message(msg) => {
            assert_eq!(msg.id, "msg_01");
            assert_eq!(msg.status, mistral_api::responses::ItemStatus::Completed);
            assert_eq!(msg.content.len(), 1);
        }
        other => panic!("expected message, got {other:?}"),
    }
    assert!(
        matches!(&resp.output[2], OutputItem::FunctionCall(fc) if fc.call_id == "call_01" && fc.name == "get_weather")
    );
    let usage = match &resp.usage {
        Nullable::Value(usage) => usage,
        other => panic!("expected usage, got {other:?}"),
    };
    assert_eq!(usage.input_tokens, Some(12));
    assert_eq!(
        usage
            .input_tokens_details
            .as_ref()
            .and_then(|d| d.cached_tokens),
        Some(4)
    );
    assert_eq!(
        usage
            .output_tokens_details
            .as_ref()
            .and_then(|d| d.reasoning_tokens),
        Some(3)
    );
    assert_eq!(
        resp.extra.get("future_field"),
        Some(&json!({"nested": true}))
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/responses");
    assert_ne!(reqs[0].header("accept"), Some("text/event-stream"));
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["instructions"], json!("Be brief."));
    assert_eq!(body["parallel_tool_calls"], json!(true));
    assert_eq!(body["truncation"], json!("disabled"));
    assert_eq!(body["tools"][0]["type"], json!("function"));
    assert_eq!(body["tools"][0]["name"], json!("get_weather"));
    assert_eq!(body["tool_choice"], json!("auto"));
    assert_eq!(body["reasoning"]["effort"], json!("high"));
    assert_eq!(body["max_output_tokens"], json!(128));
    assert_eq!(body["temperature"], json!(0.2));
    assert_eq!(body["metadata"]["team"], json!("sdk"));
    assert_eq!(body["custom_field"], json!(42));
    assert!(body.get("stream").is_none(), "create never streams: {body}");
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[0]["type"], json!("message"));
    assert_eq!(input[0]["content"], json!("Hi"));
    assert_eq!(input[0]["role"], json!("user"));
    assert_eq!(input[1]["content"][0]["type"], json!("input_text"));
    assert_eq!(input[1]["role"], json!("developer"));
    assert_eq!(input[2]["type"], json!("function_call_output"));
    assert_eq!(input[2]["output"], json!("22C"));
    assert_eq!(input[2]["call_id"], json!("call_01"));
}

#[tokio::test]
async fn create_rejects_extra_key_colliding_with_a_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = CreateResponseRequest::new("m", ResponseInput::text("hi"));
    req.extra.insert("model".to_owned(), json!("x"));
    let err = client(&stub.base_url())
        .responses()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let mut req = CreateResponseRequest::new("m", ResponseInput::text("hi"));
    req.extra.insert("stream".to_owned(), json!(true));
    let err = client(&stub.base_url())
        .responses()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn non_finite_temperature_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let mut req = CreateResponseRequest::new("m", ResponseInput::text("hi"));
    req.temperature = Nullable::Value(f64::NAN);
    let err = client(&stub.base_url())
        .responses()
        .create(&req, &RequestOptions::default())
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
async fn stream_injects_stream_true_and_decodes_events_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        br#"data: {"event":"response.created","data":{"type":"response.created","sequence_number":1,"response":{"id":"resp_1","object":"response","status":"in_progress"}}}

"#.to_vec(),
        br#"data: {"event":"response.output_item.added","data":{"type":"response.output_item.added","sequence_number":2,"output_index":0,"item":{"type":"message","id":"msg_1","role":"assistant","status":"in_progress","content":[]}}}

"#.to_vec(),
        br#"data: {"event":"response.output_text.delta","data":{"type":"response.output_text.delta","sequence_number":3,"item_id":"msg_1","output_index":0,"content_index":0,"delta":"Hel","logprobs":[{"token":"Hel","logprob":-0.1,"top_logprobs":[{"token":"Hi","logprob":-2.0}]}]}}

"#.to_vec(),
        br#"data: {"event":"response.function_call_arguments.delta","data":{"type":"response.function_call_arguments.delta","sequence_number":4,"item_id":"fc_1","output_index":1,"delta":"{\"city\""}}

"#.to_vec(),
        br#"data: {"event":"response.function_call_arguments.done","data":{"type":"response.function_call_arguments.done","sequence_number":5,"item_id":"fc_1","output_index":1,"arguments":"{\"city\":\"Paris\"}"}}

"#.to_vec(),
        br#"data: {"event":"response.content_part.added","data":{"type":"response.content_part.added","sequence_number":6,"item_id":"msg_1","output_index":0,"content_index":0,"part":{"type":"output_text","text":"Hello","annotations":[]}}}

"#.to_vec(),
        br#"data: {"event":"response.completed","data":{"type":"response.completed","sequence_number":7,"response":{"id":"resp_1","object":"response","status":"completed"}}}

"#.to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .responses()
        .stream(
            &CreateResponseRequest::new("mistral-large-latest", ResponseInput::text("hi")),
            &StreamOptions::default(),
        )
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("response.created"));
    assert!(
        matches!(&first.data, ResponseStreamEvent::Created(ev) if ev.sequence_number == Some(1) && ev.response.as_ref().and_then(|r| r.id.as_deref()) == Some("resp_1"))
    );

    let second = stream.next().await.unwrap().unwrap();
    assert!(
        matches!(&second.data, ResponseStreamEvent::OutputItemAdded(ev) if ev.output_index == Some(0) && matches!(&ev.item, Some(OutputItem::Message(m)) if m.id == "msg_1"))
    );

    let third = stream.next().await.unwrap().unwrap();
    match &third.data {
        ResponseStreamEvent::OutputTextDelta(ev) => {
            assert_eq!(ev.delta.as_deref(), Some("Hel"));
            assert_eq!(ev.logprobs.len(), 1);
            assert_eq!(ev.logprobs[0].token.as_deref(), Some("Hel"));
            assert_eq!(ev.logprobs[0].logprob, Some(-0.1));
        }
        other => panic!("expected OutputTextDelta, got {other:?}"),
    }

    let fourth = stream.next().await.unwrap().unwrap();
    assert!(
        matches!(&fourth.data, ResponseStreamEvent::FunctionCallArgumentsDelta(ev) if ev.delta.as_deref() == Some("{\"city\""))
    );
    let fifth = stream.next().await.unwrap().unwrap();
    assert!(
        matches!(&fifth.data, ResponseStreamEvent::FunctionCallArgumentsDone(ev) if ev.arguments.as_deref() == Some("{\"city\":\"Paris\"}"))
    );
    let sixth = stream.next().await.unwrap().unwrap();
    match &sixth.data {
        ResponseStreamEvent::ContentPartAdded(ev) => {
            assert!(matches!(&ev.part, Some(ContentPart::OutputText(t)) if t.text == "Hello"));
        }
        other => panic!("expected ContentPartAdded, got {other:?}"),
    }
    let seventh = stream.next().await.unwrap().unwrap();
    assert!(
        matches!(&seventh.data, ResponseStreamEvent::Completed(ev) if ev.response.as_ref().map(|r| r.status.clone()) == Some(Nullable::Value(mistral_api::responses::ResponseStatus::Completed)))
    );
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/responses");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["input"], json!("hi"));
}

#[tokio::test]
async fn unknown_stream_event_is_kept_as_raw_value() {
    let frames: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"response.custom\",\"data\":{\"type\":\"response.custom\",\"x\":1}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .responses()
        .stream(
            &CreateResponseRequest::new("m", ResponseInput::text("hi")),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let frame = stream.next().await.unwrap().unwrap();
    match frame.data {
        ResponseStreamEvent::Unknown(value) => {
            assert_eq!(value["type"], json!("response.custom"));
            assert_eq!(value["x"], json!(1));
        }
        other => panic!("expected Unknown, got {other:?}"),
    }
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn count_input_tokens_posts_to_the_input_tokens_path() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"input_tokens": 42, "object": "response.input_tokens", "future": 1}),
    )])
    .await;
    let mut req =
        CountInputTokensRequest::new("mistral-large-latest", ResponseInput::text("hi there"));
    req.instructions = Nullable::Value("Be brief.".to_owned());
    req.tool_choice = Some(ToolChoice::Function {
        name: "get_weather".to_owned(),
    });
    let resp = client(&stub.base_url())
        .responses()
        .count_input_tokens(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.input_tokens, Some(42));
    assert_eq!(resp.object.as_deref(), Some("response.input_tokens"));
    assert_eq!(resp.extra.get("future"), Some(&json!(1)));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/responses/input_tokens");
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["input"], json!("hi there"));
    assert_eq!(body["instructions"], json!("Be brief."));
    assert_eq!(
        body["tool_choice"],
        json!({"type": "function", "name": "get_weather"})
    );
    assert!(body.get("stream").is_none());
    assert!(body.get("temperature").is_none());
}

#[tokio::test]
async fn response_object_round_trips_through_json() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let resp = client(&stub.base_url())
        .responses()
        .create(
            &CreateResponseRequest::new("m", ResponseInput::text("hi")),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let encoded = serde_json::to_value(&resp).unwrap();
    let decoded: mistral_api::responses::ResponseObject =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(resp, decoded);
    assert_eq!(encoded["future_field"], json!({"nested": true}));
    assert_eq!(encoded["output"][0]["type"], json!("reasoning"));
    assert_eq!(
        encoded["output"][1]["content"][0]["annotations"][0]["type"],
        json!("url_citation")
    );
    assert_eq!(encoded["output"][2]["type"], json!("function_call"));
    assert_eq!(encoded["tools"][0]["type"], json!("function"));
}

#[tokio::test]
async fn input_items_serialize_with_their_type_tags() {
    let req = CreateResponseRequest::new(
        "m",
        ResponseInput::items(vec![
            InputItem::FunctionToolCall(FunctionToolCall {
                arguments: "{}".to_owned(),
                call_id: "call_9".to_owned(),
                name: "f".to_owned(),
                id: Nullable::Absent,
                async_: Nullable::Value(true),
                caller: Nullable::Absent,
                namespace: Nullable::Absent,
                status: Nullable::Absent,
                item_type: None,
                extra: Map::new(),
            }),
            InputItem::Unknown(json!({"type": "web_search", "q": "x"})),
        ]),
    );
    let body = serde_json::to_value(&req).unwrap();
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[0]["type"], json!("function_call"));
    assert_eq!(input[0]["async"], json!(true));
    assert_eq!(input[0]["call_id"], json!("call_9"));
    assert_eq!(input[1], json!({"type": "web_search", "q": "x"}));
}
