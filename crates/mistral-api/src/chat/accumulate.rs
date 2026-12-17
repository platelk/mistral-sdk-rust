//! Accumulating a streaming chat completion into a complete
//! [`ChatResponse`]: the Rust port of client-python
//! `extra/observability/streaming.py` (`accumulate_chunks_to_response_dict`).
//!
//! [`StreamAccumulator`] folds [`CompletionChunk`] deltas: the envelope
//! `id`/`model`/`created`/`usage` are first-wins, choices are keyed by their
//! `index` (defaulting to 0), message text fragments concatenate into one
//! string (non-text parts are skipped, exactly like the Python helper), and
//! tool-call deltas merge by `index` — appended when the delta carries no
//! index — with the `id` taken from the last delta that has one and the
//! `function.name` / `function.arguments` fragments concatenated in order.
//! [`ChatStream::collect_response`] drives a whole stream through one
//! accumulator and returns the assembled [`ChatResponse`].

use std::collections::BTreeMap;

use futures_util::StreamExt;
use serde_json::{Map, Value};

use super::response::{
    Arguments, AssistantMessage, ChatResponse, Choice, FinishReason, FunctionCall, ToolCall,
};
use super::stream::{ChatStream, CompletionChunk};
use crate::{Error, Usage};

/// The `object` value of an assembled [`ChatResponse`]: the chunks carry
/// `"chat.completion.chunk"`, the assembled response is a completion.
const RESPONSE_OBJECT: &str = "chat.completion";

/// Folds [`CompletionChunk`] deltas of a [`ChatStream`] into one
/// [`ChatResponse`]. Created with [`StreamAccumulator::new`], fed with
/// [`StreamAccumulator::push`], assembled with
/// [`StreamAccumulator::finish`].
#[derive(Clone, Debug, Default)]
pub struct StreamAccumulator {
    id: Option<String>,
    model: Option<String>,
    created: Option<i64>,
    usage: Option<Usage>,
    extra: Map<String, Value>,
    choices: BTreeMap<u32, AccumulatedChoice>,
}

/// One accumulated choice, keyed by its index in [`StreamAccumulator`].
#[derive(Clone, Debug)]
struct AccumulatedChoice {
    role: Option<String>,
    content: String,
    tool_calls: Vec<AccumulatedToolCall>,
    finish_reason: Option<FinishReason>,
    extra: Map<String, Value>,
    message_extra: Map<String, Value>,
}

/// One accumulated tool call of an [`AccumulatedChoice`].
#[derive(Clone, Debug, Default)]
struct AccumulatedToolCall {
    id: Option<String>,
    name: String,
    arguments: String,
    extra: Map<String, Value>,
    function_extra: Map<String, Value>,
}

impl StreamAccumulator {
    /// An empty accumulator.
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "serde_json::Map::new is not const"
    )]
    pub fn new() -> Self {
        Self {
            id: None,
            model: None,
            created: None,
            usage: None,
            extra: Map::new(),
            choices: BTreeMap::new(),
        }
    }

    /// Whether no chunk has been pushed yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.choices.is_empty() && self.id.is_none() && self.usage.is_none()
    }

    /// Folds one chunk into the accumulator. Envelope fields are first-wins;
    /// per-choice `finish_reason` and tool-call `id` are last-wins; `extra`
    /// maps merge first-wins.
    pub fn push(&mut self, chunk: &CompletionChunk) {
        if self.id.is_none() {
            self.id.clone_from(&chunk.id);
        }
        if self.model.is_none() {
            self.model.clone_from(&chunk.model);
        }
        if self.created.is_none() {
            self.created = chunk.created;
        }
        if self.usage.is_none() {
            self.usage.clone_from(&chunk.usage);
        }
        merge_first_wins(&mut self.extra, &chunk.extra);
        for choice in &chunk.choices {
            let index = choice.index.unwrap_or(0);
            let accumulated = self.choices.entry(index).or_insert_with(|| {
                // client-python seeds the message with role "assistant".
                AccumulatedChoice {
                    role: Some("assistant".to_owned()),
                    content: String::new(),
                    tool_calls: Vec::new(),
                    finish_reason: None,
                    extra: Map::new(),
                    message_extra: Map::new(),
                }
            });
            merge_first_wins(&mut accumulated.extra, &choice.extra);
            if let Some(finish_reason) = &choice.finish_reason {
                accumulated.finish_reason = Some(finish_reason.clone());
            }
            if let Some(delta) = &choice.delta {
                if let Some(role) = &delta.role {
                    accumulated.role = Some(role.clone());
                }
                if let Some(text) = delta.text() {
                    accumulated.content.push_str(&text);
                }
                merge_first_wins(&mut accumulated.message_extra, &delta.extra);
                if let Some(tool_calls) = &delta.tool_calls {
                    for tool_call in tool_calls {
                        accumulated.push_tool_call(tool_call);
                    }
                }
            }
        }
    }

    /// Assembles the accumulated [`ChatResponse`]: choices sorted by index,
    /// `object` set to `"chat.completion"`, message `content` always a
    /// string (possibly empty, like the Python helper), and tool calls with
    /// empty `name`/`arguments` left as `None`.
    #[must_use]
    pub fn finish(self) -> ChatResponse {
        let choices = self
            .choices
            .into_iter()
            .map(|(index, accumulated)| {
                let tool_calls = accumulated.tool_calls.into_iter().map(finish_tool_call);
                let tool_calls: Vec<ToolCall> = tool_calls.collect();
                Choice {
                    index: Some(index),
                    message: Some(AssistantMessage {
                        role: accumulated.role,
                        content: Some(Value::String(accumulated.content)),
                        tool_calls: if tool_calls.is_empty() {
                            None
                        } else {
                            Some(tool_calls)
                        },
                        extra: accumulated.message_extra,
                    }),
                    finish_reason: accumulated.finish_reason,
                    extra: accumulated.extra,
                }
            })
            .collect();
        ChatResponse {
            id: self.id,
            object: Some(RESPONSE_OBJECT.to_owned()),
            model: self.model,
            created: self.created,
            usage: self.usage,
            choices,
            extra: self.extra,
        }
    }
}

