//! Acceptance tests for evaluations (`/v1/observability/pipelines*`,
//! `/v1/observability/projects*`, `/v1/observability/evaluations_v2*`,
//! `/v1/observability/evaluation-runs_v2*`) against a stub server.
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

use mistral_api::evaluations::{
    CompareRunsRequest, ComputeStatisticsRequest, CreatePipelineRequest, ListEvaluationsQuery,
    ListPipelinesQuery, ListProjectsQuery, PageQuery, RecordSearchRequest, RunSearchRequest,
    UpdatePipelineRequest,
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
#[allow(
    deprecated,
    reason = "exercises compare_runs, deprecated but kept for backward compat (plan seq 90260)"
)]
async fn all_seventeen_endpoints_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // 1. create_pipeline
        Reply::json(201, json!({"id": "p1", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "workspace_id": "w1", "name": "pipe", "slug": "pipe", "description": null, "enabled": true, "creator_id": "u1", "selectors": [{"kind": "span"}], "pipeline_configs": [], "weird": 1})),
        // 2. list_pipelines
        Reply::json(200, json!({"pipelines": {"count": 1, "results": [{"id": "p1", "name": "pipe", "slug": "pipe"}], "next": "n", "previous": null}})),
        // 3. get_pipeline
        Reply::json(200, json!({"id": "p1", "name": "pipe", "slug": "pipe", "enabled": true, "description": "d"})),
        // 4. update_pipeline
        Reply::json(200, json!({"id": "p1", "name": "pipe2", "slug": "pipe", "enabled": false})),
        // 5. delete_pipeline (204 empty)
        Reply::bytes(204, vec![]),
        // 6. list_projects
        Reply::json(200, json!({"projects": {"count": 1, "results": [{"id": "pr1", "name": "proj", "slug": "proj", "workspace_id": "w1", "creator_id": "u1", "description": null, "is_favorite": true}], "next": null, "previous": null}})),
        // 7. get_project
        Reply::json(200, json!({"id": "pr1", "name": "proj", "slug": "proj", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null, "workspace_id": "w1", "creator_id": "u1", "description": "d", "weird": 2})),
        // 8. list_evaluations
        Reply::json(200, json!({"evaluations": {"count": 1, "results": [{"id": "e1", "name": "eval", "slug": "eval", "project_id": "pr1", "tags": ["t"], "description": null}], "next": "n2", "previous": null}})),
        // 9. get_evaluation
        Reply::json(200, json!({"id": "e1", "name": "eval", "slug": "eval", "project_id": "pr1", "workspace_id": "w1", "creator_id": "u1", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null, "description": "d", "tags": ["t"], "metadata": {"k": "v"}, "is_favorite": false})),
        // 10. search_runs
        Reply::json(200, json!({"runs": {"count": 1, "results": [{"id": "r1", "name": "run", "evaluation_id": "e1", "creator_id": "u1", "status": "done"}], "next": null, "previous": null}})),
        // 11. compare_runs
        Reply::json(200, json!({"baseline": {"run_id": "r1", "score": 0.9}, "candidates": [{"run_id": "r2", "score": 0.8}], "weird": 3})),
        // 12. search_all_runs
        Reply::json(200, json!({"runs": {"count": 2, "results": [{"id": "r1"}, {"id": "r2"}], "next": "n3", "previous": null}})),
        // 13. get_run
        Reply::json(200, json!({"id": "r1", "name": "run", "evaluation_id": "e1", "creator_id": "u1", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null, "status": "done"})),
        // 14. get_run_statistics
        Reply::json(200, json!({"run_id": "r1", "statistics": {"judge": {"mean": 0.9}}, "goal_results": {"g1": true}, "passed": true, "weird": 4})),
        // 15. compute_run_statistics
        Reply::json(200, json!({"run_id": "r1", "statistics": {"judge": {"mean": 0.85}}, "passed": null})),
        // 16. get_run_record
        Reply::json(200, json!({"id": "rec1", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null, "input": {"q": "hi"}, "dataset_record_id": "dr1", "output_record": {"a": "yo"}})),
        // 17. search_run_records
        Reply::json(200, json!({"records": {"count": 1, "results": [{"id": "rec1", "input": {"q": "hi"}, "dataset_record_id": null}], "next": null, "previous": null}})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let evals = client.evaluations();

    // 1. create_pipeline
    let create = CreatePipelineRequest {
        name: "pipe".to_owned(),
        description: Nullable::Value("d".to_owned()),
        selectors: vec![json!({"kind": "span"})],
        definitions: vec![json!({"judge": "j1"})],
        enabled: Some(true),
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    };
    let pipeline = evals.create_pipeline(&create, &opts).await.unwrap();
    assert_eq!(pipeline.id.as_deref(), Some("p1"));
    assert_eq!(pipeline.slug.as_deref(), Some("pipe"));
    assert_eq!(pipeline.enabled, Some(true));
    assert_eq!(pipeline.selectors.len(), 1);
    assert_eq!(pipeline.extra.get("weird"), Some(&json!(1)));
    assert_eq!(stub.requests()[0].method, "POST");
    assert_eq!(stub.requests()[0].path, "/v1/observability/pipelines");
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("pipe"));
    assert_eq!(body["description"], json!("d"));
    assert_eq!(body["selectors"], json!([{"kind": "span"}]));
    assert_eq!(body["definitions"], json!([{"judge": "j1"}]));
    assert_eq!(body["enabled"], json!(true));
    assert_eq!(body["custom"], json!(true));

    // 2. list_pipelines (query string)
    let list = evals
        .list_pipelines(
            &ListPipelinesQuery {
                enabled: Nullable::Value(true),
                from: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
                to: Nullable::Null,
                page_size: Some(10),
                page: Some(2),
                q: Nullable::Value("pipe".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = list.pipelines.unwrap();
    assert_eq!(page.count, Some(1));
    assert_eq!(page.results[0].id.as_deref(), Some("p1"));
    assert_eq!(page.next, Nullable::Value("n".to_owned()));
    assert_eq!(page.previous, Nullable::Null);
    assert_eq!(stub.requests()[1].method, "GET");
    assert_eq!(
        stub.requests()[1].path,
        "/v1/observability/pipelines?enabled=true&from=2026-01-01T00%3A00%3A00Z&to=&q=pipe&page_size=10&page=2"
    );

    // 3. get_pipeline
    let got = evals.get_pipeline("p 1", &opts).await.unwrap();
    assert_eq!(got.name.as_deref(), Some("pipe"));
    assert_eq!(got.description, Nullable::Value("d".to_owned()));
    assert_eq!(stub.requests()[2].path, "/v1/observability/pipelines/p%201");

    // 4. update_pipeline (PUT with JSON body)
    let update = UpdatePipelineRequest {
        name: Some("pipe2".to_owned()),
        description: Nullable::Null,
        selectors: Nullable::Absent,
        definitions: Nullable::Value(vec![json!({"judge": "j2"})]),
        enabled: Some(false),
        extra: Map::new(),
    };
    let updated = evals.update_pipeline("p1", &update, &opts).await.unwrap();
    assert_eq!(updated.name.as_deref(), Some("pipe2"));
    assert_eq!(updated.enabled, Some(false));
    assert_eq!(stub.requests()[3].method, "PUT");
    assert_eq!(stub.requests()[3].path, "/v1/observability/pipelines/p1");
    let body = stub.requests()[3].body.clone().unwrap();
    assert_eq!(body["name"], json!("pipe2"));
    assert_eq!(body["description"], Value::Null);
    assert_eq!(body["definitions"], json!([{"judge": "j2"}]));
    assert_eq!(body["enabled"], json!(false));
    assert!(body.get("selectors").is_none());

    // 5. delete_pipeline (204 -> Value::Null)
    let deleted = evals.delete_pipeline("p1", &opts).await.unwrap();
    assert_eq!(deleted, Value::Null);
    assert_eq!(stub.requests()[4].method, "DELETE");
    assert_eq!(stub.requests()[4].path, "/v1/observability/pipelines/p1");

    // 6. list_projects
    let projects = evals
        .list_projects(
            &ListProjectsQuery {
                q: Nullable::Value("proj".to_owned()),
                page_size: Some(50),
                page: Some(1),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = projects.projects.unwrap();
    assert_eq!(page.results[0].slug.as_deref(), Some("proj"));
    assert_eq!(page.results[0].is_favorite, Some(true));
    assert_eq!(
        stub.requests()[5].path,
        "/v1/observability/projects?q=proj&page_size=50&page=1"
    );

    // 7. get_project
    let project = evals.get_project("proj", &opts).await.unwrap();
    assert_eq!(project.id.as_deref(), Some("pr1"));
    assert_eq!(project.deleted_at, Nullable::Null);
    assert_eq!(project.extra.get("weird"), Some(&json!(2)));
    assert_eq!(stub.requests()[6].path, "/v1/observability/projects/proj");

    // 8. list_evaluations
    let evaluations = evals
        .list_evaluations(
            "proj",
            &ListEvaluationsQuery {
                page_size: Some(20),
                page: None,
            },
            &opts,
        )
        .await
        .unwrap();
    let page = evaluations.evaluations.unwrap();
    assert_eq!(page.results[0].slug.as_deref(), Some("eval"));
    assert_eq!(page.results[0].tags, vec!["t".to_owned()]);
    assert_eq!(page.next, Nullable::Value("n2".to_owned()));
    assert_eq!(
        stub.requests()[7].path,
        "/v1/observability/projects/proj/evaluations_v2?page_size=20"
    );

    // 9. get_evaluation
    let evaluation = evals.get_evaluation("eval", &opts).await.unwrap();
    assert_eq!(evaluation.id.as_deref(), Some("e1"));
    assert_eq!(evaluation.project_id.as_deref(), Some("pr1"));
    assert_eq!(evaluation.is_favorite, Some(false));
    assert_eq!(evaluation.extra.get("metadata"), Some(&json!({"k": "v"})));
    assert_eq!(
        stub.requests()[8].path,
        "/v1/observability/evaluations_v2/eval"
    );

    // PIN (plan seq 94889, Option A): transport difference vs client-python.
    // Upstream sends page_size/page as QUERY params (FieldMetadata(query=...))
    // with the filter input as the JSON body; this SDK sends them INSIDE the
    // JSON body and leaves the query string empty. The assertions below pin
    // the current Rust behavior so a live check can settle which is correct;
    // do not change this without a ruling.
    // 10. search_runs
    let search = RunSearchRequest {
        page_size: Some(10),
        page: Some(1),
        evaluation_run_filter_input: Nullable::Value(json!({"run_ids": ["r1"]})),
        extra: Map::from_iter([("custom".to_owned(), json!(1))]),
    };
    let runs = evals.search_runs("eval", &search, &opts).await.unwrap();
    let page = runs.runs.unwrap();
    assert_eq!(page.results[0].id.as_deref(), Some("r1"));
    assert_eq!(page.results[0].extra.get("status"), Some(&json!("done")));
    assert_eq!(stub.requests()[9].method, "POST");
    assert_eq!(
        stub.requests()[9].path,
        "/v1/observability/evaluations_v2/eval/runs/search"
    );
    let body = stub.requests()[9].body.clone().unwrap();
    assert_eq!(body["page_size"], json!(10));
    assert_eq!(body["page"], json!(1));
    assert_eq!(
        body["evaluation_run_filter_input"],
        json!({"run_ids": ["r1"]})
    );
    assert_eq!(body["custom"], json!(1));

    // 11. compare_runs
    let compare = CompareRunsRequest {
        baseline_run_id: "r1".to_owned(),
        candidate_run_ids: vec!["r2".to_owned()],
        extra: Map::new(),
    };
    let comparison = evals.compare_runs("eval", &compare, &opts).await.unwrap();
    assert_eq!(
        comparison.baseline,
        Some(json!({"run_id": "r1", "score": 0.9}))
    );
    assert_eq!(comparison.candidates.len(), 1);
    assert_eq!(comparison.extra.get("weird"), Some(&json!(3)));
    assert_eq!(
        stub.requests()[10].path,
        "/v1/observability/evaluations_v2/eval/runs/compare"
    );
    let body = stub.requests()[10].body.clone().unwrap();
    assert_eq!(body["baseline_run_id"], json!("r1"));
    assert_eq!(body["candidate_run_ids"], json!(["r2"]));

    // 12. search_all_runs
    let all = evals
        .search_all_runs(
            &RunSearchRequest {
                evaluation_run_filter_input: Nullable::Null,
                ..RunSearchRequest::default()
            },
            &opts,
        )
        .await
        .unwrap();
    let page = all.runs.unwrap();
    assert_eq!(page.count, Some(2));
    assert_eq!(page.next, Nullable::Value("n3".to_owned()));
    assert_eq!(
        stub.requests()[11].path,
        "/v1/observability/evaluation-runs_v2/search"
    );
    let body = stub.requests()[11].body.clone().unwrap();
    assert_eq!(body["evaluation_run_filter_input"], Value::Null);
    assert!(body.get("page_size").is_none());

    // 13. get_run
    let run = evals.get_run("r1", &opts).await.unwrap();
    assert_eq!(run.id.as_deref(), Some("r1"));
    assert_eq!(run.evaluation_id.as_deref(), Some("e1"));
    assert_eq!(run.extra.get("status"), Some(&json!("done")));
    assert_eq!(
        stub.requests()[12].path,
        "/v1/observability/evaluation-runs_v2/r1"
    );

    // 14. get_run_statistics
    let stats = evals.get_run_statistics("r1", &opts).await.unwrap();
    assert_eq!(stats.run_id.as_deref(), Some("r1"));
    assert_eq!(stats.statistics.get("judge"), Some(&json!({"mean": 0.9})));
    assert_eq!(
        stats.goal_results,
        Nullable::Value(Map::from_iter([("g1".to_owned(), json!(true))]))
    );
    assert_eq!(stats.passed, Nullable::Value(true));
    assert_eq!(stats.extra.get("weird"), Some(&json!(4)));
    assert_eq!(
        stub.requests()[13].path,
        "/v1/observability/evaluation-runs_v2/r1/statistics"
    );

    // 15. compute_run_statistics
    let computed = evals
        .compute_run_statistics(
            "r1",
            &ComputeStatisticsRequest {
                evaluation_run_record_filter_input: Nullable::Value(json!({"score_filters": {}})),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(computed.passed, Nullable::Null);
    assert_eq!(
        stub.requests()[14].path,
        "/v1/observability/evaluation-runs_v2/r1/statistics/compute"
    );
    let body = stub.requests()[14].body.clone().unwrap();
    assert_eq!(
        body["evaluation_run_record_filter_input"],
        json!({"score_filters": {}})
    );

    // 16. get_run_record
    let record = evals.get_run_record("r1", "rec 1", &opts).await.unwrap();
    assert_eq!(record.id.as_deref(), Some("rec1"));
    assert_eq!(record.input, Nullable::Value(json!({"q": "hi"})));
    assert_eq!(record.dataset_record_id, Nullable::Value("dr1".to_owned()));
    assert_eq!(record.extra.get("output_record"), Some(&json!({"a": "yo"})));
    assert_eq!(
        stub.requests()[15].path,
        "/v1/observability/evaluation-runs_v2/r1/records/rec%201"
    );

    // 17. search_run_records
    let records = evals
        .search_run_records(
            "r1",
            &RecordSearchRequest {
                page_size: Some(5),
                page: None,
                evaluation_run_record_filter_input: Nullable::Absent,
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = records.records.unwrap();
    assert_eq!(page.results[0].id.as_deref(), Some("rec1"));
    assert_eq!(page.results[0].dataset_record_id, Nullable::Null);
    assert_eq!(
        stub.requests()[16].path,
        "/v1/observability/evaluation-runs_v2/r1/records/search"
    );
    let body = stub.requests()[16].body.clone().unwrap();
    assert_eq!(body["page_size"], json!(5));
    assert!(body.get("evaluation_run_record_filter_input").is_none());
}

#[tokio::test]
#[allow(
    deprecated,
    reason = "exercises compare_runs, deprecated but kept for backward compat (plan seq 90260)"
)]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let evals = client.evaluations();
    let opts = RequestOptions::default();
    for bad in ["", ".", ".."] {
        for err in [
            evals.get_pipeline(bad, &opts).await.unwrap_err(),
            evals
                .update_pipeline(bad, &UpdatePipelineRequest::default(), &opts)
                .await
                .unwrap_err(),
            evals.delete_pipeline(bad, &opts).await.unwrap_err(),
            evals.get_project(bad, &opts).await.unwrap_err(),
            evals
                .list_evaluations(bad, &ListEvaluationsQuery::default(), &opts)
                .await
                .unwrap_err(),
            evals.get_evaluation(bad, &opts).await.unwrap_err(),
            evals
                .search_runs(bad, &RunSearchRequest::default(), &opts)
                .await
                .unwrap_err(),
            evals
                .compare_runs(bad, &CompareRunsRequest::default(), &opts)
                .await
                .unwrap_err(),
            evals.get_run(bad, &opts).await.unwrap_err(),
            evals.get_run_statistics(bad, &opts).await.unwrap_err(),
            evals
                .compute_run_statistics(bad, &ComputeStatisticsRequest::default(), &opts)
                .await
                .unwrap_err(),
            evals.get_run_record(bad, "rec", &opts).await.unwrap_err(),
            evals.get_run_record("r1", bad, &opts).await.unwrap_err(),
            evals
                .search_run_records(bad, &RecordSearchRequest::default(), &opts)
                .await
                .unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    Error::InvalidConfig {
                        field: "pipeline_id"
                            | "project_slug"
                            | "evaluation_slug"
                            | "run_id"
                            | "record_id"
                    }
                ),
                "{err:?}"
            );
        }
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
#[allow(
    deprecated,
    reason = "exercises compare_runs, deprecated but kept for backward compat (plan seq 90260)"
)]
async fn extra_keys_naming_typed_fields_are_rejected() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let evals = client.evaluations();
    let opts = RequestOptions::default();

    let req = CreatePipelineRequest {
        extra: Map::from_iter([("name".to_owned(), json!("x"))]),
        ..CreatePipelineRequest::default()
    };
    let err = evals.create_pipeline(&req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = UpdatePipelineRequest {
        extra: Map::from_iter([("enabled".to_owned(), json!(true))]),
        ..UpdatePipelineRequest::default()
    };
    let err = evals.update_pipeline("p1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = RunSearchRequest {
        extra: Map::from_iter([("page_size".to_owned(), json!(1))]),
        ..RunSearchRequest::default()
    };
    let err = evals.search_all_runs(&req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = CompareRunsRequest {
        extra: Map::from_iter([("baseline_run_id".to_owned(), json!("r"))]),
        ..CompareRunsRequest::default()
    };
    let err = evals.compare_runs("e1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = RecordSearchRequest {
        extra: Map::from_iter([("evaluation_run_record_filter_input".to_owned(), json!({}))]),
        ..RecordSearchRequest::default()
    };
    let err = evals
        .search_run_records("r1", &req, &opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = ComputeStatisticsRequest {
        extra: Map::from_iter([("evaluation_run_record_filter_input".to_owned(), json!({}))]),
        ..ComputeStatisticsRequest::default()
    };
    let err = evals
        .compute_run_statistics("r1", &req, &opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn responses_round_trip_through_extra() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"id": "p1", "name": "pipe", "future_field": {"nested": [1, 2]}}),
        ),
        Reply::json(
            200,
            json!({"run_id": "r1", "statistics": {"j": {"mean": 1.0}}, "future": "x"}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let evals = client.evaluations();
    let opts = RequestOptions::default();

    let pipeline = evals.get_pipeline("p1", &opts).await.unwrap();
    let wire = serde_json::to_value(&pipeline).unwrap();
    assert_eq!(wire["future_field"], json!({"nested": [1, 2]}));
    assert_eq!(wire["id"], json!("p1"));

    let stats = evals.get_run_statistics("r1", &opts).await.unwrap();
    let wire = serde_json::to_value(&stats).unwrap();
    assert_eq!(wire["future"], json!("x"));
    assert_eq!(wire["statistics"]["j"]["mean"], json!(1.0));
}

#[tokio::test]
async fn search_with_variants_send_the_additive_page_query_params() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let client = client(&stub.base_url());
    let evals = client.evaluations();
    let opts = RequestOptions::default();

    let query = PageQuery {
        page_size: Some(25),
        page: Some(2),
    };
    evals
        .search_runs_with("slug", &RunSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    // The plain methods still send no query string (backward compatible).
    evals
        .search_runs("slug", &RunSearchRequest::default(), &opts)
        .await
        .unwrap();
    evals
        .search_all_runs_with(&RunSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    evals
        .search_all_runs(&RunSearchRequest::default(), &opts)
        .await
        .unwrap();
    evals
        .search_run_records_with("run1", &RecordSearchRequest::default(), &query, &opts)
        .await
        .unwrap();
    evals
        .search_run_records("run1", &RecordSearchRequest::default(), &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let runs_path = &reqs[0].path;
    assert!(runs_path.starts_with("/v1/observability/evaluations_v2/slug/runs/search?"));
    for pair in ["page_size=25", "page=2"] {
        assert!(runs_path.contains(pair), "missing {pair} in {runs_path}");
    }
    assert_eq!(
        reqs[1].path,
        "/v1/observability/evaluations_v2/slug/runs/search"
    );
    let all_path = &reqs[2].path;
    assert!(all_path.starts_with("/v1/observability/evaluation-runs_v2/search?"));
    for pair in ["page_size=25", "page=2"] {
        assert!(all_path.contains(pair), "missing {pair} in {all_path}");
    }
    assert_eq!(reqs[3].path, "/v1/observability/evaluation-runs_v2/search");
    let records_path = &reqs[4].path;
    assert!(records_path.starts_with("/v1/observability/evaluation-runs_v2/run1/records/search?"));
    for pair in ["page_size=25", "page=2"] {
        assert!(
            records_path.contains(pair),
            "missing {pair} in {records_path}"
        );
    }
    assert_eq!(
        reqs[5].path,
        "/v1/observability/evaluation-runs_v2/run1/records/search"
    );
}
