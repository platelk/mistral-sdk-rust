//! Contract tests for the W10-1 Option B minimal route-referenced wire
//! drift (Kevin ruling relayed on plan note seq 90139): the runs response
//! fields + statuses/histogram models, the classifiers
//! `ModerationContentChunk` inputs, the documents `process_error_code`
//! and the error-body `code` field.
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

use mistral_api::classifiers::{ClassifierInput, ModerationContentChunk, ModerationRequest};
use mistral_api::documents::{Document, DocumentProcessErrorCode};
use mistral_api::evaluations::{
    ActiveRecordProgress, HistogramBin, NumericStatistics, RecordExecutionStatus,
    RunProgressSnapshot,
};
use mistral_api::{
    ApiKey, Client, Error, HttpValidationErrorCode, Nullable, RequestOptions, RetryPolicy,
};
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
async fn get_run_decodes_the_new_response_fields_and_round_trips_extra() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "r1",
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-02T00:00:00Z",
            "creator_id": "u1",
            "evaluation_id": "e1",
            "name": "run",
            "input_record_count": 12,
            "last_heartbeat_at": "2026-01-02T00:01:00Z",
            "status_reason": "heartbeat_timeout",
            "progress_snapshot": {
                "completed_generations": 3,
                "failed_generations": 1,
                "running_generations": 2,
                "total_generations": 6,
                "active_records": [
                    {"input_record_id": "rec1", "completed_generations": 1, "weird": 1}
                ],
                "active_records_total": 1,
                "weird": 2
            },
            "record_count": 4,
            "weird": 3
        }),
    )])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();

    let run = client.evaluations().get_run("r1", &opts).await.unwrap();
    assert_eq!(run.input_record_count, Nullable::Value(12));
    assert_eq!(
        run.last_heartbeat_at,
        Nullable::Value("2026-01-02T00:01:00Z".to_owned())
    );
    assert_eq!(
        run.status_reason,
        Nullable::Value("heartbeat_timeout".to_owned())
    );
    let Nullable::Value(snapshot) = &run.progress_snapshot else {
        panic!("progress_snapshot missing: {run:?}");
    };
    assert_eq!(snapshot.completed_generations, Some(3));
    assert_eq!(snapshot.total_generations, Nullable::Value(6));
    let records = snapshot.active_records.as_ref().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].input_record_id, "rec1");
    assert_eq!(records[0].extra["weird"], json!(1));
    assert_eq!(snapshot.extra["weird"], json!(2));

    let wire = serde_json::to_value(&run).unwrap();
    assert_eq!(wire["record_count"], json!(4));
    assert_eq!(wire["weird"], json!(3));
    assert_eq!(wire["progress_snapshot"]["active_records_total"], json!(1));
}

#[tokio::test]
async fn moderate_sends_content_chunk_inputs_on_the_wire() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"id": "mo1", "model": "m", "results": []})),
        Reply::json(200, json!({"id": "mo2", "model": "m", "results": []})),
    ])
    .await;
    let client = client(&stub.base_url());
    let classifiers = client.classifiers();
    let opts = RequestOptions::default();

    let mut chunks = ModerationRequest::new(
        "m",
        ClassifierInput::Chunks(vec![
            ModerationContentChunk::text("hello"),
            ModerationContentChunk::image_url("data:image/png;base64,iVBORw0"),
        ]),
    );
    chunks.extra.insert("future".to_owned(), json!(1));
    classifiers.moderate(&chunks, &opts).await.unwrap();

    let mut batch = ModerationRequest::new(
        "m",
        ClassifierInput::ChunkBatches(vec![vec![ModerationContentChunk::text("hi")]]),
    );
    batch.metadata = Nullable::Value(serde_json::Map::new());
    classifiers.moderate(&batch, &opts).await.unwrap();

    let reqs = stub.requests();
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("m"));
    assert_eq!(
        body["input"],
        json!([
            {"type": "text", "text": "hello"},
            {"type": "image_url", "image_url": "data:image/png;base64,iVBORw0"}
        ])
    );
    assert_eq!(body["future"], json!(1));
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["input"], json!([[{"type": "text", "text": "hi"}]]));
}

#[test]
fn document_process_error_code_round_trips_and_keeps_unknown_values() {
    let doc: Document = serde_json::from_value(json!({
        "id": "d1",
        "process_error_code": "billing_refused",
        "weird": 1
    }))
    .unwrap();
    assert_eq!(
        doc.process_error_code,
        Nullable::Value(DocumentProcessErrorCode::BillingRefused)
    );
    let wire = serde_json::to_value(&doc).unwrap();
    assert_eq!(wire["process_error_code"], json!("billing_refused"));
    assert_eq!(wire["weird"], json!(1));

    let doc: Document =
        serde_json::from_value(json!({"id": "d2", "process_error_code": "future_code"})).unwrap();
    assert_eq!(
        doc.process_error_code,
        Nullable::Value(DocumentProcessErrorCode::Unknown("future_code".to_owned()))
    );
    let doc: Document =
        serde_json::from_value(json!({"id": "d3", "process_error_code": null})).unwrap();
    assert_eq!(doc.process_error_code, Nullable::Null);
    let doc: Document = serde_json::from_value(json!({"id": "d4"})).unwrap();
    assert_eq!(doc.process_error_code, Nullable::Absent);
}