impl AccumulatedChoice {
    /// Folds one tool-call delta: the delta's `index` selects the call (a
    /// missing index appends a new one), `id` is last-wins, and the
    /// `function.name` / `function.arguments` fragments concatenate.
    fn push_tool_call(&mut self, tool_call: &super::stream::DeltaToolCall) {
        let position = tool_call
            .index
            .and_then(|index| usize::try_from(index).ok())
            .unwrap_or(self.tool_calls.len());
        while self.tool_calls.len() <= position {
            self.tool_calls.push(AccumulatedToolCall::default());
        }
        let accumulated = &mut self.tool_calls[position];
        if let Some(id) = &tool_call.id {
            accumulated.id = Some(id.clone());
        }
        if let Some(r#type) = &tool_call.r#type {
            accumulated
                .extra
                .entry("type".to_owned())
                .or_insert_with(|| Value::String(r#type.clone()));
        }
        merge_first_wins(&mut accumulated.extra, &tool_call.extra);
        if let Some(function) = &tool_call.function {
            if let Some(name) = &function.name {
                accumulated.name.push_str(name);
            }
            if let Some(arguments) = &function.arguments {
                match arguments {
                    Arguments::String(fragment) => accumulated.arguments.push_str(fragment),
                    // Streamed arguments are string fragments on the wire; an
                    // object delta is appended as its compact JSON.
                    Arguments::Object(map) => {
                        accumulated
                            .arguments
                            .push_str(&Value::Object(map.clone()).to_string());
                    }
                }
            }
            merge_first_wins(&mut accumulated.function_extra, &function.extra);
        }
    }
}

/// Builds the finished [`ToolCall`] of an [`AccumulatedToolCall`].
fn finish_tool_call(accumulated: AccumulatedToolCall) -> ToolCall {
    ToolCall {
        id: accumulated.id,
        function: FunctionCall {
            name: if accumulated.name.is_empty() {
                None
            } else {
                Some(accumulated.name)
            },
            arguments: if accumulated.arguments.is_empty() {
                None
            } else {
                Some(Arguments::String(accumulated.arguments))
            },
            extra: accumulated.function_extra,
        },
        extra: accumulated.extra,
    }
}

/// Inserts every key of `source` missing from `target` (first wins).
fn merge_first_wins(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    for (key, value) in source {
        target.entry(key.clone()).or_insert_with(|| value.clone());
    }
}

impl ChatStream {
    /// Drives the whole stream through a [`StreamAccumulator`] and returns
    /// the assembled [`ChatResponse`]. The first `Err` item ends the
    /// collection and is returned.
    ///
    /// # Errors
    ///
    /// Returns the first stream item that is an `Err` (transport or SSE
    /// framing/decoding failure).
    pub async fn collect_response(mut self) -> Result<ChatResponse, Error> {
        let mut accumulator = StreamAccumulator::new();
        while let Some(item) = self.next().await {
            accumulator.push(&item?);
        }
        Ok(accumulator.finish())
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "accumulator tests pin the merge rules"
)]
mod tests {
    use serde_json::json;

    use super::StreamAccumulator;
    use crate::chat::CompletionChunk;
    use crate::chat::response::Arguments;

    fn chunk(value: serde_json::Value) -> CompletionChunk {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn text_fragments_concatenate_per_choice_index() {
        let mut acc = StreamAccumulator::new();
        acc.push(&chunk(json!({
            "id": "c1", "model": "m",
            "choices": [
                {"index": 0, "delta": {"role": "assistant", "content": "Hel"}},
                {"index": 1, "delta": {"role": "assistant", "content": "wor"}}
            ]
        })));
        acc.push(&chunk(json!({
            "id": "c1", "model": "m",
            "choices": [
                {"index": 0, "delta": {"content": [{"type": "text", "text": "lo"}]}},
                {"index": 1, "delta": {"content": "ld"}, "finish_reason": "stop"}
            ],
            "usage": {"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5}
        })));
        let response = acc.finish();
        assert_eq!(response.id.as_deref(), Some("c1"));
        assert_eq!(response.object.as_deref(), Some("chat.completion"));
        assert_eq!(response.model.as_deref(), Some("m"));
        assert_eq!(response.usage.as_ref().unwrap().total_tokens, Some(5));
        assert_eq!(response.choices.len(), 2);
        assert_eq!(response.choices[0].index, Some(0));
        let message = response.choices[0].message.as_ref().unwrap();
        assert_eq!(message.role.as_deref(), Some("assistant"));
        assert_eq!(message.text().as_deref(), Some("Hello"));
        assert_eq!(
            response.choices[1]
                .message
                .as_ref()
                .unwrap()
                .text()
                .as_deref(),
            Some("world")
        );
        assert_eq!(
            response.choices[1].finish_reason,
            Some(super::super::response::FinishReason::Stop)
        );
    }

    #[test]
    fn tool_call_deltas_merge_by_index_with_fragment_concatenation() {
        let mut acc = StreamAccumulator::new();
        acc.push(&chunk(json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [
                {"index": 0, "id": "call_1", "type": "function",
                 "function": {"name": "get_", "arguments": "{\"city\":"}},
                {"index": 1, "id": "call_2", "type": "function",
                 "function": {"name": "other", "arguments": "{}"}}
            ]}}]
        })));
        acc.push(&chunk(json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [
                {"index": 0, "function": {"name": "weather", "arguments": "\"Paris\"}"}},
                {"function": {"name": "_x", "arguments": "!"}}
            ]}, "finish_reason": "tool_calls"}]
        })));
        let response = acc.finish();
        let message = response.choices[0].message.as_ref().unwrap();
        let tool_calls = message.tool_calls.as_ref().unwrap();
        assert_eq!(tool_calls.len(), 3, "a delta without index appends");
        assert_eq!(tool_calls[0].id.as_deref(), Some("call_1"));
        assert_eq!(tool_calls[0].function.name.as_deref(), Some("get_weather"));
        assert_eq!(
            tool_calls[0].function.arguments.as_ref().unwrap(),
            &Arguments::String("{\"city\":\"Paris\"}".to_owned())
        );
        assert_eq!(tool_calls[0].extra.get("type"), Some(&json!("function")));
        assert_eq!(tool_calls[1].id.as_deref(), Some("call_2"));
        assert_eq!(tool_calls[2].id, None);
        assert_eq!(tool_calls[2].function.name.as_deref(), Some("_x"));
        assert_eq!(
            response.choices[0].finish_reason,
            Some(super::super::response::FinishReason::ToolCalls)
        );
        // The assembled response serialises in the ChatResponse wire shape.
        let wire = serde_json::to_value(&response).unwrap();
        assert_eq!(wire["object"], json!("chat.completion"));
        assert_eq!(
            wire["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"],
            json!("{\"city\":\"Paris\"}")
        );
    }

    #[test]
    fn envelope_fields_are_first_wins_and_extras_merge() {
        let mut acc = StreamAccumulator::new();
        acc.push(&chunk(json!({
            "id": "first", "model": "m1", "system_fingerprint": "fp",
            "choices": [{"index": 0, "delta": {"content": "a"}, "x-choice": 1}]
        })));
        acc.push(&chunk(json!({
            "id": "second", "model": "m2", "system_fingerprint": "ignored", "other": true,
            "choices": [{"index": 0, "delta": {"content": "b", "x-delta": 2}, "x-choice": 9}]
        })));
        let response = acc.finish();
        assert_eq!(response.id.as_deref(), Some("first"));
        assert_eq!(response.model.as_deref(), Some("m1"));
        assert_eq!(response.extra.get("system_fingerprint"), Some(&json!("fp")));
        assert_eq!(response.extra.get("other"), Some(&json!(true)));
        assert_eq!(response.choices[0].extra.get("x-choice"), Some(&json!(1)));
        let message = response.choices[0].message.as_ref().unwrap();
        assert_eq!(message.text().as_deref(), Some("ab"));
        assert_eq!(message.extra.get("x-delta"), Some(&json!(2)));
    }

    #[test]
    fn empty_accumulator_finishes_to_an_empty_response() {
        let response = StreamAccumulator::new().finish();
        assert!(response.choices.is_empty());
        assert_eq!(response.object.as_deref(), Some("chat.completion"));
        assert!(StreamAccumulator::new().is_empty());
    }
}
