//! Contract tests for the connector OAuth handshake helpers
//! (`execute_with_connector_auth` / `ConnectorSlot` / `WorkflowExtensions`),
//! mirroring `mistralai/extra/workflows/connector_auth.py` and
//! `connector_slot.py`, against a stub server.
//!
//! Deterministic: zero polling interval, `start_paused` tokio time for the
//! reconnect back-off, no real sleeps, no network beyond the loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::future::Ready;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy, Traceparent};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::connector_auth::{
    ConnectorAuthError, ConnectorAuthOptions, ConnectorAuthTaskState, ConnectorSlot,
    WorkflowExtensions,
};
use mistral_workflows::control_plane::{WorkflowExecutionStatus, Workflows};
use serde_json::{Value, json};

/// A no-op callback type for `None` arguments.
type NoCb = fn(ConnectorAuthTaskState) -> Ready<()>;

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

/// The execute body carries an injected sampled `traceparent` (W2-5): strip
/// and validate it, then compare the remaining fields.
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

/// One SSE `data:` frame carrying `data` with the given broker sequence.
fn frame(data: Value, broker_sequence: i64) -> Vec<u8> {
    let payload = json!({"stream": "wf", "data": data, "broker_sequence": broker_sequence});
    format!("data: {payload}\n\n").into_bytes()
}

fn done_frame() -> Vec<u8> {
    b"data: [DONE]\n\n".to_vec()
}

fn sse(frames: Vec<Vec<u8>>) -> Reply {
    let mut frames = frames;
    frames.push(done_frame());
    Reply::chunks(200, frames).with_header("content-type", "text/event-stream")
}

fn custom_task_started(custom_task_type: &str, payload_value: Value, seq: i64) -> Value {
    json!({
        "event_type": "CUSTOM_TASK_STARTED",
        "event_id": format!("ev{seq}"),
        "workflow_exec_id": "e1",
        "attributes": {
            "custom_task_id": "t1",
            "custom_task_type": custom_task_type,
            "payload": {"value": payload_value},
        },
    })
}

fn terminal(event_type: &str, workflow_exec_id: &str, seq: i64) -> Value {
    json!({
        "event_type": event_type,
        "event_id": format!("ev{seq}"),
        "workflow_exec_id": workflow_exec_id,
    })
}

fn auth_payload() -> Value {
    json!({
        "connector_name": "gmail",
        "connector_id": "conn-1",
        "credentials_name": "work-account",
        "auth_url": "https://auth.example/oauth",
        "message": "please authenticate",
    })
}

fn execute_reply() -> Reply {
    Reply::json(
        200,
        json!({"workflow_name": "wf-1", "execution_id": "e1", "root_execution_id": "e1", "status": "RUNNING"}),
    )
}

fn execution_json(status: &str, result: Option<Value>) -> Value {
    let mut value = json!({
        "workflow_name": "wf-1",
        "execution_id": "e1",
        "root_execution_id": "e1",
        "status": status,
    });
    if let Some(result) = result {
        value["result"] = result;
    }
    value
}

fn fast_options(connectors: Vec<ConnectorSlot>) -> ConnectorAuthOptions {
    ConnectorAuthOptions {
        connectors,
        polling_interval: Duration::ZERO,
        ..ConnectorAuthOptions::default()
    }
}

fn gmail_slot() -> ConnectorSlot {
    ConnectorSlot {
        connector_name: "gmail".to_owned(),
        credentials_name: None,
    }
}

#[test]
fn workflow_extensions_to_dict_matches_the_python_shape() {
    let extensions = WorkflowExtensions::from_connectors(&[
        gmail_slot(),
        ConnectorSlot {
            connector_name: "notion".to_owned(),
            credentials_name: Some("work-account".to_owned()),
        },
    ]);
    // model_dump(mode="json", exclude_none=True)
    assert_eq!(
        serde_json::to_value(&extensions).unwrap(),
        json!({"mistralai": {"connectors": {"bindings": [
            {"connector_name": "gmail"},
            {"connector_name": "notion", "credentials_name": "work-account"},
        ]}}})
    );
    let dict = extensions.to_dict();
    assert_eq!(
        dict["mistralai"]["connectors"]["bindings"][0],
        json!({"connector_name": "gmail"})
    );
    assert!(
        dict["mistralai"]["connectors"]["bindings"][0]
            .as_object()
            .unwrap()
            .get("credentials_name")
            .is_none()
    );
}

