//! Realtime WebSocket API: `wss://…/v1/audio/transcriptions/realtime` and
//! `wss://…/v1/audio/speech/realtime`.
//!
//! The HTTP surface of realtime sessions (`POST /v1/client/sessions`) lives
//! in [`crate::realtime_sessions`]; this module is the WebSocket transport
//! the Python SDK exposes as `mistralai.extra.realtime`. A connection is
//! opened with [`RealtimeWs::connect_transcription`] or
//! [`RealtimeWs::connect_speech`], which performs the handshake (the server
//! must answer with a `session.created` event) and returns a typed
//! connection. Client-to-server messages are JSON text frames
//! (`input_audio.*`, `input_text.*`, `session.update`); server-to-client
//! messages are parsed leniently into [`TranscriptionEvent`] /
//! [`SpeechEvent`], with an [`UnknownEvent`] fallback that keeps the raw
//! payload, so unknown or malformed events never fail the stream and every
//! known event round-trips with its unmodelled keys in `extra`.
//!
//! `https` base URLs map to `wss`, `http` to `ws` (the latter requires
//! [`ClientBuilder::allow_insecure_http`](crate::ClientBuilder::allow_insecure_http)).
//! TLS uses the platform verifier, like the HTTP transport.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
};

use crate::{Client, Error, Nullable, Usage};

/// The `/v1/audio/transcriptions/realtime` WebSocket path.
const TRANSCRIPTION_PATH: &str = "/v1/audio/transcriptions/realtime";
/// The `/v1/audio/speech/realtime` WebSocket path.
const SPEECH_PATH: &str = "/v1/audio/speech/realtime";

/// The base64 engine used for `input_audio.append` payloads.
const BASE64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

impl Client {
    /// Returns the realtime WebSocket accessor.
    #[must_use]
    pub fn realtime_ws(&self) -> RealtimeWs<'_> {
        RealtimeWs { client: self }
    }
}

/// The typed accessor of the realtime WebSocket endpoints.
#[derive(Clone, Copy, Debug)]
pub struct RealtimeWs<'a> {
    client: &'a Client,
}

impl RealtimeWs<'_> {
    /// Opens a realtime transcription connection: builds the `wss` URL,
    /// performs the handshake (waiting for `session.created`) and applies
    /// the session fields of `req` as one `session.update` message.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for a bad base URL, [`Error::WebSocket`]
    /// when the handshake fails (transport, timeout, an `error` event, or a
    /// close before `session.created`), [`Error::Decode`] when the
    /// `session.created` payload does not decode.
    pub async fn connect_transcription(
        &self,
        req: &TranscriptionConnectRequest,
    ) -> Result<TranscriptionConnection, Error> {
        let (mut ws, timeout) = connect_ws(self.client, TRANSCRIPTION_PATH, &req.model).await?;
        let (session, initial) = handshake::<TranscriptionEvent>(&mut ws, timeout).await?;
        let session = match session {
            TranscriptionEvent::SessionCreated(created) => created.session,
            _ => {
                return Err(Error::WebSocket {
                    reason: "handshake did not end on session.created".to_owned(),
                });
            }
        };
        let mut conn = TranscriptionConnection {
            ws,
            session,
            initial,
            closed: false,
            timeout,
        };
        if let Some(update) = req.session_update() {
            conn.update_session(&update).await?;
        }
        Ok(conn)
    }

    /// Opens a realtime speech connection: same handshake as
    /// [`RealtimeWs::connect_transcription`], then applies the session
    /// fields of `req` as one `session.update` message.
    ///
    /// # Errors
    ///
    /// Same as [`RealtimeWs::connect_transcription`].
    pub async fn connect_speech(
        &self,
        req: &SpeechConnectRequest,
    ) -> Result<SpeechConnection, Error> {
        let (mut ws, timeout) = connect_ws(self.client, SPEECH_PATH, &req.model).await?;
        let (session, initial) = handshake::<SpeechEvent>(&mut ws, timeout).await?;
        let session = match session {
            SpeechEvent::SessionCreated(created) => created.session,
            _ => {
                return Err(Error::WebSocket {
                    reason: "handshake did not end on session.created".to_owned(),
                });
            }
        };
        let mut conn = SpeechConnection {
            ws,
            session,
            initial,
            closed: false,
            timeout,
        };
        if let Some(update) = req.session_update() {
            conn.update_session(&update).await?;
        }
        Ok(conn)
    }
}

/// Builds the `ws`/`wss` URL for `path` and connects, adding the
/// `Authorization: Bearer` and user-agent handshake headers.
async fn connect_ws(
    client: &Client,
    path: &str,
    model: &str,
) -> Result<(WebSocketStream<MaybeTlsStream<TcpStream>>, Duration), Error> {
    let base = client.base();
    let mut url = base
        .join(path)
        .map_err(|_| Error::InvalidConfig { field: "base_url" })?;
    let scheme = match base.scheme() {
        "https" => "wss",
        "http" => "ws",
        _ => return Err(Error::InvalidConfig { field: "base_url" }),
    };
    url.set_scheme(scheme)
        .map_err(|()| Error::InvalidConfig { field: "base_url" })?;
    url.query_pairs_mut().append_pair("model", model);

    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|err| Error::WebSocket {
            reason: err.to_string(),
        })?;
    let auth = HeaderValue::from_str(&client.authorization().await?)
        .map_err(|_| Error::InvalidConfig { field: "auth" })?;
    request.headers_mut().insert("authorization", auth);
    let agent = HeaderValue::from_str(client.user_agent()).map_err(|_| Error::InvalidConfig {
        field: "user_agent",
    })?;
    request.headers_mut().insert("user-agent", agent);

    let connector = tls_connector()?;
    let (ws, _response) = connect_async_tls_with_config(request, None, true, Some(connector))
        .await
        .map_err(|err| Error::WebSocket {
            reason: err.to_string(),
        })?;
    Ok((ws, client.timeout()))
}

