//! Lead-written acceptance test for unit `agents-crud-callbacks` (plan
//! mistral-sdk): the session callback endpoints (list, SSE stream, submit a
//! result) against a stub server. Copied into
//! crates/mistral-agents/tests/callbacks.rs by
//! checks/mistral-sdk/agents-crud-callbacks.sh. Deterministic: zero backoff
//! base, no sleeps, no network beyond the loopback stub.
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
use mistral_agents::Agents;
use mistral_agents::callbacks::{CallbackKind, CallbackResult, CallbacksTree, TreeCallback};
use mistral_agents::sse::SseDecoder;
use mistral_api::{ApiKey, Client, Error, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn agents(base: &str, max_retries: u32) -> Agents {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    Agents::new(client)
}

fn approval_json() -> Value {
    json!({
        "session_id": "s1",
        "parent_session_id": null,
        "agent_path": "root",
        "callback": {
            "id": "cb1",
            "kind": "approval",
            "turn_id": "t1",
            "tool_call_id": "tc1",
            "title": "Run rm?",
            "input": {"path": "/tmp"},
        },
    })
}

fn tree_json() -> Value {
    json!({
        "session_id": "s1",
        "callbacks": [
            approval_json(),
            {
                "session_id": "s2",
                "parent_session_id": "s1",
                "agent_path": "root/sub",
                "callback": {"id": "cb2", "kind": "telepathy", "vibe": 9},
                "depth": 1,
            },
        ],
        "revision": 4,
    })
}

#[tokio::test]
async fn list_parses_the_tree_and_keeps_unknown_kinds() {
    let stub = StubServer::start(vec![Reply::json(200, tree_json())]).await;
    let tree = agents(&stub.base_url(), 0)
        .callbacks()
        .list("s1")
        .await
        .unwrap();
    assert_eq!(tree.session_id, "s1");
    assert_eq!(tree.extra.get("revision"), Some(&json!(4)));
    assert_eq!(tree.callbacks.len(), 2);

    let first = &tree.callbacks[0];
    assert_eq!(first.session_id, "s1");
    assert!(first.parent_session_id.is_none());
    assert_eq!(first.agent_path.as_deref(), Some("root"));
    assert_eq!(first.callback.id, "cb1");
    assert_eq!(first.callback.kind, Some(CallbackKind::Approval));
    assert_eq!(first.callback.turn_id.as_deref(), Some("t1"));
    assert_eq!(first.callback.extra.get("title"), Some(&json!("Run rm?")));
    assert_eq!(
        first.callback.extra.get("tool_call_id"),
        Some(&json!("tc1"))
    );

    let second = &tree.callbacks[1];
    assert_eq!(second.parent_session_id.as_deref(), Some("s1"));
    assert_eq!(
        second.callback.kind,
        Some(CallbackKind::Unknown("telepathy".to_owned()))
    );
    assert_eq!(second.callback.extra.get("vibe"), Some(&json!(9)));
    assert_eq!(second.extra.get("depth"), Some(&json!(1)));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/callbacks");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
}

#[test]
fn tree_callback_round_trips_unchanged() {
    let mut value = approval_json();
    // An explicit null is not required to survive; drop it before comparing.
    value.as_object_mut().unwrap().remove("parent_session_id");
    let decoded: TreeCallback = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), value);

    let unknown = json!({
        "session_id": "s2",
        "agent_path": "p",
        "callback": {"id": "cb2", "kind": "telepathy", "vibe": [1, 2]},
        "depth": 1,
    });
    let decoded: TreeCallback = serde_json::from_value(unknown.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), unknown);
}

