//! Acceptance tests for speech/TTS (`POST /v1/audio/speech` + SSE stream)
//! against a stub server.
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
use mistral_api::speech::{
    ConversationTurn, RawAudio, SpeechAssistantTurn, SpeechOutputFormat, SpeechRequest,
    SpeechStreamEventData, SpeechUserTurn,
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

fn full_request() -> SpeechRequest {
    let mut req = SpeechRequest::new("Hello world");
    req.model = Nullable::Value("voxtral-tts-latest".to_owned());
    req.voice_id = Nullable::Value("voice-1".to_owned());
    req.response_format = Some(SpeechOutputFormat::Mp3);
    req.expressiveness = Nullable::Value(1.5);
    req.watermarking = Nullable::Value(true);
    req.prompt_cache_key = Nullable::Value("cache-1".to_owned());
    let mut hints = std::collections::BTreeMap::new();
    hints.insert("Mistral".to_owned(), vec!["m".to_owned(), "i".to_owned()]);
    req.phoneme_hints = Nullable::Value(hints);
    req.conversation_history = Nullable::Value(vec![
        ConversationTurn::User(SpeechUserTurn {
            audio: RawAudio {
                data: "AAAA".to_owned(),
                extra: Map::new(),
            },
            role: None,
            extra: Map::new(),
        }),
        ConversationTurn::Assistant(SpeechAssistantTurn {
            text: "Hi there".to_owned(),
            audio: RawAudio {
                data: "BBBB".to_owned(),
                extra: Map::new(),
            },
            role: None,
            extra: Map::new(),
        }),
    ]);
    req.extra.insert("custom_field".to_owned(), json!(7));
    req
}

#[tokio::test]
async fn complete_posts_json_and_decodes_the_audio() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"audio_data": "UklGRg==", "future_field": true}),
    )])
    .await;
    let resp = client(&stub.base_url())
        .speech()
        .complete(&full_request(), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.audio_data.as_deref(), Some("UklGRg=="));
    assert_eq!(resp.extra.get("future_field"), Some(&json!(true)));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/audio/speech");
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["input"], json!("Hello world"));
    assert_eq!(body["model"], json!("voxtral-tts-latest"));
    assert_eq!(body["voice_id"], json!("voice-1"));
    assert_eq!(body["response_format"], json!("mp3"));
    assert_eq!(body["expressiveness"], json!(1.5));
    assert_eq!(body["watermarking"], json!(true));
    assert_eq!(body["prompt_cache_key"], json!("cache-1"));
    assert_eq!(body["phoneme_hints"]["Mistral"], json!(["m", "i"]));
    assert_eq!(body["conversation_history"][0]["role"], json!("user"));
    assert_eq!(
        body["conversation_history"][0]["audio"]["data"],
        json!("AAAA")
    );
    assert_eq!(body["conversation_history"][1]["role"], json!("assistant"));
    assert_eq!(body["conversation_history"][1]["text"], json!("Hi there"));
    assert_eq!(body["custom_field"], json!(7));
    assert!(
        body.get("stream").is_none(),
        "complete never streams: {body}"
    );
}

#[tokio::test]
async fn invalid_expressiveness_is_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    for bad in [f64::NAN, 0.5] {
        let mut req = SpeechRequest::new("hi");
        req.expressiveness = Nullable::Value(bad);
        let err = client(&stub.base_url())
            .speech()
            .complete(&req, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "expressiveness"
                }
            ),
            "{err:?}"
        );
    }
    let mut req = SpeechRequest::new("hi");
    req.extra.insert("stream".to_owned(), json!(true));
    let err = client(&stub.base_url())
        .speech()
        .stream(&req, &StreamOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn stream_injects_stream_true_and_decodes_events_until_done() {
    let frames: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"speech.audio.delta\",\"data\":{\"type\":\"speech.audio.delta\",\"audio_data\":\"QUJD\"}}\n\n".to_vec(),
        b"data: {\"event\":\"speech.audio.delta\",\"data\":{\"type\":\"speech.audio.delta\",\"audio_data\":\"REVG\"}}\n\n".to_vec(),
        b"data: {\"event\":\"speech.audio.done\",\"data\":{\"type\":\"speech.audio.done\",\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":9,\"total_tokens\":14,\"prompt_audio_seconds\":1,\"prompt_tokens_details\":{\"cached_tokens\":2,\"audio_tokens\":3},\"service_tier\":\"standard\"}}}\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .speech()
        .stream(&SpeechRequest::new("hi"), &StreamOptions::default())
        .await
        .unwrap();

    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.event.as_deref(), Some("speech.audio.delta"));
    assert!(
        matches!(&first.data, SpeechStreamEventData::AudioDelta(d) if d.audio_data.as_deref() == Some("QUJD"))
    );
    let second = stream.next().await.unwrap().unwrap();
    assert!(
        matches!(&second.data, SpeechStreamEventData::AudioDelta(d) if d.audio_data.as_deref() == Some("REVG"))
    );
    let third = stream.next().await.unwrap().unwrap();
    match &third.data {
        SpeechStreamEventData::Done(done) => {
            let usage = done.usage.as_ref().unwrap();
            assert_eq!(usage.total_tokens, Some(14));
            assert_eq!(usage.prompt_audio_seconds, Nullable::Value(1));
            let audio_tokens = match &usage.prompt_tokens_details {
                Nullable::Value(details) => details.audio_tokens,
                _ => None,
            };
            assert_eq!(audio_tokens, Some(3));
            assert_eq!(usage.service_tier, Nullable::Value("standard".to_owned()));
        }
        other => panic!("expected Done, got {other:?}"),
    }
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/audio/speech");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["stream"], json!(true));
}

#[tokio::test]
async fn unknown_stream_event_is_kept_as_raw_value_and_response_round_trips() {
    let frames: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"speech.custom\",\"data\":{\"type\":\"speech.custom\",\"x\":1}}\n\n"
            .to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, frames).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = client(&stub.base_url())
        .speech()
        .stream(&SpeechRequest::new("hi"), &StreamOptions::default())
        .await
        .unwrap();
    let frame = stream.next().await.unwrap().unwrap();
    match frame.data {
        SpeechStreamEventData::Unknown(value) => assert_eq!(value["x"], json!(1)),
        other => panic!("expected Unknown, got {other:?}"),
    }
    assert!(stream.next().await.is_none());

    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"audio_data": "QQ==", "extra_key": 1}),
    )])
    .await;
    let resp = client(&stub.base_url())
        .speech()
        .complete(&SpeechRequest::new("hi"), &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&resp).unwrap();
    let decoded: mistral_api::speech::SpeechResponse =
        serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(resp, decoded);
    assert_eq!(encoded["extra_key"], json!(1));
}
