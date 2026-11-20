//! Lead-written acceptance test for unit `agents-crud-callbacks` (plan
//! mistral-sdk): the agent CRUD endpoints' wire shape against a stub server.
//! Copied into crates/mistral-agents/tests/agents.rs by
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

use mistral_agents::Agents;
use mistral_agents::agents::{AgentSource, CreateAgent, ListAgents};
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

fn detail_json(id: &str) -> Value {
    json!({
        "agent_id": id,
        "agent_name": "my-agent",
        "deployment_name": "dep",
        "source": "workspace",
        "is_active": true,
        "managed": false,
        "build_started_at": "2026-01-01T00:00:00Z",
        "required_session_input_ids": ["repo"],
        "session_input_schemas": {"repo": {"type": "string"}},
        "future_field": {"x": 1},
    })
}

fn summary_json(id: &str) -> Value {
    json!({
        "agent_id": id,
        "agent_name": "a",
        "workflow_name": "wf",
        "deployment_name": "dep",
        "source": "builtin",
        "is_active": false,
        "managed": true,
    })
}

fn sorted_query(path: &str) -> (String, Vec<String>) {
    let (p, q) = path.split_once('?').unwrap();
    let mut params: Vec<String> = q.split('&').map(str::to_owned).collect();
    params.sort_unstable();
    (p.to_owned(), params)
}

#[tokio::test]
async fn create_posts_set_fields_only_and_parses_response() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "agent_id": "ag1",
            "agent_name": "my-agent",
            "service_id": "svc",
            "chat_url": null,
            "region": "eu",
        }),
    )])
    .await;
    let mut req = CreateAgent::new("my-agent", "wf", "https://github.com/o/r");
    req.revision = Some("main".to_owned());
    req.harness_config = Some(json!({"model_name": "mistral-medium"}));
    req.skills = vec![json!({"name": "s", "body": "b"})];
    req.session_input_schemas = Some(Value::Null);
    let got = agents(&stub.base_url(), 0)
        .agents()
        .create(&req)
        .await
        .unwrap();
    assert_eq!(got.agent_id, "ag1");
    assert_eq!(got.agent_name.as_deref(), Some("my-agent"));
    assert_eq!(got.service_id.as_deref(), Some("svc"));
    assert!(got.chat_url.is_none());
    assert_eq!(got.extra.get("region"), Some(&json!("eu")));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/agents");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "agent_name": "my-agent",
            "workflow_name": "wf",
            "github_url": "https://github.com/o/r",
            "revision": "main",
            "is_hardened": true,
            "harness_config": {"model_name": "mistral-medium"},
            "skills": [{"name": "s", "body": "b"}],
        }))
    );
}

#[tokio::test]
async fn create_sends_is_hardened_false_and_extra() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"agent_id": "ag1"}))]).await;
    let mut req = CreateAgent::new("a", "wf", "u");
    req.is_hardened = false;
    req.extra.insert("new_flag".to_owned(), json!(true));
    agents(&stub.base_url(), 0)
        .agents()
        .create(&req)
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body,
        Some(json!({
            "agent_name": "a",
            "workflow_name": "wf",
            "github_url": "u",
            "is_hardened": false,
            "new_flag": true,
        }))
    );
}

