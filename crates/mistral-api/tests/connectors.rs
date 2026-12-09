//! Acceptance tests for connectors (`/v1/connectors*`) against a stub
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

use mistral_api::connectors::{
    AuthUrlQuery, AuthenticationType, CallToolQuery, CallToolRequest, ConnectorProtocol,
    ConsumerScope, CreateConnectorRequest, CredentialsCreateOrUpdate, CredentialsQuery,
    GetConnectorQuery, ListConnectorsQuery, ListToolsQuery, PublicResourceVisibility,
    UpdateConnectorRequest,
};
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
async fn crud_endpoints_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // create (201)
        Reply::json(201, json!({
            "id": "c1", "name": "github", "description": "GitHub connector",
            "protocol": "mcp", "created_at": "2026-01-01T00:00:00Z",
            "modified_at": "2026-01-02T00:00:00Z", "owner_type": "user",
            "visibility": "private", "private_tool_execution": false,
            "supports_mcp": true, "title": null, "server": "https://mcp.github.com",
            "is_authenticated": true, "mistral": false, "weird": 7
        })),
        // list (200)
        Reply::json(200, json!({
            "items": [{"id": "c1", "name": "github", "protocol": "mcp"}],
            "pagination": {"page_size": 1, "next_cursor": "cur2"}
        })),
        // get (200)
        Reply::json(200, json!({"id": "c1", "name": "github", "protocol": "http", "openapi_spec": {"source": null}})),
        // update (200)
        Reply::json(200, json!({"id": "c1", "name": "github2", "protocol": "mcp"})),
        // delete (200)
        Reply::json(200, json!({"message": "Connector deleted"})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let cx = client.connectors();

    let mut create_req =
        CreateConnectorRequest::new("github", "GitHub connector", "https://mcp.github.com");
    create_req.protocol = ConnectorProtocol::Mcp;
    create_req.visibility = Nullable::Value(PublicResourceVisibility::Private);
    create_req.auth_methods = Nullable::Value(vec![json!({"method_type": "oauth2"})]);
    create_req.extra = Map::from_iter([("future_field".to_owned(), json!(1))]);
    let created = cx.create(&create_req, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("c1"));
    assert_eq!(created.protocol, Some(ConnectorProtocol::Mcp));
    assert_eq!(
        created.visibility,
        Some(mistral_api::connectors::ResourceVisibility::Private)
    );
    assert_eq!(created.title, Nullable::Null);
    assert_eq!(created.is_authenticated, Nullable::Value(true));
    assert_eq!(created.extra.get("weird"), Some(&json!(7)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/connectors");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("github"));
    assert_eq!(body["protocol"], json!("mcp"));
    assert_eq!(body["visibility"], json!("private"));
    assert_eq!(body["auth_methods"][0]["method_type"], json!("oauth2"));
    assert_eq!(body["future_field"], json!(1));

    let query = ListConnectorsQuery {
        supports_mcp: Nullable::Value(true),
        cursor: Nullable::Value("cur1".to_owned()),
        page_size: Some(10),
    };
    let page = cx.list(&query, &opts).await.unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].name.as_deref(), Some("github"));
    let pagination = page.pagination.unwrap();
    assert_eq!(pagination.page_size, Some(1));
    assert_eq!(pagination.next_cursor, Nullable::Value("cur2".to_owned()));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "GET");
    assert_eq!(
        reqs[1].path,
        "/v1/connectors?supports_mcp=true&cursor=cur1&page_size=10"
    );

    let got = cx
        .get(
            "git hub",
            &GetConnectorQuery {
                fetch_user_data: Some(true),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(got.protocol, Some(ConnectorProtocol::Http));
    assert_eq!(got.openapi_spec, Nullable::Value(json!({"source": null})));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/connectors/git%20hub?fetch_user_data=true"
    );

    let mut update_req = UpdateConnectorRequest::new(ConnectorProtocol::Mcp);
    update_req.name = Nullable::Value("github2".to_owned());
    let updated = cx.update("c1", &update_req, &opts).await.unwrap();
    assert_eq!(updated.name.as_deref(), Some("github2"));
    let reqs = stub.requests();
    assert_eq!(reqs[3].method, "PATCH");
    assert_eq!(reqs[3].path, "/v1/connectors/c1");
    assert_eq!(reqs[3].body.clone().unwrap()["name"], json!("github2"));
    assert_eq!(reqs[3].body.clone().unwrap()["protocol"], json!("mcp"));

    let deleted = cx.delete("c1", &opts).await.unwrap();
    assert_eq!(deleted.message.as_deref(), Some("Connector deleted"));
    assert_eq!(stub.requests()[4].method, "DELETE");
    assert_eq!(stub.requests()[4].path, "/v1/connectors/c1");
}

