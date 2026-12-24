//! Audio transcriptions (`POST /v1/audio/transcriptions` + SSE stream),
//! typed on top of [`Client::send`](crate::Client::send) and
//! [`Client::stream`](crate::Client::stream).
//!
//! [`Transcriptions::complete`] posts a multipart form (the audio file as
//! the `file` part, every other field as a text field) and decodes the
//! response as [`TranscriptionResponse`]; [`Transcriptions::stream`] adds a
//! `stream=true` field and `Accept: text/event-stream` and returns a
//! [`TranscriptionStream`] of [`TranscriptionStreamEvent`]s. Decoding is
//! lenient: every field is optional and unmodelled keys are kept in `extra`
//! and re-serialised unchanged.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::sse::RawSseDecoder;
use crate::{
    Client, Error, MultipartSpec, Nullable, RawRequest, RawStream, RequestOptions, StreamOptions,
};

/// The endpoint path of audio transcriptions.
const PATH: &str = "/v1/audio/transcriptions";

/// The `data: [DONE]` sentinel that ends a streaming transcription.
const DONE: &[u8] = b"[DONE]";

impl Client {
    /// Returns the transcriptions accessor.
    #[must_use]
    pub fn transcriptions(&self) -> Transcriptions<'_> {
        Transcriptions { client: self }
    }
}

/// The typed accessor of the audio transcription endpoints.
#[derive(Clone, Copy, Debug)]
pub struct Transcriptions<'a> {
    client: &'a Client,
}

/// The audio file to transcribe: the `file` part of the multipart form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptionFile {
    /// The filename sent in the file part's content disposition.
    pub file_name: String,
    /// The audio bytes.
    pub bytes: bytes::Bytes,
    /// The file part's `content-type`; an invalid MIME type is
    /// `InvalidConfig { field: "mime" }` at call time, before any I/O.
    pub mime: Option<String>,
}

impl TranscriptionFile {
    /// Builds a file part with no explicit `content-type`.
    #[must_use]
    pub fn new(file_name: impl Into<String>, bytes: impl Into<bytes::Bytes>) -> Self {
        Self {
            file_name: file_name.into(),
            bytes: bytes.into(),
            mime: None,
        }
    }
}

/// The granularity of the timestamps in the response: `"segment"` or
/// `"word"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimestampGranularity {
    /// `"segment"`.
    Segment,
    /// `"word"`.
    Word,
    /// Any other value, kept as is.
    Unknown(String),
}

impl TimestampGranularity {
    fn as_str(&self) -> &str {
        match self {
            Self::Segment => "segment",
            Self::Word => "word",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for TimestampGranularity {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TimestampGranularity {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "segment" => Self::Segment,
            "word" => Self::Word,
            _ => Self::Unknown(value),
        })
    }
}

/// A request of `POST /v1/audio/transcriptions`: the model plus either an
/// uploaded `file`, a `file_url` or a `file_id`, and the optional
/// transcription settings. Serialised as a multipart form.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptionRequest {
    /// The model id, e.g. `voxtral-mini-latest`.
    pub model: String,
    /// The audio file, sent as the `file` part.
    pub file: Option<TranscriptionFile>,
    /// The URL of a file to transcribe.
    pub file_url: Nullable<String>,
    /// The id of a file uploaded to `/v1/files`.
    pub file_id: Nullable<String>,
    /// The language of the audio, e.g. `"en"`.
    pub language: Nullable<String>,
    /// BCP 47 language tags of the candidate languages when the audio is
    /// known to be in one of them; exclusive with `language`.
    pub languages: Nullable<Vec<String>>,
    /// The sampling temperature; a non-finite value is
    /// `Error::InvalidConfig { field: "temperature" }` before any request.
    pub temperature: Nullable<f64>,
    /// Whether to diarize (separate speakers).
    pub diarize: Option<bool>,
    /// Phrases that bias the transcription.
    pub context_bias: Option<Vec<String>>,
    /// Reference audios per known speaker; requires `diarize`.
    pub speaker_references: Option<std::collections::BTreeMap<String, String>>,
    /// The timestamp granularities to include, sent as repeated fields.
    pub timestamp_granularities: Option<Vec<TimestampGranularity>>,
}

impl TranscriptionRequest {
    /// Builds a request for `model` with every optional field absent.
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            ..Default::default()
        }
    }
}

