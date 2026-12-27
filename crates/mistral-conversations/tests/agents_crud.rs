//! Acceptance tests for the v1 agent entity CRUD (`/v1/agents*`) against a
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

use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_conversations::{
    Agent, AgentAliasResponse, AgentListFilter, AgentListPage, AgentVersion, AgentsV1,
    CreateAgentRequest, GetAgentQuery, ListAgentVersionsQuery, ListAgents, ListAgentsPages,
    RequestSource, UpdateAgentRequest,
};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

fn agents(base: &str) -> AgentsV1 {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    AgentsV1::new(client)
}

fn agent_json() -> serde_json::Value {
    json!({
        "object": "agent",
        "id": "ag-1",
        "model": "mistral-large-latest",
        "name": "helper",
        "version": 3,
        "versions": [1, 2, 3],
        "created_at": "2026-12-01T10:00:00Z",
        "updated_at": "2026-12-08T10:00:00Z",
        "deployment_chat": true,
        "source": "api",
        "instructions": "be helpful",
        "description": null,
        "handoffs": ["ag-2"],
        "metadata": {"team": "core"},
        "owner_id": "usr-1",
        "version_message": "v3",
        "tools": [{"type": "web_search"}],
        "completion_args": {"temperature": 0.2, "max_tokens": 512},
        "custom_field": 42,
    })
}

#[tokio::test]
async fn create_posts_the_body_and_decodes_the_agent() {
    let stub = StubServer::start(vec![Reply::json(200, agent_json())]).await;
    let mut req = CreateAgentRequest::new("mistral-large-latest", "helper");
    req.instructions = Nullable::Value("be helpful".to_owned());
    req.handoffs = Nullable::Value(vec!["ag-2".to_owned()]);
    let agent = agents(&stub.base_url())
        .create(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(agent.id.as_deref(), Some("ag-1"));
    assert_eq!(agent.version, Some(3));
    assert_eq!(agent.versions, vec![1, 2, 3]);
    assert_eq!(agent.object.as_deref(), Some("agent"));
    assert_eq!(agent.extra.get("custom_field"), Some(&json!(42)));
    assert_eq!(agent.tools.len(), 1);
    assert_eq!(
        agent
            .completion_args
            .as_ref()
            .map(|args| args.max_tokens.clone()),
        Some(Nullable::Value(512))
    );

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/agents");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["name"], json!("helper"));
    assert_eq!(body["instructions"], json!("be helpful"));
    assert_eq!(body["handoffs"], json!(["ag-2"]));
    assert!(body.get("description").is_none(), "absent fields vanish");
    assert!(body.get("tools").is_none());
}

#[tokio::test]
async fn create_rejects_an_extra_key_naming_a_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = CreateAgentRequest::new("m", "n");
    req.extra.insert("name".to_owned(), json!("other"));
    let err = agents(&stub.base_url())
        .create(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn list_sends_the_filters_as_query_and_decodes_the_array() {
    let stub = StubServer::start(vec![Reply::json(200, json!([agent_json()]))]).await;
    let mut metadata = serde_json::Map::new();
    metadata.insert("team".to_owned(), json!("core"));
    let query = ListAgents {
        page: Some(2),
        filter: AgentListFilter {
            page_size: Some(5),
            deployment_chat: Some(true),
            sources: Some(vec![RequestSource::Api, RequestSource::Playground]),
            name: Some("help".to_owned()),
            search: Some("ag".to_owned()),
            id: Some("ag-1".to_owned()),
            metadata: Some(metadata),
        },
    };
    let list = agents(&stub.base_url())
        .list(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name.as_deref(), Some("helper"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/agents?"), "{path}");
    for pair in [
        "page=2",
        "page_size=5",
        "deployment_chat=true",
        "sources=api",
        "sources=playground",
        "name=help",
        "search=ag",
        "id=ag-1",
        "metadata=%7B%22team%22%3A%22core%22%7D",
    ] {
        assert!(path.contains(pair), "{path} missing {pair}");
    }
}

#[tokio::test]
async fn list_pages_decodes_the_page_with_next_page_token() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "list", "data": [agent_json()], "next_page_token": "tok-9"}),
    )])
    .await;
    let query = ListAgentsPages {
        page_token: Some("tok-8".to_owned()),
        filter: AgentListFilter {
            page_size: Some(1),
            ..Default::default()
        },
    };
    let page: AgentListPage = agents(&stub.base_url())
        .list_pages(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.object.as_deref(), Some("list"));
    assert_eq!(page.next_page_token, Nullable::Value("tok-9".to_owned()));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert!(
        reqs[0].path.starts_with("/v1/agents/pages?"),
        "{}",
        reqs[0].path
    );
    assert!(reqs[0].path.contains("page_size=1"), "{}", reqs[0].path);
    assert!(
        reqs[0].path.contains("page_token=tok-8"),
        "{}",
        reqs[0].path
    );
}

