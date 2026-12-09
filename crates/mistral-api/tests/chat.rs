//! Acceptance tests for unit `api-chat`: `POST /v1/chat/completions` request
//! wire shape (hm-llm body order), lenient response decoding, open enums,
//! `create_json` / `create_value`, and hm-llm's `content_text` rule.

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

use mistral_api::chat::{
    Arguments, ChatRequest, ChatResponse, ContentPart, FinishReason, ImageUrl, Message,
    ReasoningEffort, ResponseFormat, Tool, ToolChoice, content_text,
};
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

fn opts() -> RequestOptions {
    RequestOptions::default()
}

/// A real-shaped `/v1/chat/completions` response.
fn envelope(content: Value) -> Value {
    json!({
        "id": "cmpl-e5cc70bb28c444948073e77776eb30ef",
        "object": "chat.completion",
        "model": "mistral-small-latest",
        "created": 1_702_256_327,
        "usage": {"prompt_tokens": 16, "completion_tokens": 34, "total_tokens": 50},
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content, "tool_calls": null, "prefix": false},
            "finish_reason": "stop"
        }]
    })
}

#[tokio::test]
async fn create_sends_hm_llm_body_in_order() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("{}")))]).await;
    let png = [0x89_u8, b'P', b'N', b'G'];
    let schema = json!({"type": "object", "properties": {"a": {"type": "integer"}}});
    let mut req = ChatRequest::new(
        "mistral-small-latest",
        vec![
            Message::system("sys"),
            Message::user_parts(vec![
                ContentPart::text("look"),
                ContentPart::image_url(ImageUrl::png_data_uri(&png)),
            ]),
        ],
    );
    req.temperature = Some(0.0);
    req.response_format = Some(ResponseFormat::json_schema("out", schema.clone()));
    req.reasoning_effort = Some(ReasoningEffort::High);
    client(&stub.base_url(), 0)
        .chat()
        .create(&req, &opts())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/chat/completions");
    let text = reqs[0].body_text();
    // Key order is not part of the wire contract (no preserve_order): the
    // wire bytes must parse to exactly the expected keys and values.
    let expected = json!({
        "model": "mistral-small-latest",
        "temperature": 0,
        "messages": [
            {"role": "system", "content": "sys"},
            {"role": "user", "content": [
                {"type": "text", "text": "look"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw=="}}
            ]}
        ],
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "out", "strict": true, "schema": schema}
        },
        "reasoning_effort": "high"
    });
    assert_eq!(
        serde_json::from_slice::<Value>(&reqs[0].body_raw).unwrap(),
        expected
    );
    assert_eq!(reqs[0].body.clone().unwrap(), expected);
    // An integral temperature goes out as an integer, as hm-llm sent it
    // (position-independent: `,` or `}` may follow the value).
    assert!(
        text.contains("\"temperature\":0,") || text.contains("\"temperature\":0}"),
        "{text}"
    );
    // The system message keeps its keys and values (parsed, not byte order).
    assert_eq!(
        reqs[0].body.clone().unwrap()["messages"][0],
        json!({"role": "system", "content": "sys"}),
        "{text}"
    );
    assert!(!text.contains("\"stream\""), "{text}");
}

#[test]
fn png_data_uri_is_standard_base64_object_form() {
    let uri = ImageUrl::png_data_uri(&[0xff, 0xfe, 0xfd]);
    assert_eq!(
        serde_json::to_value(&uri).unwrap(),
        json!({"url": "data:image/png;base64,//79"})
    );
    assert_eq!(
        serde_json::to_value(ImageUrl::Url("https://x/y.png".to_owned())).unwrap(),
        json!("https://x/y.png")
    );
}

#[tokio::test]
async fn minimal_request_omits_every_optional_field() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("hi")))]).await;
    let req = ChatRequest::new("m", vec![Message::user("hello")]);
    client(&stub.base_url(), 0)
        .chat()
        .create(&req, &opts())
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body.clone().unwrap(),
        json!({"model": "m", "messages": [{"role": "user", "content": "hello"}]})
    );
}