/// Builds the multipart spec of a transcription request; `stream` adds the
/// `stream=true` text field of the streaming variant.
fn build_spec(req: &TranscriptionRequest, stream: bool) -> Result<MultipartSpec, Error> {
    if let Nullable::Value(value) = &req.temperature
        && !value.is_finite()
    {
        return Err(Error::InvalidConfig {
            field: "temperature",
        });
    }
    let mut fields: Vec<(String, String)> = vec![("model".to_owned(), req.model.clone())];
    if let Nullable::Value(value) = &req.file_url {
        fields.push(("file_url".to_owned(), value.clone()));
    }
    if let Nullable::Value(value) = &req.file_id {
        fields.push(("file_id".to_owned(), value.clone()));
    }
    if let Nullable::Value(value) = &req.language {
        fields.push(("language".to_owned(), value.clone()));
    }
    if let Nullable::Value(values) = &req.languages {
        for language in values {
            fields.push(("languages".to_owned(), language.clone()));
        }
    }
    if let Nullable::Value(value) = &req.temperature {
        fields.push(("temperature".to_owned(), value.to_string()));
    }
    if let Some(diarize) = req.diarize {
        fields.push(("diarize".to_owned(), diarize.to_string()));
    }
    if let Some(context_bias) = &req.context_bias {
        for phrase in context_bias {
            fields.push(("context_bias".to_owned(), phrase.clone()));
        }
    }
    if let Some(speaker_references) = &req.speaker_references {
        let json =
            serde_json::to_string(speaker_references).map_err(|source| Error::Decode { source })?;
        fields.push(("speaker_references".to_owned(), json));
    }
    if let Some(granularities) = &req.timestamp_granularities {
        for granularity in granularities {
            fields.push((
                "timestamp_granularities".to_owned(),
                granularity.as_str().to_owned(),
            ));
        }
    }
    if stream {
        fields.push(("stream".to_owned(), "true".to_owned()));
    }
    let (file_name, bytes, mime) = match &req.file {
        Some(file) => (
            file.file_name.clone(),
            file.bytes.clone(),
            file.mime.clone(),
        ),
        None => (String::new(), bytes::Bytes::new(), None),
    };
    Ok(MultipartSpec {
        fields,
        file_field: "file".to_owned(),
        file_name,
        bytes,
        mime,
    })
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

impl Transcriptions<'_> {
    /// Creates one transcription (`POST /v1/audio/transcriptions`,
    /// multipart, unsafe: an upload).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for a non-finite `temperature`, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn complete(
        &self,
        req: &TranscriptionRequest,
        opts: &RequestOptions,
    ) -> Result<TranscriptionResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_multipart(PATH, build_spec(req, false)?),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Creates one streaming transcription (`POST
    /// /v1/audio/transcriptions` with a `stream=true` field and `Accept:
    /// text/event-stream`). This resolves when the status line arrives:
    /// with the [`TranscriptionStream`] at a 2xx, or with the [`Error`]
    /// after the bounded error body of a non-2xx. The stream ends at the
    /// `data: [DONE]` sentinel or when the response ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Transcriptions::complete`],
    /// otherwise any [`Error`] of
    /// [`Client::stream`](crate::Client::stream) before the status line.
    pub async fn stream(
        &self,
        req: &TranscriptionRequest,
        opts: &StreamOptions,
    ) -> Result<TranscriptionStream, Error> {
        let request = RawRequest::post_multipart(PATH, build_spec(req, true)?)
            .header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(TranscriptionStream::new(raw))
    }
}

/// The response of `POST /v1/audio/transcriptions`. Decoding is lenient:
/// every field is optional and unmodelled keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionResponse {
    /// The model that ran the transcription.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The transcribed text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The token and audio usage of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<TranscriptionUsage>,
    /// The detected language.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// The timestamped segments, when requested.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<TranscriptionSegment>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The usage of one transcription call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionUsage {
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
    /// The service tier the request was processed at.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub service_tier: Nullable<String>,
    /// Every other field of the usage.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One timestamped segment of a transcription (`type:
/// "transcription_segment"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionSegment {
    /// The segment text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The segment start, in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start: Nullable<f64>,
    /// The segment end, in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end: Nullable<f64>,
    /// The object type (`"transcription_segment"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub segment_type: Option<String>,
    /// The confidence score.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub score: Nullable<f64>,
    /// The speaker id, when diarized.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub speaker_id: Nullable<String>,
    /// Every other field of the segment.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One SSE frame of the streaming transcription: an `event` name and a
/// `data` payload tagged by its own `type`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionStreamEvent {
    /// The event name, e.g. `"transcription.text.delta"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The event payload.
    #[serde(default)]
    pub data: TranscriptionStreamEventData,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of one transcription stream frame, tagged by `type`.
