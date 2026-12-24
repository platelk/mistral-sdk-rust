//! Acceptance tests for the workflows executions endpoints
//! (`/v1/workflows/executions/*`) against a stub server.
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
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::Workflows;
use mistral_workflows::control_plane::WorkflowExecutionStatus;
use mistral_workflows::executions::{
    BatchExecutionBody, EventSource, ExecutionLogStreamData, ExecutionStreamData, GetExecution,
    GetExecutionHistory, GetExecutionLogs, GetExecutionTraceEvents, LogOrder, QueryInvocation,
    ResetInvocation, SignalInvocation, StreamExecution, StreamExecutionLogs, UpdateInvocation,
};
use std::collections::BTreeMap;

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

fn workflows(base: &str) -> Workflows {
    Workflows::new(client(base))
}

#[tokio::test]
async fn get_execution_and_history_decode() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"workflow_name": "wf", "execution_id": "e1", "root_execution_id": "e1", "status": "RUNNING", "start_time": "t", "result": null, "weird": 1}),
        ),
        Reply::json(200, json!([{"event_id": "h1", "event_type": "WORKFLOW_EXECUTION_STARTED"}])),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let exec = wf
        .get_execution(
            "exec 1",
            &GetExecution {
                include_search_keys: Some(true),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(exec.execution_id.as_deref(), Some("e1"));
    assert_eq!(
        exec.status,
        Nullable::Value(WorkflowExecutionStatus::Running)
    );
    assert_eq!(exec.extra.get("weird"), Some(&json!(1)));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/workflows/executions/exec%201?include_search_keys=true"
    );

    let history = wf
        .get_execution_history(
            "e1",
            &GetExecutionHistory {
                decode_payloads: Some(false),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(history[0]["event_id"], json!("h1"));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/executions/e1/history?decode_payloads=false"
    );
}

#[tokio::test]
async fn signal_query_update_reset_post_bodies_and_decode() {
    let stub = StubServer::start(vec![
        Reply::json(202, json!({"message": "Signal accepted"})),
        Reply::json(
            200,
            json!({"query_name": "q1", "result": {"answer": 42}, "future": true}),
        ),
        Reply::json(200, json!({"update_name": "u1", "result": null})),
        Reply::bytes(204, vec![]),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    let signal = wf
        .signal_execution(
            "e1",
            &SignalInvocation {
                name: "sig".to_owned(),
                input: Nullable::Value(json!({"x": 1})),
                call_context: Nullable::Value(Map::from_iter([("id".to_owned(), json!("c1"))])),
                extra: Map::from_iter([("custom".to_owned(), json!(true))]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(signal.message.as_deref(), Some("Signal accepted"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/workflows/executions/e1/signals");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("sig"));
    assert_eq!(body["input"], json!({"x": 1}));
    assert_eq!(body["call_context"], json!({"id": "c1"}));
    assert_eq!(body["custom"], json!(true));

    let query = wf
        .query_execution(
            "e1",
            &QueryInvocation {
                name: "q1".to_owned(),
                input: Nullable::Null,
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(query.query_name.as_deref(), Some("q1"));
    assert_eq!(query.result, Nullable::Value(json!({"answer": 42})));
    assert_eq!(query.extra.get("future"), Some(&json!(true)));
    let body = stub.requests()[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("q1"));
    assert_eq!(body["input"], Value::Null);
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/executions/e1/queries"
    );

    let update = wf
        .update_execution(
            "e1",
            &UpdateInvocation {
                name: "u1".to_owned(),
                input: Nullable::Absent,
                call_context: Nullable::Absent,
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(update.update_name.as_deref(), Some("u1"));
    assert_eq!(update.result, Nullable::Null);
    let body = stub.requests()[2].body.clone().unwrap();
    assert_eq!(body, json!({"name": "u1"}));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/workflows/executions/e1/updates"
    );

    wf.reset_execution(
        "e1",
        &ResetInvocation {
            event_id: 7,
            reason: Nullable::Value("redo".to_owned()),
            exclude_signals: Some(true),
            exclude_updates: Some(false),
            extra: Map::new(),
        },
        &opts,
    )
    .await
    .unwrap();
    let body = stub.requests()[3].body.clone().unwrap();
    assert_eq!(
        body,
        json!({"event_id": 7, "reason": "redo", "exclude_signals": true, "exclude_updates": false})
    );
    assert_eq!(stub.requests()[3].path, "/v1/workflows/executions/e1/reset");
}

#[tokio::test]
async fn cancel_terminate_single_and_batch() {
    let stub = StubServer::start(vec![
        Reply::bytes(204, vec![]),
        Reply::bytes(204, vec![]),
        Reply::json(200, json!({"results": {"e1": {"status": "CANCELED"}, "e2": {"status": "FAILED", "error": "boom"}}, "extra": 1})),
        Reply::json(200, json!({"results": {"e3": {"status": "TERMINATED"}}})),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    wf.cancel_execution("e1", &opts).await.unwrap();
    wf.terminate_execution("e2", &opts).await.unwrap();
    assert_eq!(stub.requests()[0].method, "POST");
    assert_eq!(
        stub.requests()[0].path,
        "/v1/workflows/executions/e1/cancel"
    );
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/executions/e2/terminate"
    );

    let batch = wf
        .batch_cancel_executions(
            &BatchExecutionBody {
                execution_ids: vec!["e1".to_owned(), "e2".to_owned()],
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    let results = batch.results.unwrap();
    assert_eq!(results["e1"].status.as_deref(), Some("CANCELED"));
    assert_eq!(results["e2"].error, Nullable::Value("boom".to_owned()));
    assert_eq!(batch.extra.get("extra"), Some(&json!(1)));
    let body = stub.requests()[2].body.clone().unwrap();
    assert_eq!(body, json!({"execution_ids": ["e1", "e2"]}));
    assert_eq!(stub.requests()[2].path, "/v1/workflows/executions/cancel");

    let batch = wf
        .batch_terminate_executions(
            &BatchExecutionBody {
                execution_ids: vec!["e3".to_owned()],
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(
        batch.results.unwrap()["e3"].status.as_deref(),
        Some("TERMINATED")
    );
    assert_eq!(
        stub.requests()[3].path,
        "/v1/workflows/executions/terminate"
    );
}

#[tokio::test]
async fn get_execution_logs_sends_the_full_query_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "results": [
                {"timestamp": "2026-01-01T00:00:00Z", "trace_id": "t1", "span_id": "s1", "severity_text": "INFO", "body": "hello", "log_attributes": {"k": "v"}, "future": 2}
            ],
            "next_cursor": "c2",
        }),
    )])
    .await;
    let query = GetExecutionLogs {
        run_id: Nullable::Value("r1".to_owned()),
        activity_id: Nullable::Value("a1".to_owned()),
        after: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        before: Nullable::Value("2026-02-01T00:00:00Z".to_owned()),
        order: Some(LogOrder::Desc),
        cursor: Nullable::Value("c1".to_owned()),
        limit: Some(50),
    };
    let page = workflows(&stub.base_url())
        .get_execution_logs("e1", &query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.results[0].body.as_deref(), Some("hello"));
    assert_eq!(page.results[0].log_attributes.as_ref().unwrap()["k"], "v");
    assert_eq!(page.results[0].extra.get("future"), Some(&json!(2)));
    assert_eq!(page.next_cursor, Nullable::Value("c2".to_owned()));

    let path = &stub.requests()[0].path;
    assert_eq!(
        path,
        "/v1/workflows/executions/e1/logs?run_id=r1&activity_id=a1&after=2026-01-01T00%3A00%3A00Z&before=2026-02-01T00%3A00%3A00Z&order=desc&cursor=c1&limit=50"
    );
}

#[tokio::test]
async fn stream_execution_decodes_sse_frames_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        b"event: message\ndata: {\"event\":\"workflow.event\",\"data\":{\"event_type\":\"WORKFLOW_EXECUTION_STARTED\",\"event_id\":\"ev1\"},\"id\":\"1\",\"retry\":3000}\n\n".to_vec(),
        b"data: {\"data\":{\"error\":\"boom\",\"reason\":\"closed\"}}\n\n".to_vec(),
        b"data: {\"data\":\"raw-payload\",\"id\":\"3\"}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let query = StreamExecution {
        event_source: Nullable::Value(EventSource::Hybrid),
        last_event_id: Nullable::Value("ev0".to_owned()),
    };
    let mut stream = workflows(&stub.base_url())
        .stream_execution("e1", &query, &StreamOptions::default())
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("workflow.event"));
    assert_eq!(first.id.as_deref(), Some("1"));
    assert_eq!(first.retry, Some(3000));
    match &first.data {
        ExecutionStreamData::Event(event) => {
            assert_eq!(event.event_id.as_deref(), Some("ev1"));
        }
        other => panic!("expected Event, got {other:?}"),
    }

    let second = stream.next().await.unwrap().unwrap();
    match &second.data {
        ExecutionStreamData::Error(err) => {
            assert_eq!(err.error.as_deref(), Some("boom"));
            assert_eq!(err.reason.as_deref(), Some("closed"));
        }
        other => panic!("expected Error, got {other:?}"),
    }

    let third = stream.next().await.unwrap().unwrap();
    match &third.data {
        ExecutionStreamData::Unknown(value) => assert_eq!(value, &json!("raw-payload")),
        other => panic!("expected Unknown, got {other:?}"),
    }
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(
        reqs[0].path,
        "/v1/workflows/executions/e1/stream?event_source=HYBRID&last_event_id=ev0"
    );
}

#[tokio::test]
async fn stream_execution_logs_decodes_log_frames_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        b"event: log\ndata: {\"event\":\"log\",\"id\":\"9\",\"data\":{\"timestamp\":\"2026-01-01T00:00:00Z\",\"trace_id\":\"t1\",\"span_id\":\"s1\",\"severity_text\":\"INFO\",\"body\":\"hi\",\"log_attributes\":{\"k\":\"v\"}}}\n\n".to_vec(),
        b"data: {\"event\":\"other\",\"data\":{\"raw\":1}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let query = StreamExecutionLogs {
        run_id: Nullable::Value("r1".to_owned()),
        activity_id: Nullable::Absent,
        after: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        last_event_id: Nullable::Null,
    };
    let mut stream = workflows(&stub.base_url())
        .stream_execution_logs("e1", &query, &StreamOptions::default())
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("log"));
    assert_eq!(first.id.as_deref(), Some("9"));
    match &first.data {
        ExecutionLogStreamData::Log(record) => {
            assert_eq!(record.body.as_deref(), Some("hi"));
            assert_eq!(record.severity_text.as_deref(), Some("INFO"));
        }
        ExecutionLogStreamData::Error(err) => panic!("expected Log, got error {err:?}"),
        other @ ExecutionLogStreamData::Unknown(_) => panic!("expected Log, got {other:?}"),
    }

    let second = stream.next().await.unwrap().unwrap();
    match &second.data {
        ExecutionLogStreamData::Unknown(value) => assert_eq!(value["raw"], json!(1)),
        ExecutionLogStreamData::Error(err) => panic!("expected Unknown, got error {err:?}"),
        other @ ExecutionLogStreamData::Log(_) => panic!("expected Unknown, got {other:?}"),
    }
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    assert_eq!(
        stub.requests()[0].path,
        "/v1/workflows/executions/e1/logs/stream?run_id=r1&after=2026-01-01T00%3A00%3A00Z"
    );
}

#[tokio::test]
async fn trace_endpoints_decode() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"otel_trace_id": "abc", "has_trace_data": true})),
        Reply::json(
            200,
            json!({"workflow_name": "wf", "execution_id": "e1", "root_execution_id": "e1", "status": "COMPLETED", "start_time": "t0", "end_time": "t1", "result": {"ok": true}, "total_duration_ms": 42, "search_keys": {"env": "prod"}, "events": [{"id": 1}], "weird": "x"}),
        ),
        Reply::json(
            200,
            json!({"workflow_name": "wf", "execution_id": "e1", "status": "RUNNING", "otel_trace_id": "abc", "otel_trace_data": {"spans": []}}),
        ),
        Reply::json(
            200,
            json!({"workflow_name": "wf", "execution_id": "e1", "status": "FAILED", "span_tree": {"root": {}}}),
        ),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    let info = wf.get_execution_trace_info("e1", &opts).await.unwrap();
    assert_eq!(info.otel_trace_id, Nullable::Value("abc".to_owned()));
    assert_eq!(info.has_trace_data, Some(true));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/workflows/executions/e1/trace/info"
    );

    let events = wf
        .get_execution_trace_events(
            "e1",
            &GetExecutionTraceEvents {
                merge_same_id_events: Some(true),
                include_internal_events: Some(false),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(events.base.execution_id.as_deref(), Some("e1"));
    assert_eq!(
        events.base.status,
        Nullable::Value(WorkflowExecutionStatus::Completed)
    );
    assert_eq!(events.base.total_duration_ms, Nullable::Value(42));
    assert_eq!(
        events.base.search_keys,
        Nullable::Value(BTreeMap::from_iter([(
            "env".to_owned(),
            Nullable::Value("prod".to_owned())
        )]))
    );
    assert_eq!(events.events.unwrap()[0]["id"], json!(1));
    assert_eq!(events.extra.get("weird"), Some(&json!("x")));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/executions/e1/trace/events?merge_same_id_events=true&include_internal_events=false"
    );

    let otel = wf.get_execution_trace_otel("e1", &opts).await.unwrap();
    assert_eq!(otel.otel_trace_id, Nullable::Value("abc".to_owned()));
    assert_eq!(otel.otel_trace_data, Nullable::Value(json!({"spans": []})));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/workflows/executions/e1/trace/otel"
    );

    let summary = wf.get_execution_trace_summary("e1", &opts).await.unwrap();
    assert_eq!(
        summary.base.status,
        Nullable::Value(WorkflowExecutionStatus::Failed)
    );
    assert_eq!(summary.span_tree, Nullable::Value(json!({"root": {}})));
    assert_eq!(
        stub.requests()[3].path,
        "/v1/workflows/executions/e1/trace/summary"
    );
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf
            .get_execution(bad, &GetExecution::default(), &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "execution_id"
                }
            ),
            "{err:?}"
        );
        let err = wf
            .stream_execution(bad, &StreamExecution::default(), &StreamOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "execution_id"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn extra_keys_naming_typed_fields_are_rejected() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .signal_execution(
            "e1",
            &SignalInvocation {
                name: "sig".to_owned(),
                input: Nullable::Absent,
                call_context: Nullable::Absent,
                extra: Map::from_iter([("name".to_owned(), json!("dupe"))]),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let err = wf
        .batch_cancel_executions(
            &BatchExecutionBody {
                execution_ids: vec![],
                extra: Map::from_iter([("execution_ids".to_owned(), json!([]))]),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn trace_response_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"workflow_name": "wf", "execution_id": "e1", "status": "RUNNING", "result": null, "total_duration_ms": 7, "events": [{"id": 1}], "weird": [1]}),
    )])
    .await;
    let events = workflows(&stub.base_url())
        .get_execution_trace_events(
            "e1",
            &GetExecutionTraceEvents::default(),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let encoded = serde_json::to_value(&events).unwrap();
    let decoded: mistral_workflows::executions::WorkflowExecutionTraceEventsResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(events, decoded);
    assert_eq!(encoded["execution_id"], json!("e1"));
    assert_eq!(encoded["total_duration_ms"], json!(7));
    assert_eq!(encoded["events"][0]["id"], json!(1));
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}
