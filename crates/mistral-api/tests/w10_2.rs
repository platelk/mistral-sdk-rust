//! Contract tests for the W10-2 slice-1 audio cluster wire drift (Kevin
//! Option A ruling relayed on plan note seq 90255): the speech
//! `voice_locale`/`language` fields, the transcriptions `languages[]`
//! field, and the realtime `input_audio.flush_now` client message +
//! `transcription.flush_done` server event with the session
//! update/connect `languages` mapping.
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

use futures_util::{SinkExt, StreamExt};
use mistral_api::realtime_ws::{
    SpeechConnectRequest, SpeechSessionUpdate, TranscriptionConnectRequest, TranscriptionEvent,
    TranscriptionSessionUpdate, WsEvent,
};
use mistral_api::speech::SpeechRequest;
use mistral_api::transcriptions::{TranscriptionFile, TranscriptionRequest};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;

fn client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .allow_insecure_http(true)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

/// Starts a loopback WS server; the returned task runs `script` on the
/// accepted connection.
async fn ws_server<F, Fut>(script: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: FnOnce(tokio_tungstenite::WebSocketStream<TcpStream>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        script(ws).await;
    });
    (format!("http://{addr}"), handle)
}

/// Sends one JSON text frame.
async fn send<S>(ws: &mut S, value: Value)
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::fmt::Debug,
{
    ws.send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

/// The `session.created` frame of a transcription session.
fn transcription_created() -> Value {
    json!({
        "type": "session.created",
        "session": {
            "request_id": "req-1",
            "model": "m",
            "audio_format": {"encoding": "pcm_s16le", "sample_rate": 16000}
        }
    })
}

#[tokio::test]
async fn speech_complete_and_stream_send_voice_locale_and_language() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"audio_data": "UklGRg=="})),
        Reply::chunks(200, vec![b"data: [DONE]\n\n".to_vec()])
            .with_header("content-type", "text/event-stream"),
    ])
    .await;
    let client = client(&stub.base_url());

    let mut req = SpeechRequest::new("hi");
    req.model = Nullable::Value("voxtral-tts-latest".to_owned());
    req.voice_locale = Nullable::Value("fr".to_owned());
    req.language = Nullable::Value("en".to_owned());
    client
        .speech()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();

    let mut stream_req = SpeechRequest::new("hi");
    stream_req.voice_locale = Nullable::Value("en_gb".to_owned());
    stream_req.language = Nullable::Value("hi".to_owned());
    let mut stream = client
        .speech()
        .stream(&stream_req, &StreamOptions::default())
        .await
        .unwrap();
    assert!(stream.next().await.is_none(), "ends at [DONE]");

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    let body: Value = serde_json::from_str(&reqs[0].body_text()).unwrap();
    assert_eq!(body["voice_locale"], json!("fr"));
    assert_eq!(body["language"], json!("en"));
    assert!(body.get("stream").is_none(), "complete never streams");
    let body: Value = serde_json::from_str(&reqs[1].body_text()).unwrap();
    assert_eq!(body["voice_locale"], json!("en_gb"));
    assert_eq!(body["language"], json!("hi"));
    assert_eq!(body["stream"], json!(true));
}

#[tokio::test]
async fn speech_extra_collision_rejects_voice_locale_and_language() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());

    for key in ["voice_locale", "language"] {
        let mut req = SpeechRequest::new("hi");
        req.extra.insert(key.to_owned(), json!("x"));
        let err = client
            .speech()
            .complete(&req, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "extra" }),
            "{key}: {err:?}"
        );

        let mut req = SpeechRequest::new("hi");
        req.extra.insert(key.to_owned(), json!("x"));
        let err = client
            .speech()
            .stream(&req, &StreamOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "extra" }),
            "{key}: {err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn transcriptions_complete_sends_repeated_languages_fields() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"model": "voxtral-mini-latest", "text": "hello", "language": "en"}),
    )])
    .await;
    let mut req = TranscriptionRequest::new("voxtral-mini-latest");
    req.file = Some(TranscriptionFile::new("audio.wav", b"RIFF....".to_vec()));
    req.languages = Nullable::Value(vec!["en".to_owned(), "fr".to_owned()]);

    client(&stub.base_url())
        .transcriptions()
        .complete(&req, &RequestOptions::default())
        .await
        .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/audio/transcriptions");
    let body = reqs[0].body_text();
    for needle in [
        "name=\"languages\"\r\n\r\nen\r\n",
        "name=\"languages\"\r\n\r\nfr\r\n",
        "name=\"model\"\r\n\r\nvoxtral-mini-latest\r\n",
    ] {
        assert!(body.contains(needle), "{body} missing {needle:?}");
    }
    assert!(!body.contains("name=\"language\"\r\n"), "{body}");
}

