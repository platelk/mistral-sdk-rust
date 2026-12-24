//! Speech (text-to-speech, `POST /v1/audio/speech` + SSE stream), typed on
//! top of [`Client::send`](crate::Client::send) and
//! [`Client::stream`](crate::Client::stream).
//!
//! [`Speech::complete`] sends one [`SpeechRequest`] and decodes the response
//! as [`SpeechResponse`] (base64 audio); [`Speech::stream`] injects
//! `"stream": true` with `Accept: text/event-stream` and returns a
//! [`SpeechStream`] of [`SpeechStreamFrame`]s, ended by the `data: [DONE]`
//! sentinel or the end of the response. Decoding is lenient: response fields
//! are optional and unmodelled keys are kept in `extra` and re-serialised
//! unchanged.

use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::sse::RawSseDecoder;
use crate::{Client, Error, Nullable, RawRequest, RawStream, RequestOptions, StreamOptions};

/// The endpoint path of speech synthesis.
const PATH: &str = "/v1/audio/speech";

/// The `data: [DONE]` sentinel that ends a streaming speech response.
const DONE: &[u8] = b"[DONE]";

/// The wire names of the typed fields of [`SpeechRequest`], plus `stream`,
/// which is never part of the struct (only [`Speech::stream`] injects it): a
/// top-level `extra` key reusing one of them is rejected before any request.
const TYPED_KEYS: [&str; 14] = [
    "input",
    "model",
    "metadata",
    "stream",
    "prompt_cache_key",
    "voice_id",
    "ref_audio",
    "expressiveness",
    "phoneme_hints",
    "conversation_history",
    "response_format",
    "watermarking",
    "voice_locale",
    "language",
];

impl Client {
    /// Returns the speech (TTS) accessor.
    #[must_use]
    pub fn speech(&self) -> Speech<'_> {
        Speech { client: self }
    }
}

