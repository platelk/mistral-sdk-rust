//! Acceptance tests for the workflows control plane (`/v1/workflows*`,
//! mirroring `mistralai/client/workflows.py`) against a stub server.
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

use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::control_plane::{
    DeploymentStatus, ExecuteWorkflowResponse, GetRegistration, ListRegistrations, ListWorkflows,
    WorkflowBulkArchiveRequest, WorkflowBulkUnarchiveRequest, WorkflowExecutionRequest,
    WorkflowExecutionStatus, WorkflowOrder, WorkflowSortBy, WorkflowTagsAddRequest,
    WorkflowUpdateRequest, Workflows,
};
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

fn workflows(base: &str) -> Workflows {
    Workflows::new(client(base))
}

fn workflow_json(id: &str) -> Value {
    json!({
        "id": id,
        "name": format!("wf-{id}"),
        "display_name": "My Workflow",
        "type": "code",
        "customer_id": "cust-1",
        "workspace_id": "ws-1",
        "description": "a workflow",
        "shared_namespace": null,
        "available_in_chat_assistant": true,
        "is_technical": false,
        "archived": false,
        "tags": ["a", "b"],
        "future_field": {"x": 1},
    })
}

#[tokio::test]
async fn list_sends_the_full_query_and_decodes_the_page() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "workflows": [
                {"id": "w1", "name": "wf-1", "display_name": "One", "archived": false, "tags": ["a"], "extra_key": 5}
            ],
            "next_cursor": "cursor-2",
            "future": true,
        }),
    )])
    .await;
    let mut query = ListWorkflows {
        status: Some(vec![
            WorkflowExecutionStatus::Running,
            WorkflowExecutionStatus::Completed,
        ]),
        include_shared: Some(true),
        available_in_chat_assistant: Nullable::Value(true),
        deployment_name: Some(vec!["dep-1".to_owned(), "dep-2".to_owned()]),
        deployment_status: Nullable::Value(DeploymentStatus::Active),
        archived: Nullable::Value(false),
        tags: Some(vec!["t1".to_owned(), "t2".to_owned()]),
        exclude_tags: Some(vec!["x".to_owned()]),
        order: Some(WorkflowOrder::Desc),
        cursor: Nullable::Value("cursor-1".to_owned()),
        limit: Some(10),
        active_only: Some(true),
        search: Nullable::Value("hello".to_owned()),
        sort_by: Some(WorkflowSortBy::DisplayName),
    };
    let page = workflows(&stub.base_url())
        .list(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.workflows.len(), 1);
    assert_eq!(page.workflows[0].id.as_deref(), Some("w1"));
    assert_eq!(page.workflows[0].extra.get("extra_key"), Some(&json!(5)));
    assert_eq!(page.next_cursor, Nullable::Value("cursor-2".to_owned()));
    assert_eq!(page.extra.get("future"), Some(&json!(true)));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/workflows?"), "{path}");
    for pair in [
        "status=RUNNING",
        "status=COMPLETED",
        "include_shared=true",
        "available_in_chat_assistant=true",
        "deployment_name=dep-1",
        "deployment_name=dep-2",
        "deployment_status=active",
        "archived=false",
        "tags=t1",
        "tags=t2",
        "exclude_tags=x",
        "order=desc",
        "cursor=cursor-1",
        "limit=10",
        "active_only=true",
        "search=hello",
        "sort_by=display_name",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }

    // An empty query sends no query string at all.
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"workflows": [], "next_cursor": null}),
    )])
    .await;
    let page = workflows(&stub.base_url())
        .list(&ListWorkflows::default(), &RequestOptions::default())
        .await
        .unwrap();
    assert!(page.workflows.is_empty());
    assert_eq!(page.next_cursor, Nullable::Null);
    assert_eq!(stub.requests()[0].path, "/v1/workflows");
    query.limit = None;
}

