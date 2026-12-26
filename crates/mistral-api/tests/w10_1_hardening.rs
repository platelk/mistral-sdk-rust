//! Hardening pins for the thin W10-1 Option B surfaces (candidate C survey,
//! run 43): what `tests/w10_1.rs` leaves unpinned — the full `NumericStatistics`
//! field set with its Null/Absent semantics, the `RunProgressSnapshot` /
//! `ActiveRecordProgress` counters, `EvaluationRun::deleted_at`, the
//! `RunsResponse` page envelope, the decode side of `ModerationContentChunk`
//! (unknown chunk types, the object form of `image_url`) and the `as_str`
//! accessors of `RecordExecutionStatus` / `DocumentProcessErrorCode`.
//!
//! Every expectation was verified against the crate source and upstream
//! mistralai/client-python @ `b53a00c8` before writing. Where upstream
//! rejects a shape (const validators, discriminated unions) and the crate
//! stays lenient by house policy, the pin is labelled a Rust-behavior pin.
//!
//! Deterministic: pure serde round-trips plus one loopback stub chain; zero
//! backoff base, no sleeps, no network beyond the loopback stub.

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
use mistral_api::documents::DocumentProcessErrorCode;
use mistral_api::evaluations::{
    ActiveRecordProgress, EvaluationRun, HistogramBin, NumericStatistics, RecordExecutionStatus,
    RunProgressSnapshot, RunsResponse,
};
use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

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

