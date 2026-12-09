//! Streaming chat completions: `POST /v1/chat/completions` with
//! `"stream": true`, answered as server-sent events.
//!
//! [`Chat::stream`](super::Chat::stream) returns a [`ChatStream`]: one
//! [`CompletionChunk`] per SSE `data:` frame, ended by the `data: [DONE]`
//! sentinel. Decoding is lenient like the non-streaming response: every
//! field is optional, a missing field never fails decoding, and unmodelled
//! keys are kept in `extra` and re-serialised unchanged.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::response::{FinishReason, FunctionCall};
use crate::Usage;
use crate::error::Error;
use crate::sse::RawSseDecoder;
use crate::stream::RawStream;

/// The `data: [DONE]` sentinel that ends a streaming chat completion.
const DONE: &[u8] = b"[DONE]";

/// The SSE chunk envelope of a streaming chat completion
/// (`object: "chat.completion.chunk"`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompletionChunk {
    /// The completion id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"chat.completion.chunk"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The creation time, seconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    /// The model that produced the chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The chunk choices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ChunkChoice>,
    /// The token usage, reported on the last chunk when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Every other field of the envelope.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One choice of a [`CompletionChunk`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkChoice {
    /// The choice index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    /// The partial message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<DeltaMessage>,
    /// Why generation stopped, on the last chunk of a choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<FinishReason>,
    /// The token logprobs of the choice, when `logprobs` was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprobs: Option<ChoiceLogprobs>,
    /// The prompt token logprobs of the choice, when `prompt_logprobs` was
    /// requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_logprobs: Option<ChoiceLogprobs>,
    /// Every other field of the choice.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The partial message of a [`ChunkChoice`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeltaMessage {
    /// The role, `"assistant"`, on the first chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The content delta: a string fragment or a list of parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<DeltaContent>,
    /// The tool-call deltas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<DeltaToolCall>>,
    /// The tool call id, on tool-result deltas.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The message index, for `n > 1`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    /// Free-form metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// Every other field of the delta.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl DeltaMessage {
    /// The text gathered from a `content` delta, per the
    /// [`content_text`](super::content_text) rule: a string is the text
    /// as-is; an array concatenates its `"text"` parts.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        self.content.as_ref().and_then(|content| match content {
            DeltaContent::Text(text) => Some(text.clone()),
            DeltaContent::Parts(parts) => {
                let mut out = String::new();
                for part in parts {
                    if let DeltaContentPart::Text { text } = part {
                        out.push_str(text);
                    }
                }
                if out.is_empty() { None } else { Some(out) }
            }
            DeltaContent::Unknown(value) => super::content_text(value),
        })
    }
}

/// The content delta of a [`DeltaMessage`]: a string fragment or a list of
/// parts.
#[derive(Clone, Debug, PartialEq)]
pub enum DeltaContent {
    /// A plain string fragment.
    Text(String),
    /// A list of content parts (text, thinking, …).
    Parts(Vec<DeltaContentPart>),
    /// Any other JSON value, kept as is.
    Unknown(Value),
}

