//! Acceptance tests for audio transcriptions (`POST
//! /v1/audio/transcriptions` + SSE stream) against a stub server.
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

use futures_util::StreamExt;
use mistral_api::transcriptions::{
    TimestampGranularity, TranscriptionFile, TranscriptionRequest, TranscriptionStreamEventData,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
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
    json!({
        "model": "voxtral-mini-latest",
        "text": "hello world",
        "language": "en",
        "usage": {"prompt_tokens": 10, "completion_tokens": 3, "total_tokens": 13, "prompt_audio_seconds": 2},
        "segments": [
            {"type": "transcription_segment", "text": "hello world", "start": 0.0, "end": 1.5, "score": 0.98, "speaker_id": "S1"}
        ],
        "future_field": true,
    })
}

#[tokio::test]
async fn complete_posts_multipart_and_decodes_the_response() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let mut req = TranscriptionRequest::new("voxtral-mini-latest");
    req.file = Some(TranscriptionFile::new("audio.wav", b"RIFF....".to_vec()));
    req.language = Nullable::Value("en".to_owned());
    req.temperature = Nullable::Value(0.0);
    req.diarize = Some(true);
    req.context_bias = Some(vec!["Mistral".to_owned()]);
    let mut speakers = std::collections::BTreeMap::new();
    speakers.insert("alice".to_owned(), "file-9".to_owned());
    req.speaker_references = Some(speakers);
    req.timestamp_granularities = Some(vec![
        TimestampGranularity::Segment,
        TimestampGranularity::Word,
    ]);

    let resp = client(&stub.base_url())
        .transcriptions()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.model.as_deref(), Some("voxtral-mini-latest"));
    assert_eq!(resp.text.as_deref(), Some("hello world"));
    assert_eq!(resp.language, Nullable::Value("en".to_owned()));
    assert_eq!(resp.segments.len(), 1);
    assert_eq!(
        resp.segments[0].speaker_id,
        Nullable::Value("S1".to_owned())
    );
    assert_eq!(resp.extra.get("future_field"), Some(&json!(true)));
    assert_eq!(
        resp.usage.as_ref().map(|u| u.prompt_audio_seconds.clone()),
        Some(Nullable::Value(2))
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/audio/transcriptions");
    let ct = reqs[0].header("content-type").unwrap();
    assert!(ct.starts_with("multipart/form-data; boundary="), "{ct}");
    let body = reqs[0].body_text();
    for needle in [
        "name=\"model\"\r\n\r\nvoxtral-mini-latest\r\n",
        "name=\"language\"\r\n\r\nen\r\n",
        "name=\"temperature\"\r\n\r\n0\r\n",
        "name=\"diarize\"\r\n\r\ntrue\r\n",
        "name=\"context_bias\"\r\n\r\nMistral\r\n",
        "name=\"speaker_references\"\r\n\r\n{\"alice\":\"file-9\"}\r\n",
        "name=\"timestamp_granularities\"\r\n\r\nsegment\r\n",
        "name=\"timestamp_granularities\"\r\n\r\nword\r\n",
        "name=\"file\"; filename=\"audio.wav\"",
        "\r\n\r\nRIFF....\r\n--",
    ] {
        assert!(body.contains(needle), "{body} missing {needle:?}");
    }
    assert!(!body.contains("name=\"stream\""), "complete never streams");
}

#[tokio::test]
async fn complete_with_file_url_sends_no_file_part_bytes() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let mut req = TranscriptionRequest::new("voxtral-mini-latest");
    req.file_url = Nullable::Value("https://example.com/a.wav".to_owned());
    client(&stub.base_url())
        .transcriptions()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();
    let body = stub.requests()[0].body_text();
    assert!(
        body.contains("name=\"file_url\"\r\n\r\nhttps://example.com/a.wav\r\n"),
        "{body}"
    );
}