#[test]
fn record_execution_status_uses_the_wire_values_and_keeps_unknown() {
    for (variant, wire) in [
        (RecordExecutionStatus::InProgress, "in_progress"),
        (RecordExecutionStatus::Completed, "completed"),
        (RecordExecutionStatus::Failed, "failed"),
        (RecordExecutionStatus::Waiting, "waiting"),
    ] {
        assert_eq!(serde_json::to_value(&variant).unwrap(), json!(wire));
        let back: RecordExecutionStatus = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(back, variant);
    }
    let unknown: RecordExecutionStatus = serde_json::from_value(json!("future_status")).unwrap();
    assert_eq!(
        unknown,
        RecordExecutionStatus::Unknown("future_status".to_owned())
    );
    assert_eq!(
        serde_json::to_value(&unknown).unwrap(),
        json!("future_status")
    );
}

#[test]
fn numeric_statistics_decodes_the_histogram_and_round_trips() {
    let stats: NumericStatistics = serde_json::from_value(json!({
        "type": "numeric",
        "sample_count": 3,
        "avg": 0.5,
        "histogram": [
            {"start": 0.0, "end": 0.5, "count": 1},
            {"start": 0.5, "end": 1.0, "count": 2, "weird": 1}
        ],
        "weird": 2
    }))
    .unwrap();
    assert_eq!(stats.kind.as_deref(), Some("numeric"));
    assert_eq!(stats.sample_count, Some(3));
    let Nullable::Value(bins) = &stats.histogram else {
        panic!("histogram missing: {stats:?}");
    };
    assert_eq!(bins.len(), 2);
    assert_eq!(
        bins[0],
        HistogramBin {
            start: 0.0,
            end: 0.5,
            count: 1,
            extra: serde_json::Map::new(),
        }
    );
    assert_eq!(bins[1].extra["weird"], json!(1));
    assert_eq!(stats.extra["weird"], json!(2));

    let wire = serde_json::to_value(&stats).unwrap();
    assert_eq!(wire["histogram"][1]["count"], json!(2));
    assert_eq!(wire["type"], json!("numeric"));
}

#[test]
fn run_progress_snapshot_defaults_and_nullable_fields_decode_leniently() {
    let snapshot: RunProgressSnapshot = serde_json::from_value(json!({
        "total_generations": null,
        "active_records": null
    }))
    .unwrap();
    assert_eq!(snapshot.completed_generations, None);
    assert_eq!(snapshot.total_generations, Nullable::Null);
    assert_eq!(snapshot.active_records, None);
    let empty: RunProgressSnapshot = serde_json::from_value(json!({})).unwrap();
    assert_eq!(empty.active_records_total, Nullable::Absent);
    let record: ActiveRecordProgress =
        serde_json::from_value(json!({"input_record_id": "rec1"})).unwrap();
    assert_eq!(record.completed_generations, None);
}

#[test]
fn validation_code_parses_string_and_integer_codes() {
    let err = Error::Validation {
        detail: Vec::new(),
        body: "{\"detail\": [], \"code\": \"rate_limited\"}".to_owned(),
    };
    assert_eq!(
        err.validation_code(),
        Some(HttpValidationErrorCode::Str("rate_limited".to_owned()))
    );

    let err = Error::Validation {
        detail: Vec::new(),
        body: "{\"detail\": [], \"code\": 42}".to_owned(),
    };
    assert_eq!(
        err.validation_code(),
        Some(HttpValidationErrorCode::Int(42))
    );

    let err = Error::Validation {
        detail: Vec::new(),
        body: "{\"detail\": []}".to_owned(),
    };
    assert_eq!(err.validation_code(), None);

    let err = Error::Api {
        status: 400,
        body: "{\"code\": \"x\"}".to_owned(),
    };
    assert_eq!(err.validation_code(), None);

    let code: HttpValidationErrorCode = serde_json::from_value(json!("c")).unwrap();
    assert_eq!(serde_json::to_value(&code).unwrap(), json!("c"));
    let Value::Number(n) = serde_json::to_value(HttpValidationErrorCode::Int(7)).unwrap() else {
        panic!("int code did not serialize as a number");
    };
    assert_eq!(n.as_i64(), Some(7));
}
