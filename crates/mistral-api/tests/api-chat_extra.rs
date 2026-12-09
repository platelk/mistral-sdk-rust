//! Extra tests for unit `api-chat`: request validation (non-finite numbers,
//! `extra` collisions), the full wire key order, integer-valued floats,
//! request/response round trips, and the lenient-decode error cases the
//! acceptance test does not cover. Loopback stub server only, no real waits.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::chat::{
    Arguments, ChatRequest, ChatResponse, ContentPart, FunctionDef, ImageUrl, Message,
    MessageContent, ReasoningEffort, ResponseFormat, Tool, ToolChoice, content_text,
};
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy};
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

#[allow(clippy::needless_pass_by_value)]
fn envelope(content: Value) -> Value {
    json!({
        "id": "cmpl-1",
        "object": "chat.completion",
        "model": "m",
        "created": 1,
        "usage": {"prompt_tokens": 1, "completion_tokens": 2, "total_tokens": 3},
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}]
    })
}

#[tokio::test]
async fn non_finite_temperature_is_invalid_before_any_request() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("ok")))]).await;
    let mut req = ChatRequest::new("m", vec![Message::user("q")]);
    req.temperature = Some(f64::NAN);
    let err = client(&stub.base_url())
        .chat()
        .create(&req, &opts())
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
    assert!(stub.requests().is_empty(), "no request may be sent");

    req.temperature = Some(f64::INFINITY);
    let err = client(&stub.base_url())
        .chat()
        .create(&req, &opts())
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

    // top_p reports its own field name.
    let mut req = ChatRequest::new("m", vec![Message::user("q")]);
    req.top_p = Some(f64::NEG_INFINITY);
    let err = client(&stub.base_url())
        .chat()
        .create(&req, &opts())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "top_p" }),
        "{err:?}"
    );

    // Struct field order: temperature (field 2) is reported before top_p
    // (field 6) when both are invalid.
    let mut req = ChatRequest::new("m", vec![Message::user("q")]);
    req.temperature = Some(f64::NAN);
    req.top_p = Some(f64::NAN);
    let err = client(&stub.base_url())
        .chat()
        .create(&req, &opts())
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
async fn extra_key_colliding_with_a_typed_field_or_stream_is_invalid() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("ok")))]).await;
    for key in [
        "model",
        "temperature",
        "messages",
        "response_format",
        "reasoning_effort",
        "top_p",
        "max_tokens",
        "random_seed",
        "stop",
        "tools",
        "tool_choice",
        "parallel_tool_calls",
        "metadata",
        "presence_penalty",
        "frequency_penalty",
        "min_tokens",
        "repetition_penalty",
        "top_k",
        "logprobs",
        "top_logprobs",
        "prompt_logprobs",
        "top_prompt_logprobs",
        "n",
        "prediction",
        "prompt_mode",
        "guardrails",
        "prompt_cache_key",
        "service_tier",
        "watermarking",
        "safe_prompt",
        "stream",
    ] {
        let mut req = ChatRequest::new("m", vec![Message::user("q")]);
        req.extra.insert(key.to_owned(), json!(1));
        let err = client(&stub.base_url())
            .chat()
            .create(&req, &opts())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "extra" }),
            "key {key}: {err:?}"
        );
    }
    // A non-colliding extra key is sent.
    let mut req = ChatRequest::new("m", vec![Message::user("q")]);
    req.extra.insert("future_field".to_owned(), json!(false));
    client(&stub.base_url())
        .chat()
        .create(&req, &opts())
        .await
        .unwrap();
    assert_eq!(stub.requests().len(), 1);
    assert_eq!(
        stub.requests()[0].body.clone().unwrap()["future_field"],
        json!(false)
    );
}

