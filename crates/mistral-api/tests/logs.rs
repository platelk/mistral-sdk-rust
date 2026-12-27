//! Acceptance tests for logs (`/v1/observability/logs*`) against a stub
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

use mistral_api::logs::{Log, LogOptionsQuery, LogSearchQuery, LogSearchRequest, Order};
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
async fn search_fields_options_decode() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "logs": {"results": [{"timestamp": "2026-01-01T00:00:00Z", "trace_id": "t1", "severity_text": "INFO", "body": "hello", "weird": 1}], "next": "n", "cursor": null}
        })),
        Reply::json(200, json!({"field_definitions": [{"name": "severity_text", "type": "string"}]})),
        Reply::json(200, json!({"options": ["INFO", "ERROR"], "weird": 2})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let logs = client.logs();

    let found = logs
        .search(
            &LogSearchRequest {
                from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
                to: Nullable::Absent,
                page_size: Some(10),
                cursor: Nullable::Null,
                search_expression: Nullable::Value("severity_text = 'INFO'".to_owned()),
                order: Some(Order::Desc),
                extra: Map::from_iter([("custom".to_owned(), json!(true))]),
            },
            &opts,
        )
        .await
        .unwrap();
    let feed = found.logs.unwrap();
    assert_eq!(feed.results.len(), 1);
    assert_eq!(feed.results[0].trace_id.as_deref(), Some("t1"));
    assert_eq!(feed.results[0].severity_text.as_deref(), Some("INFO"));
    assert_eq!(feed.results[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(feed.next, Nullable::Value("n".to_owned()));
    assert_eq!(feed.cursor, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/observability/logs/search");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["from"], json!("2026-01-01T00:00:00Z"));
    assert_eq!(body["page_size"], json!(10));
    assert_eq!(body["cursor"], Value::Null);
    assert_eq!(body["order"], json!("desc"));
    assert_eq!(body["custom"], json!(true));
    assert!(body.get("to").is_none());

    let fields = logs.list_fields(&opts).await.unwrap();
    assert_eq!(fields.field_definitions.len(), 1);
    assert_eq!(stub.requests()[1].path, "/v1/observability/logs/fields");

    let options = logs.fetch_options("severity text", &opts).await.unwrap();
    assert_eq!(
        options.options,
        Nullable::Value(vec!["INFO".to_owned(), "ERROR".to_owned()])
    );
    assert_eq!(options.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/observability/logs/fields/severity%20text/options"
    );
}

#[tokio::test]
async fn invalid_field_names_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let logs = client.logs();
    for bad in ["", ".", ".."] {
        let err = logs
            .fetch_options(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "field_name"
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
    let logs = client.logs();
    let req = LogSearchRequest {
        extra: Map::from_iter([("order".to_owned(), json!("asc"))]),
        ..LogSearchRequest::default()
    };
    let err = logs
        .search(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn log_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"logs": {"results": [{"trace_id": "t1", "severity_text": "weird-sev", "weird": [1]}]}}),
    )])
    .await;
    let client = client(&stub.base_url());
    let log = client
        .logs()
        .search(&LogSearchRequest::default(), &RequestOptions::default())
        .await
        .unwrap()
        .logs
        .unwrap()
        .results
        .into_iter()
        .next()
        .unwrap();
    let encoded = serde_json::to_value(&log).unwrap();
    let decoded: Log = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(log, decoded);
    assert_eq!(encoded["severity_text"], json!("weird-sev"));
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}

#[tokio::test]
async fn fetch_options_with_sends_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"options": ["INFO"]})),
        Reply::json(200, json!({"options": ["INFO"]})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let logs = client.logs();

    let query = LogOptionsQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
    };
    logs.fetch_options_with("severity_text", &query, &opts)
        .await
        .unwrap();
    // The plain method still sends no query string (backward compatible).
    logs.fetch_options("severity_text", &opts).await.unwrap();

    let reqs = stub.requests();
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/observability/logs/fields/severity_text/options?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }
    assert_eq!(
        reqs[1].path,
        "/v1/observability/logs/fields/severity_text/options"
    );
}

#[tokio::test]
async fn search_with_sends_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"logs": {"results": []}})),
        Reply::json(200, json!({"logs": {"results": []}})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let logs = client.logs();

    let query = LogSearchQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
        page_size: Some(25),
        cursor: Nullable::Value("c1".to_owned()),
    };
    logs.search_with(&LogSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    // The plain method still sends no query string (backward compatible).
    logs.search(&LogSearchRequest::default(), &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/observability/logs/search?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
        "page_size=25",
        "cursor=c1",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }
    assert_eq!(reqs[1].path, "/v1/observability/logs/search");
}
