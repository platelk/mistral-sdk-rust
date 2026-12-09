//! Acceptance tests for audio agents (`/v1/audio/agents*`) against a stub
//! server.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::audio_agents::{
    AgentPageQuery, AudioAgentCreateRequest, AudioAgentUpdateRequest, GetAudioAgentQuery,
    ListAudioAgentsQuery,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Map, json};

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
async fn crud_and_pages_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // list (200)
        Reply::json(200, json!({
            "data": [{"id": "a1", "owner_id": "u1", "created_at": "2026-01-01T00:00:00Z",
                      "updated_at": "2026-01-02T00:00:00Z", "name": "agent", "version": 2,
                      "configuration": {"llm": {"model": "mistral-large-latest"}}, "weird": 5}],
            "next_page_token": "tok2"
        })),
        // create (200)
        Reply::json(200, json!({"id": "a1", "owner_id": "u1", "name": "agent", "description": null, "version": 1})),
        // get (200)
        Reply::json(200, json!({"id": "a1", "name": "agent", "version": 3})),
        // update (200)
        Reply::json(200, json!({"id": "a1", "name": "agent2", "version": 4})),
        // delete (204, empty)
        Reply::bytes(204, Vec::new()),
        // list_versions (200)
        Reply::json(200, json!({"data": [{"id": "a1", "version": 1}, {"id": "a1", "version": 2}], "next_page_token": null})),
        // list_sessions (200)
        Reply::json(200, json!({
            "data": [{"id": "s1", "agent_id": "a1", "started_at": "2026-01-03T00:00:00Z",
                      "duration": 42, "phone_number_id": "p1",
                      "bridge_metadata": {"type": "amazon_connect", "context_id": "ctx"}}],
            "next_page_token": "tok3"
        })),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let aa = client.audio_agents();

    let query = ListAudioAgentsQuery {
        page_size: Some(5),
        page_token: Nullable::Value("tok1".to_owned()),
        search: Nullable::Null,
    };
    let page = aa.list(&query, &opts).await.unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].id.as_deref(), Some("a1"));
    assert_eq!(page.data[0].version, Nullable::Value(2));
    assert_eq!(
        page.data[0].configuration,
        Nullable::Value(json!({"llm": {"model": "mistral-large-latest"}}))
    );
    assert_eq!(page.data[0].extra.get("weird"), Some(&json!(5)));
    assert_eq!(page.next_page_token, Nullable::Value("tok2".to_owned()));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(
        reqs[0].path,
        "/v1/audio/agents?page_size=5&page_token=tok1&search="
    );

    let mut create_req = AudioAgentCreateRequest::new("agent", json!({"llm": {"model": "m"}}));
    create_req.description = Nullable::Value("desc".to_owned());
    create_req.extra = Map::from_iter([("future".to_owned(), json!(1))]);
    let created = aa.create(&create_req, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("a1"));
    assert_eq!(created.description, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/audio/agents");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("agent"));
    assert_eq!(body["description"], json!("desc"));
    assert_eq!(body["configuration"]["llm"]["model"], json!("m"));
    assert_eq!(body["future"], json!(1));

    let got = aa
        .get(
            "a 1",
            &GetAudioAgentQuery {
                version: Nullable::Value(3),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(got.version, Nullable::Value(3));
    assert_eq!(stub.requests()[2].path, "/v1/audio/agents/a%201?version=3");

    let update_req = AudioAgentUpdateRequest::new("agent2", json!({"tts": {"voice_id": "v1"}}));
    let updated = aa.update("a1", &update_req, &opts).await.unwrap();
    assert_eq!(updated.name, Nullable::Value("agent2".to_owned()));
    let reqs = stub.requests();
    assert_eq!(reqs[3].method, "PUT");
    assert_eq!(reqs[3].path, "/v1/audio/agents/a1");
    assert_eq!(reqs[3].body.clone().unwrap()["name"], json!("agent2"));

    aa.delete("a1", &opts).await.unwrap();
    assert_eq!(stub.requests()[4].method, "DELETE");
    assert_eq!(stub.requests()[4].path, "/v1/audio/agents/a1");

    let versions = aa
        .list_versions(
            "a1",
            &AgentPageQuery {
                page_size: Some(2),
                page_token: Nullable::Absent,
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(versions.data.len(), 2);
    assert_eq!(versions.data[1].version, Nullable::Value(2));
    assert_eq!(versions.next_page_token, Nullable::Null);
    assert_eq!(
        stub.requests()[5].path,
        "/v1/audio/agents/a1/versions?page_size=2"
    );

    let sessions = aa
        .list_sessions("a1", &AgentPageQuery::default(), &opts)
        .await
        .unwrap();
    assert_eq!(sessions.data.len(), 1);
    assert_eq!(sessions.data[0].duration, Nullable::Value(42));
    assert_eq!(
        sessions.data[0].phone_number_id,
        Nullable::Value("p1".to_owned())
    );
    assert_eq!(
        sessions.data[0].bridge_metadata,
        Nullable::Value(json!({"type": "amazon_connect", "context_id": "ctx"}))
    );
    assert_eq!(sessions.next_page_token, Nullable::Value("tok3".to_owned()));
    assert_eq!(stub.requests()[6].path, "/v1/audio/agents/a1/sessions");
}

#[tokio::test]
async fn extra_key_guard_and_segment_validation() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let aa = client.audio_agents();
    let opts = RequestOptions::default();

    let mut req = AudioAgentCreateRequest::new("n", json!({}));
    req.extra = Map::from_iter([("configuration".to_owned(), json!({}))]);
    let err = aa.create(&req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let err = aa.delete("", &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "agent_id" }));
    let err = aa
        .get("..", &GetAudioAgentQuery::default(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "agent_id" }));
    let err = aa
        .list_sessions(".", &AgentPageQuery::default(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "agent_id" }));

    assert!(stub.requests().is_empty());
}