#[tokio::test]
async fn optional_fields_and_extra_serialise() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("hi")))]).await;
    let mut req = ChatRequest::new(
        "m",
        vec![
            Message::user("q"),
            Message::assistant("a"),
            Message::tool("call_1", "42"),
        ],
    );
    req.temperature = Some(0.7);
    req.top_p = Some(0.5);
    req.max_tokens = Some(64);
    req.random_seed = Some(7);
    req.stop = Some(vec!["END".to_owned()]);
    req.tools = Some(vec![Tool::function(
        "lookup",
        "Look a thing up",
        json!({"type": "object"}),
    )]);
    req.tool_choice = Some(ToolChoice::Auto);
    req.safe_prompt = Some(true);
    req.extra.insert("future_field".to_owned(), json!(true));
    client(&stub.base_url(), 0)
        .chat()
        .create(&req, &opts())
        .await
        .unwrap();
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["temperature"], json!(0.7));
    assert_eq!(body["top_p"], json!(0.5));
    assert_eq!(body["max_tokens"], json!(64));
    assert_eq!(body["random_seed"], json!(7));
    assert_eq!(body["stop"], json!(["END"]));
    assert_eq!(
        body["tools"],
        json!([{"type": "function", "function": {
            "name": "lookup", "description": "Look a thing up", "parameters": {"type": "object"}
        }}])
    );
    assert_eq!(body["tool_choice"], json!("auto"));
    assert_eq!(body["safe_prompt"], json!(true));
    assert_eq!(body["future_field"], json!(true));
    assert_eq!(
        body["messages"],
        json!([
            {"role": "user", "content": "q"},
            {"role": "assistant", "content": "a"},
            {"role": "tool", "tool_call_id": "call_1", "content": "42"}
        ])
    );
}

#[tokio::test]
async fn create_decodes_a_real_response_and_keeps_extra() {
    let mut env = envelope(json!("Hello!"));
    env["x_new_field"] = json!({"k": 1});
    let stub = StubServer::start(vec![Reply::json(200, env)]).await;
    let resp: ChatResponse = client(&stub.base_url(), 0)
        .chat()
        .create(&ChatRequest::new("m", vec![Message::user("hi")]), &opts())
        .await
        .unwrap();
    assert_eq!(
        resp.id.as_deref(),
        Some("cmpl-e5cc70bb28c444948073e77776eb30ef")
    );
    assert_eq!(resp.model.as_deref(), Some("mistral-small-latest"));
    assert_eq!(resp.created, Some(1_702_256_327));
    let usage = resp.usage.clone().unwrap();
    assert_eq!(usage.prompt_tokens, Some(16));
    assert_eq!(usage.total_tokens, Some(50));
    assert_eq!(resp.extra["x_new_field"], json!({"k": 1}));
    let choice = &resp.choices[0];
    assert_eq!(choice.index, Some(0));
    assert_eq!(choice.finish_reason, Some(FinishReason::Stop));
    let message = choice.message.as_ref().unwrap();
    assert_eq!(message.text().as_deref(), Some("Hello!"));
    assert_eq!(message.extra["prefix"], json!(false));
}

#[test]
fn response_decoding_is_lenient() {
    let empty: ChatResponse = serde_json::from_value(json!({})).unwrap();
    assert!(empty.id.is_none() && empty.usage.is_none() && empty.choices.is_empty());
    let sparse: ChatResponse = serde_json::from_value(json!({
        "choices": [{}],
        "usage": {"prompt_tokens": "many", "completion_tokens": -1, "total_tokens": null}
    }))
    .unwrap();
    assert!(sparse.choices[0].message.is_none());
    assert!(sparse.choices[0].finish_reason.is_none());
    let usage = sparse.usage.unwrap();
    assert_eq!(
        (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.total_tokens
        ),
        (None, None, None)
    );
}

#[test]
fn open_enums_round_trip_unknown_values() {
    let reason: FinishReason = serde_json::from_value(json!("brand_new")).unwrap();
    assert_eq!(reason, FinishReason::Unknown("brand_new".to_owned()));
    assert_eq!(serde_json::to_value(&reason).unwrap(), json!("brand_new"));
    let known: FinishReason = serde_json::from_value(json!("tool_calls")).unwrap();
    assert_eq!(known, FinishReason::ToolCalls);
    assert_eq!(
        serde_json::from_value::<FinishReason>(json!("model_length")).unwrap(),
        FinishReason::ModelLength
    );

    let effort = ReasoningEffort::Unknown("turbo".to_owned());
    assert_eq!(serde_json::to_value(&effort).unwrap(), json!("turbo"));
    assert_eq!(
        serde_json::to_value(ReasoningEffort::Xhigh).unwrap(),
        json!("xhigh")
    );
    assert_eq!(
        serde_json::from_value::<ReasoningEffort>(json!("minimal")).unwrap(),
        ReasoningEffort::Minimal
    );
}

