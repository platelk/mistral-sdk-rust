//! Lead-written acceptance test for unit `agents-sessions` (plan mistral-sdk):
//! the session endpoints' wire shape against a stub server. Acceptance test of that unit (interface:
//! docs/design/interfaces/). Deterministic: zero backoff base,
//! no sleeps, no network beyond the loopback stub.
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
use mistral_agents::sessions::{
    CreateSession, ListSessions, SendMessage, SessionCommand, SessionStatus,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RetryPolicy};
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

fn session_json(id: &str) -> Value {
    json!({
        "agent_session_id": id,
        "agent_name": "a",
        "title": "t",
        "status": "running",
        "last_event_insert_seq": 7,
        "principal": {"kind": "user"},
        "created_at": "2026-01-01T00:00:00Z",
    })
}

fn is_uuid_v4(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 36
        && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
        && b[14] == b'4'
        && s.chars()
            .filter(|c| *c != '-')
            .all(|c| c.is_ascii_hexdigit())
}

#[tokio::test]
async fn create_posts_body_with_generated_key_and_parses_response() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"agent_session": session_json("s1"), "initial_turn": {"id": "t1"}}),
    )])
    .await;
    let resp = agents(&stub.base_url(), 0)
        .sessions()
        .create(&CreateSession {
            agent_name: "a".to_owned(),
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert_eq!(resp.agent_session.agent_session_id, "s1");
    assert_eq!(resp.agent_session.status, Some(SessionStatus::Running));
    assert_eq!(resp.agent_session.last_event_insert_seq, Some(7));
    assert_eq!(
        resp.agent_session.extra.get("principal"),
        Some(&json!({"kind": "user"}))
    );
    assert_eq!(resp.initial_turn.unwrap().id, "t1");

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/sessions");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
    let body = reqs[0].body.clone().unwrap();
    let key = body["idempotency_key"].as_str().unwrap();
    assert!(is_uuid_v4(key), "{key}");
    assert_eq!(body["agent_name"], "a");
    assert_eq!(body["session_protocol"], "session_v1");
    assert!(
        body.as_object().unwrap().values().all(|v| !v.is_null()),
        "no null values in {body}"
    );
}

#[tokio::test]
async fn create_keeps_caller_key_and_optional_fields() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"agent_session": session_json("s1")}),
    )])
    .await;
    let resp = agents(&stub.base_url(), 0)
        .sessions()
        .create(&CreateSession {
            agent_name: "a".to_owned(),
            idempotency_key: Some("mine".to_owned()),
            app_context: Some(json!({"x": 1})),
            session_inputs: None,
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(resp.initial_turn.is_none());
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["idempotency_key"], "mine");
    assert_eq!(body["app_context"], json!({"x": 1}));
    assert!(body.get("session_inputs").is_none(), "{body}");
}

#[tokio::test]
async fn create_retry_resends_the_same_generated_key() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({"detail": "busy"})),
        Reply::json(502, json!({"detail": "busy"})),
        Reply::json(200, json!({"agent_session": session_json("s1")})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 3).sessions();
    sessions
        .create(&CreateSession {
            agent_name: "a".to_owned(),
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    let keys: Vec<Value> = reqs
        .iter()
        .map(|r| r.body.clone().unwrap()["idempotency_key"].clone())
        .collect();
    assert_eq!(keys[0], keys[1]);
    assert_eq!(keys[1], keys[2]);
}

#[tokio::test]
async fn two_calls_get_two_keys() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"agent_session": session_json("s1")})),
        Reply::json(200, json!({"agent_session": session_json("s2")})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    let req = CreateSession {
        agent_name: "a".to_owned(),
        ..CreateSession::default()
    };
    sessions.create(&req).await.unwrap();
    sessions.create(&req).await.unwrap();
    let reqs = stub.requests();
    assert_ne!(
        reqs[0].body.clone().unwrap()["idempotency_key"],
        reqs[1].body.clone().unwrap()["idempotency_key"]
    );
}