#[test]
fn numeric_statistics_pins_every_field_and_null_semantics() {
    // Full decode: every modelled field plus a flattened extra member.
    let stats: NumericStatistics = serde_json::from_value(json!({
        "type": "numeric",
        "values": [{"score": 0.5}, "raw"],
        "sample_count": 3,
        "avg": 0.5,
        "min": 0.1,
        "max": 0.9,
        "std": 0.2,
        "count": 3,
        "expected_count": 4,
        "task_error_count": 1,
        "scorer_error_count": 0,
        "std_error": 0.05,
        "histogram": [{"start": 0.0, "end": 0.5, "count": 1}],
        "weird": 2
    }))
    .unwrap();
    assert_eq!(stats.kind.as_deref(), Some("numeric"));
    let Nullable::Value(values) = &stats.values else {
        panic!("values missing: {stats:?}");
    };
    assert_eq!(values.len(), 2);
    assert_eq!(values[0], json!({"score": 0.5}));
    assert_eq!(stats.sample_count, Some(3));
    assert_eq!(stats.avg, Nullable::Value(0.5));
    assert_eq!(stats.min, Nullable::Value(0.1));
    assert_eq!(stats.max, Nullable::Value(0.9));
    assert_eq!(stats.std, Nullable::Value(0.2));
    assert_eq!(stats.count, Some(3));
    assert_eq!(stats.expected_count, Nullable::Value(4));
    assert_eq!(stats.task_error_count, Nullable::Value(1));
    assert_eq!(stats.scorer_error_count, Nullable::Value(0));
    assert_eq!(stats.std_error, Nullable::Value(0.05));
    let Nullable::Value(bins) = &stats.histogram else {
        panic!("histogram missing: {stats:?}");
    };
    assert_eq!(bins.len(), 1);
    assert_eq!(bins[0].count, 1);
    assert_eq!(stats.extra["weird"], json!(2));

    // The full shape round-trips field-for-field.
    let wire = serde_json::to_value(&stats).unwrap();
    let back: NumericStatistics = serde_json::from_value(wire).unwrap();
    assert_eq!(back, stats);

    // Explicit JSON null decodes as `Null` on a `Nullable` field and as
    // `None` on an `Option` field, exactly like a missing field there.
    let nulled: NumericStatistics = serde_json::from_value(json!({
        "type": null,
        "values": null,
        "sample_count": null,
        "avg": null,
        "min": null,
        "max": null,
        "std": null,
        "count": null,
        "expected_count": null,
        "task_error_count": null,
        "scorer_error_count": null,
        "std_error": null,
        "histogram": null
    }))
    .unwrap();
    assert_eq!(nulled.kind, None);
    assert_eq!(nulled.values, Nullable::Null);
    assert_eq!(nulled.sample_count, None);
    assert_eq!(nulled.avg, Nullable::Null);
    assert_eq!(nulled.min, Nullable::Null);
    assert_eq!(nulled.max, Nullable::Null);
    assert_eq!(nulled.std, Nullable::Null);
    assert_eq!(nulled.count, None);
    assert_eq!(nulled.expected_count, Nullable::Null);
    assert_eq!(nulled.task_error_count, Nullable::Null);
    assert_eq!(nulled.scorer_error_count, Nullable::Null);
    assert_eq!(nulled.std_error, Nullable::Null);
    assert_eq!(nulled.histogram, Nullable::Null);

    // Missing fields decode as `Absent` (`Nullable`) / `None` (`Option`).
    let empty: NumericStatistics = serde_json::from_value(json!({})).unwrap();
    assert_eq!(empty.kind, None);
    assert_eq!(empty.values, Nullable::Absent);
    assert_eq!(empty.avg, Nullable::Absent);
    assert_eq!(empty.histogram, Nullable::Absent);
    assert_eq!(empty.sample_count, None);
    assert_eq!(empty.count, None);
    assert!(empty.extra.is_empty());

    // Serialize: `Absent` is omitted, `Null` is written as an explicit
    // null, `Value` is written, and the extra member is flattened last.
    let partial: NumericStatistics =
        serde_json::from_value(json!({"avg": null, "min": 0.1, "weird": 2})).unwrap();
    let wire = serde_json::to_value(&partial).unwrap();
    assert_eq!(wire["avg"], json!(null));
    assert_eq!(wire["min"], json!(0.1));
    assert!(wire.get("max").is_none());
    assert!(wire.get("sample_count").is_none());
    assert!(wire.get("histogram").is_none());
    assert!(wire.get("type").is_none());
    assert_eq!(wire["weird"], json!(2));
    let back: NumericStatistics = serde_json::from_value(wire).unwrap();
    assert_eq!(back, partial);

    // Rust-behavior pin: upstream validates `type` as the const "numeric"
    // (`validate_const`) and rejects anything else; the crate stays lenient
    // and keeps the raw string.
    let weird: NumericStatistics = serde_json::from_value(json!({"type": "weird"})).unwrap();
    assert_eq!(weird.kind.as_deref(), Some("weird"));

    // Upstream-faithful pin: `start` / `end` / `count` are required on a
    // histogram bin (the upstream `HistogramBin` TypedDict marks all three
    // required); a bin missing one fails to decode instead of defaulting.
    assert!(serde_json::from_value::<HistogramBin>(json!({"start": 0.0, "end": 1.0})).is_err());
}