#[tokio::test]
async fn auth_url_sends_the_query_params() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"auth_url": "https://provider.example/auth?x=1", "ttl": 300, "extra": "e"}),
    )])
    .await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let query = AuthUrlQuery {
        app_return_url: Nullable::Value("https://app.example/cb".to_owned()),
        method_type: Nullable::Null,
        credentials_name: Nullable::Value("cred1".to_owned()),
        credentials_title: Nullable::Absent,
        github_installation_link: Some(true),
    };
    let res = cx
        .get_auth_url("c1", &query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(
        res.auth_url.as_deref(),
        Some("https://provider.example/auth?x=1")
    );
    assert_eq!(res.ttl, Some(300));
    assert_eq!(res.extra.get("extra"), Some(&json!("e")));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/connectors/c1/auth_url?app_return_url=https%3A%2F%2Fapp.example%2Fcb&method_type=&credentials_name=cred1&github_installation_link=true"
    );
}

#[tokio::test]
async fn share_endpoints_hit_the_right_paths() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"message": "shared"})),
        Reply::json(200, json!({"message": "unshared"})),
        Reply::json(200, json!({"message": "org shared"})),
        Reply::json(200, json!({"message": "org unshared"})),
    ])
    .await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();
    assert_eq!(
        cx.share("c1", &opts).await.unwrap().message.as_deref(),
        Some("shared")
    );
    assert_eq!(
        cx.unshare("c1", &opts).await.unwrap().message.as_deref(),
        Some("unshared")
    );
    assert_eq!(
        cx.share_to_organization("c1", &opts)
            .await
            .unwrap()
            .message
            .as_deref(),
        Some("org shared")
    );
    assert_eq!(
        cx.unshare_from_organization("c1", &opts)
            .await
            .unwrap()
            .message
            .as_deref(),
        Some("org unshared")
    );
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PUT");
    assert_eq!(reqs[0].path, "/v1/connectors/c1/share");
    assert_eq!(reqs[1].method, "DELETE");
    assert_eq!(reqs[1].path, "/v1/connectors/c1/share");
    assert_eq!(reqs[2].method, "PUT");
    assert_eq!(reqs[2].path, "/v1/connectors/c1/organization/share");
    assert_eq!(reqs[3].method, "DELETE");
    assert_eq!(reqs[3].path, "/v1/connectors/c1/organization/share");
}

