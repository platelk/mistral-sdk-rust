//! Acceptance tests for voices (`GET/POST /v1/audio/voices`, `DELETE
//! /v1/audio/voices/{voice_id}`) against a stub server.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::voices::{
    ListVoices, ListVoicesV2, VoiceCreateRequest, VoiceGender, VoiceKind, VoiceListPage,
    VoiceTypeFilter, VoiceUpdateRequest,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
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

#[tokio::test]
async fn list_sends_query_and_decodes_the_page() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "items": [
                {"name": "Nova", "id": "v1", "created_at": "2026-01-01T00:00:00Z", "user_id": null, "type": "preset", "kind": "ivc", "future": 1}
            ],
            "total": 1,
            "page": 0,
            "page_size": 10,
            "total_pages": 1,
        }),
    )])
    .await;
    let query = ListVoices {
        limit: Some(5),
        offset: Some(10),
        type_filter: Some(VoiceTypeFilter::Custom),
    };
    let page = client(&stub.base_url())
        .voices()
        .list(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id.as_deref(), Some("v1"));
    assert_eq!(page.items[0].voice_type.as_deref(), Some("preset"));
    assert_eq!(page.items[0].extra.get("future"), Some(&json!(1)));
    assert_eq!(page.total, Some(1));
    assert_eq!(
        stub.requests()[0].path,
        "/v1/audio/voices?limit=5&offset=10&type=custom"
    );
}

#[tokio::test]
async fn create_posts_the_body_and_decodes_the_voice() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"name": "My Voice", "id": "v9", "type": "custom", "gender": "female", "kind": "pvc"}),
    )])
    .await;
    let mut req = VoiceCreateRequest::new("My Voice");
    req.languages = Some(vec!["en".to_owned(), "fr".to_owned()]);
    req.gender = Nullable::Value(VoiceGender::Female);
    req.age = Nullable::Value(30);
    req.tags = Nullable::Value(vec!["t".to_owned()]);
    req.retention_notice = Some(30);
    req.sample_audio = Nullable::Value("QUJD".to_owned());
    req.sample_filename = Nullable::Value("sample.wav".to_owned());
    req.extra.insert("custom".to_owned(), json!(1));
    let voice = client(&stub.base_url())
        .voices()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(voice.id.as_deref(), Some("v9"));
    assert_eq!(voice.gender, Nullable::Value(VoiceGender::Female));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/audio/voices");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("My Voice"));
    assert_eq!(body["languages"], json!(["en", "fr"]));
    assert_eq!(body["gender"], json!("female"));
    assert_eq!(body["age"], json!(30));
    assert_eq!(body["tags"], json!(["t"]));
    assert_eq!(body["retention_notice"], json!(30));
    assert_eq!(body["sample_audio"], json!("QUJD"));
    assert_eq!(body["sample_filename"], json!("sample.wav"));
    assert_eq!(body["custom"], json!(1));
}

#[tokio::test]
async fn delete_encodes_the_id_and_decodes_the_response() {
    let stub =
        StubServer::start(vec![Reply::json(200, json!({"name": "Nova", "id": "v 1"}))]).await;
    let voice = client(&stub.base_url())
        .voices()
        .delete("v 1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(voice.id.as_deref(), Some("v 1"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "DELETE");
    assert_eq!(reqs[0].path, "/v1/audio/voices/v%201");
}

#[tokio::test]
async fn invalid_ids_and_extra_keys_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    for bad in ["", ".", ".."] {
        let err = client(&stub.base_url())
            .voices()
            .delete(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "voice_id" }),
            "{err:?}"
        );
    }
    let mut req = VoiceCreateRequest::new("x");
    req.extra.insert("name".to_owned(), json!("y"));
    let err = client(&stub.base_url())
        .voices()
        .create(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn get_encodes_the_id_and_decodes_the_voice() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"name": "Nova", "id": "v 1", "type": "preset", "kind": "ivc", "future": {"x": 1}}),
    )])
    .await;
    let voice = client(&stub.base_url())
        .voices()
        .get("v 1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(voice.id.as_deref(), Some("v 1"));
    assert_eq!(voice.kind, Some(VoiceKind::Ivc));
    assert_eq!(voice.extra.get("future"), Some(&json!({"x": 1})));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/audio/voices/v%201");
}