#[test]
fn content_parts_decode_and_unknown_parts_round_trip_unchanged() {
    let audio = json!({"type": "input_audio", "input_audio": {"data": "AAA", "format": "wav"}});
    let part: ContentPart = serde_json::from_value(audio.clone()).unwrap();
    assert_eq!(part, ContentPart::Unknown(audio.clone()));
    assert_eq!(serde_json::to_value(&part).unwrap(), audio);

    let text: ContentPart = serde_json::from_value(json!({"type": "text", "text": "t"})).unwrap();
    assert_eq!(text, ContentPart::text("t"));
    let url: ContentPart =
        serde_json::from_value(json!({"type": "image_url", "image_url": "https://x"})).unwrap();
    assert_eq!(
        url,
        ContentPart::image_url(ImageUrl::Url("https://x".to_owned()))
    );
    let obj: ContentPart = serde_json::from_value(
        json!({"type": "image_url", "image_url": {"url": "https://x", "detail": "high"}}),
    )
    .unwrap();
    assert_eq!(
        obj,
        ContentPart::image_url(ImageUrl::Object {
            url: "https://x".to_owned(),
            detail: Some("high".to_owned()),
        })
    );
}

#[test]
fn tool_call_arguments_decode_as_string_or_object() {
    let resp: ChatResponse = serde_json::from_value(json!({"choices": [{
        "index": 0,
        "finish_reason": "tool_calls",
        "message": {"role": "assistant", "content": "", "tool_calls": [
            {"id": "a", "type": "function", "function": {"name": "f", "arguments": "{\"x\":1}"}},
            {"id": "b", "type": "function", "function": {"name": "g", "arguments": {"y": 2}}}
        ]}
    }]}))
    .unwrap();
    let calls = resp.choices[0]
        .message
        .as_ref()
        .unwrap()
        .tool_calls
        .clone()
        .unwrap();
    assert_eq!(calls[0].id.as_deref(), Some("a"));
    assert_eq!(calls[0].function.name.as_deref(), Some("f"));
    assert_eq!(
        calls[0].function.arguments,
        Some(Arguments::String("{\"x\":1}".to_owned()))
    );
    let Some(Arguments::Object(map)) = &calls[1].function.arguments else {
        panic!(
            "object arguments expected: {:?}",
            calls[1].function.arguments
        );
    };
    assert_eq!(map["y"], json!(2));
}

#[derive(Debug, PartialEq, serde::Deserialize)]
struct Out {
    a: i64,
}

#[tokio::test]
async fn create_json_parses_the_first_choice_text() {
    let stub = StubServer::start(vec![
        Reply::json(200, envelope(json!("{\"a\":1}"))),
        Reply::json(
            200,
            envelope(json!([
                {"type": "text", "text": "{\"a\":"},
                {"type": "thinking", "thinking": [{"type": "text", "text": "hmm"}]},
                {"type": "text", "text": "2}"}
            ])),
        ),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    assert_eq!(
        c.chat().create_json::<Out>(&req, &opts()).await.unwrap(),
        Out { a: 1 }
    );
    assert_eq!(
        c.chat().create_json::<Out>(&req, &opts()).await.unwrap(),
        Out { a: 2 }
    );
}

#[tokio::test]
async fn create_json_empty_and_undecodable_answers() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"choices": []})),
        Reply::json(200, json!({})),
        Reply::json(200, envelope(Value::Null)),
        Reply::json(
            200,
            envelope(json!([{"type": "image_url", "image_url": "u"}])),
        ),
        Reply::json(200, envelope(json!("not json"))),
        Reply::json(200, envelope(json!("{\"a\":\"str\"}"))),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    for _ in 0..4 {
        let err = c
            .chat()
            .create_json::<Out>(&req, &opts())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::EmptyResponse), "{err:?}");
    }
    for _ in 0..2 {
        let err = c
            .chat()
            .create_json::<Out>(&req, &opts())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    }
}