#[tokio::test]
async fn create_extra_colliding_with_a_typed_field_is_rejected_before_sending() {
    let stub = StubServer::start(vec![]).await;
    let mut req = CreateAgent::new("a", "wf", "u");
    req.extra.insert("agent_name".to_owned(), json!("b"));
    let err = agents(&stub.base_url(), 0)
        .agents()
        .create(&req)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn create_is_unsafe_a_5xx_is_ambiguous_and_not_retried() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({"detail": "busy"})),
        Reply::json(200, json!({"agent_id": "ag1"})),
    ])
    .await;
    let err = agents(&stub.base_url(), 3)
        .agents()
        .create(&CreateAgent::new("a", "wf", "u"))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn create_4xx_is_api_error() {
    let stub = StubServer::start(vec![Reply::json(409, json!({"detail": "exists"}))]).await;
    let err = agents(&stub.base_url(), 3)
        .agents()
        .create(&CreateAgent::new("a", "wf", "u"))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 409, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn list_sends_only_set_query_and_reads_next_cursor() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"items": [summary_json("a1"), summary_json("a2")], "nextCursor": "c2"}),
        ),
        Reply::json(200, json!({"items": [], "nextCursor": null})),
        Reply::json(200, json!({"items": [], "next_cursor": "c9"})),
    ])
    .await;
    let api = agents(&stub.base_url(), 0).agents();
    let page = api
        .list(&ListAgents {
            limit: Some(50),
            cursor: Some("c1".to_owned()),
        })
        .await
        .unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[1].agent_id, "a2");
    assert_eq!(page.items[0].workflow_name.as_deref(), Some("wf"));
    assert_eq!(page.items[0].source, Some(AgentSource::Builtin));
    assert_eq!(page.items[0].is_active, Some(false));
    assert_eq!(page.items[0].managed, Some(true));
    assert_eq!(page.next_cursor.as_deref(), Some("c2"));

    let page = api.list(&ListAgents::default()).await.unwrap();
    assert!(page.items.is_empty());
    assert!(page.next_cursor.is_none());

    let page = api
        .list(&ListAgents {
            limit: Some(1),
            cursor: None,
        })
        .await
        .unwrap();
    assert_eq!(page.next_cursor.as_deref(), Some("c9"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let (path, params) = sorted_query(&reqs[0].path);
    assert_eq!(path, "/v2/agents/agents");
    assert_eq!(params, ["cursor=c1", "limit=50"]);
    assert_eq!(reqs[1].path, "/v2/agents/agents");
    assert_eq!(reqs[2].path, "/v2/agents/agents?limit=1");
}

#[tokio::test]
async fn list_is_safe_and_retried_on_5xx() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(502, json!({})),
        Reply::json(200, json!({"items": [summary_json("a1")]})),
    ])
    .await;
    let page = agents(&stub.base_url(), 3)
        .agents()
        .list(&ListAgents::default())
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn get_parses_detail_and_keeps_extra() {
    let stub = StubServer::start(vec![Reply::json(200, detail_json("ag1"))]).await;
    let got = agents(&stub.base_url(), 0)
        .agents()
        .get("ag1")
        .await
        .unwrap();
    assert_eq!(got.agent_id, "ag1");
    assert_eq!(got.agent_name.as_deref(), Some("my-agent"));
    assert_eq!(got.deployment_name.as_deref(), Some("dep"));
    assert_eq!(got.source, Some(AgentSource::Workspace));
    assert_eq!(got.is_active, Some(true));
    assert_eq!(got.managed, Some(false));
    assert_eq!(
        got.build_started_at.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
    assert_eq!(
        got.required_session_input_ids,
        Some(vec!["repo".to_owned()])
    );
    assert_eq!(
        got.session_input_schemas,
        Some(json!({"repo": {"type": "string"}}))
    );
    assert!(got.service_id.is_none());
    assert_eq!(got.extra.get("future_field"), Some(&json!({"x": 1})));
    assert_eq!(got.extra.len(), 1, "{:?}", got.extra);
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/agents/ag1");
}

#[tokio::test]
async fn get_is_lenient_and_keeps_unknown_source() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"agent_id": "ag1", "source": "partner"})),
        Reply::json(200, json!({})),
    ])
    .await;
    let api = agents(&stub.base_url(), 0).agents();
    let got = api.get("ag1").await.unwrap();
    assert_eq!(got.source, Some(AgentSource::Unknown("partner".to_owned())));
    assert!(got.agent_name.is_none());
    assert!(got.is_active.is_none());
    let empty = api.get("ag1").await.unwrap();
    assert_eq!(empty.agent_id, "");
    assert!(empty.source.is_none());
}