#[test]
fn run_progress_snapshot_pins_counters_and_nullable_serialize() {
    // Full decode: every counter plus the active-records list.
    let snapshot: RunProgressSnapshot = serde_json::from_value(json!({
        "completed_generations": 3,
        "failed_generations": 1,
        "running_generations": 2,
        "total_generations": 6,
        "active_records": [
            {
                "input_record_id": "rec1",
                "completed_generations": 1,
                "failed_generations": 0,
                "running_generations": 1,
                "total_generations": 2,
                "weird": 1
            }
        ],
        "active_records_total": 1,
        "weird": 2
    }))
    .unwrap();
    assert_eq!(snapshot.completed_generations, Some(3));
    assert_eq!(snapshot.failed_generations, Some(1));
    assert_eq!(snapshot.running_generations, Some(2));
    assert_eq!(snapshot.total_generations, Nullable::Value(6));
    assert_eq!(snapshot.active_records_total, Nullable::Value(1));
    let records = snapshot.active_records.as_ref().unwrap();
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(record.input_record_id, "rec1");
    assert_eq!(record.completed_generations, Some(1));
    assert_eq!(record.failed_generations, Some(0));
    assert_eq!(record.running_generations, Some(1));
    assert_eq!(record.total_generations, Some(2));
    assert_eq!(record.extra["weird"], json!(1));
    assert_eq!(snapshot.extra["weird"], json!(2));

    // The full shape round-trips field-for-field.
    let wire = serde_json::to_value(&snapshot).unwrap();
    let back: RunProgressSnapshot = serde_json::from_value(wire).unwrap();
    assert_eq!(back, snapshot);

    // `Null` vs `Absent` on the two `Nullable` fields, on both sides.
    let nulled: RunProgressSnapshot = serde_json::from_value(json!({
        "total_generations": null,
        "active_records_total": null
    }))
    .unwrap();
    assert_eq!(nulled.total_generations, Nullable::Null);
    assert_eq!(nulled.active_records_total, Nullable::Null);
    let wire = serde_json::to_value(&nulled).unwrap();
    assert_eq!(wire["total_generations"], json!(null));
    assert_eq!(wire["active_records_total"], json!(null));
    assert!(wire.get("completed_generations").is_none());

    let absent: RunProgressSnapshot = serde_json::from_value(json!({})).unwrap();
    assert_eq!(absent.total_generations, Nullable::Absent);
    assert_eq!(absent.active_records_total, Nullable::Absent);
    let wire = serde_json::to_value(&absent).unwrap();
    assert!(wire.get("total_generations").is_none());
    assert!(wire.get("active_records_total").is_none());

    // Upstream-faithful pin: `input_record_id` is required on an active
    // record (the upstream `ActiveRecordProgress` marks it required); a
    // record without it fails to decode instead of defaulting.
    assert!(
        serde_json::from_value::<ActiveRecordProgress>(json!({"completed_generations": 1}))
            .is_err()
    );
}

#[test]
fn evaluation_run_deleted_at_and_runs_response_envelope() {
    // `deleted_at` distinguishes `Null` from `Absent`, on both sides.
    let run: EvaluationRun =
        serde_json::from_value(json!({"id": "r1", "deleted_at": null})).unwrap();
    assert_eq!(run.deleted_at, Nullable::Null);
    let wire = serde_json::to_value(&run).unwrap();
    assert_eq!(wire["deleted_at"], json!(null));

    let run: EvaluationRun = serde_json::from_value(json!({"id": "r1"})).unwrap();
    assert_eq!(run.deleted_at, Nullable::Absent);
    let wire = serde_json::to_value(&run).unwrap();
    assert!(wire.get("deleted_at").is_none());

    let run: EvaluationRun =
        serde_json::from_value(json!({"id": "r1", "deleted_at": "2026-01-03T00:00:00Z"})).unwrap();
    assert_eq!(
        run.deleted_at,
        Nullable::Value("2026-01-03T00:00:00Z".to_owned())
    );

    // The list envelope: a page of runs decodes with the W10-1 fields on
    // each run, the page cursors keep their `Null`/`Absent` distinction,
    // and unknown members stay in `extra` on both the page and the response.
    let response: RunsResponse = serde_json::from_value(json!({
        "runs": {
            "count": 1,
            "results": [
                {
                    "id": "r1",
                    "input_record_count": 12,
                    "status_reason": "heartbeat_timeout",
                    "deleted_at": null
                }
            ],
            "next": null,
            "weird": 1
        },
        "weird": 2
    }))
    .unwrap();
    let page = response.runs.as_ref().unwrap();
    assert_eq!(page.count, Some(1));
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.results[0].input_record_count, Nullable::Value(12));
    assert_eq!(
        page.results[0].status_reason,
        Nullable::Value("heartbeat_timeout".to_owned())
    );
    assert_eq!(page.results[0].deleted_at, Nullable::Null);
    assert_eq!(page.next, Nullable::Null);
    assert_eq!(page.previous, Nullable::Absent);
    assert_eq!(page.extra["weird"], json!(1));
    assert_eq!(response.extra["weird"], json!(2));

    let wire = serde_json::to_value(&response).unwrap();
    assert_eq!(wire["runs"]["results"][0]["input_record_count"], json!(12));
    assert_eq!(wire["runs"]["next"], json!(null));
    assert!(wire["runs"].get("previous").is_none());
    assert_eq!(wire["runs"]["weird"], json!(1));
    assert_eq!(wire["weird"], json!(2));
}

