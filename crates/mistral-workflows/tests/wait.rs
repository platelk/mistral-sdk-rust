//! Acceptance tests for the wait helpers (`execute_workflow_and_wait`
//! / `wait_for_workflow_completion` / the SSE variant) against a stub
//! server, mirroring `mistralai/extra/tests/test_workflow_execution.py`.
//!
//! Deterministic: zero polling interval, zero backoff, no sleeps, no
//! network beyond the loopback stub.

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

use mistral_api::{
    ApiKey, Client, Nullable, RequestOptions, RetryPolicy, StreamOptions, Traceparent,
};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::control_plane::{
    WorkflowExecutionRequest, WorkflowExecutionStatus, Workflows,
};
use mistral_workflows::executions::StreamExecution;
use mistral_workflows::wait::{WaitError, WaitOptions};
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

/// The execute body carries an injected sampled `traceparent` (W2-5, matching
/// client-python): strip and validate it, then compare the remaining fields.
fn body_without_traceparent(recorded: &mistral_test_support::Recorded) -> Value {
    let mut body: Value = serde_json::from_str(&recorded.body_text()).unwrap();
    let traceparent = body
        .as_object_mut()
        .and_then(|obj| obj.remove("traceparent"))
        .and_then(|value| value.as_str().map(str::to_owned))
        .expect("traceparent injected on execute");
    assert!(
        Traceparent::parse(&traceparent).is_some_and(|tp| tp.is_sampled()),
        "sampled traceparent, got {traceparent}"
    );
    body
}

fn workflows(base: &str) -> Workflows {
    Workflows::new(client(base))
}

fn fast_wait(max_attempts: Option<u32>) -> WaitOptions {
    WaitOptions {
        polling_interval: Duration::ZERO,
        max_attempts,
    }
}

fn execution_json(status: &str, result: Option<Value>) -> Value {
    let mut value = json!({
        "workflow_name": "wf-1",
        "execution_id": "e1",
        "root_execution_id": "e1",
        "status": status,
        "start_time": "2026-01-01T00:00:00Z",
    });
    if let Some(result) = result {
        value["result"] = result;
    }
    value
}

#[tokio::test]
async fn polling_wait_returns_the_completed_execution() {
    let stub = StubServer::start(vec![
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("COMPLETED", Some(json!({"ok": true})))),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let response = wf
        .wait_for_workflow_completion("e1", &fast_wait(Some(10)), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(
        response.status,
        Nullable::Value(WorkflowExecutionStatus::Completed)
    );
    assert_eq!(response.result, Nullable::Value(json!({"ok": true})));
    let requests = stub.requests();
    assert_eq!(requests.len(), 3);
    for request in &requests {
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/v1/workflows/executions/e1");
    }
}

#[tokio::test]
async fn polling_wait_fails_on_a_failed_status() {
    let stub = StubServer::start(vec![
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("FAILED", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .wait_for_workflow_completion("e1", &fast_wait(Some(10)), &RequestOptions::default())
        .await
        .unwrap_err();
    match err {
        WaitError::Failed { status } => {
            assert_eq!(status, WorkflowExecutionStatus::Failed);
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn polling_wait_times_out_with_max_attempts() {
    let stub = StubServer::start(vec![
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("RUNNING", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .wait_for_workflow_completion("e1", &fast_wait(Some(2)), &RequestOptions::default())
        .await
        .unwrap_err();
    match err {
        WaitError::StillRunning { attempts } => assert_eq!(attempts, 2),
        other => panic!("expected StillRunning, got {other:?}"),
    }
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn execute_and_wait_polls_after_an_async_execute() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"execution_id": "e1", "status": "RUNNING"})),
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("COMPLETED", Some(json!(42)))),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let req = WorkflowExecutionRequest {
        input: Nullable::Value(json!({"a": 1})),
        ..Default::default()
    };
    let result = wf
        .execute_workflow_and_wait(
            "wf-1",
            &req,
            &fast_wait(Some(10)),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result, json!(42));
    let requests = stub.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/v1/workflows/wf-1/execute");
    assert_eq!(
        body_without_traceparent(&requests[0]),
        json!({"input":{"a":1}})
    );
    assert_eq!(requests[1].path, "/v1/workflows/executions/e1");
    assert_eq!(requests[2].path, "/v1/workflows/executions/e1");
}

#[tokio::test]
async fn execute_and_wait_returns_the_sync_result_directly() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"result": {"ok": true}}))]).await;
    let wf = workflows(&stub.base_url());
    let req = WorkflowExecutionRequest {
        wait_for_result: Some(true),
        timeout_seconds: Nullable::Value(30.0),
        ..Default::default()
    };
    let result = wf
        .execute_workflow_and_wait(
            "wf-1",
            &req,
            &fast_wait(Some(10)),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result, json!({"ok": true}));
    let requests = stub.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        body_without_traceparent(&requests[0]),
        json!({"timeout_seconds":30.0,"wait_for_result":true})
    );
}

#[tokio::test]
async fn stream_wait_consumes_sse_until_terminal_event_then_reads_final_state() {
    let frames = vec![
        b"event: message\ndata: {\"event\":\"workflow.event\",\"data\":{\"event_type\":\"WORKFLOW_EXECUTION_STARTED\",\"event_id\":\"ev1\"},\"id\":\"1\"}\n\n".to_vec(),
        b"data: {\"event\":\"workflow.event\",\"data\":{\"event_type\":\"WORKFLOW_EXECUTION_COMPLETED\",\"event_id\":\"ev2\"},\"id\":\"2\"}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
        Reply::json(200, execution_json("COMPLETED", Some(json!("done")))),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let response = wf
        .wait_for_workflow_completion_stream(
            "e1",
            &StreamExecution::default(),
            &StreamOptions::default(),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status,
        Nullable::Value(WorkflowExecutionStatus::Completed)
    );
    let requests = stub.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].path, "/v1/workflows/executions/e1/stream");
    assert_eq!(requests[1].path, "/v1/workflows/executions/e1");
}

#[tokio::test]
async fn stream_wait_reports_a_failed_terminal_event() {
    let frames = vec![
        b"data: {\"event\":\"workflow.event\",\"data\":{\"event_type\":\"WORKFLOW_EXECUTION_FAILED\",\"event_id\":\"ev1\"},\"id\":\"1\"}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
        Reply::json(200, execution_json("FAILED", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .wait_for_workflow_completion_stream(
            "e1",
            &StreamExecution::default(),
            &StreamOptions::default(),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        WaitError::Failed {
            status: WorkflowExecutionStatus::Failed
        }
    ));
}
