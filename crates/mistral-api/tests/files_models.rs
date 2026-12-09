//! Acceptance tests for unit `api-files-models`: `/v1/files` (multipart
//! upload, list, get, delete, download) and `/v1/models` (list, get), lenient
//! decoding, open enums and card union, unsafe-call ambiguity, error mapping.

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

use std::time::Duration;

use futures_util::StreamExt;
use mistral_api::files::{FileObject, FilePurpose, ListFiles, UploadFile};
use mistral_api::models::{ModelCard, ModelList};
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy, StreamOptions};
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

fn file_fixture() -> Value {
    json!({
        "id": "497f6eca-6276-4993-bfeb-53cbbbba6f09",
        "object": "file",
        "bytes": 13_000,
        "created_at": 1_716_963_433,
        "filename": "train.jsonl",
        "purpose": "fine-tune",
        "sample_type": "instruct",
        "num_lines": 120,
        "mimetype": "application/jsonl",
        "source": "upload",
        "signature": "d4821d2de1917341",
        "visibility": "workspace"
    })
}

fn base_card() -> Value {
    json!({
        "id": "mistral-small-latest",
        "object": "model",
        "created": 1_731_542_400,
        "owned_by": "mistralai",
        "capabilities": {
            "completion_chat": true, "function_calling": true, "completion_fim": false,
            "fine_tuning": false, "vision": true, "ocr": false, "classification": false,
            "moderation": false, "audio": false, "x_future_cap": true
        },
        "name": "mistral-small-2506",
        "description": "Our latest enterprise-grade small model.",
        "max_context_length": 131_072,
        "aliases": ["mistral-small-2506"],
        "deprecation": null,
        "deprecation_replacement_model": null,
        "default_model_temperature": 0.3,
        "type": "base"
    })
}

fn ft_card() -> Value {
    json!({
        "id": "ft:open-mistral-7b:587a6b29:20240514:7e773925",
        "object": "model",
        "created": 1_716_963_433,
        "owned_by": "org",
        "capabilities": {"completion_chat": true, "fine_tuning": false},
        "max_context_length": 32_768,
        "aliases": [],
        "job": "7e773925-0000-0000-0000-000000000000",
        "root": "open-mistral-7b",
        "archived": false,
        "type": "fine-tuned"
    })
}

// ---- files ----

#[tokio::test]
async fn upload_sends_multipart_and_decodes_the_file() {
    let stub = StubServer::start(vec![Reply::json(200, file_fixture())]).await;
    let mut upload = UploadFile::new("train.jsonl", b"{\"a\":1}\n".to_vec());
    upload.purpose = Some(FilePurpose::FineTune);
    let file: FileObject = client(&stub.base_url(), 0)
        .files()
        .upload(upload, &opts())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/files");
    let ct = reqs[0].header("content-type").unwrap();
    assert!(ct.starts_with("multipart/form-data; boundary="), "{ct}");
    let body = reqs[0].body_text();
    assert!(
        body.contains("content-disposition: form-data; name=\"purpose\"\r\n\r\nfine-tune\r\n"),
        "{body}"
    );
    assert!(
        body.contains("name=\"file\"; filename=\"train.jsonl\"\r\n"),
        "{body}"
    );
    assert!(body.contains("\r\n\r\n{\"a\":1}\n\r\n--"), "{body}");
    assert!(
        body.find("name=\"purpose\"").unwrap() < body.find("name=\"file\"").unwrap(),
        "fields precede the file part: {body}"
    );

    assert_eq!(
        file.id.as_deref(),
        Some("497f6eca-6276-4993-bfeb-53cbbbba6f09")
    );
    assert_eq!(file.bytes, Some(13_000));
    assert_eq!(file.filename.as_deref(), Some("train.jsonl"));
    assert_eq!(file.purpose, Some(FilePurpose::FineTune));
    assert_eq!(file.created_at, Some(1_716_963_433));
    assert_eq!(file.num_lines, Some(120));
    assert_eq!(file.extra["signature"], json!("d4821d2de1917341"));
}

