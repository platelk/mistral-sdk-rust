//! Acceptance tests for audio sessions (`/v1/audio/sessions*`) against a
//! stub server.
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

use mistral_api::audio_sessions::{CreateSessionRequest, UpdateSessionRequest};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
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

#[tokio::test]
async fn all_four_endpoints_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // 1. create
        Reply::json(201, json!({"id": "s1", "participant_token": "tok", "server_url": "wss://example.com/rt", "created_at": "2026-01-01T00:00:00Z", "expires_at": "2026-01-01T01:00:00Z", "weird": 1})),
        // 2. get
        Reply::json(200, json!({"id": "s1", "status": "ACTIVE", "num_participants": 2, "created_at": "2026-01-01T00:00:00Z", "transcripts": []})),
        // 3. update
        Reply::json(200, json!({"id": "s1", "status": "ACTIVE", "num_participants": 2, "created_at": "2026-01-01T00:00:00Z"})),
        // 4. close (204)
        Reply::bytes(204, vec![]),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let sessions = client.audio_sessions();

    // 1. create
    let create = CreateSessionRequest {
        llm: Some(json!({"model": "mistral-large-latest"})),
        tts: Some(json!({"voice_id": "v1"})),
        stt: None,
        turn: None,
        instructions: Nullable::Value("be brief".to_owned()),
        tools: Nullable::Value(vec![json!({"type": "function"})]),
        welcome_message: Nullable::Null,
        agent_id: Nullable::Value("a1".to_owned()),
        agent_version: Nullable::Value(3),
        worker_name: Nullable::Absent,
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    };
    let created = sessions.create(&create, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("s1"));
    assert_eq!(created.participant_token.as_deref(), Some("tok"));
    assert_eq!(created.server_url.as_deref(), Some("wss://example.com/rt"));
    assert_eq!(created.extra.get("weird"), Some(&json!(1)));
    assert_eq!(stub.requests()[0].method, "POST");
    assert_eq!(stub.requests()[0].path, "/v1/audio/sessions");
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["llm"], json!({"model": "mistral-large-latest"}));
    assert_eq!(body["tts"], json!({"voice_id": "v1"}));
    assert_eq!(body["instructions"], json!("be brief"));
    assert_eq!(body["tools"], json!([{"type": "function"}]));
    assert_eq!(body["welcome_message"], Value::Null);
    assert_eq!(body["agent_id"], json!("a1"));
    assert_eq!(body["agent_version"], json!(3));
    assert_eq!(body["custom"], json!(true));
    assert!(body.get("stt").is_none());
    assert!(body.get("worker_name").is_none());

    // 2. get
    let session = sessions.get("s 1", &opts).await.unwrap();
    assert_eq!(session.id.as_deref(), Some("s1"));
    assert_eq!(session.status.as_deref(), Some("ACTIVE"));
    assert_eq!(session.num_participants, Some(2));
    assert_eq!(session.extra.get("transcripts"), Some(&json!([])));
    assert_eq!(stub.requests()[1].path, "/v1/audio/sessions/s%201");

    // 3. update (PATCH)
    let update = UpdateSessionRequest {
        instructions: Nullable::Value("be very brief".to_owned()),
        tools: Nullable::Null,
        turn: Nullable::Absent,
        stt: Nullable::Value(json!({"model": "stt-1"})),
        extra: Map::new(),
    };
    let updated = sessions.update("s1", &update, &opts).await.unwrap();
    assert_eq!(updated.id.as_deref(), Some("s1"));
    assert_eq!(stub.requests()[2].method, "PATCH");
    assert_eq!(stub.requests()[2].path, "/v1/audio/sessions/s1");
    let body = stub.requests()[2].body.clone().unwrap();
    assert_eq!(body["instructions"], json!("be very brief"));
    assert_eq!(body["tools"], Value::Null);
    assert_eq!(body["stt"], json!({"model": "stt-1"}));
    assert!(body.get("turn").is_none());

    // 4. close (204 -> Value::Null)
    let closed = sessions.close("s1", &opts).await.unwrap();
    assert_eq!(closed, Value::Null);
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v1/audio/sessions/s1");
}

#[tokio::test]
async fn invalid_ids_and_extra_keys_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let sessions = client.audio_sessions();

    for bad in ["", ".", ".."] {
        for err in [
            sessions.get(bad, &opts).await.unwrap_err(),
            sessions
                .update(bad, &UpdateSessionRequest::default(), &opts)
                .await
                .unwrap_err(),
            sessions.close(bad, &opts).await.unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    Error::InvalidConfig {
                        field: "session_id"
                    }
                ),
                "{err:?}"
            );
        }
    }

    let req = CreateSessionRequest {
        extra: Map::from_iter([("agent_id".to_owned(), json!("a"))]),
        ..CreateSessionRequest::default()
    };
    let err = sessions.create(&req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = UpdateSessionRequest {
        extra: Map::from_iter([("stt".to_owned(), json!({}))]),
        ..UpdateSessionRequest::default()
    };
    let err = sessions.update("s1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn response_round_trips_through_extra() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "s1",
            "status": "ACTIVE",
            "future_field": {"nested": [1, 2]}
        }),
    )])
    .await;
    let client = client(&stub.base_url());
    let session = client
        .audio_sessions()
        .get("s1", &RequestOptions::default())
        .await
        .unwrap();
    let wire = serde_json::to_value(&session).unwrap();
    assert_eq!(wire["future_field"], json!({"nested": [1, 2]}));
    assert_eq!(wire["id"], json!("s1"));
}
