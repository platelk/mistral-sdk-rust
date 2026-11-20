//! Extra tests for unit `agents-crud-callbacks`: the rules of INTERFACE.md
//! and WAVE2-DECISIONS.md that the lead's acceptance tests leave out (null
//! and missing decoding of every response field and container, every set
//! `create` field on the wire, verbatim `null`s in `extra` and nested
//! configs, submit validation precedence, `CallbackResult` bodies,
//! non-object 2xx bodies on every typed endpoint, the callback stream's
//! first item before the body ends and post-open error passthrough).
//! Deterministic: zero backoff base, no real sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names,
    clippy::too_many_lines,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use futures_util::StreamExt;
use mistral_agents::Agents;
use mistral_agents::agents::{
    AgentDetail, AgentPage, AgentSource, AgentsApi, CreateAgent, ListAgents, ManagedAgent,
};
use mistral_agents::callbacks::{
    CallbackKind, CallbackResult, CallbackStream, Callbacks, CallbacksTree,
};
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

#[test]
fn accessor_and_stream_traits() {
    fn assert_clone_debug<T: Clone + std::fmt::Debug>() {}
    fn assert_send_unpin_debug<T: Send + Unpin + std::fmt::Debug>() {}
    assert_clone_debug::<Agents>();
    assert_clone_debug::<AgentsApi>();
    assert_clone_debug::<Callbacks>();
    assert_send_unpin_debug::<CallbackStream>();
}