#[tokio::test]
async fn get_update_and_delete_hit_the_agent_path_with_an_encoded_id() {
    let stub = StubServer::start(vec![
        Reply::json(200, agent_json()),
        Reply::json(200, agent_json()),
        Reply::json(204, json!(null)),
    ])
    .await;
    let api = agents(&stub.base_url());
    let opts = RequestOptions::default();

    let agent: Agent = api.get("ag 1/x", &opts).await.unwrap();
    assert_eq!(agent.id.as_deref(), Some("ag-1"));

    let update = UpdateAgentRequest {
        name: Nullable::Value("renamed".to_owned()),
        deployment_chat: Nullable::Value(false),
        ..Default::default()
    };
    let agent = api.update("ag 1/x", &update, &opts).await.unwrap();
    assert_eq!(agent.id.as_deref(), Some("ag-1"));

    api.delete("ag 1/x", &opts).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/agents/ag%201%2Fx");
    assert_eq!(reqs[1].method, "PATCH");
    assert_eq!(reqs[1].path, "/v1/agents/ag%201%2Fx");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("renamed"));
    assert_eq!(body["deployment_chat"], json!(false));
    assert!(body.get("model").is_none());
    assert_eq!(reqs[2].method, "DELETE");
    assert_eq!(reqs[2].path, "/v1/agents/ag%201%2Fx");
}

