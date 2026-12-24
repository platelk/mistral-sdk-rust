//! Extra tests for unit `api-files-models`: the rules of INTERFACE.md and the
//! wave-2/round-3 decisions that the lead's acceptance test does not cover —
//! id validation and percent-encoding (`:` and `@` encoded), `file_name`
//! validation before any request and its precedence over option validation,
//! the multipart file part's content type, query building, `download`'s raw
//! stream whatever the content type and its error mapping, the lenient
//! decode rules (null/missing/wrong-typed/non-object 2xx bodies), and the
//! never-fail `ModelCard` union.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use futures_util::StreamExt;
use mistral_api::files::{FileList, FileObject, FilePurpose, ListFiles, UploadFile};
use mistral_api::models::{BaseModelCard, ModelCard, ModelList};
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy, StreamOptions};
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

fn file_fixture() -> Value {
    json!({
        "id": "f1",
        "object": "file",
        "bytes": 3,
        "created_at": 1_716_963_433,
        "filename": "a.txt",
        "purpose": "fine-tune"
    })
}

// ---- id validation and percent-encoding (WAVE2 item 4: `:` and `@` are encoded) ----

#[tokio::test(start_paused = true)]
async fn colon_and_at_are_percent_encoded() {
    let stub = StubServer::start(vec![Reply::json(200, file_fixture())]).await;
    client(&stub.base_url())
        .files()
        .get("a:b@c~d", &opts())
        .await
        .unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/files/a%3Ab%40c~d");
}

#[tokio::test(start_paused = true)]
async fn empty_dot_and_dotdot_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url());
    for id in ["", ".", ".."] {
        let err = c.files().get(id, &opts()).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{id} -> {err:?}"
        );
        let err = c.files().delete(id, &opts()).await.unwrap_err();
        assert!(matches!(err, Error::InvalidConfig { field: "id" }), "{id}");
        let err = c
            .files()
            .download(id, &StreamOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::InvalidConfig { field: "id" }), "{id}");
        let err = c.models().get(id, &opts()).await.unwrap_err();
        assert!(matches!(err, Error::InvalidConfig { field: "id" }), "{id}");
    }
    assert_eq!(stub.requests().len(), 0, "no request was sent");
}

#[tokio::test(start_paused = true)]
async fn endpoint_validation_wins_over_option_validation() {
    // A per-call `max_retries` over the limit would fail inside `send` with
    // field "max_retries"; the endpoint's id error is reported first.
    let stub = StubServer::start(vec![]).await;
    let bad_opts = RequestOptions {
        max_retries: Some(99),
        ..RequestOptions::default()
    };
    let err = client(&stub.base_url())
        .files()
        .get("..", &bad_opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "id" }),
        "{err:?}"
    );
    let mut upload = UploadFile::new("a\"b", b"a".to_vec());
    upload.purpose = Some(FilePurpose::Batch);
    let err = client(&stub.base_url())
        .files()
        .upload(upload, &bad_opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "file_name" }),
        "{err:?}"
    );
    assert_eq!(stub.requests().len(), 0);
}

// ---- upload: file_name validation, multipart file part ----