#[tokio::test]
async fn every_response_field_and_container_decodes_from_null_and_missing() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({"items": null, "nextCursor": null, "z": null})),
        Reply::json(200, json!({})),
        Reply::json(
            200,
            json!({
                "agent_id": null,
                "agent_name": null,
                "deployment_name": null,
                "source": null,
                "is_active": null,
                "managed": null,
                "rollout_status": null,
                "message": null,
                "build_phase": null,
                "build_message": null,
                "build_commit_sha": null,
                "build_started_at": null,
                "chat_url": null,
                "console_url": null,
                "session_input_schemas": null,
                "required_session_input_ids": null,
                "service_id": null,
                "future": null,
            }),
        ),
        Reply::json(
            200,
            json!({"session_id": null, "callbacks": null, "rev": null}),
        ),
        Reply::json(
            200,
            json!({"agent_session_id": null, "callback_id": null, "x": null}),
        ),
    ])
    .await;
    let entry = agents(&stub.base_url(), 0);

    let created = entry
        .agents()
        .create(&CreateAgent::new("n", "w", "u"))
        .await
        .unwrap();
    assert_eq!(created, ManagedAgent::default());

    let page = entry.agents().list(&ListAgents::default()).await.unwrap();
    assert!(page.items.is_empty());
    assert!(page.next_cursor.is_none());
    assert_eq!(page.extra.get("z"), Some(&Value::Null));

    let detail = entry.agents().get("ag1").await.unwrap();
    assert_eq!(detail, AgentDetail::default());

    let by_name = entry.agents().get_by_name("n").await.unwrap();
    assert_eq!(by_name.agent_id, "");
    assert!(by_name.agent_name.is_none());
    assert!(by_name.source.is_none());
    assert!(by_name.is_active.is_none());
    assert!(by_name.rollout_status.is_none());
    assert!(by_name.session_input_schemas.is_none());
    assert!(by_name.required_session_input_ids.is_none());
    assert_eq!(by_name.extra.get("future"), Some(&Value::Null));

    let tree = entry.callbacks().list("s1").await.unwrap();
    assert_eq!(tree.session_id, "");
    assert!(tree.callbacks.is_empty());
    assert_eq!(tree.extra.get("rev"), Some(&Value::Null));

    let ack = entry
        .callbacks()
        .submit("s1", "cb1", &CallbackResult::completed(json!(1)))
        .await
        .unwrap();
    assert!(ack.agent_session_id.is_none());
    assert!(ack.callback_id.is_none());
    assert_eq!(ack.extra.get("x"), Some(&Value::Null));

    // A wrong-typed container still fails decoding.
    let stub = StubServer::start(vec![Reply::json(200, json!({"items": "no"}))]).await;
    let err = agents(&stub.base_url(), 0)
        .agents()
        .list(&ListAgents::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn every_typed_response_field_decodes_from_a_valid_value() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({
                "agent_id": "ag1",
                "agent_name": "n",
                "service_id": "svc",
                "chat_url": "https://chat",
                "console_url": "https://console",
                "z": 1,
            }),
        ),
        Reply::json(
            200,
            json!({
                "items": [{
                    "agent_id": "a1",
                    "agent_name": "n",
                    "workflow_name": "wf",
                    "deployment_name": "dep",
                    "source": "partner",
                    "is_active": true,
                    "managed": false,
                    "chat_url": "c",
                    "console_url": "k",
                    "y": 2,
                }],
                "nextCursor": "c2",
                "z": 3,
            }),
        ),
        Reply::json(
            200,
            json!({
                "agent_id": "ag1",
                "agent_name": "n",
                "deployment_name": "dep",
                "source": "workspace",
                "is_active": true,
                "managed": true,
                "rollout_status": "rolling",
                "message": "m",
                "build_phase": "building",
                "build_message": "bm",
                "build_commit_sha": "sha",
                "build_started_at": "2026-01-01T00:00:00Z",
                "chat_url": "c",
                "console_url": "k",
                "session_input_schemas": {"repo": {"type": "string"}},
                "required_session_input_ids": ["repo"],
                "service_id": "svc",
                "future_field": {"x": 1},
            }),
        ),
        Reply::json(
            200,
            json!({
                "session_id": "s1",
                "callbacks": [{
                    "session_id": "s1",
                    "parent_session_id": "p",
                    "agent_path": "root",
                    "callback": {"id": "cb1", "kind": "client_tool", "turn_id": "t1", "tool": "x"},
                    "depth": 1,
                }],
                "revision": 7,
            }),
        ),
        Reply::json(
            200,
            json!({"agent_session_id": "s1", "callback_id": "cb1", "accepted": "now"}),
        ),
    ])
    .await;
    let entry = agents(&stub.base_url(), 0);

    let created = entry
        .agents()
        .create(&CreateAgent::new("n", "w", "u"))
        .await
        .unwrap();
    assert_eq!(created.agent_id, "ag1");
    assert_eq!(created.agent_name.as_deref(), Some("n"));
    assert_eq!(created.service_id.as_deref(), Some("svc"));
    assert_eq!(created.chat_url.as_deref(), Some("https://chat"));
    assert_eq!(created.console_url.as_deref(), Some("https://console"));
    assert_eq!(created.extra.get("z"), Some(&json!(1)));

    let page: AgentPage = entry.agents().list(&ListAgents::default()).await.unwrap();
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.agent_id, "a1");
    assert_eq!(item.agent_name.as_deref(), Some("n"));
    assert_eq!(item.workflow_name.as_deref(), Some("wf"));
    assert_eq!(item.deployment_name.as_deref(), Some("dep"));
    assert_eq!(
        item.source,
        Some(AgentSource::Unknown("partner".to_owned()))
    );
    assert_eq!(item.is_active, Some(true));
    assert_eq!(item.managed, Some(false));
    assert_eq!(item.chat_url.as_deref(), Some("c"));
    assert_eq!(item.console_url.as_deref(), Some("k"));
    assert_eq!(item.extra.get("y"), Some(&json!(2)));
    assert_eq!(page.next_cursor.as_deref(), Some("c2"));
    assert_eq!(page.extra.get("z"), Some(&json!(3)));

    let detail = entry.agents().get("ag1").await.unwrap();
    assert_eq!(detail.agent_id, "ag1");
    assert_eq!(detail.agent_name.as_deref(), Some("n"));
    assert_eq!(detail.deployment_name.as_deref(), Some("dep"));
    assert_eq!(detail.source, Some(AgentSource::Workspace));
    assert_eq!(detail.is_active, Some(true));
    assert_eq!(detail.managed, Some(true));
    assert_eq!(detail.rollout_status.as_deref(), Some("rolling"));
    assert_eq!(detail.message.as_deref(), Some("m"));
    assert_eq!(detail.build_phase.as_deref(), Some("building"));
    assert_eq!(detail.build_message.as_deref(), Some("bm"));
    assert_eq!(detail.build_commit_sha.as_deref(), Some("sha"));
    assert_eq!(
        detail.build_started_at.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
    assert_eq!(detail.chat_url.as_deref(), Some("c"));
    assert_eq!(detail.console_url.as_deref(), Some("k"));
    assert_eq!(
        detail.session_input_schemas,
        Some(json!({"repo": {"type": "string"}}))
    );
    assert_eq!(
        detail.required_session_input_ids,
        Some(vec!["repo".to_owned()])
    );
    assert_eq!(detail.service_id.as_deref(), Some("svc"));
    assert_eq!(detail.extra.get("future_field"), Some(&json!({"x": 1})));

    let tree: CallbacksTree = entry.callbacks().list("s1").await.unwrap();
    assert_eq!(tree.session_id, "s1");
    assert_eq!(tree.callbacks.len(), 1);
    assert_eq!(tree.callbacks[0].session_id, "s1");
    assert_eq!(tree.callbacks[0].parent_session_id.as_deref(), Some("p"));
    assert_eq!(tree.callbacks[0].agent_path.as_deref(), Some("root"));
    assert_eq!(tree.callbacks[0].callback.id, "cb1");
    assert_eq!(
        tree.callbacks[0].callback.kind,
        Some(CallbackKind::ClientTool)
    );
    assert_eq!(tree.callbacks[0].callback.turn_id.as_deref(), Some("t1"));
    assert_eq!(
        tree.callbacks[0].callback.extra.get("tool"),
        Some(&json!("x"))
    );
    assert_eq!(tree.callbacks[0].extra.get("depth"), Some(&json!(1)));
    assert_eq!(tree.extra.get("revision"), Some(&json!(7)));

    let ack = entry
        .callbacks()
        .submit("s1", "cb1", &CallbackResult::completed(json!(1)))
        .await
        .unwrap();
    assert_eq!(ack.agent_session_id.as_deref(), Some("s1"));
    assert_eq!(ack.callback_id.as_deref(), Some("cb1"));
    assert_eq!(ack.extra.get("accepted"), Some(&json!("now")));
}

