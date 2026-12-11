//! The result of a run: a port of client-python `extra/run/result.py`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::entries::{ContentChunk, Entry, MessageContent, MessageOutputEntry};
use crate::events::{ConversationEventData, FunctionCallEvent, MessageOutputEvent};
use crate::{FunctionCallEntry, FunctionResultEntry};

use super::error::RunError;

/// The string of a [`Nullable`](mistral_api::Nullable) string field.
fn nullable_str(value: &mistral_api::Nullable<String>) -> &str {
    match value {
        mistral_api::Nullable::Value(text) => text,
        _ => "",
    }
}

/// A file produced during a run (Python `RunFiles`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunFile {
    /// The file id.
    pub id: String,
    /// The file name.
    pub name: String,
    /// The file content.
    pub content: Vec<u8>,
}

/// The summary of a run (Python `RunResult`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunResult {
    /// The entries the run was started with.
    pub input_entries: Vec<Entry>,
    /// The conversation id, once the run started one.
    pub conversation_id: Option<String>,
    /// Everything the conversation produced (messages, function calls,
    /// function results, tool executions, handoffs).
    pub output_entries: Vec<Entry>,
    /// The files produced during the run, by file id.
    pub files: BTreeMap<String, RunFile>,
}

impl RunResult {
    /// All entries of the run: inputs followed by outputs (Python `entries`).
    #[must_use]
    pub fn entries(&self) -> Vec<Entry> {
        let mut entries = self.input_entries.clone();
        entries.extend(self.output_entries.iter().cloned());
        entries
    }

    /// The text of every `message.output` output entry, joined by newlines
    /// (Python `output_as_text`).
    ///
    /// # Errors
    ///
    /// [`RunError::NoOutputFormat`]-style failure when no output entries
    /// were produced (Python raises `ValueError`).
    pub fn output_as_text(&self) -> Result<String, RunError> {
        let mut parts = Vec::new();
        for entry in &self.output_entries {
            if let Entry::MessageOutput(_) = entry {
                parts.push(as_text(entry));
            }
        }
        if parts.is_empty() {
            return Err(RunError::NoOutputFormat);
        }
        Ok(parts.join("\n"))
    }

    /// Looks up a produced file by id (Python `get_file`).
    #[must_use]
    pub fn get_file(&self, file_id: &str) -> Option<&RunFile> {
        self.files.get(file_id)
    }
}

/// The textual representation of one output entry (Python `as_text`): text
/// chunks are concatenated, file chunks become `<File id=.. name=..>` and
/// reference chunks `<Reference title=..>`.
#[must_use]
pub fn as_text(entry: &Entry) -> String {
    let Entry::MessageOutput(MessageOutputEntry {
        content: Some(content),
        ..
    }) = entry
    else {
        return String::new();
    };
    match content {
        MessageContent::Text(text) => text.clone(),
        MessageContent::Chunks(chunks) => {
            let mut text = String::new();
            for chunk in chunks {
                match chunk {
                    ContentChunk::Text(text_chunk) => {
                        text.push_str(text_chunk.text.as_deref().unwrap_or(""));
                    }
                    ContentChunk::ToolFile(file) => {
                        text.push_str(&format!(
                            "<File id={} name={}>",
                            file.file_id.as_deref().unwrap_or(""),
                            nullable_str(&file.file_name)
                        ));
                    }
                    ContentChunk::ToolReference(reference) => {
                        text.push_str(&format!(
                            "<Reference title={}>",
                            reference.title.as_deref().unwrap_or("")
                        ));
                    }
                    _ => {}
                }
            }
            text
        }
    }
}

/// Rebuilds one normalised [`MessageContent`] from streamed content
/// fragments (Python `reconstitute_message_content`): plain strings are
/// concatenated, text chunks merged, other chunks kept.
#[must_use]
pub fn reconstitute_message_content(chunks: &[MessageContent]) -> MessageContent {
    if chunks
        .iter()
        .all(|chunk| matches!(chunk, MessageContent::Text(_)))
    {
        let mut text = String::new();
        for chunk in chunks {
            if let MessageContent::Text(fragment) = chunk {
                text.push_str(fragment);
            }
        }
        return MessageContent::Text(text);
    }
    let mut content: Vec<ContentChunk> = Vec::new();
    for chunk in chunks {
        match chunk {
            MessageContent::Text(fragment) => push_text(&mut content, fragment),
            MessageContent::Chunks(parts) => {
                for part in parts {
                    match part {
                        ContentChunk::Text(text_chunk) => {
                            push_text(&mut content, text_chunk.text.as_deref().unwrap_or(""))
                        }
                        other => content.push(other.clone()),
                    }
                }
            }
        }
    }
    MessageContent::Chunks(content)
}

