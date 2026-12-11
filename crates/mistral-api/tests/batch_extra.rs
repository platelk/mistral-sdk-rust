//! Acceptance tests for the high-level batch helper
//! (`mistral-api::batch::extra`, the port of client-python
//! `extra/batch/client.py`) against a stub server.
//!
//! Deterministic: `start_paused` tokio time only (the poll loop's sleeps
//! auto-advance), zero backoff base, no real sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::collections::BTreeMap;
use std::time::Duration;

use mistral_api::batch::extra::{
    BatchClient, BatchInput, BatchItem, BatchJobHandle, BatchOutput, BatchSource, RunInput,
    RunOptions, WaitError, WaitOptions, is_running, is_terminal,
};
use mistral_api::batch::{ApiEndpoint, BatchJobStatus};
use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use serde::Deserialize;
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

/// A typed response body for the output parser tests.
#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Embedding {
    embedding: Vec<f64>,
}

fn job_json(status: &str, extra: Value) -> Value {
    let mut job = json!({
        "object": "batch",
        "id": "bj-1",
        "input_files": ["file-1"],
        "endpoint": "/v1/embeddings",
        "status": status,
        "created_at": 1_767_000_000,
        "total_requests": 2,
        "completed_requests": 2,
        "succeeded_requests": 1,
        "failed_requests": 1,
    });
    if let (Some(obj), Some(extra)) = (job.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            obj.insert(key.clone(), value.clone());
        }
    }
    job
}

// ---- BatchInput: pure wire format ----

#[test]
fn batch_input_from_payload_serialises_compact_jsonl() {
    let mut payload = BTreeMap::new();
    payload.insert("a".to_owned(), json!({"model": "m", "input": "x"}));
    payload.insert("b".to_owned(), json!({"model": "m", "input": "y"}));
    let input = BatchInput::from_payload(&payload).unwrap();
    // `custom_id` leads each line (client-python wire format); the body's
    // own keys follow serde_json's sorted-Value order.
    assert_eq!(
        input.to_jsonl_bytes().as_ref(),
        b"{\"custom_id\":\"a\",\"body\":{\"input\":\"x\",\"model\":\"m\"}}\n{\"custom_id\":\"b\",\"body\":{\"input\":\"y\",\"model\":\"m\"}}"
    );
    assert_eq!(input.len(), 2);
    assert!(!input.is_empty());

    let requests = input.to_requests().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].custom_id, Nullable::Value("a".to_owned()));
    assert_eq!(requests[0].body["input"], json!("x"));
    assert_eq!(requests[1].body["input"], json!("y"));
}

#[test]
fn batch_input_from_jsonl_bytes_and_str_are_verbatim() {
    let raw = "{\"custom_id\":\"a\",\"body\":{}}\n\n{\"custom_id\":\"b\",\"body\":{}}\n";
    let from_bytes = BatchInput::from_jsonl_bytes(raw.as_bytes().to_vec());
    let from_str = BatchInput::from_jsonl_str(raw);
    assert_eq!(from_bytes, from_str);
    assert_eq!(from_bytes.to_jsonl_bytes().as_ref(), raw.as_bytes());
    // blank lines do not count as requests
    assert_eq!(from_bytes.len(), 2);
    assert!(BatchInput::from_jsonl_str("").is_empty());
}

#[test]
fn batch_input_to_requests_requires_a_body_field() {
    let input = BatchInput::from_jsonl_str("{\"custom_id\":\"a\"}");
    assert!(input.to_requests().is_err());
    let input = BatchInput::from_jsonl_str("not json");
    assert!(input.to_requests().is_err());
}

// ---- BatchOutput: pure parser ----

fn output_jsonl() -> Vec<u8> {
    [
        // success
        r#"{"custom_id":"ok","response":{"status_code":200,"body":{"embedding":[0.1,0.2]}}}"#,
        // server-reported request failure (error field)
        r#"{"custom_id":"bad","response":{"status_code":200,"body":{}},"error":{"message":"boom"}}"#,
        // server-reported request failure (status >= 400, no error field)
        r#"{"custom_id":"http400","response":{"status_code":400,"body":{"message":"nope"}}}"#,
        // success response that does not parse into Embedding
        r#"{"custom_id":"weird","response":{"status_code":200,"body":{"nope":1}}}"#,
        // parsed success without a custom_id
        r#"{"response":{"status_code":200,"body":{"embedding":[1.0]}}}"#,
    ]
    .join("\n")
    .into_bytes()
}

