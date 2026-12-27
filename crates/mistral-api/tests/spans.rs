//! Acceptance tests for spans (`/v1/observability/spans*`,
//! `/v1/observability/pipeline-results*`,
//! `/v1/observability/pipelines*`) against a stub server.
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

use mistral_api::spans::{
    PipelineResultsSearchRequest, Span, SpanAggregateQuery, SpanAggregationRequest,
    SpanOptionsQuery, SpanSearchQuery, SpanSearchRequest,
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
async fn all_eleven_endpoints_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "spans": {"results": [{"span_id": "s1", "trace_id": "t1", "span_name": "op", "weird": 1}], "next": "n", "cursor": null}
        })),
        Reply::json(200, json!({"data": [{"dim": "x", "value": 1.5}], "meta": {"total": 1}})),
        Reply::json(200, json!({"data": [{"dim": "y", "value": 2}], "meta": null})),
        Reply::json(200, json!({"span_evaluations": {"results": [{"id": "e1", "score": 0.9}], "next": null, "cursor": "c"}})),
        Reply::json(200, json!({"span_evaluations": {"results": [{"id": "e2"}], "next": "n2", "cursor": null}})),
        Reply::json(200, json!({"pipeline_results": {"results": [{"id": "p1"}], "next": null, "cursor": null}})),
        Reply::json(200, json!({"field_definitions": [{"name": "status", "type": "string"}]})),
        Reply::json(200, json!({"field_definitions": [{"name": "service_name", "type": "string"}]})),
        Reply::json(200, json!({"field_definitions": [{"name": "score", "type": "float"}]})),
        Reply::json(200, json!({"options": ["a", "b"], "weird": 2})),
        Reply::json(200, json!({"options": null})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let spans = client.spans();

    let search_req = SpanSearchRequest {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Absent,
        page_size: Some(10),
        cursor: Nullable::Null,
        search_expression: Nullable::Value("span_name = 'op'".to_owned()),
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    };

    let found = spans.search(&search_req, &opts).await.unwrap();
    let feed = found.spans.unwrap();
    assert_eq!(feed.results.len(), 1);
    assert_eq!(feed.results[0].span_id.as_deref(), Some("s1"));
    assert_eq!(feed.results[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(feed.next, Nullable::Value("n".to_owned()));
    assert_eq!(feed.cursor, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/observability/spans/search");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["from"], json!("2026-01-01T00:00:00Z"));
    assert_eq!(body["page_size"], json!(10));
    assert_eq!(body["cursor"], Value::Null);
    assert_eq!(body["search_expression"], json!("span_name = 'op'"));
    assert_eq!(body["custom"], json!(true));
    assert!(body.get("to").is_none());

    let agg_req = SpanAggregationRequest {
        from: Nullable::Absent,
        to: Nullable::Absent,
        metric: Nullable::Value(json!({"type": "count"})),
        dimensions: Some(vec!["span_name".to_owned()]),
        time_dimension: Nullable::Absent,
        search_expression: Nullable::Absent,
        order_by: Nullable::Value(json!([{"field": "value", "order": "desc"}])),
        limit: Some(100),
        extra: Map::new(),
    };
    let agg = spans.aggregate(&agg_req, &opts).await.unwrap();
    assert_eq!(agg.data.len(), 1);
    assert_eq!(agg.meta, Some(json!({"total": 1})));
    assert_eq!(stub.requests()[1].path, "/v1/observability/spans/aggregate");
    let body = stub.requests()[1].body.clone().unwrap();
    assert_eq!(body["metric"], json!({"type": "count"}));
    assert_eq!(body["dimensions"], json!(["span_name"]));
    assert_eq!(
        body["order_by"],
        json!([{"field": "value", "order": "desc"}])
    );
    assert_eq!(body["limit"], json!(100));

    let agg_eval = spans
        .aggregate_span_evaluations(&agg_req, &opts)
        .await
        .unwrap();
    assert_eq!(agg_eval.data.len(), 1);
    assert_eq!(agg_eval.meta, None);
    assert_eq!(
        stub.requests()[2].path,
        "/v1/observability/spans/evaluations/aggregate"
    );

    let evals = spans
        .search_span_evaluations(&search_req, &opts)
        .await
        .unwrap();
    let feed = evals.span_evaluations.unwrap();
    assert_eq!(feed.results.len(), 1);
    assert_eq!(feed.results[0]["id"], json!("e1"));
    assert_eq!(feed.cursor, Nullable::Value("c".to_owned()));
    assert_eq!(
        stub.requests()[3].path,
        "/v1/observability/spans/evaluations/search"
    );

    let latest = spans
        .search_latest_span_evaluations(&search_req, &opts)
        .await
        .unwrap();
    assert_eq!(
        latest.span_evaluations.unwrap().results[0]["id"],
        json!("e2")
    );
    assert_eq!(
        stub.requests()[4].path,
        "/v1/observability/spans/evaluations/search/latest"
    );

    let results = spans
        .search_pipeline_results(
            &PipelineResultsSearchRequest {
                pipeline_config_slugs: vec!["pipe-1".to_owned()],
                search_expression: Nullable::Value("status = 'ok'".to_owned()),
                ..PipelineResultsSearchRequest::default()
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(
        results.pipeline_results.unwrap().results[0]["id"],
        json!("p1")
    );
    let reqs = stub.requests();
    assert_eq!(reqs[5].path, "/v1/observability/pipeline-results/search");
    let body = reqs[5].body.clone().unwrap();
    assert_eq!(body["pipeline_config_slugs"], json!(["pipe-1"]));
    assert_eq!(body["search_expression"], json!("status = 'ok'"));

    let fields = spans
        .list_pipeline_result_fields("pipe 1", &opts)
        .await
        .unwrap();
    assert_eq!(fields.field_definitions.len(), 1);
    assert_eq!(
        stub.requests()[6].path,
        "/v1/observability/pipelines/pipe%201/results/fields"
    );

    let span_fields = spans.list_span_fields(&opts).await.unwrap();
    assert_eq!(span_fields.field_definitions.len(), 1);
    assert_eq!(stub.requests()[7].path, "/v1/observability/spans/fields");

    let eval_fields = spans.list_span_eval_fields(&opts).await.unwrap();
    assert_eq!(eval_fields.field_definitions.len(), 1);
    assert_eq!(
        stub.requests()[8].path,
        "/v1/observability/spans/evaluations/fields"
    );

    let options = spans
        .fetch_span_field_options("span name", &opts)
        .await
        .unwrap();
    assert_eq!(
        options.options,
        Nullable::Value(vec!["a".to_owned(), "b".to_owned()])
    );
    assert_eq!(options.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[9].path,
        "/v1/observability/spans/fields/span%20name/options"
    );

    let eval_options = spans
        .fetch_span_eval_field_options("score", &opts)
        .await
        .unwrap();
    assert_eq!(eval_options.options, Nullable::Null);
    assert_eq!(
        stub.requests()[10].path,
        "/v1/observability/spans/evaluations/fields/score/options"
    );
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let spans = client.spans();
    for bad in ["", ".", ".."] {
        for err in [
            spans
                .list_pipeline_result_fields(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            spans
                .fetch_span_field_options(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            spans
                .fetch_span_eval_field_options(bad, &RequestOptions::default())
                .await
                .unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    Error::InvalidConfig {
                        field: "pipeline_id" | "field_name"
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
    let spans = client.spans();
    let req = SpanSearchRequest {
        extra: Map::from_iter([("page_size".to_owned(), json!(1))]),
        ..SpanSearchRequest::default()
    };
    let err = spans
        .search(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let req = PipelineResultsSearchRequest {
        extra: Map::from_iter([("pipeline_config_slugs".to_owned(), json!([]))]),
        ..PipelineResultsSearchRequest::default()
    };
    let err = spans
        .search_pipeline_results(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let req = SpanAggregationRequest {
        extra: Map::from_iter([("metric".to_owned(), json!({}))]),
        ..SpanAggregationRequest::default()
    };
    let err = spans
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
async fn span_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"spans": {"results": [{"span_id": "s1", "status_code": "weird-status", "weird": [1]}]}}),
    )])
    .await;
    let client = client(&stub.base_url());
    let found = client
        .spans()
        .search(&SpanSearchRequest::default(), &RequestOptions::default())
        .await
        .unwrap();
    let span = found.spans.unwrap().results.into_iter().next().unwrap();
    let encoded = serde_json::to_value(&span).unwrap();
    let decoded: Span = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(span, decoded);
    assert_eq!(encoded["status_code"], json!("weird-status"));
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}

#[tokio::test]
async fn field_options_with_variants_send_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"options": ["a"]})),
        Reply::json(200, json!({"options": ["b"]})),
        Reply::json(200, json!({"options": ["a"]})),
        Reply::json(200, json!({"options": ["b"]})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let spans = client.spans();

    let query = SpanOptionsQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
    };
    spans
        .fetch_span_field_options_with("span_name", &query, &opts)
        .await
        .unwrap();
    spans
        .fetch_span_eval_field_options_with("score", &query, &opts)
        .await
        .unwrap();
    // The plain methods still send no query string (backward compatible).
    spans
        .fetch_span_field_options("span_name", &opts)
        .await
        .unwrap();
    spans
        .fetch_span_eval_field_options("score", &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let field_path = &reqs[0].path;
    assert!(field_path.starts_with("/v1/observability/spans/fields/span_name/options?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ] {
        assert!(field_path.contains(pair), "missing {pair} in {field_path}");
    }
    let eval_path = &reqs[1].path;
    assert!(eval_path.starts_with("/v1/observability/spans/evaluations/fields/score/options?"));
    for pair in [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ] {
        assert!(eval_path.contains(pair), "missing {pair} in {eval_path}");
    }
    assert_eq!(
        reqs[2].path,
        "/v1/observability/spans/fields/span_name/options"
    );
    assert_eq!(
        reqs[3].path,
        "/v1/observability/spans/evaluations/fields/score/options"
    );
}

#[tokio::test]
async fn search_with_variants_send_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let client = client(&stub.base_url());
    let spans = client.spans();
    let opts = RequestOptions::default();

    let query = SpanSearchQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
        page_size: Some(25),
        cursor: Nullable::Value("c1".to_owned()),
    };
    spans
        .search_with(&SpanSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    // The plain methods still send no query string (backward compatible).
    spans
        .search(&SpanSearchRequest::default(), &opts)
        .await
        .unwrap();
    spans
        .search_span_evaluations_with(&SpanSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    spans
        .search_span_evaluations(&SpanSearchRequest::default(), &opts)
        .await
        .unwrap();
    spans
        .search_latest_span_evaluations_with(&SpanSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    spans
        .search_latest_span_evaluations(&SpanSearchRequest::default(), &opts)
        .await
        .unwrap();
    spans
        .search_pipeline_results_with(&PipelineResultsSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    spans
        .search_pipeline_results(&PipelineResultsSearchRequest::default(), &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let pairs = [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
        "page_size=25",
        "cursor=c1",
    ];
    let bases = [
        "/v1/observability/spans/search",
        "/v1/observability/spans/evaluations/search",
        "/v1/observability/spans/evaluations/search/latest",
        "/v1/observability/pipeline-results/search",
    ];
    for (i, base) in bases.iter().enumerate() {
        let prefix = format!("{base}?");
        let with_path = &reqs[2 * i].path;
        assert!(with_path.starts_with(prefix.as_str()), "{with_path}");
        for pair in pairs {
            assert!(with_path.contains(pair), "missing {pair} in {with_path}");
        }
        assert_eq!(reqs[2 * i + 1].path, *base);
    }
}

#[tokio::test]
async fn aggregate_with_variants_send_the_additive_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let client = client(&stub.base_url());
    let spans = client.spans();
    let opts = RequestOptions::default();

    let query = SpanAggregateQuery {
        from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        to: Nullable::Value("2026-01-02T00:00:00Z".to_owned()),
    };
    spans
        .aggregate_with(&SpanAggregationRequest::default(), &query, &opts)
        .await
        .unwrap();
    // The plain methods still send no query string (backward compatible).
    spans
        .aggregate(&SpanAggregationRequest::default(), &opts)
        .await
        .unwrap();
    spans
        .aggregate_span_evaluations_with(&SpanAggregationRequest::default(), &query, &opts)
        .await
        .unwrap();
    spans
        .aggregate_span_evaluations(&SpanAggregationRequest::default(), &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let pairs = [
        "from=2026-01-01T00%3A00%3A00Z",
        "to=2026-01-02T00%3A00%3A00Z",
    ];
    let bases = [
        "/v1/observability/spans/aggregate",
        "/v1/observability/spans/evaluations/aggregate",
    ];
    for (i, base) in bases.iter().enumerate() {
        let prefix = format!("{base}?");
        let with_path = &reqs[2 * i].path;
        assert!(with_path.starts_with(prefix.as_str()), "{with_path}");
        for pair in pairs {
            assert!(with_path.contains(pair), "missing {pair} in {with_path}");
        }
        assert_eq!(reqs[2 * i + 1].path, *base);
    }
}
