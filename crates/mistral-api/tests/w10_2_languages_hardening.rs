//! Wire-pin hardening for `TranscriptionRequest.languages` (W10-2 slice 1).
//!
//! Upstream encoding verified 2026-12-26 at encoder level against client-python
//! @ `b53a00c8`: `audiotranscriptionrequest.py` declares `languages` as
//! `Annotated[OptionalNullable[List[str]], FieldMetadata(multipart=True)]`;
//! `utils/forms.py` `serialize_multipart_form` (non-file, non-json branch) collects a
//! `List` value into `form[field_name] = [values]` under ONE field name, each item
//! stringified with `_val_to_string` (a plain `str` for strings);
//! `utils/requestbodies.py` stores that dict as `serialized_request_body.data` and
//! `basesdk.py` hands it to the HTTP client as `data=`, which encodes list-valued
//! entries as repeated same-name parts in order. The Rust builder (`build_spec` in
//! `crates/mistral-api/src/transcriptions/mod.rs`) pushes one `("languages", value)`
//! field per item in order — the identical convention, already presence-pinned by
//! `tests/w10_2.rs`; this file adds order, exact-count, stream-variant and
//! empty-vec pins. No upstream wire test exists for this encoding.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the loopback stub.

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

use futures_util::StreamExt;
use mistral_api::transcriptions::{TranscriptionFile, TranscriptionRequest};
use mistral_api::{ApiKey, Client, Nullable, RequestOptions, RetryPolicy, StreamOptions};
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

fn response_json() -> serde_json::Value {
    json!({"model": "voxtral-mini-latest", "text": "hello", "language": "en"})
}

/// Counts the `languages` multipart parts in a raw request body.
fn languages_part_count(body: &str) -> usize {
    body.matches("name=\"languages\"\r\n").count()
}

#[tokio::test]
async fn languages_parts_repeat_in_order_with_exact_count() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let mut req = TranscriptionRequest::new("voxtral-mini-latest");
    req.file = Some(TranscriptionFile::new("audio.wav", b"RIFF....".to_vec()));
    req.languages = Nullable::Value(vec!["en".to_owned(), "fr".to_owned(), "de".to_owned()]);

    client(&stub.base_url())
        .transcriptions()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/audio/transcriptions");
    let body = reqs[0].body_text();
    assert_eq!(languages_part_count(&body), 3, "{body}");
    let pos_en = body.find("name=\"languages\"\r\n\r\nen\r\n").unwrap();
    let pos_fr = body.find("name=\"languages\"\r\n\r\nfr\r\n").unwrap();
    let pos_de = body.find("name=\"languages\"\r\n\r\nde\r\n").unwrap();
    assert!(pos_en < pos_fr && pos_fr < pos_de, "order: {body}");
    assert!(
        !body.contains("name=\"language\"\r\n"),
        "no singular language part: {body}"
    );
    assert!(
        body.contains("name=\"model\"\r\n\r\nvoxtral-mini-latest\r\n"),
        "{body}"
    );
}

#[tokio::test]
async fn languages_stream_variant_repeats_parts_and_sets_stream_flag() {
    let frames: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"transcription.done\",\"data\":{\"type\":\"transcription.done\",\"model\":\"voxtral-mini-latest\",\"text\":\"Hello\",\"language\":\"en\",\"usage\":{\"total_tokens\":5}}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut req = TranscriptionRequest::new("voxtral-mini-latest");
    req.languages = Nullable::Value(vec!["en".to_owned(), "fr".to_owned()]);

    let mut stream = client(&stub.base_url())
        .transcriptions()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("transcription.done"));
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/audio/transcriptions");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    let body = reqs[0].body_text();
    assert_eq!(languages_part_count(&body), 2, "{body}");
    let pos_en = body.find("name=\"languages\"\r\n\r\nen\r\n").unwrap();
    let pos_fr = body.find("name=\"languages\"\r\n\r\nfr\r\n").unwrap();
    assert!(pos_en < pos_fr, "order: {body}");
    assert!(body.contains("name=\"stream\"\r\n\r\ntrue\r\n"), "{body}");
}

#[tokio::test]
async fn languages_empty_vec_sends_no_parts() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let mut req = TranscriptionRequest::new("voxtral-mini-latest");
    req.file = Some(TranscriptionFile::new("audio.wav", b"RIFF....".to_vec()));
    req.languages = Nullable::Value(Vec::new());

    client(&stub.base_url())
        .transcriptions()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();

    let body = stub.requests()[0].body_text();
    assert_eq!(languages_part_count(&body), 0, "{body}");
    assert!(
        body.contains("name=\"model\"\r\n\r\nvoxtral-mini-latest\r\n"),
        "{body}"
    );
}