#[test]
fn agent_source_round_trips() {
    for (wire, v) in [
        ("workspace", AgentSource::Workspace),
        ("builtin", AgentSource::Builtin),
        ("partner", AgentSource::Unknown("partner".to_owned())),
    ] {
        let decoded: AgentSource = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(decoded, v);
        assert_eq!(serde_json::to_value(&decoded).unwrap(), json!(wire));
    }
}

#[tokio::test]
async fn get_wrong_typed_field_is_decode_error() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"agent_id": "ag1", "is_active": "yes"}),
    )])
    .await;
    let err = agents(&stub.base_url(), 0)
        .agents()
        .get("ag1")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}

#[tokio::test]
async fn get_is_safe_and_retried_on_5xx() {
    let stub = StubServer::start(vec![
        Reply::json(500, json!({})),
        Reply::json(200, detail_json("ag1")),
    ])
    .await;
    let got = agents(&stub.base_url(), 2)
        .agents()
        .get("ag1")
        .await
        .unwrap();
    assert_eq!(got.agent_id, "ag1");
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn get_and_delete_percent_encode_the_id() {
    let stub = StubServer::start(vec![
        Reply::json(200, detail_json("a b/c")),
        Reply::bytes(204, Vec::new()),
    ])
    .await;
    let api = agents(&stub.base_url(), 0).agents();
    api.get("a b/c").await.unwrap();
    api.delete("x:y@z").await.unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v2/agents/agents/a%20b%2Fc");
    assert_eq!(reqs[1].path, "/v2/agents/agents/x%3Ay%40z");
}

#[tokio::test]
async fn invalid_ids_and_names_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let api = agents(&stub.base_url(), 0).agents();
    for id in ["", ".", ".."] {
        let err = api.get(id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "get {id:?}: {err:?}"
        );
        let err = api.delete(id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "delete {id:?}: {err:?}"
        );
        let err = api.get_by_name(id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "name" }),
            "by-name {id:?}: {err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn get_by_name_encodes_the_name_and_parses_detail() {
    let stub = StubServer::start(vec![
        Reply::json(200, detail_json("ag1")),
        Reply::json(200, detail_json("ag2")),
    ])
    .await;
    let api = agents(&stub.base_url(), 0).agents();
    let got = api.get_by_name("my-agent").await.unwrap();
    assert_eq!(got.agent_id, "ag1");
    assert_eq!(got.agent_name.as_deref(), Some("my-agent"));
    let got = api.get_by_name("vibe.code/x y").await.unwrap();
    assert_eq!(got.agent_id, "ag2");
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/agents/by-name/my-agent");
    assert_eq!(reqs[1].path, "/v2/agents/agents/by-name/vibe.code%2Fx%20y");
}

#[tokio::test]
async fn get_by_name_404_is_api_error_and_5xx_is_retried() {
    let stub = StubServer::start(vec![
        Reply::json(404, json!({"detail": "no such agent"})),
        Reply::json(503, json!({})),
        Reply::json(200, detail_json("ag1")),
    ])
    .await;
    let api = agents(&stub.base_url(), 2).agents();
    let err = api.get_by_name("ghost").await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 404, .. }), "{err:?}");
    api.get_by_name("a").await.unwrap();
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn delete_ignores_the_body_whatever_it_is() {
    let stub = StubServer::start(vec![
        Reply::bytes(204, Vec::new()),
        Reply::json(200, json!({"deleted": true})),
        Reply::bytes(200, b"ok".to_vec()),
    ])
    .await;
    let api = agents(&stub.base_url(), 0).agents();
    api.delete("ag1").await.unwrap();
    api.delete("ag1").await.unwrap();
    api.delete("ag1").await.unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].method, "DELETE");
    assert_eq!(reqs[0].path, "/v2/agents/agents/ag1");
    assert!(reqs[0].body_raw.is_empty());
}

#[tokio::test]
async fn delete_is_unsafe_a_5xx_is_ambiguous_and_not_retried() {
    let stub = StubServer::start(vec![
        Reply::json(502, json!({})),
        Reply::bytes(204, Vec::new()),
    ])
    .await;
    let err = agents(&stub.base_url(), 3)
        .agents()
        .delete("ag1")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}
