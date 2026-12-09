//! Acceptance tests for the models lifecycle endpoints: `DELETE
//! /v1/models/{id}`, `PATCH/POST/DELETE /v1/fine_tuning/models/{id}[/archive]`,
//! and the `provider`/`model` query params of `GET /v1/models`.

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

use mistral_api::models::{ListModels, UpdateModelRequest};
use mistral_api::{ApiKey, Client, RequestOptions, RetryPolicy};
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

fn opts() -> RequestOptions {
    RequestOptions::default()
}

#[tokio::test]
async fn list_with_sends_provider_and_model_query_params() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "list", "data": []}),
    )])
    .await;
    let query = ListModels {
        provider: Some("mistral".to_owned()),
        model: Some("mistral-small-latest".to_owned()),
    };
    let list = client(&stub.base_url())
        .models()
        .list_with(&query, &opts())
        .await
        .unwrap();
    assert!(list.data.is_empty());
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(
        reqs[0].path,
        "/v1/models?provider=mistral&model=mistral-small-latest"
    );
}

#[tokio::test]
async fn list_without_query_sends_no_params() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "list", "data": []}),
    )])
    .await;
    client(&stub.base_url())
        .models()
        .list(&opts())
        .await
        .unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/models");
}

#[tokio::test]
async fn delete_model_sends_delete_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "ft:abc", "object": "model", "deleted": true}),
    )])
    .await;
    let resp = client(&stub.base_url())
        .models()
        .delete("ft:abc", &opts())
        .await
        .unwrap();
    assert_eq!(resp.id.as_deref(), Some("ft:abc"));
    assert_eq!(resp.deleted, Some(true));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "DELETE");
    assert_eq!(reqs[0].path, "/v1/models/ft%3Aabc");
}

#[tokio::test]
async fn update_fine_tuned_model_sends_patch_body() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "ft:abc", "type": "fine-tuned", "name": "renamed", "archived": false}),
    )])
    .await;
    let req = UpdateModelRequest {
        name: Some("renamed".to_owned()),
        description: Some("new desc".to_owned()),
        ..UpdateModelRequest::default()
    };
    let card = client(&stub.base_url())
        .models()
        .update("ft:abc", &req, &opts())
        .await
        .unwrap();
    assert_eq!(card.name(), Some("renamed"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PATCH");
    assert_eq!(reqs[0].path, "/v1/fine_tuning/models/ft%3Aabc");
    assert_eq!(
        reqs[0].body.clone().unwrap(),
        json!({"name": "renamed", "description": "new desc"})
    );
}

#[tokio::test]
async fn archive_and_unarchive_hit_the_archive_path() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"id": "ft:abc", "object": "model", "archived": true}),
        ),
        Reply::json(
            200,
            json!({"id": "ft:abc", "object": "model", "archived": false}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let models = client.models();
    let archived = models.archive("ft:abc", &opts()).await.unwrap();
    assert_eq!(archived.archived, Some(true));
    let unarchived = models.unarchive("ft:abc", &opts()).await.unwrap();
    assert_eq!(unarchived.archived, Some(false));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/fine_tuning/models/ft%3Aabc/archive");
    assert_eq!(reqs[1].method, "DELETE");
    assert_eq!(reqs[1].path, "/v1/fine_tuning/models/ft%3Aabc/archive");
}

#[tokio::test]
async fn empty_model_id_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let err = client(&stub.base_url())
        .models()
        .delete("", &opts())
        .await
        .unwrap_err();
    assert!(
        matches!(err, mistral_api::Error::InvalidConfig { .. }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}