#[tokio::test]
async fn list_sends_query_and_reads_next() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"items": [session_json("s1"), session_json("s2")], "next": "c2"}),
        ),
        Reply::json(200, json!({"items": []})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    let page = sessions
        .list(&ListSessions {
            limit: Some(2),
            cursor: Some("c1".to_owned()),
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[1].agent_session_id, "s2");
    assert_eq!(page.next.as_deref(), Some("c2"));
    let page = sessions.list(&ListSessions::default()).await.unwrap();
    assert!(page.items.is_empty());
    assert!(page.next.is_none());

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let (path, query) = reqs[0].path.split_once('?').unwrap();
    assert_eq!(path, "/v2/agents/sessions");
    let mut params: Vec<&str> = query.split('&').collect();
    params.sort_unstable();
    assert_eq!(params, ["cursor=c1", "limit=2"]);
    assert_eq!(reqs[1].path, "/v2/agents/sessions");
}

#[tokio::test]
async fn get_percent_encodes_the_id_and_keeps_unknown_status() {
    let mut s = session_json("a b/c");
    s["status"] = json!("weird");
    let stub = StubServer::start(vec![Reply::json(200, s)]).await;
    let got = agents(&stub.base_url(), 0)
        .sessions()
        .get("a b/c")
        .await
        .unwrap();
    assert_eq!(got.agent_session_id, "a b/c");
    assert_eq!(got.status, Some(SessionStatus::Unknown("weird".to_owned())));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/a%20b%2Fc");
}

#[tokio::test]
async fn session_response_is_lenient() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"agent_session_id": "s1"}))]).await;
    let got = agents(&stub.base_url(), 0)
        .sessions()
        .get("s1")
        .await
        .unwrap();
    assert_eq!(got.agent_session_id, "s1");
    assert!(got.title.is_none());
    assert!(got.status.is_none());
}

#[tokio::test]
async fn rename_distinguishes_value_null_and_absent() {
    let stub = StubServer::start(vec![
        Reply::json(200, session_json("s1")),
        Reply::json(200, session_json("s1")),
        Reply::json(200, session_json("s1")),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    sessions
        .rename("s1", Nullable::Value("New".to_owned()))
        .await
        .unwrap();
    sessions.rename("s1", Nullable::Null).await.unwrap();
    sessions.rename("s1", Nullable::Absent).await.unwrap();
    let reqs = stub.requests();
    for r in &reqs {
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/v2/agents/sessions/s1/rename");
    }
    assert_eq!(reqs[0].body, Some(json!({"title": "New"})));
    assert_eq!(reqs[1].body, Some(json!({"title": null})));
    assert_eq!(reqs[2].body, Some(json!({})));
}

#[tokio::test]
async fn rename_is_unsafe_a_5xx_is_ambiguous_and_not_retried() {
    let stub = StubServer::start(vec![Reply::json(503, json!({"detail": "busy"}))]).await;
    let err = agents(&stub.base_url(), 3)
        .sessions()
        .rename("s1", Nullable::Null)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn archive_posts_flag_and_is_unsafe() {
    let stub = StubServer::start(vec![
        Reply::json(200, session_json("s1")),
        Reply::json(500, json!({"detail": "boom"})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 3).sessions();
    let got = sessions.archive("s1", true).await.unwrap();
    assert_eq!(got.agent_session_id, "s1");
    let err = sessions.archive("s1", false).await.unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/archive");
    assert_eq!(reqs[0].body, Some(json!({"archived": true})));
    assert_eq!(reqs[1].body, Some(json!({"archived": false})));
}

#[tokio::test]
async fn message_command_body_and_ack() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"agent_session_id": "s1", "command_id": "c1"}),
    )])
    .await;
    let ack = agents(&stub.base_url(), 0)
        .sessions()
        .send_command("s1", &SessionCommand::message("hi").command_id("c1"))
        .await
        .unwrap();
    assert_eq!(ack.command_id.as_deref(), Some("c1"));
    assert_eq!(ack.agent_session_id.as_deref(), Some("s1"));
    let r = &stub.requests()[0];
    assert_eq!(r.method, "POST");
    assert_eq!(r.path, "/v2/agents/sessions/s1/commands");
    assert_eq!(
        r.body,
        Some(json!({
            "type": "message",
            "command_id": "c1",
            "source": "agents_sdk",
            "message": {"role": "user", "parts": [{"type": "text", "text": "hi"}]},
        }))
    );
}

#[tokio::test]
async fn interrupt_and_cancel_command_bodies() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"command_id": "c"})),
        Reply::json(200, json!({"command_id": "c"})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    sessions
        .send_command(
            "s1",
            &SessionCommand::interrupt()
                .command_id("i1")
                .expected_turn_id("t9"),
        )
        .await
        .unwrap();
    sessions
        .send_command("s1", &SessionCommand::cancel().command_id("x1"))
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "type": "interrupt_session",
            "command_id": "i1",
            "source": "agents_sdk",
            "reason": "interrupt requested",
            "expected_turn_id": "t9",
        }))
    );
    assert_eq!(
        reqs[1].body,
        Some(json!({
            "type": "cancel_session",
            "command_id": "x1",
            "source": "agents_sdk",
            "reason": "cancel requested",
        }))
    );
}