/// The rustls connector for `wss://`: the platform verifier, like the HTTP
/// transport, with `http/1.1` ALPN. `ws://` URLs skip TLS entirely.
fn tls_connector() -> Result<Connector, Error> {
    use rustls_platform_verifier::ConfigVerifierExt as _;
    let mut config =
        rustls::ClientConfig::with_platform_verifier().map_err(|err| Error::WebSocket {
            reason: err.to_string(),
        })?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Connector::Rustls(Arc::new(config)))
}

/// A client-to-server WebSocket message: a constant `type` tag plus a
/// flattened payload object.
#[derive(Serialize)]
struct WsMessage<T: Serialize> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(flatten)]
    payload: T,
}

/// Serializes and sends one text frame.
async fn send_json<T: Serialize>(
    ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    kind: &'static str,
    payload: &T,
) -> Result<(), Error> {
    let text = serde_json::to_string(&WsMessage { kind, payload })
        .map_err(|source| Error::Decode { source })?;
    ws.send(Message::Text(text.into()))
        .await
        .map_err(|err| Error::WebSocket {
            reason: err.to_string(),
        })
}

/// Reads one server frame and parses it into `E`; `Ok(None)` on a close
/// frame. Ping frames are answered and skipped.
async fn recv_event<E: WsEvent>(
    ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    timeout: Duration,
) -> Result<Option<E>, Error> {
    loop {
        let frame = tokio::time::timeout(timeout, ws.next())
            .await
            .map_err(|_| Error::Timeout)?
            .transpose()
            .map_err(|err| Error::WebSocket {
                reason: err.to_string(),
            })?;
        match frame {
            None | Some(Message::Close(_)) => return Ok(None),
            Some(Message::Text(text)) => return Ok(Some(E::parse_json(text.as_str()))),
            Some(Message::Binary(bytes)) => {
                return Ok(Some(E::parse_json(&String::from_utf8_lossy(&bytes))));
            }
            Some(Message::Ping(payload)) => {
                ws.send(Message::Pong(payload))
                    .await
                    .map_err(|err| Error::WebSocket {
                        reason: err.to_string(),
                    })?;
            }
            Some(Message::Pong(_) | Message::Frame(_)) => {}
        }
    }
}

/// The handshake: read events until `session.created`, collecting every
/// event read (including the terminating one) for replay. An `error` event
/// or a close before `session.created` fails the connect.
async fn handshake<E: WsEvent>(
    ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    timeout: Duration,
) -> Result<(E, VecDeque<E>), Error> {
    let mut initial = VecDeque::new();
    loop {
        let Some(event) = recv_event::<E>(ws, timeout).await? else {
            return Err(Error::WebSocket {
                reason: "connection closed during the handshake".to_owned(),
            });
        };
        if event.is_error() {
            return Err(Error::WebSocket {
                reason: format!("server error during the handshake: {}", event.error_text()),
            });
        }
        let done = event.is_session_created();
        initial.push_back(event);
        if done {
            let last = initial.pop_back().ok_or(Error::WebSocket {
                reason: "handshake ended without an event".to_owned(),
            })?;
            return Ok((last, initial));
        }
    }
}

/// The behaviour shared by the two event enums: lenient parsing, the
/// handshake markers, and the error text.
pub trait WsEvent: Sized {
    /// Parses one JSON text frame; invalid JSON or an unknown/malformed
    /// `type` yields the `Unknown` variant, never an error.
    fn parse_json(text: &str) -> Self;
    /// Whether this is a `session.created` event.
    fn is_session_created(&self) -> bool;
    /// Whether this is an `error` event.
    fn is_error(&self) -> bool;
    /// The human-readable text of an `error` event.
    fn error_text(&self) -> String;
}

/// Extracts the message of an `error` event payload (`error.message` may be
/// a string or an object with a `detail` string).
fn error_message(detail: &RealtimeErrorDetail) -> String {
    match &detail.message {
        Value::String(text) => text.clone(),
        Value::Object(map) => map
            .get("detail")
            .and_then(Value::as_str)
            .map_or_else(|| "realtime error".to_owned(), str::to_owned),
        _ => "realtime error".to_owned(),
    }
}

/// Parses a JSON text frame into a `Value`, falling back to a raw string.
fn parse_value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::String(text.to_owned()))
}

/// The forward-compat fallback event: an unknown `type`, invalid JSON, or a
/// payload that failed to decode. The raw content is kept and re-serialised.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnknownEvent {
    /// The `type` of the frame, when it was a string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// The raw payload.
    pub content: Value,
    /// Why the payload did not decode, when it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Builds the `UnknownEvent` fallback for a payload with the given `type`.
