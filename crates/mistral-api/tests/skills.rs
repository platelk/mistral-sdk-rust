//! Acceptance tests for skills (`/v2/skills*`) against a stub server.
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

use std::collections::BTreeMap;
use std::time::Duration;

use mistral_api::skills::{
    AliasList, CreateSkillRequest, CreateSkillVersionRequest, GetSkillQuery, GetSkillVersionQuery,
    ListSkillsQuery, ListSortDirection, ListSortField, RegistrySharingScope, ShareRelation,
    SkillDefinition, UpdateSkillRequest, UpdateSkillVersionRequest,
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
            "data": [{"id": "sk1", "name": "my-skill", "version": 2, "latestVersion": 2,
                      "sharingScope": "workspace", "createdAt": "2026-01-01T00:00:00Z",
                      "updatedAt": "2026-01-02T00:00:00Z", "aliases": ["latest"], "weird": 7}],
            "nextPageToken": "tok2"
        })),
        // create (200)
        Reply::json(200, json!({
            "id": "sk1", "name": "my-skill", "version": 1,
            "definition": {"description": "d", "body": "# hi",
                           "assets": {"a.txt": {"textContent": "x", "isExecutable": true, "z": 1}}}
        })),
        // get (200)
        Reply::json(200, json!({"id": "sk1", "name": "my-skill", "version": 2})),
        // delete (200, empty object)
        Reply::json(200, json!({})),
        // update metadata (200)
        Reply::json(200, json!({"id": "sk1", "sharingScope": "private"})),
        // list versions (200)
        Reply::json(200, json!({
            "data": [{"version": 1, "notes": "n1", "createdAt": "2026-01-01T00:00:00Z"},
                     {"version": 2, "aliases": ["latest"]}]
        })),
        // create version (200)
        Reply::json(200, json!({"version": 3, "deduplicated": false})),
        // get version (200)
        Reply::json(200, json!({"id": "sk1", "version": 2, "definition": {"body": "# hi"}})),
        // update version metadata (200)
        Reply::json(200, json!({"id": "sk1", "version": 2, "notes": "n2"})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let skills = client.skills();

    let query = ListSkillsQuery {
        page_size: Some(10),
        page_token: Nullable::Value("tok1".to_owned()),
        alias: Some("latest".to_owned()),
        fields: Some(vec!["name".to_owned(), "definition.description".to_owned()]),
        sort_field: Some(ListSortField::CreatedAt),
        sort_direction: Some(ListSortDirection::Desc),
        sort_by: Some("name".to_owned()),
        sort_direction_alias: Some("asc".to_owned()),
    };
    let page = skills.list(&query, &opts).await.unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].id.as_deref(), Some("sk1"));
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
        "/v2/skills?pageSize=10&pageToken=tok1&alias=latest&fields=name&fields=definition.description&sort.field=list_sort_field_created_at&sort.direction=list_sort_direction_desc&sort_by=name&sort_direction=asc"
    );

    let definition = SkillDefinition {
        description: Some("d".to_owned()),
        body: Some("# hi".to_owned()),
        assets: BTreeMap::new(),
        extra: Map::new(),
    };
    let mut create_req = CreateSkillRequest::new("my-skill", definition.clone());
    create_req.notes = Nullable::Value("n1".to_owned());
    create_req.sharing_scope = Some(RegistrySharingScope::Workspace);
    create_req.aliases = Some(vec!["latest".to_owned()]);
    create_req.workspace_relation = Some(ShareRelation::Writer);
    create_req.extra = Map::from_iter([("future".to_owned(), json!(1))]);
    let created = skills.create(&create_req, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("sk1"));
    assert_eq!(
        created.definition.as_ref().unwrap().assets["a.txt"]
            .text_content
            .as_deref(),
        Some("x")
    );
    assert_eq!(
        created.definition.as_ref().unwrap().assets["a.txt"]
            .extra
            .get("z"),
        Some(&json!(1))
    );
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v2/skills");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("my-skill"));
    assert_eq!(body["notes"], json!("n1"));
    assert_eq!(body["sharingScope"], json!("workspace"));
    assert_eq!(body["aliases"], json!(["latest"]));
    assert_eq!(body["workspaceRelation"], json!("writer"));
    assert_eq!(body["definition"]["body"], json!("# hi"));
    assert_eq!(body["future"], json!(1));

    let got = skills
        .get(
            "sk 1",
            &GetSkillQuery {
                version: Some(2),
                alias: Some("latest".to_owned()),
                fields: Some(vec!["definition.body".to_owned()]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(got.version, Some(2));
    assert_eq!(
        stub.requests()[2].path,
        "/v2/skills/sk%201?version=2&alias=latest&fields=definition.body"
    );

    let deleted = skills.delete("sk1", &opts).await.unwrap();
    assert!(deleted.extra.is_empty());
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v2/skills/sk1");

    let update_req = UpdateSkillRequest {
        sharing_scope: Some(RegistrySharingScope::Private),
        ..UpdateSkillRequest::default()
    };
    let updated = skills
        .update_metadata("sk1", &update_req, &opts)
        .await
        .unwrap();
    assert_eq!(updated.sharing_scope, Some(RegistrySharingScope::Private));
    let reqs = stub.requests();
    assert_eq!(reqs[4].method, "PATCH");
    assert_eq!(reqs[4].path, "/v2/skills/sk1");
    assert_eq!(
        reqs[4].body.clone().unwrap()["sharingScope"],
        json!("private")
    );

    let versions = skills.list_versions("sk1", &opts).await.unwrap();
    assert_eq!(versions.data.len(), 2);
    assert_eq!(versions.data[0].version, Some(1));
    assert_eq!(versions.data[1].aliases, vec!["latest".to_owned()]);
    assert_eq!(stub.requests()[5].path, "/v2/skills/sk1/versions");

    let mut version_req = CreateSkillVersionRequest::new(definition);
    version_req.notes = Nullable::Null;
    version_req.aliases = Some(vec!["v3".to_owned()]);
    let created_version = skills
        .create_version("sk1", &version_req, &opts)
        .await
        .unwrap();
    assert_eq!(created_version.version, Some(3));
    assert_eq!(created_version.deduplicated, Some(false));
    let reqs = stub.requests();
    assert_eq!(reqs[6].method, "POST");
    assert_eq!(reqs[6].path, "/v2/skills/sk1/versions");
    let body = reqs[6].body.clone().unwrap();
    assert_eq!(body["notes"], Value::Null);
    assert_eq!(body["aliases"], json!(["v3"]));

    let version = skills
        .get_version(
            "sk1",
            2,
            &GetSkillVersionQuery {
                fields: Some(vec!["definition".to_owned()]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(version.version, Some(2));
    assert_eq!(
        stub.requests()[7].path,
        "/v2/skills/sk1/versions/2?fields=definition"
    );

    let meta_req = UpdateSkillVersionRequest {
        notes: Nullable::Value("n2".to_owned()),
        aliases: Some(AliasList {
            values: vec![],
            extra: Map::new(),
        }),
        ..UpdateSkillVersionRequest::default()
    };
    let meta = skills
        .update_version_metadata("sk1", 2, &meta_req, &opts)
        .await
        .unwrap();
    assert_eq!(meta.notes.as_deref(), Some("n2"));
    let reqs = stub.requests();
    assert_eq!(reqs[8].method, "PATCH");
    assert_eq!(reqs[8].path, "/v2/skills/sk1/versions/2");
    let body = reqs[8].body.clone().unwrap();
    assert_eq!(body["notes"], json!("n2"));
    assert_eq!(body["aliases"], json!({"values": []}));
}

#[tokio::test]
async fn extra_key_guard_and_segment_validation() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let skills = client.skills();
    let opts = RequestOptions::default();

    let mut req = CreateSkillRequest::new("n", SkillDefinition::default());
    req.extra = Map::from_iter([("name".to_owned(), json!("x"))]);
    let err = skills.create(&req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let req = UpdateSkillRequest {
        extra: Map::from_iter([("sharingScope".to_owned(), json!("private"))]),
        ..UpdateSkillRequest::default()
    };
    let err = skills
        .update_metadata("sk1", &req, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let mut req = CreateSkillVersionRequest::new(SkillDefinition::default());
    req.extra = Map::from_iter([("definition".to_owned(), json!({}))]);
    let err = skills.create_version("sk1", &req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let req = UpdateSkillVersionRequest {
        extra: Map::from_iter([("aliases".to_owned(), json!({"values": []}))]),
        ..UpdateSkillVersionRequest::default()
    };
    let err = skills
        .update_version_metadata("sk1", 1, &req, &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let err = skills.delete("", &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "skill_id" }));
    let err = skills
        .get("..", &GetSkillQuery::default(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "skill_id" }));
    let err = skills.list_versions(".", &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "skill_id" }));

    assert!(stub.requests().is_empty());
}
