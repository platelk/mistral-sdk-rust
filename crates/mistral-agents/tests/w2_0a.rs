//! Acceptance test for unit `W2-0a` (plan v2-mistral-sdk, Kevin charter
//! addendum seq 66866): the `/v2/agents` consumer routes added in Wave 2 —
//! `POST /v2/agents/agents/register`, `GET
//! /v2/agents/agents/{id}/live-session-count`, `GET /v2/agents/controller`,
//! `POST /v2/agents/sessions/{id}/metadata`, `POST
//! /v2/agents/sessions/{id}/terminate` and the new `CreateSession` fields —
//! wire shape against a stub server. Deterministic: zero backoff base, no
//! sleeps, no network beyond the loopback stub.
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

use mistral_agents::Agents;
use mistral_agents::agents::RegisterAgent;
use mistral_agents::controller::ControllerFeature;
use mistral_agents::sessions::{CreateSession, UpdateSessionMetadata};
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

fn session_json(id: &str) -> Value {
    json!({
        "agent_session_id": id,
        "agent_name": "a",
        "status": "terminated",
        "metadata": {"team": "core"},
        "future_field": 1,
    })
}

#[tokio::test]
async fn register_posts_set_fields_only_and_parses_response() {
    let stub = StubServer::start(vec![Reply::json(
        201,
        json!({
            "agent_id": "ag9",
            "agent_name": "my-agent",
            "workflow_name": "wf",
            "deployment_name": "dep-chosen",
            "source": "workspace",
            "is_active": true,
            "managed": true,
            "is_default": true,
            "channels": {"inbounds": []},
            "required_session_input_ids": ["repo"],
            "future_field": {"x": 1},
        }),
    )])
    .await;
    let mut req = RegisterAgent::new("my-agent", "wf");
    req.github_url = Some("https://github.com/o/r".to_owned());
    req.code_version = Some("abc123".to_owned());
    req.code_version_source = Some("computed".to_owned());
    req.description = Some("d".to_owned());
    req.harness_config = Some(json!({"model_name": "m"}));
    req.skills = vec![json!({"name": "s"})];
    req.session_input_schemas = Some(Value::Null);
    req.extra.insert("new_flag".to_owned(), json!(true));
    let got = agents(&stub.base_url(), 0)
        .agents()
        .register(&req)
        .await
        .unwrap();
    assert_eq!(got.agent_id, "ag9");
    assert_eq!(got.deployment_name.as_deref(), Some("dep-chosen"));
    assert_eq!(got.channels, Some(json!({"inbounds": []})));
    assert_eq!(
        got.required_session_input_ids.as_deref(),
        Some(&["repo".to_owned()][..])
    );
    assert_eq!(got.extra.get("future_field"), Some(&json!({"x": 1})));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/agents/register");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "agent_name": "my-agent",
            "workflow_name": "wf",
            "github_url": "https://github.com/o/r",
            "code_version": "abc123",
            "code_version_source": "computed",
            "makes_own_sandbox": false,
            "description": "d",
            "harness_config": {"model_name": "m"},
            "skills": [{"name": "s"}],
            "new_flag": true,
        }))
    );
}

#[tokio::test]
async fn register_extra_colliding_with_a_typed_field_is_rejected_before_sending() {
    let stub = StubServer::start(vec![]).await;
    let mut req = RegisterAgent::new("a", "wf");
    req.extra.insert("agent_name".to_owned(), json!("b"));
    let err = agents(&stub.base_url(), 0)
        .agents()
        .register(&req)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn live_session_count_gets_the_count() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"live_session_count": 3}))]).await;
    let got = agents(&stub.base_url(), 0)
        .agents()
        .live_session_count("ag 1")
        .await
        .unwrap();
    assert_eq!(got.live_session_count, 3);
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/agents/ag%201/live-session-count");
}

