//! Acceptance tests for library sharing (`/v1/libraries/{id}/share`)
//! against a stub server. Deterministic: zero backoff base, no sleeps.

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

use mistral_api::libraries::{ListSharingResponse, ShareCreateRequest, ShareLevel};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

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
async fn list_shares_decodes_the_entries() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"data": [{"library_id": "lib1", "org_id": "org1", "role": "reader", "share_with_type": "workspace", "share_with_uuid": "ws1", "future": 3}]}),
    )])
    .await;
    let page = client(&stub.base_url())
        .libraries()
        .list_shares("lib 1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].library_id.as_deref(), Some("lib1"));
    assert_eq!(
        page.data[0].share_with_uuid,
        Nullable::Value("ws1".to_owned())
    );
    assert_eq!(page.data[0].extra.get("future"), Some(&json!(3)));
    assert_eq!(stub.requests()[0].path, "/v1/libraries/lib%201/share");
}

#[tokio::test]
async fn share_puts_the_body_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"library_id": "lib1", "role": "writer", "share_with_type": "user", "share_with_uuid": "u1"}),
    )])
    .await;
    let mut req = ShareCreateRequest::new(ShareLevel::Editor);
    req.share_with_uuid = Nullable::Value("u1".to_owned());
    req.share_with_type = Nullable::Value("user".to_owned());
    req.extra.insert("custom".to_owned(), json!(1));
    let sharing = client(&stub.base_url())
        .libraries()
        .share("lib1", &req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(sharing.role.as_deref(), Some("writer"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PUT");
    assert_eq!(reqs[0].path, "/v1/libraries/lib1/share");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["level"], json!("Editor"));
    assert_eq!(body["share_with_uuid"], json!("u1"));
    assert_eq!(body["share_with_type"], json!("user"));
    assert_eq!(body["custom"], json!(1));
}

#[tokio::test]
async fn unshare_accepts_200_and_204() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"library_id": "lib1", "role": "reader"})),
        Reply::bytes(204, vec![]),
    ])
    .await;
    let c = client(&stub.base_url());
    let libs = c.libraries();
    let removed = libs
        .unshare("lib1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(removed.role.as_deref(), Some("reader"));
    assert_eq!(stub.requests()[0].method, "DELETE");
    let empty = libs
        .unshare("lib1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(empty, mistral_api::libraries::Sharing::default());
}

#[tokio::test]
async fn invalid_ids_and_extra_keys_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url());
    let libs = c.libraries();
    for bad in ["", ".", ".."] {
        let err = libs
            .list_shares(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "library_id"
                }
            ),
            "{err:?}"
        );
    }
    let mut req = ShareCreateRequest::new(ShareLevel::Viewer);
    req.extra.insert("level".to_owned(), json!("Editor"));
    let err = libs
        .share("lib1", &req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn sharing_list_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"data": [{"library_id": "lib1", "weird": [1]}]}),
    )])
    .await;
    let page = client(&stub.base_url())
        .libraries()
        .list_shares("lib1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: ListSharingResponse = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["data"][0]["weird"], json!([1]));
    let _: Value = encoded;
}
