//! Acceptance tests for unit `api-ocr`: `POST /v1/ocr` request wire shape for
//! every document kind, lenient page decoding, open block union, error
//! mapping.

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

use mistral_api::ocr::{OcrBlock, OcrDocument, OcrPages, OcrRequest, OcrResponse, TableFormat};
use mistral_api::{ApiKey, Client, Error, RequestOptions, RetryPolicy};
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

/// A real-shaped `/v1/ocr` response (mistral-ocr-latest, one page).
fn fixture() -> Value {
    json!({
        "pages": [{
            "index": 0,
            "markdown": "# Invoice\n\n![img-0.jpeg](img-0.jpeg)\n\nTotal: 42 EUR",
            "images": [{
                "id": "img-0.jpeg",
                "top_left_x": 10, "top_left_y": 20,
                "bottom_right_x": 110, "bottom_right_y": 220,
                "image_base64": "data:image/jpeg;base64,/9j/4AAQ"
            }],
            "dimensions": {"dpi": 200, "height": 2200, "width": 1700},
            "tables": [],
            "hyperlinks": [],
            "header": null,
            "footer": null,
            "blocks": [
                {"type": "title", "content": "Invoice", "top_left_x": 1, "top_left_y": 2, "bottom_right_x": 3, "bottom_right_y": 4},
                {"type": "text", "content": "Total: 42 EUR", "top_left_x": 5, "top_left_y": 6, "bottom_right_x": 7, "bottom_right_y": 8},
                {"type": "hologram", "shimmer": 3}
            ]
        }],
        "model": "mistral-ocr-2505-completion",
        "document_annotation": null,
        "usage_info": {"pages_processed": 1, "doc_size_bytes": 24_310},
        "x_new_field": true
    })
}

#[tokio::test]
async fn process_sends_document_url_request() {
    let stub = StubServer::start(vec![Reply::json(200, fixture())]).await;
    let mut req = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::DocumentUrl {
            document_url: "https://arxiv.org/pdf/2201.04234".to_owned(),
            document_name: Some("paper.pdf".to_owned()),
        },
    );
    req.pages = Some(OcrPages::List(vec![0, 2]));
    req.include_image_base64 = Some(true);
    req.table_format = Some(TableFormat::Markdown);
    req.extra.insert("extract_header".to_owned(), json!(true));
    client(&stub.base_url(), 0)
        .ocr()
        .process(&req, &opts())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/ocr");
    assert_eq!(
        reqs[0].body.clone().unwrap(),
        json!({
            "model": "mistral-ocr-latest",
            "document": {
                "type": "document_url",
                "document_url": "https://arxiv.org/pdf/2201.04234",
                "document_name": "paper.pdf"
            },
            "pages": [0, 2],
            "include_image_base64": true,
            "table_format": "markdown",
            "extract_header": true
        })
    );
    // Key order is not part of the wire contract (no preserve_order): the
    // raw wire bytes parse to the same value as the recorded body.
    assert_eq!(
        serde_json::from_slice::<Value>(&reqs[0].body_raw).unwrap(),
        reqs[0].body.clone().unwrap()
    );
}

#[tokio::test]
async fn image_and_file_documents_and_minimal_request() {
    let stub = StubServer::start(vec![
        Reply::json(200, fixture()),
        Reply::json(200, fixture()),
    ])
    .await;
    let c = client(&stub.base_url(), 0);
    let mut image = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::ImageUrl {
            image_url: "data:image/png;base64,iVBORw==".to_owned(),
        },
    );
    image.pages = Some(OcrPages::Range("0-3".to_owned()));
    c.ocr().process(&image, &opts()).await.unwrap();
    let file = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::File {
            file_id: "f-123".to_owned(),
        },
    );
    c.ocr().process(&file, &opts()).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(
        reqs[0].body.clone().unwrap(),
        json!({
            "model": "mistral-ocr-latest",
            "document": {"type": "image_url", "image_url": "data:image/png;base64,iVBORw=="},
            "pages": "0-3"
        })
    );
    assert_eq!(
        reqs[1].body.clone().unwrap(),
        json!({"model": "mistral-ocr-latest", "document": {"type": "file", "file_id": "f-123"}})
    );
}

#[test]
fn unknown_document_kind_round_trips_unchanged() {
    let raw = json!({"type": "audio_url", "audio_url": "https://x/a.wav"});
    let doc: OcrDocument = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(doc, OcrDocument::Unknown(raw.clone()));
    assert_eq!(serde_json::to_value(&doc).unwrap(), raw);
}