#[tokio::test(start_paused = true)]
async fn file_name_with_quote_cr_or_lf_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url());
    for name in ["a\"b", "a\rb", "a\nb"] {
        let err = c
            .files()
            .upload(UploadFile::new(name, b"x".to_vec()), &opts())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "file_name" }),
            "{name} -> {err:?}"
        );
    }
    assert_eq!(stub.requests().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_file_part_carries_octet_stream_and_an_unknown_purpose_is_verbatim() {
    let stub = StubServer::start(vec![Reply::json(200, file_fixture())]).await;
    let mut upload = UploadFile::new("a.txt", b"hi".to_vec());
    upload.purpose = Some(FilePurpose::Unknown("vision".to_owned()));
    client(&stub.base_url())
        .files()
        .upload(upload, &opts())
        .await
        .unwrap();
    let req = &stub.requests()[0];
    let body = req.body_text();
    assert!(
        body.contains(
            "name=\"file\"; filename=\"a.txt\"\r\ncontent-type: application/octet-stream\r\n\r\n"
        ),
        "{body}"
    );
    assert!(
        body.contains("name=\"purpose\"\r\n\r\nvision\r\n"),
        "{body}"
    );
}

// ---- list query building ----

#[tokio::test(start_paused = true)]
async fn list_sends_each_query_param_only_when_some() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"data": []})),
        Reply::json(200, json!({"data": []})),
        Reply::json(200, json!({"data": []})),
    ])
    .await;
    let c = client(&stub.base_url());
    c.files()
        .list(
            &ListFiles {
                purpose: Some(FilePurpose::Batch),
                ..ListFiles::default()
            },
            &opts(),
        )
        .await
        .unwrap();
    c.files()
        .list(
            &ListFiles {
                page: Some(0),
                ..ListFiles::default()
            },
            &opts(),
        )
        .await
        .unwrap();
    c.files()
        .list(
            &ListFiles {
                page_size: Some(50),
                ..ListFiles::default()
            },
            &opts(),
        )
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/files?purpose=batch");
    assert_eq!(reqs[1].path, "/v1/files?page=0");
    assert_eq!(reqs[2].path, "/v1/files?page_size=50");
}

// ---- download: raw bytes whatever the content type, error mapping ----

#[tokio::test(start_paused = true)]
async fn download_returns_raw_bytes_for_a_non_json_content_type() {
    let stub = StubServer::start(vec![
        Reply::bytes(200, b"\x00\x01not json".to_vec())
            .with_header("content-type", "application/octet-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .files()
        .download("f1", &StreamOptions::default())
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    let mut got = Vec::new();
    while let Some(chunk) = stream.next().await {
        got.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(got, b"\x00\x01not json");
    assert_eq!(stub.requests()[0].path, "/v1/files/f1/content");
}

#[tokio::test(start_paused = true)]
async fn download_maps_non_2xx_like_send() {
    let stub = StubServer::start(vec![
        Reply::json(404, json!({"message": "no such file"})),
        Reply::json(
            422,
            json!({"detail": [{"loc": ["path", "file_id"], "msg": "bad", "type": "value_error"}]}),
        ),
    ])
    .await;
    let c = client(&stub.base_url());
    let err = c
        .files()
        .download("nope", &StreamOptions::default())
        .await
        .unwrap_err();
    let Error::Api { status, body } = err else {
        panic!("expected Api, got {err:?}");
    };
    assert_eq!(status, 404);
    assert!(body.contains("no such file"), "{body}");
    let err = c
        .files()
        .download("nope", &StreamOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Validation { .. }), "{err:?}");
}

// ---- lenient decode rules (round-3 item 21) ----

#[tokio::test(start_paused = true)]
async fn a_wrong_typed_or_non_object_2xx_body_is_a_decode_error() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"total": "many"})),
        Reply::bytes(200, b"[1, 2]".to_vec()),
        Reply::bytes(200, b"not json".to_vec()),
    ])
    .await;
    let c = client(&stub.base_url());
    for _ in 0..3 {
        let err = c
            .files()
            .list(&ListFiles::default(), &opts())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{err:?}");
    }
}

#[test]
fn null_and_missing_fields_decode_to_defaults() {
    let file: FileObject = serde_json::from_value(json!({
        "id": null,
        "bytes": null,
        "purpose": null,
        "filename": "a.txt"
    }))
    .unwrap();
    assert!(file.id.is_none() && file.bytes.is_none() && file.purpose.is_none());
    assert_eq!(file.filename.as_deref(), Some("a.txt"));
    let list: FileList = serde_json::from_value(json!({"data": null, "total": null})).unwrap();
    assert!(list.data.is_empty() && list.total.is_none());
    let empty: FileList = serde_json::from_value(json!({})).unwrap();
    assert!(empty.data.is_empty() && empty.object.is_none() && empty.extra.is_empty());
}

// ---- ModelCard union: never fails, falls back to Unknown ----

