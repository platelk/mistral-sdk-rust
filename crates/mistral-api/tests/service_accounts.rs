//! Acceptance tests for service accounts (`/v1/service-accounts*`) against
//! a stub server.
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

use mistral_api::service_accounts::{
    AssignableRolesQuery, CreateServiceAccountRequest, ListServiceAccountsQuery,
    SetServiceAccountRolesRequest, SortOrder, UpdateServiceAccountRequest,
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
async fn crud_roles_and_assignable_roles_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // list (200)
        Reply::json(200, json!({
            "items": [{"id": "sa1", "name": "bot", "customer_id": "c1", "organization_id": "o1",
                       "workspace_id": "w1", "description": "d", "created_at": "2026-01-01T00:00:00Z",
                       "updated_at": "2026-01-02T00:00:00Z", "deleted_at": null, "weird": 3}]
        })),
        // assignable roles (200)
        Reply::json(200, json!({"items": [{"uuid": "r1", "name": "admin", "description": "d", "is_custom_role": false}]})),
        // create (200)
        Reply::json(200, json!({"id": "sa1", "name": "bot", "workspace_id": "w1", "description": "d"})),
        // get (200)
        Reply::json(200, json!({"id": "sa1", "name": "bot"})),
        // update (200)
        Reply::json(200, json!({"id": "sa1", "description": "d2"})),
        // delete (204)
        Reply::bytes(204, Vec::new()),
        // set roles (200)
        Reply::json(200, json!({"id": "sa1", "name": "bot"})),
        // list roles (200)
        Reply::json(200, json!({"items": [{"role_id": "r1"}, {"role_id": "r2"}]})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let sa = client.service_accounts();

    let query = ListServiceAccountsQuery {
        workspace_id: Nullable::Value("w1".to_owned()),
        include_deleted: Some(true),
        q: Nullable::Null,
        kind: Nullable::Absent,
        order: Some(SortOrder::Desc),
        offset: Some(0),
        limit: Some(20),
    };
    let page = sa.list(&query, &opts).await.unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id.as_deref(), Some("sa1"));
    assert_eq!(page.items[0].description, Nullable::Value("d".to_owned()));
    assert_eq!(page.items[0].deleted_at, Nullable::Null);
    assert_eq!(page.items[0].extra.get("weird"), Some(&json!(3)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(
        reqs[0].path,
        "/v1/service-accounts?workspace_id=w1&include_deleted=true&q=&order=desc&offset=0&limit=20"
    );

    let roles = sa
        .list_assignable_roles(
            &AssignableRolesQuery {
                workspace_id: "w1".to_owned(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(roles.items.len(), 1);
    assert_eq!(roles.items[0].uuid.as_deref(), Some("r1"));
    assert_eq!(roles.items[0].is_custom_role, Some(false));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/service-accounts/assignable-roles?workspace_id=w1"
    );

    let mut create_req = CreateServiceAccountRequest::new("bot", "w1");
    create_req.description = Nullable::Value("d".to_owned());
    create_req.role_ids = Some(vec!["r1".to_owned()]);
    create_req.extra = Map::from_iter([("future".to_owned(), json!(9))]);
    let created = sa.create(&create_req, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("sa1"));
    let reqs = stub.requests();
    assert_eq!(reqs[2].method, "POST");
    assert_eq!(reqs[2].path, "/v1/service-accounts");
    let body = reqs[2].body.clone().unwrap();
    assert_eq!(body["name"], json!("bot"));
    assert_eq!(body["workspace_id"], json!("w1"));
    assert_eq!(body["role_ids"], json!(["r1"]));
    assert_eq!(body["future"], json!(9));

    let got = sa.get("sa 1", &opts).await.unwrap();
    assert_eq!(got.name.as_deref(), Some("bot"));
    assert_eq!(stub.requests()[3].path, "/v1/service-accounts/sa%201");

    let update_req = UpdateServiceAccountRequest {
        description: Nullable::Value("d2".to_owned()),
        role_ids: Nullable::Absent,
        extra: Map::new(),
    };
    let updated = sa.update("sa1", &update_req, &opts).await.unwrap();
    assert_eq!(updated.description, Nullable::Value("d2".to_owned()));
    let reqs = stub.requests();
    assert_eq!(reqs[4].method, "PATCH");
    assert_eq!(reqs[4].path, "/v1/service-accounts/sa1");
    assert_eq!(reqs[4].body.clone().unwrap()["description"], json!("d2"));

    sa.delete("sa1", &opts).await.unwrap();
    assert_eq!(stub.requests()[5].method, "DELETE");
    assert_eq!(stub.requests()[5].path, "/v1/service-accounts/sa1");

    let set = sa
        .set_roles(
            "sa1",
            &SetServiceAccountRolesRequest::new(vec!["r1".to_owned(), "r2".to_owned()]),
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(set.id.as_deref(), Some("sa1"));
    let reqs = stub.requests();
    assert_eq!(reqs[6].method, "PUT");
    assert_eq!(reqs[6].path, "/v1/service-accounts/sa1/roles");
    assert_eq!(
        reqs[6].body.clone().unwrap()["role_ids"],
        json!(["r1", "r2"])
    );

    let assigned = sa.list_roles("sa1", &opts).await.unwrap();
    assert_eq!(assigned.items.len(), 2);
    assert_eq!(assigned.items[0].role_id.as_deref(), Some("r1"));
    assert_eq!(stub.requests()[7].path, "/v1/service-accounts/sa1/roles");
}

#[tokio::test]
async fn extra_key_guard_and_segment_validation() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let sa = client.service_accounts();
    let opts = RequestOptions::default();

    let mut req = CreateServiceAccountRequest::new("n", "w");
    req.extra = Map::from_iter([("name".to_owned(), json!("x"))]);
    let err = sa.create(&req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let mut set = SetServiceAccountRolesRequest::new(vec![]);
    set.extra = Map::from_iter([("role_ids".to_owned(), json!([]))]);
    let err = sa.set_roles("sa1", &set, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    let err = sa.delete("", &opts).await.unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "service_account_id"
        }
    ));
    let err = sa.get("..", &opts).await.unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "service_account_id"
        }
    ));
    let err = sa.list_roles(".", &opts).await.unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "service_account_id"
        }
    ));

    assert!(stub.requests().is_empty());
}
