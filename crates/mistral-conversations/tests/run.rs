//! Contract tests for the client-side run loop (`mistral-conversations::run`,
//! feature `run`, port of client-python extra/run) against a stub server.
//! Deterministic: zero backoff base, no sleeps, loopback stub only.

#![cfg(feature = "run")]
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_lifetimes,
    clippy::elidable_lifetime_names,
    clippy::useless_format,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use futures_util::StreamExt;
use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_conversations::run::{
    DeferralReason, DeferredToolCallConfirmation, DeferredToolCallRejection,
    DeferredToolCallResponse, RunContext, RunError, RunInput, RunInputs, RunStreamItem, ToolSpec,
};
use mistral_conversations::{Conversations, Entry};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn conversations(base: &str) -> Conversations {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    Conversations::new(client)
}

fn weather_ctx() -> RunContext {
    let mut ctx = RunContext::new().with_model("mistral-large-latest");
    ctx.register_fn(
        ToolSpec::new(
            "get_weather",
            "Get the weather of a city",
            json!({"type":"object","properties":{"city":{"type":"string"}},"required":["city"]}),
        ),
        |args| async move { Ok(format!("sunny in {}", args["city"].as_str().unwrap_or("?"))) },
        false,
    );
    ctx
}

fn function_call_output(name: &str, args: &str) -> Value {
    json!({
        "type": "function.call",
        "object": "entry",
        "id": "fc1",
        "tool_call_id": "tc1",
        "name": name,
        "arguments": args,
    })
}

fn message_output(text: &str) -> Value {
    json!({
        "type": "message.output",
        "object": "entry",
        "id": "e1",
        "role": "assistant",
        "content": text,
    })
}

fn response(conversation_id: &str, outputs: Vec<Value>) -> Value {
    json!({
        "object": "conversation.response",
        "conversation_id": conversation_id,
        "outputs": outputs,
    })
}

#[tokio::test]
async fn run_executes_registered_tools_until_no_function_calls() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            response(
                "c1",
                vec![function_call_output("get_weather", r#"{"city":"Paris"}"#)],
            ),
        ),
        Reply::json(
            200,
            response("c1", vec![message_output("It is sunny in Paris.")]),
        ),
    ])
    .await;
    let mut ctx = weather_ctx();
    let result = conversations(&stub.base_url())
        .run(
            &mut ctx,
            RunInputs::text("Weather in Paris?"),
            &RequestOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(result.conversation_id.as_deref(), Some("c1"));
    assert_eq!(ctx.conversation_id.as_deref(), Some("c1"));
    assert_eq!(ctx.request_count, 2);
    assert_eq!(result.output_as_text().unwrap(), "It is sunny in Paris.");
    // The function call and its result are part of the output entries.
    assert!(
        result
            .output_entries
            .iter()
            .any(|entry| matches!(entry, Entry::FunctionCall(_)))
    );
    assert!(result.output_entries.iter().any(|entry| matches!(
        entry,
        Entry::FunctionResult(result) if result.result.as_deref() == Some("sunny in Paris")
    )));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v1/conversations");
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["tools"][0]["function"]["name"], json!("get_weather"));
    assert_eq!(reqs[1].path, "/v1/conversations/c1");
    let body: Value = serde_json::from_str(&reqs[1].body_text()).unwrap();
    assert_eq!(body["inputs"][0]["type"], json!("function.result"));
    assert_eq!(body["inputs"][0]["result"], json!("sunny in Paris"));
}

