//! Acceptance tests for the routes added for the client-python
//! `9c155667` upstream sync (PR #664) against a stub server.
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
async fn billing_spending_limits_me_decodes_and_sends_the_right_wire() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "user": {"exempt": false, "limits": [{"id": "l1", "source": "organization", "product": "api", "period": "monthly", "period_count": 1, "anchor": "first_of_month", "amount": 100, "currency": "USD", "used": 12.5, "resets_at": "2026-02-01T00:00:00Z", "reached": false, "user_group_id": null, "locked": false, "products": ["api"], "weird": 1}]},
            "api_keys": [{"api_key_id": "k1", "limits": []}],
            "blocked": {"api": {"reason": "limit_reached", "message": "org limit", "limit": {"product": "api", "period": "monthly", "amount": 100.0, "currency": "USD", "resets_at": null, "locked": false}}, "vibe": null},
            "future": "x"
        }),
    )])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();

    let limits = client
        .billing()
        .get_my_spending_limits(&opts)
        .await
        .unwrap();
    assert_eq!(limits.extra.get("future"), Some(&json!("x")));
    let Nullable::Value(user) = &limits.user else {
        panic!("user must be a value");
    };
    assert_eq!(user.exempt, Some(false));
    let limit = &user.limits.as_ref().unwrap()[0];
    assert_eq!(limit.id.as_deref(), Some("l1"));
    assert_eq!(limit.source.as_deref(), Some("organization"));
    assert_eq!(limit.used, Some(12.5));
    assert_eq!(limit.extra.get("weird"), Some(&json!(1)));
    let keys = limits.api_keys.as_ref().unwrap();
    assert_eq!(keys[0].api_key_id.as_deref(), Some("k1"));
    let blocked = limits.blocked.as_ref().unwrap();
    let Nullable::Value(api) = &blocked.api else {
        panic!("api block must be a value");
    };
    assert_eq!(api.reason.as_deref(), Some("limit_reached"));
    assert!(matches!(blocked.vibe, Nullable::Null));
    // extra round-trip
    let round = serde_json::to_value(&limits).unwrap();
    assert_eq!(round["future"], json!("x"));
    assert_eq!(round["blocked"]["vibe"], serde_json::Value::Null);

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/billing/spending-limits/me");
}

#[tokio::test]
async fn scorer_templates_and_version_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"data": [{"slug": "s1", "name": "Scorer 1", "description": "d", "config": {"kind": "llm_judge"}, "variables": [{"name": "v", "description": "vd"}], "selector_hint": null, "x": 1}], "next": null}),
        ),
        Reply::json(
            200,
            json!({"slug": "s1", "name": "Scorer 1", "description": "d", "config": {}, "variables": [], "selector_hint": "hint"}),
        ),
        Reply::json(
            200,
            json!({"version": 3, "config": {"kind": "llm_judge"}, "variables": ["a"], "creator_id": "u1", "created_at": "2026-01-01T00:00:00Z", "creator_type": "user", "y": 2}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let scorers = client.scorers();

    let list = scorers.list_templates(&opts).await.unwrap();
    let tpl = &list.data.as_ref().unwrap()[0];
    assert_eq!(tpl.slug.as_deref(), Some("s1"));
    assert_eq!(
        tpl.variables.as_ref().unwrap()[0].name.as_deref(),
        Some("v")
    );
    assert_eq!(tpl.extra.get("x"), Some(&json!(1)));

    let tpl = scorers.get_template("s1", &opts).await.unwrap();
    assert_eq!(tpl.selector_hint, Nullable::Value("hint".to_owned()));

    let version = scorers.get_version("sc1", 3, &opts).await.unwrap();
    assert_eq!(version.version, Some(3));
    assert_eq!(version.variables, vec!["a".to_owned()]);
    assert_eq!(version.creator_type.as_deref(), Some("user"));
    assert_eq!(version.extra.get("y"), Some(&json!(2)));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/observability/scorer-templates");
    assert_eq!(reqs[1].path, "/v1/observability/scorer-templates/s1");
    assert_eq!(reqs[2].path, "/v1/observability/scorers/sc1/versions/3");
}

#[tokio::test]
async fn service_account_suspend_resume_send_empty_body_posts() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"id": "sa1", "name": "bot", "suspended_at": "2026-01-01T00:00:00Z"}),
        ),
        Reply::json(
            200,
            json!({"id": "sa1", "name": "bot", "suspended_at": null}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let accounts = client.service_accounts();

    let suspended = accounts.suspend("sa1", &opts).await.unwrap();
    assert_eq!(suspended.id.as_deref(), Some("sa1"));
    let resumed = accounts.resume("sa1", &opts).await.unwrap();
    assert_eq!(resumed.id.as_deref(), Some("sa1"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/service-accounts/sa1/suspend");
    assert!(reqs[0].body_raw.is_empty());
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/service-accounts/sa1/resume");
    assert!(reqs[1].body_raw.is_empty());
}

#[tokio::test]
async fn audio_session_close_session_posts_close_with_204() {
    let stub = StubServer::start(vec![Reply::bytes(204, vec![])]).await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();

    client
        .audio_sessions()
        .close_session("sess 1", &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/audio/sessions/sess%201/close");
    assert!(reqs[0].body_raw.is_empty());
}

#[tokio::test]
async fn search_index_document_update_and_delete_by_filter() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"document_id": "d1", "chunk_count": 3, "z": 0})),
        Reply::json(
            200,
            json!({"matched": 2, "deleted_document_ids": ["d1", "d2"], "has_more": false}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let indexes = client.search_indexes();

    let updated = indexes
        .update_document("idx", "d1", json!({"content": "new"}), &opts)
        .await
        .unwrap();
    assert_eq!(updated.document_id.as_deref(), Some("d1"));
    assert_eq!(updated.chunk_count, Some(3));
    assert_eq!(updated.extra.get("z"), Some(&json!(0)));

    let deleted = indexes
        .delete_documents_by_filter("idx", json!({"field": "a"}), &opts)
        .await
        .unwrap();
    assert_eq!(deleted.matched, Some(2));
    assert_eq!(
        deleted.deleted_document_ids.as_deref(),
        Some(&["d1".to_owned(), "d2".to_owned()][..])
    );
    assert_eq!(deleted.has_more, Some(false));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PATCH");
    assert_eq!(reqs[0].path, "/v1/context/search-indexes/idx/documents/d1");
    assert_eq!(reqs[0].body, Some(json!({"content": "new"})));
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(
        reqs[1].path,
        "/v1/context/search-indexes/idx/documents/delete"
    );
    assert_eq!(reqs[1].body, Some(json!({"filter": {"field": "a"}})));
}
