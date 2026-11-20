//! Extra tests for unit `api-embeddings`: the rules of INTERFACE.md and the
//! wave-2 decisions that the lead's acceptance test does not cover —
//! `extra` collisions rejected before any request, the 2xx decode rules,
//! null/missing/wrong-typed leniency, request wire key order, `create`'s
//! safe idempotency, and `embed_all` chunk boundaries and per-chunk options.

#![allow(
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
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy};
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
        "id": "embd-extra",
        "object": "list",
        "model": "mistral-embed",
        "usage": {"prompt_tokens": 9, "total_tokens": 9, "completion_tokens": 0},
        "data": data
    })
}

fn inputs(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("text {i}")).collect()
}

fn refs(texts: &[String]) -> Vec<&str> {
    texts.iter().map(String::as_str).collect()
}

#[tokio::test]
async fn extra_key_naming_a_typed_field_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url());
    for key in ["model", "input", "output_dimension", "output_dtype"] {
        let mut req = EmbeddingRequest::new("mistral-embed", EmbeddingInput::One("a".to_owned()));
        req.extra.insert(key.to_owned(), json!(1));
        let err = c.embeddings().create(&req, &opts()).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "extra" }),
            "key {key}: {err:?}"
        );
    }
    assert!(stub.requests().is_empty(), "no request was sent");
}

#[tokio::test]
async fn non_json_and_non_object_2xx_bodies_are_decode_errors() {
    let stub = StubServer::start(vec![
        Reply::bytes(200, b"not json".to_vec()),
        Reply::json(200, json!([1, 2])),
        Reply::bytes(200, Vec::new()),
    ])
    .await;
    let c = client(&stub.base_url());
    let req = EmbeddingRequest::new("m", EmbeddingInput::One("a".to_owned()));
    for _ in 0..3 {
        let err = c.embeddings().create(&req, &opts()).await.unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    }
}

#[test]
fn lenient_decoding_rules_of_the_response_types() {
    // Missing and null fields decode to their defaults.
    let resp: EmbeddingResponse = serde_json::from_value(
        json!({"id": null, "object": null, "model": null, "usage": null, "data": null}),
    )
    .unwrap();
    assert!(resp.id.is_none() && resp.object.is_none() && resp.model.is_none());
    assert!(resp.usage.is_none() && resp.data.is_empty() && resp.extra.is_empty());
    // A present field of the wrong JSON type fails the decode.
    for bad in [
        json!({"id": 5}),
        json!({"model": []}),
        json!({"data": "x"}),
        json!({"data": [1]}),
        json!({"data": [{"embedding": "x"}]}),
        json!({"data": [{"index": "0"}]}),
        json!({"usage": 3}),
    ] {
        assert!(
            serde_json::from_value::<EmbeddingResponse>(bad.clone()).is_err(),
            "decodes: {bad}"
        );
    }
    // Usage keeps the transport's lenient rules inside the envelope.
    let resp: EmbeddingResponse =
        serde_json::from_value(json!({"usage": {"prompt_tokens": -1, "weird": 1}})).unwrap();
    let usage = resp.usage.unwrap();
    assert_eq!(usage.prompt_tokens, None);
    assert_eq!(usage.extra["weird"], json!(1));
    // Unknown keys survive a decode/serialise round trip, on the envelope
    // and on an entry.
    let resp: EmbeddingResponse =
        serde_json::from_value(json!({"id": "x", "zz": {"a": 1}, "data": [{"index": 0, "e": 2}]}))
            .unwrap();
    let back = serde_json::to_value(&resp).unwrap();
    assert_eq!(
        back,
        json!({"id": "x", "data": [{"index": 0, "e": 2}], "zz": {"a": 1}})
    );
}

