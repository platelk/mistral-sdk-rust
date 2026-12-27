//! Acceptance tests for traces (`/v1/observability/traces*`) against a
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

use mistral_api::traces::{
    AggregationRequest, Trace, TraceAggregateQuery, TraceOptionsQuery, TraceSearchQuery,
    TraceSearchRequest, TraceSpansQuery,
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
async fn search_aggregate_fields_options_trace_spans_span_decode() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "traces": {"results": [{"trace_id": "t1", "service_name": "svc", "span_count": 3, "weird": 1}], "next": "n", "cursor": null}
        })),
        Reply::json(200, json!({"data": [{"dim": "x", "value": 1.5}], "meta": {"total": 1}})),
        Reply::json(200, json!({"field_definitions": [{"name": "service_name", "type": "string"}]})),
        Reply::json(200, json!({"options": ["a", "b"], "weird": 2})),
        Reply::json(200, json!({"trace_id": "t1", "root_span_name": "root", "status_code": "OK", "models_used": ["m1"], "weird": 3})),
        Reply::json(200, json!({"spans": {"results": [{"span_id": "s1", "span_name": "op"}], "next": null, "cursor": "c"}})),
        Reply::json(200, json!({"span_id": "s1", "trace_id": "t1", "parent_span_id": "s0", "duration_ns": 42})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let traces = client.traces();

    let found = traces
        .search(
            &TraceSearchRequest {
                from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
                to: Nullable::Absent,
                page_size: Some(10),
                cursor: Nullable::Null,
                search_expression: Nullable::Value("service_name = 'svc'".to_owned()),
                extra: Map::from_iter([("custom".to_owned(), json!(true))]),
            },
            &opts,
        )
        .await
        .unwrap();
    let feed = found.traces.unwrap();
    assert_eq!(feed.results.len(), 1);
    assert_eq!(feed.results[0].trace_id.as_deref(), Some("t1"));
    assert_eq!(feed.results[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(feed.next, Nullable::Value("n".to_owned()));
    assert_eq!(feed.cursor, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/observability/traces/search");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["from"], json!("2026-01-01T00:00:00Z"));
    assert_eq!(body["page_size"], json!(10));
    assert_eq!(body["cursor"], Value::Null);
    assert_eq!(body["search_expression"], json!("service_name = 'svc'"));
    assert_eq!(body["custom"], json!(true));
    assert!(body.get("to").is_none());

    let agg = traces
        .aggregate(
            &AggregationRequest {
                metric: Nullable::Value(json!({"type": "count"})),
                from: Nullable::Absent,
                to: Nullable::Absent,
                dimensions: Some(vec!["service_name".to_owned()]),
                time_dimension: Nullable::Absent,
                search_expression: Nullable::Absent,
                order_by: Nullable::Absent,
                limit: Some(100),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(agg.data.len(), 1);
    assert_eq!(agg.meta, Some(json!({"total": 1})));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/observability/traces/aggregate"
    );
    let body = stub.requests()[1].body.clone().unwrap();
    assert_eq!(body["metric"], json!({"type": "count"}));
    assert_eq!(body["dimensions"], json!(["service_name"]));
    assert_eq!(body["limit"], json!(100));

    let fields = traces.get_trace_fields(&opts).await.unwrap();
    assert_eq!(fields.field_definitions.len(), 1);
    assert_eq!(stub.requests()[2].path, "/v1/observability/traces/fields");

    let options = traces.fetch_options("service name", &opts).await.unwrap();
    assert_eq!(
        options.options,
        Nullable::Value(vec!["a".to_owned(), "b".to_owned()])
    );
    assert_eq!(options.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[3].path,
        "/v1/observability/traces/fields/service%20name/options"
    );

    let trace = traces.get_trace_by_id("tr 1", &opts).await.unwrap();
    assert_eq!(trace.trace_id.as_deref(), Some("t1"));
    assert_eq!(trace.status_code.as_deref(), Some("OK"));
    assert_eq!(trace.models_used.as_deref(), Some(&["m1".to_owned()][..]));
    assert_eq!(trace.extra.get("weird"), Some(&json!(3)));
    assert_eq!(stub.requests()[4].path, "/v1/observability/traces/tr%201");

    let spans = traces.get_trace_spans("t1", &opts).await.unwrap();
    let feed = spans.spans.unwrap();
    assert_eq!(feed.results.len(), 1);
    assert_eq!(feed.results[0].span_id.as_deref(), Some("s1"));
    assert_eq!(feed.cursor, Nullable::Value("c".to_owned()));
    assert_eq!(stub.requests()[5].path, "/v1/observability/traces/t1/spans");

    let span = traces.get_span_by_id("t1", "s1", &opts).await.unwrap();
    assert_eq!(span.span_id.as_deref(), Some("s1"));
    assert_eq!(span.parent_span_id.as_deref(), Some("s0"));
    assert_eq!(span.duration_ns, Some(42));
    assert_eq!(
        stub.requests()[6].path,
        "/v1/observability/traces/t1/spans/s1"
    );
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let traces = client.traces();
    for bad in ["", ".", ".."] {
        for err in [
            traces
                .get_trace_by_id(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            traces
                .get_trace_spans(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            traces
                .get_span_by_id(bad, "s1", &RequestOptions::default())
                .await
                .unwrap_err(),
            traces
                .get_span_by_id("t1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            traces
                .fetch_options(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    Error::InvalidConfig {
                        field: "trace_id" | "span_id" | "field_name"
                    }
                ),
                "{err:?}"
            );
        }
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn extra_keys_naming_typed_fields_are_rejected() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let traces = client.traces();
    let req = TraceSearchRequest {
        extra: Map::from_iter([("page_size".to_owned(), json!(1))]),
        ..TraceSearchRequest::default()
    };
    let err = traces
        .search(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let req = AggregationRequest {
        extra: Map::from_iter([("metric".to_owned(), json!({}))]),
        ..AggregationRequest::default()
    };
    let err = traces
        .aggregate(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn trace_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"trace_id": "t1", "status_code": "weird-status", "weird": [1]}),
    )])
    .await;
    let client = client(&stub.base_url());
    let trace = client
        .traces()
        .get_trace_by_id("t1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&trace).unwrap();
    let decoded: Trace = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(trace, decoded);
    assert_eq!(encoded["status_code"], json!("weird-status"));
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}

#[tokio::test]
async fn with_variants_send_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"options": ["a"]})),
        Reply::json(200, json!({"span_id": "s1", "trace_id": "t1"})),
        Reply::json(
            200,
            json!({"spans": {"results": [], "next": null, "cursor": null}}),
        ),
        Reply::json(200, json!({"options": ["a"]})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let traces = client.traces();

    let options_query = TraceOptionsQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
    };
    traces
        .fetch_options_with("service_name", &options_query, &opts)
        .await
        .unwrap();
    traces
        .get_span_by_id_with("t1", "s1", &options_query, &opts)
        .await
        .unwrap();

    let spans_query = TraceSpansQuery {
        cursor: Nullable::Value("c1".to_owned()),
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        page_size: Some(25),
        to: Nullable::Absent,
    };
    traces
        .get_trace_spans_with("t1", &spans_query, &opts)
        .await
        .unwrap();

    // The plain methods still send no query string (backward compatible).
    traces.fetch_options("service_name", &opts).await.unwrap();

    let reqs = stub.requests();
    let options_path = &reqs[0].path;
    assert!(options_path.starts_with("/v1/observability/traces/fields/service_name/options?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ] {
        assert!(
            options_path.contains(pair),
            "missing {pair} in {options_path}"
        );
    }
    let span_path = &reqs[1].path;
    assert!(span_path.starts_with("/v1/observability/traces/t1/spans/s1?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ] {
        assert!(span_path.contains(pair), "missing {pair} in {span_path}");
    }
    let spans_path = &reqs[2].path;
    assert!(spans_path.starts_with("/v1/observability/traces/t1/spans?"));
    for pair in ["cursor=c1", "from=2026-01-01T00%3A00%3A00Z", "page_size=25"] {
        assert!(spans_path.contains(pair), "missing {pair} in {spans_path}");
    }
    assert!(!spans_path.contains("to="));
    assert_eq!(
        reqs[3].path,
        "/v1/observability/traces/fields/service_name/options"
    );
}

#[tokio::test]
async fn search_and_aggregate_with_send_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"traces": {"results": []}})),
        Reply::json(200, json!({"traces": {"results": []}})),
        Reply::json(200, json!({"data": []})),
        Reply::json(200, json!({"data": []})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let traces = client.traces();

    let search_query = TraceSearchQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
        page_size: Some(25),
        cursor: Nullable::Value("c1".to_owned()),
    };
    traces
        .search_with(&TraceSearchRequest::default(), &search_query, &opts)
        .await
        .unwrap();
    // The plain method still sends no query string (backward compatible).
    traces
        .search(&TraceSearchRequest::default(), &opts)
        .await
        .unwrap();

    let aggregate_query = TraceAggregateQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
    };
    traces
        .aggregate_with(&AggregationRequest::default(), &aggregate_query, &opts)
        .await
        .unwrap();
    traces
        .aggregate(&AggregationRequest::default(), &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let search_path = &reqs[0].path;
    assert!(search_path.starts_with("/v1/observability/traces/search?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
        "page_size=25",
        "cursor=c1",
    ] {
        assert!(
            search_path.contains(pair),
            "missing {pair} in {search_path}"
        );
    }
    assert_eq!(reqs[1].path, "/v1/observability/traces/search");
    let aggregate_path = &reqs[2].path;
    assert!(aggregate_path.starts_with("/v1/observability/traces/aggregate?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ] {
        assert!(
            aggregate_path.contains(pair),
            "missing {pair} in {aggregate_path}"
        );
    }
    assert_eq!(reqs[3].path, "/v1/observability/traces/aggregate");
}