#[tokio::test]
async fn full_handshake_streams_auth_events_then_polls_to_completion() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![
            frame(custom_task_started("connector_auth", auth_payload(), 1), 1),
            frame(terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 2), 2),
        ]),
        Reply::json(200, execution_json("COMPLETED", Some(json!({"ok": true})))),
    ])
    .await;
    let log: Arc<Mutex<Vec<ConnectorAuthTaskState>>> = Arc::new(Mutex::new(Vec::new()));
    let callback_log = Arc::clone(&log);
    let wf = workflows(&stub.base_url());
    let result = wf
        .execute_with_connector_auth(
            "wf-1",
            Some(json!({"query": "summarize my emails"})),
            Some(|state| {
                let log = Arc::clone(&callback_log);
                async move {
                    log.lock().unwrap().push(state);
                }
            }),
            &fast_options(vec![gmail_slot()]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(
        result.status,
        Nullable::Value(WorkflowExecutionStatus::Completed)
    );
    assert_eq!(result.result, Nullable::Value(json!({"ok": true})));

    let states = log.lock().unwrap();
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].connector_name, "gmail");
    assert_eq!(states[0].connector_id, "conn-1");
    assert_eq!(states[0].credentials_name.as_deref(), Some("work-account"));
    assert_eq!(
        states[0].auth_url.as_deref(),
        Some("https://auth.example/oauth")
    );
    assert_eq!(states[0].message.as_deref(), Some("please authenticate"));
    drop(states);

    let requests = stub.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/v1/workflows/wf-1/execute");
    assert_eq!(
        body_without_traceparent(&requests[0]),
        json!({
            "input": {"query": "summarize my emails"},
            "extensions": {"mistralai": {"connectors": {"bindings": [{"connector_name": "gmail"}]}}},
        })
    );
    assert_eq!(requests[1].method, "GET");
    assert!(
        requests[1].path.starts_with("/v1/workflows/events/stream?"),
        "{}",
        requests[1].path
    );
    assert!(
        requests[1].path.contains("root_workflow_exec_id=e1"),
        "{}",
        requests[1].path
    );
    assert!(
        requests[1].path.contains("workflow_exec_id="),
        "{}",
        requests[1].path
    );
    assert!(
        requests[1].path.contains("parent_workflow_exec_id="),
        "{}",
        requests[1].path
    );
    assert!(
        requests[1].path.contains("start_seq=0"),
        "{}",
        requests[1].path
    );
    assert_eq!(requests[2].method, "GET");
    assert_eq!(requests[2].path, "/v1/workflows/executions/e1");
}

#[tokio::test(start_paused = true)]
async fn stream_error_frame_reconnects_with_the_advanced_start_seq() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            json!({"error": "boom", "reason": "stream closed"}),
            5,
        )]),
        sse(vec![frame(
            terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 6),
            6,
        )]),
        Reply::json(200, execution_json("COMPLETED", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let result = wf
        .execute_with_connector_auth(
            "wf-1",
            None,
            None::<NoCb>,
            &fast_options(Vec::new()),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        result.status,
        Nullable::Value(WorkflowExecutionStatus::Completed)
    );
    let requests = stub.requests();
    assert_eq!(requests.len(), 4);
    assert!(
        requests[1].path.contains("start_seq=0"),
        "{}",
        requests[1].path
    );
    assert!(
        requests[2].path.contains("start_seq=6"),
        "{}",
        requests[2].path
    );
    assert!(requests[1].path.contains("root_workflow_exec_id=e1"));
    assert!(requests[2].path.contains("root_workflow_exec_id=e1"));
}

#[tokio::test]
async fn child_terminal_events_do_not_end_the_run_but_later_auth_still_fires() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![
            frame(terminal("WORKFLOW_EXECUTION_COMPLETED", "child-1", 1), 1),
            frame(custom_task_started("connector_auth", auth_payload(), 2), 2),
            frame(terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 3), 3),
        ]),
        Reply::json(200, execution_json("COMPLETED", None)),
    ])
    .await;
    let log: Arc<Mutex<Vec<ConnectorAuthTaskState>>> = Arc::new(Mutex::new(Vec::new()));
    let callback_log = Arc::clone(&log);
    let wf = workflows(&stub.base_url());
    wf.execute_with_connector_auth(
        "wf-1",
        None,
        Some(|state| {
            let log = Arc::clone(&callback_log);
            async move {
                log.lock().unwrap().push(state);
            }
        }),
        &fast_options(Vec::new()),
        &RequestOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(log.lock().unwrap().len(), 1);
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn other_custom_task_types_and_non_object_payloads_are_ignored() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![
            frame(custom_task_started("llm_call", auth_payload(), 1), 1),
            frame(
                custom_task_started("connector_auth", json!("not-a-dict"), 2),
                2,
            ),
            frame(terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 3), 3),
        ]),
        Reply::json(200, execution_json("COMPLETED", None)),
    ])
    .await;
    let log: Arc<Mutex<Vec<ConnectorAuthTaskState>>> = Arc::new(Mutex::new(Vec::new()));
    let callback_log = Arc::clone(&log);
    let wf = workflows(&stub.base_url());
    wf.execute_with_connector_auth(
        "wf-1",
        None,
        Some(|state| {
            let log = Arc::clone(&callback_log);
            async move {
                log.lock().unwrap().push(state);
            }
        }),
        &fast_options(Vec::new()),
        &RequestOptions::default(),
    )
    .await
    .unwrap();
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn invalid_connector_auth_payload_is_a_decode_error() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            custom_task_started("connector_auth", json!({"connector_name": 42}), 1),
            1,
        )]),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .execute_with_connector_auth(
            "wf-1",
            None,
            None::<NoCb>,
            &fast_options(Vec::new()),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    match err {
        ConnectorAuthError::Decode(_) => {}
        other => panic!("expected Decode, got {other:?}"),
    }
}