/// The typed accessor of `POST /v1/audio/speech`.
#[derive(Clone, Copy, Debug)]
pub struct Speech<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Serialises one tagged payload, inserting `type` when the payload is an
/// object without one.
fn serialize_tagged<S, T>(tag: &str, value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: Serialize,
{
    serialize_keyed("type", tag, value, serializer)
}

/// Serialises one tagged payload, inserting `key` (`"type"` or `"role"`)
/// when the payload is an object without one.
fn serialize_keyed<S, T>(key: &str, tag: &str, value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: Serialize,
{
    let mut tagged = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
    if let Some(object) = tagged.as_object_mut() {
        object
            .entry(key.to_owned())
            .or_insert_with(|| Value::String(tag.to_owned()));
    }
    tagged.serialize(serializer)
}

/// Decodes one known variant from a tagged value, falling back to `None`
/// when the payload does not fit the variant's shape.
fn decode_variant<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// Validates a request before any transport call: a non-finite or `< 1.0`
/// `expressiveness`, or an `extra` key naming a typed field (or `stream`).
fn validate(req: &SpeechRequest) -> Result<(), Error> {
    if let Nullable::Value(value) = &req.expressiveness
        && (!value.is_finite() || *value < 1.0)
    {
        return Err(Error::InvalidConfig {
            field: "expressiveness",
        });
    }
    if req
        .extra
        .keys()
        .any(|key| TYPED_KEYS.contains(&key.as_str()))
    {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    Ok(())
}

impl Speech<'_> {
    /// Generates one speech clip (`POST /v1/audio/speech`, JSON) and decodes
    /// the body as [`SpeechResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the request fails validation (a
    /// non-finite or `< 1.0` `expressiveness`, or an `extra` key naming a
    /// typed field or `stream`), before any request; otherwise any
    /// [`Error`] of [`Client::send`](crate::Client::send), with a 2xx body
    /// that is not a JSON object mapped to [`Error::Decode`].
    pub async fn complete(
        &self,
        req: &SpeechRequest,
        opts: &RequestOptions,
    ) -> Result<SpeechResponse, Error> {
        validate(req)?;
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Generates one streaming speech clip (`POST /v1/audio/speech` with
    /// `"stream": true`, `Accept: text/event-stream`) and returns the
    /// [`SpeechStream`] of [`SpeechStreamFrame`]s. This resolves when the
    /// status line arrives: with the [`SpeechStream`] at a 2xx, or with the
    /// [`Error`] after the bounded error body of a non-2xx. The stream ends
    /// at the `data: [DONE]` sentinel or when the response ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Speech::complete`], otherwise any
    /// [`Error`] of [`Client::stream`](crate::Client::stream) before the
    /// status line.
    pub async fn stream(
        &self,
        req: &SpeechRequest,
        opts: &StreamOptions,
    ) -> Result<SpeechStream, Error> {
        validate(req)?;
        let mut body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        if let Some(object) = body.as_object_mut() {
            object.insert("stream".to_owned(), Value::Bool(true));
        }
        let request = RawRequest::post_json(PATH, body).header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(SpeechStream::new(raw))
    }
}

/// The body of `POST /v1/audio/speech`. `None`/`Absent` fields are omitted
/// from the wire body; `extra` is flattened last. `stream` is not a field:
/// [`Speech::stream`] injects it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeechRequest {
    /// The text to synthesise.
    pub input: String,
    /// The TTS model id, e.g. `voxtral-tts-latest`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The prompt cache key.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_key: Nullable<String>,
    /// The preset or custom voice id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub voice_id: Nullable<String>,
    /// A base64 audio reference for voice cloning.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub ref_audio: Nullable<String>,
    /// The speaker flow-matching classifier-free guidance scale; must be
    /// finite and at least `1.0`, else
    /// `Error::InvalidConfig { field: "expressiveness" }` before any request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expressiveness: Nullable<f64>,
    /// Pronunciation hints: a case-sensitive word mapped to its ordered IPA
    /// phones.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub phoneme_hints: Nullable<BTreeMap<String, Vec<String>>>,
    /// Prior turns, oldest first, alternating and ending on a user turn.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub conversation_history: Nullable<Vec<ConversationTurn>>,
    /// The output audio format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<SpeechOutputFormat>,
    /// Whether to watermark the output audio.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub watermarking: Nullable<bool>,
    /// Speak a custom professional voice localized to this language or
    /// accent, e.g. `fr`, `en_gb`; falls back to the voice's own profile
    /// when it has not been localized to it.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub voice_locale: Nullable<String>,
    /// Base language code to force the spoken language, e.g. `en`, `hi`,
    /// `fr`, `zh`, `yue`; must be supported by the target model.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request (or `stream`) is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SpeechRequest {
    /// Builds a request for `input` with every optional field absent.
    #[must_use]
    pub fn new(input: impl Into<String>) -> Self {
        Self {
            input: input.into(),
            model: Nullable::Absent,
            metadata: Nullable::Absent,
            prompt_cache_key: Nullable::Absent,
            voice_id: Nullable::Absent,
            ref_audio: Nullable::Absent,
            expressiveness: Nullable::Absent,
            phoneme_hints: Nullable::Absent,
            conversation_history: Nullable::Absent,
            response_format: None,
            watermarking: Nullable::Absent,
            voice_locale: Nullable::Absent,
            language: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The output audio format of a speech request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechOutputFormat {
    /// `"pcm"`.
    Pcm,
    /// `"wav"`.
    Wav,
    /// `"mp3"`.
    Mp3,
    /// `"flac"`.
    Flac,
    /// `"opus"`.
    Opus,
    /// Any other format, kept as is.
    Unknown(String),
}

impl SpeechOutputFormat {
    /// The wire string of this format.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Pcm => "pcm",
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Opus => "opus",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for SpeechOutputFormat {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SpeechOutputFormat {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "pcm" => Self::Pcm,
            "wav" => Self::Wav,
            "mp3" => Self::Mp3,
            "flac" => Self::Flac,
            "opus" => Self::Opus,
            _ => Self::Unknown(value),
        })
    }
}

/// One turn of a [`SpeechRequest`] conversation history, tagged by `role`.
#[derive(Clone, Debug, PartialEq)]
pub enum ConversationTurn {
    /// A user turn: `"user"` with reference audio.
    User(SpeechUserTurn),
    /// An assistant turn: `"assistant"` with text and audio.
    Assistant(SpeechAssistantTurn),
    /// Any other turn, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl ConversationTurn {
    /// The wire `role` tag of this turn.
    #[must_use]
    pub fn tag(&self) -> &str {
        match self {
            Self::User(_) => "user",
            Self::Assistant(_) => "assistant",
            Self::Unknown(value) => value.get("role").and_then(Value::as_str).unwrap_or(""),
        }
    }
}

impl Serialize for ConversationTurn {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::User(turn) => serialize_keyed("role", "user", turn, serializer),
            Self::Assistant(turn) => serialize_keyed("role", "assistant", turn, serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ConversationTurn {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(
            match value.get("role").and_then(Value::as_str).unwrap_or("") {
                "user" => decode_variant::<SpeechUserTurn>(&value)
                    .map_or_else(|| Self::Unknown(value.clone()), Self::User),
                "assistant" => decode_variant::<SpeechAssistantTurn>(&value)
                    .map_or_else(|| Self::Unknown(value.clone()), Self::Assistant),
                _ => Self::Unknown(value),
            },
        )
    }
}

/// A `"user"` conversation turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechUserTurn {
    /// The reference audio of the turn.
    pub audio: RawAudio,
    /// The role (`"user"`).
    #[serde(rename = "role", default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Every other field of the turn.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An `"assistant"` conversation turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechAssistantTurn {
    /// The text of the turn.
    pub text: String,
    /// The audio of the turn.
    pub audio: RawAudio,
    /// The role (`"assistant"`).
    #[serde(rename = "role", default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Every other field of the turn.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Base64-encoded audio of a conversation turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawAudio {
    /// The base64 audio data.
    pub data: String,
    /// Every other field of the audio.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/audio/speech` (non-streamed). Decoding is
/// lenient: every field is optional and unmodelled keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeechResponse {
    /// The base64-encoded audio data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_data: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One SSE frame of the streaming speech response: an `event` name and a
/// `data` payload tagged by its own `type`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeechStreamFrame {
    /// The event name, e.g. `"speech.audio.delta"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The event payload.
    #[serde(default)]
    pub data: SpeechStreamEventData,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of one speech stream frame, tagged by `type`.
#[derive(Clone, Debug, PartialEq)]
pub enum SpeechStreamEventData {
    /// `"speech.audio.delta"`: one audio chunk.
    AudioDelta(SpeechAudioDelta),
    /// `"speech.audio.done"`: the final usage.
    Done(SpeechStreamDone),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Default for SpeechStreamEventData {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

impl Serialize for SpeechStreamEventData {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::AudioDelta(value) => serialize_tagged("speech.audio.delta", value, serializer),
            Self::Done(value) => serialize_tagged("speech.audio.done", value, serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for SpeechStreamEventData {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(
            match value.get("type").and_then(Value::as_str).unwrap_or("") {
                "speech.audio.delta" => decode_variant::<SpeechAudioDelta>(&value)
                    .map_or_else(|| Self::Unknown(value.clone()), Self::AudioDelta),
                "speech.audio.done" => decode_variant::<SpeechStreamDone>(&value)
                    .map_or_else(|| Self::Unknown(value.clone()), Self::Done),
                _ => Self::Unknown(value),
            },
        )
    }
}

/// A `"speech.audio.delta"` payload: one base64 audio chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeechAudioDelta {
    /// The base64 audio chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_data: Option<String>,
    /// The object type (`"speech.audio.delta"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"speech.audio.done"` payload: the usage of the call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeechStreamDone {
    /// The token and audio usage of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<UsageInfo>,
    /// The object type (`"speech.audio.done"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The usage of one speech call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageInfo {
    /// The prompt tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<i64>,
    /// The completion tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<i64>,
    /// The total tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<i64>,
    /// The prompt audio seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_audio_seconds: Nullable<i64>,
    /// The prompt token details.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_tokens_details: Nullable<PromptTokensDetails>,
    /// The service tier the request was processed at.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub service_tier: Nullable<String>,
    /// Every other field of the usage.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The prompt token details of a [`UsageInfo`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptTokensDetails {
    /// The tokens read from the cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_tokens: Option<i64>,
    /// The audio tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_tokens: Option<i64>,
    /// Every other field of the details.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The SSE stream of speech events returned by [`Speech::stream`]: one
/// [`SpeechStreamFrame`] per `data:` frame, ended by the `data: [DONE]`
/// sentinel or the end of the response. Transport errors pass through
/// unchanged as `Err` items (one item, then the stream ends); SSE framing
/// and event-decoding errors are [`Error::Stream`] items and decoding
/// continues with the next frame.
#[derive(Debug)]
pub struct SpeechStream {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<SpeechStreamFrame, Error>>,
    done: bool,
}

impl SpeechStream {
    fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: RawSseDecoder::new(),
            pending: VecDeque::new(),
            done: false,
        }
    }

    /// Decodes one raw `data:` payload into a pending item; the `[DONE]`
    /// sentinel ends the stream.
    fn push_payload(&mut self, payload: Result<Vec<u8>, Error>) {
        match payload {
            Ok(bytes) if bytes == DONE => self.done = true,
            Ok(bytes) => match serde_json::from_slice::<SpeechStreamFrame>(&bytes) {
                Ok(frame) => self.pending.push_back(Ok(frame)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

impl Stream for SpeechStream {
    type Item = Result<SpeechStreamFrame, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Poll::Ready(Some(item));
            }
            if self.done {
                return Poll::Ready(None);
            }
            match Pin::new(&mut self.raw).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    for payload in self.decoder.push(&chunk) {
                        self.push_payload(payload);
                    }
                }
                Poll::Ready(Some(Err(err))) => {
                    self.done = true;
                    return Poll::Ready(Some(Err(err)));
                }
                Poll::Ready(None) => {
                    for payload in self.decoder.finish() {
                        self.push_payload(payload);
                    }
                    self.done = true;
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