#[test]
fn batch_output_parses_success_request_error_and_response_error_lines() {
    let output = BatchOutput::<Embedding>::from_jsonl_bytes(&output_jsonl()).unwrap();
    assert_eq!(output.responses.len(), 1);
    assert_eq!(
        output.responses["ok"],
        Embedding {
            embedding: vec![0.1, 0.2]
        }
    );
    assert_eq!(output.request_errors.len(), 2);
    assert_eq!(output.request_errors[0].custom_id.as_deref(), Some("bad"));
    assert_eq!(output.request_errors[0].error["message"], json!("boom"));
    assert_eq!(
        output.request_errors[1].custom_id.as_deref(),
        Some("http400")
    );
    assert_eq!(output.request_errors[1].status_code, Some(400));
    assert_eq!(output.request_errors[1].error, Value::Null);
    assert_eq!(output.response_errors.len(), 2);
    assert_eq!(
        output.response_errors[0].custom_id.as_deref(),
        Some("weird")
    );
    assert_eq!(output.response_errors[0].body, json!({"nope": 1}));
    assert_eq!(output.response_errors[1].custom_id, None);
    assert_eq!(
        output.response_errors[1].message,
        "response missing custom_id"
    );

    let results = output.results();
    assert_eq!(results.len(), 4); // "ok", "bad", "http400", "weird" (id-less dropped)
    assert!(matches!(results["ok"], BatchItem::Response(_)));
    assert!(matches!(results["bad"], BatchItem::RequestError(_)));
    assert!(matches!(results["weird"], BatchItem::ResponseError(_)));
}

#[test]
fn batch_output_rejects_a_duplicate_custom_id() {
    let raw = b"{\"custom_id\":\"a\",\"response\":{\"status_code\":200,\"body\":{\"embedding\":[]}}}\n{\"custom_id\":\"a\",\"response\":{\"status_code\":200,\"body\":{\"embedding\":[]}}}";
    assert!(BatchOutput::<Embedding>::from_jsonl_bytes(raw).is_err());
}

#[test]
fn batch_output_ordered_aligns_successes_and_fails_loud_on_gaps() {
    let output = BatchOutput::<Embedding>::from_jsonl_bytes(&output_jsonl()).unwrap();
    let ordered = output.ordered(&["ok"]).unwrap();
    assert_eq!(
        ordered,
        vec![Embedding {
            embedding: vec![0.1, 0.2]
        }]
    );

    let err = output.ordered(&["ok", "bad", "missing"]).unwrap_err();
    assert_eq!(err.failures.len(), 2);
    assert!(err.failures.contains_key("bad"));
    assert!(matches!(
        err.failures["bad"],
        Some(mistral_api::batch::extra::BatchFailure::Request(_))
    ));
    assert_eq!(err.failures["missing"], None);
    assert!(err.to_string().contains("missing from output"));
}

#[test]
fn running_and_terminal_statuses_match_the_python_sets() {
    assert!(is_running(&BatchJobStatus::Queued));
    assert!(is_running(&BatchJobStatus::Running));
    assert!(is_running(&BatchJobStatus::CancellationRequested));
    assert!(is_terminal(&BatchJobStatus::Success));
    assert!(is_terminal(&BatchJobStatus::Failed));
    assert!(is_terminal(&BatchJobStatus::Cancelled));
    assert!(is_terminal(&BatchJobStatus::Unknown("FUTURE".to_owned())));
}

// ---- BatchClient: file + job primitives ----

#[tokio::test(start_paused = true)]
async fn upload_posts_multipart_with_batch_purpose() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "file-1", "object": "file", "purpose": "batch"}),
    )])
    .await;
    let input = BatchInput::from_jsonl_str("{\"custom_id\":\"a\",\"body\":{\"x\":1}}");
    let file = BatchClient::<Value>::new(&client(&stub.base_url()), ApiEndpoint::Embeddings)
        .upload(&input, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(file.file_id, "file-1");

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/files");
    let body = reqs[0].body_text();
    assert!(body.contains("name=\"purpose\""), "{body}");
    assert!(body.contains("batch"), "{body}");
    assert!(body.contains("filename=\"batch_input.jsonl\""), "{body}");
    assert!(
        body.contains("{\"custom_id\":\"a\",\"body\":{\"x\":1}}"),
        "{body}"
    );
}