#[tokio::test]
async fn non_finite_temperature_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let mut req = TranscriptionRequest::new("m");
    req.temperature = Nullable::Value(f64::NAN);
    let err = client(&stub.base_url())
        .transcriptions()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::InvalidConfig {
                field: "temperature"
            }
        ),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn stream_adds_stream_field_and_decodes_events_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"transcription.language\",\"data\":{\"type\":\"transcription.language\",\"audio_language\":\"en\"}}\n\n".to_vec(),
        b"data: {\"event\":\"transcription.text.delta\",\"data\":{\"type\":\"transcription.text.delta\",\"text\":\"Hel\"}}\n\n".to_vec(),
        b"data: {\"event\":\"transcription.segment\",\"data\":{\"type\":\"transcription.segment\",\"text\":\"Hello\",\"start\":0.0,\"end\":0.5,\"speaker_id\":\"S1\"}}\n\n".to_vec(),
        b"data: {\"event\":\"turn.start\",\"data\":{\"type\":\"turn.start\",\"time_s\":1.25}}\n\n".to_vec(),
        b"data: {\"event\":\"transcription.done\",\"data\":{\"type\":\"transcription.done\",\"model\":\"voxtral-mini-latest\",\"text\":\"Hello\",\"language\":\"en\",\"usage\":{\"total_tokens\":5}}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let req = TranscriptionRequest::new("voxtral-mini-latest");
    let mut stream = client(&stub.base_url())
        .transcriptions()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("transcription.language"));
    assert!(matches!(
        first.data,
        TranscriptionStreamEventData::Language(ref lang) if lang.audio_language.as_deref() == Some("en")
    ));
    let second = stream.next().await.unwrap().unwrap();
    assert!(matches!(
        second.data,
        TranscriptionStreamEventData::TextDelta(ref delta) if delta.text.as_deref() == Some("Hel")
    ));
    let third = stream.next().await.unwrap().unwrap();
    assert!(matches!(
        third.data,
        TranscriptionStreamEventData::Segment(ref seg) if seg.speaker_id == Nullable::Value("S1".to_owned())
    ));
    let fourth = stream.next().await.unwrap().unwrap();
    assert!(matches!(
        fourth.data,
        TranscriptionStreamEventData::TurnStart(ref turn) if turn.time_s == Some(1.25)
    ));
    let fifth = stream.next().await.unwrap().unwrap();
    assert!(matches!(
        fifth.data,
        TranscriptionStreamEventData::Done(ref done) if done.text.as_deref() == Some("Hello")
    ));
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/audio/transcriptions");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    let body = reqs[0].body_text();
    assert!(body.contains("name=\"stream\"\r\n\r\ntrue\r\n"), "{body}");
    assert!(
        body.contains("name=\"model\"\r\n\r\nvoxtral-mini-latest\r\n"),
        "{body}"
    );
}

#[tokio::test]
async fn unknown_event_type_is_kept_as_raw_value() {
    let frames: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"custom\",\"data\":{\"type\":\"custom.thing\",\"x\":1}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .transcriptions()
        .stream(&TranscriptionRequest::new("m"), &StreamOptions::default())
        .await
        .unwrap();
    let event = stream.next().await.unwrap().unwrap();
    match event.data {
        TranscriptionStreamEventData::Unknown(value) => {
            assert_eq!(value["type"], json!("custom.thing"));
            assert_eq!(value["x"], json!(1));
        }
        other => panic!("expected Unknown, got {other:?}"),
    }
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn response_round_trips_through_json() {
    let stub = StubServer::start(vec![Reply::json(200, response_json())]).await;
    let resp = client(&stub.base_url())
        .transcriptions()
        .complete(&TranscriptionRequest::new("m"), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&resp).unwrap();
    let decoded = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(resp, decoded);
    assert_eq!(encoded["future_field"], json!(true));
    assert_eq!(
        encoded["segments"][0]["type"],
        json!("transcription_segment")
    );
}