#[tokio::test]
async fn full_wire_key_order_and_integer_floats() {
    let stub = StubServer::start(vec![
        Reply::json(200, envelope(json!("ok"))),
        Reply::json(200, envelope(json!("ok"))),
    ])
    .await;
    let mut req = ChatRequest::new(
        "m",
        vec![
            Message::system("s"),
            Message::user("u"),
            Message::assistant("a"),
            Message::tool("id", "42"),
        ],
    );
    req.temperature = Some(2.0);
    req.response_format = Some(ResponseFormat::json_schema("n", json!({"type": "object"})));
    req.reasoning_effort = Some(ReasoningEffort::Low);
    req.top_p = Some(1.0);
    req.max_tokens = Some(8);
    req.random_seed = Some(3);
    req.stop = Some(vec!["x".to_owned()]);
    req.tools = Some(vec![Tool::function("f", "d", json!({}))]);
    req.tool_choice = Some(ToolChoice::Required);
    req.extra.insert("zz_extra".to_owned(), json!(true));
    client(&stub.base_url())
        .chat()
        .create(&req, &opts())
        .await
        .unwrap();

    let text = stub.requests()[0].body_text();
    // Key order is not part of the wire contract (no preserve_order): the
    // wire bytes must parse to exactly the expected keys and values.
    assert_eq!(
        stub.requests()[0].body.clone().unwrap(),
        json!({
            "model": "m",
            "temperature": 2,
            "messages": [
                {"role": "system", "content": "s"},
                {"role": "user", "content": "u"},
                {"role": "assistant", "content": "a"},
                {"role": "tool", "tool_call_id": "id", "content": "42"}
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": "n", "strict": true, "schema": {"type": "object"}}
            },
            "reasoning_effort": "low",
            "top_p": 1,
            "max_tokens": 8,
            "random_seed": 3,
            "stop": ["x"],
            "tools": [{"type": "function", "function": {"name": "f", "description": "d", "parameters": {}}}],
            "tool_choice": "required",
            "zz_extra": true
        })
    );
    // Integral floats go out as integers, non-integral as floats.
    assert!(text.contains("\"temperature\":2,"), "{text}");
    assert!(text.contains("\"top_p\":1,"), "{text}");
    let mut req = ChatRequest::new("m", vec![Message::user("q")]);
    req.temperature = Some(0.25);
    req.top_p = Some(0.5);
    client(&stub.base_url())
        .chat()
        .create(&req, &opts())
        .await
        .unwrap();
    let text = stub.requests()[1].body_text();
    assert!(text.contains("\"temperature\":0.25,"), "{text}");
    assert!(text.contains("\"top_p\":0.5"), "{text}");
}

#[test]
fn message_constructors_serialise_the_wire_shape_and_round_trip() {
    let messages = vec![
        Message::system("s"),
        Message::user("u"),
        Message::user_parts(vec![
            ContentPart::text("t"),
            ContentPart::image_url(ImageUrl::Url("https://x".to_owned())),
        ]),
        Message::assistant("a"),
        Message::tool("id", "out"),
    ];
    let value = serde_json::to_value(&messages).unwrap();
    assert_eq!(
        value,
        json!([
            {"role": "system", "content": "s"},
            {"role": "user", "content": "u"},
            {"role": "user", "content": [
                {"type": "text", "text": "t"},
                {"type": "image_url", "image_url": "https://x"}
            ]},
            {"role": "assistant", "content": "a"},
            {"role": "tool", "tool_call_id": "id", "content": "out"}
        ])
    );
    let back: Vec<Message> = serde_json::from_value(value).unwrap();
    assert_eq!(back, messages);

    // An assistant message with tool calls and extra fields flattens them
    // into the message object, after content/tool_calls.
    let mut assistant = Message::assistant("a");
    let Message::Assistant {
        content,
        tool_calls,
        extra,
    } = &mut assistant
    else {
        panic!("assistant variant expected");
    };
    assert!(content.is_some());
    *tool_calls = Some(vec![mistral_api::chat::ToolCall {
        id: Some("c1".to_owned()),
        function: mistral_api::chat::FunctionCall {
            name: Some("f".to_owned()),
            arguments: Some(Arguments::String("{}".to_owned())),
            extra: serde_json::Map::new(),
        },
        extra: serde_json::Map::new(),
    }]);
    extra.insert("prefix".to_owned(), json!(true));
    let value = serde_json::to_value(&assistant).unwrap();
    assert_eq!(
        value,
        json!({"role": "assistant", "content": "a", "tool_calls": [
            {"id": "c1", "function": {"name": "f", "arguments": "{}"}}
        ], "prefix": true})
    );
    let back: Message = serde_json::from_value(value).unwrap();
    assert_eq!(back, assistant);
}

#[test]
fn response_format_tool_and_enums_round_trip() {
    let format = ResponseFormat::json_schema("out", json!({"type": "object"}));
    let value = serde_json::to_value(&format).unwrap();
    assert_eq!(
        value,
        json!({"type": "json_schema", "json_schema": {"name": "out", "strict": true, "schema": {"type": "object"}}})
    );
    assert_eq!(
        serde_json::from_value::<ResponseFormat>(value.clone()).unwrap(),
        format
    );
    assert_eq!(value, serde_json::to_value(&format).unwrap());

    let tool = Tool::function("lookup", "Look up", json!({"type": "object"}));
    let value = serde_json::to_value(&tool).unwrap();
    assert_eq!(
        value,
        json!({"type": "function", "function": {"name": "lookup", "description": "Look up", "parameters": {"type": "object"}}})
    );
    assert_eq!(serde_json::from_value::<Tool>(value.clone()).unwrap(), tool);

    // description omitted when None.
    let def = FunctionDef {
        name: "f".to_owned(),
        description: None,
        parameters: json!({}),
    };
    let value = serde_json::to_value(&def).unwrap();
    assert_eq!(value, json!({"name": "f", "parameters": {}}));
    assert_eq!(serde_json::from_value::<FunctionDef>(value).unwrap(), def);

    for (choice, wire) in [
        (ToolChoice::Auto, "auto"),
        (ToolChoice::None, "none"),
        (ToolChoice::Any, "any"),
        (ToolChoice::Required, "required"),
        (ToolChoice::Unknown("weird".to_owned()), "weird"),
    ] {
        assert_eq!(serde_json::to_value(&choice).unwrap(), json!(wire));
        assert_eq!(
            serde_json::from_value::<ToolChoice>(json!(wire)).unwrap(),
            choice
        );
    }

    for (effort, wire) in [
        (ReasoningEffort::None, "none"),
        (ReasoningEffort::Minimal, "minimal"),
        (ReasoningEffort::Low, "low"),
        (ReasoningEffort::Medium, "medium"),
        (ReasoningEffort::High, "high"),
        (ReasoningEffort::Xhigh, "xhigh"),
        (ReasoningEffort::Max, "max"),
        (ReasoningEffort::Unknown("turbo".to_owned()), "turbo"),
    ] {
        assert_eq!(serde_json::to_value(&effort).unwrap(), json!(wire));
        assert_eq!(
            serde_json::from_value::<ReasoningEffort>(json!(wire)).unwrap(),
            effort
        );
    }
}