fn push_text(content: &mut Vec<ContentChunk>, text: &str) {
    if let Some(ContentChunk::Text(last)) = content.last_mut() {
        let mut merged = last.text.take().unwrap_or_default();
        merged.push_str(text);
        last.text = Some(merged);
    } else {
        content.push(ContentChunk::Text(crate::entries::TextChunk {
            text: Some(text.to_owned()),
            ..Default::default()
        }));
    }
}

/// Recreates the output entries from the events of one streamed response,
/// grouped by `output_index` (Python `reconstitue_entries`).
#[must_use]
pub fn reconstitute_entries(
    received_event_tracker: &BTreeMap<u32, Vec<ConversationEventData>>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    for events in received_event_tracker.values() {
        let Some(first) = events.first() else {
            continue;
        };
        match first {
            ConversationEventData::MessageOutputDelta(MessageOutputEvent {
                id,
                created_at,
                output_index: _,
                model,
                agent_id,
                role,
                ..
            }) => {
                let contents: Vec<MessageContent> = events
                    .iter()
                    .filter_map(|event| match event {
                        ConversationEventData::MessageOutputDelta(delta) => delta.content.clone(),
                        _ => None,
                    })
                    .collect();
                entries.push(Entry::MessageOutput(MessageOutputEntry {
                    content: Some(reconstitute_message_content(&contents)),
                    role: role.clone(),
                    created_at: created_at.clone(),
                    agent_id: agent_id.clone(),
                    model: model.clone(),
                    id: id.clone(),
                    ..Default::default()
                }));
            }
            ConversationEventData::FunctionCallDelta(FunctionCallEvent {
                id,
                name,
                tool_call_id,
                created_at,
                model,
                agent_id,
                confirmation_status,
                ..
            }) => {
                let mut arguments = String::new();
                for event in events {
                    if let ConversationEventData::FunctionCallDelta(delta) = event {
                        if let Some(fragment) = &delta.arguments {
                            arguments.push_str(fragment);
                        }
                    }
                }
                entries.push(Entry::FunctionCall(FunctionCallEntry {
                    tool_call_id: tool_call_id.clone(),
                    name: name.clone(),
                    arguments: Some(Value::String(arguments)),
                    created_at: created_at.clone(),
                    agent_id: agent_id.clone(),
                    model: model.clone(),
                    id: id.clone(),
                    confirmation_status: confirmation_status.clone(),
                    ..Default::default()
                }));
            }
            _ => {}
        }
    }
    entries
}

/// A `function.result` stream event emitted while a run executes tools
/// (Python `FunctionResultEvent`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionResultEvent {
    /// The event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The event type, `"function.result"`.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// The tool result.
    pub result: String,
    /// The id of the tool call this result answers.
    pub tool_call_id: String,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl FunctionResultEvent {
    /// A `function.result` event from a function result entry.
    #[must_use]
    pub fn from_result(result: &FunctionResultEntry) -> Self {
        Self {
            id: result.id.clone(),
            event_type: Some("function.result".to_owned()),
            result: result.result.clone().unwrap_or_default(),
            tool_call_id: result.tool_call_id.clone().unwrap_or_default(),
            created_at: result.created_at.clone(),
            output_index: Some(0),
            extra: Map::new(),
        }
    }
}

/// One item of a [`run_stream`](super::Conversations::run_stream) stream:
/// a conversation event, a `function.result` event, or the final
/// [`RunResult`] (Python yields `RunResultEvents` then the `RunResult`).
#[derive(Clone, Debug, PartialEq)]
pub enum RunStreamItem {
    /// A raw conversation SSE event.
    Event(crate::ConversationEvent),
    /// A `function.result` event for an executed tool call.
    FunctionResult(FunctionResultEvent),
    /// The final run summary, always the last item.
    Done(RunResult),
}
