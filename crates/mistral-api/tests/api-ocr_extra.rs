//! Extra tests for unit `api-ocr`: `extra` collisions, the full wire key
//! order, `OcrDocument`/`OcrBlock` never-fail decoding and round trips,
//! `OcrPages` and `TableFormat`, the lenient-decode error cases (wrong-typed
//! present fields) and non-object success bodies the acceptance test does
//! not cover. Loopback stub server only, no real waits.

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

use mistral_api::ocr::{
    OcrBlock, OcrDocument, OcrPages, OcrRequest, OcrResponse, OcrTextBlock, TableFormat,
};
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

fn file_request() -> OcrRequest {
    OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::File {
            file_id: "f-123".to_owned(),
        },
    )
}

fn pos(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} not in {haystack}"))
}

#[tokio::test]
async fn extra_key_naming_a_typed_field_is_invalid_before_any_request() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    for key in [
        "model",
        "document",
        "pages",
        "include_image_base64",
        "table_format",
    ] {
        let mut req = file_request();
        req.extra.insert(key.to_owned(), json!(1));
        let err = client(&stub.base_url())
            .ocr()
            .process(&req, &opts())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "extra" }),
            "{key}: {err:?}"
        );
    }
    assert!(stub.requests().is_empty(), "no request may be sent");
}

#[tokio::test]
async fn wire_key_order_is_model_document_then_optionals_then_extra() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let mut req = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::DocumentUrl {
            document_url: "https://x/d.pdf".to_owned(),
            document_name: None,
        },
    );
    req.pages = Some(OcrPages::List(vec![0, 2]));
    req.include_image_base64 = Some(true);
    req.table_format = Some(TableFormat::Html);
    req.extra.insert("extract_header".to_owned(), json!(true));
    client(&stub.base_url())
        .ocr()
        .process(&req, &opts())
        .await
        .unwrap();

    let body = stub.requests()[0].body_text();
    let model = pos(&body, "\"model\"");
    let document = pos(&body, "\"document\"");
    let pages = pos(&body, "\"pages\"");
    let include = pos(&body, "\"include_image_base64\"");
    let table = pos(&body, "\"table_format\"");
    let extra = pos(&body, "\"extract_header\"");
    assert!(
        model < document && document < pages && pages < include && include < table && table < extra,
        "{body}"
    );
    // document_name is omitted when None.
    assert!(!body.contains("document_name"), "{body}");
    assert_eq!(
        stub.requests()[0].body.clone().unwrap(),
        json!({
            "model": "mistral-ocr-latest",
            "document": {"type": "document_url", "document_url": "https://x/d.pdf"},
            "pages": [0, 2],
            "include_image_base64": true,
            "table_format": "html",
            "extract_header": true
        })
    );
}

#[test]
fn known_documents_round_trip_to_their_wire_shape() {
    let url = OcrDocument::DocumentUrl {
        document_url: "https://x/d.pdf".to_owned(),
        document_name: Some("d.pdf".to_owned()),
    };
    assert_eq!(
        serde_json::to_value(&url).unwrap(),
        json!({"type": "document_url", "document_url": "https://x/d.pdf", "document_name": "d.pdf"})
    );
    let url_no_name = OcrDocument::DocumentUrl {
        document_url: "https://x/d.pdf".to_owned(),
        document_name: None,
    };
    assert_eq!(
        serde_json::to_value(&url_no_name).unwrap(),
        json!({"type": "document_url", "document_url": "https://x/d.pdf"})
    );
    let image = OcrDocument::ImageUrl {
        image_url: "data:image/png;base64,iVBORw==".to_owned(),
    };
    assert_eq!(
        serde_json::to_value(&image).unwrap(),
        json!({"type": "image_url", "image_url": "data:image/png;base64,iVBORw=="})
    );
    let file = OcrDocument::File {
        file_id: "f-123".to_owned(),
    };
    assert_eq!(
        serde_json::to_value(&file).unwrap(),
        json!({"type": "file", "file_id": "f-123"})
    );
    // And each decodes back to the same variant.
    for value in [
        serde_json::to_value(&url).unwrap(),
        serde_json::to_value(&url_no_name).unwrap(),
        serde_json::to_value(&image).unwrap(),
        serde_json::to_value(&file).unwrap(),
    ] {
        let doc: OcrDocument = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&doc).unwrap(), value);
    }
}