fn unknown(event_type: Option<String>, content: Value, error: &str) -> UnknownEvent {
    UnknownEvent {
        event_type,
        content,
        error: Some(error.to_owned()),
    }
}

/// Deserializes the inner payload of an event: strips the top-level `type`
/// key (the enum re-adds it on serialisation) and keeps unmodelled keys in
/// `extra`.
fn decode_inner<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, String> {
    let mut stripped = value.clone();
    if let Value::Object(map) = &mut stripped {
        map.remove("type");
    }
    serde_json::from_value(stripped).map_err(|err| err.to_string())
}

/// Serializes an event variant: the inner payload plus the `type` tag.
fn encode_event<T: Serialize>(tag: &str, inner: &T) -> Result<Value, String> {
    let Value::Object(mut map) = serde_json::to_value(inner).map_err(|err| err.to_string())? else {
        return Err("event payload is not an object".to_owned());
    };
    map.insert("type".to_owned(), Value::String(tag.to_owned()));
    Ok(Value::Object(map))
}

// ---------------------------------------------------------------------------
// Shared wire types
// ---------------------------------------------------------------------------

/// The `audio_format` of a realtime session (`AudioFormat`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioFormat {
    /// The encoding, e.g. `pcm_s16le`.
    pub encoding: String,
    /// The sample rate in Hz.
    pub sample_rate: i64,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `turn_detection` configuration of a realtime session
