//! Acceptance tests for the triggers endpoints (`/v1/triggers*`) against
//! a stub server.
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
use mistral_workflows::triggers::{CreateTrigger, ListTriggerEvents, ListTriggers, OwnerType};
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
async fn create_list_get_delete_events_decode() {
    let stub = StubServer::start(vec![
        Reply::json(201, json!({"id": "t1", "owner_type": "workspace", "handler": "workflow", "title": "T", "filters": null, "weird": 1})),
        Reply::json(200, json!([{"id": "t1", "title": "T"}, {"id": "t2", "owner_type": "user"}])),
        Reply::json(200, json!({"id": "t1", "event_source": {"id": "wh1"}, "action": {"type": "run"}})),
        Reply::bytes(204, vec![]),
        Reply::json(200, json!({"data": [{"event_id": "e1", "trigger_id": "t1", "status": "TRIGGERED", "received_at": "2026-01-01T00:00:00Z", "detail": null}], "extra": 2})),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    let created = wf
        .create_trigger(
            &CreateTrigger {
                event_source_id: "wh1".to_owned(),
                handler: "workflow".to_owned(),
                action: json!({"type": "run"}),
                filters: Nullable::Value("event_type == 'push'".to_owned()),
                owner_type: Some(OwnerType::Workspace),
                title: Some("T".to_owned()),
                extra: Map::from_iter([("custom".to_owned(), json!(true))]),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(created.id.as_deref(), Some("t1"));
    assert_eq!(created.owner_type, Some(OwnerType::Workspace));
    assert_eq!(created.extra.get("weird"), Some(&json!(1)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/triggers");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["event_source_id"], json!("wh1"));
    assert_eq!(body["handler"], json!("workflow"));
    assert_eq!(body["action"], json!({"type": "run"}));
    assert_eq!(body["filters"], json!("event_type == 'push'"));
    assert_eq!(body["owner_type"], json!("workspace"));
    assert_eq!(body["title"], json!("T"));
    assert_eq!(body["custom"], json!(true));

    let list = wf
        .list_triggers(
            &ListTriggers {
                handler: Nullable::Value("workflow".to_owned()),
                primitive_id: Nullable::Value("wf1".to_owned()),
                event_source_id: Nullable::Value("wh1".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].owner_type, Some(OwnerType::User));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/triggers?handler=workflow&primitive_id=wf1&event_source_id=wh1"
    );

    let got = wf.get_trigger("tr 1", &opts).await.unwrap();
    assert_eq!(got.id.as_deref(), Some("t1"));
    assert_eq!(got.event_source.unwrap()["id"], json!("wh1"));
    assert_eq!(stub.requests()[2].path, "/v1/triggers/tr%201");

    wf.delete_trigger("t1", &opts).await.unwrap();
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v1/triggers/t1");

    let events = wf
        .list_trigger_events("t1", &ListTriggerEvents { limit: Some(10) }, &opts)
        .await
        .unwrap();
    assert_eq!(events.data.len(), 1);
    assert_eq!(events.data[0].event_id.as_deref(), Some("e1"));
    assert_eq!(events.data[0].detail, Nullable::Null);
    assert_eq!(events.extra.get("extra"), Some(&json!(2)));
    assert_eq!(stub.requests()[4].path, "/v1/triggers/t1/events?limit=10");
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf
            .get_trigger(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "trigger_id"
                }
            ),
            "{err:?}"
        );
        let err = wf
            .list_trigger_events(
                bad,
                &ListTriggerEvents::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "trigger_id"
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
        .create_trigger(
            &CreateTrigger {
                event_source_id: "wh1".to_owned(),
                handler: "workflow".to_owned(),
                action: json!({}),
                filters: Nullable::Absent,
                owner_type: None,
                title: None,
                extra: Map::from_iter([("title".to_owned(), json!("dupe"))]),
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
async fn trigger_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "t1", "owner_type": "weird-owner", "filters": null, "weird": [1]}),
    )])
    .await;
    let trigger = workflows(&stub.base_url())
        .get_trigger("t1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&trigger).unwrap();
    let decoded: mistral_workflows::triggers::Trigger =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(trigger, decoded);
    assert_eq!(encoded["owner_type"], json!("weird-owner"));
    assert_eq!(encoded["filters"], Value::Null);
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}