#[test]
fn document_decoding_never_fails_and_falls_back_to_unknown() {
    let unknowns = [
        json!(null),
        json!("document_url"),
        json!([{"type": "file", "file_id": "f"}]),
        json!({}),
        json!({"document_url": "https://x"}),
        json!({"type": 7}),
        json!({"type": "audio_url", "audio_url": "https://x/a.wav"}),
        json!({"type": "document_url"}),
        json!({"type": "document_url", "document_url": 5}),
        json!({"type": "document_url", "document_url": "https://x", "document_name": 3}),
        json!({"type": "image_url"}),
        json!({"type": "image_url", "image_url": null}),
        json!({"type": "file"}),
        json!({"type": "file", "file_id": ["f"]}),
    ];
    for raw in unknowns {
        let doc: OcrDocument = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(doc, OcrDocument::Unknown(raw.clone()), "{raw}");
        assert_eq!(serde_json::to_value(&doc).unwrap(), raw, "{raw}");
    }
    // A known type with fields beyond the variant decodes as the known
    // variant; the extra fields are dropped.
    let raw = json!({"type": "file", "file_id": "f", "extra_chunk_field": true});
    let doc: OcrDocument = serde_json::from_value(raw).unwrap();
    assert_eq!(
        doc,
        OcrDocument::File {
            file_id: "f".to_owned()
        }
    );
    assert_eq!(
        serde_json::to_value(&doc).unwrap(),
        json!({"type": "file", "file_id": "f"})
    );
    // A null optional field on a known type is fine.
    let doc: OcrDocument = serde_json::from_value(
        json!({"type": "document_url", "document_url": "https://x", "document_name": null}),
    )
    .unwrap();
    assert_eq!(
        doc,
        OcrDocument::DocumentUrl {
            document_url: "https://x".to_owned(),
            document_name: None
        }
    );
}

#[test]
fn pages_and_table_format_round_trip() {
    assert_eq!(
        serde_json::to_value(OcrPages::List(vec![0, 2])).unwrap(),
        json!([0, 2])
    );
    assert_eq!(
        serde_json::to_value(OcrPages::Range("0-3".to_owned())).unwrap(),
        json!("0-3")
    );
    let list: OcrPages = serde_json::from_value(json!([0, 2])).unwrap();
    assert_eq!(list, OcrPages::List(vec![0, 2]));
    let range: OcrPages = serde_json::from_value(json!("0-3")).unwrap();
    assert_eq!(range, OcrPages::Range("0-3".to_owned()));
    assert_eq!(
        serde_json::to_value(TableFormat::Markdown).unwrap(),
        json!("markdown")
    );
}

#[test]
fn blocks_fall_back_to_unknown_and_drop_explicit_nulls() {
    let unknowns = [
        json!(null),
        json!("text"),
        json!({}),
        json!({"content": "c"}),
        json!({"type": 7, "content": "c"}),
        json!({"type": "hologram", "shimmer": 3}),
        // A known kind with a wrong-typed field keeps the whole object.
        json!({"type": "text", "content": 5}),
        json!({"type": "text", "top_left_x": "1"}),
    ];
    for raw in unknowns {
        let block: OcrBlock = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(block, OcrBlock::Unknown(raw.clone()), "{raw}");
        assert_eq!(serde_json::to_value(&block).unwrap(), raw, "{raw}");
    }
    // Explicit nulls on a known block are dropped on re-serialisation.
    let raw = json!({"type": "text", "content": null, "top_left_x": null, "bottom_right_y": 4});
    let block: OcrBlock = serde_json::from_value(raw).unwrap();
    let OcrBlock::Known(known) = &block else {
        panic!("known block expected: {block:?}");
    };
    assert_eq!(known.kind, "text");
    assert_eq!(known.content, None);
    assert_eq!(known.top_left_x, None);
    assert_eq!(known.bottom_right_y, Some(4));
    assert_eq!(
        serde_json::to_value(&block).unwrap(),
        json!({"type": "text", "bottom_right_y": 4})
    );
    // Unknown keys of a known block are kept and round-trip.
    let raw = json!({"type": "code", "content": "x=1", "confidence_scores": {"word": [0.9]}});
    let block: OcrBlock = serde_json::from_value(raw.clone()).unwrap();
    let OcrBlock::Known(known) = &block else {
        panic!("known block expected: {block:?}");
    };
    assert_eq!(
        known.extra.get("confidence_scores"),
        Some(&json!({"word": [0.9]}))
    );
    assert_eq!(serde_json::to_value(&block).unwrap(), raw);
}