#[tokio::test(start_paused = true)]
async fn create_sends_input_files_or_inline_requests() {
    let stub = StubServer::start(vec![
        Reply::json(200, job_json("QUEUED", json!({}))),
        Reply::json(200, job_json("QUEUED", json!({}))),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Value>::new(&c, ApiEndpoint::Embeddings);
    let opts = RequestOptions::default();

    let file = mistral_api::batch::extra::BatchInputFile {
        file_id: "file-9".to_owned(),
    };
    let handle = batch
        .create(
            &BatchSource::File(&file),
            Some("mistral-embed"),
            None,
            Some(24),
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(handle.id(), Some("bj-1"));
    assert_eq!(handle.status(), Some(&BatchJobStatus::Queued));

    let input = BatchInput::from_jsonl_str("{\"custom_id\":\"a\",\"body\":{\"x\":1}}");
    batch
        .create(&BatchSource::Input(&input), None, None, None, &opts)
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/batch/jobs");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["endpoint"], json!("/v1/embeddings"));
    assert_eq!(body["input_files"], json!(["file-9"]));
    assert_eq!(body["model"], json!("mistral-embed"));
    assert_eq!(body["timeout_hours"], json!(24));
    assert!(body.get("requests").is_none());
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(
        body["requests"],
        json!([{"custom_id": "a", "body": {"x": 1}}])
    );
    assert!(body.get("input_files").is_none());
}

#[tokio::test(start_paused = true)]
async fn signed_url_and_delete_hit_the_file_endpoints() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"url": "https://signed.example/f1"})),
        Reply::json(200, json!({"id": "f1", "object": "file", "deleted": true})),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Value>::new(&c, ApiEndpoint::ChatCompletions);
    let opts = RequestOptions::default();
    let url = batch.signed_url("f1", Some(24), &opts).await.unwrap();
    assert_eq!(url, "https://signed.example/f1");
    batch.delete("f1", &opts).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/files/f1/url?expiry=24");
    assert_eq!(reqs[1].method, "DELETE");
    assert_eq!(reqs[1].path, "/v1/files/f1");
}

// ---- wait: deterministic poll loop under paused time ----