#[tokio::test]
async fn update_patches_the_body_and_decodes_the_voice() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"name": "Renamed", "id": "v9", "gender": "male", "retention_notice": null}),
    )])
    .await;
    let mut req = VoiceUpdateRequest::new();
    req.name = Nullable::Value("Renamed".to_owned());
    req.languages = Nullable::Value(vec!["en".to_owned()]);
    req.gender = Nullable::Value(VoiceGender::Male);
    req.age = Nullable::Null;
    req.retention_notice = Nullable::Null;
    req.extra.insert("custom".to_owned(), json!(2));
    let voice = client(&stub.base_url())
        .voices()
        .update("v9", &req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(voice.name.as_deref(), Some("Renamed"));
    assert_eq!(voice.gender, Nullable::Value(VoiceGender::Male));
    assert_eq!(voice.retention_notice, None);

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PATCH");
    assert_eq!(reqs[0].path, "/v1/audio/voices/v9");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["name"], json!("Renamed"));
    assert_eq!(body["languages"], json!(["en"]));
    assert_eq!(body["gender"], json!("male"));
    assert_eq!(body["age"], Value::Null);
    assert_eq!(body["retention_notice"], Value::Null);
    assert_eq!(body["custom"], json!(2));
    assert!(body.get("tags").is_none());
    assert!(body.get("description").is_none());
}

#[tokio::test]
async fn update_rejects_typed_extra_keys_and_bad_ids_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let mut req = VoiceUpdateRequest::new();
    req.extra.insert("name".to_owned(), json!("y"));
    let err = client(&stub.base_url())
        .voices()
        .update("v9", &req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let err = client(&stub.base_url())
        .voices()
        .get("", &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "voice_id" }),
        "{err:?}"
    );
    let err = client(&stub.base_url())
        .voices()
        .get_sample("..", &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "voice_id" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn get_sample_returns_the_raw_audio_bytes() {
    let wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
    let stub = StubServer::start(vec![Reply::bytes(200, wav.clone())]).await;
    let bytes = client(&stub.base_url())
        .voices()
        .get_sample("v9", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(bytes.as_ref(), wav.as_slice());
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/audio/voices/v9/sample");
    assert!(
        reqs[0]
            .headers
            .iter()
            .any(|(k, v)| k == "accept" && v == "audio/wav")
    );
}

#[tokio::test]
async fn list_v2_sends_the_exploded_query_and_decodes_the_page() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "data": [
                {"name": "Nova", "id": "v1", "type": "preset"},
                {"name": "Custom", "id": "v2", "type": "custom", "weird": [1]}
            ],
            "next_page_token": "tok2",
            "future": 1,
        }),
    )])
    .await;
    let query = ListVoicesV2 {
        page_size: Some(2),
        page_token: Nullable::Value("tok1".to_owned()),
        type_filter: Some(VoiceTypeFilter::Preset),
        gender: Nullable::Value(vec![VoiceGender::Female, VoiceGender::Neutral]),
        language: Nullable::Value(vec!["en".to_owned(), "fr".to_owned()]),
        query: Nullable::Value("no".to_owned()),
        kind: Nullable::Value(VoiceKind::Ivc),
    };
    let page = client(&stub.base_url())
        .voices()
        .list_v2(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.data.len(), 2);
    assert_eq!(page.data[1].extra.get("weird"), Some(&json!([1])));
    assert_eq!(page.next_page_token, Nullable::Value("tok2".to_owned()));
    assert_eq!(page.extra.get("future"), Some(&json!(1)));
    assert_eq!(
        stub.requests()[0].path,
        "/v2/audio/voices?page_size=2&page_token=tok1&type=preset&gender=female&gender=neutral&language=en&language=fr&query=no&kind=ivc"
    );
}

#[tokio::test]
async fn list_v2_omits_absent_params_and_sends_null_as_empty() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"data": [], "next_page_token": null}),
    )])
    .await;
    let query = ListVoicesV2 {
        page_token: Nullable::Null,
        query: Nullable::Null,
        ..ListVoicesV2::default()
    };
    let page = client(&stub.base_url())
        .voices()
        .list_v2(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(page.data.len(), 0);
    assert_eq!(page.next_page_token, Nullable::Null);
    assert_eq!(
        stub.requests()[0].path,
        "/v2/audio/voices?page_token=&query="
    );
}

#[tokio::test]
async fn voice_list_page_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"data": [{"id": "v1", "weird": [1, 2]}], "next_page_token": "t"}),
    )])
    .await;
    let page = client(&stub.base_url())
        .voices()
        .list_v2(&ListVoicesV2::default(), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: VoiceListPage = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["data"][0]["weird"], json!([1, 2]));
    let _: Value = encoded;
}

#[tokio::test]
async fn voice_list_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"items": [{"id": "v1", "weird": [1, 2]}], "total": 1, "page": 0, "page_size": 10, "total_pages": 1}),
    )])
    .await;
    let page = client(&stub.base_url())
        .voices()
        .list(&ListVoices::default(), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&page).unwrap();
    let decoded: mistral_api::voices::VoiceListResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(page, decoded);
    assert_eq!(encoded["items"][0]["weird"], json!([1, 2]));
    let _: Value = encoded;
}
