//! Acceptance tests for managed search indexes
//! (`/v1/context/search-indexes*`) against a stub server.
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

use futures_util::StreamExt;
use mistral_api::search_indexes::{
    CreateIndexRequest, DeleteDocumentsRequest, GrepRequest, IngestDocumentsRequest,
    ListIndexesQuery, ManagedIndexStatus, NavigateRequest, NavigationDirection, ReadRequest,
    SearchIndexRequest, SetSummaryRequest, SetSummaryStatus, SummaryLanguage, UpdateIndexRequest,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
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
async fn crud_and_documents_endpoints_send_the_right_wire() {
    let stub = StubServer::start(vec![
        // create (202)
        Reply::json(202, json!({
            "id": "idx1", "name": "docs", "creator_id": "u1", "status": "provisioning",
            "schema": {"document_fields": {}}, "config": {"embedding": {"type": "mistral_embed"}},
            "status_message": null, "created_at": "2026-01-01T00:00:00Z", "weird": 7
        })),
        // list (200)
        Reply::json(200, json!({
            "next": {"page_token": "t2"},
            "result": {"data": [{"id": "idx1", "name": "docs", "status": "ready"}], "next_page_token": "t2"}
        })),
        // get (200)
        Reply::json(200, json!({"id": "idx1", "name": "docs", "creator_id": "u1", "status": "ready"})),
        // update (202)
        Reply::json(202, json!({"id": "idx1", "name": "docs", "status": "provisioning"})),
        // delete (202)
        Reply::json(202, json!({"id": "idx1", "name": "docs", "status": "deleting"})),
        // ingest documents (200)
        Reply::json(200, json!({"accepted": 1, "rejected": 1, "results": [{"id": "d1", "status": "accepted"}, {"id": "d2", "status": "rejected"}]})),
        // delete documents (200)
        Reply::json(200, json!({"deleted_document_ids": ["d1"], "missing": ["d9"]})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let si = client.search_indexes();

    let create_req = CreateIndexRequest {
        schema: Nullable::Value(json!({"chunk_fields": {}})),
        extra: Map::from_iter([("future_field".to_owned(), json!(1))]),
        ..CreateIndexRequest::new("docs", json!({"embedding": {"type": "mistral_embed"}}))
    };
    let created = si.create(&create_req, &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("idx1"));
    assert_eq!(created.status, Some(ManagedIndexStatus::Provisioning));
    assert_eq!(
        created.schema,
        Nullable::Value(json!({"document_fields": {}}))
    );
    assert_eq!(created.extra.get("weird"), Some(&json!(7)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/context/search-indexes");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("docs"));
    assert_eq!(body["config"]["embedding"]["type"], json!("mistral_embed"));
    assert_eq!(body["schema"], json!({"chunk_fields": {}}));
    assert_eq!(body["future_field"], json!(1));

    let query = ListIndexesQuery {
        page_size: Some(5),
        page_token: Nullable::Value("t1".to_owned()),
        name: Nullable::Value("do".to_owned()),
        status: Nullable::Value(ManagedIndexStatus::Ready),
        creator_id: Nullable::Null,
    };
    let page = si.list(&query, &opts).await.unwrap();
    let result = page.result.unwrap();
    assert_eq!(result.data.len(), 1);
    assert_eq!(result.next_page_token, Nullable::Value("t2".to_owned()));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "GET");
    assert_eq!(
        reqs[1].path,
        "/v1/context/search-indexes?page_size=5&page_token=t1&name=do&status=ready&creator_id="
    );

    let got = si.get("docs", &opts).await.unwrap();
    assert_eq!(got.name.as_deref(), Some("docs"));
    assert_eq!(stub.requests()[2].path, "/v1/context/search-indexes/docs");

    let update_req =
        UpdateIndexRequest::new(json!({"document_fields": {"title": {"type": "text"}}}));
    let updated = si.update("docs", &update_req, &opts).await.unwrap();
    assert_eq!(updated.status, Some(ManagedIndexStatus::Provisioning));
    let reqs = stub.requests();
    assert_eq!(reqs[3].method, "PUT");
    assert_eq!(reqs[3].path, "/v1/context/search-indexes/docs");
    assert_eq!(
        reqs[3].body.clone().unwrap()["schema"]["document_fields"]["title"]["type"],
        json!("text")
    );

    let deleted = si.delete("docs", &opts).await.unwrap();
    assert_eq!(deleted.status, Some(ManagedIndexStatus::Deleting));
    assert_eq!(stub.requests()[4].method, "DELETE");
    assert_eq!(stub.requests()[4].path, "/v1/context/search-indexes/docs");

    let ingest = IngestDocumentsRequest {
        documents: vec![json!({"id": "d1", "content": "hello"}), json!({"id": "d2"})],
        extra: Map::new(),
    };
    let ingested = si.ingest_documents("docs", &ingest, &opts).await.unwrap();
    assert_eq!(ingested.accepted, Some(1));
    assert_eq!(ingested.rejected, Some(1));
    assert_eq!(ingested.results.len(), 2);
    let reqs = stub.requests();
    assert_eq!(reqs[5].method, "POST");
    assert_eq!(reqs[5].path, "/v1/context/search-indexes/docs/documents");
    assert_eq!(
        reqs[5].body.clone().unwrap()["documents"][0]["id"],
        json!("d1")
    );

    let del_docs = DeleteDocumentsRequest {
        document_ids: vec!["d1".to_owned()],
        extra: Map::new(),
    };
    let removed = si.delete_documents("docs", &del_docs, &opts).await.unwrap();
    assert_eq!(removed.deleted_document_ids, vec!["d1".to_owned()]);
    assert_eq!(removed.missing, vec!["d9".to_owned()]);
    let reqs = stub.requests();
    assert_eq!(reqs[6].method, "DELETE");
    assert_eq!(reqs[6].path, "/v1/context/search-indexes/docs/documents");
    assert_eq!(reqs[6].body.clone().unwrap()["document_ids"], json!(["d1"]));
}

#[tokio::test]
async fn search_navigate_read_grep_chunk_and_summary_endpoints() {
    let stub = StubServer::start(vec![
        // search
        Reply::json(200, json!({"hits": [{"chunk": {"id": "c1", "content": "x"}, "score": 0.9, "index_name": "docs", "distance": null, "extra_hit": 1}]})),
        // navigate
        Reply::json(200, json!({"chunks": [{"id": "c2", "source_id": "s1", "locator": "l", "start_offset": 0, "end_offset": 10, "chunk_type": "text", "content": "abc", "parent_ref": null, "metadata": {"k": "v"}}]})),
        // read
        Reply::json(200, json!({"chunks": []})),
        // grep
        Reply::json(200, json!({"chunks": [{"id": "c3", "content": "match"}]})),
        // get chunk
        Reply::json(200, json!({"chunks": [{"id": "c9", "content": "one chunk"}]})),
        // get summary
        Reply::json(200, json!({"content": "sum", "status": "generated", "translated": false, "weird": 2})),
        // set summary
        Reply::json(200, json!({"ok": true})),
    ])
    .await;
    let client = client(&stub.base_url());
    let opts = RequestOptions::default();
    let si = client.search_indexes();

    let search_req = SearchIndexRequest::new(json!({"type": "semantic", "query": "q", "top_k": 3}));
    let found = si.search("docs", &search_req, &opts).await.unwrap();
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.hits[0].score, Some(0.9));
    assert_eq!(found.hits[0].distance, Nullable::Null);
    assert_eq!(found.hits[0].extra.get("extra_hit"), Some(&json!(1)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/context/search-indexes/docs/search");
    assert_eq!(
        reqs[0].body.clone().unwrap()["retriever"]["top_k"],
        json!(3)
    );

    let nav = NavigateRequest {
        source_id: "s1".to_owned(),
        start_offset: 0,
        end_offset: 10,
        direction: NavigationDirection::Next,
        top_k: Some(2),
        content_type: Some("content".to_owned()),
        extra: Map::new(),
    };
    let nav_resp = si.navigate("docs", &nav, &opts).await.unwrap();
    assert_eq!(nav_resp.chunks.len(), 1);
    assert_eq!(nav_resp.chunks[0].content.as_deref(), Some("abc"));
    assert_eq!(nav_resp.chunks[0].start_offset, Nullable::Value(0));
    assert_eq!(nav_resp.chunks[0].parent_ref, Nullable::Null);
    let reqs = stub.requests();
    assert_eq!(reqs[1].path, "/v1/context/search-indexes/docs/navigate");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["direction"], json!("next"));
    assert_eq!(body["top_k"], json!(2));

    let read_req = ReadRequest {
        source_id: "s1".to_owned(),
        start_offset: Nullable::Value(5),
        end_offset: Nullable::Absent,
        top_k: None,
        content_type: None,
        extra: Map::new(),
    };
    let read_resp = si.read("docs", &read_req, &opts).await.unwrap();
    assert!(read_resp.chunks.is_empty());
    let reqs = stub.requests();
    assert_eq!(reqs[2].path, "/v1/context/search-indexes/docs/read");
    let body = reqs[2].body.clone().unwrap();
    assert_eq!(body["start_offset"], json!(5));
    assert!(body.get("end_offset").is_none());
    assert!(body.get("top_k").is_none());

    let grep_req = GrepRequest {
        source_id: "s1".to_owned(),
        pattern: "match".to_owned(),
        mode: Nullable::Value(mistral_api::search_indexes::GrepMode::Phrase),
        top_k: Some(5),
        content_type: None,
        extra: Map::new(),
    };
    let grep_resp = si.grep("docs", &grep_req, &opts).await.unwrap();
    assert_eq!(grep_resp.chunks[0].id.as_deref(), Some("c3"));
    let reqs = stub.requests();
    assert_eq!(reqs[3].path, "/v1/context/search-indexes/docs/grep");
    assert_eq!(reqs[3].body.clone().unwrap()["mode"], json!("phrase"));

    let chunk = si.get_chunk("docs", "c9", &opts).await.unwrap();
    assert_eq!(chunk.chunks[0].id.as_deref(), Some("c9"));
    assert_eq!(stub.requests()[4].method, "GET");
    assert_eq!(
        stub.requests()[4].path,
        "/v1/context/search-indexes/docs/chunks/c9"
    );

    let summary = si
        .get_index_summary("docs", &SummaryLanguage::En, &opts)
        .await
        .unwrap();
    assert_eq!(summary.content.as_deref(), Some("sum"));
    assert_eq!(
        summary.status,
        Some(mistral_api::search_indexes::SummaryStatus::Generated)
    );
    assert_eq!(summary.extra.get("weird"), Some(&json!(2)));
    assert_eq!(
        stub.requests()[5].path,
        "/v1/context/search-indexes/docs/summary_field/en"
    );

    let set_req = SetSummaryRequest {
        content: "sum".to_owned(),
        status: SetSummaryStatus::Handwritten,
        translated: false,
        extra: Map::new(),
    };
    let set_resp = si
        .set_index_summary("docs", &SummaryLanguage::Fr, &set_req, &opts)
        .await
        .unwrap();
    assert_eq!(set_resp, json!({"ok": true}));
    let reqs = stub.requests();
    assert_eq!(reqs[6].method, "PUT");
    assert_eq!(
        reqs[6].path,
        "/v1/context/search-indexes/docs/summary_field/fr"
    );
    let body = reqs[6].body.clone().unwrap();
    assert_eq!(body["content"], json!("sum"));
    assert_eq!(body["status"], json!("handwritten"));
    assert_eq!(body["translated"], json!(false));
}

#[tokio::test]
async fn generate_index_summary_streams_ndjson_lines() {
    let stub = StubServer::start(vec![Reply::chunks(
        200,
        vec![
            [
                br#"{"type":"metadata","language":"en"}"#.as_slice(),
                &[10u8],
                br#"{"type":"content","chunk":"Hel"#.as_slice(),
            ]
            .concat(),
            [b"lo ".as_slice(), br#""}"#.as_slice(), &[10u8]].concat(),
            [br#"{"type":"content","chunk":"world"}"#.as_slice(), &[10u8]].concat(),
        ],
    )])
    .await;
    let client = client(&stub.base_url());
    let si = client.search_indexes();
    let mut stream = si
        .generate_index_summary(
            "docs",
            &SummaryLanguage::En,
            true,
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first["type"], json!("metadata"));
    let second = stream.next().await.unwrap().unwrap();
    assert_eq!(second["chunk"], json!("Hello "));
    let third = stream.next().await.unwrap().unwrap();
    assert_eq!(third["chunk"], json!("world"));
    assert!(stream.next().await.is_none());
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(
        reqs[0].path,
        "/v1/context/search-indexes/docs/summary_field/en?force=true"
    );
}

#[tokio::test]
async fn guards_reject_before_any_request() {
    let stub = StubServer::start(Vec::new()).await;
    let c = client(&stub.base_url());
    let opts = RequestOptions::default();
    let si = c.search_indexes();

    // extra key naming a typed field
    let mut req = CreateIndexRequest::new("docs", json!({}));
    req.extra.insert("name".to_owned(), json!("x"));
    let err = si.create(&req, &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "extra" }));

    // empty / dot path segments
    let err = si.get("", &opts).await.unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "index_name"
        }
    ));
    let err = si.get("..", &opts).await.unwrap_err();
    assert!(matches!(
        err,
        Error::InvalidConfig {
            field: "index_name"
        }
    ));
    let err = si.get_chunk("docs", ".", &opts).await.unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "chunk_id" }));

    // percent-encoding of a path segment
    let stub2 = StubServer::start(vec![Reply::json(200, json!({"id": "x"}))]).await;
    let client2 = client(&stub2.base_url());
    client2
        .search_indexes()
        .get("my index/1", &opts)
        .await
        .unwrap();
    assert_eq!(
        stub2.requests()[0].path,
        "/v1/context/search-indexes/my%20index%2F1"
    );

    assert!(stub.requests().is_empty());
    let _ = Value::Null;
}
