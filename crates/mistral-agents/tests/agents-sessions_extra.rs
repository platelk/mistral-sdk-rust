//! Extra tests for unit `agents-sessions`: the rules of INTERFACE.md and
//! WAVE2-DECISIONS.md that the lead's acceptance tests leave out (id
//! validation and encoding, query building, decode mapping, keyed retries,
//! the SSE stream's error passthrough). Deterministic: zero backoff base,
//! no real sleeps, no network beyond the loopback stub.

#![allow(
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use futures_util::StreamExt;
use mistral_agents::Agents;
use mistral_agents::sessions::{
    CreateSession, EventStream, ListSessions, SendMessage, SessionCommand,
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
        "status": "running",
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

#[test]
fn entry_point_and_stream_traits() {
    fn assert_clone_debug<T: Clone + std::fmt::Debug>() {}
    fn assert_send_unpin_debug<T: Send + Unpin + std::fmt::Debug>() {}
    assert_clone_debug::<Agents>();
    assert_send_unpin_debug::<EventStream>();
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let sessions = agents(&stub.base_url(), 3).sessions();
    for id in ["", ".", ".."] {
        assert!(
            matches!(
                sessions.get(id).await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
        assert!(
            matches!(
                sessions.rename(id, Nullable::Absent).await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
        assert!(
            matches!(
                sessions.archive(id, true).await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
        assert!(
            matches!(
                sessions
                    .send_command(id, &SessionCommand::interrupt())
                    .await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
        assert!(
            matches!(
                sessions.send_message(id, &SendMessage::text("hi")).await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
        assert!(
            matches!(
                sessions.history(id, 10, None).await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
        assert!(
            matches!(
                sessions.events(id, None).await,
                Err(Error::InvalidConfig { field: "id" })
            ),
            "{id}"
        );
    }
    assert!(
        stub.requests().is_empty(),
        "validation runs before transport"
    );
}

#[tokio::test]
async fn ids_are_percent_encoded_as_one_path_segment() {
    let stub = StubServer::start(vec![Reply::json(200, session_json("x"))]).await;
    agents(&stub.base_url(), 0)
        .sessions()
        .get("a:b@c~d.e-f_g9 é")
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].path,
        "/v2/agents/sessions/a%3Ab%40c~d.e-f_g9%20%C3%A9"
    );
}

#[tokio::test]
async fn list_sends_only_the_set_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"items": []})),
        Reply::json(200, json!({"items": []})),
        Reply::json(200, json!({"items": []})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    sessions
        .list(&ListSessions {
            include_archived: Some(false),
            ..ListSessions::default()
        })
        .await
        .unwrap();
    sessions
        .list(&ListSessions {
            limit: Some(7),
            include_archived: Some(true),
            ..ListSessions::default()
        })
        .await
        .unwrap();
    sessions
        .list(&ListSessions {
            cursor: Some("c".to_owned()),
            ..ListSessions::default()
        })
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v2/agents/sessions?include_archived=false");
    assert_eq!(
        reqs[1].path,
        "/v2/agents/sessions?limit=7&include_archived=true"
    );
    assert_eq!(reqs[2].path, "/v2/agents/sessions?cursor=c");
}

#[tokio::test]
async fn create_omits_json_null_optional_fields() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"agent_session": session_json("s1")}),
    )])
    .await;
    agents(&stub.base_url(), 0)
        .sessions()
        .create(&CreateSession {
            agent_name: "a".to_owned(),
            app_context: Some(Value::Null),
            session_inputs: Some(json!({"in": 1})),
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let body = stub.requests()[0].body.clone().unwrap();
    assert!(body.get("app_context").is_none(), "{body}");
    assert_eq!(body["session_inputs"], json!({"in": 1}));
    assert!(
        body.as_object().unwrap().values().all(|v| !v.is_null()),
        "no null values in {body}"
    );
}

#[tokio::test]
async fn a_non_json_2xx_body_is_a_decode_error() {
    let stub = StubServer::start(vec![Reply::bytes(200, b"not json".to_vec())]).await;
    let err = agents(&stub.base_url(), 0)
        .sessions()
        .get("s1")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn a_non_object_2xx_body_is_a_decode_error() {
    let stub = StubServer::start(vec![Reply::json(200, json!([1, 2]))]).await;
    let err = agents(&stub.base_url(), 0)
        .sessions()
        .get("s1")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn a_422_maps_to_validation() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{"loc": ["body", "agent_name"], "msg": "required", "type": "missing"}]}),
    )])
    .await;
    let err = agents(&stub.base_url(), 0)
        .sessions()
        .create(&CreateSession::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Validation { .. }), "{err:?}");
}

