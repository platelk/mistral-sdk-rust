//! Acceptance tests for scorers (`GET/POST /v1/observability/scorers`,
//! `GET/PATCH/DELETE /v1/observability/scorers/{scorer_slug}`) against a stub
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

use mistral_api::scorers::{
    CreateScorerRequest, EditScorerRequest, ListScorers, Scorer, ScorerKind,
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
async fn list_create_get_update_decode() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "scorers": {
                "count": 2,
                "results": [
                    {"slug": "s1", "name": "Accuracy", "kind": "llm_judge", "is_ootb": false, "description": null},
                    {"slug": "s2", "name": "OOTB", "kind": "weird-kind", "is_ootb": true}
                ],
                "next": null, "previous": "prev-cursor", "weird": 1
            }
        })),
        Reply::json(201, json!({
            "slug": "s1", "name": "Accuracy", "description": "acc scorer", "kind": "llm_judge",
            "latest_version": {"version": 1, "config": {"model": "mistral-large-latest"}, "variables": ["a"], "creator_id": "u1", "created_at": "2026-01-01T00:00:00Z"},
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z", "weird": 2
        })),
        Reply::json(200, json!({"slug": "s1", "kind": "llm_judge", "latest_version": {"version": 2}})),
        Reply::json(200, json!({"slug": "s1", "name": "Accuracy v2", "description": null})),
    ])
    .await;
    let client = client(&stub.base_url());
    let scorers = client.scorers();
    let opts = RequestOptions::default();

    let list = scorers
        .list(
            &ListScorers {
                created_by_me: Some(true),
                ootb: Some(false),
                q: Nullable::Value("acc".to_owned()),
                page_size: Some(10),
                page: Some(2),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = list.scorers.unwrap();
    assert_eq!(page.count, Some(2));
    assert_eq!(page.results.len(), 2);
    assert_eq!(page.results[0].kind, Some(ScorerKind::LlmJudge));
    assert_eq!(
        page.results[1].kind,
        Some(ScorerKind::Unknown("weird-kind".to_owned()))
    );
    assert_eq!(page.results[0].description, Nullable::Null);
    assert_eq!(page.previous, Nullable::Value("prev-cursor".to_owned()));
    assert_eq!(page.extra.get("weird"), Some(&json!(1)));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/observability/scorers?created_by_me=true&ootb=false&q=acc&page_size=10&page=2"
    );

    let created = scorers
        .create(
            &CreateScorerRequest {
                extra: Map::from_iter([("custom".to_owned(), json!(true))]),
                ..CreateScorerRequest::new(
                    "Accuracy",
                    ScorerKind::LlmJudge,
                    json!({"model": "mistral-large-latest", "prompt_template": "...", "output_spec": {}}),
                )
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(created.slug.as_deref(), Some("s1"));
    assert_eq!(created.kind, Some(ScorerKind::LlmJudge));
    assert_eq!(created.latest_version.unwrap().version, Some(1));
    assert_eq!(created.extra.get("weird"), Some(&json!(2)));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/observability/scorers");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("Accuracy"));
    assert_eq!(body["kind"], json!("llm_judge"));
    assert_eq!(body["config"]["model"], json!("mistral-large-latest"));
    assert_eq!(body["custom"], json!(true));
    assert!(body.get("description").is_none());

    let got = scorers.get("sc 1", &opts).await.unwrap();
    assert_eq!(got.slug.as_deref(), Some("s1"));
    assert_eq!(got.latest_version.unwrap().version, Some(2));
    assert_eq!(stub.requests()[2].path, "/v1/observability/scorers/sc%201");

    let updated = scorers
        .update(
            "s1",
            &EditScorerRequest {
                name: Nullable::Value("Accuracy v2".to_owned()),
                description: Nullable::Null,
                config: Nullable::Absent,
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(updated.name.as_deref(), Some("Accuracy v2"));
    assert_eq!(updated.description, Nullable::Null);
    assert_eq!(stub.requests()[3].method, "PATCH");
    assert_eq!(stub.requests()[3].path, "/v1/observability/scorers/s1");
    let body = stub.requests()[3].body.clone().unwrap();
    assert_eq!(body["name"], json!("Accuracy v2"));
    assert_eq!(body["description"], Value::Null);
    assert!(body.get("config").is_none());
}

#[tokio::test]
async fn invalid_slugs_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let scorers = client.scorers();
    for bad in ["", ".", ".."] {
        let err = scorers
            .get(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "scorer_slug"
                }
            ),
            "{err:?}"
        );
        let err = scorers
            .update(
                bad,
                &EditScorerRequest::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "scorer_slug"
                }
            ),
            "{err:?}"
        );
        let err = scorers
            .delete(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "scorer_slug"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn extra_keys_naming_typed_fields_are_rejected() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let scorers = client.scorers();
    let req = CreateScorerRequest {
        extra: Map::from_iter([("kind".to_owned(), json!("dupe"))]),
        ..CreateScorerRequest::new("N", ScorerKind::LlmJudge, json!({}))
    };
    let err = scorers
        .create(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let edit = EditScorerRequest {
        extra: Map::from_iter([("config".to_owned(), json!({}))]),
        ..EditScorerRequest::default()
    };
    let err = scorers
        .update("s1", &edit, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn delete_sends_delete_and_returns_unit_on_204() {
    let stub = StubServer::start(vec![
        Reply::bytes(204, Vec::new()),
        Reply::bytes(204, Vec::new()),
    ])
    .await;
    let client = client(&stub.base_url());
    let scorers = client.scorers();
    let opts = RequestOptions::default();

    scorers.delete("s1", &opts).await.unwrap();
    scorers.delete("sc 1", &opts).await.unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "DELETE");
    assert_eq!(reqs[0].path, "/v1/observability/scorers/s1");
    assert!(reqs[0].body.is_none());
    assert!(reqs[0].body_raw.is_empty());
    assert_eq!(reqs[1].method, "DELETE");
    assert_eq!(reqs[1].path, "/v1/observability/scorers/sc%201");
    assert!(reqs[1].body.is_none());
}

#[tokio::test]
async fn scorer_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"slug": "s1", "kind": "some-new-kind", "description": null, "weird": [1]}),
    )])
    .await;
    let scorer = client(&stub.base_url())
        .scorers()
        .get("s1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&scorer).unwrap();
    let decoded: Scorer = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(scorer, decoded);
    assert_eq!(encoded["kind"], json!("some-new-kind"));
    assert_eq!(encoded["description"], Value::Null);
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}