#[tokio::test]
async fn command_retry_resends_the_same_generated_command_id() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, json!({"command_id": "whatever"})),
    ])
    .await;
    agents(&stub.base_url(), 2)
        .sessions()
        .send_command("s1", &SessionCommand::message("hi"))
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    let a = reqs[0].body.clone().unwrap()["command_id"].clone();
    let b = reqs[1].body.clone().unwrap()["command_id"].clone();
    assert!(is_uuid_v4(a.as_str().unwrap()), "{a}");
    assert_eq!(a, b);
}

#[tokio::test]
async fn send_message_is_camel_case_and_retries_with_the_same_key() {
    let stub = StubServer::start(vec![
        Reply::json(504, json!({})),
        Reply::json(
            200,
            json!({"messageEntryId": "m1", "turnId": "t1", "steered": false}),
        ),
    ])
    .await;
    let resp = agents(&stub.base_url(), 2)
        .sessions()
        .send_message("s1", &SendMessage::text("hi"))
        .await
        .unwrap();
    assert_eq!(resp.message_entry_id.as_deref(), Some("m1"));
    assert_eq!(resp.turn_id.as_deref(), Some("t1"));
    assert_eq!(resp.steered, Some(false));
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/message/send");
    let body = reqs[0].body.clone().unwrap();
    let key = body["idempotencyKey"].as_str().unwrap().to_owned();
    assert!(is_uuid_v4(&key), "{key}");
    assert_eq!(
        body,
        json!({
            "message": [{"type": "text", "text": "hi"}],
            "idempotencyKey": key,
            "source": "agents_sdk",
        })
    );
    assert_eq!(reqs[1].body, Some(body));
}

#[tokio::test]
async fn send_message_keeps_the_caller_key() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"turnId": "t1"}))]).await;
    agents(&stub.base_url(), 0)
        .sessions()
        .send_message("s1", &SendMessage::text("hi").idempotency_key("k1"))
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body.clone().unwrap()["idempotencyKey"],
        "k1"
    );
}

#[tokio::test]
async fn history_sends_limit_and_cursor_and_reads_next_cursor() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({
                "events": [
                    {"sequence": "1", "event": {"type": "a"}},
                    {"sequence": "2", "event": {"type": "b"}},
                ],
                "nextCursor": "2",
            }),
        ),
        Reply::json(200, json!({"events": [], "nextCursor": null})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    let page = sessions.history("s1", 10, None).await.unwrap();
    assert_eq!(page.events.len(), 2);
    assert_eq!(page.events[0].sequence, "1");
    assert_eq!(page.events[1].event, json!({"type": "b"}));
    assert_eq!(page.next_cursor.as_deref(), Some("2"));
    let page = sessions.history("s1", 5, Some("2")).await.unwrap();
    assert!(page.events.is_empty());
    assert!(page.next_cursor.is_none());
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(
        reqs[0].path,
        "/v2/agents/sessions/s1/events/history?limit=10"
    );
    let (path, query) = reqs[1].path.split_once('?').unwrap();
    assert_eq!(path, "/v2/agents/sessions/s1/events/history");
    let mut params: Vec<&str> = query.split('&').collect();
    params.sort_unstable();
    assert_eq!(params, ["cursor=2", "limit=5"]);
}

#[tokio::test]
async fn events_stream_decodes_frames_and_ends_without_reconnecting() {
    let body: Vec<Vec<u8>> = vec![
        b": heartbeat\n\nid: 1\nevent: e\ndata: {\"sequence\":\"1\",".to_vec(),
        b"\"event\":{\"k\":1}}\n\n".to_vec(),
        b"data: not json\n\n".to_vec(),
        b"data: {\"sequence\":\"2\",\"event\":{}}\r\n\r\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = agents(&stub.base_url(), 3)
        .sessions()
        .events("s1", Some("0"))
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.sequence, "1");
    assert_eq!(first.event, json!({"k": 1}));
    let bad = stream.next().await.unwrap();
    assert!(matches!(bad, Err(Error::Stream { .. })), "{bad:?}");
    let second = stream.next().await.unwrap().unwrap();
    assert_eq!(second.sequence, "2");
    assert!(stream.next().await.is_none());

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1, "no automatic reconnect");
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/events?cursor=0");
}

#[tokio::test]
async fn events_without_cursor_and_error_status() {
    let stub = StubServer::start(vec![Reply::json(404, json!({"detail": "nope"}))]).await;
    let err = agents(&stub.base_url(), 0)
        .sessions()
        .events("s1", None)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 404, .. }), "{err:?}");
    assert_eq!(stub.requests()[0].path, "/v2/agents/sessions/s1/events");
}