#[test]
fn a_known_type_with_wrong_typed_fields_falls_back_to_unknown() {
    let alien = json!({"type": "base", "id": "m", "created": "soon"});
    let card: ModelCard = serde_json::from_value(alien.clone()).unwrap();
    assert_eq!(card, ModelCard::Unknown(alien.clone()));
    assert_eq!(serde_json::to_value(&card).unwrap(), alien);

    let bad_caps = json!({"type": "fine-tuned", "capabilities": {"vision": "yes"}});
    let card: ModelCard = serde_json::from_value(bad_caps.clone()).unwrap();
    assert_eq!(card, ModelCard::Unknown(bad_caps));

    let not_an_object: ModelCard = serde_json::from_value(json!(5)).unwrap();
    assert_eq!(not_an_object, ModelCard::Unknown(json!(5)));
    assert_eq!(not_an_object.id(), None);
}

#[test]
fn known_cards_keep_their_tag_and_unmodelled_fields_land_in_extra() {
    let card = json!({
        "type": "base",
        "id": "m",
        "deprecation": null,
        "internal": true,
        "x_future": true,
        "aliases": null
    });
    let parsed: ModelCard = serde_json::from_value(card).unwrap();
    let ModelCard::Base(base) = &parsed else {
        panic!("base expected: {parsed:?}");
    };
    assert!(base.deprecation.is_none());
    assert!(base.aliases.is_empty());
    // `internal` is a typed field since W10-2; only genuinely unmodelled
    // keys land in `extra`.
    assert_eq!(base.internal, Some(true));
    assert_eq!(base.extra["x_future"], json!(true));
    let out = serde_json::to_value(&parsed).unwrap();
    assert_eq!(out["type"], json!("base"));
    assert_eq!(out["id"], json!("m"));
    assert_eq!(out["internal"], json!(true));
    assert_eq!(out["x_future"], json!(true));
    let again: ModelCard = serde_json::from_value(out).unwrap();
    assert_eq!(again, parsed);

    let ft = json!({"type": "fine-tuned", "id": "ft:m", "archived": true});
    let parsed: ModelCard = serde_json::from_value(ft).unwrap();
    let out = serde_json::to_value(&parsed).unwrap();
    assert_eq!(out["type"], json!("fine-tuned"));
    assert_eq!(out["archived"], json!(true));

    // A standalone BaseModelCard decodes leniently too.
    let base: BaseModelCard = serde_json::from_value(json!({"id": "x"})).unwrap();
    assert_eq!(base.id.as_deref(), Some("x"));
    let empty: ModelList = serde_json::from_value(json!({"data": []})).unwrap();
    assert!(empty.data.is_empty() && empty.object.is_none());
}

#[test]
fn model_card_resolved_id_covers_base_fine_tuned_and_unknown_variants() {
    let base_alias: ModelCard = serde_json::from_value(json!({
        "type": "base",
        "id": "mistral-large-latest",
        "name": "mistral-large-2512",
        "aliases": ["mistral-large-2512"]
    }))
    .unwrap();
    assert_eq!(base_alias.name(), Some("mistral-large-2512"));
    assert_eq!(base_alias.resolved_id(), Some("mistral-large-2512"));

    let base_self: ModelCard = serde_json::from_value(json!({
        "type": "base",
        "id": "mistral-small-2506",
        "name": "mistral-small-2506",
        "aliases": ["mistral-small-latest"]
    }))
    .unwrap();
    assert_eq!(base_self.resolved_id(), Some("mistral-small-2506"));

    let display_title: ModelCard = serde_json::from_value(json!({
        "type": "base",
        "id": "voxtral-mini-2507",
        "name": "Voxtral Mini",
        "aliases": []
    }))
    .unwrap();
    assert_eq!(display_title.resolved_id(), None);

    let untagged: ModelCard = serde_json::from_value(json!({
        "id": "codestral-latest",
        "name": "codestral-2508",
        "aliases": ["codestral-2508", "mistral-code-latest"]
    }))
    .unwrap();
    assert!(matches!(untagged, ModelCard::Unknown(_)));
    assert_eq!(untagged.resolved_id(), Some("codestral-2508"));
}