#[tokio::test]
async fn run_stops_with_deferred_when_tool_requires_confirmation() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        response("c9", vec![function_call_output("dangerous", r#"{"x":1}"#)]),
    )])
    .await;
    let mut ctx = RunContext::new().with_model("mistral-large-latest");
    ctx.register_fn(
        ToolSpec::new("dangerous", "needs confirmation", json!({"type":"object"})),
        |_args| async move { Ok("done".to_owned()) },
        true,
    );
    let error = conversations(&stub.base_url())
        .run(&mut ctx, RunInputs::text("go"), &RequestOptions::default())
        .await
        .unwrap_err();
    let RunError::Deferred(deferred) = error else {
        panic!("expected deferred, got {error:?}");
    };
    assert_eq!(deferred.conversation_id.as_deref(), Some("c9"));
    assert_eq!(deferred.deferred.len(), 1);
    assert_eq!(deferred.deferred[0].tool_name, "dangerous");
    assert_eq!(
        deferred.deferred[0].reason,
        DeferralReason::ConfirmationRequired
    );
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn run_continues_after_deferred_confirmation_and_rejection() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        response("c9", vec![message_output("ok")]),
    )])
    .await;
    let mut ctx = RunContext::new()
        .with_model("mistral-large-latest")
        .with_conversation_id("c9");
    ctx.register_fn(
        ToolSpec::new("dangerous", "needs confirmation", json!({"type":"object"})),
        |_args| async move { Ok("executed".to_owned()) },
        true,
    );
    let confirm = DeferredToolCallResponse::Confirmation(DeferredToolCallConfirmation {
        tool_call_id: "tc1".to_owned(),
        tool_name: "dangerous".to_owned(),
        function_call: mistral_conversations::FunctionCallEntry {
            tool_call_id: Some("tc1".to_owned()),
            name: Some("dangerous".to_owned()),
            arguments: Some(Value::String(r#"{"x":1}"#.to_owned())),
            ..Default::default()
        },
        override_args: None,
        deferral_reason: Some(DeferralReason::ConfirmationRequired),
    });
    let result = conversations(&stub.base_url())
        .run(
            &mut ctx,
            RunInputs::Items(vec![RunInput::Deferred(confirm)]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result.output_as_text().unwrap(), "ok");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/v1/conversations/c9");
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["inputs"][0]["result"], json!("executed"));
}

#[tokio::test]
async fn server_side_deferred_calls_become_allow_confirmations() {
    let mut call = function_call_output("remote_tool", r#"{"y":2}"#);
    call["confirmation_status"] = json!("pending");
    let stub = StubServer::start(vec![Reply::json(
        200,
        response("c7", vec![message_output("done")]),
    )])
    .await;
    let mut ctx = RunContext::new()
        .with_model("mistral-large-latest")
        .with_conversation_id("c7");
    let confirm = DeferredToolCallResponse::Confirmation(DeferredToolCallConfirmation {
        tool_call_id: "tc1".to_owned(),
        tool_name: "remote_tool".to_owned(),
        function_call: mistral_conversations::FunctionCallEntry {
            tool_call_id: Some("tc1".to_owned()),
            name: Some("remote_tool".to_owned()),
            arguments: Some(Value::String(r#"{"y":2}"#.to_owned())),
            ..Default::default()
        },
        override_args: None,
        deferral_reason: Some(DeferralReason::ServerSideConfirmationRequired),
    });
    let result = conversations(&stub.base_url())
        .run(
            &mut ctx,
            RunInputs::Items(vec![RunInput::Deferred(confirm)]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result.output_as_text().unwrap(), "done");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(
        body["tool_confirmations"][0],
        json!({"tool_call_id": "tc1", "confirmation": "allow"})
    );
}

#[tokio::test]
async fn rejection_becomes_a_function_result_entry() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        response("c8", vec![message_output("fine")]),
    )])
    .await;
    let mut ctx = RunContext::new()
        .with_model("mistral-large-latest")
        .with_conversation_id("c8");
    ctx.register_fn(
        ToolSpec::new("dangerous", "needs confirmation", json!({"type":"object"})),
        |_args| async move { Ok("executed".to_owned()) },
        true,
    );
    let reject = DeferredToolCallResponse::Rejection(DeferredToolCallRejection {
        tool_call_id: "tc1".to_owned(),
        message: "Rejected by user".to_owned(),
        deferral_reason: Some(DeferralReason::ConfirmationRequired),
    });
    let result = conversations(&stub.base_url())
        .run(
            &mut ctx,
            RunInputs::Items(vec![RunInput::Deferred(reject)]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result.output_as_text().unwrap(), "fine");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["inputs"][0]["result"], json!("Rejected by user"));
}

#[tokio::test]
async fn run_rejects_model_and_agent_together_and_neither() {
    let stub = StubServer::start(vec![]).await;
    let mut both = RunContext::new().with_model("m").with_agent_id("a");
    let error = conversations(&stub.base_url())
        .run(&mut both, RunInputs::text("hi"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(error, RunError::BothModelAndAgent));
    let mut neither = RunContext::new();
    let error = conversations(&stub.base_url())
        .run(
            &mut neither,
            RunInputs::text("hi"),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, RunError::NoModelOrAgent));
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn run_with_agent_updates_agent_tools_first() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"object":"agent","id":"ag1","tools":[{"type":"web_search"}]}),
        ),
        Reply::json(200, json!({"object":"agent","id":"ag1"})),
        Reply::json(200, response("c5", vec![message_output("hello")])),
    ])
    .await;
    let mut ctx = RunContext::new().with_agent_id("ag1");
    ctx.register_fn(
        ToolSpec::new("get_weather", "w", json!({"type":"object"})),
        |_args| async move { Ok("sunny".to_owned()) },
        false,
    );
    let result = conversations(&stub.base_url())
        .run(&mut ctx, RunInputs::text("hi"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(result.output_as_text().unwrap(), "hello");
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/agents/ag1");
    assert_eq!(reqs[1].method, "PATCH");
    let body: Value = serde_json::from_str(&reqs[1].body_text()).unwrap();
    assert_eq!(body["tools"][0]["type"], json!("web_search"));
    assert_eq!(body["tools"][1]["function"]["name"], json!("get_weather"));
    assert_eq!(reqs[2].path, "/v1/conversations");
    let body: Value = serde_json::from_str(&reqs[2].body_text()).unwrap();
    assert_eq!(body["agent_id"], json!("ag1"));
    assert!(body.get("tools").is_none());
}

#[tokio::test]
async fn run_stream_streams_events_and_ends_with_the_result() {
    let sse = vec![
        b"data: {\"event\":\"conversation.response.started\",\"data\":{\"type\":\"conversation.response.started\",\"conversation_id\":\"c3\"}}\n\n".to_vec(),
        b"data: {\"event\":\"function.call.delta\",\"data\":{\"type\":\"function.call.delta\",\"id\":\"fc1\",\"tool_call_id\":\"tc1\",\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\\\"Paris\\\"}\",\"output_index\":0}}\n\n".to_vec(),
        b"data: {\"event\":\"conversation.response.done\",\"data\":{\"type\":\"conversation.response.done\"}}\n\n".to_vec(),
    ];
    let sse2 = vec![
        b"data: {\"event\":\"conversation.response.started\",\"data\":{\"type\":\"conversation.response.started\",\"conversation_id\":\"c3\"}}\n\n".to_vec(),
        b"data: {\"event\":\"message.output.delta\",\"data\":{\"type\":\"message.output.delta\",\"id\":\"e1\",\"content\":\"sunny\",\"output_index\":0}}\n\n".to_vec(),
        b"data: {\"event\":\"conversation.response.done\",\"data\":{\"type\":\"conversation.response.done\"}}\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, sse).with_header("content-type", "text/event-stream"),
        Reply::chunks(200, sse2).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let ctx = weather_ctx();
    let stream = conversations(&stub.base_url())
        .run_stream(ctx, RunInputs::text("weather?"), &StreamOptions::default())
        .await
        .unwrap();
    let items: Vec<RunStreamItem> = stream.map(|item| item.unwrap()).collect().await;
    // 3 events + 1 function.result + 3 events + Done
    assert_eq!(items.len(), 8);
    assert!(
        matches!(&items[3], RunStreamItem::FunctionResult(event) if event.result == "sunny in Paris" && event.tool_call_id == "tc1")
    );
    let Some(RunStreamItem::Done(result)) = items.last() else {
        panic!("last item must be Done");
    };
    assert_eq!(result.conversation_id.as_deref(), Some("c3"));
    assert_eq!(result.output_as_text().unwrap(), "sunny");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    let body: Value = serde_json::from_str(&reqs[1].body_text()).unwrap();
    assert_eq!(body["inputs"][0]["type"], json!("function.result"));
}

#[tokio::test]
async fn tool_failure_maps_to_error_or_result_entry() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        response("c2", vec![function_call_output("boom", "{}")]),
    )])
    .await;
    let mut ctx = RunContext::new().with_model("m");
    ctx.register_fn(
        ToolSpec::new("boom", "fails", json!({"type":"object"})),
        |_args| async move {
            Err(RunError::ToolExecutionFailed {
                name: "boom".to_owned(),
                arguments: Value::Null,
                source: "kaput".to_owned(),
            })
        },
        false,
    );
    let error = conversations(&stub.base_url())
        .run(&mut ctx, RunInputs::text("go"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(error, RunError::ToolExecutionFailed { .. }));

    // With continue_on_fn_error the failure becomes a result entry and the
    // run stops (no more calls to execute).
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            response("c2", vec![function_call_output("boom", "{}")]),
        ),
        Reply::json(200, response("c2", vec![message_output("recovered")])),
    ])
    .await;
    let mut ctx = RunContext::new()
        .with_model("m")
        .with_continue_on_fn_error(true);
    ctx.register_fn(
        ToolSpec::new("boom", "fails", json!({"type":"object"})),
        |_args| async move {
            Err(RunError::ToolExecutionFailed {
                name: "boom".to_owned(),
                arguments: Value::Null,
                source: "kaput".to_owned(),
            })
        },
        false,
    );
    let result = conversations(&stub.base_url())
        .run(&mut ctx, RunInputs::text("go"), &RequestOptions::default())
        .await
        .unwrap();
    assert!(result.output_entries.iter().any(|entry| matches!(
        entry,
        Entry::FunctionResult(r) if r.result.as_deref().is_some_and(|text| text.contains("Error while executing boom"))
    )));
    assert_eq!(result.output_as_text().unwrap(), "recovered");
}