#[test]
fn request_wire_order_optionals_and_round_trip() {
    // A minimal request serialises to exactly model + input. Key order is
    // not a contract (no preserve_order): compare the parsed value.
    let req = EmbeddingRequest::new("m", EmbeddingInput::One("solo".to_owned()));
    let text = serde_json::to_string(&req).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({"model": "m", "input": "solo"})
    );
    // Optionals are sent when set, omitted when None; extra is flattened in.
    let mut req = EmbeddingRequest::new(
        "m",
        EmbeddingInput::Many(vec!["a".to_owned(), "b".to_owned()]),
    );
    req.output_dtype = Some(OutputDtype::Ubinary);
    req.output_dimension = Some(256);
    req.extra.insert("zz".to_owned(), json!(1));
    let value = serde_json::to_value(&req).unwrap();
    assert_eq!(
        value,
        json!({"model": "m", "input": ["a", "b"], "output_dimension": 256, "output_dtype": "ubinary", "zz": 1})
    );
    // The serialised text parses back to the same keys and values.
    let text = serde_json::to_string(&req).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
    // The request round-trips through serde.
    assert_eq!(
        serde_json::from_value::<EmbeddingRequest>(value).unwrap(),
        req
    );
    // An unknown output dtype is carried verbatim both ways.
    let mut req = EmbeddingRequest::new("m", EmbeddingInput::One("a".to_owned()));
    req.output_dtype = Some(OutputDtype::Unknown("int4".to_owned()));
    let value = serde_json::to_value(&req).unwrap();
    assert_eq!(value["output_dtype"], json!("int4"));
    assert_eq!(
        serde_json::from_value::<EmbeddingRequest>(value)
            .unwrap()
            .output_dtype,
        Some(OutputDtype::Unknown("int4".to_owned()))
    );
}

#[tokio::test]
async fn create_is_safe_to_retry_on_5xx() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, response(&[0])),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .retry(RetryPolicy {
            max_retries: 1,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    let req = EmbeddingRequest::new("m", EmbeddingInput::One("a".to_owned()));
    let resp = c.embeddings().create(&req, &opts()).await.unwrap();
    assert_eq!(resp.data.len(), 1);
    assert_eq!(stub.requests().len(), 2, "the 503 was retried");
}

#[tokio::test]
async fn embed_all_of_exactly_64_sends_one_request() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        response(&(0..64).collect::<Vec<_>>()),
    )])
    .await;
    let texts = inputs(64);
    let out = client(&stub.base_url())
        .embeddings()
        .embed_all("m", &refs(&texts), &opts())
        .await
        .unwrap();
    assert_eq!(out.len(), 64);
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0].body.clone().unwrap()["input"]
            .as_array()
            .unwrap()
            .len(),
        64
    );
}

#[tokio::test]
async fn embed_all_of_65_sends_64_then_1() {
    let stub = StubServer::start(vec![
        Reply::json(200, response(&(0..64).collect::<Vec<_>>())),
        Reply::json(200, response(&[0])),
    ])
    .await;
    let texts = inputs(65);
    let out = client(&stub.base_url())
        .embeddings()
        .embed_all("m", &refs(&texts), &opts())
        .await
        .unwrap();
    assert_eq!(out.len(), 65);
    let sizes: Vec<usize> = stub
        .requests()
        .iter()
        .map(|r| r.body.as_ref().unwrap()["input"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, vec![64, 1]);
}

#[tokio::test]
async fn embed_all_passes_the_same_options_to_every_chunk() {
    // Two chunks, each answered 503 then 200: the per-call retry count
    // applies to every chunk's send.
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, response(&(0..64).collect::<Vec<_>>())),
        Reply::json(503, json!({})),
        Reply::json(200, response(&[0])),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    let retry_once = RequestOptions {
        max_retries: Some(1),
        ..RequestOptions::default()
    };
    let texts = inputs(65);
    let out = c
        .embeddings()
        .embed_all("m", &refs(&texts), &retry_once)
        .await
        .unwrap();
    assert_eq!(out.len(), 65);
    assert_eq!(stub.requests().len(), 4, "each chunk retried once");
}

#[tokio::test]
async fn embed_all_decodes_null_data_and_bad_entries_strictly() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"data": null})),
        Reply::json(200, json!({"data": [1]})),
        Reply::json(200, json!({"data": [{"index": 0, "embedding": "x"}]})),
    ])
    .await;
    let c = client(&stub.base_url());
    for _ in 0..3 {
        let err = c
            .embeddings()
            .embed_all("m", &["a"], &opts())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    }
}