#[tokio::test]
async fn a_missing_session_id_decodes_empty_and_a_wrong_typed_one_fails() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"agent_name": "a"})),
        Reply::json(200, json!({"agent_session_id": 5})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    let got = sessions.get("s1").await.unwrap();
    assert_eq!(got.agent_session_id, "");
    assert_eq!(got.agent_name.as_deref(), Some("a"));
    let err = sessions.get("s1").await.unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn message_command_can_carry_expected_turn_id() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"command_id": "c1"}))]).await;
    agents(&stub.base_url(), 0)
        .sessions()
        .send_command(
            "s1",
            &SessionCommand::message("hi")
                .command_id("c1")
                .expected_turn_id("t1"),
        )
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body,
        Some(json!({
            "type": "message",
            "command_id": "c1",
            "source": "agents_sdk",
            "message": {"role": "user", "parts": [{"type": "text", "text": "hi"}]},
            "expected_turn_id": "t1",
        }))
    );
}

#[tokio::test]
async fn two_send_message_calls_get_two_generated_keys() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"turnId": "t1"})),
        Reply::json(200, json!({"turnId": "t2"})),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    sessions
        .send_message("s1", &SendMessage::text("a"))
        .await
        .unwrap();
    sessions
        .send_message("s1", &SendMessage::text("b"))
        .await
        .unwrap();
    let reqs = stub.requests();
    let a = reqs[0].body.clone().unwrap()["idempotencyKey"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = reqs[1].body.clone().unwrap()["idempotencyKey"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(is_uuid_v4(&a), "{a}");
    assert!(is_uuid_v4(&b), "{b}");
    assert_ne!(a, b);
}

#[tokio::test]
async fn history_always_sends_the_limit() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"events": []}))]).await;
    agents(&stub.base_url(), 0)
        .sessions()
        .history("s1", 0, None)
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].path,
        "/v2/agents/sessions/s1/events/history?limit=0"
    );
}

#[tokio::test]
async fn responses_keep_unknown_fields_in_extra() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"messageEntryId": "m1", "future": 1})),
        Reply::json(
            200,
            json!({
                "events": [{"sequence": "9", "event": {}, "x": true}],
                "nextCursor": null,
                "z": 2,
            }),
        ),
    ])
    .await;
    let sessions = agents(&stub.base_url(), 0).sessions();
    let sent = sessions
        .send_message("s1", &SendMessage::text("hi"))
        .await
        .unwrap();
    assert_eq!(sent.message_entry_id.as_deref(), Some("m1"));
    assert_eq!(sent.extra.get("future"), Some(&json!(1)));
    let page = sessions.history("s1", 3, None).await.unwrap();
    assert_eq!(page.events[0].sequence, "9");
    assert_eq!(page.events[0].extra.get("x"), Some(&json!(true)));
    assert!(page.next_cursor.is_none());
    assert_eq!(page.extra.get("z"), Some(&json!(2)));
}

#[tokio::test]
async fn events_rate_limited_after_the_transports_retries() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(429, json!({})).with_header("retry-after", "0"),
    ])
    .await;
    let err = agents(&stub.base_url(), 1)
        .sessions()
        .events("s1", None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { attempts: 2, .. }),
        "{err:?}"
    );
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/events");
}

#[tokio::test(start_paused = true)]
async fn events_passes_a_stream_error_through_as_one_err_item() {
    // The stub answers the status line and one frame, then stalls: the
    // client's idle timeout yields one `Err` item and ends the stream.
    let stub = StubServer::start(vec![
        Reply::stall(
            200,
            vec![b"data: {\"sequence\":\"1\",\"event\":{}}\n\n".to_vec()],
        )
        .with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = agents(&stub.base_url(), 0)
        .sessions()
        .events("s1", None)
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.sequence, "1");
    let err = stream.next().await.unwrap();
    assert!(matches!(err, Err(Error::Timeout)), "{err:?}");
    assert!(stream.next().await.is_none());
    assert_eq!(
        stub.requests().len(),
        1,
        "no reconnect after the stream opened"
    );
}
