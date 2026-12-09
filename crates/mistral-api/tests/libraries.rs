//! Acceptance tests for library sharing (`/v1/libraries/{id}/share`)
//! against a stub server. Deterministic: zero backoff base, no sleeps.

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

use mistral_api::libraries::{
    CreateLibraryRequest, Library, ListLibraries, ListLibrariesResponse, ListSharingResponse,
    OwnerType, ShareCreateRequest, ShareLevel, UpdateLibraryRequest,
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

#[tokio::test]
async fn crud_list_create_get_delete_update_round_trip() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "data": [{"id": "lib1", "name": "docs", "owner_type": "workspace", "nb_documents": 3, "weird": 1}],
            "pagination": {"page": 1},
            "next_page_token": "tok"
        })),
        Reply::json(200, json!({"id": "lib2", "name": "new", "owner_type": "user", "chunk_size": 1024})),
        Reply::json(200, json!({"id": "lib 1", "name": "docs", "owner_type": "weird-owner"})),
        Reply::json(200, json!({"id": "lib1", "name": "gone"})),
        Reply::json(200, json!({"id": "lib1", "name": "renamed", "description": null})),
        Reply::json(200, json!({"id": "lib1", "name": "renamed-put"})),
        Reply::bytes(204, vec![]),
    ])
    .await;
    let c = client(&stub.base_url());
    let libs = c.libraries();
    let opts = RequestOptions::default();

    let page = libs
        .list(
            &ListLibraries {
                page_size: Some(10),
                page_token: Nullable::Value("tok".to_owned()),
                page: Some(2),
                search: Nullable::Value("doc".to_owned()),
                filter_owned_by_me: Nullable::Value(true),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].id.as_deref(), Some("lib1"));
    assert_eq!(page.data[0].owner_type, Some(OwnerType::Workspace));
    assert_eq!(page.data[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(page.pagination, Nullable::Value(json!({"page": 1})));
    assert_eq!(page.next_page_token, Nullable::Value("tok".to_owned()));
    assert_eq!(stub.requests()[0].method, "GET");
    assert_eq!(
        stub.requests()[0].path,
        "/v1/libraries?page_size=10&page_token=tok&page=2&search=doc&filter_owned_by_me=true"
    );

    let mut create = CreateLibraryRequest {
        name: "new".to_owned(),
        description: Nullable::Value("d".to_owned()),
        chunk_size: Nullable::Value(1024),
        owner_type: Nullable::Value(OwnerType::User),
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    };
    let created = libs.create(&create, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("lib2"));
    assert_eq!(created.owner_type, Some(OwnerType::User));
    assert_eq!(created.chunk_size, Nullable::Value(1024));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/libraries");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("new"));
    assert_eq!(body["description"], json!("d"));
    assert_eq!(body["chunk_size"], json!(1024));
    assert_eq!(body["owner_type"], json!("user"));
    assert_eq!(body["custom"], json!(true));
    create.extra.insert("name".to_owned(), json!("x"));
    let err = libs.create(&create, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let got = libs.get("lib 1", &opts).await.unwrap();
    assert_eq!(got.id.as_deref(), Some("lib 1"));
    assert_eq!(
        got.owner_type,
        Some(OwnerType::Unknown("weird-owner".to_owned()))
    );
    assert_eq!(stub.requests()[2].path, "/v1/libraries/lib%201");

    let deleted = libs.delete("lib1", &opts).await.unwrap();
    assert_eq!(deleted.name.as_deref(), Some("gone"));
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v1/libraries/lib1");

    let mut update = UpdateLibraryRequest {
        name: Some("renamed".to_owned()),
        description: Nullable::Null,
        extra: Map::new(),
    };
    let updated = libs.update("lib1", &update, &opts).await.unwrap();
    assert_eq!(updated.name.as_deref(), Some("renamed"));
    assert_eq!(updated.description, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[4].method, "PATCH");
    assert_eq!(reqs[4].path, "/v1/libraries/lib1");
    let body = reqs[4].body.clone().unwrap();
    assert_eq!(body["name"], json!("renamed"));
    assert_eq!(body["description"], Value::Null);
    update.extra.insert("description".to_owned(), json!("x"));
    let err = libs.update("lib1", &update, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let updated_put = libs
        .update_v1("lib1", &UpdateLibraryRequest::default(), &opts)
        .await
        .unwrap();
    assert_eq!(updated_put.name.as_deref(), Some("renamed-put"));
    assert_eq!(stub.requests()[5].method, "PUT");
    assert_eq!(stub.requests()[5].path, "/v1/libraries/lib1");

    let empty = libs.delete("lib1", &opts).await.unwrap();
    assert_eq!(empty, Library::default());
    assert_eq!(stub.requests()[6].method, "DELETE");
}

#[tokio::test]
async fn crud_invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url());
    let libs = c.libraries();
    for bad in ["", ".", ".."] {
        for err in [
            libs.get(bad, &RequestOptions::default()).await.unwrap_err(),
            libs.delete(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            libs.update(
                bad,
                &UpdateLibraryRequest::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err(),
            libs.update_v1(
                bad,
                &UpdateLibraryRequest::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err(),
        ] {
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
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn library_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "lib1", "name": "docs", "owner_type": "workspace", "weird": [1]}),
    )])
    .await;
    let lib = client(&stub.base_url())
        .libraries()
        .get("lib1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&lib).unwrap();
    let decoded: Library = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(lib, decoded);
    assert_eq!(encoded["owner_type"], json!("workspace"));
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
    let _: ListLibrariesResponse = ListLibrariesResponse::default();
}
