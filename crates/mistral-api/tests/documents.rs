//! Acceptance tests for library documents
//! (`/v1/libraries/{library_id}/documents*`) against a stub server.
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

use mistral_api::documents::{
    Document, DocumentUpload, GetTextContentQuery, ListDocuments, ProcessStatus,
    UpdateDocumentRequest,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Map, Value, json};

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
async fn all_eleven_endpoints_decode_and_send_the_right_wire() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "pagination": {"page": 1, "total": 1},
            "data": [{"id": "d1", "library_id": "lib1", "name": "a.pdf", "process_status": "done", "weird": 1}]
        })),
        Reply::json(200, json!({"id": "d2", "name": "b.pdf", "process_status": "in_progress"})),
        Reply::json(200, json!({"id": "d 1", "name": "a.pdf", "process_status": "weird-status"})),
        Reply::json(200, json!({"id": "d1", "name": "renamed", "attributes": {"k": "v"}})),
        Reply::json(200, json!({"id": "d1", "name": "renamed-put"})),
        Reply::json(200, json!({"id": "d1", "name": "gone"})),
        Reply::json(200, json!({"text": "hello world", "weird": 2})),
        Reply::json(200, json!({"document_id": "d1", "process_status": "done", "processing_status": "DONE"})),
        Reply::json(200, json!({"url": "https://signed.example/d1"})),
        Reply::json(200, json!({"url": "https://signed.example/d1.txt"})),
        Reply::json(200, json!({"id": "d1", "process_status": "todo"})),
        Reply::bytes(204, vec![]),
    ])
    .await;
    let c = client(&stub.base_url());
    let docs = c.documents();
    let opts = RequestOptions::default();

    let page = docs
        .list(
            "lib 1",
            &ListDocuments {
                search: Nullable::Value("a".to_owned()),
                page_size: Some(5),
                page: Some(1),
                filters_attributes: Nullable::Value("k=v".to_owned()),
                sort_by: Some("created_at".to_owned()),
                sort_order: Some("desc".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(page.data.len(), 1);
    assert_eq!(page.data[0].id.as_deref(), Some("d1"));
    assert_eq!(page.data[0].process_status, Some(ProcessStatus::Done));
    assert_eq!(page.data[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(page.pagination, Some(json!({"page": 1, "total": 1})));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/libraries/lib%201/documents?search=a&page_size=5&page=1&filters_attributes=k%3Dv&sort_by=created_at&sort_order=desc"
    );

    let uploaded = docs
        .upload(
            "lib1",
            &DocumentUpload {
                file_name: "b.pdf".to_owned(),
                bytes: bytes::Bytes::from_static(b"pdf-bytes"),
                mime: Some("application/pdf".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(uploaded.id.as_deref(), Some("d2"));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/libraries/lib1/documents");
    assert!(
        reqs[1]
            .header("content-type")
            .unwrap()
            .starts_with("multipart/form-data")
    );
    assert!(reqs[1].body_raw.windows(8).any(|w| w == b"pdf-byte"));

    let got = docs.get("lib1", "d 1", &opts).await.unwrap();
    assert_eq!(got.id.as_deref(), Some("d 1"));
    assert_eq!(
        got.process_status,
        Some(ProcessStatus::Unknown("weird-status".to_owned()))
    );
    assert_eq!(
        stub.requests()[2].path,
        "/v1/libraries/lib1/documents/d%201"
    );

    let mut update = UpdateDocumentRequest {
        name: Some("renamed".to_owned()),
        attributes: Nullable::Value(Map::from_iter([("k".to_owned(), json!("v"))])),
        expires_at: Nullable::Absent,
        extra: Map::new(),
    };
    let updated = docs.update("lib1", "d1", &update, &opts).await.unwrap();
    assert_eq!(updated.name.as_deref(), Some("renamed"));
    let reqs = stub.requests();
    assert_eq!(reqs[3].method, "PATCH");
    assert_eq!(reqs[3].path, "/v1/libraries/lib1/documents/d1");
    let body = reqs[3].body.clone().unwrap();
    assert_eq!(body["name"], json!("renamed"));
    assert_eq!(body["attributes"], json!({"k": "v"}));
    update.extra.insert("name".to_owned(), json!("x"));
    let err = docs.update("lib1", "d1", &update, &opts).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );

    let updated_put = docs
        .update_v1("lib1", "d1", &UpdateDocumentRequest::default(), &opts)
        .await
        .unwrap();
    assert_eq!(updated_put.name.as_deref(), Some("renamed-put"));
    assert_eq!(stub.requests()[4].method, "PUT");
    assert_eq!(stub.requests()[4].path, "/v1/libraries/lib1/documents/d1");

    let deleted = docs.delete("lib1", "d1", &opts).await.unwrap();
    assert_eq!(deleted.name.as_deref(), Some("gone"));
    assert_eq!(stub.requests()[5].method, "DELETE");

    let text = docs.text_content("lib1", "d1", &opts).await.unwrap();
    assert_eq!(text.text.as_deref(), Some("hello world"));
    assert_eq!(text.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[6].path,
        "/v1/libraries/lib1/documents/d1/text_content"
    );

    let status = docs.status("lib1", "d1", &opts).await.unwrap();
    assert_eq!(status.document_id.as_deref(), Some("d1"));
    assert_eq!(status.process_status, Some(ProcessStatus::Done));
    assert_eq!(status.processing_status.as_deref(), Some("DONE"));
    assert_eq!(
        stub.requests()[7].path,
        "/v1/libraries/lib1/documents/d1/status"
    );

    let signed = docs.get_signed_url("lib1", "d1", &opts).await.unwrap();
    assert_eq!(signed.url.as_deref(), Some("https://signed.example/d1"));
    assert_eq!(
        stub.requests()[8].path,
        "/v1/libraries/lib1/documents/d1/signed-url"
    );

    let extracted = docs
        .extracted_text_signed_url("lib1", "d1", &opts)
        .await
        .unwrap();
    assert_eq!(
        extracted.url.as_deref(),
        Some("https://signed.example/d1.txt")
    );
    assert_eq!(
        stub.requests()[9].path,
        "/v1/libraries/lib1/documents/d1/extracted-text-signed-url"
    );

    let reprocessed = docs.reprocess("lib1", "d1", &opts).await.unwrap();
    assert_eq!(reprocessed.process_status, Some(ProcessStatus::Todo));
    assert_eq!(stub.requests()[10].method, "POST");
    assert_eq!(
        stub.requests()[10].path,
        "/v1/libraries/lib1/documents/d1/reprocess"
    );
    assert!(stub.requests()[10].body_raw.is_empty());

    let empty = docs.delete("lib1", "d1", &opts).await.unwrap();
    assert_eq!(empty, Document::default());
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url());
    let docs = c.documents();
    for bad in ["", ".", ".."] {
        for err in [
            docs.list(bad, &ListDocuments::default(), &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.upload(
                bad,
                &DocumentUpload {
                    file_name: "f".to_owned(),
                    bytes: bytes::Bytes::new(),
                    mime: None,
                },
                &RequestOptions::default(),
            )
            .await
            .unwrap_err(),
            docs.get(bad, "d1", &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.get("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.delete("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.text_content("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.status("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.get_signed_url("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.extracted_text_signed_url("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.reprocess("lib1", bad, &RequestOptions::default())
                .await
                .unwrap_err(),
            docs.update(
                "lib1",
                bad,
                &UpdateDocumentRequest::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err(),
            docs.update_v1(
                "lib1",
                bad,
                &UpdateDocumentRequest::default(),
                &RequestOptions::default(),
            )
            .await
            .unwrap_err(),
        ] {
            assert!(
                matches!(
                    err,
                    Error::InvalidConfig {
                        field: "library_id" | "document_id"
                    }
                ),
                "{err:?}"
            );
        }
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn document_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "d1", "name": "a.pdf", "process_status": "done", "weird": [1]}),
    )])
    .await;
    let doc = client(&stub.base_url())
        .documents()
        .get("lib1", "d1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&doc).unwrap();
    let decoded: Document = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(doc, decoded);
    assert_eq!(encoded["process_status"], json!("done"));
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}

#[tokio::test]
async fn text_content_with_sends_the_page_window_query() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"text": "hello world"})),
        Reply::json(200, json!({"text": "p2"})),
        Reply::json(200, json!({"text": "p3"})),
    ])
    .await;
    let c = client(&stub.base_url());
    let docs = c.documents();
    let opts = RequestOptions::default();

    // The plain accessor sends no query (backward compatible).
    let plain = docs.text_content("lib1", "d1", &opts).await.unwrap();
    assert_eq!(plain.text.as_deref(), Some("hello world"));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/libraries/lib1/documents/d1/text_content"
    );

    // The additive query window rides along as page_start/page_end.
    let windowed = docs
        .text_content_with(
            "lib1",
            "d1",
            &GetTextContentQuery {
                page_start: Nullable::Value(2),
                page_end: Nullable::Value(4),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(windowed.text.as_deref(), Some("p2"));
    assert_eq!(
        stub.requests()[1].path,
        "/v1/libraries/lib1/documents/d1/text_content?page_start=2&page_end=4"
    );

    // Absent/Null send nothing.
    let absent = docs
        .text_content_with("lib1", "d1", &GetTextContentQuery::default(), &opts)
        .await
        .unwrap();
    assert_eq!(absent.text.as_deref(), Some("p3"));
    assert_eq!(
        stub.requests()[2].path,
        "/v1/libraries/lib1/documents/d1/text_content"
    );
}
