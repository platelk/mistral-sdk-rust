//! Acceptance tests for prompts (`/v2/prompts*`) against a stub server.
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

use mistral_api::prompts::{
    AliasList, CreatePromptRequest, CreatePromptVersionRequest, GetPromptQuery,
    GetPromptVersionQuery, ListPromptsQuery, ListSortDirection, ListSortField, PromptDefinition,
    PromptVariable, RegistrySharingScope, ShareRelation, UpdatePromptRequest,
    UpdatePromptVersionRequest,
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
async fn all_nine_endpoints_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // list (200)
        Reply::json(200, json!({
            "data": [{"id": "pr1", "name": "my-prompt", "version": 2, "latestVersion": 2,
                      "title": "My Prompt", "description": "d", "createdBy": "u1",
                      "sharingScope": "workspace", "createdAt": "2026-01-01T00:00:00Z",
                      "versionCreatedAt": "2026-01-03T00:00:00Z", "aliases": ["latest"], "weird": 7}],
            "nextPageToken": "tok2"
        })),
        // create (200)
        Reply::json(200, json!({
            "id": "pr1", "name": "my-prompt", "version": 1,
            "definition": {"content": "Hello {{name}}", "variables": [{"name": "name", "kind": "str"}]}
        })),
        // get (200)
        Reply::json(200, json!({"id": "pr1", "name": "my-prompt", "version": 2})),
        // delete (200, empty object)
        Reply::json(200, json!({})),
        // update metadata (200)
        Reply::json(200, json!({"id": "pr1", "title": "T2", "sharingScope": "private"})),
        // list versions (200)
        Reply::json(200, json!({
            "data": [{"version": 1, "notes": "n1", "createdAt": "2026-01-01T00:00:00Z"},
                     {"version": 2, "aliases": ["latest"]}]
        })),
        // create version (200)
        Reply::json(200, json!({"version": 3, "deduplicated": true})),
        // get version (200)
        Reply::json(200, json!({"id": "pr1", "version": 2, "definition": {"content": "Hi"}})),
        // update version metadata (200)
        Reply::json(200, json!({"id": "pr1", "version": 2, "notes": "n2"})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let prompts = client.prompts();

    let query = ListPromptsQuery {
        page_size: Some(10),
        page_token: Nullable::Value("tok1".to_owned()),
        alias: Some("latest".to_owned()),
        search: None,
        fields: Some(vec!["name".to_owned(), "title".to_owned()]),
        sort_field: Some(ListSortField::Title),
        sort_direction: Some(ListSortDirection::Asc),
        sort_by: Some("title".to_owned()),
        sort_direction_alias: Some("desc".to_owned()),
    };
    let page = prompts.list(&query, &opts).await.unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].id.as_deref(), Some("pr1"));
    assert_eq!(page.data[0].title.as_deref(), Some("My Prompt"));
    assert_eq!(page.data[0].created_by.as_deref(), Some("u1"));
    assert_eq!(page.data[0].latest_version, Some(2));
    assert_eq!(
        page.data[0].sharing_scope,
        Some(RegistrySharingScope::Workspace)
    );
    assert_eq!(page.data[0].extra.get("weird"), Some(&json!(7)));
    assert_eq!(page.next_page_token.as_deref(), Some("tok2"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(
        reqs[0].path,
        "/v2/prompts?pageSize=10&pageToken=tok1&alias=latest&fields=name&fields=title&sort.field=list_sort_field_title&sort.direction=list_sort_direction_asc&sort_by=title&sort_direction=desc"
    );

    let definition = PromptDefinition {
        content: "Hello {{name}}".to_owned(),
        variables: vec![PromptVariable {
            name: Some("name".to_owned()),
            extra: Map::new(),
        }],
        extra: Map::new(),
    };
    let mut create_req = CreatePromptRequest::new("my-prompt", definition.clone());
    create_req.title = Nullable::Value("My Prompt".to_owned());
    create_req.description = Nullable::Null;
    create_req.notes = Nullable::Value("n1".to_owned());
    create_req.sharing_scope = Some(RegistrySharingScope::Workspace);
    create_req.aliases = Some(vec!["latest".to_owned()]);
    create_req.workspace_relation = Some(ShareRelation::Reader);
    create_req.extra = Map::from_iter([("future".to_owned(), json!(1))]);
    let created = prompts.create(&create_req, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("pr1"));
    let vars = &created.definition.as_ref().unwrap().variables;
    assert_eq!(vars[0].name.as_deref(), Some("name"));
    assert_eq!(vars[0].extra.get("kind"), Some(&json!("str")));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v2/prompts");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("my-prompt"));
    assert_eq!(body["title"], json!("My Prompt"));
    assert_eq!(body["description"], Value::Null);
    assert_eq!(body["notes"], json!("n1"));
    assert_eq!(body["sharingScope"], json!("workspace"));
    assert_eq!(body["aliases"], json!(["latest"]));
    assert_eq!(body["workspaceRelation"], json!("reader"));
    assert_eq!(body["definition"]["content"], json!("Hello {{name}}"));
    assert_eq!(body["future"], json!(1));

    let got = prompts
        .get(
            "pr 1",
            &GetPromptQuery {
                version: Some(2),
                alias: Some("latest".to_owned()),
                fields: Some(vec!["definition".to_owned()]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(got.version, Some(2));
    assert_eq!(
        stub.requests()[2].path,
        "/v2/prompts/pr%201?version=2&alias=latest&fields=definition"
    );

    let deleted = prompts.delete("pr1", &opts).await.unwrap();
    assert!(deleted.extra.is_empty());
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v2/prompts/pr1");

    let update_req = UpdatePromptRequest {
        title: Nullable::Value("T2".to_owned()),
        sharing_scope: Some(RegistrySharingScope::Private),
        ..UpdatePromptRequest::default()
    };
    let updated = prompts
        .update_metadata("pr1", &update_req, &opts)
        .await
        .unwrap();
    assert_eq!(updated.title.as_deref(), Some("T2"));
    assert_eq!(updated.sharing_scope, Some(RegistrySharingScope::Private));
    let reqs = stub.requests();
    assert_eq!(reqs[4].method, "PATCH");
    assert_eq!(reqs[4].path, "/v2/prompts/pr1");
    let body = reqs[4].body.clone().unwrap();
    assert_eq!(body["title"], json!("T2"));
    assert_eq!(body["sharingScope"], json!("private"));

    let versions = prompts.list_versions("pr1", &opts).await.unwrap();
    assert_eq!(versions.data.len(), 2);
    assert_eq!(versions.data[0].version, Some(1));
    assert_eq!(versions.data[1].aliases, vec!["latest".to_owned()]);
    assert_eq!(stub.requests()[5].path, "/v2/prompts/pr1/versions");

    let mut version_req = CreatePromptVersionRequest::new(definition);
    version_req.notes = Nullable::Null;
    version_req.aliases = Some(vec!["v3".to_owned()]);
    let created_version = prompts
        .create_version("pr1", &version_req, &opts)
        .await
        .unwrap();
    assert_eq!(created_version.version, Some(3));
    assert_eq!(created_version.deduplicated, Some(true));
    let reqs = stub.requests();
    assert_eq!(reqs[6].method, "POST");
    assert_eq!(reqs[6].path, "/v2/prompts/pr1/versions");
    let body = reqs[6].body.clone().unwrap();
    assert_eq!(body["notes"], Value::Null);
    assert_eq!(body["aliases"], json!(["v3"]));

    let version = prompts
        .get_version(
            "pr1",
            2,
            &GetPromptVersionQuery {
                fields: Some(vec!["definition".to_owned()]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(version.version, Some(2));
    assert_eq!(
        stub.requests()[7].path,
        "/v2/prompts/pr1/versions/2?fields=definition"
    );

    let meta_req = UpdatePromptVersionRequest {
        notes: Nullable::Value("n2".to_owned()),
        aliases: Some(AliasList {
            values: vec![],
            extra: Map::new(),
        }),
        ..UpdatePromptVersionRequest::default()
    };
    let meta = prompts
        .update_version_metadata("pr1", 2, &meta_req, &opts)
        .await
        .unwrap();
    assert_eq!(meta.notes.as_deref(), Some("n2"));
    let reqs = stub.requests();
    assert_eq!(reqs[8].method, "PATCH");
    assert_eq!(reqs[8].path, "/v2/prompts/pr1/versions/2");
    let body = reqs[8].body.clone().unwrap();
    assert_eq!(body["notes"], json!("n2"));
    assert_eq!(body["aliases"], json!({"values": []}));
}

#[tokio::test]
async fn extra_key_guard_and_segment_validation() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let prompts = client.prompts();
    let opts = RequestOptions::default();

    let mut req = CreatePromptRequest::new("n", PromptDefinition::new("c"));
    req.extra = Map::from_iter([("title".to_owned(), json!("x"))]);
    let err = prompts.create(&req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let req = UpdatePromptRequest {
        extra: Map::from_iter([("workspaceRelation".to_owned(), json!("reader"))]),
        ..UpdatePromptRequest::default()
    };
    let err = prompts
        .update_metadata("pr1", &req, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let mut req = CreatePromptVersionRequest::new(PromptDefinition::new("c"));
    req.extra = Map::from_iter([("definition".to_owned(), json!({}))]);
    let err = prompts
        .create_version("pr1", &req, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let req = UpdatePromptVersionRequest {
        extra: Map::from_iter([("notes".to_owned(), json!("x"))]),
        ..UpdatePromptVersionRequest::default()
    };
    let err = prompts
        .update_version_metadata("pr1", 1, &req, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let err = prompts.delete("", &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "prompt_id" }));
    let err = prompts
        .get("..", &GetPromptQuery::default(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "prompt_id" }));
    let err = prompts.list_versions(".", &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "prompt_id" }));

    assert!(stub.requests().is_empty());
}