#[tokio::test(start_paused = true)]
async fn wait_polls_until_terminal() {
    let stub = StubServer::start(vec![
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(
            200,
            job_json(
                "SUCCESS",
                json!({"output_file": "out-1", "error_file": "err-1"}),
            ),
        ),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Value>::new(&c, ApiEndpoint::Embeddings);
    let handle = BatchJobHandle {
        job: serde_json::from_value(job_json("QUEUED", json!({}))).unwrap(),
    };
    let waited = batch
        .wait(
            &handle,
            &WaitOptions {
                poll_interval: Duration::from_secs(30),
                timeout: Duration::from_secs(3600),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(waited.status(), Some(&BatchJobStatus::Success));
    assert_eq!(waited.job.output_file, Nullable::Value("out-1".to_owned()));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    for req in &reqs {
        assert_eq!(req.method, "GET");
        assert_eq!(req.path, "/v1/batch/jobs/bj-1");
    }
}

#[tokio::test(start_paused = true)]
async fn wait_times_out_at_the_deadline() {
    let stub = StubServer::start(vec![
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(200, job_json("RUNNING", json!({}))),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Value>::new(&c, ApiEndpoint::Embeddings);
    let handle = BatchJobHandle {
        job: serde_json::from_value(job_json("RUNNING", json!({}))).unwrap(),
    };
    // 45 s deadline, 30 s poll: polls at t=0, 30, 45 -> timeout after the 3rd.
    let err = batch
        .wait(
            &handle,
            &WaitOptions {
                poll_interval: Duration::from_secs(30),
                timeout: Duration::from_secs(45),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, WaitError::Timeout { job_id: Some(ref id) } if id == "bj-1"),
        "{err:?}"
    );
    assert_eq!(stub.requests().len(), 3);
}

// ---- run: end-to-end ----

#[tokio::test(start_paused = true)]
async fn run_end_to_end_inline_input() {
    let output_lines = [
        r#"{"custom_id":"a","response":{"status_code":200,"body":{"embedding":[0.5]}}}"#,
        r#"{"custom_id":"b","response":{"status_code":500,"body":{}},"error":{"message":"server boom"}}"#,
    ]
    .join("\n");
    let stub = StubServer::start(vec![
        // create
        Reply::json(200, job_json("RUNNING", json!({}))),
        // wait polls
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(
            200,
            job_json(
                "SUCCESS",
                json!({"output_file": "out-1", "error_file": "err-1"}),
            ),
        ),
        // output file download
        Reply::bytes(200, output_lines.into_bytes()),
        // error file download (empty)
        Reply::bytes(200, Vec::new()),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Embedding>::new(&c, ApiEndpoint::Embeddings);
    let mut payload = BTreeMap::new();
    payload.insert("a".to_owned(), json!({"input": "hello"}));
    payload.insert("b".to_owned(), json!({"input": "world"}));

    let result = batch
        .run(
            RunInput::Payload(payload),
            &RunOptions::default(),
            &RequestOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(result.status(), Some(&BatchJobStatus::Success));
    assert_eq!(result.succeeded(), 1);
    assert_eq!(result.failed(), 1);
    let by_id = result.by_id().unwrap();
    assert_eq!(
        by_id["a"],
        Embedding {
            embedding: vec![0.5]
        }
    );
    assert_eq!(result.errors().len(), 1);
    assert_eq!(result.errors()[0].custom_id.as_deref(), Some("b"));
    assert_eq!(result.error_output().unwrap().responses.len(), 0);
    let ordered = result.ordered(&["a"]).unwrap();
    assert_eq!(
        ordered,
        vec![Embedding {
            embedding: vec![0.5]
        }]
    );
    assert!(result.ordered(&["a", "b"]).is_err());

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/batch/jobs");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["endpoint"], json!("/v1/embeddings"));
    assert_eq!(
        body["requests"],
        json!([
            {"custom_id": "a", "body": {"input": "hello"}},
            {"custom_id": "b", "body": {"input": "world"}}
        ])
    );
    assert_eq!(reqs[1].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[2].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[3].path, "/v1/files/out-1/content");
    assert_eq!(reqs[4].path, "/v1/files/err-1/content");
    // inline input: no upload, no cleanup deletes
    assert!(reqs.iter().all(|r| r.method != "DELETE"));
}

#[tokio::test(start_paused = true)]
async fn run_uploads_large_input_and_deletes_it_after() {
    let stub = StubServer::start(vec![
        // upload
        Reply::json(200, json!({"id": "file-in", "object": "file"})),
        // create
        Reply::json(200, job_json("QUEUED", json!({}))),
        // wait -> terminal immediately (QUEUED is not terminal, so one poll)
        Reply::json(
            200,
            job_json("SUCCESS", json!({"output_file": "out-2", "error_file": null})),
        ),
        // output download
        Reply::bytes(
            200,
            b"{\"custom_id\":\"a\",\"response\":{\"status_code\":200,\"body\":{\"embedding\":[1.0]}}}"
                .to_vec(),
        ),
        // cleanup of the uploaded input file
        Reply::json(200, json!({"id": "file-in", "object": "file", "deleted": true})),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Embedding>::new(&c, ApiEndpoint::Embeddings);
    let mut payload = BTreeMap::new();
    payload.insert("a".to_owned(), json!({"input": "hello"}));
    let run = RunOptions {
        inline_threshold: 0, // force the upload path
        ..Default::default()
    };
    let result = batch
        .run(RunInput::Payload(payload), &run, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(
        result.by_id().unwrap()["a"],
        Embedding {
            embedding: vec![1.0]
        }
    );
    assert!(result.error_output().is_none());

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/files");
    assert!(reqs[0].body_text().contains("batch"));
    assert_eq!(reqs[1].path, "/v1/batch/jobs");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["input_files"], json!(["file-in"]));
    assert!(body.get("requests").is_none());
    assert_eq!(reqs[2].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[3].path, "/v1/files/out-2/content");
    // the uploaded input file was deleted on success; no error file to fetch
    assert_eq!(reqs[4].method, "DELETE");
    assert_eq!(reqs[4].path, "/v1/files/file-in");
    assert_eq!(reqs.len(), 5);
}

#[tokio::test(start_paused = true)]
async fn run_aborts_with_cancel_and_input_cleanup_on_timeout() {
    let stub = StubServer::start(vec![
        // upload
        Reply::json(200, json!({"id": "file-in", "object": "file"})),
        // create
        Reply::json(200, job_json("RUNNING", json!({}))),
        // wait polls: 45 s deadline, 30 s poll -> 3 polls then timeout
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(200, job_json("RUNNING", json!({}))),
        // abort path: best-effort cancel
        Reply::json(200, job_json("CANCELLED", json!({}))),
        // abort path: delete the uploaded input
        Reply::json(
            200,
            json!({"id": "file-in", "object": "file", "deleted": true}),
        ),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Value>::new(&c, ApiEndpoint::Embeddings);
    let run = RunOptions {
        inline_threshold: 0,
        poll_interval: Duration::from_secs(30),
        timeout: Duration::from_secs(45),
        ..Default::default()
    };
    let err = batch
        .run(
            RunInput::JsonlStr("{\"custom_id\":\"a\",\"body\":{}}".to_owned()),
            &run,
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, WaitError::Timeout { .. }), "{err:?}");

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/files");
    assert_eq!(reqs[1].path, "/v1/batch/jobs");
    assert_eq!(reqs[2].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[3].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[4].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[5].method, "POST");
    assert_eq!(reqs[5].path, "/v1/batch/jobs/bj-1/cancel");
    assert_eq!(reqs[6].method, "DELETE");
    assert_eq!(reqs[6].path, "/v1/files/file-in");
}

// ---- stream_results ----

#[tokio::test(start_paused = true)]
async fn stream_results_yields_output_then_error_lines() {
    let stub = StubServer::start(vec![
        Reply::bytes(
            200,
            b"{\"custom_id\":\"a\",\"response\":{\"status_code\":200,\"body\":{\"embedding\":[0.5]}}}\n{\"custom_id\":\"b\",\"response\":{\"status_code\":200,\"body\":{\"embedding\":[0.6]}}}"
                .to_vec(),
        ),
        Reply::bytes(
            200,
            b"{\"custom_id\":\"c\",\"response\":{\"status_code\":400,\"body\":{}},\"error\":{\"message\":\"bad\"}}"
                .to_vec(),
        ),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Embedding>::new(&c, ApiEndpoint::Embeddings);
    let handle = BatchJobHandle {
        job: serde_json::from_value(job_json(
            "SUCCESS",
            json!({"output_file": "out-1", "error_file": "err-1"}),
        ))
        .unwrap(),
    };
    let items = batch
        .stream_results(
            &handle,
            &WaitOptions::default(),
            &RequestOptions::default(),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].0.as_deref(), Some("a"));
    assert!(matches!(items[0].1, BatchItem::Response(_)));
    assert_eq!(items[2].0.as_deref(), Some("c"));
    assert!(matches!(items[2].1, BatchItem::RequestError(_)));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v1/files/out-1/content");
    assert_eq!(reqs[1].path, "/v1/files/err-1/content");
}

#[tokio::test(start_paused = true)]
async fn output_waits_for_a_running_job_before_downloading() {
    let stub = StubServer::start(vec![
        Reply::json(200, job_json("RUNNING", json!({}))),
        Reply::json(
            200,
            job_json("SUCCESS", json!({"output_file": "out-1", "error_file": null})),
        ),
        Reply::bytes(
            200,
            b"{\"custom_id\":\"a\",\"response\":{\"status_code\":200,\"body\":{\"embedding\":[0.5]}}}"
                .to_vec(),
        ),
    ])
    .await;
    let c = client(&stub.base_url());
    let batch = BatchClient::<Embedding>::new(&c, ApiEndpoint::Embeddings);
    let handle = BatchJobHandle {
        job: serde_json::from_value(job_json("RUNNING", json!({}))).unwrap(),
    };
    let output = batch
        .output(
            &handle,
            &WaitOptions {
                poll_interval: Duration::from_secs(30),
                timeout: Duration::from_secs(3600),
            },
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(output.responses.len(), 1);
    assert_eq!(
        output.responses["a"],
        Embedding {
            embedding: vec![0.5]
        }
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[1].path, "/v1/batch/jobs/bj-1");
    assert_eq!(reqs[2].path, "/v1/files/out-1/content");
}
