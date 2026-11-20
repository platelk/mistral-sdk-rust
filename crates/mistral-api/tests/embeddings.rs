//! Acceptance tests for unit `api-embeddings`: `POST /v1/embeddings` wire
//! shape, lenient decoding, and `embed_all`'s serial 64-input chunks with
//! hm-llm's count-then-index checks.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::embeddings::{EmbeddingInput, EmbeddingRequest, EmbeddingResponse, OutputDtype};
use mistral_api::{Admission, ApiKey, Client, Error, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

fn opts() -> RequestOptions {
    RequestOptions::default()
}

/// A real-shaped embeddings response whose entry `i` has vector `[i, 0.5]`,
/// listed in the given index order.
fn response(indexes: &[i64]) -> Value {
    let data: Vec<Value> = indexes
        .iter()
        .map(|i| json!({"object": "embedding", "embedding": [*i as f64, 0.5], "index": i}))
        .collect();
    json!({
        "id": "embd-aad6fc62b17349b192ef09225058bc45",
        "object": "list",
        "model": "mistral-embed",
        "usage": {"prompt_tokens": 9, "total_tokens": 9, "completion_tokens": 0},
        "data": data
    })
}

fn range(n: usize) -> Vec<i64> {
    (0..i64::try_from(n).unwrap()).collect()
}

fn inputs(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("text {i}")).collect()
}

#[tokio::test]
async fn create_sends_the_request_and_decodes_the_response() {
    let mut body = response(&[1, 0]);
    body["x_new"] = json!("kept");
    let stub = StubServer::start(vec![Reply::json(200, body)]).await;
    let mut req = EmbeddingRequest::new(
        "mistral-embed",
        EmbeddingInput::Many(vec!["a".to_owned(), "b".to_owned()]),
    );
    req.output_dimension = Some(256);
    req.output_dtype = Some(OutputDtype::Int8);
    let resp: EmbeddingResponse = client(&stub.base_url(), 0)
        .embeddings()
        .create(&req, &opts())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/embeddings");
    assert_eq!(
        reqs[0].body.clone().unwrap(),
        json!({"model": "mistral-embed", "input": ["a", "b"], "output_dimension": 256, "output_dtype": "int8"})
    );
    // Key order is not part of the wire contract (no preserve_order): the
    // raw wire bytes parse to the same value as the recorded body.
    assert_eq!(
        serde_json::from_slice::<Value>(&reqs[0].body_raw).unwrap(),
        reqs[0].body.clone().unwrap()
    );

    assert_eq!(
        resp.id.as_deref(),
        Some("embd-aad6fc62b17349b192ef09225058bc45")
    );
    assert_eq!(resp.model.as_deref(), Some("mistral-embed"));
    assert_eq!(resp.usage.clone().unwrap().prompt_tokens, Some(9));
    assert_eq!(resp.extra["x_new"], json!("kept"));
    // `create` returns entries in wire order; it does not reorder or check.
    assert_eq!(resp.data[0].index, Some(1));
    assert_eq!(resp.data[0].embedding, Some(vec![1.0, 0.5]));
    assert_eq!(resp.data[1].object.as_deref(), Some("embedding"));
}

#[tokio::test]
async fn single_input_and_minimal_request_omit_optionals() {
    let stub = StubServer::start(vec![Reply::json(200, response(&[0]))]).await;
    let req = EmbeddingRequest::new("mistral-embed", EmbeddingInput::One("solo".to_owned()));
    client(&stub.base_url(), 0)
        .embeddings()
        .create(&req, &opts())
        .await
        .unwrap();
    assert_eq!(
        stub.requests()[0].body.clone().unwrap(),
        json!({"model": "mistral-embed", "input": "solo"})
    );
}

#[test]
fn response_decoding_is_lenient() {
    let empty: EmbeddingResponse = serde_json::from_value(json!({})).unwrap();
    assert!(empty.data.is_empty() && empty.usage.is_none() && empty.id.is_none());
    let sparse: EmbeddingResponse =
        serde_json::from_value(json!({"data": [{"index": 0, "extra_field": 1}]})).unwrap();
    assert!(sparse.data[0].embedding.is_none());
    assert_eq!(sparse.data[0].extra["extra_field"], json!(1));
}

#[test]
fn output_dtype_is_an_open_enum() {
    for (dtype, wire) in [
        (OutputDtype::Float, "float"),
        (OutputDtype::Int8, "int8"),
        (OutputDtype::Uint8, "uint8"),
        (OutputDtype::Binary, "binary"),
        (OutputDtype::Ubinary, "ubinary"),
    ] {
        assert_eq!(serde_json::to_value(&dtype).unwrap(), json!(wire));
        assert_eq!(
            serde_json::from_value::<OutputDtype>(json!(wire)).unwrap(),
            dtype
        );
    }
    let unknown: OutputDtype = serde_json::from_value(json!("int4")).unwrap();
    assert_eq!(unknown, OutputDtype::Unknown("int4".to_owned()));
    assert_eq!(serde_json::to_value(&unknown).unwrap(), json!("int4"));
}