#[tokio::test]
async fn live_session_count_rejects_a_bad_id_before_sending() {
    let stub = StubServer::start(vec![]).await;
    let err = agents(&stub.base_url(), 0)
        .agents()
        .live_session_count("..")
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "id" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn controller_info_parses_known_and_unknown_features() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "version": "2026.12.10-main-42-abcdef0",
            "features": [
                "session_metadata",
                "agent_settings_subagents",
                "brand_new_feature",
            ],
            "extra_field": true,
        }),
    )])
    .await;
    let got = agents(&stub.base_url(), 0)
        .controller()
        .info()
        .await
        .unwrap();
    assert_eq!(got.version.as_deref(), Some("2026.12.10-main-42-abcdef0"));
    assert_eq!(
        got.features,
        vec![
            ControllerFeature::SessionMetadata,
            ControllerFeature::AgentSettingsSubagents,
            ControllerFeature::Unknown("brand_new_feature".to_owned()),
        ]
    );
    assert_eq!(got.extra.get("extra_field"), Some(&json!(true)));
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/controller");
}

#[tokio::test]
async fn controller_feature_round_trips() {
    let feature = ControllerFeature::AgentConfigVersion2;
    let wire = serde_json::to_value(&feature).unwrap();
    assert_eq!(wire, json!("agent_config_version_2"));
    let back: ControllerFeature = serde_json::from_value(wire).unwrap();
    assert_eq!(back, feature);
    assert_eq!(ControllerFeature::Unknown("x".to_owned()).as_str(), "x");
}

#[tokio::test]
async fn update_metadata_posts_the_merge_patch_and_parses_the_session() {
    let stub = StubServer::start(vec![Reply::json(200, session_json("s1"))]).await;
    let got = agents(&stub.base_url(), 0)
        .sessions()
        .update_metadata(
            "s1",
            &UpdateSessionMetadata::new(json!({"team": "core", "old": null})),
        )
        .await
        .unwrap();
    assert_eq!(got.agent_session_id, "s1");
    assert_eq!(got.extra.get("metadata"), Some(&json!({"team": "core"})));
    assert_eq!(got.extra.get("future_field"), Some(&json!(1)));
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/metadata");
    assert_eq!(
        reqs[0].body,
        Some(json!({"metadata": {"team": "core", "old": null}}))
    );
}

#[tokio::test]
async fn terminate_posts_an_empty_body_and_parses_the_session() {
    let stub = StubServer::start(vec![Reply::json(200, session_json("s2"))]).await;
    let got = agents(&stub.base_url(), 0)
        .sessions()
        .terminate("s2")
        .await
        .unwrap();
    assert_eq!(got.agent_session_id, "s2");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s2/terminate");
    assert_eq!(reqs[0].body, Some(json!({})));
}

#[tokio::test]
async fn terminate_rejects_a_bad_id_before_sending() {
    let stub = StubServer::start(vec![]).await;
    let err = agents(&stub.base_url(), 0)
        .sessions()
        .terminate("")
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "id" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn create_session_sends_the_new_optional_fields_only_when_set() {
    let stub = StubServer::start(vec![Reply::json(
        201,
        json!({"agent_session": {"agent_session_id": "s3"}}),
    )])
    .await;
    let mut req = CreateSession {
        agent_name: "a".to_owned(),
        ..CreateSession::default()
    };
    req.permission_policy = Some(json!({"mode": "strict"}));
    req.metadata = Some(json!({"team": "core"}));
    req.agent_settings = Some(Value::Null);
    let got = agents(&stub.base_url(), 0)
        .sessions()
        .create(&req)
        .await
        .unwrap();
    assert_eq!(got.agent_session.agent_session_id, "s3");
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["agent_name"], json!("a"));
    assert_eq!(body["permission_policy"], json!({"mode": "strict"}));
    assert_eq!(body["metadata"], json!({"team": "core"}));
    assert!(body.get("agent_settings").is_none());
    assert_eq!(body["session_protocol"], json!("session_v1"));

    // A default request sends none of the new fields.
    let stub2 = StubServer::start(vec![Reply::json(
        201,
        json!({"agent_session": {"agent_session_id": "s4"}}),
    )])
    .await;
    agents(&stub2.base_url(), 0)
        .sessions()
        .create(&CreateSession {
            agent_name: "a".to_owned(),
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let body2 = stub2.requests()[0].body.clone().unwrap();
    assert!(body2.get("permission_policy").is_none());
    assert!(body2.get("metadata").is_none());
    assert!(body2.get("agent_settings").is_none());
}