#[tokio::test]
async fn process_decodes_a_real_response() {
    let stub = StubServer::start(vec![Reply::json(200, fixture())]).await;
    let resp: OcrResponse = client(&stub.base_url(), 0)
        .ocr()
        .process(
            &OcrRequest::new(
                "mistral-ocr-latest",
                OcrDocument::File {
                    file_id: "f".to_owned(),
                },
            ),
            &opts(),
        )
        .await
        .unwrap();
    assert_eq!(resp.model.as_deref(), Some("mistral-ocr-2505-completion"));
    let usage = resp.usage_info.clone().unwrap();
    assert_eq!(usage.pages_processed, Some(1));
    assert_eq!(usage.doc_size_bytes, Some(24_310));
    assert_eq!(resp.extra["x_new_field"], json!(true));
    assert_eq!(resp.document_annotation, None);

    let page = &resp.pages[0];
    assert_eq!(page.index, Some(0));
    assert!(page.markdown.as_deref().unwrap().starts_with("# Invoice"));
    let dims = page.dimensions.clone().unwrap();
    assert_eq!(
        (dims.dpi, dims.height, dims.width),
        (Some(200), Some(2200), Some(1700))
    );
    let image = &page.images[0];
    assert_eq!(image.id.as_deref(), Some("img-0.jpeg"));
    assert_eq!(image.top_left_x, Some(10));
    assert_eq!(image.bottom_right_y, Some(220));
    assert_eq!(
        image.image_base64.as_deref(),
        Some("data:image/jpeg;base64,/9j/4AAQ")
    );
    // Fields this SDK does not model are kept on the page.
    assert_eq!(page.extra["tables"], json!([]));
    assert_eq!(page.extra["hyperlinks"], json!([]));
}

#[test]
fn blocks_decode_known_kinds_and_keep_unknown_ones_whole() {
    let resp: OcrResponse = serde_json::from_value(fixture()).unwrap();
    let blocks = resp.pages[0].blocks.clone().unwrap();
    assert_eq!(blocks.len(), 3);
    let OcrBlock::Known(title) = &blocks[0] else {
        panic!("known block expected: {:?}", blocks[0]);
    };
    assert_eq!(title.kind, "title");
    assert_eq!(title.content.as_deref(), Some("Invoice"));
    assert_eq!(title.top_left_x, Some(1));
    assert_eq!(title.bottom_right_y, Some(4));
    let OcrBlock::Known(text) = &blocks[1] else {
        panic!("known block expected: {:?}", blocks[1]);
    };
    assert_eq!(text.kind, "text");
    let unknown = json!({"type": "hologram", "shimmer": 3});
    assert_eq!(blocks[2], OcrBlock::Unknown(unknown.clone()));
    assert_eq!(serde_json::to_value(&blocks[2]).unwrap(), unknown);
    assert_eq!(
        serde_json::to_value(&blocks[0]).unwrap(),
        fixture()["pages"][0]["blocks"][0]
    );
}

#[test]
fn every_documented_block_kind_is_known() {
    for kind in [
        "aside_text",
        "caption",
        "code",
        "equation",
        "footer",
        "header",
        "image",
        "list",
        "references",
        "signature",
        "table",
        "text",
        "title",
    ] {
        let block: OcrBlock =
            serde_json::from_value(json!({"type": kind, "content": "c"})).unwrap();
        assert!(matches!(block, OcrBlock::Known(_)), "{kind}: {block:?}");
    }
}

#[test]
fn response_decoding_is_lenient() {
    let empty: OcrResponse = serde_json::from_value(json!({})).unwrap();
    assert!(empty.pages.is_empty() && empty.model.is_none() && empty.usage_info.is_none());
    let sparse: OcrResponse = serde_json::from_value(json!({
        "pages": [{"dimensions": null, "images": [{}]}],
        "usage_info": {}
    }))
    .unwrap();
    assert!(sparse.pages[0].markdown.is_none());
    assert!(sparse.pages[0].dimensions.is_none());
    assert!(sparse.pages[0].blocks.is_none());
    assert!(sparse.pages[0].images[0].id.is_none());
    assert!(sparse.usage_info.unwrap().pages_processed.is_none());
}

#[test]
fn table_format_is_an_open_enum() {
    assert_eq!(
        serde_json::to_value(TableFormat::Html).unwrap(),
        json!("html")
    );
    let unknown: TableFormat = serde_json::from_value(json!("latex")).unwrap();
    assert_eq!(unknown, TableFormat::Unknown("latex".to_owned()));
    assert_eq!(serde_json::to_value(&unknown).unwrap(), json!("latex"));
}

#[tokio::test]
async fn validation_error_maps_to_validation() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{"loc": ["body", "document"], "msg": "bad document", "type": "value_error"}]}),
    )])
    .await;
    let err = client(&stub.base_url(), 3)
        .ocr()
        .process(
            &OcrRequest::new(
                "m",
                OcrDocument::File {
                    file_id: "f".to_owned(),
                },
            ),
            &opts(),
        )
        .await
        .unwrap_err();
    let Error::Validation { detail, .. } = err else {
        panic!("expected Validation, got {err:?}");
    };
    assert_eq!(detail[0].msg, "bad document");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn ocr_is_safe_and_retried_on_server_error() {
    let stub = StubServer::start(vec![
        Reply::json(500, json!({})),
        Reply::json(200, fixture()),
    ])
    .await;
    let resp = client(&stub.base_url(), 1)
        .ocr()
        .process(
            &OcrRequest::new(
                "m",
                OcrDocument::File {
                    file_id: "f".to_owned(),
                },
            ),
            &opts(),
        )
        .await
        .unwrap();
    assert_eq!(resp.pages.len(), 1);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn non_json_success_body_is_decode() {
    let stub = StubServer::start(vec![Reply::bytes(200, b"<html>".to_vec())]).await;
    let err = client(&stub.base_url(), 0)
        .ocr()
        .process(
            &OcrRequest::new(
                "m",
                OcrDocument::File {
                    file_id: "f".to_owned(),
                },
            ),
            &opts(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Decode { .. }), "{err:?}");
}