#[tokio::test]
async fn upload_without_purpose_sends_only_the_file_part() {
    let stub = StubServer::start(vec![Reply::json(200, file_fixture())]).await;
    client(&stub.base_url(), 0)
        .files()
        .upload(UploadFile::new("doc.pdf", b"%PDF".to_vec()), &opts())
        .await
        .unwrap();
    let body = stub.requests()[0].body_text();
    assert_eq!(body.matches("content-disposition").count(), 1, "{body}");
}

#[tokio::test]
async fn upload_is_unsafe_a_5xx_is_ambiguous_and_never_retried() {
    let stub = StubServer::start(vec![
        Reply::json(502, json!({})),
        Reply::json(200, file_fixture()),
    ])
    .await;
    let err = client(&stub.base_url(), 3)
        .files()
        .upload(UploadFile::new("a.txt", b"a".to_vec()), &opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert!(!err.is_transient());
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn list_sends_query_and_decodes() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"object": "list", "data": [file_fixture()], "total": 1}),
        ),
        Reply::json(200, json!({"data": []})),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let list = c
        .files()
        .list(
            &ListFiles {
                page: Some(2),
                page_size: Some(10),
                purpose: Some(FilePurpose::Ocr),
                ..ListFiles::default()
            },
            &opts(),
        )
        .await
        .unwrap();
    assert_eq!(list.total, Some(1));
    assert_eq!(list.object.as_deref(), Some("list"));
    assert_eq!(list.data[0].filename.as_deref(), Some("train.jsonl"));
    c.files()
        .list(&ListFiles::default(), &opts())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/files?page=2&page_size=10&purpose=ocr");
    assert_eq!(reqs[1].path, "/v1/files");
}

#[tokio::test]
async fn get_percent_encodes_the_id() {
    let stub = StubServer::start(vec![Reply::json(200, file_fixture())]).await;
    client(&stub.base_url(), 0)
        .files()
        .get("a/b c", &opts())
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/files/a%2Fb%20c");
}

#[tokio::test]
async fn delete_decodes_and_is_unsafe() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"id": "f1", "object": "file", "deleted": true})),
        Reply::json(500, json!({})),
    ])
    .await;
    let c = client(&stub.base_url(), 3);
    let deleted = c.files().delete("f1", &opts()).await.unwrap();
    assert_eq!(deleted.id.as_deref(), Some("f1"));
    assert_eq!(deleted.deleted, Some(true));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "DELETE");
    assert_eq!(reqs[0].path, "/v1/files/f1");

    let err = c.files().delete("f1", &opts()).await.unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 2, "never retried");
}

#[tokio::test]
async fn download_streams_the_content_bytes() {
    let stub = StubServer::start(vec![Reply::chunks(
        200,
        vec![b"line1\n".to_vec(), b"line2\n".to_vec()],
    )])
    .await;
    let mut stream = client(&stub.base_url(), 0)
        .files()
        .download("f1", &StreamOptions::default())
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    let mut got = Vec::new();
    while let Some(chunk) = stream.next().await {
        got.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(got, b"line1\nline2\n");
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/files/f1/content");
}

#[test]
fn file_decoding_is_lenient_and_purpose_is_open() {
    let empty: FileObject = serde_json::from_value(json!({})).unwrap();
    assert!(empty.id.is_none() && empty.bytes.is_none() && empty.purpose.is_none());
    for (purpose, wire) in [
        (FilePurpose::FineTune, "fine-tune"),
        (FilePurpose::Batch, "batch"),
        (FilePurpose::Ocr, "ocr"),
    ] {
        assert_eq!(serde_json::to_value(&purpose).unwrap(), json!(wire));
        assert_eq!(
            serde_json::from_value::<FilePurpose>(json!(wire)).unwrap(),
            purpose
        );
    }
    let unknown: FilePurpose = serde_json::from_value(json!("audio")).unwrap();
    assert_eq!(unknown, FilePurpose::Unknown("audio".to_owned()));
    assert_eq!(serde_json::to_value(&unknown).unwrap(), json!("audio"));
}

#[tokio::test]
async fn files_validation_error_maps_to_validation() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{"loc": ["query", "page_size"], "msg": "too big", "type": "less_than_equal"}]}),
    )])
    .await;
    let err = client(&stub.base_url(), 3)
        .files()
        .list(&ListFiles::default(), &opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Validation { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

// ---- models ----

#[tokio::test]
async fn models_list_decodes_base_fine_tuned_and_unknown_cards() {
    let alien = json!({"id": "x", "type": "distilled", "teacher": "y"});
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "list", "data": [base_card(), ft_card(), alien]}),
    )])
    .await;
    let list: ModelList = client(&stub.base_url(), 0)
        .models()
        .list(&opts())
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/models");
    assert_eq!(list.object.as_deref(), Some("list"));
    assert_eq!(list.data.len(), 3);

    let ModelCard::Base(base) = &list.data[0] else {
        panic!("base card expected: {:?}", list.data[0]);
    };
    assert_eq!(base.id.as_deref(), Some("mistral-small-latest"));
    assert_eq!(base.max_context_length, Some(131_072));
    assert_eq!(base.aliases, vec!["mistral-small-2506".to_owned()]);
    assert_eq!(base.default_model_temperature, Some(0.3));
    let caps = base.capabilities.clone().unwrap();
    assert_eq!(caps.completion_chat, Some(true));
    assert_eq!(caps.vision, Some(true));
    assert_eq!(caps.ocr, Some(false));
    assert_eq!(caps.extra["x_future_cap"], json!(true));

    let ModelCard::FineTuned(ft) = &list.data[1] else {
        panic!("fine-tuned card expected: {:?}", list.data[1]);
    };
    assert_eq!(ft.root.as_deref(), Some("open-mistral-7b"));
    assert_eq!(ft.archived, Some(false));
    assert_eq!(
        ft.job.as_deref(),
        Some("7e773925-0000-0000-0000-000000000000")
    );

    assert_eq!(
        list.data[2],
        ModelCard::Unknown(json!({"id": "x", "type": "distilled", "teacher": "y"}))
    );
    assert_eq!(list.data[0].id(), Some("mistral-small-latest"));
    assert_eq!(list.data[2].id(), Some("x"));
}

