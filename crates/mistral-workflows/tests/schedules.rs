//! Acceptance tests for the workflows schedules endpoints
//! (`/v1/workflows/schedules*`) against a stub server.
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
use mistral_workflows::Workflows;
use mistral_workflows::schedules::{
    ListSchedules, PartialScheduleDefinition, ScheduleDefinition, ScheduleStatus,
    WorkflowSchedulePauseRequest, WorkflowScheduleRequest, WorkflowScheduleTriggerRequest,
    WorkflowScheduleUpdateRequest,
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

fn schedule_def() -> ScheduleDefinition {
    ScheduleDefinition {
        extra: Map::from_iter([
            ("cron_expressions".to_owned(), json!(["0 9 * * MON-FRI"])),
            ("timezone".to_owned(), json!("Europe/Paris")),
        ]),
    }
}

#[tokio::test]
async fn list_schedules_sends_query_and_decodes() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "schedules": [
                {"schedule_id": "s1", "workflow_name": "wf", "paused": false, "status": "active", "input": {"a": 1}, "future": 2}
            ],
            "next_page_token": "tok",
        }),
    )])
    .await;
    let query = ListSchedules {
        workflow_name: Nullable::Value("wf".to_owned()),
        user_id: Nullable::Value("current".to_owned()),
        status: Nullable::Value(ScheduleStatus::Paused),
        search: Nullable::Value("wf".to_owned()),
        page_size: Some(10),
        next_page_token: Nullable::Value("t0".to_owned()),
    };
    let page = workflows(&stub.base_url())
        .list_schedules(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.schedules.len(), 1);
    assert_eq!(page.schedules[0].schedule_id.as_deref(), Some("s1"));
    assert_eq!(
        page.schedules[0].status,
        Nullable::Value(ScheduleStatus::Active)
    );
    assert_eq!(page.schedules[0].extra.get("future"), Some(&json!(2)));
    assert_eq!(page.next_page_token, Nullable::Value("tok".to_owned()));

    let path = &stub.requests()[0].path;
    assert_eq!(
        path,
        "/v1/workflows/schedules?workflow_name=wf&user_id=current&status=paused&search=wf&page_size=10&next_page_token=t0"
    );
}

#[tokio::test]
async fn create_get_update_delete_round_trip() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"schedule_id": "s1", "extra": 1})),
        Reply::json(
            200,
            json!({"schedule_id": "s1", "workflow_name": "wf", "paused": true, "status": "paused"}),
        ),
        Reply::json(200, json!({"schedule_id": "s1"})),
        Reply::bytes(204, vec![]),
    ])
    .await;
    let wf = workflows(&stub.base_url());

    let mut req = WorkflowScheduleRequest::new(schedule_def());
    req.workflow_identifier = Nullable::Value("wf".to_owned());
    req.schedule_id = Nullable::Value("s1".to_owned());
    req.deployment_name = Nullable::Value("dep".to_owned());
    req.extra.insert("custom".to_owned(), json!(9));
    let created = wf
        .create_schedule(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(created.schedule_id.as_deref(), Some("s1"));
    assert_eq!(created.extra.get("extra"), Some(&json!(1)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/workflows/schedules");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(
        body["schedule"]["cron_expressions"],
        json!(["0 9 * * MON-FRI"])
    );
    assert_eq!(body["workflow_identifier"], json!("wf"));
    assert_eq!(body["schedule_id"], json!("s1"));
    assert_eq!(body["deployment_name"], json!("dep"));
    assert_eq!(body["custom"], json!(9));

    let got = wf
        .get_schedule("s 1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(got.paused, Some(true));
    assert_eq!(got.status, Nullable::Value(ScheduleStatus::Paused));
    assert_eq!(stub.requests()[1].path, "/v1/workflows/schedules/s%201");

    let mut update = WorkflowScheduleUpdateRequest::new(PartialScheduleDefinition {
        extra: Map::from_iter([("paused".to_owned(), json!(true))]),
    });
    update.extra.insert("x".to_owned(), json!(1));
    let updated = wf
        .update_schedule("s1", &update, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(updated.schedule_id.as_deref(), Some("s1"));
    let reqs = stub.requests();
    assert_eq!(reqs[2].method, "PATCH");
    assert_eq!(reqs[2].path, "/v1/workflows/schedules/s1");
    assert_eq!(
        reqs[2].body.clone().unwrap()["schedule"]["paused"],
        json!(true)
    );

    wf.delete_schedule("s1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v1/workflows/schedules/s1");
}

#[tokio::test]
async fn pause_resume_trigger_post_and_accept_204() {
    let stub = StubServer::start(vec![
        Reply::bytes(204, vec![]),
        Reply::bytes(204, vec![]),
        Reply::bytes(204, vec![]),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let pause = WorkflowSchedulePauseRequest {
        note: Nullable::Value("maintenance".to_owned()),
        ..Default::default()
    };
    wf.pause_schedule("s1", &pause, &RequestOptions::default())
        .await
        .unwrap();
    wf.resume_schedule(
        "s1",
        &WorkflowSchedulePauseRequest::default(),
        &RequestOptions::default(),
    )
    .await
    .unwrap();
    let trigger = WorkflowScheduleTriggerRequest {
        overlap: Nullable::Value(2),
        ..Default::default()
    };
    wf.trigger_schedule("s1", &trigger, &RequestOptions::default())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/workflows/schedules/s1/pause");
    assert_eq!(reqs[0].body.clone().unwrap()["note"], json!("maintenance"));
    assert_eq!(reqs[1].path, "/v1/workflows/schedules/s1/resume");
    assert!(reqs[1].body.clone().unwrap().get("note").is_none());
    assert_eq!(reqs[2].path, "/v1/workflows/schedules/s1/trigger");
    assert_eq!(reqs[2].body.clone().unwrap()["overlap"], json!(2));
}

#[tokio::test]
async fn invalid_ids_and_extra_keys_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf
            .get_schedule(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "schedule_id"
                }
            ),
            "{err:?}"
        );
    }
    let mut req = WorkflowScheduleRequest::new(schedule_def());
    req.extra.insert("schedule".to_owned(), json!({}));
    let err = wf
        .create_schedule(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let mut pause = WorkflowSchedulePauseRequest::default();
    pause.extra.insert("note".to_owned(), json!("x"));
    let err = wf
        .pause_schedule("s1", &pause, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn schedule_list_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"schedules": [{"schedule_id": "s1", "weird": {"k": [1, 2]}}], "next_page_token": null}),
    )])
    .await;
    let page = workflows(&stub.base_url())
        .list_schedules(&ListSchedules::default(), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: mistral_workflows::schedules::WorkflowScheduleListResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["schedules"][0]["weird"], json!({"k": [1, 2]}));
    let _: Value = encoded;
}