impl Serialize for DeltaContent {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Text(text) => text.serialize(serializer),
            Self::Parts(parts) => parts.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for DeltaContent {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(match &value {
            Value::String(text) => Self::Text(text.clone()),
            Value::Array(parts) => Self::Parts(
                parts
                    .iter()
                    .map(|part| {
                        DeltaContentPart::deserialize(part.clone())
                            .map_err(serde::de::Error::custom)
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            _ => Self::Unknown(value.clone()),
        })
    }
}

/// One part of a [`DeltaContent::Parts`] list, tagged by `type` on the
/// wire. Decoding never fails: anything unrecognised decodes as
/// [`DeltaContentPart::Unknown`].
#[derive(Clone, Debug, PartialEq)]
pub enum DeltaContentPart {
    /// A text part: `{"type":"text","text":..}`.
    Text {
        /// The text fragment.
        text: String,
    },
    /// A thinking/reasoning part:
    /// `{"type":"thinking","thinking":[..],"signature":..,"closed":..}`.
    Thinking {
        /// The thinking chunks.
        thinking: Vec<Thinking>,
        /// The signature of the thinking block.
        signature: Option<String>,
        /// Whether the thinking block is closed.
        closed: Option<bool>,
    },
    /// Any other part, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for DeltaContentPart {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Text { text } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "text")?;
                map.serialize_entry("text", text)?;
                map.end()
            }
            Self::Thinking {
                thinking,
                signature,
                closed,
            } => {
                let mut map = serializer.serialize_map(None)?;
                map.serialize_entry("type", "thinking")?;
                map.serialize_entry("thinking", thinking)?;
                if let Some(signature) = signature {
                    map.serialize_entry("signature", signature)?;
                }
                if let Some(closed) = closed {
                    map.serialize_entry("closed", closed)?;
                }
                map.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for DeltaContentPart {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(match &value {
            Value::Object(object) => match object.get("type").and_then(Value::as_str) {
                Some("text") => match object.get("text") {
                    Some(Value::String(text)) => Self::Text { text: text.clone() },
                    _ => Self::Unknown(value.clone()),
                },
                Some("thinking") => {
                    let thinking = match object.get("thinking") {
                        Some(Value::Array(items)) => items
                            .iter()
                            .map(|item| {
                                Thinking::deserialize(item.clone())
                                    .map_err(serde::de::Error::custom)
                            })
                            .collect::<Result<Vec<_>, _>>()?,
                        _ => Vec::new(),
                    };
                    let signature = object
                        .get("signature")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let closed = object.get("closed").and_then(Value::as_bool);
                    Self::Thinking {
                        thinking,
                        signature,
                        closed,
                    }
                }
                _ => Self::Unknown(value.clone()),
            },
            _ => Self::Unknown(value.clone()),
        })
    }
}

/// One thinking chunk of a [`DeltaContentPart::Thinking`] part.
#[derive(Clone, Debug, PartialEq)]
pub enum Thinking {
    /// A text thinking chunk: `{"type":"text","text":..}`.
    Text {
        /// The thinking text.
        text: String,
    },
    /// Any other thinking chunk (reference, tool reference, …), kept as the
    /// whole JSON value.
    Unknown(Value),
}

impl Serialize for Thinking {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Text { text } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "text")?;
                map.serialize_entry("text", text)?;
                map.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Thinking {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(match &value {
            Value::Object(object) if object.get("type").and_then(Value::as_str) == Some("text") => {
                match object.get("text") {
                    Some(Value::String(text)) => Self::Text { text: text.clone() },
                    _ => Self::Unknown(value.clone()),
                }
            }
            _ => Self::Unknown(value.clone()),
        })
    }
}

/// One tool-call delta of a [`DeltaMessage`]. Unlike a full
/// [`ToolCall`](super::response::ToolCall), the `index` selects which of the
/// parallel tool calls the delta extends, and `function.arguments` is a
/// string fragment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeltaToolCall {
    /// The index of the tool call in the message's `tool_calls` array.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    /// The tool call id, on the first delta of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The tool type, `"function"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// The function name and arguments fragment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<FunctionCall>,
    /// Every other field of the tool-call delta.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The logprobs of a [`ChunkChoice`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChoiceLogprobs {
    /// The per-token logprobs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<TokenLogprob>,
    /// Every other field of the logprobs object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One token's logprob, with its top alternatives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TokenLogprob {
    /// The token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The logprob of the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprob: Option<f64>,
    /// The UTF-8 bytes of the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Vec<u32>>,
    /// The most likely alternative tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_logprobs: Option<Vec<TokenLogprob>>,
    /// Every other field of the token logprob.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The SSE stream of a streaming chat completion, returned by
/// [`Chat::stream`](super::Chat::stream): one [`CompletionChunk`] per
/// `data:` frame, ended by the `data: [DONE]` sentinel or the end of the
/// response. Transport errors pass through unchanged as `Err` items (one
/// item, then the stream ends); SSE framing and chunk-decoding errors are
/// [`Error::Stream`] items and decoding continues with the next frame.
#[derive(Debug)]
pub struct ChatStream {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<CompletionChunk, Error>>,
    done: bool,
}

impl ChatStream {
    /// Wraps a raw SSE response stream, e.g. the one of
    /// `POST /v1/agents/completions` with `"stream": true`, which carries
    /// the same [`CompletionChunk`] frames as a streaming chat completion.
    #[must_use]
    pub fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: RawSseDecoder::new(),
            pending: VecDeque::new(),
            done: false,
        }
    }

    /// The HTTP status code of the response.
    #[must_use]
    pub fn status(&self) -> u16 {
        self.raw.status()
    }

    /// The response headers: names lowercased, values lossy UTF-8,
    /// duplicates kept in arrival order.
    #[must_use]
    pub fn headers(&self) -> &[(String, String)] {
        self.raw.headers()
    }