#[tokio::test]
async fn moderation_content_chunk_decode_lenient_and_image_url_object_form() {
    // Decode side (unpinned in `tests/w10_1.rs`): an unknown chunk type is
    // kept in `kind` and unmodelled members in `extra`. Rust-behavior pin:
    // upstream `ModerationContentChunk` is a discriminated union over
    // "text" / "image_url" and rejects any other type.
    let chunk: ModerationContentChunk = serde_json::from_value(json!({
        "type": "audio",
        "audio": "data:audio/mp3;base64,AAAA",
        "weird": 1
    }))
    .unwrap();
    assert_eq!(chunk.kind.as_deref(), Some("audio"));
    assert_eq!(chunk.text, None);
    assert_eq!(chunk.image_url, None);
    assert_eq!(chunk.extra["audio"], json!("data:audio/mp3;base64,AAAA"));
    assert_eq!(chunk.extra["weird"], json!(1));
    let wire = serde_json::to_value(&chunk).unwrap();
    let back: ModerationContentChunk = serde_json::from_value(wire).unwrap();
    assert_eq!(back, chunk);

    // The object form of `image_url` (`{url, optional detail}`) round-trips
    // untouched as passthrough JSON — upstream `ImageURL` is exactly
    // `{url: str, detail: OptionalNullable[ImageDetail]}`.
    let object_form: ModerationContentChunk = serde_json::from_value(json!({
        "type": "image_url",
        "image_url": {"url": "https://example.com/x.png", "detail": "high"}
    }))
    .unwrap();
    assert_eq!(object_form.kind.as_deref(), Some("image_url"));
    assert_eq!(
        object_form.image_url,
        Some(json!({"url": "https://example.com/x.png", "detail": "high"}))
    );
    let wire = serde_json::to_value(&object_form).unwrap();
    assert_eq!(
        wire["image_url"],
        json!({"url": "https://example.com/x.png", "detail": "high"})
    );
    assert_eq!(wire["type"], json!("image_url"));

    // Wire chain: the object form reaches the request body untouched.
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "mo1", "model": "m", "results": []}),
    )])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let request = ModerationRequest::new("m", ClassifierInput::Chunks(vec![object_form]));
    client
        .classifiers()
        .moderate(&request, &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(
        body["input"],
        json!([{
            "type": "image_url",
            "image_url": {"url": "https://example.com/x.png", "detail": "high"}
        }])
    );
}

#[test]
fn status_and_error_code_as_str_accessors() {
    // The `as_str` accessors are the wire-value source of truth for
    // consumers building the passthrough `statuses` filter JSON themselves.
    for (variant, wire) in [
        (RecordExecutionStatus::InProgress, "in_progress"),
        (RecordExecutionStatus::Completed, "completed"),
        (RecordExecutionStatus::Failed, "failed"),
        (RecordExecutionStatus::Waiting, "waiting"),
        (
            RecordExecutionStatus::Unknown("future".to_owned()),
            "future",
        ),
    ] {
        assert_eq!(variant.as_str(), wire);
    }
    assert_eq!(
        DocumentProcessErrorCode::BillingRefused.as_str(),
        "billing_refused"
    );
    assert_eq!(
        DocumentProcessErrorCode::Unknown("future_code".to_owned()).as_str(),
        "future_code"
    );
}