#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptionStreamEventData {
    /// `"transcription.done"`: the final transcript.
    Done(TranscriptionStreamDone),
    /// `"transcription.language"`: the detected language.
    Language(TranscriptionStreamLanguage),
    /// `"transcription.segment"`: one segment delta.
    Segment(TranscriptionStreamSegmentDelta),
    /// `"transcription.text.delta"`: one text delta.
    TextDelta(TranscriptionStreamTextDelta),
    /// `"turn.start"`.
    TurnStart(TurnDetectionEvent),
    /// `"turn.end"`.
    TurnEnd(TurnDetectionEvent),
    /// `"turn.resume"`.
    TurnResume(TurnDetectionEvent),
    /// `"turn.eager_end"`.
    TurnEagerEnd(TurnDetectionEvent),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Default for TranscriptionStreamEventData {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

impl Serialize for TranscriptionStreamEventData {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Done(value) => serialize_tagged("transcription.done", value, serializer),
            Self::Language(value) => serialize_tagged("transcription.language", value, serializer),
            Self::Segment(value) => serialize_tagged("transcription.segment", value, serializer),
            Self::TextDelta(value) => {
                serialize_tagged("transcription.text.delta", value, serializer)
            }
            Self::TurnStart(value) => serialize_tagged("turn.start", value, serializer),
            Self::TurnEnd(value) => serialize_tagged("turn.end", value, serializer),
            Self::TurnResume(value) => serialize_tagged("turn.resume", value, serializer),
            Self::TurnEagerEnd(value) => serialize_tagged("turn.eager_end", value, serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for TranscriptionStreamEventData {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = value.get("type").and_then(Value::as_str).unwrap_or("");
        Ok(match tag {
            "transcription.done" => decode_variant::<TranscriptionStreamDone>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::Done),
            "transcription.language" => decode_variant::<TranscriptionStreamLanguage>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::Language),
            "transcription.segment" => decode_variant::<TranscriptionStreamSegmentDelta>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::Segment),
            "transcription.text.delta" => decode_variant::<TranscriptionStreamTextDelta>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::TextDelta),
            "turn.start" => decode_variant::<TurnDetectionEvent>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::TurnStart),
            "turn.end" => decode_variant::<TurnDetectionEvent>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::TurnEnd),
            "turn.resume" => decode_variant::<TurnDetectionEvent>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::TurnResume),
            "turn.eager_end" => decode_variant::<TurnDetectionEvent>(&value)
                .map_or_else(|| Self::Unknown(value.clone()), Self::TurnEagerEnd),
            _ => Self::Unknown(value),
        })
    }
}

/// Serialises one event payload, inserting `type` when the payload is an
/// object without one.
fn serialize_tagged<S, T>(tag: &str, value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: Serialize,
{
    let mut tagged = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
    if let Some(object) = tagged.as_object_mut() {
        object
            .entry("type".to_owned())
            .or_insert_with(|| Value::String(tag.to_owned()));
    }
    tagged.serialize(serializer)
}

/// Decodes one known variant from a tagged value, falling back to `None`
/// when the payload does not fit the variant's shape.
fn decode_variant<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// The `"transcription.done"` payload: the final transcript.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionStreamDone {
    /// The model that ran the transcription.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The full transcribed text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The usage of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<TranscriptionUsage>,
    /// The detected language.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// The object type (`"transcription.done"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `"transcription.language"` payload.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionStreamLanguage {
    /// The detected audio language.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_language: Option<String>,
    /// The object type (`"transcription.language"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `"transcription.segment"` payload.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionStreamSegmentDelta {
    /// The segment text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The segment start, in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start: Nullable<f64>,
    /// The segment end, in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end: Nullable<f64>,
    /// The speaker id, when diarized.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub speaker_id: Nullable<String>,
    /// The object type (`"transcription.segment"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `"transcription.text.delta"` payload.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionStreamTextDelta {
    /// The text delta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The object type (`"transcription.text.delta"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A turn-detection payload (`"turn.start"`, `"turn.end"`, `"turn.resume"`,
/// `"turn.eager_end"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnDetectionEvent {
    /// The time of the turn boundary, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_s: Option<f64>,
    /// The object type (`"turn.start"`, …).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The SSE stream of transcription events returned by
/// [`Transcriptions::stream`]: one [`TranscriptionStreamEvent`] per `data:`
/// frame, ended by the `data: [DONE]` sentinel or the end of the response.
/// Transport errors pass through unchanged as `Err` items (one item, then
/// the stream ends); SSE framing and event-decoding errors are
/// [`Error::Stream`] items and decoding continues with the next frame.
#[derive(Debug)]
pub struct TranscriptionStream {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<TranscriptionStreamEvent, Error>>,
    done: bool,
}

impl TranscriptionStream {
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
            Ok(bytes) => match serde_json::from_slice::<TranscriptionStreamEvent>(&bytes) {
                Ok(event) => self.pending.push_back(Ok(event)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

impl Stream for TranscriptionStream {
    type Item = Result<TranscriptionStreamEvent, Error>;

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