#[tokio::test]
async fn unregistered_tool_stops_the_run_without_appending() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        response("c4", vec![function_call_output("unknown_tool", "{}")]),
    )])
    .await;
    let mut ctx = RunContext::new().with_model("m");
    let result = conversations(&stub.base_url())
        .run(&mut ctx, RunInputs::text("go"), &RequestOptions::default())
        .await
        .unwrap();
    // The run stops: only the start request was made.
    assert_eq!(stub.requests().len(), 1);
    assert!(
        result
            .output_entries
            .iter()
            .any(|entry| matches!(entry, Entry::FunctionCall(_)))
    );
}

#[test]
fn output_format_is_injected_into_completion_args() {
    let ctx = RunContext::new().with_model("m").with_output_format(
        mistral_api::chat::ResponseFormat::json_schema("Out", json!({"type":"object"})),
    );
    let request = ctx
        .prepare_model_request(None, None, Some("be brief".to_owned()))
        .unwrap();
    assert_eq!(request.model, "m");
    assert_eq!(request.instructions.as_deref(), Some("be brief"));
    let value = serde_json::to_value(&request.completion_args).unwrap();
    assert_eq!(value["response_format"]["type"], json!("json_schema"));
    assert_eq!(
        value["response_format"]["json_schema"]["name"],
        json!("Out")
    );
    let _ = Nullable::<String>::Absent;
}