#[tokio::test]
async fn list_registrations_sends_filters_and_decodes_both_lists() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "workflow_registrations": [
                {"id": "r1", "workflow_id": "w1", "definition": {"input_schema": {"type": "object"}}, "deployment_name": "dep", "active": true}
            ],
            "next_cursor": null,
            "workflow_versions": [
                {"id": "r1", "workflow_id": "w1", "definition": {"input_schema": {}}}
            ],
        }),
    )])
    .await;
    let query = ListRegistrations {
        workflow_id: Nullable::Value("w1".to_owned()),
        task_queue: Nullable::Value("tq".to_owned()),
        active_only: Some(true),
        include_shared: Some(false),
        workflow_name: Nullable::Value("wf-1".to_owned()),
        workflow_search: Nullable::Value("wf".to_owned()),
        archived: Nullable::Value(true),
        with_workflow: Some(true),
        available_in_chat_assistant: Nullable::Value(false),
        exclude_tags: Some(vec!["x".to_owned()]),
        limit: Some(5),
        cursor: Nullable::Value("c".to_owned()),
    };
    let page = workflows(&stub.base_url())
        .list_registrations(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.workflow_registrations.len(), 1);
    assert_eq!(page.workflow_registrations[0].id.as_deref(), Some("r1"));
    assert_eq!(
        page.workflow_registrations[0]
            .definition
            .as_ref()
            .unwrap()
            .input_schema
            .as_ref()
            .unwrap()["type"],
        json!("object")
    );
    assert_eq!(page.workflow_versions.len(), 1);

    let path = &stub.requests()[0].path;
    assert!(path.starts_with("/v1/workflows/registrations?"), "{path}");
    for pair in [
        "workflow_id=w1",
        "task_queue=tq",
        "active_only=true",
        "include_shared=false",
        "workflow_name=wf-1",
        "workflow_search=wf",
        "archived=true",
        "with_workflow=true",
        "available_in_chat_assistant=false",
        "exclude_tags=x",
        "limit=5",
        "cursor=c",
    ] {
        assert!(path.contains(pair), "missing {pair} in {path}");
    }
}

#[tokio::test]
async fn execute_posts_the_body_and_decodes_async_and_sync() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({
                "workflow_name": "wf-1",
                "execution_id": "exec-1",
                "root_execution_id": "exec-1",
                "status": "RUNNING",
                "start_time": "2026-01-01T00:00:00Z",
                "end_time": null,
                "result": null,
            }),
        ),
        Reply::json(
            200,
            json!({"workflow_name": "wf-1", "execution_id": "exec-2", "result": {"ok": true}}),
        ),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let mut req = WorkflowExecutionRequest::new();
    req.input = Nullable::Value(json!({"a": 1}));
    req.execution_id = Nullable::Value("exec-1".to_owned());
    req.wait_for_result = Some(false);
    req.deployment_name = Nullable::Value("dep".to_owned());
    req.extra.insert("plugin_key".to_owned(), json!(1));

    let resp = wf
        .execute("wf 1", &req, &RequestOptions::default())
        .await
        .unwrap();
    match resp {
        ExecuteWorkflowResponse::Async(exec) => {
            assert_eq!(exec.execution_id.as_deref(), Some("exec-1"));
            assert_eq!(
                exec.status,
                Nullable::Value(WorkflowExecutionStatus::Running)
            );
            assert_eq!(exec.start_time.as_deref(), Some("2026-01-01T00:00:00Z"));
        }
        other => panic!("expected Async, got {other:?}"),
    }

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/workflows/wf%201/execute");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["input"], json!({"a": 1}));
    assert_eq!(body["execution_id"], json!("exec-1"));
    assert_eq!(body["wait_for_result"], json!(false));
    assert_eq!(body["deployment_name"], json!("dep"));
    assert_eq!(body["plugin_key"], json!(1));

    let mut sync_req = WorkflowExecutionRequest::new();
    sync_req.wait_for_result = Some(true);
    sync_req.timeout_seconds = Nullable::Value(30.0);
    let resp = wf
        .execute("wf-1", &sync_req, &RequestOptions::default())
        .await
        .unwrap();
    match resp {
        ExecuteWorkflowResponse::Sync(sync) => {
            assert_eq!(sync.execution_id.as_deref(), Some("exec-2"));
            assert_eq!(sync.result, Some(json!({"ok": true})));
        }
        other => panic!("expected Sync, got {other:?}"),
    }
    let body = stub.requests()[1].body.clone().unwrap();
    assert_eq!(body["wait_for_result"], json!(true));
    assert_eq!(body["timeout_seconds"], json!(30.0));
}

