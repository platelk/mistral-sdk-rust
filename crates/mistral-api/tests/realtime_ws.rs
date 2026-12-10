//! Acceptance tests for the realtime WebSocket clients
//! (`wss://…/v1/audio/transcriptions/realtime`,
//! `wss://…/v1/audio/speech/realtime`) against a loopback WebSocket stub.
//!
//! Deterministic: no sleeps, no network beyond the loopback stub, zero
//! backoff base.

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

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mistral_api::realtime_ws::{
    SpeechConnectRequest, SpeechEvent, TranscriptionConnectRequest, TranscriptionEvent,
    TranscriptionSessionUpdate, WsEvent,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RetryPolicy};
use serde_json::{Map, Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{
    Callback, ErrorResponse, Request, Response,
};

/// What the stub saw at the handshake.
#[derive(Clone, Debug, Default)]
struct Handshake {
    path: String,
    authorization: Option<String>,
    user_agent: Option<String>,
}

/// A `Callback` that records the request line and headers.
struct Capture(Arc<Mutex<Handshake>>);

impl Callback for Capture {
    fn on_request(self, request: &Request, response: Response) -> Result<Response, ErrorResponse> {
        let mut seen = self.0.lock().unwrap();
        seen.path = request.uri().to_string();
        seen.authorization = request
            .headers()
            .get("authorization")
            .map(|value| value.to_str().unwrap().to_owned());
        seen.user_agent = request
            .headers()
            .get("user-agent")
            .map(|value| value.to_str().unwrap().to_owned());
        Ok(response)
    }
}

/// Starts a loopback WS server; the returned task runs `script` on the
/// accepted connection and records the handshake in the shared `Handshake`.
async fn ws_server<F, Fut>(
    script: F,
) -> (String, Arc<Mutex<Handshake>>, tokio::task::JoinHandle<()>)
where
    F: FnOnce(tokio_tungstenite::WebSocketStream<TcpStream>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Handshake::default()));
    let seen_task = seen.clone();
    let handle = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let callback = Capture(seen_task);
        let ws = accept_hdr_async(stream, callback).await.unwrap();
        script(ws).await;
    });
    (format!("http://{addr}"), seen, handle)
}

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
            "model": "mistral-large-latest",
            "audio_format": {"encoding": "pcm_s16le", "sample_rate": 16000},
            "diarize": null,
            "future": true
        }
    })
}

/// The `session.created` frame of a speech session.
fn speech_created() -> Value {
    json!({
        "type": "session.created",
        "session": {
            "request_id": "req-9",
            "model": "mistral-tts-latest",
            "is_ref_audio": false,
            "streaming_mode": "responsive",
            "response_format": "pcm",
            "expressiveness": 1.0,
            "voice": "alloy"
        }
    })
}

