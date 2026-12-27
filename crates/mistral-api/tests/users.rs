//! Acceptance tests for users (`/v1/users/me*`, `/v1/whoami`) against a
//! stub server.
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

use mistral_api::users::{ListUsersQuery, Principal};
use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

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
async fn all_four_endpoints_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // get identity (200)
        Reply::json(200, json!({
            "id": "u1", "email": "a@b.c", "first_name": "A", "last_name": null,
            "workspace": {"id": "w1", "name": "ws"},
            "organization": {"id": "o1", "name": "org"},
            "api_key": {"id": "k1", "name": null},
            "weird": 5
        })),
        // list organizations (200)
        Reply::json(200, json!({"organizations": [{"id": "o1", "name": "org"}, {"id": "o2", "name": "org2"}]})),
        // list workspaces (200)
        Reply::json(200, json!({"workspaces": [{"id": "w1", "name": "ws", "organization_id": "o1"}]})),
        // whoami, user principal (200)
        Reply::json(200, json!({
            "principal": {"principal_type": "user", "id": "u1", "email": "a@b.c", "first_name": "A"},
            "customer_id": "c1",
            "organization": {"id": "o1", "name": "org", "org_tier": "pro", "internal": false, "kind": "S"},
            "workspace": {"id": "w1", "name": "ws"}
        })),
        // whoami, service-account principal (200)
        Reply::json(200, json!({
            "principal": {"principal_type": "service_account", "service_account_id": "sa1", "name": "bot"},
            "customer_id": null
        })),
        // whoami, unknown principal (200)
        Reply::json(200, json!({
            "principal": {"principal_type": "UNKNOWN", "raw": {"x": 1}, "is_unknown": true}
        })),
        // whoami again for the round-trip check (200)
        Reply::json(200, json!({
            "principal": {"principal_type": "UNKNOWN", "raw": {"x": 1}, "is_unknown": true}
        })),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let users = client.users();

    let identity = users.get_identity(&opts).await.unwrap();
    assert_eq!(identity.id.as_deref(), Some("u1"));
    assert_eq!(identity.email, Nullable::Value("a@b.c".to_owned()));
    assert_eq!(identity.last_name, Nullable::Null);
    assert_eq!(
        identity.workspace,
        Nullable::Value(mistral_api::users::UserIdentityWorkspace {
            id: Some("w1".to_owned()),
            name: Some("ws".to_owned()),
            extra: serde_json::Map::new(),
        })
    );
    match &identity.api_key {
        Nullable::Value(key) => assert_eq!(key.name, Nullable::Null),
        other => panic!("expected api key, got {other:?}"),
    }
    assert_eq!(identity.extra.get("weird"), Some(&json!(5)));
    assert_eq!(stub.requests()[0].path, "/v1/users/me");

    let query = ListUsersQuery {
        offset: Some(10),
        limit: Some(50),
        organization_id: Some("o1".to_owned()),
    };
    let orgs = users.list_organizations(&query, &opts).await.unwrap();
    assert_eq!(orgs.organizations.len(), 2);
    assert_eq!(orgs.organizations[1].name.as_deref(), Some("org2"));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/users/me/organizations?offset=10&limit=50"
    );

    let workspaces = users.list_workspaces(&query, &opts).await.unwrap();
    assert_eq!(workspaces.workspaces.len(), 1);
    assert_eq!(
        workspaces.workspaces[0].organization_id.as_deref(),
        Some("o1")
    );
    assert_eq!(
        stub.requests()[2].path,
        "/v1/users/me/workspaces?offset=10&limit=50&organization_id=o1"
    );

    let who = users.whoami(&opts).await.unwrap();
    match who.principal.as_ref().unwrap() {
        Principal::User {
            id, email, extra, ..
        } => {
            assert_eq!(id, "u1");
            assert_eq!(*email, Nullable::Value("a@b.c".to_owned()));
            assert!(extra.is_empty());
        }
        other => panic!("expected user principal, got {other:?}"),
    }
    assert_eq!(who.customer_id, Nullable::Value("c1".to_owned()));
    let org = match &who.organization {
        Nullable::Value(org) => org,
        other => panic!("expected organization, got {other:?}"),
    };
    assert_eq!(org.org_tier, Nullable::Value("pro".to_owned()));
    assert_eq!(org.internal, Some(false));
    assert_eq!(stub.requests()[3].path, "/v1/whoami");

    let who = users.whoami(&opts).await.unwrap();
    match who.principal.as_ref().unwrap() {
        Principal::ServiceAccount {
            service_account_id,
            name,
            ..
        } => {
            assert_eq!(service_account_id, "sa1");
            assert_eq!(*name, Nullable::Value("bot".to_owned()));
        }
        other => panic!("expected service-account principal, got {other:?}"),
    }
    assert_eq!(who.customer_id, Nullable::Null);

    let who = users.whoami(&opts).await.unwrap();
    match who.principal.as_ref().unwrap() {
        Principal::Unknown {
            raw, is_unknown, ..
        } => {
            assert_eq!(raw["x"], json!(1));
            assert!(*is_unknown);
        }
        other => panic!("expected unknown principal, got {other:?}"),
    }

    // round-trip: a decoded response re-serialises with the same typed keys
    let who = users.whoami(&opts).await.unwrap();
    let value = serde_json::to_value(&who).unwrap();
    assert_eq!(value["principal"]["principal_type"], json!("UNKNOWN"));
    assert_eq!(value["principal"]["raw"]["x"], json!(1));
}