#[test]
fn callback_kind_round_trips() {
    for (wire, kind) in [
        ("approval", CallbackKind::Approval),
        ("user_input", CallbackKind::UserInput),
        ("auth", CallbackKind::Auth),
        ("client_tool", CallbackKind::ClientTool),
        ("client_hook", CallbackKind::ClientHook),
        ("execute_code", CallbackKind::ExecuteCode),
        ("start_subagent", CallbackKind::StartSubagent),
        ("weird", CallbackKind::Unknown("weird".to_owned())),
    ] {
        let decoded: CallbackKind = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(decoded, kind);
        assert_eq!(serde_json::to_value(&decoded).unwrap(), json!(wire));
    }
}

#[tokio::test]
async fn list_is_lenient_and_safe() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({"callbacks": [{"callback": {}}]})),
    ])
    .await;
    let cbs = agents(&stub.base_url(), 2).callbacks();
    let tree = cbs.list("s1").await.unwrap();
    assert_eq!(tree.session_id, "");
    assert!(tree.callbacks.is_empty());
    let tree = cbs.list("s1").await.unwrap();
    assert_eq!(tree.callbacks.len(), 1);
    assert_eq!(tree.callbacks[0].callback.id, "");
    assert!(tree.callbacks[0].callback.kind.is_none());
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn list_non_object_body_is_decode_error() {
    let stub = StubServer::start(vec![Reply::json(200, json!([1, 2]))]).await;
    let err = agents(&stub.base_url(), 0)
        .callbacks()
        .list("s1")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn ids_are_validated_before_any_request_and_encoded() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"session_id": "a b/c", "callbacks": []})),
        Reply::json(200, json!({"callback_id": "x"})),
    ])
    .await;
    let cbs = agents(&stub.base_url(), 0).callbacks();
    for id in ["", ".", ".."] {
        let err = cbs.list(id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{err:?}"
        );
        let err = cbs.stream(id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{err:?}"
        );
        let err = cbs
            .submit(id, "cb1", &CallbackResult::completed(json!(1)))
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{err:?}"
        );
        let err = cbs
            .submit("s1", id, &CallbackResult::completed(json!(1)))
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "callback_id"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());

    cbs.list("a b/c").await.unwrap();
    cbs.submit("s:1", "c@b/1", &CallbackResult::completed(json!(1)))
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v2/agents/sessions/a%20b%2Fc/callbacks");
    assert_eq!(
        reqs[1].path,
        "/v2/agents/sessions/s%3A1/callbacks/c%40b%2F1"
    );
}

#[tokio::test]
async fn submit_completed_posts_the_task_result_payload() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"agent_session_id": "s1", "callback_id": "cb1", "accepted_at": "now"}),
    )])
    .await;
    let ack = agents(&stub.base_url(), 0)
        .callbacks()
        .submit(
            "s1",
            "cb1",
            &CallbackResult::completed(json!({"decision": "allow"})).input(json!({"q": 1})),
        )
        .await
        .unwrap();
    assert_eq!(ack.agent_session_id.as_deref(), Some("s1"));
    assert_eq!(ack.callback_id.as_deref(), Some("cb1"));
    assert_eq!(ack.extra.get("accepted_at"), Some(&json!("now")));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/callbacks/cb1");
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "result": {
                "type": "task_result",
                "payload": {
                    "task_id": "cb1",
                    "result": {
                        "id": "cb1",
                        "input": {"q": 1},
                        "output": {"status": "completed", "value": {"decision": "allow"}},
                        "history": [],
                    },
                },
            },
        }))
    );
}

