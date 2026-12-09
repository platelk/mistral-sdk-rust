//! Streaming types of the Responses API: the [`ResponseStream`] of
//! [`ResponseStreamFrame`]s returned by
//! [`Responses::stream`](super::Responses::stream), and the tagged
//! [`ResponseStreamEvent`] payloads.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::request::{OutputRefusal, OutputText, ReasoningContent};
use super::response::{OutputItem, ResponseObject};
use super::{DONE, decode_variant, serialize_tagged};
use crate::sse::RawSseDecoder;
use crate::{Error, Nullable, RawStream};

/// One SSE frame of the streaming response: an `event` name and a `data`
/// payload tagged by its own `type`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseStreamFrame {
    /// The event name, e.g. `"response.output_text.delta"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The event payload.
    #[serde(default)]
    pub data: ResponseStreamEvent,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// The `data` payload of one response stream frame, tagged by `type`.
    /// One streaming event of the Responses API.
    ResponseStreamEvent {
        /// `"response.created"`.
        Created(ResponseLifecycleEvent) => "response.created",
        /// `"response.in_progress"`.
        InProgress(ResponseLifecycleEvent) => "response.in_progress",
        /// `"response.completed"`.
        Completed(ResponseLifecycleEvent) => "response.completed",
        /// `"response.incomplete"`.
        Incomplete(ResponseLifecycleEvent) => "response.incomplete",
        /// `"response.failed"`.
        Failed(ResponseLifecycleEvent) => "response.failed",
        /// `"error"`.
        Error(ResponseErrorEvent) => "error",
        /// `"response.output_item.added"`.
        OutputItemAdded(OutputItemEvent) => "response.output_item.added",
        /// `"response.output_item.done"`.
        OutputItemDone(OutputItemEvent) => "response.output_item.done",
        /// `"response.function_call_arguments.delta"`.
        FunctionCallArgumentsDelta(FunctionCallArgumentsDeltaEvent) => "response.function_call_arguments.delta",
        /// `"response.function_call_arguments.done"`.
        FunctionCallArgumentsDone(FunctionCallArgumentsDoneEvent) => "response.function_call_arguments.done",
        /// `"response.content_part.added"`.
        ContentPartAdded(ContentPartEvent) => "response.content_part.added",
        /// `"response.content_part.done"`.
        ContentPartDone(ContentPartEvent) => "response.content_part.done",
        /// `"response.reasoning_text.delta"`.
        ReasoningTextDelta(ReasoningTextDeltaEvent) => "response.reasoning_text.delta",
        /// `"response.reasoning_text.done"`.
        ReasoningTextDone(ReasoningTextDoneEvent) => "response.reasoning_text.done",
        /// `"response.output_text.delta"`.
        OutputTextDelta(OutputTextDeltaEvent) => "response.output_text.delta",
        /// `"response.output_text.done"`.
        OutputTextDone(OutputTextDoneEvent) => "response.output_text.done",
    }
}

/// A lifecycle event (`"response.created"`, `"response.in_progress"`,
/// `"response.completed"`, `"response.incomplete"`, `"response.failed"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseLifecycleEvent {
    /// The response at this point of the stream.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<ResponseObject>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.*"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An `"error"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseErrorEvent {
    /// The error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub code: Nullable<String>,
    /// The parameter the error concerns.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub param: Nullable<String>,
    /// The object type (`"error"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.output_item.added"` / `"response.output_item.done"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputItemEvent {
    /// The output item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<OutputItem>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.output_item.*"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.function_call_arguments.delta"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionCallArgumentsDeltaEvent {
    /// The arguments delta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    /// The id of the function call item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.function_call_arguments.delta"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.function_call_arguments.done"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionCallArgumentsDoneEvent {
    /// The full arguments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// The id of the function call item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.function_call_arguments.done"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.content_part.added"` / `"response.content_part.done"`
/// event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContentPartEvent {
    /// The index of the part in the item content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_index: Option<i64>,
    /// The id of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The content part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<ContentPart>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.content_part.*"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// One content part of a stream event, tagged by `type`.
    /// A content part streamed by `"response.content_part.*"` events.
    ContentPart {
        /// `"output_text"`.
        OutputText(OutputText) => "output_text",
        /// `"refusal"`.
        Refusal(OutputRefusal) => "refusal",
        /// `"reasoning_text"`.
        ReasoningText(ReasoningContent) => "reasoning_text",
    }
}

/// A `"response.reasoning_text.delta"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReasoningTextDeltaEvent {
    /// The index of the part in the item content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_index: Option<i64>,
    /// The text delta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    /// The id of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.reasoning_text.delta"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.reasoning_text.done"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReasoningTextDoneEvent {
    /// The index of the part in the item content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_index: Option<i64>,
    /// The id of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The full reasoning text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The object type (`"response.reasoning_text.done"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.output_text.delta"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputTextDeltaEvent {
    /// The index of the part in the item content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_index: Option<i64>,
    /// The text delta.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    /// The id of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The logprobs of the delta.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logprobs: Vec<StreamLogprob>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The object type (`"response.output_text.delta"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"response.output_text.done"` event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputTextDoneEvent {
    /// The index of the part in the item content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_index: Option<i64>,
    /// The id of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// The logprobs of the full text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logprobs: Vec<StreamLogprob>,
    /// The index of the item in the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<i64>,
    /// The sequence number of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence_number: Option<i64>,
    /// The full text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The object type (`"response.output_text.done"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One logprob of a text delta/done event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StreamLogprob {
    /// The token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The logprob of the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprob: Option<f64>,
    /// The top alternative tokens.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_logprobs: Nullable<Vec<StreamTopLogprob>>,
    /// Every other field of the logprob.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One top alternative token of a [`StreamLogprob`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StreamTopLogprob {
    /// The token.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub token: Nullable<String>,
    /// The logprob of the token.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub logprob: Nullable<f64>,
    /// Every other field of the top logprob.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The SSE stream of response events returned by
/// [`Responses::stream`](super::Responses::stream): one
/// [`ResponseStreamFrame`] per `data:` frame, ended by the `data: [DONE]`
/// sentinel or the end of the response. Transport errors pass through
/// unchanged as `Err` items (one item, then the stream ends); SSE framing
/// and event-decoding errors are [`Error::Stream`] items and decoding
/// continues with the next frame.
#[derive(Debug)]
pub struct ResponseStream {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<ResponseStreamFrame, Error>>,
    done: bool,
}

impl ResponseStream {
    pub(crate) fn new(raw: RawStream) -> Self {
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
            Ok(bytes) => match serde_json::from_slice::<ResponseStreamFrame>(&bytes) {
                Ok(frame) => self.pending.push_back(Ok(frame)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

impl Stream for ResponseStream {
    type Item = Result<ResponseStreamFrame, Error>;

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