#[tokio::test]
async fn polling_waits_while_running_then_returns_completed() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 1),
            1,
        )]),
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("COMPLETED", Some(json!(42)))),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let result = wf
        .execute_with_connector_auth(
            "wf-1",
            None,
            None::<NoCb>,
            &fast_options(Vec::new()),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result.result, Nullable::Value(json!(42)));
    let requests = stub.requests();
    assert_eq!(requests.len(), 5);
    for request in &requests[2..] {
        assert_eq!(request.path, "/v1/workflows/executions/e1");
    }
}

#[tokio::test]
async fn polling_times_out_with_max_polling_attempts() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 1),
            1,
        )]),
        Reply::json(200, execution_json("RUNNING", None)),
        Reply::json(200, execution_json("RUNNING", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let options = ConnectorAuthOptions {
        polling_interval: Duration::ZERO,
        max_polling_attempts: Some(2),
        ..ConnectorAuthOptions::default()
    };
    let err = wf
        .execute_with_connector_auth(
            "wf-1",
            None,
            None::<NoCb>,
            &options,
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    match err {
        ConnectorAuthError::TimedOut { attempts } => assert_eq!(attempts, 2),
        other => panic!("expected TimedOut, got {other:?}"),
    }
}

#[tokio::test]
async fn failed_execution_status_maps_to_failed() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            terminal("WORKFLOW_EXECUTION_FAILED", "e1", 1),
            1,
        )]),
        Reply::json(200, execution_json("FAILED", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .execute_with_connector_auth(
            "wf-1",
            None,
            None::<NoCb>,
            &fast_options(Vec::new()),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    match err {
        ConnectorAuthError::Failed { status } => {
            assert_eq!(status, WorkflowExecutionStatus::Failed);
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[tokio::test]
async fn no_connectors_omits_extensions_from_the_execute_body() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 1),
            1,
        )]),
        Reply::json(200, execution_json("COMPLETED", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    wf.execute_with_connector_auth(
        "wf-1",
        Some(json!({"a": 1})),
        None::<NoCb>,
        &fast_options(Vec::new()),
        &RequestOptions::default(),
    )
    .await
    .unwrap();
    let body = body_without_traceparent(&stub.requests()[0]);
    assert_eq!(body, json!({"input": {"a": 1}}));
    assert!(body.get("extensions").is_none());
}

#[tokio::test]
async fn execute_response_without_execution_id_fails_before_streaming() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"status": "RUNNING"}))]).await;
    let wf = workflows(&stub.base_url());
    let err = wf
        .execute_with_connector_auth(
            "wf-1",
            None,
            None::<NoCb>,
            &fast_options(Vec::new()),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    match err {
        ConnectorAuthError::MissingExecutionId => {}
        other => panic!("expected MissingExecutionId, got {other:?}"),
    }
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn execution_id_task_queue_and_deployment_name_are_forwarded() {
    let stub = StubServer::start(vec![
        execute_reply(),
        sse(vec![frame(
            terminal("WORKFLOW_EXECUTION_COMPLETED", "e1", 1),
            1,
        )]),
        Reply::json(200, execution_json("COMPLETED", None)),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let options = ConnectorAuthOptions {
        execution_id: Some("custom-exec".to_owned()),
        task_queue: Some("queue-1".to_owned()),
        deployment_name: Some("dep-1".to_owned()),
        polling_interval: Duration::ZERO,
        ..ConnectorAuthOptions::default()
    };
    wf.execute_with_connector_auth(
        "wf-1",
        None,
        None::<NoCb>,
        &options,
        &RequestOptions::default(),
    )
    .await
    .unwrap();
    let body = body_without_traceparent(&stub.requests()[0]);
    assert_eq!(body["execution_id"], json!("custom-exec"));
    assert_eq!(body["task_queue"], json!("queue-1"));
    assert_eq!(body["deployment_name"], json!("dep-1"));
}