#[tokio::test]
async fn create_value_returns_the_raw_envelope() {
    let mut env = envelope(json!("x"));
    env["unexpected"] = json!([1, 2, 3]);
    env["usage"] = json!({"prompt_tokens": "weird"});
    let stub = StubServer::start(vec![
        Reply::json(200, env.clone()),
        Reply::bytes(200, b"not json".to_vec()),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    let value: Value = c.chat().create_value(&req, &opts()).await.unwrap();
    assert_eq!(value, env);
    let err = c.chat().create_value(&req, &opts()).await.unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[test]
fn content_text_is_the_hm_llm_rule() {
    assert_eq!(content_text(&json!("plain")).as_deref(), Some("plain"));
    assert_eq!(content_text(&json!("")).as_deref(), Some(""));
    assert_eq!(
        content_text(&json!([
            {"type": "text", "text": "a"},
            {"type": "thinking", "text": "skip"},
            {"text": "no type"},
            {"type": "text", "text": 5},
            {"type": "text", "text": "b"}
        ]))
        .as_deref(),
        Some("ab")
    );
    assert_eq!(content_text(&json!([])), None);
    assert_eq!(content_text(&json!([{"type": "text", "text": ""}])), None);
    assert_eq!(content_text(&json!([{"type": "image_url"}])), None);
    assert_eq!(content_text(&Value::Null), None);
    assert_eq!(content_text(&json!(3)), None);
    assert_eq!(content_text(&json!({"type": "text", "text": "x"})), None);
}

#[tokio::test]
async fn validation_error_maps_to_validation() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{"loc": ["body", "messages"], "msg": "field required", "type": "missing"}]}),
    )])
    .await;
    let err = client(&stub.base_url(), 3)
        .chat()
        .create(&ChatRequest::new("m", vec![]), &opts())
        .await
        .unwrap_err();
    let Error::Validation { detail, .. } = err else {
        panic!("expected Validation, got {err:?}");
    };
    assert_eq!(detail[0].msg, "field required");
    assert_eq!(stub.requests().len(), 1, "422 is never retried");
}

#[tokio::test]
async fn chat_is_safe_and_retries_server_errors_per_request_options() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, envelope(json!("ok"))),
        Reply::json(503, json!({})),
    ])
    .await;
    let c = client(&stub.base_url(), 1);
    let req = ChatRequest::new("m", vec![Message::user("q")]);
    let resp = c.chat().create(&req, &opts()).await.unwrap();
    assert_eq!(
        resp.choices[0].message.as_ref().unwrap().text().as_deref(),
        Some("ok")
    );
    assert_eq!(stub.requests().len(), 2);
    let no_retry = RequestOptions {
        max_retries: Some(0),
        ..RequestOptions::default()
    };
    let err = c.chat().create(&req, &no_retry).await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 503, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn assistant_tool_calls_and_parallel_tool_calls_serialize_and_guard_extra() {
    let stub = StubServer::start(vec![Reply::json(200, envelope(json!("done")))]).await;
    let c = client(&stub.base_url(), 0);
    let tc = mistral_api::chat::ToolCall {
        id: Some("call_1".into()),
        function: mistral_api::chat::FunctionCall {
            name: Some("get_card".into()),
            arguments: Some(mistral_api::chat::Arguments::String(
                "{\"id\":\"OGN-032\"}".into(),
            )),
            extra: serde_json::Map::new(),
        },
        extra: serde_json::Map::new(),
    };
    let mut req = ChatRequest::new(
        "mistral-large-latest",
        vec![
            Message::user("check OGN-032"),
            Message::assistant_tool_calls(None, vec![tc]),
            Message::tool("call_1", "{\"name\":\"Ravenborn Tome\"}"),
        ],
    );
    req.parallel_tool_calls = Some(true);
    c.chat().create(&req, &opts()).await.unwrap();

    let reqs = stub.requests();
    let sent = reqs[0].body.as_ref().unwrap();
    assert_eq!(sent["parallel_tool_calls"], json!(true));
    assert_eq!(sent["messages"][1]["role"], json!("assistant"));
    assert_eq!(sent["messages"][1]["tool_calls"][0]["id"], json!("call_1"));

    let mut dup = ChatRequest::new("m", vec![Message::user("hi")]);
    dup.extra.insert("parallel_tool_calls".into(), json!(false));
    let err = c.chat().create(&dup, &opts()).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));
}