#[tokio::test]
async fn activate_deactivate_post_empty_bodies() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"message": "activated"})),
        Reply::json(200, json!({"message": "deactivated"})),
    ])
    .await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();
    let activated = cx
        .activate_for_consumer("c1", &ConsumerScope::Workspace, &opts)
        .await
        .unwrap();
    assert_eq!(activated.message.as_deref(), Some("activated"));
    let deactivated = cx
        .deactivate_for_consumer("c1", &ConsumerScope::Organization, &opts)
        .await
        .unwrap();
    assert_eq!(deactivated.message.as_deref(), Some("deactivated"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/connectors/c1/workspace/activate");
    assert!(reqs[0].body.is_none());
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/connectors/c1/organization/deactivate");
}

#[tokio::test]
async fn call_tool_and_list_tools() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "content": [{"type": "text", "text": "42"}],
            "metadata": {"mcp_meta": {"is_error": false}},
            "isError": false
        })),
        Reply::json(200, json!([
            {"name": "search", "inputSchema": {"type": "object"}, "description": "Search issues"},
            {"name": "create", "inputSchema": {"type": "object"}}
        ])),
    ])
    .await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();

    let call_req = CallToolRequest::new(json!({"q": "rust"}));
    let call_query = CallToolQuery {
        credentials_name: Nullable::Value("cred1".to_owned()),
    };
    let res = cx
        .call_tool("c1", "search issues", &call_query, &call_req, &opts)
        .await
        .unwrap();
    assert_eq!(res.content[0]["text"], json!("42"));
    assert_eq!(
        res.metadata,
        Nullable::Value(json!({"mcp_meta": {"is_error": false}}))
    );
    assert_eq!(res.extra.get("isError"), Some(&json!(false)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(
        reqs[0].path,
        "/v1/connectors/c1/tools/search%20issues/call?credentials_name=cred1"
    );
    assert_eq!(
        reqs[0].body.clone().unwrap()["arguments"],
        json!({"q": "rust"})
    );

    let tools_query = ListToolsQuery {
        page_size: Some(50),
        refresh: Some(true),
        pretty: Some(false),
        credentials_name: Nullable::Null,
    };
    let tools = cx.list_tools("c1", &tools_query, &opts).await.unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], json!("search"));
    assert_eq!(tools[0]["inputSchema"]["type"], json!("object"));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/connectors/c1/tools?page_size=50&refresh=true&pretty=false&credentials_name="
    );
}

#[tokio::test]
async fn authentication_methods_and_credential_lists() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!([
            {"method_type": "oauth2", "grant_type": "authorization_code", "headers": [{"name": "Authorization", "is_required": true, "is_secret": true}]},
            {"method_type": "bearer", "has_default_credentials": true}
        ])),
        Reply::json(200, json!({
            "credentials": [{"name": "org-cred", "authentication_type": "oauth2", "scope": "org", "is_default": true, "status": {"status_type": "valid"}}],
            "connector_preset_credentials_for_auth": ["bearer"]
        })),
        Reply::json(200, json!({"credentials": [{"name": "ws-cred", "authentication_type": "bearer", "scope": "workspace"}]})),
        Reply::json(200, json!({"credentials": []})),
    ])
    .await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();

    let methods = cx.get_authentication_methods("c1", &opts).await.unwrap();
    assert_eq!(methods.len(), 2);
    assert_eq!(methods[0].method_type, Some(AuthenticationType::Oauth2));
    assert_eq!(
        methods[0].grant_type,
        Nullable::Value(mistral_api::connectors::OAuth2GrantType::AuthorizationCode)
    );
    assert_eq!(methods[1].method_type, Some(AuthenticationType::Bearer));
    assert_eq!(methods[1].has_default_credentials, Some(true));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/connectors/c1/authentication_methods"
    );

    let query = CredentialsQuery {
        auth_type: Nullable::Value(AuthenticationType::Oauth2),
        fetch_default: Some(true),
    };
    let org = cx
        .list_organization_credentials("c1", &query, &opts)
        .await
        .unwrap();
    assert_eq!(org.credentials.len(), 1);
    assert_eq!(org.credentials[0].name.as_deref(), Some("org-cred"));
    assert_eq!(
        org.credentials[0].authentication_type,
        Some(AuthenticationType::Oauth2)
    );
    assert_eq!(org.credentials[0].is_default, Some(true));
    assert_eq!(
        org.credentials[0].status,
        Nullable::Value(json!({"status_type": "valid"}))
    );
    assert_eq!(
        org.connector_preset_credentials_for_auth,
        vec![AuthenticationType::Bearer]
    );
    assert_eq!(
        stub.requests()[1].path,
        "/v1/connectors/c1/organization/credentials?auth_type=oauth2&fetch_default=true"
    );

    let ws = cx
        .list_workspace_credentials("c1", &CredentialsQuery::default(), &opts)
        .await
        .unwrap();
    assert_eq!(ws.credentials[0].name.as_deref(), Some("ws-cred"));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/connectors/c1/workspace/credentials"
    );

    let user = cx
        .list_user_credentials("c1", &CredentialsQuery::default(), &opts)
        .await
        .unwrap();
    assert!(user.credentials.is_empty());
    assert_eq!(
        stub.requests()[3].path,
        "/v1/connectors/c1/user/credentials"
    );
}