#[tokio::test]
async fn transcription_connect_maps_languages_and_flush_audio_now_on_the_wire() {
    let (base, server) = ws_server(|mut ws| async move {
        send(&mut ws, transcription_created()).await;
        let mut received = Vec::new();
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    let done = value["type"] == "input_audio.end";
                    received.push(value);
                    if done {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        send(&mut ws, json!({"type": "echo", "received": received})).await;
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, Message::Close(_)) {
                break;
            }
        }
    })
    .await;

    let c = client(&base);
    let mut req = TranscriptionConnectRequest::new("m");
    req.languages = Some(vec!["en".to_owned(), "fr".to_owned()]);
    let mut conn = c.realtime_ws().connect_transcription(&req).await.unwrap();

    conn.flush_audio_now().await.unwrap();
    conn.end_audio().await.unwrap();

    let event = conn.next_event().await.unwrap().unwrap();
    let TranscriptionEvent::Unknown(echo) = event else {
        panic!("expected echo")
    };
    let received = echo.content["received"].as_array().unwrap();
    assert_eq!(
        received[0],
        json!({"type": "session.update", "session": {"languages": ["en", "fr"]}})
    );
    assert_eq!(received[1], json!({"type": "input_audio.flush_now"}));
    assert_eq!(received[2], json!({"type": "input_audio.end"}));

    conn.close().await.unwrap();
    server.await.unwrap();
}

#[test]
fn transcription_flush_done_event_parses_and_round_trips() {
    let raw = json!({"type": "transcription.flush_done"});
    let event = TranscriptionEvent::parse_json(&raw.to_string());
    let TranscriptionEvent::FlushDone(done) = &event else {
        panic!("expected FlushDone, got {event:?}")
    };
    assert!(done.extra.is_empty());
    assert_eq!(serde_json::to_value(&event).unwrap(), raw);

    let raw = json!({"type": "transcription.flush_done", "x": 1});
    let event = TranscriptionEvent::parse_json(&raw.to_string());
    let TranscriptionEvent::FlushDone(done) = &event else {
        panic!("expected FlushDone, got {event:?}")
    };
    assert_eq!(done.extra.get("x"), Some(&json!(1)));
    assert_eq!(serde_json::to_value(&event).unwrap(), raw);
}

#[tokio::test]
async fn speech_session_decodes_language() {
    let (base, server) = ws_server(|mut ws| async move {
        send(
            &mut ws,
            json!({
                "type": "session.created",
                "session": {
                    "request_id": "req-9",
                    "model": "m",
                    "is_ref_audio": false,
                    "streaming_mode": "responsive",
                    "response_format": "pcm",
                    "expressiveness": 1.0,
                    "voice": "alloy",
                    "language": "en",
                    "future": true
                }
            }),
        )
        .await;
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, Message::Close(_)) {
                break;
            }
        }
    })
    .await;

    let c = client(&base);
    let mut conn = c
        .realtime_ws()
        .connect_speech(&SpeechConnectRequest::new("m"))
        .await
        .unwrap();
    assert_eq!(conn.session().language, Nullable::Value("en".to_owned()));
    assert_eq!(conn.session().extra.get("future"), Some(&json!(true)));

    conn.close().await.unwrap();
    server.await.unwrap();
}

#[test]
fn session_updates_serialize_the_new_fields_and_is_empty() {
    let mut speech = SpeechSessionUpdate::default();
    assert!(speech.is_empty());
    assert_eq!(serde_json::to_value(&speech).unwrap(), json!({}));
    speech.language = Nullable::Value("en".to_owned());
    speech.voice_locale = Nullable::Value("fr".to_owned());
    assert!(!speech.is_empty());
    assert_eq!(
        serde_json::to_value(&speech).unwrap(),
        json!({"language": "en", "voice_locale": "fr"})
    );

    let mut transcription = TranscriptionSessionUpdate::default();
    assert!(transcription.is_empty());
    transcription.languages = Nullable::Value(vec!["en".to_owned(), "fr".to_owned()]);
    assert!(!transcription.is_empty());
    assert_eq!(
        serde_json::to_value(&transcription).unwrap(),
        json!({"languages": ["en", "fr"]})
    );
}