#[tokio::test]
async fn execute_registration_posts_to_the_registration_path() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"workflow_name": "wf", "execution_id": "e", "root_execution_id": "e", "status": "COMPLETED", "start_time": "t"}),
    )])
    .await;
    let resp = workflows(&stub.base_url())
        .execute_registration(
            "reg/1",
            &WorkflowExecutionRequest::new(),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert!(matches!(resp, ExecuteWorkflowResponse::Async(_)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/workflows/registrations/reg%2F1/execute");
}

#[tokio::test]
async fn get_update_and_registration_get_round_trip() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"workflow": {"id": "w1", "name": "wf-w1", "display_name": "My Workflow", "type": "code", "customer_id": "cust-1", "workspace_id": "ws-1", "active": true, "archived": false, "future_field": {"x": 1}}, "future": 1})),
        Reply::json(200, json!({"workflow": workflow_json("w1")})),
        Reply::json(
            200,
            json!({
                "workflow_registration": {"id": "r1", "workflow_id": "w1", "active": true, "definition": {"input_schema": {}}},
                "workflow_version": {"id": "r1", "workflow_id": "w1", "active": true, "definition": {"input_schema": {}}},
            }),
        ),
    ])
    .await;
    let wf = workflows(&stub.base_url());

    let got = wf.get("w1", &RequestOptions::default()).await.unwrap();
    let workflow = got.workflow.unwrap();
    assert_eq!(workflow.id.as_deref(), Some("w1"));
    assert_eq!(workflow.active, Some(true));
    assert_eq!(workflow.workflow_type.as_ref().unwrap().as_str(), "code");
    assert_eq!(workflow.extra.get("future_field"), Some(&json!({"x": 1})));
    assert_eq!(got.extra.get("future"), Some(&json!(1)));
    assert_eq!(stub.requests()[0].path, "/v1/workflows/w1");

    let mut update = WorkflowUpdateRequest {
        display_name: Nullable::Value("New Name".to_owned()),
        tags: Nullable::Value(vec!["t".to_owned()]),
        ..Default::default()
    };
    update.extra.insert("custom".to_owned(), json!(2));
    let updated = wf
        .update("w1", &update, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(updated.workflow.unwrap().name.as_deref(), Some("wf-w1"));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "PUT");
    assert_eq!(reqs[1].path, "/v1/workflows/w1");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["display_name"], json!("New Name"));
    assert_eq!(body["tags"], json!(["t"]));
    assert_eq!(body["custom"], json!(2));
    assert!(body.get("description").is_none());

    let reg = wf
        .get_registration(
            "r1",
            &GetRegistration {
                with_workflow: Some(true),
                include_shared: Some(false),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(reg.workflow_registration.unwrap().active, Some(true));
    assert_eq!(reg.workflow_version.unwrap().id.as_deref(), Some("r1"));
    let path = &stub.requests()[2].path;
    assert_eq!(
        path,
        "/v1/workflows/registrations/r1?with_workflow=true&include_shared=false"
    );
}

#[tokio::test]
async fn bulk_archive_unarchive_and_single_archive_round_trip() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({
                "archived": [workflow_json("w1")],
                "errored": [{"workflow_id": "w2", "message": "not found", "workflow": null}],
            }),
        ),
        Reply::json(
            200,
            json!({"unarchived": [workflow_json("w1")], "errored": []}),
        ),
        Reply::json(200, json!({"workflow": workflow_json("w1")})),
        Reply::json(200, json!({"workflow": workflow_json("w1"), "extra": 9})),
    ])
    .await;
    let wf = workflows(&stub.base_url());

    let archived = wf
        .bulk_archive(
            &WorkflowBulkArchiveRequest::new(vec!["w1".to_owned(), "w2".to_owned()]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(archived.archived.len(), 1);
    let errored = archived.errored.unwrap();
    assert_eq!(errored[0].workflow_id.as_deref(), Some("w2"));
    assert_eq!(errored[0].message.as_deref(), Some("not found"));
    assert_eq!(errored[0].workflow, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PUT");
    assert_eq!(reqs[0].path, "/v1/workflows/archive");
    assert_eq!(
        reqs[0].body.clone().unwrap()["workflow_ids"],
        json!(["w1", "w2"])
    );

    let unarchived = wf
        .bulk_unarchive(
            &WorkflowBulkUnarchiveRequest::new(vec!["w1".to_owned()]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(unarchived.unarchived.len(), 1);
    assert_eq!(stub.requests()[1].method, "PUT");
    assert_eq!(stub.requests()[1].path, "/v1/workflows/unarchive");

    let archived_one = wf.archive("w1", &RequestOptions::default()).await.unwrap();
    assert_eq!(archived_one.workflow.unwrap().id.as_deref(), Some("w1"));
    assert_eq!(stub.requests()[2].method, "PUT");
    assert_eq!(stub.requests()[2].path, "/v1/workflows/w1/archive");

    let unarchived_one = wf
        .unarchive("w1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(unarchived_one.extra.get("extra"), Some(&json!(9)));
    assert_eq!(stub.requests()[3].method, "PUT");
    assert_eq!(stub.requests()[3].path, "/v1/workflows/w1/unarchive");
}

#[tokio::test]
async fn add_tags_posts_and_accepts_204() {
    let stub = StubServer::start(vec![Reply::bytes(204, vec![])]).await;
    workflows(&stub.base_url())
        .add_tags(
            "w1",
            &WorkflowTagsAddRequest::new(vec!["a".to_owned(), "b".to_owned()]),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/workflows/w1/tags");
    assert_eq!(reqs[0].body.clone().unwrap()["tags"], json!(["a", "b"]));
}

#[tokio::test]
async fn invalid_identifiers_and_extra_keys_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf.get(bad, &RequestOptions::default()).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "workflow_identifier"
                }
            ),
            "{err:?}"
        );
    }
    let mut req = WorkflowExecutionRequest::new();
    req.extra.insert("input".to_owned(), json!(1));
    let err = wf
        .execute("w1", &req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let mut update = WorkflowUpdateRequest::default();
    update.extra.insert("tags".to_owned(), json!([]));
    let err = wf
        .update("w1", &update, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let mut bulk = WorkflowBulkArchiveRequest::new(vec![]);
    bulk.extra.insert("workflow_ids".to_owned(), json!([]));
    let err = wf
        .bulk_archive(&bulk, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let mut tags = WorkflowTagsAddRequest::new(vec![]);
    tags.extra.insert("tags".to_owned(), json!([]));
    let err = wf
        .add_tags("w1", &tags, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn responses_round_trip_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"workflows": [{"id": "w1", "name": "n", "display_name": "d", "archived": false, "weird": [1, 2]}], "next_cursor": "c"}),
    )])
    .await;
    let page = workflows(&stub.base_url())
        .list(&ListWorkflows::default(), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: mistral_workflows::control_plane::WorkflowListResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["workflows"][0]["weird"], json!([1, 2]));
    assert_eq!(encoded["next_cursor"], json!("c"));
}