/// (`TurnDetectionConfig`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnDetectionConfig {
    /// The start threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_threshold: Option<f64>,
    /// The eager-end threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eager_end_threshold: Option<f64>,
    /// The end threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_threshold: Option<f64>,
    /// The minimum silence in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_silence_ms: Option<i64>,
    /// The end timeout in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_timeout_ms: Nullable<i64>,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `error` payload of an `error` event (`Realtime*ErrorDetail`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RealtimeErrorDetail {
    /// The human-readable message: a string, or an object with a `detail`
    /// string.
    pub message: Value,
    /// The internal error code.
    pub code: i64,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One segment of a finished transcription (`TranscriptionSegmentChunk`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionSegmentChunk {
    /// The segment text.
    pub text: String,
    /// The start time in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start: Nullable<f64>,
    /// The end time in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end: Nullable<f64>,
    /// The confidence score.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub score: Nullable<f64>,
    /// The speaker id, when diarization is on.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub speaker_id: Nullable<String>,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------
// Realtime transcription
// ---------------------------------------------------------------------------

/// The `session` object of a transcription event
/// (`RealtimeTranscriptionSession`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionSession {
    /// The request id.
    pub request_id: String,
    /// The model.
    pub model: String,
    /// The audio format.
    pub audio_format: AudioFormat,
    /// The target streaming delay in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub target_streaming_delay_ms: Nullable<i64>,
    /// Whether diarization is on.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub diarize: Nullable<bool>,
    /// Phrases to bias transcription towards.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub context_bias: Nullable<Vec<String>>,
    /// The BCP 47 language tag of the input audio.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// Reference audio for known speakers, keyed by speaker name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub speaker_references: Nullable<BTreeMap<String, String>>,
    /// The turn-detection configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub turn_detection: Nullable<TurnDetectionConfig>,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `session.created` event (`RealtimeTranscriptionSessionCreated`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionSessionCreated {
    /// The created session.
    pub session: TranscriptionSession,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `session.updated` event (`RealtimeTranscriptionSessionUpdated`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionSessionUpdated {
    /// The updated session.
    pub session: TranscriptionSession,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An `error` event (`RealtimeTranscriptionError`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionErrorEvent {
    /// The error detail.
    pub error: RealtimeErrorDetail,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `transcription.language` event (`TranscriptionStreamLanguage`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionLanguage {
    /// The detected audio language.
    pub audio_language: String,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `transcription.segment` event (`TranscriptionStreamSegmentDelta`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionSegment {
    /// The segment text.
    pub text: String,
    /// The start time in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start: Nullable<f64>,
    /// The end time in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end: Nullable<f64>,
    /// The speaker id, when diarization is on.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub speaker_id: Nullable<String>,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `transcription.text.delta` event (`TranscriptionStreamTextDelta`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionTextDelta {
    /// The text delta.
    pub text: String,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `transcription.flush_done` event (`TranscriptionStreamFlushDone`):
/// every word spoken before the client's `input_audio.flush_now` has been
/// sent. Carries no payload beyond the type tag; unmodelled keys are kept
/// in `extra`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionFlushDone {
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `transcription.done` event (`TranscriptionStreamDone`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionDone {
    /// The model that produced the transcription.
    pub model: String,
    /// The full transcription text.
    pub text: String,
    /// The token usage.
    pub usage: Usage,
    /// The detected language.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// The final segments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<TranscriptionSegmentChunk>,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `turn.start` event (`TurnDetectionStartEvent`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnStart {
    /// The time in seconds.
    pub time_s: f64,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `turn.eager_end` event (`TurnDetectionEagerEndEvent`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnEagerEnd {
    /// The time in seconds.
    pub time_s: f64,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `turn.resume` event (`TurnDetectionResumeEvent`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnResume {
    /// The time in seconds.
    pub time_s: f64,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `turn.end` event (`TurnDetectionEndEvent`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnEnd {
    /// The time in seconds.
    pub time_s: f64,
    /// Why the turn ended, e.g. `threshold` or `timeout`.
    pub end_reason: String,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One server-to-client event of a realtime transcription connection.
#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptionEvent {
    /// `session.created`.
    SessionCreated(TranscriptionSessionCreated),
    /// `session.updated`.
    SessionUpdated(TranscriptionSessionUpdated),
    /// `error`.
    Error(TranscriptionErrorEvent),
    /// `transcription.language`.
    Language(TranscriptionLanguage),
    /// `transcription.segment`.
    Segment(TranscriptionSegment),
    /// `transcription.text.delta`.
    TextDelta(TranscriptionTextDelta),
    /// `transcription.done`.
    Done(TranscriptionDone),
    /// `transcription.flush_done`.
    FlushDone(TranscriptionFlushDone),
    /// `turn.start`.
    TurnStart(TurnStart),
    /// `turn.eager_end`.
    TurnEagerEnd(TurnEagerEnd),
    /// `turn.resume`.
    TurnResume(TurnResume),
    /// `turn.end`.
    TurnEnd(TurnEnd),
    /// Unknown `type`, invalid JSON, or a payload that failed to decode.
    Unknown(UnknownEvent),
}

impl WsEvent for TranscriptionEvent {
    fn parse_json(text: &str) -> Self {
        let value = parse_value(text);
        let event_type = match &value {
            Value::Object(map) => map.get("type").and_then(Value::as_str).map(str::to_owned),
            _ => None,
        };
        let fallback =
            |error: &str| Self::Unknown(unknown(event_type.clone(), value.clone(), error));
        let Some(tag) = event_type.clone() else {
            return fallback("missing/invalid 'type'");
        };
        match tag.as_str() {
            "session.created" => match decode_inner::<TranscriptionSessionCreated>(&value) {
                Ok(inner) => Self::SessionCreated(inner),
                Err(err) => fallback(&err),
            },
            "session.updated" => match decode_inner::<TranscriptionSessionUpdated>(&value) {
                Ok(inner) => Self::SessionUpdated(inner),
                Err(err) => fallback(&err),
            },
            "error" => match decode_inner::<TranscriptionErrorEvent>(&value) {
                Ok(inner) => Self::Error(inner),
                Err(err) => fallback(&err),
            },
            "transcription.language" => match decode_inner::<TranscriptionLanguage>(&value) {
                Ok(inner) => Self::Language(inner),
                Err(err) => fallback(&err),
            },
            "transcription.segment" => match decode_inner::<TranscriptionSegment>(&value) {
                Ok(inner) => Self::Segment(inner),
                Err(err) => fallback(&err),
            },
            "transcription.text.delta" => match decode_inner::<TranscriptionTextDelta>(&value) {
                Ok(inner) => Self::TextDelta(inner),
                Err(err) => fallback(&err),
            },
            "transcription.done" => match decode_inner::<TranscriptionDone>(&value) {
                Ok(inner) => Self::Done(inner),
                Err(err) => fallback(&err),
            },
            "transcription.flush_done" => match decode_inner::<TranscriptionFlushDone>(&value) {
                Ok(inner) => Self::FlushDone(inner),
                Err(err) => fallback(&err),
            },
            "turn.start" => match decode_inner::<TurnStart>(&value) {
                Ok(inner) => Self::TurnStart(inner),
                Err(err) => fallback(&err),
            },
            "turn.eager_end" => match decode_inner::<TurnEagerEnd>(&value) {
                Ok(inner) => Self::TurnEagerEnd(inner),
                Err(err) => fallback(&err),
            },
            "turn.resume" => match decode_inner::<TurnResume>(&value) {
                Ok(inner) => Self::TurnResume(inner),
                Err(err) => fallback(&err),
            },
            "turn.end" => match decode_inner::<TurnEnd>(&value) {
                Ok(inner) => Self::TurnEnd(inner),
                Err(err) => fallback(&err),
            },
            _ => fallback("unknown event type"),
        }
    }

    fn is_session_created(&self) -> bool {
        matches!(self, Self::SessionCreated(_))
    }

    fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    fn error_text(&self) -> String {
        match self {
            Self::Error(event) => error_message(&event.error),
            _ => String::new(),
        }
    }
}

impl<'de> Deserialize<'de> for TranscriptionEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::parse_json(&String::deserialize(deserializer)?))
    }
}

impl Serialize for TranscriptionEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::Error as _;
        let value = match self {
            Self::SessionCreated(inner) => encode_event("session.created", inner),
            Self::SessionUpdated(inner) => encode_event("session.updated", inner),
            Self::Error(inner) => encode_event("error", inner),
            Self::Language(inner) => encode_event("transcription.language", inner),
            Self::Segment(inner) => encode_event("transcription.segment", inner),
            Self::TextDelta(inner) => encode_event("transcription.text.delta", inner),
            Self::Done(inner) => encode_event("transcription.done", inner),
            Self::FlushDone(inner) => encode_event("transcription.flush_done", inner),
            Self::TurnStart(inner) => encode_event("turn.start", inner),
            Self::TurnEagerEnd(inner) => encode_event("turn.eager_end", inner),
            Self::TurnResume(inner) => encode_event("turn.resume", inner),
            Self::TurnEnd(inner) => encode_event("turn.end", inner),
            Self::Unknown(inner) => {
                let mut map = Map::new();
                if let Some(event_type) = &inner.event_type {
                    map.insert("type".to_owned(), Value::String(event_type.clone()));
                }
                if let Value::Object(content) = &inner.content {
                    for (key, val) in content {
                        map.insert(key.clone(), val.clone());
                    }
                } else {
                    map.insert("content".to_owned(), inner.content.clone());
                }
                if let Some(error) = &inner.error {
                    map.insert("error".to_owned(), Value::String(error.clone()));
                }
                Ok(Value::Object(map))
            }
        }
        .map_err(S::Error::custom)?;
        value.serialize(serializer)
    }
}

/// The `session` payload of a `session.update` message
/// (`RealtimeTranscriptionSessionUpdatePayload`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TranscriptionSessionUpdate {
    /// The audio format; rejected after audio starts.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub audio_format: Nullable<AudioFormat>,
    /// The target streaming delay; rejected after audio starts.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub target_streaming_delay_ms: Nullable<i64>,
    /// Inline speaker tagging; set before audio starts.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub diarize: Nullable<bool>,
    /// Phrases to bias transcription towards.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub context_bias: Nullable<Vec<String>>,
    /// The BCP 47 language tag of the input audio.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// BCP 47 language tags of the candidate languages; exclusive with
    /// `language`.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub languages: Nullable<Vec<String>>,
    /// Reference audio for known speakers, keyed by speaker name.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub speaker_references: Nullable<BTreeMap<String, String>>,
    /// The turn-detection configuration.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub turn_detection: Nullable<TurnDetectionConfig>,
}

impl TranscriptionSessionUpdate {
    /// Whether every field is absent.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.audio_format.is_absent()
            && self.target_streaming_delay_ms.is_absent()
            && self.diarize.is_absent()
            && self.context_bias.is_absent()
            && self.language.is_absent()
            && self.languages.is_absent()
            && self.speaker_references.is_absent()
            && self.turn_detection.is_absent()
    }
}

/// The body of [`RealtimeWs::connect_transcription`].
#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptionConnectRequest {
    /// The model, sent as the `model` query parameter.
    pub model: String,
    /// The audio format, applied as a `session.update` after the handshake.
    pub audio_format: Option<AudioFormat>,
    /// The target streaming delay in milliseconds.
    pub target_streaming_delay_ms: Option<i64>,
    /// Whether to diarize.
    pub diarize: Option<bool>,
    /// Phrases to bias transcription towards.
    pub context_bias: Option<Vec<String>>,
    /// The BCP 47 language tag of the input audio.
    pub language: Option<String>,
    /// BCP 47 language tags of the candidate languages; exclusive with
    /// `language`.
    pub languages: Option<Vec<String>>,
    /// Reference audio for known speakers, keyed by speaker name.
    pub speaker_references: Option<BTreeMap<String, String>>,
    /// The turn-detection configuration.
    pub turn_detection: Option<TurnDetectionConfig>,
}

impl TranscriptionConnectRequest {
    /// Builds a connect request with `model`.
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            audio_format: None,
            target_streaming_delay_ms: None,
            diarize: None,
            context_bias: None,
            language: None,
            languages: None,
            speaker_references: None,
            turn_detection: None,
        }
    }

    /// The `session.update` payload for the set fields, if any.
    fn session_update(&self) -> Option<TranscriptionSessionUpdate> {
        let update = TranscriptionSessionUpdate {
            audio_format: self
                .audio_format
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            target_streaming_delay_ms: self
                .target_streaming_delay_ms
                .map_or(Nullable::Absent, Nullable::Value),
            diarize: self.diarize.map_or(Nullable::Absent, Nullable::Value),
            context_bias: self
                .context_bias
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            language: self
                .language
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            languages: self
                .languages
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            speaker_references: self
                .speaker_references
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            turn_detection: self
                .turn_detection
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
        };
        if update.is_empty() {
            None
        } else {
            Some(update)
        }
    }
}

/// The payload of an `input_audio.append` message.
#[derive(Serialize)]
struct AudioAppend {
    audio: String,
}

/// The payload of a `session.update` message.
#[derive(Serialize)]
struct SessionUpdate<T: Serialize> {
    session: T,
}

/// A live realtime transcription connection.
pub struct TranscriptionConnection {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    session: TranscriptionSession,
    initial: VecDeque<TranscriptionEvent>,
    closed: bool,
    timeout: Duration,
}

impl TranscriptionConnection {
    /// The current session; `session.created`/`session.updated` events
    /// replace it as they arrive.
    #[must_use]
    pub fn session(&self) -> &TranscriptionSession {
        &self.session
    }

    /// The current session's request id.
    #[must_use]
    pub fn request_id(&self) -> &str {
        &self.session.request_id
    }

    /// Whether the connection was closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Sends one `input_audio.append` message: the raw PCM bytes of `audio`,
    /// base64-encoded, matching the session's `audio_format`.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the connection is closed or the send fails.
    pub async fn send_audio(&mut self, audio: &[u8]) -> Result<(), Error> {
        self.ensure_open()?;
        send_json(
            &mut self.ws,
            "input_audio.append",
            &AudioAppend {
                audio: BASE64.encode(audio),
            },
        )
        .await
    }

    /// Sends an `input_audio.flush` message.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the connection is closed or the send fails.
    pub async fn flush_audio(&mut self) -> Result<(), Error> {
        self.ensure_open()?;
        send_json(&mut self.ws, "input_audio.flush", &serde_json::Map::new()).await
    }

    /// Sends an `input_audio.flush_now` message: emit every word spoken so
    /// far without waiting for the transcription delay; the stream goes on.
    /// Answered by a `transcription.flush_done` event. Unlike
    /// [`TranscriptionConnection::flush_audio`], which ends the segment.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the connection is closed or the send fails.
    pub async fn flush_audio_now(&mut self) -> Result<(), Error> {
        self.ensure_open()?;
        send_json(
            &mut self.ws,
            "input_audio.flush_now",
            &serde_json::Map::new(),
        )
        .await
    }

    /// Sends an `input_audio.end` message; a no-op once closed.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the send fails.
    pub async fn end_audio(&mut self) -> Result<(), Error> {
        if self.closed {
            return Ok(());
        }
        send_json(&mut self.ws, "input_audio.end", &serde_json::Map::new()).await
    }

    /// Sends one `session.update` message.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `update` is empty, [`Error::WebSocket`]
    /// when the connection is closed or the send fails.
    pub async fn update_session(
        &mut self,
        update: &TranscriptionSessionUpdate,
    ) -> Result<(), Error> {
        if update.is_empty() {
            return Err(Error::InvalidConfig { field: "session" });
        }
        self.ensure_open()?;
        send_json(
            &mut self.ws,
            "session.update",
            &SessionUpdate { session: update },
        )
        .await
    }

    /// Reads the next server event; `Ok(None)` once the server closes the
    /// connection. Events read during the handshake are replayed first.
    ///
    /// # Errors
    ///
    /// [`Error::Timeout`] when no frame arrives within the client timeout,
    /// [`Error::WebSocket`] on a transport failure.
    pub async fn next_event(&mut self) -> Result<Option<TranscriptionEvent>, Error> {
        if let Some(event) = self.initial.pop_front() {
            self.apply(&event);
            return Ok(Some(event));
        }
        if self.closed {
            return Ok(None);
        }
        let event = recv_event::<TranscriptionEvent>(&mut self.ws, self.timeout).await?;
        if event.is_none() {
            self.closed = true;
        } else if let Some(event) = &event {
            self.apply(event);
        }
        Ok(event)
    }

    /// Sends a close frame (code 1000) and marks the connection closed.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the send fails.
    pub async fn close(&mut self) -> Result<(), Error> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        ws_close(&mut self.ws).await
    }

    /// Fails when the connection is closed.
    fn ensure_open(&self) -> Result<(), Error> {
        if self.closed {
            return Err(Error::WebSocket {
                reason: "connection is closed".to_owned(),
            });
        }
        Ok(())
    }

    /// Applies `session.created`/`session.updated` to the current session.
    fn apply(&mut self, event: &TranscriptionEvent) {
        match event {
            TranscriptionEvent::SessionCreated(created) => self.session = created.session.clone(),
            TranscriptionEvent::SessionUpdated(updated) => {
                self.session = updated.session.clone();
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Realtime speech
// ---------------------------------------------------------------------------

/// The `session` object of a speech event (`RealtimeSpeechSession`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechSession {
    /// The request id.
    pub request_id: String,
    /// The model.
    pub model: String,
    /// Whether reference audio is used.
    pub is_ref_audio: bool,
    /// The streaming mode, `responsive` or `long_form`.
    pub streaming_mode: String,
    /// The audio format of `speech.audio.delta` events, e.g. `pcm`.
    pub response_format: String,
    /// The expressiveness.
    pub expressiveness: f64,
    /// The preset voice identifier.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub voice: Nullable<String>,
    /// Whether the server's audio watermark is applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub watermarking: Nullable<bool>,
    /// Pronunciation hints mapping a word to its ordered IPA phones.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub phoneme_hints: Nullable<BTreeMap<String, Vec<String>>>,
    /// The base language code of the spoken language.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `session.created` event (`RealtimeSpeechSessionCreated`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechSessionCreated {
    /// The created session.
    pub session: SpeechSession,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `session.updated` event (`RealtimeSpeechSessionUpdated`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechSessionUpdated {
    /// The updated session.
    pub session: SpeechSession,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An `error` event (`RealtimeSpeechError`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechErrorEvent {
    /// The error detail.
    pub error: RealtimeErrorDetail,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `speech.audio.delta` event (`SpeechStreamAudioDelta`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechAudioDelta {
    /// The base64-encoded audio chunk.
    pub audio_data: String,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `speech.audio.done` event (`SpeechStreamDone`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechDone {
    /// The token usage.
    pub usage: Usage,
    /// Extra fields the crate does not model, re-serialised unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One server-to-client event of a realtime speech connection.
#[derive(Clone, Debug, PartialEq)]
pub enum SpeechEvent {
    /// `session.created`.
    SessionCreated(SpeechSessionCreated),
    /// `session.updated`.
    SessionUpdated(SpeechSessionUpdated),
    /// `error`.
    Error(SpeechErrorEvent),
    /// `speech.audio.delta`.
    AudioDelta(SpeechAudioDelta),
    /// `speech.audio.done`.
    Done(SpeechDone),
    /// Unknown `type`, invalid JSON, or a payload that failed to decode.
    Unknown(UnknownEvent),
}

impl WsEvent for SpeechEvent {
    fn parse_json(text: &str) -> Self {
        let value = parse_value(text);
        let event_type = match &value {
            Value::Object(map) => map.get("type").and_then(Value::as_str).map(str::to_owned),
            _ => None,
        };
        let fallback =
            |error: &str| Self::Unknown(unknown(event_type.clone(), value.clone(), error));
        let Some(tag) = event_type.clone() else {
            return fallback("missing/invalid 'type'");
        };
        match tag.as_str() {
            "session.created" => match decode_inner::<SpeechSessionCreated>(&value) {
                Ok(inner) => Self::SessionCreated(inner),
                Err(err) => fallback(&err),
            },
            "session.updated" => match decode_inner::<SpeechSessionUpdated>(&value) {
                Ok(inner) => Self::SessionUpdated(inner),
                Err(err) => fallback(&err),
            },
            "error" => match decode_inner::<SpeechErrorEvent>(&value) {
                Ok(inner) => Self::Error(inner),
                Err(err) => fallback(&err),
            },
            "speech.audio.delta" => match decode_inner::<SpeechAudioDelta>(&value) {
                Ok(inner) => Self::AudioDelta(inner),
                Err(err) => fallback(&err),
            },
            "speech.audio.done" => match decode_inner::<SpeechDone>(&value) {
                Ok(inner) => Self::Done(inner),
                Err(err) => fallback(&err),
            },
            _ => fallback("unknown event type"),
        }
    }

    fn is_session_created(&self) -> bool {
        matches!(self, Self::SessionCreated(_))
    }

    fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    fn error_text(&self) -> String {
        match self {
            Self::Error(event) => error_message(&event.error),
            _ => String::new(),
        }
    }
}

impl<'de> Deserialize<'de> for SpeechEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::parse_json(&String::deserialize(deserializer)?))
    }
}

impl Serialize for SpeechEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::Error as _;
        let value = match self {
            Self::SessionCreated(inner) => encode_event("session.created", inner),
            Self::SessionUpdated(inner) => encode_event("session.updated", inner),
            Self::Error(inner) => encode_event("error", inner),
            Self::AudioDelta(inner) => encode_event("speech.audio.delta", inner),
            Self::Done(inner) => encode_event("speech.audio.done", inner),
            Self::Unknown(inner) => {
                let mut map = Map::new();
                if let Some(event_type) = &inner.event_type {
                    map.insert("type".to_owned(), Value::String(event_type.clone()));
                }
                if let Value::Object(content) = &inner.content {
                    for (key, val) in content {
                        map.insert(key.clone(), val.clone());
                    }
                } else {
                    map.insert("content".to_owned(), inner.content.clone());
                }
                if let Some(error) = &inner.error {
                    map.insert("error".to_owned(), Value::String(error.clone()));
                }
                Ok(Value::Object(map))
            }
        }
        .map_err(S::Error::custom)?;
        value.serialize(serializer)
    }
}

/// The `session` payload of a speech `session.update` message
/// (`RealtimeSpeechSessionUpdatePayload`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SpeechSessionUpdate {
    /// The preset voice identifier.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub voice: Nullable<String>,
    /// Base64-encoded reference audio.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub ref_audio: Nullable<String>,
    /// The streaming mode, `responsive` or `long_form`.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub streaming_mode: Nullable<String>,
    /// The audio format of `speech.audio.delta` events.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub response_format: Nullable<String>,
    /// The expressiveness, minimum 1.0.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub expressiveness: Nullable<f64>,
    /// Whether the server's audio watermark is applied.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub watermarking: Nullable<bool>,
    /// Pronunciation hints mapping a word to its ordered IPA phones.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub phoneme_hints: Nullable<BTreeMap<String, Vec<String>>>,
    /// The base language code to force the spoken language.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// Speak a custom professional voice localized to this language or accent.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub voice_locale: Nullable<String>,
}

impl SpeechSessionUpdate {
    /// Whether every field is absent.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.voice.is_absent()
            && self.ref_audio.is_absent()
            && self.streaming_mode.is_absent()
            && self.response_format.is_absent()
            && self.expressiveness.is_absent()
            && self.watermarking.is_absent()
            && self.phoneme_hints.is_absent()
            && self.language.is_absent()
            && self.voice_locale.is_absent()
    }
}

/// The body of [`RealtimeWs::connect_speech`].
#[derive(Clone, Debug, PartialEq)]
pub struct SpeechConnectRequest {
    /// The model, sent as the `model` query parameter.
    pub model: String,
    /// The preset voice identifier.
    pub voice_id: Option<String>,
    /// Base64-encoded reference audio.
    pub ref_audio: Option<String>,
    /// The audio format of `speech.audio.delta` events, e.g. `pcm`.
    pub response_format: Option<String>,
    /// The streaming mode, `responsive` or `long_form`.
    pub streaming_mode: Option<String>,
    /// The expressiveness, minimum 1.0.
    pub expressiveness: Option<f64>,
    /// Pronunciation hints mapping a word to its ordered IPA phones.
    pub phoneme_hints: Option<BTreeMap<String, Vec<String>>>,
    /// Whether the server's audio watermark is applied.
    pub watermarking: Option<bool>,
}

impl SpeechConnectRequest {
    /// Builds a connect request with `model`.
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            voice_id: None,
            ref_audio: None,
            response_format: None,
            streaming_mode: None,
            expressiveness: None,
            phoneme_hints: None,
            watermarking: None,
        }
    }

    /// The `session.update` payload for the set fields, if any.
    fn session_update(&self) -> Option<SpeechSessionUpdate> {
        let update = SpeechSessionUpdate {
            voice: self
                .voice_id
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            ref_audio: self
                .ref_audio
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            streaming_mode: self
                .streaming_mode
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            response_format: self
                .response_format
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            expressiveness: self
                .expressiveness
                .map_or(Nullable::Absent, Nullable::Value),
            watermarking: self.watermarking.map_or(Nullable::Absent, Nullable::Value),
            phoneme_hints: self
                .phoneme_hints
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            language: Nullable::Absent,
            voice_locale: Nullable::Absent,
        };
        if update.is_empty() {
            None
        } else {
            Some(update)
        }
    }
}

/// The payload of an `input_text.append` message.
#[derive(Serialize)]
struct TextAppend<'a> {
    text: &'a str,
}

/// The payload of an `input_text.flush` message.
#[derive(Serialize)]
struct TextFlush<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
}

/// A live realtime speech connection.
pub struct SpeechConnection {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    session: SpeechSession,
    initial: VecDeque<SpeechEvent>,
    closed: bool,
    timeout: Duration,
}

impl SpeechConnection {
    /// The current session; `session.created`/`session.updated` events
    /// replace it as they arrive.
    #[must_use]
    pub fn session(&self) -> &SpeechSession {
        &self.session
    }

    /// The current session's request id.
    #[must_use]
    pub fn request_id(&self) -> &str {
        &self.session.request_id
    }

    /// Whether the connection was closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Sends one `input_text.append` message.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the connection is closed or the send fails.
    pub async fn send_text(&mut self, text: &str) -> Result<(), Error> {
        self.ensure_open()?;
        send_json(&mut self.ws, "input_text.append", &TextAppend { text }).await
    }

    /// Sends an `input_text.flush` message, optionally with a text prefix.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the connection is closed or the send fails.
    pub async fn flush_text(&mut self, text: Option<&str>) -> Result<(), Error> {
        self.ensure_open()?;
        send_json(&mut self.ws, "input_text.flush", &TextFlush { text }).await
    }

    /// Sends an `input_text.end` message; a no-op once closed.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the send fails.
    pub async fn end_text(&mut self) -> Result<(), Error> {
        if self.closed {
            return Ok(());
        }
        send_json(&mut self.ws, "input_text.end", &serde_json::Map::new()).await
    }

    /// Sends one `session.update` message.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `update` is empty, [`Error::WebSocket`]
    /// when the connection is closed or the send fails.
    pub async fn update_session(&mut self, update: &SpeechSessionUpdate) -> Result<(), Error> {
        if update.is_empty() {
            return Err(Error::InvalidConfig { field: "session" });
        }
        self.ensure_open()?;
        send_json(
            &mut self.ws,
            "session.update",
            &SessionUpdate { session: update },
        )
        .await
    }

    /// Reads the next server event; `Ok(None)` once the server closes the
    /// connection. Events read during the handshake are replayed first.
    ///
    /// # Errors
    ///
    /// [`Error::Timeout`] when no frame arrives within the client timeout,
    /// [`Error::WebSocket`] on a transport failure.
    pub async fn next_event(&mut self) -> Result<Option<SpeechEvent>, Error> {
        if let Some(event) = self.initial.pop_front() {
            self.apply(&event);
            return Ok(Some(event));
        }
        if self.closed {
            return Ok(None);
        }
        let event = recv_event::<SpeechEvent>(&mut self.ws, self.timeout).await?;
        if event.is_none() {
            self.closed = true;
        } else if let Some(event) = &event {
            self.apply(event);
        }
        Ok(event)
    }

    /// Sends a close frame (code 1000) and marks the connection closed.
    ///
    /// # Errors
    ///
    /// [`Error::WebSocket`] when the send fails.
    pub async fn close(&mut self) -> Result<(), Error> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        ws_close(&mut self.ws).await
    }

    /// Fails when the connection is closed.
    fn ensure_open(&self) -> Result<(), Error> {
        if self.closed {
            return Err(Error::WebSocket {
                reason: "connection is closed".to_owned(),
            });
        }
        Ok(())
    }

    /// Applies `session.created`/`session.updated` to the current session.
    fn apply(&mut self, event: &SpeechEvent) {
        match event {
            SpeechEvent::SessionCreated(created) => self.session = created.session.clone(),
            SpeechEvent::SessionUpdated(updated) => self.session = updated.session.clone(),
            _ => {}
        }
    }
}

/// Sends a close frame.
async fn ws_close(ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>) -> Result<(), Error> {
    ws.send(Message::Close(None))
        .await
        .map_err(|err| Error::WebSocket {
            reason: err.to_string(),
        })
}