#[tokio::test]
async fn embed_all_of_nothing_sends_nothing() {
    let stub = StubServer::start(vec![]).await;
    let out = client(&stub.base_url(), 0)
        .embeddings()
        .embed_all("mistral-embed", &[], &opts())
        .await
        .unwrap();
    assert!(out.is_empty());
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn embed_all_chunks_by_64_serially_and_orders_by_index() {
    // 130 inputs: chunks of 64, 64, 2; the stub lists each chunk reversed.
    let rev = |n: usize| range(n).into_iter().rev().collect::<Vec<_>>();
    let stub = StubServer::start(vec![
        Reply::json(200, response(&rev(64))),
        Reply::json(200, response(&rev(64))),
        Reply::json(200, response(&rev(2))),
    ])
    .await;
    let texts = inputs(130);
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let out = client(&stub.base_url(), 0)
        .embeddings()
        .embed_all("mistral-embed", &refs, &opts())
        .await
        .unwrap();
    assert_eq!(out.len(), 130);
    assert_eq!(out[0], vec![0.0, 0.5]);
    assert_eq!(out[63], vec![63.0, 0.5]);
    assert_eq!(out[64], vec![0.0, 0.5], "index is chunk-relative");
    assert_eq!(out[129], vec![1.0, 0.5]);

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(stub.max_concurrent(), 1, "chunks are sent serially");
    let sizes: Vec<usize> = reqs
        .iter()
        .map(|r| r.body.as_ref().unwrap()["input"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, vec![64, 64, 2]);
    assert_eq!(
        reqs[1].body.clone().unwrap(),
        json!({"model": "mistral-embed", "input": &texts[64..128]})
    );
}

#[tokio::test]
async fn count_mismatch_is_checked_before_indexes() {
    // Two entries for three inputs, one of them out of range: count wins.
    let stub = StubServer::start(vec![Reply::json(200, response(&[0, 9]))]).await;
    let err = client(&stub.base_url(), 0)
        .embeddings()
        .embed_all("m", &["a", "b", "c"], &opts())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::CountMismatch {
                expected: 3,
                got: 2
            }
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn bad_indexes_out_of_range_duplicate_and_missing() {
    let stub = StubServer::start(vec![
        Reply::json(200, response(&[0, 1, 3])),
        Reply::json(200, response(&[1, 1, 0])),
        Reply::json(200, response(&[2, 0, 0])),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let three = ["a", "b", "c"];
    let err = c
        .embeddings()
        .embed_all("m", &three, &opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::BadIndex { index: 3 }), "{err:?}");
    let err = c
        .embeddings()
        .embed_all("m", &three, &opts())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::BadIndex { index: 1 }),
        "duplicate: {err:?}"
    );
    let err = c
        .embeddings()
        .embed_all("m", &three, &opts())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::BadIndex { index: 0 }),
        "duplicate: {err:?}"
    );
}

#[tokio::test]
async fn embed_all_decodes_entries_strictly_like_hm_llm() {
    // embed_all needs `index` (u64) and `embedding` on every entry: a
    // missing or negative index, or a missing vector, is a Decode error.
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"data": [{"embedding": [1.0]}]})),
        Reply::json(200, json!({"data": [{"index": 0}]})),
        Reply::json(200, json!({"data": [{"index": -1, "embedding": [1.0]}]})),
        Reply::json(200, json!({"object": "list"})),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    for _ in 0..4 {
        let err = c
            .embeddings()
            .embed_all("m", &["a"], &opts())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    }
}

#[tokio::test]
async fn first_failing_chunk_stops_the_batch() {
    let stub = StubServer::start(vec![
        Reply::json(200, response(&range(64))),
        Reply::json(200, response(&range(3))),
        Reply::json(200, response(&range(1))),
    ])
    .await;
    let texts = inputs(129);
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let err = client(&stub.base_url(), 0)
        .embeddings()
        .embed_all("m", &refs, &opts())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::CountMismatch {
                expected: 64,
                got: 3
            }
        ),
        "{err:?}"
    );
    assert_eq!(stub.requests().len(), 2, "the third chunk is never sent");
}

#[tokio::test]
async fn embed_all_honours_request_options() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, response(&[0])),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let retry_once = RequestOptions {
        max_retries: Some(1),
        ..RequestOptions::default()
    };
    let out = c
        .embeddings()
        .embed_all("m", &["a"], &retry_once)
        .await
        .unwrap();
    assert_eq!(out, vec![vec![0.0, 0.5]]);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn embed_all_admits_through_the_client_admission_gate() {
    let stub = StubServer::start(vec![
        Reply::json(200, response(&range(64))),
        Reply::json(200, response(&range(1))),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .admission(Admission::new(1, 1000).unwrap())
        .build()
        .unwrap();
    let admitted = RequestOptions {
        admit: true,
        ..RequestOptions::default()
    };
    let texts = inputs(65);
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let out = c
        .embeddings()
        .embed_all("m", &refs, &admitted)
        .await
        .unwrap();
    assert_eq!(out.len(), 65);
    assert_eq!(stub.max_concurrent(), 1);
}

#[tokio::test]
async fn validation_error_maps_to_validation() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{"loc": ["body", "input"], "msg": "too long", "type": "value_error"}]}),
    )])
    .await;
    let err = client(&stub.base_url(), 3)
        .embeddings()
        .embed_all("m", &["a"], &opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Validation { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}
