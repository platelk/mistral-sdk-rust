//! Acceptance tests for the workflows runs / events / metrics endpoints
//! (`/v1/workflows/runs*`, `/v1/workflows/events/*`,
//! `/v1/workflows/{name}/metrics`) against a stub server.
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
use mistral_workflows::WorkflowEventStream;
use mistral_workflows::Workflows;
use mistral_workflows::control_plane::{WorkflowExecutionStatus, WorkflowOrder};
use mistral_workflows::runs_events::{
    EventScope, GetRunHistory, GetWorkflowMetrics, ListRuns, ListWorkflowEvents, RunSortBy,
    StreamEvents, WorkflowEventType, WorkflowStreamEventData,
};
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

fn workflows(base: &str) -> Workflows {
    Workflows::new(client(base))
}

#[tokio::test]
async fn list_runs_sends_the_full_query_and_decodes_the_page() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "executions": [
                {"workflow_name": "wf", "execution_id": "e1", "root_execution_id": "e1", "status": "COMPLETED", "start_time": "2026-01-01T00:00:00Z", "end_time": "2026-01-01T00:01:00Z", "weird": 1}
            ],
            "next_page_token": "tok-2",
        }),
    )])
    .await;
    let query = ListRuns {
        workflow_identifier: Nullable::Value("wf".to_owned()),
        root_execution_id: Nullable::Value("root-1".to_owned()),
        search: Nullable::Value("wf".to_owned()),
        status: Some(vec![
            WorkflowExecutionStatus::Running,
            WorkflowExecutionStatus::Failed,
        ]),
        deployment_name: Nullable::Value("dep".to_owned()),
        sort_by: Nullable::Value(RunSortBy::StartTime),
        order: Some(WorkflowOrder::Asc),
        start_time_after: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        start_time_before: Nullable::Value("2026-02-01T00:00:00Z".to_owned()),
        end_time_after: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        end_time_before: Nullable::Value("2026-02-01T00:00:00Z".to_owned()),
        user_id: Nullable::Value("current".to_owned()),
        workflow_tags: Some(vec!["a".to_owned(), "b".to_owned()]),
        exclude_workflow_tags: Some(vec!["x".to_owned()]),
        include_internal: Some(true),
        page_size: Some(25),
        next_page_token: Nullable::Value("tok-1".to_owned()),
        search_key: Some(vec!["k:v".to_owned(), "bare".to_owned()]),
    };
    let page = workflows(&stub.base_url())
        .list_runs(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.executions.len(), 1);
    assert_eq!(page.executions[0].execution_id.as_deref(), Some("e1"));
    assert_eq!(
        page.executions[0].status,
        Nullable::Value(WorkflowExecutionStatus::Completed)
    );
    assert_eq!(page.executions[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(page.next_page_token, Nullable::Value("tok-2".to_owned()));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/workflows/runs?"), "{path}");
    for pair in [
        "workflow_identifier=wf",
        "root_execution_id=root-1",
        "search=wf",
        "status=RUNNING",
        "status=FAILED",
        "deployment_name=dep",
        "sort_by=start_time",
        "order=asc",
        "start_time_after=2026-01-01T00%3A00%3A00Z",
        "start_time_before=2026-02-01T00%3A00%3A00Z",
        "end_time_after=2026-01-01T00%3A00%3A00Z",
        "end_time_before=2026-02-01T00%3A00%3A00Z",
        "user_id=current",
        "workflow_tags=a",
        "workflow_tags=b",
        "exclude_workflow_tags=x",
        "include_internal=true",
        "page_size=25",
        "next_page_token=tok-1",
        "search_key=k%3Av",
        "search_key=bare",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }
}

#[tokio::test]
async fn get_run_and_history_decode() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"workflow_name": "wf", "execution_id": "e1", "root_execution_id": "e1", "status": "RUNNING", "start_time": "t", "result": null}),
        ),
        Reply::json(200, json!([{"event_id": "h1", "event_type": "WORKFLOW_EXECUTION_STARTED"}])),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let run = wf
        .get_run("run 1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(run.execution_id.as_deref(), Some("e1"));
    assert_eq!(stub.requests()[0].path, "/v1/workflows/runs/run%201");

    let history = wf
        .get_run_history(
            "e1",
            &GetRunHistory {
                decode_payloads: Some(true),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        history[0]["event_type"],
        json!("WORKFLOW_EXECUTION_STARTED")
    );
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/runs/e1/history?decode_payloads=true"
    );
}

#[tokio::test]
async fn list_events_sends_filters_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "events": [
                {"event_type": "WORKFLOW_EXECUTION_STARTED", "event_id": "ev1", "event_timestamp": 123, "workflow_exec_id": "e1", "workflow_run_id": "r1", "workflow_name": "wf", "future": true}
            ],
            "next_cursor": "c2",
        }),
    )])
    .await;
    let query = ListWorkflowEvents {
        root_workflow_exec_id: Nullable::Value("root".to_owned()),
        workflow_exec_id: Nullable::Value("e1".to_owned()),
        workflow_run_id: Nullable::Value("r1".to_owned()),
        limit: Some(50),
        cursor: Nullable::Value("c1".to_owned()),
    };
    let page = workflows(&stub.base_url())
        .list_events(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.events.len(), 1);
    assert_eq!(
        page.events[0].event_type,
        Some(WorkflowEventType::WorkflowExecutionStarted)
    );
    assert_eq!(page.events[0].event_timestamp, Some(123));
    assert_eq!(page.events[0].extra.get("future"), Some(&json!(true)));
    assert_eq!(page.next_cursor, Nullable::Value("c2".to_owned()));

    let path = &stub.requests()[0].path;
    assert_eq!(
        path,
        "/v1/workflows/events/list?root_workflow_exec_id=root&workflow_exec_id=e1&workflow_run_id=r1&limit=50&cursor=c1"
    );
}