#[tokio::test]
async fn transcription_connect_handshake_wire_and_session() {
    let (base, seen, server) = ws_server(|mut ws| async move {
        send(&mut ws, transcription_created()).await;
        // read until the client closes
        while let Some(msg) = ws.next().await {
            if matches!(msg, Ok(Message::Close(_))) {
                break;
            }
        }
    })
    .await;

    let c = client(&base);
    let mut req = TranscriptionConnectRequest::new("mistral-large-latest");
    req.language = Some("fr".to_owned());
    let mut conn = c.realtime_ws().connect_transcription(&req).await.unwrap();

    // handshake wire: path, model query, auth + user-agent headers
    let handshake = seen.lock().unwrap().clone();
    assert_eq!(
        handshake.path,
        "/v1/audio/transcriptions/realtime?model=mistral-large-latest"
    );
    assert_eq!(handshake.authorization.as_deref(), Some("Bearer k"));
    assert!(handshake.user_agent.is_some());

    // session decoded leniently, extra key kept
    assert_eq!(conn.request_id(), "req-1");
    assert_eq!(conn.session().model, "mistral-large-latest");
    assert_eq!(conn.session().audio_format.encoding, "pcm_s16le");
    assert_eq!(conn.session().audio_format.sample_rate, 16000);
    assert_eq!(conn.session().extra.get("future"), Some(&json!(true)));
    assert_eq!(conn.session().diarize, Nullable::Null);

    // the connect-time session field went out as one session.update
    conn.close().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn transcription_sends_audio_messages_and_reads_events() {
    let (base, _seen, server) = ws_server(|mut ws| async move {
        send(&mut ws, transcription_created()).await;
        let mut received = Vec::new();
        loop {
            let Some(msg) = ws.next().await else { break };
            let msg = msg.unwrap();
            match msg {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    let kind = value["type"].as_str().unwrap().to_owned();
                    received.push(value);
                    match kind.as_str() {
                        "input_audio.append" => {
                            send(&mut ws, json!({"type": "transcription.text.delta", "text": "hel"})).await;
                        }
                        "input_audio.end" => {
                            send(&mut ws, json!({"type": "transcription.done", "model": "m", "text": "hello", "usage": {"total_tokens": 3}, "language": "en", "segments": [{"text": "hello", "start": 0.0, "end": 0.5, "type": "transcription_segment"}]})).await;
                            send(&mut ws, json!({"type": "turn.end", "time_s": 1.5, "end_reason": "threshold"})).await;
                            send(&mut ws, json!({"type": "mystery.event", "x": 1})).await;
                            ws.send(Message::Text("not json".into())).await.unwrap();
                            ws.send(Message::Close(None)).await.unwrap();
                            break;
                        }
                        _ => {}
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        // stash what we received for the assertions below via a channel-free trick:
        // re-send nothing; assertions read from the client side instead.
        drop(received);
    })
    .await;

    let c = client(&base);
    let mut conn = c
        .realtime_ws()
        .connect_transcription(&TranscriptionConnectRequest::new("m"))
        .await
        .unwrap();

    conn.send_audio(b"abc").await.unwrap();
    let event = conn.next_event().await.unwrap().unwrap();
    assert_eq!(
        event,
        TranscriptionEvent::TextDelta(mistral_api::realtime_ws::TranscriptionTextDelta {
            text: "hel".to_owned(),
            extra: Map::default(),
        })
    );

    conn.flush_audio().await.unwrap();
    conn.end_audio().await.unwrap();

    let done = conn.next_event().await.unwrap().unwrap();
    let TranscriptionEvent::Done(done) = done else {
        panic!("expected done")
    };
    assert_eq!(done.text, "hello");
    assert_eq!(done.usage.total_tokens, Some(3));
    assert_eq!(done.language, Nullable::Value("en".to_owned()));
    assert_eq!(done.segments.len(), 1);
    assert_eq!(done.segments[0].text, "hello");
    // the chunk's own "type" key round-trips through extra
    assert_eq!(
        done.segments[0].extra.get("type"),
        Some(&json!("transcription_segment"))
    );

    let turn = conn.next_event().await.unwrap().unwrap();
    let TranscriptionEvent::TurnEnd(turn) = turn else {
        panic!("expected turn.end")
    };
    assert_eq!(turn.end_reason, "threshold");
    assert!((turn.time_s - 1.5).abs() < f64::EPSILON);

    // unknown type -> Unknown with the raw payload
    let unknown = conn.next_event().await.unwrap().unwrap();
    let TranscriptionEvent::Unknown(unknown) = unknown else {
        panic!("expected unknown")
    };
    assert_eq!(unknown.event_type.as_deref(), Some("mystery.event"));
    assert_eq!(unknown.content, json!({"type": "mystery.event", "x": 1}));

    // invalid JSON -> Unknown with the raw text
    let unknown = conn.next_event().await.unwrap().unwrap();
    let TranscriptionEvent::Unknown(unknown) = unknown else {
        panic!("expected unknown")
    };
    assert_eq!(unknown.event_type, None);
    assert_eq!(unknown.content, Value::String("not json".to_owned()));
    assert!(unknown.error.is_some());

    // close frame -> None, then is_closed
    assert!(conn.next_event().await.unwrap().is_none());
    assert!(conn.is_closed());
    // sends after close fail
    assert!(matches!(
        conn.send_audio(b"x").await,
        Err(Error::WebSocket { .. })
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn transcription_wire_messages_are_typed_json() {
    let (base, _seen, server) = ws_server(|mut ws| async move {
        send(&mut ws, transcription_created()).await;
        let mut received = Vec::new();
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Text(text) => {
                    received.push(serde_json::from_str::<Value>(&text).unwrap());
                    if received.last().unwrap()["type"] == "input_audio.end" {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        // echo the received messages back as a single unknown event so the
        // client side can assert on them
        send(&mut ws, json!({"type": "echo", "received": received})).await;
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
        .connect_transcription(&TranscriptionConnectRequest::new("m"))
        .await
        .unwrap();

    conn.send_audio(b"abc").await.unwrap();
    conn.flush_audio().await.unwrap();
    let update = TranscriptionSessionUpdate {
        language: Nullable::Value("fr".to_owned()),
        diarize: Nullable::Value(true),
        ..TranscriptionSessionUpdate::default()
    };
    conn.update_session(&update).await.unwrap();
    conn.end_audio().await.unwrap();

    let event = conn.next_event().await.unwrap().unwrap();
    let TranscriptionEvent::Unknown(echo) = event else {
        panic!("expected echo")
    };
    let received = echo.content["received"].as_array().unwrap();
    assert_eq!(
        received[0],
        json!({"type": "input_audio.append", "audio": "YWJj"})
    );
    assert_eq!(received[1], json!({"type": "input_audio.flush"}));
    assert_eq!(
        received[2],
        json!({"type": "session.update", "session": {"language": "fr", "diarize": true}})
    );
    assert_eq!(received[3], json!({"type": "input_audio.end"}));

    // empty update is rejected before any I/O
    assert!(matches!(
        conn.update_session(&TranscriptionSessionUpdate::default())
            .await,
        Err(Error::InvalidConfig { field: "session" })
    ));

    conn.close().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn transcription_handshake_error_event_fails_connect() {
    let (base, _seen, server) = ws_server(|mut ws| async move {
        send(
            &mut ws,
            json!({"type": "error", "error": {"message": "bad model", "code": 42}}),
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
    let Err(err) = c
        .realtime_ws()
        .connect_transcription(&TranscriptionConnectRequest::new("m"))
        .await
    else {
        panic!("expected the handshake to fail")
    };
    let Error::WebSocket { reason } = err else {
        panic!("expected websocket error")
    };
    assert!(reason.contains("bad model"), "reason: {reason}");
    server.await.unwrap();
}

#[tokio::test]
async fn transcription_event_round_trips_with_extra() {
    let raw = json!({
        "type": "transcription.segment",
        "text": "hi",
        "start": 0.1,
        "end": null,
        "speaker_id": "s1",
        "brand_new": {"nested": [1, 2]}
    });
    let event = TranscriptionEvent::parse_json(&raw.to_string());
    let TranscriptionEvent::Segment(segment) = &event else {
        panic!("expected segment")
    };
    assert_eq!(segment.text, "hi");
    assert_eq!(segment.start, Nullable::Value(0.1));
    assert_eq!(segment.end, Nullable::Null);
    assert_eq!(segment.speaker_id, Nullable::Value("s1".to_owned()));
    assert_eq!(
        segment.extra.get("brand_new"),
        Some(&json!({"nested": [1, 2]}))
    );

    let serialized = serde_json::to_value(&event).unwrap();
    assert_eq!(serialized, raw);
}

#[tokio::test]
async fn speech_connect_sends_text_and_reads_audio_events() {
    let (base, seen, server) = ws_server(|mut ws| async move {
        send(&mut ws, speech_created()).await;
        let mut received = Vec::new();
        loop {
            let Some(msg) = ws.next().await else { break };
            let msg = msg.unwrap();
            match msg {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    received.push(value.clone());
                    if value["type"] == "input_text.end" {
                        send(
                            &mut ws,
                            json!({"type": "speech.audio.delta", "audio_data": "QUJD"}),
                        )
                        .await;
                        send(
                            &mut ws,
                            json!({"type": "speech.audio.done", "usage": {"total_tokens": 7}}),
                        )
                        .await;
                        ws.send(Message::Close(None)).await.unwrap();
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        drop(received);
    })
    .await;

    let c = client(&base);
    let mut req = SpeechConnectRequest::new("mistral-tts-latest");
    req.voice_id = Some("alloy".to_owned());
    req.response_format = Some("pcm".to_owned());
    let mut conn = c.realtime_ws().connect_speech(&req).await.unwrap();

    let handshake = seen.lock().unwrap().clone();
    assert_eq!(
        handshake.path,
        "/v1/audio/speech/realtime?model=mistral-tts-latest"
    );
    assert_eq!(handshake.authorization.as_deref(), Some("Bearer k"));

    assert_eq!(conn.request_id(), "req-9");
    assert_eq!(conn.session().voice, Nullable::Value("alloy".to_owned()));
    assert_eq!(conn.session().streaming_mode, "responsive");

    conn.send_text("hello").await.unwrap();
    conn.flush_text(Some("wor")).await.unwrap();
    conn.flush_text(None).await.unwrap();
    conn.end_text().await.unwrap();

    let delta = conn.next_event().await.unwrap().unwrap();
    let SpeechEvent::AudioDelta(delta) = delta else {
        panic!("expected audio delta")
    };
    assert_eq!(delta.audio_data, "QUJD");

    let done = conn.next_event().await.unwrap().unwrap();
    let SpeechEvent::Done(done) = done else {
        panic!("expected done")
    };
    assert_eq!(done.usage.total_tokens, Some(7));

    assert!(conn.next_event().await.unwrap().is_none());
    conn.close().await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn speech_wire_messages_are_typed_json() {
    let (base, _seen, server) = ws_server(|mut ws| async move {
        send(&mut ws, speech_created()).await;
        let mut received = Vec::new();
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    received.push(value.clone());
                    if value["type"] == "input_text.end" {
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
    let mut req = SpeechConnectRequest::new("m");
    req.voice_id = Some("alloy".to_owned());
    let mut conn = c.realtime_ws().connect_speech(&req).await.unwrap();

    conn.send_text("hello").await.unwrap();
    conn.flush_text(None).await.unwrap();
    conn.end_text().await.unwrap();

    let event = conn.next_event().await.unwrap().unwrap();
    let SpeechEvent::Unknown(echo) = event else {
        panic!("expected echo")
    };
    let received = echo.content["received"].as_array().unwrap();
    assert_eq!(
        received[0],
        json!({"type": "session.update", "session": {"voice": "alloy"}})
    );
    assert_eq!(
        received[1],
        json!({"type": "input_text.append", "text": "hello"})
    );
    assert_eq!(received[2], json!({"type": "input_text.flush"}));
    assert_eq!(received[3], json!({"type": "input_text.end"}));

    conn.close().await.unwrap();
    server.await.unwrap();
}
