//! Acceptance tests for billing (`/v1/billing/budget`,
//! `/v1/billing/subscription`) against a stub server.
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
async fn budget_and_subscription_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "vibe_budget": {"usage_percentage": 12.5, "initial_budget": 100.0, "reset_at": "2026-02-01T00:00:00Z", "currency": "USD", "payg_enabled": true, "weird": 1},
            "api_budget": {"usage_percentage": 0.0, "initial_budget": 50.0, "reset_at": null, "currency": null}
        })),
        Reply::json(200, json!({
            "plan_name": "team", "payg_enabled": true, "vibe_payg_enabled": false, "enterprise": false, "future": "x"
        })),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let billing = client.billing();

    let budget = billing.get_budget(&opts).await.unwrap();
    let vibe = budget.vibe_budget.clone().unwrap();
    assert_eq!(vibe.usage_percentage, Some(12.5));
    assert_eq!(vibe.initial_budget, Some(100.0));
    assert_eq!(
        vibe.reset_at,
        Nullable::Value("2026-02-01T00:00:00Z".to_owned())
    );
    assert_eq!(vibe.currency, Nullable::Value("USD".to_owned()));
    assert_eq!(vibe.payg_enabled, Some(true));
    assert_eq!(vibe.extra.get("weird"), Some(&json!(1)));
    let api = budget.api_budget.clone().unwrap();
    assert_eq!(api.reset_at, Nullable::Null);
    assert_eq!(api.currency, Nullable::Null);
    assert!(api.payg_enabled.is_none());
    // extra round-trip
    let round = serde_json::to_value(&budget).unwrap();
    assert_eq!(round["vibe_budget"]["usage_percentage"], json!(12.5));
    assert_eq!(round["api_budget"]["reset_at"], serde_json::Value::Null);

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/billing/budget");

    let sub = billing.get_subscription(&opts).await.unwrap();
    assert_eq!(sub.plan_name.as_deref(), Some("team"));
    assert_eq!(sub.payg_enabled, Some(true));
    assert_eq!(sub.vibe_payg_enabled, Some(false));
    assert_eq!(sub.enterprise, Some(false));
    assert_eq!(sub.extra.get("future"), Some(&json!("x")));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "GET");
    assert_eq!(reqs[1].path, "/v1/billing/subscription");
}
