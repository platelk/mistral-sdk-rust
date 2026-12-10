//! Acceptance tests for the workflows deployments endpoints
//! (`/v1/workflows/deployments/*`) against a stub server.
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

use futures_util::StreamExt;
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::Workflows;
use mistral_workflows::control_plane::WorkflowOrder;
use mistral_workflows::deployments::{
    CreateDeploymentArchiveRequest, CreateDeploymentRequest, DeploymentLogStreamData,
    DeploymentLogType, DeploymentOrderBy, GetDeployment, GetDeploymentLogs, ListDeploymentWorkers,
    ListDeployments, LocationType, StreamDeploymentLogs, UnhardenDeployment,
    UpdateDeploymentRequest, WorkerStatus,
};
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

fn workflows(base: &str) -> Workflows {
    Workflows::new(client(base))
}

#[tokio::test]
async fn list_deployments_sends_the_full_query_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "deployments": [
                {"id": "d1", "name": "dep", "is_active": true, "is_hardened": false, "worker_count": 2, "locations": ["k8s", "weird"], "weird": 1}
            ],
            "next_cursor": "c2",
            "workspace_id": "ws1",
        }),
    )])
    .await;
    let query = ListDeployments {
        active_only: Some(true),
        is_hardened: Nullable::Value(false),
        workflow_name: Nullable::Value("wf".to_owned()),
        created_by: Nullable::Value("u1".to_owned()),
        owner: Nullable::Value("u2".to_owned()),
        location_types: Nullable::Value(vec![LocationType::K8s, LocationType::Managed]),
        search: Nullable::Value("de".to_owned()),
        order_by: Nullable::Value(DeploymentOrderBy::CreatedAt),
        order: Some(WorkflowOrder::Desc),
        limit: Some(10),
        cursor: Nullable::Value("c1".to_owned()),
        workspace_id: Nullable::Value("ws1".to_owned()),
        repository_url: Nullable::Value("https://git/x".to_owned()),
        dockerfile_path: Nullable::Value("Dockerfile".to_owned()),
    };
    let page = workflows(&stub.base_url())
        .list_deployments(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.deployments.len(), 1);
    assert_eq!(page.deployments[0].name.as_deref(), Some("dep"));
    assert_eq!(
        page.deployments[0].locations,
        Some(vec![
            LocationType::K8s,
            LocationType::Unknown("weird".to_owned())
        ])
    );
    assert_eq!(page.deployments[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(page.next_cursor, Nullable::Value("c2".to_owned()));
    assert_eq!(page.workspace_id.as_deref(), Some("ws1"));

    let path = &stub.requests()[0].path;
    assert!(path.starts_with("/v1/workflows/deployments?"), "{path}");
    for pair in [
        "active_only=true",
        "is_hardened=false",
        "workflow_name=wf",
        "created_by=u1",
        "owner=u2",
        "location_types=k8s",
        "location_types=managed",
        "search=de",
        "order_by=created_at",
        "order=desc",
        "limit=10",
        "cursor=c1",
        "workspace_id=ws1",
        "repository_url=https%3A%2F%2Fgit%2Fx",
        "dockerfile_path=Dockerfile",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }
}

#[tokio::test]
async fn create_update_delete_get_stop_start_restart_decode() {
    let stub = StubServer::start(vec![
        Reply::json(202, json!({"service_id": "s1", "name": "dep", "status": {"phase": "RUNNING"}, "stopped": false})),
        Reply::json(202, json!({"service_id": "s1", "name": "dep", "rollout_status": "rolling"})),
        Reply::json(202, json!({"service_id": "s1", "name": "dep", "stopped": true})),
        Reply::json(200, json!({"id": "d1", "name": "dep", "is_active": true, "workers": [{"name": "w1", "is_active": true}], "worker_count": 1, "future": 2})),
        Reply::json(202, json!({"service_id": "s1", "name": "dep"})),
        Reply::json(202, json!({"service_id": "s1", "name": "dep"})),
        Reply::json(202, json!({"service_id": "s1", "name": "dep"})),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    let created = wf
        .create_deployment(
            &CreateDeploymentRequest {
                name: "dep".to_owned(),
                spec: json!({"image": "img"}),
                resources: Nullable::Value(json!({"cpu": 1})),
                hardened: Some(true),
                extra: Map::from_iter([("custom".to_owned(), json!(1))]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(created.service_id.as_deref(), Some("s1"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/workflows/deployments");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(
        body,
        json!({"name": "dep", "spec": {"image": "img"}, "resources": {"cpu": 1}, "hardened": true, "custom": 1})
    );

    let updated = wf
        .update_deployment(
            "my dep",
            &UpdateDeploymentRequest {
                spec: Nullable::Value(json!({"image": "img2"})),
                resources: Nullable::Null,
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(
        updated.rollout_status,
        Nullable::Value("rolling".to_owned())
    );
    assert_eq!(stub.requests()[1].method, "PATCH");
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/deployments/my%20dep"
    );
    assert_eq!(
        stub.requests()[1].body.clone().unwrap(),
        json!({"spec": {"image": "img2"}, "resources": null})
    );

    let deleted = wf.delete_deployment("dep", &opts).await.unwrap();
    assert_eq!(deleted.stopped, Some(true));
    assert_eq!(stub.requests()[2].method, "DELETE");
    assert_eq!(stub.requests()[2].path, "/v1/workflows/deployments/dep");

    let detail = wf
        .get_deployment(
            "dep",
            &GetDeployment {
                workflow_name: Nullable::Value("wf".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(detail.workers.len(), 1);
    assert_eq!(detail.workers[0].name.as_deref(), Some("w1"));
    assert_eq!(detail.extra.get("future"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[3].path,
        "/v1/workflows/deployments/dep?workflow_name=wf"
    );

    wf.stop_deployment("dep", &opts).await.unwrap();
    wf.start_deployment("dep", &opts).await.unwrap();
    wf.restart_deployment("dep", &opts).await.unwrap();
    assert_eq!(
        stub.requests()[4].path,
        "/v1/workflows/deployments/dep/stop"
    );
    assert_eq!(
        stub.requests()[5].path,
        "/v1/workflows/deployments/dep/start"
    );
    assert_eq!(
        stub.requests()[6].path,
        "/v1/workflows/deployments/dep/restart"
    );
    for i in 4..7 {
        assert_eq!(stub.requests()[i].method, "POST");
    }
}

#[tokio::test]
async fn unharden_workers_archive_decode() {
    let stub = StubServer::start(vec![
        Reply::bytes(204, vec![]),
        Reply::json(200, json!({"workers": [{"name": "w1", "is_active": true}], "next_cursor": "c2"})),
        Reply::json(200, json!({"archive_id": "a1", "download_url": "https://dl/a1"})),
        Reply::json(201, json!({"archive_id": "a2", "upload_url": "https://up/a2", "upload_headers": {"x": "y"}})),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    wf.unharden_deployment(
        "dep 1",
        &UnhardenDeployment {
            workspace_id: Nullable::Value("ws1".to_owned()),
        },
        &opts,
    )
    .await
    .unwrap();
    assert_eq!(stub.requests()[0].method, "POST");
    assert_eq!(
        stub.requests()[0].path,
        "/v1/workflows/deployments/dep%201/unharden?workspace_id=ws1"
    );

    let workers = wf
        .list_deployment_workers(
            "dep",
            &ListDeploymentWorkers {
                worker_status: Nullable::Value(WorkerStatus::Active),
                limit: Some(5),
                cursor: Nullable::Value("c1".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(workers.workers.len(), 1);
    assert_eq!(workers.next_cursor, Nullable::Value("c2".to_owned()));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/workflows/deployments/dep/workers?worker_status=active&limit=5&cursor=c1"
    );

    let archive = wf.get_deployment_archive("dep", &opts).await.unwrap();
    assert_eq!(archive.archive_id.as_deref(), Some("a1"));
    assert_eq!(
        archive.download_url,
        Nullable::Value("https://dl/a1".to_owned())
    );
    assert_eq!(
        stub.requests()[2].path,
        "/v1/workflows/deployments/dep/archive"
    );

    let upload = wf
        .create_deployment_archive(
            &CreateDeploymentArchiveRequest {
                size: 1024,
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(upload.upload_url.as_deref(), Some("https://up/a2"));
    assert_eq!(upload.upload_headers.as_ref().unwrap()["x"], "y");
    assert_eq!(stub.requests()[3].method, "POST");
    assert_eq!(
        stub.requests()[3].body.clone().unwrap(),
        json!({"size": 1024})
    );
    assert_eq!(
        stub.requests()[3].path,
        "/v1/workflows/deployments/archives"
    );
}

#[tokio::test]
async fn get_deployment_logs_sends_the_full_query_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "results": [
                {"timestamp": "2026-01-01T00:00:00Z", "trace_id": "t1", "span_id": "s1", "severity_text": "INFO", "body": "hello", "log_attributes": {"k": "v"}}
            ],
            "next_cursor": null,
        }),
    )])
    .await;
    let query = GetDeploymentLogs {
        log_type: Some(DeploymentLogType::Runtime),
        worker_name: Nullable::Value("w1".to_owned()),
        workflow_name: Nullable::Value("wf".to_owned()),
        after: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        before: Nullable::Value("2026-02-01T00:00:00Z".to_owned()),
        order: Some(mistral_workflows::executions::LogOrder::Asc),
        cursor: Nullable::Value("c1".to_owned()),
        limit: Some(50),
    };
    let page = workflows(&stub.base_url())
        .get_deployment_logs("dep", &query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.results[0].body.as_deref(), Some("hello"));
    assert_eq!(page.next_cursor, Nullable::Null);
    assert_eq!(
        stub.requests()[0].path,
        "/v1/workflows/deployments/dep/logs?log_type=runtime&worker_name=w1&workflow_name=wf&after=2026-01-01T00%3A00%3A00Z&before=2026-02-01T00%3A00%3A00Z&order=asc&cursor=c1&limit=50"
    );
}

#[tokio::test]
async fn stream_deployment_logs_decodes_sse_frames_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        b"event: log\ndata: {\"event\":\"log\",\"id\":\"9\",\"data\":{\"timestamp\":\"2026-01-01T00:00:00Z\",\"trace_id\":\"t1\",\"span_id\":\"s1\",\"severity_text\":\"INFO\",\"body\":\"hi\",\"log_attributes\":{\"k\":\"v\"}}}\n\n".to_vec(),
        b"data: {\"event\":\"error\",\"data\":{\"error\":\"boom\",\"reason\":\"closed\"}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let query = StreamDeploymentLogs {
        worker_name: Nullable::Value("w1".to_owned()),
        workflow_name: Nullable::Absent,
        after: Nullable::Value("2026-01-01T00:00:00Z".to_owned()),
        last_event_id: Nullable::Value("8".to_owned()),
    };
    let mut stream = workflows(&stub.base_url())
        .stream_deployment_logs("dep", &query, &StreamOptions::default())
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("log"));
    match &first.data {
        DeploymentLogStreamData::Log(record) => assert_eq!(record.body.as_deref(), Some("hi")),
        other => panic!("expected Log, got {other:?}"),
    }
    let second = stream.next().await.unwrap().unwrap();
    match &second.data {
        DeploymentLogStreamData::Error(err) => assert_eq!(err.error.as_deref(), Some("boom")),
        other => panic!("expected Error, got {other:?}"),
    }
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(
        reqs[0].path,
        "/v1/workflows/deployments/dep/logs/stream?worker_name=w1&after=2026-01-01T00%3A00%3A00Z&last_event_id=8"
    );
}

#[tokio::test]
async fn invalid_names_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf
            .get_deployment(bad, &GetDeployment::default(), &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "name" }),
            "{err:?}"
        );
        let err = wf
            .unharden_deployment(
                bad,
                &UnhardenDeployment::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "deployment_id"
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
    let wf = workflows(&stub.base_url());
    let err = wf
        .create_deployment(
            &CreateDeploymentRequest {
                name: "dep".to_owned(),
                spec: json!({}),
                resources: Nullable::Absent,
                hardened: None,
                extra: Map::from_iter([("spec".to_owned(), json!({}))]),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn deployment_list_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"deployments": [{"id": "d1", "name": "dep", "is_active": true, "weird": [1]}], "next_cursor": "c2", "workspace_id": "ws1"}),
    )])
    .await;
    let page = workflows(&stub.base_url())
        .list_deployments(&ListDeployments::default(), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: mistral_workflows::deployments::DeploymentListResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["deployments"][0]["weird"], json!([1]));
    let _: Value = encoded;
}