#[tokio::test]
async fn create_sends_every_set_typed_field_and_verbatim_nulls_in_extra_and_configs() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"agent_id": "ag1"}))]).await;
    let mut req = CreateAgent::new("name", "wf", "https://github.com/o/r");
    req.revision = Some("v1".to_owned());
    req.working_dir = Some("dir".to_owned());
    req.dockerfile_path = Some("Dockerfile".to_owned());
    req.is_hardened = false;
    req.description = Some("desc".to_owned());
    req.harness_config = Some(json!({"model": "m", "opt": null}));
    req.sandbox_config = Some(json!({"image": "img"}));
    req.skills = vec![json!({"name": "s"})];
    req.connectors = vec![json!({"id": "c"})];
    req.connector_selection = Some(json!({"mode": "auto"}));
    req.mcp_servers = vec![json!({"url": "u"})];
    req.secret_bindings = vec![json!({"name": "S", "value": "v"})];
    req.session_input_schemas = Some(json!({"repo": {"type": "string"}}));
    req.default_subagent_policy = Some(json!({"max": 2}));
    req.sdk_version = Some("1.2.3".to_owned());
    req.extra.insert("note".to_owned(), Value::Null);
    req.extra.insert("flag".to_owned(), json!(true));
    agents(&stub.base_url(), 0)
        .agents()
        .create(&req)
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body,
        Some(json!({
            "agent_name": "name",
            "workflow_name": "wf",
            "github_url": "https://github.com/o/r",
            "revision": "v1",
            "working_dir": "dir",
            "dockerfile_path": "Dockerfile",
            "is_hardened": false,
            "description": "desc",
            "harness_config": {"model": "m", "opt": null},
            "sandbox_config": {"image": "img"},
            "skills": [{"name": "s"}],
            "connectors": [{"id": "c"}],
            "connector_selection": {"mode": "auto"},
            "mcp_servers": [{"url": "u"}],
            "secret_bindings": [{"name": "S", "value": "v"}],
            "session_input_schemas": {"repo": {"type": "string"}},
            "default_subagent_policy": {"max": 2},
            "sdk_version": "1.2.3",
            "note": null,
            "flag": true,
        }))
    );
}

#[tokio::test]
async fn create_omits_null_typed_fields_and_empty_vecs() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"agent_id": "ag1"}))]).await;
    let mut req = CreateAgent::new("n", "w", "u");
    req.harness_config = Some(Value::Null);
    req.sandbox_config = Some(Value::Null);
    req.connector_selection = Some(Value::Null);
    req.session_input_schemas = Some(Value::Null);
    req.default_subagent_policy = Some(Value::Null);
    agents(&stub.base_url(), 0)
        .agents()
        .create(&req)
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body,
        Some(json!({
            "agent_name": "n",
            "workflow_name": "w",
            "github_url": "u",
            "is_hardened": true,
        }))
    );
}

#[tokio::test]
async fn callback_result_bodies_raw_non_object_null_completed_and_input_last_wins() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let cbs = agents(&stub.base_url(), 0).callbacks();
    // raw with a non-object value: sent verbatim.
    cbs.submit("s1", "cb1", &CallbackResult::raw(json!(42)))
        .await
        .unwrap();
    // completed(Null): the value is sent as {}.
    cbs.submit("s1", "cb2", &CallbackResult::completed(Value::Null))
        .await
        .unwrap();
    // chained input: the last call wins.
    cbs.submit(
        "s1",
        "cb3",
        &CallbackResult::completed(json!("ok"))
            .input(json!({"a": 1}))
            .input(json!({"b": 2})),
    )
    .await
    .unwrap();
    // raw ignores input.
    cbs.submit(
        "s1",
        "cb4",
        &CallbackResult::raw(json!({"r": 1})).input(json!({"ignored": true})),
    )
    .await
    .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].body, Some(json!({"result": 42})));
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
                        "output": {"status": "completed", "value": {}},
                        "history": [],
                    },
                },
            },
        }))
    );
    let body = reqs[2].body.clone().unwrap();
    assert_eq!(body["result"]["payload"]["task_id"], json!("cb3"));
    assert_eq!(
        body["result"]["payload"]["result"]["input"],
        json!({"b": 2})
    );
    assert_eq!(
        body["result"]["payload"]["result"]["output"],
        json!({"status": "completed", "value": "ok"})
    );
    assert_eq!(reqs[3].body, Some(json!({"result": {"r": 1}})));
}