#[test]
fn unknown_cards_round_trip_unchanged_and_known_cards_keep_their_tag() {
    let alien = json!({"type": "new", "id": "n", "z": [1]});
    let parsed: ModelCard = serde_json::from_value(alien.clone()).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), alien);
    for (card, tag) in [(base_card(), "base"), (ft_card(), "fine-tuned")] {
        let parsed: ModelCard = serde_json::from_value(card.clone()).unwrap();
        let out = serde_json::to_value(&parsed).unwrap();
        assert_eq!(out["type"], json!(tag));
        assert_eq!(out["id"], card["id"]);
        assert_eq!(out["capabilities"]["completion_chat"], json!(true));
        let again: ModelCard = serde_json::from_value(out).unwrap();
        assert_eq!(again, parsed);
    }
}

#[tokio::test]
async fn models_get_percent_encodes_and_decodes_the_card() {
    let stub = StubServer::start(vec![Reply::json(200, ft_card())]).await;
    let card = client(&stub.base_url(), 0)
        .models()
        .get("my model/v1", &opts())
        .await
        .unwrap();
    assert!(matches!(card, ModelCard::FineTuned(_)), "{card:?}");
    assert_eq!(stub.requests()[0].path, "/v1/models/my%20model%2Fv1");
}

#[test]
fn model_list_decoding_is_lenient() {
    let empty: ModelList = serde_json::from_value(json!({})).unwrap();
    assert!(empty.data.is_empty() && empty.object.is_none());
    let sparse: ModelCard = serde_json::from_value(json!({"type": "base"})).unwrap();
    let ModelCard::Base(base) = sparse else {
        panic!("base expected");
    };
    assert!(base.id.is_none() && base.capabilities.is_none() && base.aliases.is_empty());
    let untyped: ModelCard = serde_json::from_value(json!({"id": "legacy"})).unwrap();
    assert_eq!(untyped, ModelCard::Unknown(json!({"id": "legacy"})));
}

#[tokio::test]
async fn models_404_is_api_error() {
    let stub = StubServer::start(vec![Reply::json(
        404,
        json!({"message": "model not found"}),
    )])
    .await;
    let err = client(&stub.base_url(), 3)
        .models()
        .get("nope", &opts())
        .await
        .unwrap_err();
    let Error::Api { status, body } = err else {
        panic!("expected Api, got {err:?}");
    };
    assert_eq!(status, 404);
    assert!(body.contains("model not found"), "{body}");
}