    /// Decodes one raw `data:` payload into a pending item; the `[DONE]`
    /// sentinel ends the stream.
    fn push_payload(&mut self, payload: Result<Vec<u8>, Error>) {
        match payload {
            Ok(bytes) if bytes == DONE => self.done = true,
            Ok(bytes) => match serde_json::from_slice::<CompletionChunk>(&bytes) {
                Ok(chunk) => self.pending.push_back(Ok(chunk)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

impl Stream for ChatStream {
    type Item = Result<CompletionChunk, Error>;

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
                    // A transport failure after the status line yields
                    // exactly one item, then the stream ends.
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

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "chunk decoding tests pin the lenient rules"
)]
mod tests {
    use serde_json::{Value, json};

    use super::{CompletionChunk, DeltaContent, DeltaContentPart, DeltaMessage, Thinking};
    use crate::sse::RawSseDecoder;

    fn chunk(value: Value) -> CompletionChunk {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn text_delta_decodes_leniently() {
        let c = chunk(json!({
            "id": "cmpl-1", "object": "chat.completion.chunk", "model": "m", "created": 1,
            "choices": [{"index": 0, "delta": {"role": "assistant", "content": "Hel"}}],
            "system_fingerprint": "fp"
        }));
        assert_eq!(c.id.as_deref(), Some("cmpl-1"));
        assert_eq!(
            c.choices[0].delta.as_ref().unwrap().text().as_deref(),
            Some("Hel")
        );
        assert_eq!(c.extra.get("system_fingerprint"), Some(&json!("fp")));
        // Round-trips through extra.
        let back = serde_json::to_value(&c).unwrap();
        assert_eq!(back["system_fingerprint"], json!("fp"));
    }

    #[test]
    fn tool_call_delta_carries_index_and_arguments_fragment() {
        let c = chunk(json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [
                {"index": 1, "id": "call_1", "type": "function",
                 "function": {"name": "get_weather", "arguments": "{\"city\":"}}
            ]}}]
        }));
        let calls = c.choices[0]
            .delta
            .as_ref()
            .unwrap()
            .tool_calls
            .as_ref()
            .unwrap();
        assert_eq!(calls[0].index, Some(1));
        assert_eq!(calls[0].id.as_deref(), Some("call_1"));
        let function = calls[0].function.as_ref().unwrap();
        assert_eq!(function.name.as_deref(), Some("get_weather"));
        assert_eq!(
            function.arguments.as_ref().unwrap(),
            &super::super::response::Arguments::String("{\"city\":".to_owned())
        );
    }

    #[test]
    fn thinking_part_decodes_with_signature() {
        let c = chunk(json!({
            "choices": [{"index": 0, "delta": {"content": [
                {"type": "thinking", "thinking": [{"type": "text", "text": "hmm"}], "signature": "sig", "closed": true},
                {"type": "text", "text": "answer"}
            ]}}]
        }));
        let delta: &DeltaMessage = c.choices[0].delta.as_ref().unwrap();
        let DeltaContent::Parts(parts) = delta.content.as_ref().unwrap() else {
            panic!("expected parts");
        };
        assert_eq!(parts.len(), 2);
        let DeltaContentPart::Thinking {
            thinking,
            signature,
            closed,
        } = &parts[0]
        else {
            panic!("expected thinking part");
        };
        assert_eq!(signature.as_deref(), Some("sig"));
        assert_eq!(*closed, Some(true));
        assert_eq!(
            thinking[0],
            Thinking::Text {
                text: "hmm".to_owned()
            }
        );
        assert_eq!(delta.text().as_deref(), Some("answer"));
    }

    #[test]
    fn unknown_part_round_trips() {
        let c = chunk(json!({
            "choices": [{"delta": {"content": [{"type": "audio", "data": ".."}]}}]
        }));
        let delta = c.choices[0].delta.as_ref().unwrap();
        let DeltaContent::Parts(parts) = delta.content.as_ref().unwrap() else {
            panic!("expected parts");
        };
        assert!(matches!(parts[0], DeltaContentPart::Unknown(_)));
        let back = serde_json::to_value(&c).unwrap();
        assert_eq!(
            back["choices"][0]["delta"]["content"][0]["type"],
            json!("audio")
        );
    }

    #[test]
    fn logprobs_decode_recursively() {
        let c = chunk(json!({
            "choices": [{"index": 0, "delta": {}, "logprobs": {"content": [
                {"token": "a", "logprob": -0.1, "bytes": [97],
                 "top_logprobs": [{"token": "b", "logprob": -2.0, "bytes": [98]}]}
            ]}}]
        }));
        let logprobs = c.choices[0].logprobs.as_ref().unwrap();
        assert_eq!(logprobs.content[0].token.as_deref(), Some("a"));
        assert_eq!(
            logprobs.content[0].top_logprobs.as_ref().unwrap()[0]
                .token
                .as_deref(),
            Some("b")
        );
    }

    #[test]
    fn done_sentinel_ends_the_stream() {
        // Drive ChatStream's payload handling through a raw decoder, the
        // same way poll_next does.
        let mut decoder = RawSseDecoder::new();
        let bytes = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]\n\n";
        let frames = decoder.push(bytes);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].as_ref().unwrap(), b"[DONE]");
        let first =
            serde_json::from_slice::<CompletionChunk>(&frames[0].as_ref().unwrap()[..]).unwrap();
        assert_eq!(
            first.choices[0].delta.as_ref().unwrap().text().as_deref(),
            Some("hi")
        );
    }
}