#[tokio::test]
async fn credential_mutations_send_the_right_wire() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"message": "created"})),
        Reply::json(200, json!({"message": "updated"})),
        Reply::json(200, json!({"message": "deleted"})),
        Reply::json(200, json!({"message": "all deleted"})),
    ])
    .await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();

    let mut req = CredentialsCreateOrUpdate::new("cred 1");
    req.title = Nullable::Value("My creds".to_owned());
    req.is_default = Nullable::Value(true);
    req.credentials = Nullable::Value(json!({"bearer_token": "tok"}));
    req.extra = Map::from_iter([("future".to_owned(), json!(2))]);
    let created = cx
        .create_credentials("c1", &ConsumerScope::User, &req, &opts)
        .await
        .unwrap();
    assert_eq!(created.message.as_deref(), Some("created"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/connectors/c1/user/credentials");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("cred 1"));
    assert_eq!(body["title"], json!("My creds"));
    assert_eq!(body["is_default"], json!(true));
    assert_eq!(body["credentials"]["bearer_token"], json!("tok"));
    assert_eq!(body["future"], json!(2));

    let updated = cx
        .update_credentials("c1", &ConsumerScope::Workspace, &req, &opts)
        .await
        .unwrap();
    assert_eq!(updated.message.as_deref(), Some("updated"));
    assert_eq!(stub.requests()[1].method, "PATCH");
    assert_eq!(
        stub.requests()[1].path,
        "/v1/connectors/c1/workspace/credentials"
    );

    let deleted = cx
        .delete_credentials("c1", &ConsumerScope::Organization, "cred 1", &opts)
        .await
        .unwrap();
    assert_eq!(deleted.message.as_deref(), Some("deleted"));
    assert_eq!(stub.requests()[2].method, "DELETE");
    assert_eq!(
        stub.requests()[2].path,
        "/v1/connectors/c1/organization/credentials/cred%201"
    );

    let all = cx.delete_all_user_credentials("c1", &opts).await.unwrap();
    assert_eq!(all.message.as_deref(), Some("all deleted"));
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(
        stub.requests()[3].path,
        "/v1/connectors/c1/user/credentials"
    );
}

#[tokio::test]
async fn extra_key_guard_and_segment_validation() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();

    // an extra key naming a typed field is rejected before any request
    let mut req = CreateConnectorRequest::new("n", "d", "s");
    req.extra = Map::from_iter([("name".to_owned(), json!("x"))]);
    let err = cx.create(&req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let call = CallToolRequest {
        arguments: Nullable::Absent,
        extra: Map::from_iter([("arguments".to_owned(), json!({}))]),
    };
    let err = cx
        .call_tool("c1", "t", &CallToolQuery::default(), &call, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    // empty / . / .. path segments are rejected before any request
    let err = cx.delete("", &opts).await.unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "connector_id"
        }
    ));
    let err = cx
        .get("..", &GetConnectorQuery::default(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "connector_id_or_name"
        }
    ));
    let err = cx
        .delete_credentials("c1", &ConsumerScope::User, ".", &opts)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "credentials_name"
        }
    ));

    // no request reached the stub
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn empty_body_decodes_as_default() {
    let stub = StubServer::start(vec![Reply::bytes(204, Vec::new())]).await;
    let client = client(&stub.base_url());
    let cx = client.connectors();
    let res = cx.unshare("c1", &RequestOptions::default()).await.unwrap();
    assert_eq!(res, mistral_api::connectors::MessageResponse::default());
    let _: Value = json!(null);
}