#[tokio::test]
async fn submit_completed_null_value_and_failed_and_raw_bodies() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let cbs = agents(&stub.base_url(), 0).callbacks();
    cbs.submit("s1", "c/1", &CallbackResult::completed(Value::Null))
        .await
        .unwrap();
    cbs.submit("s1", "cb2", &CallbackResult::failed("denied by user"))
        .await
        .unwrap();
    cbs.submit(
        "s1",
        "cb3",
        &CallbackResult::raw(json!({"type": "x", "n": 1})),
    )
    .await
    .unwrap();
    let reqs = stub.requests();
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "result": {
                "type": "task_result",
                "payload": {
                    "task_id": "c/1",
                    "result": {
                        "id": "c/1",
                        "input": {},
                        "output": {"status": "completed", "value": {}},
                        "history": [],
                    },
                },
            },
        }))
    );
    assert_eq!(
        reqs[1].body,
        Some(json!({
            "result": {
                "type": "task_result",
                "payload": {
                    "task_id": "cb2",
                    "result": {
                        "id": "cb2",
                        "input": {},
                        "output": {"status": "failed", "value": {}, "error": "denied by user"},
                        "history": [],
                    },
                },
            },
        }))
    );
    assert_eq!(reqs[2].body, Some(json!({"result": {"type": "x", "n": 1}})));
}

#[tokio::test]
async fn submit_is_unsafe_a_5xx_is_ambiguous_and_not_retried() {
    let stub = StubServer::start(vec![
        Reply::json(500, json!({"detail": "boom"})),
        Reply::json(200, json!({})),
    ])
    .await;
    let err = agents(&stub.base_url(), 3)
        .callbacks()
        .submit("s1", "cb1", &CallbackResult::completed(json!(true)))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn submit_4xx_maps_through_the_transport() {
    let stub = StubServer::start(vec![
        Reply::json(409, json!({"detail": "already answered"})),
        Reply::json(
            422,
            json!({"detail": [{"loc": ["body", "result"], "msg": "bad", "type": "value_error"}]}),
        ),
    ])
    .await;
    let cbs = agents(&stub.base_url(), 3).callbacks();
    let err = cbs
        .submit("s1", "cb1", &CallbackResult::completed(json!(1)))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 409, .. }), "{err:?}");
    let err = cbs
        .submit("s1", "cb1", &CallbackResult::completed(json!(1)))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Validation { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn stream_yields_typed_trees_and_an_err_item_on_a_malformed_frame() {
    let first = serde_json::to_string(&tree_json()).unwrap();
    let (head, tail) = first.split_at(first.len() / 2);
    let body: Vec<Vec<u8>> = vec![
        b": heartbeat\n\n".to_vec(),
        format!("id: 1\nevent: callbacks\ndata: {head}").into_bytes(),
        format!("{tail}\n\n").into_bytes(),
        b"data: {not json\n\n".to_vec(),
        b"data: {\"session_id\":\"s1\",\"callbacks\":[]}\r\n\r\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = agents(&stub.base_url(), 3)
        .callbacks()
        .stream("s1")
        .await
        .unwrap();

    let tree: CallbacksTree = stream.next().await.unwrap().unwrap();
    assert_eq!(tree.session_id, "s1");
    assert_eq!(tree.callbacks.len(), 2);
    assert_eq!(
        tree.callbacks[0].callback.kind,
        Some(CallbackKind::Approval)
    );
    let bad = stream.next().await.unwrap();
    assert!(matches!(bad, Err(Error::Stream { .. })), "{bad:?}");
    let empty = stream.next().await.unwrap().unwrap();
    assert!(empty.callbacks.is_empty());
    assert!(stream.next().await.is_none());

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1, "no automatic reconnect");
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/callbacks/stream");
}

#[tokio::test]
async fn stream_error_status_is_the_err_of_stream() {
    let stub = StubServer::start(vec![Reply::json(404, json!({"detail": "nope"}))]).await;
    let err = agents(&stub.base_url(), 0)
        .callbacks()
        .stream("s1")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 404, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[test]
fn callbacks_tree_decodes_through_the_shared_sse_decoder() {
    let mut dec = SseDecoder::<CallbacksTree>::new();
    let frame = format!("data: {}\n\n", tree_json());
    let mut out = dec.push(frame.as_bytes());
    out.extend(dec.finish());
    assert_eq!(out.len(), 1);
    let tree = out.into_iter().next().unwrap().unwrap();
    assert_eq!(tree.callbacks[1].callback.id, "cb2");
}