#[test]
fn known_text_block_fields_decode() {
    let raw = json!({
        "type": "table",
        "content": "| a |",
        "top_left_x": 1,
        "top_left_y": 2,
        "bottom_right_x": 3,
        "bottom_right_y": 4
    });
    let block: OcrBlock = serde_json::from_value(raw.clone()).unwrap();
    let OcrBlock::Known(OcrTextBlock {
        kind,
        content,
        top_left_x,
        top_left_y,
        bottom_right_x,
        bottom_right_y,
        extra,
    }) = &block
    else {
        panic!("known block expected: {block:?}");
    };
    assert_eq!(kind, "table");
    assert_eq!(content.as_deref(), Some("| a |"));
    assert_eq!(
        (*top_left_x, *top_left_y, *bottom_right_x, *bottom_right_y),
        (Some(1), Some(2), Some(3), Some(4))
    );
    assert!(extra.is_empty());
    assert_eq!(serde_json::to_value(&block).unwrap(), raw);
}

#[test]
fn response_decode_fails_on_wrong_typed_present_fields() {
    for bad in [
        json!({"pages": 5}),
        json!({"pages": [{"images": 5}]}),
        json!({"model": 5}),
        json!({"usage_info": 5}),
        json!({"usage_info": {"pages_processed": "1"}}),
        json!({"pages": [{"dimensions": 5}]}),
        json!({"pages": [{"images": [{"top_left_x": "1"}]}]}),
    ] {
        assert!(
            serde_json::from_value::<OcrResponse>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn response_decode_is_lenient_on_missing_and_null_fields() {
    let resp: OcrResponse = serde_json::from_value(json!({
        "pages": null,
        "model": null,
        "usage_info": null,
        "document_annotation": null,
        "pages_extra_probe": [1]
    }))
    .unwrap();
    assert!(resp.pages.is_empty());
    assert!(
        resp.model.is_none() && resp.usage_info.is_none() && resp.document_annotation.is_none()
    );
    assert_eq!(resp.extra["pages_extra_probe"], json!([1]));

    let resp: OcrResponse = serde_json::from_value(json!({
        "pages": [{"images": null, "blocks": null, "dimensions": null}],
        "document_annotation": "ann"
    }))
    .unwrap();
    assert!(resp.pages[0].images.is_empty());
    assert!(resp.pages[0].blocks.is_none() && resp.pages[0].dimensions.is_none());
    assert_eq!(resp.document_annotation.as_deref(), Some("ann"));
}

#[test]
fn nested_response_structs_keep_unknown_keys_in_extra() {
    let resp: OcrResponse = serde_json::from_value(json!({
        "pages": [{
            "dimensions": {"dpi": 200, "height": 2200, "width": 1700, "color_space": "rgb"},
            "images": [{"id": "img-0", "image_annotation": "a caption"}]
        }],
        "usage_info": {"pages_processed": 1, "doc_size_bytes": 24310, "extra_usage": true}
    }))
    .unwrap();
    let dims = resp.pages[0].dimensions.clone().unwrap();
    assert_eq!(
        (dims.dpi, dims.height, dims.width),
        (Some(200), Some(2200), Some(1700))
    );
    assert_eq!(dims.extra["color_space"], json!("rgb"));
    assert_eq!(
        resp.pages[0].images[0].extra["image_annotation"],
        json!("a caption")
    );
    let usage = resp.usage_info.clone().unwrap();
    assert_eq!(usage.extra["extra_usage"], json!(true));
}

#[tokio::test]
async fn non_object_json_success_body_is_decode() {
    for body in [json!([1, 2]), json!("text"), json!(5), json!(null)] {
        let stub = StubServer::start(vec![Reply::json(200, body.clone())]).await;
        let err = client(&stub.base_url())
            .ocr()
            .process(&file_request(), &opts())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Decode { .. }), "{body}: {err:?}");
    }
}

#[tokio::test]
async fn empty_object_response_decodes() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let resp = client(&stub.base_url())
        .ocr()
        .process(&file_request(), &opts())
        .await
        .unwrap();
    assert!(resp.pages.is_empty() && resp.model.is_none() && resp.usage_info.is_none());
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/ocr");
    let body: Value = reqs[0].body.clone().unwrap();
    assert_eq!(
        body,
        json!({"model": "mistral-ocr-latest", "document": {"type": "file", "file_id": "f-123"}})
    );
}
