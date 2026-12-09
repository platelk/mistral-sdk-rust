//! Acceptance tests for optimizations (`GET
//! /v1/observability/optimizations`, `GET .../{optimization_id}`, `GET
//! .../{optimization_id}/trials`) against a stub server.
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

use mistral_api::optimizations::{ListOptimizationTrials, ListOptimizations, OptimizationDetail};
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
async fn list_get_trials_decode() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "optimizations": {
                "count": 2,
                "results": [
                    {"id": "o1", "name": "Opt 1", "algorithm": "mipro", "status": "running", "deleted_at": null, "tags": ["a", "b"]},
                    {"id": "o2", "name": "Opt 2", "status": "done", "config": {"k": 1}}
                ],
                "next": "next-cursor", "previous": null, "weird": 1
            }
        })),
        Reply::json(200, json!({
            "id": "o1", "name": "Opt 1", "status": "running", "deleted_at": null,
            "evaluation": {"id": "e1", "slug": "eval", "name": "Eval"},
            "project": {"id": "p1", "slug": "proj", "name": "Proj"},
            "outcome": {"score": 0.9}, "weird": 2
        })),
        Reply::json(200, json!({
            "trials": {
                "count": 1,
                "results": [{
                    "id": "t1", "optimization_id": "o1", "algorithm_trial_key": "k1", "status": "done",
                    "metadata_": {"m": 1}, "hypothesis": null,
                    "observations": [{"run": {"id": "r1"}, "score": 0.5}]
                }],
                "next": null, "previous": null
            }
        })),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let optimizations = client.optimizations();

    let list = optimizations
        .list(
            &ListOptimizations {
                project: Nullable::Value("proj".to_owned()),
                evaluation: Nullable::Absent,
                status: Nullable::Value("running".to_owned()),
                algorithm: Nullable::Null,
                tags: Nullable::Value(vec!["a".to_owned(), "b".to_owned()]),
                page_size: Some(10),
                page: Some(1),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = list.optimizations.unwrap();
    assert_eq!(page.count, Some(2));
    assert_eq!(page.results.len(), 2);
    assert_eq!(page.results[0].id.as_deref(), Some("o1"));
    assert_eq!(page.results[0].deleted_at, Nullable::Null);
    assert_eq!(
        page.results[0].tags.as_deref(),
        Some(&["a".to_owned(), "b".to_owned()][..])
    );
    assert_eq!(page.next, Nullable::Value("next-cursor".to_owned()));
    assert_eq!(page.previous, Nullable::Null);
    assert_eq!(page.extra.get("weird"), Some(&json!(1)));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/observability/optimizations?project=proj&status=running&tags=a&tags=b&page_size=10&page=1"
    );

    let detail = optimizations.get("op 1", &opts).await.unwrap();
    assert_eq!(detail.id.as_deref(), Some("o1"));
    assert_eq!(
        detail.evaluation,
        Nullable::Value(mistral_api::optimizations::OptimizationReference {
            id: Some("e1".to_owned()),
            slug: Some("eval".to_owned()),
            name: Some("Eval".to_owned()),
            extra: serde_json::Map::new(),
        })
    );
    assert_eq!(detail.outcome, Nullable::Value(json!({"score": 0.9})));
    assert_eq!(detail.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/observability/optimizations/op%201"
    );

    let trials = optimizations
        .list_trials(
            "o1",
            &ListOptimizationTrials {
                page_size: Some(5),
                page: Some(2),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = trials.trials.unwrap();
    assert_eq!(page.count, Some(1));
    let trial = &page.results[0];
    assert_eq!(trial.id.as_deref(), Some("t1"));
    assert_eq!(trial.metadata, Some(json!({"m": 1})));
    assert_eq!(trial.hypothesis, Nullable::Null);
    assert_eq!(trial.observations.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/observability/optimizations/o1/trials?page_size=5&page=2"
    );
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let optimizations = client.optimizations();
    for bad in ["", ".", ".."] {
        let err = optimizations
            .get(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "optimization_id"
                }
            ),
            "{err:?}"
        );
        let err = optimizations
            .list_trials(
                bad,
                &ListOptimizationTrials::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "optimization_id"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn detail_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "o1", "status": "weird-status", "deleted_at": null, "weird": [1]}),
    )])
    .await;
    let client = client(&stub.base_url());
    let detail = client
        .optimizations()
        .get("o1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&detail).unwrap();
    let decoded: OptimizationDetail = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(detail, decoded);
    assert_eq!(encoded["status"], json!("weird-status"));
    assert_eq!(encoded["deleted_at"], Value::Null);
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}
