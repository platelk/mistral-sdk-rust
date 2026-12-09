//! Acceptance tests for datasets (`/v1/observability/datasets*`,
//! `/v1/observability/dataset-records*`) against a stub server.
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

use mistral_api::datasets::{
    BulkDeleteRecordsRequest, CreateDatasetRequest, CreateRecordRequest, CreateRecordsRequest,
    ImportFromDatasetRequest, ImportFromFileRequest, ImportFromSpansRequest, ListDatasetsQuery,
    ListRecordsQuery, ListTasksQuery, UpdateDatasetRequest, UpdatePayloadRequest,
    UpdatePropertiesRequest,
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
async fn all_nineteen_endpoints_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // 1. create
        Reply::json(201, json!({"id": "d1", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null, "name": "ds", "slug": "ds", "description": "d", "owner_id": "u1", "workspace_id": "w1", "metadata": {"k": "v"}, "weird": 1})),
        // 2. list
        Reply::json(200, json!({"datasets": {"count": 1, "results": [{"id": "d1", "name": "ds", "slug": "ds"}], "next": "n", "previous": null}})),
        // 3. fetch
        Reply::json(200, json!({"id": "d1", "name": "ds", "slug": "ds", "description": "d", "metadata": null})),
        // 4. delete (204 empty)
        Reply::bytes(204, vec![]),
        // 5. update
        Reply::json(200, json!({"id": "d1", "name": "ds2", "slug": "ds", "description": "d2"})),
        // 6. list_records
        Reply::json(200, json!({"records": {"count": 1, "results": [{"id": "r1", "dataset_id": "d1", "payload": {"q": "hi"}, "properties": {"split": "train"}, "source": "DIRECT_INPUT"}], "next": null, "previous": null}})),
        // 7. create_record
        Reply::json(201, json!({"id": "r2", "dataset_id": "d1", "payload": {"q": "yo"}, "properties": null, "source": "DIRECT_INPUT", "weird": 2})),
        // 8. create_records
        Reply::json(201, json!({"records": [{"id": "r3"}, {"id": "r4"}], "weird": 3})),
        // 9. import_from_file
        Reply::json(202, json!({"id": "t1", "dataset_id": "d1", "workspace_id": "w1", "creator_id": "u1", "status": "PENDING", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null})),
        // 10. import_from_spans
        Reply::json(202, json!({"id": "t2", "dataset_id": "d1", "status": "PENDING"})),
        // 11. import_from_dataset
        Reply::json(202, json!({"id": "t3", "dataset_id": "d1", "status": "PENDING"})),
        // 12. export_to_jsonl
        Reply::json(200, json!({"file_url": "https://example.com/ds.jsonl", "weird": 4})),
        // 13. fetch_task
        Reply::json(200, json!({"id": "t1", "dataset_id": "d1", "status": "DONE", "result": {"imported": 2}})),
        // 14. list_tasks
        Reply::json(200, json!({"tasks": {"count": 2, "results": [{"id": "t1", "status": "DONE"}, {"id": "t2", "status": "PENDING"}], "next": "n2", "previous": null}})),
        // 15. fetch_record
        Reply::json(200, json!({"id": "r1", "dataset_id": "d1", "payload": {"q": "hi"}, "properties": {"split": "train"}, "source": "DIRECT_INPUT", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "deleted_at": null})),
        // 16. delete_record (204)
        Reply::bytes(204, vec![]),
        // 17. bulk_delete_records (204)
        Reply::bytes(204, vec![]),
        // 18. update_payload (204)
        Reply::bytes(204, vec![]),
        // 19. update_properties (204)
        Reply::bytes(204, vec![]),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let ds = client.datasets();

    // 1. create
    let create = CreateDatasetRequest {
        name: "ds".to_owned(),
        description: "d".to_owned(),
        metadata: Some(Map::from_iter([("k".to_owned(), json!("v"))])),
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    };
    let dataset = ds.create(&create, &opts).await.unwrap();
    assert_eq!(dataset.id.as_deref(), Some("d1"));
    assert_eq!(dataset.slug.as_deref(), Some("ds"));
    assert_eq!(
        dataset.metadata,
        Nullable::Value(Map::from_iter([("k".to_owned(), json!("v"))]))
    );
    assert_eq!(dataset.extra.get("weird"), Some(&json!(1)));
    assert_eq!(stub.requests()[0].method, "POST");
    assert_eq!(stub.requests()[0].path, "/v1/observability/datasets");
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("ds"));
    assert_eq!(body["description"], json!("d"));
    assert_eq!(body["metadata"], json!({"k": "v"}));
    assert_eq!(body["custom"], json!(true));

    // 2. list
    let list = ds
        .list(
            &ListDatasetsQuery {
                page_size: Some(10),
                page: Some(2),
                q: Nullable::Value("ds".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = list.datasets.unwrap();
    assert_eq!(page.count, Some(1));
    assert_eq!(page.results[0].id.as_deref(), Some("d1"));
    assert_eq!(page.next, Nullable::Value("n".to_owned()));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/observability/datasets?q=ds&page_size=10&page=2"
    );

    // 3. fetch
    let got = ds.fetch("d 1", &opts).await.unwrap();
    assert_eq!(got.name.as_deref(), Some("ds"));
    assert_eq!(got.metadata, Nullable::Null);
    assert_eq!(stub.requests()[2].path, "/v1/observability/datasets/d%201");

    // 4. delete (204 -> Value::Null)
    let deleted = ds.delete("d1", &opts).await.unwrap();
    assert_eq!(deleted, Value::Null);
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v1/observability/datasets/d1");

    // 5. update (PATCH)
    let update = UpdateDatasetRequest {
        name: Nullable::Value("ds2".to_owned()),
        description: Nullable::Null,
        metadata: Nullable::Absent,
        extra: Map::new(),
    };
    let updated = ds.update("d1", &update, &opts).await.unwrap();
    assert_eq!(updated.name.as_deref(), Some("ds2"));
    assert_eq!(stub.requests()[4].method, "PATCH");
    assert_eq!(stub.requests()[4].path, "/v1/observability/datasets/d1");
    let body = stub.requests()[4].body.clone().unwrap();
    assert_eq!(body["name"], json!("ds2"));
    assert_eq!(body["description"], Value::Null);
    assert!(body.get("metadata").is_none());

    // 6. list_records
    let records = ds
        .list_records(
            "d1",
            &ListRecordsQuery {
                split: Nullable::Value("train".to_owned()),
                split_path: Some("properties.split".to_owned()),
                page_size: Some(50),
                page: Some(1),
            },
            &opts,
        )
        .await
        .unwrap();
    let page = records.records.unwrap();
    assert_eq!(page.results[0].id.as_deref(), Some("r1"));
    assert_eq!(page.results[0].payload, Nullable::Value(json!({"q": "hi"})));
    assert_eq!(page.results[0].source.as_deref(), Some("DIRECT_INPUT"));
    assert_eq!(
        stub.requests()[5].path,
        "/v1/observability/datasets/d1/records?split=train&split_path=properties.split&page_size=50&page=1"
    );

    // 7. create_record
    let record = ds
        .create_record(
            "d1",
            &CreateRecordRequest {
                payload: Map::from_iter([("q".to_owned(), json!("yo"))]),
                properties: None,
                source: Some("DIRECT_INPUT".to_owned()),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(record.id.as_deref(), Some("r2"));
    assert_eq!(record.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[6].path,
        "/v1/observability/datasets/d1/records"
    );
    let body = stub.requests()[6].body.clone().unwrap();
    assert_eq!(body["payload"], json!({"q": "yo"}));
    assert_eq!(body["source"], json!("DIRECT_INPUT"));
    assert!(body.get("properties").is_none());

    // 8. create_records (bulk)
    let created = ds
        .create_records(
            "d1",
            &CreateRecordsRequest {
                records: vec![
                    json!({"payload": {"q": "a"}}),
                    json!({"payload": {"q": "b"}}),
                ],
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(created.records.len(), 2);
    assert_eq!(created.records[0].id.as_deref(), Some("r3"));
    assert_eq!(created.extra.get("weird"), Some(&json!(3)));
    assert_eq!(
        stub.requests()[7].path,
        "/v1/observability/datasets/d1/records/bulk"
    );
    let body = stub.requests()[7].body.clone().unwrap();
    assert_eq!(body["records"].as_array().unwrap().len(), 2);

    // 9. import_from_file
    let task = ds
        .import_from_file(
            "d1",
            &ImportFromFileRequest {
                file_id: "f1".to_owned(),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(task.id.as_deref(), Some("t1"));
    assert_eq!(task.status.as_deref(), Some("PENDING"));
    assert_eq!(
        stub.requests()[8].path,
        "/v1/observability/datasets/d1/imports/from-file"
    );
    let body = stub.requests()[8].body.clone().unwrap();
    assert_eq!(body["file_id"], json!("f1"));

    // 10. import_from_spans
    let task = ds
        .import_from_spans(
            "d1",
            &ImportFromSpansRequest {
                span_references: vec![json!({"span_id": "s1"})],
                mapping_contract: Nullable::Value(json!({"input": "span.input"})),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(task.id.as_deref(), Some("t2"));
    assert_eq!(
        stub.requests()[9].path,
        "/v1/observability/datasets/d1/imports/from-spans"
    );
    let body = stub.requests()[9].body.clone().unwrap();
    assert_eq!(body["span_references"], json!([{"span_id": "s1"}]));
    assert_eq!(body["mapping_contract"], json!({"input": "span.input"}));

    // 11. import_from_dataset
    let task = ds
        .import_from_dataset(
            "d1",
            &ImportFromDatasetRequest {
                dataset_record_ids: vec!["r1".to_owned(), "r2".to_owned()],
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(task.id.as_deref(), Some("t3"));
    assert_eq!(
        stub.requests()[10].path,
        "/v1/observability/datasets/d1/imports/from-dataset"
    );
    let body = stub.requests()[10].body.clone().unwrap();
    assert_eq!(body["dataset_record_ids"], json!(["r1", "r2"]));

    // 12. export_to_jsonl (GET)
    let export = ds.export_to_jsonl("d1", &opts).await.unwrap();
    assert_eq!(
        export.file_url.as_deref(),
        Some("https://example.com/ds.jsonl")
    );
    assert_eq!(export.extra.get("weird"), Some(&json!(4)));
    assert_eq!(stub.requests()[11].method, "GET");
    assert_eq!(
        stub.requests()[11].path,
        "/v1/observability/datasets/d1/exports/to-jsonl"
    );

    // 13. fetch_task
    let task = ds.fetch_task("d1", "t 1", &opts).await.unwrap();
    assert_eq!(task.id.as_deref(), Some("t1"));
    assert_eq!(task.status.as_deref(), Some("DONE"));
    assert_eq!(task.extra.get("result"), Some(&json!({"imported": 2})));
    assert_eq!(
        stub.requests()[12].path,
        "/v1/observability/datasets/d1/tasks/t%201"
    );

    // 14. list_tasks
    let tasks = ds
        .list_tasks(
            "d1",
            &ListTasksQuery {
                page_size: Some(20),
                page: None,
            },
            &opts,
        )
        .await
        .unwrap();
    let page = tasks.tasks.unwrap();
    assert_eq!(page.count, Some(2));
    assert_eq!(page.next, Nullable::Value("n2".to_owned()));
    assert_eq!(
        stub.requests()[13].path,
        "/v1/observability/datasets/d1/tasks?page_size=20"
    );

    // 15. fetch_record
    let record = ds.fetch_record("r1", &opts).await.unwrap();
    assert_eq!(record.id.as_deref(), Some("r1"));
    assert_eq!(record.dataset_id.as_deref(), Some("d1"));
    assert_eq!(
        record.properties,
        Nullable::Value(json!({"split": "train"}))
    );
    assert_eq!(
        stub.requests()[14].path,
        "/v1/observability/dataset-records/r1"
    );

    // 16. delete_record (204)
    let deleted = ds.delete_record("r1", &opts).await.unwrap();
    assert_eq!(deleted, Value::Null);
    assert_eq!(stub.requests()[15].method, "DELETE");
    assert_eq!(
        stub.requests()[15].path,
        "/v1/observability/dataset-records/r1"
    );

    // 17. bulk_delete_records (204)
    let deleted = ds
        .bulk_delete_records(
            &BulkDeleteRecordsRequest {
                dataset_record_ids: vec!["r1".to_owned(), "r2".to_owned()],
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(deleted, Value::Null);
    assert_eq!(stub.requests()[16].method, "POST");
    assert_eq!(
        stub.requests()[16].path,
        "/v1/observability/dataset-records/bulk-delete"
    );
    let body = stub.requests()[16].body.clone().unwrap();
    assert_eq!(body["dataset_record_ids"], json!(["r1", "r2"]));

    // 18. update_payload (PUT, 204)
    let updated = ds
        .update_payload(
            "r1",
            &UpdatePayloadRequest {
                payload: Map::from_iter([("q".to_owned(), json!("new"))]),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(updated, Value::Null);
    assert_eq!(stub.requests()[17].method, "PUT");
    assert_eq!(
        stub.requests()[17].path,
        "/v1/observability/dataset-records/r1/payload"
    );
    let body = stub.requests()[17].body.clone().unwrap();
    assert_eq!(body["payload"], json!({"q": "new"}));

    // 19. update_properties (PUT, 204)
    let updated = ds
        .update_properties(
            "r1",
            &UpdatePropertiesRequest {
                properties: Map::from_iter([("split".to_owned(), json!("test"))]),
                extra: Map::new(),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(updated, Value::Null);
    assert_eq!(stub.requests()[18].method, "PUT");
    assert_eq!(
        stub.requests()[18].path,
        "/v1/observability/dataset-records/r1/properties"
    );
    let body = stub.requests()[18].body.clone().unwrap();
    assert_eq!(body["properties"], json!({"split": "test"}));
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let ds = client.datasets();
    let opts = RequestOptions::default();
    for bad in ["", ".", ".."] {
        for err in [
            ds.fetch(bad, &opts).await.unwrap_err(),
            ds.delete(bad, &opts).await.unwrap_err(),
            ds.update(bad, &UpdateDatasetRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.list_records(bad, &ListRecordsQuery::default(), &opts)
                .await
                .unwrap_err(),
            ds.create_record(bad, &CreateRecordRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.create_records(bad, &CreateRecordsRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.import_from_file(bad, &ImportFromFileRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.import_from_spans(bad, &ImportFromSpansRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.import_from_dataset(bad, &ImportFromDatasetRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.export_to_jsonl(bad, &opts).await.unwrap_err(),
            ds.fetch_task(bad, "t1", &opts).await.unwrap_err(),
            ds.fetch_task("d1", bad, &opts).await.unwrap_err(),
            ds.list_tasks(bad, &ListTasksQuery::default(), &opts)
                .await
                .unwrap_err(),
            ds.fetch_record(bad, &opts).await.unwrap_err(),
            ds.delete_record(bad, &opts).await.unwrap_err(),
            ds.update_payload(bad, &UpdatePayloadRequest::default(), &opts)
                .await
                .unwrap_err(),
            ds.update_properties(bad, &UpdatePropertiesRequest::default(), &opts)
                .await
                .unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    Error::InvalidConfig {
                        field: "dataset_id" | "task_id" | "dataset_record_id"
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
    let ds = client.datasets();
    let opts = RequestOptions::default();

    let req = CreateDatasetRequest {
        extra: Map::from_iter([("name".to_owned(), json!("x"))]),
        ..CreateDatasetRequest::default()
    };
    let err = ds.create(&req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = UpdateDatasetRequest {
        extra: Map::from_iter([("metadata".to_owned(), json!({}))]),
        ..UpdateDatasetRequest::default()
    };
    let err = ds.update("d1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = CreateRecordRequest {
        extra: Map::from_iter([("payload".to_owned(), json!({}))]),
        ..CreateRecordRequest::default()
    };
    let err = ds.create_record("d1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = CreateRecordsRequest {
        extra: Map::from_iter([("records".to_owned(), json!([]))]),
        ..CreateRecordsRequest::default()
    };
    let err = ds.create_records("d1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = ImportFromFileRequest {
        extra: Map::from_iter([("file_id".to_owned(), json!("f"))]),
        ..ImportFromFileRequest::default()
    };
    let err = ds.import_from_file("d1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = ImportFromSpansRequest {
        extra: Map::from_iter([("mapping_contract".to_owned(), json!({}))]),
        ..ImportFromSpansRequest::default()
    };
    let err = ds.import_from_spans("d1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = ImportFromDatasetRequest {
        extra: Map::from_iter([("dataset_record_ids".to_owned(), json!([]))]),
        ..ImportFromDatasetRequest::default()
    };
    let err = ds.import_from_dataset("d1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = BulkDeleteRecordsRequest {
        extra: Map::from_iter([("dataset_record_ids".to_owned(), json!([]))]),
        ..BulkDeleteRecordsRequest::default()
    };
    let err = ds.bulk_delete_records(&req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = UpdatePayloadRequest {
        extra: Map::from_iter([("payload".to_owned(), json!({}))]),
        ..UpdatePayloadRequest::default()
    };
    let err = ds.update_payload("r1", &req, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let req = UpdatePropertiesRequest {
        extra: Map::from_iter([("properties".to_owned(), json!({}))]),
        ..UpdatePropertiesRequest::default()
    };
    let err = ds.update_properties("r1", &req, &opts).await.unwrap_err();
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
            json!({"id": "d1", "name": "ds", "future_field": {"nested": [1, 2]}}),
        ),
        Reply::json(
            200,
            json!({"id": "r1", "payload": {"q": "hi"}, "future": "x"}),
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let ds = client.datasets();
    let opts = RequestOptions::default();

    let dataset = ds.fetch("d1", &opts).await.unwrap();
    let wire = serde_json::to_value(&dataset).unwrap();
    assert_eq!(wire["future_field"], json!({"nested": [1, 2]}));
    assert_eq!(wire["id"], json!("d1"));

    let record = ds.fetch_record("r1", &opts).await.unwrap();
    let wire = serde_json::to_value(&record).unwrap();
    assert_eq!(wire["future"], json!("x"));
    assert_eq!(wire["payload"], json!({"q": "hi"}));
}