#[tokio::test]
async fn update_rejects_an_extra_key_naming_a_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = UpdateAgentRequest::default();
    req.extra.insert("model".to_owned(), json!("other"));
    let err = agents(&stub.base_url())
        .update("ag-1", &req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn empty_and_dot_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let api = agents(&stub.base_url());
    let opts = RequestOptions::default();
    for id in ["", ".", ".."] {
        let err = api.get(id, &opts).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{id}: {err:?}"
        );
        let err = api.delete(id, &opts).await.unwrap_err();
        assert!(matches!(err, Error::InvalidConfig { field: "id" }));
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn update_version_patches_the_version_query_without_a_body() {
    let stub = StubServer::start(vec![Reply::json(200, agent_json())]).await;
    let agent = agents(&stub.base_url())
        .update_version("ag-1", 7, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(agent.version, Some(3));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PATCH");
    assert_eq!(reqs[0].path, "/v1/agents/ag-1/version?version=7");
    assert!(reqs[0].body.is_none(), "no JSON body");
}

#[tokio::test]
async fn versions_endpoints_hit_the_versions_paths() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!([agent_json()])),
        Reply::json(200, agent_json()),
    ])
    .await;
    let api = agents(&stub.base_url());
    let opts = RequestOptions::default();

    let versions = api.list_versions("ag-1", &opts).await.unwrap();
    assert_eq!(versions.len(), 1);
    let version = api.get_version("ag-1", 2, &opts).await.unwrap();
    assert_eq!(version.id.as_deref(), Some("ag-1"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/agents/ag-1/versions");
    assert_eq!(reqs[1].method, "GET");
    assert_eq!(reqs[1].path, "/v1/agents/ag-1/versions/2");
}

#[tokio::test]
async fn alias_endpoints_use_put_get_delete_with_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({
                "alias": "latest",
                "version": 3,
                "created_at": "2026-12-01T10:00:00Z",
                "updated_at": "2026-12-08T10:00:00Z",
            }),
        ),
        Reply::json(
            200,
            json!([{"alias": "latest", "version": 3, "created_at": "2026-12-01T10:00:00Z", "updated_at": "2026-12-08T10:00:00Z"}]),
        ),
        Reply::json(204, json!(null)),
    ])
    .await;
    let api = agents(&stub.base_url());
    let opts = RequestOptions::default();

    let alias: AgentAliasResponse = api
        .create_version_alias("ag-1", "latest", 3, &opts)
        .await
        .unwrap();
    assert_eq!(alias.alias.as_deref(), Some("latest"));
    assert_eq!(alias.version, Some(3));

    let aliases = api.list_version_aliases("ag-1", &opts).await.unwrap();
    assert_eq!(aliases.len(), 1);

    api.delete_version_alias("ag-1", "latest", &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PUT");
    assert_eq!(
        reqs[0].path,
        "/v1/agents/ag-1/aliases?alias=latest&version=3"
    );
    assert!(reqs[0].body.is_none(), "no JSON body");
    assert_eq!(reqs[1].method, "GET");
    assert_eq!(reqs[1].path, "/v1/agents/ag-1/aliases");
    assert_eq!(reqs[2].method, "DELETE");
    assert_eq!(reqs[2].path, "/v1/agents/ag-1/aliases?alias=latest");
}

#[tokio::test]
async fn empty_alias_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let api = agents(&stub.base_url());
    let opts = RequestOptions::default();
    let err = api
        .create_version_alias("ag-1", "", 1, &opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "alias" }),
        "{err:?}"
    );
    let err = api
        .delete_version_alias("ag-1", "", &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "alias" }));
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn agent_response_round_trips_through_json() {
    let stub = StubServer::start(vec![Reply::json(200, agent_json())]).await;
    let agent: Agent = agents(&stub.base_url())
        .get("ag-1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&agent).unwrap();
    let decoded: Agent = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(agent, decoded);
    assert_eq!(decoded.extra.get("custom_field"), Some(&json!(42)));
    assert_eq!(encoded["description"], serde_json::Value::Null);
    assert_eq!(encoded["tools"][0]["type"], json!("web_search"));
}

#[tokio::test]
async fn get_with_and_list_versions_with_send_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, agent_json()),
        Reply::json(200, agent_json()),
        Reply::json(200, json!([agent_json()])),
        Reply::json(200, agent_json()),
    ])
    .await;
    let api = agents(&stub.base_url());
    let opts = RequestOptions::default();

    let agent = api
        .get_with(
            "ag-1",
            &GetAgentQuery {
                agent_version: Some(AgentVersion::Number(3)),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(agent.id.as_deref(), Some("ag-1"));

    let agent = api
        .get_with(
            "ag-1",
            &GetAgentQuery {
                agent_version: Some(AgentVersion::Text("prod".to_owned())),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(agent.id.as_deref(), Some("ag-1"));

    let versions = api
        .list_versions_with(
            "ag-1",
            &ListAgentVersionsQuery {
                page: Some(2),
                page_size: Some(50),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(versions.len(), 1);

    // The plain methods still send no query string (backward compatible).
    let agent = api.get("ag-1", &opts).await.unwrap();
    assert_eq!(agent.id.as_deref(), Some("ag-1"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/agents/ag-1?agent_version=3");
    assert_eq!(reqs[1].path, "/v1/agents/ag-1?agent_version=prod");
    assert_eq!(
        reqs[2].path,
        "/v1/agents/ag-1/versions?page=2&page_size=50"
    );
    assert_eq!(reqs[3].path, "/v1/agents/ag-1");
}