#[tokio::test]
async fn submit_validates_the_session_id_before_the_callback_id() {
    let stub = StubServer::start(vec![]).await;
    let cbs = agents(&stub.base_url(), 0).callbacks();
    for (session, callback, field) in [
        ("", "", "id"),
        ("s1", "", "callback_id"),
        ("..", "..", "id"),
        ("s1", ".", "callback_id"),
    ] {
        let err = cbs
            .submit(session, callback, &CallbackResult::completed(json!(1)))
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: f } if f == field),
            "session {session:?} callback {callback:?}: {err:?}"
        );
    }
    assert!(
        stub.requests().is_empty(),
        "validation runs before transport"
    );
}

#[tokio::test]
async fn a_non_object_2xx_body_is_a_decode_error_on_every_typed_endpoint() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!([1, 2])),         // create
        Reply::json(200, json!("text")),         // list
        Reply::json(200, json!(42)),             // get
        Reply::json(200, json!([1])),            // get_by_name
        Reply::json(200, json!(true)),           // callbacks list
        Reply::json(200, json!([1, 2])),         // submit
        Reply::bytes(200, b"not json".to_vec()), // callbacks list, non-JSON
    ])
    .await;
    let entry = agents(&stub.base_url(), 0);
    let err = entry
        .agents()
        .create(&CreateAgent::new("n", "w", "u"))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    let err = entry
        .agents()
        .list(&ListAgents::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    let err = entry.agents().get("ag1").await.unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    let err = entry.agents().get_by_name("n").await.unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    let err = entry.callbacks().list("s1").await.unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    let err = entry
        .callbacks()
        .submit("s1", "cb1", &CallbackResult::completed(json!(1)))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    let err = entry.callbacks().list("s1").await.unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 7);
}

#[tokio::test(start_paused = true)]
async fn stream_yields_its_first_item_while_the_stub_stalls_after_the_first_frame() {
    // The stub answers the status line and one frame, then stalls forever:
    // the first item must arrive before the end of the body, proving no
    // whole-body buffering.
    let stub = StubServer::start(vec![
        Reply::stall(
            200,
            vec![
                b"data: {\"session_id\":\"s1\",\"callbacks\":[{\"session_id\":\"s1\",\"callback\":{\"id\":\"cb1\",\"kind\":\"approval\"}}]}\n\n".to_vec(),
            ],
        )
        .with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = agents(&stub.base_url(), 0)
        .callbacks()
        .stream("s1")
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.session_id, "s1");
    assert_eq!(first.callbacks.len(), 1);
    assert_eq!(first.callbacks[0].callback.id, "cb1");
    assert_eq!(
        first.callbacks[0].callback.kind,
        Some(CallbackKind::Approval)
    );
    // A post-open error passes through as one Err item, then the stream ends.
    let err = stream.next().await.unwrap();
    assert!(matches!(err, Err(Error::Timeout)), "{err:?}");
    assert!(stream.next().await.is_none());
    assert_eq!(
        stub.requests().len(),
        1,
        "no reconnect after the stream opened"
    );
}

#[tokio::test]
async fn stream_passes_a_post_open_transport_error_through_as_one_err_item() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // A one-shot server answers 200 with one complete SSE frame, then a
    // truncated chunk and a close: the transport fails after the first item.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0_u8; 4096];
        let _ = socket.read(&mut buf).await;
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\ncontent-type: text/event-stream\r\n\r\n",
            )
            .await;
        let frame = b"data: {\"session_id\":\"s1\",\"callbacks\":[]}\n\n";
        let head = format!("{:x}\r\n", frame.len());
        let _ = socket.write_all(head.as_bytes()).await;
        let _ = socket.write_all(frame).await;
        let _ = socket.write_all(b"\r\n").await;
        let _ = socket.write_all(b"5\r\nhe").await;
        let _ = socket.shutdown().await;
    });
    let base = format!("http://{addr}");
    let mut stream = agents(&base, 3).callbacks().stream("s1").await.unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.session_id, "s1");
    assert!(first.callbacks.is_empty());
    let err = stream.next().await.unwrap();
    assert!(matches!(err, Err(Error::Transport { .. })), "{err:?}");
    assert!(
        stream.next().await.is_none(),
        "the stream ends after the failure"
    );
}