#[tokio::test]
async fn stream_events_decodes_sse_frames_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        b"event: message\ndata: {\"event\":\"workflow.event\",\"stream\":\"wf\",\"data\":{\"event_type\":\"WORKFLOW_EXECUTION_STARTED\",\"event_id\":\"ev1\"},\"workflow_context\":{\"workflow_exec_id\":\"e1\"},\"broker_sequence\":7,\"timestamp\":\"2026-01-01T00:00:00Z\"}\n\n".to_vec(),
        b"data: {\"stream\":\"wf\",\"data\":{\"error\":\"boom\",\"reason\":\"stream closed\"},\"broker_sequence\":8}\n\n".to_vec(),
        b"data: {\"stream\":\"wf\",\"data\":{\"event_type\":\"SOMETHING_NEW\",\"x\":1},\"broker_sequence\":9}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let query = StreamEvents {
        scope: Some(EventScope::All),
        activity_name: Some("act".to_owned()),
        activity_id: Some("a1".to_owned()),
        workflow_name: Some("wf".to_owned()),
        workflow_exec_id: Some("e1".to_owned()),
        root_workflow_exec_id: Some("root".to_owned()),
        parent_workflow_exec_id: Some("parent".to_owned()),
        stream: Some("*".to_owned()),
        start_seq: Some(3),
        metadata_filters: Nullable::Value(serde_json::Map::from_iter([(
            "env".to_owned(),
            json!("prod"),
        )])),
        workflow_event_types: Some(vec![WorkflowEventType::WorkflowExecutionStarted]),
        last_event_id: Nullable::Value("ev0".to_owned()),
    };
    let mut stream: WorkflowEventStream = workflows(&stub.base_url())
        .stream_events(&query, &StreamOptions::default())
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("workflow.event"));
    assert_eq!(first.stream.as_deref(), Some("wf"));
    assert_eq!(first.broker_sequence, Some(7));
    match &first.data {
        WorkflowStreamEventData::Event(event) => {
            assert_eq!(event.event_id.as_deref(), Some("ev1"));
            assert_eq!(
                event.event_type,
                Some(WorkflowEventType::WorkflowExecutionStarted)
            );
        }
        other => panic!("expected Event, got {other:?}"),
    }
    assert_eq!(
        first.workflow_context.as_ref().unwrap()["workflow_exec_id"],
        json!("e1")
    );

    let second = stream.next().await.unwrap().unwrap();
    match &second.data {
        WorkflowStreamEventData::Error(err) => {
            assert_eq!(err.error.as_deref(), Some("boom"));
            assert_eq!(err.reason.as_deref(), Some("stream closed"));
        }
        other => panic!("expected Error, got {other:?}"),
    }

    let third = stream.next().await.unwrap().unwrap();
    match &third.data {
        WorkflowStreamEventData::Event(event) => {
            assert_eq!(
                event.event_type,
                Some(WorkflowEventType::Unknown("SOMETHING_NEW".to_owned()))
            );
            assert_eq!(event.extra.get("x"), Some(&json!(1)));
        }
        other => panic!("expected Event, got {other:?}"),
    }
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/workflows/events/stream?"), "{path}");
    for pair in [
        "scope=*",
        "activity_name=act",
        "activity_id=a1",
        "workflow_name=wf",
        "workflow_exec_id=e1",
        "root_workflow_exec_id=root",
        "parent_workflow_exec_id=parent",
        "stream=*",
        "start_seq=3",
        "env=prod",
        "workflow_event_types=WORKFLOW_EXECUTION_STARTED",
        "last_event_id=ev0",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }
    assert!(
        !path.contains("metadata_filters%5B"),
        "{path} keeps the bracket form"
    );
}

#[tokio::test]
async fn metrics_sends_time_filters_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "execution_count": {"value": 10},
            "success_count": {"value": 8},
            "error_count": {"value": 2},
            "average_latency_ms": {"value": 123.5},
            "latency_over_time": {"value": [[1_735_689_600, 100], [1_735_693_200, 150]]},
            "retry_rate": {"value": 0.1},
            "future": "x",
        }),
    )])
    .await;
    let query = GetWorkflowMetrics {
        start_time: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        end_time: Nullable::Value("2026-02-01T00:00:00Z".to_owned()),
    };
    let metrics = workflows(&stub.base_url())
        .metrics("my wf", &query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(metrics.execution_count.unwrap().value, Some(10.0));
    assert_eq!(metrics.average_latency_ms.unwrap().value, Some(123.5));
    let series = metrics.latency_over_time.unwrap();
    assert_eq!(series.value.unwrap().len(), 2);
    assert_eq!(metrics.extra.get("future"), Some(&json!("x")));

    let path = &stub.requests()[0].path;
    assert_eq!(
        path,
        "/v1/workflows/my%20wf/metrics?start_time=2026-01-01T00%3A00%3A00Z&end_time=2026-02-01T00%3A00%3A00Z"
    );
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf
            .get_run(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "run_id" }),
            "{err:?}"
        );
        let err = wf
            .metrics(
                bad,
                &GetWorkflowMetrics::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "workflow_name"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn run_list_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"executions": [{"execution_id": "e1", "status": "RUNNING", "weird": [1]}], "next_page_token": null}),
    )])
    .await;
    let page = workflows(&stub.base_url())
        .list_runs(&ListRuns::default(), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: mistral_workflows::runs_events::WorkflowRunListResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["executions"][0]["weird"], json!([1]));
    let _: Value = encoded;
}