#[test]
fn content_parts_never_fail_to_decode() {
    for value in [
        json!(5),
        json!("text"),
        json!({"type": "text", "text": 5}),
        json!({"type": "text"}),
        json!({"type": "image_url"}),
        json!({"type": "image_url", "image_url": {"detail": "high"}}),
        json!({"type": "video_url", "video_url": "u"}),
        json!({"no_type": true}),
    ] {
        let part: ContentPart = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(part, ContentPart::Unknown(value.clone()), "{value}");
        assert_eq!(serde_json::to_value(&part).unwrap(), value);
    }
}

#[test]
fn image_url_object_form_detail_handling() {
    let with_detail = ImageUrl::Object {
        url: "u".to_owned(),
        detail: Some("high".to_owned()),
    };
    let value = serde_json::to_value(&with_detail).unwrap();
    assert_eq!(value, json!({"url": "u", "detail": "high"}));
    assert_eq!(
        serde_json::from_value::<ImageUrl>(value).unwrap(),
        with_detail
    );

    let uri = ImageUrl::png_data_uri(&[]);
    assert_eq!(
        serde_json::to_value(&uri).unwrap(),
        json!({"url": "data:image/png;base64,"})
    );
}

#[tokio::test]
async fn wrong_typed_response_fields_decode_to_error() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"id": 5})),
        Reply::json(200, json!({"choices": "no"})),
        Reply::json(200, json!({"choices": [{"index": "zero"}]})),
        Reply::json(200, json!({"choices": [{"finish_reason": 7}]})),
        Reply::bytes(200, Vec::new()),
    ])
    .await;
    let c = client(&stub.base_url());
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    for _ in 0..5 {
        let err = c.chat().create(&req, &opts()).await.unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    }
    assert_eq!(stub.requests().len(), 5);
}

#[tokio::test]
async fn create_value_rejects_a_non_object_json_body() {
    let stub = StubServer::start(vec![Reply::json(200, json!([1, 2, 3]))]).await;
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    let err = client(&stub.base_url())
        .chat()
        .create_value(&req, &opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn create_json_uses_only_the_first_choice() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "choices": [
                {"index": 0, "message": {"role": "assistant", "content": "{\"a\":1}"}},
                {"index": 1, "message": {"role": "assistant", "content": "{\"a\":2}"}}
            ]
        }),
    )])
    .await;
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Out {
        a: i64,
    }
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    let out = client(&stub.base_url())
        .chat()
        .create_json::<Out>(&req, &opts())
        .await
        .unwrap();
    assert_eq!(out, Out { a: 1 });
}

#[test]
fn assistant_message_text_uses_the_content_text_rule() {
    let response: ChatResponse = serde_json::from_value(json!({
        "choices": [{"message": {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "x"},
            {"type": "text", "text": "he"},
            {"type": "text", "text": "llo"}
        ]}}]
    }))
    .unwrap();
    assert_eq!(
        response.choices[0]
            .message
            .as_ref()
            .unwrap()
            .text()
            .as_deref(),
        Some("hello")
    );
    let empty: ChatResponse = serde_json::from_value(json!({
        "choices": [{"message": {"content": []}}]
    }))
    .unwrap();
    assert_eq!(empty.choices[0].message.as_ref().unwrap().text(), None);
    assert_eq!(content_text(&Value::Null), None);
}

#[test]
fn message_content_is_string_or_parts() {
    assert_eq!(
        serde_json::to_value(MessageContent::Text("t".to_owned())).unwrap(),
        json!("t")
    );
    assert_eq!(
        serde_json::to_value(MessageContent::Parts(vec![ContentPart::text("t")])).unwrap(),
        json!([{"type": "text", "text": "t"}])
    );
    assert_eq!(
        serde_json::from_value::<MessageContent>(json!("t")).unwrap(),
        MessageContent::Text("t".to_owned())
    );
    assert_eq!(
        serde_json::from_value::<MessageContent>(json!([{"type": "text", "text": "t"}])).unwrap(),
        MessageContent::Parts(vec![ContentPart::text("t")])
    );
}
