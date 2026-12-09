//! Conversation entries: the `inputs` of a request and the `entries`,
//! `messages` and `outputs` of responses.
//!
//! [`Entry`] is tagged by `type` on the wire (`message.input`,
//! `message.output`, `function.call`, `function.result`, `tool.execution`,
//! `agent.handoff`); anything else decodes as [`Entry::Unknown`] and
//! re-serialises unchanged. Every entry struct is lenient: all fields are
//! optional, a missing field never fails decoding, and unmodelled keys are
//! kept in `extra` and re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

/// Serialises `value` as an object with the `type` tag inserted when the
/// value does not carry one already (a decoded entry keeps its original tag
/// in `extra`).
pub(crate) fn serialize_tagged<S, T>(tag: &str, value: &T, serializer: S) -> Result<S::Ok, S::Error>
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
pub(crate) fn decode_variant<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// One conversation entry, tagged by `type` on the wire.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A user/assistant input message: `"message.input"`.
    MessageInput(MessageInputEntry),
    /// An assistant output message: `"message.output"`.
    MessageOutput(MessageOutputEntry),
    /// A function (tool) call: `"function.call"`.
    FunctionCall(FunctionCallEntry),
    /// A function (tool) result: `"function.result"`.
    FunctionResult(FunctionResultEntry),
    /// A built-in tool execution: `"tool.execution"`.
    ToolExecution(ToolExecutionEntry),
    /// An agent handoff: `"agent.handoff"`.
    AgentHandoff(AgentHandoffEntry),
    /// Any other entry, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Entry {
    /// The wire `type` tag of this entry.
    #[must_use]
    pub fn tag(&self) -> &str {
        match self {
            Self::MessageInput(_) => "message.input",
            Self::MessageOutput(_) => "message.output",
            Self::FunctionCall(_) => "function.call",
            Self::FunctionResult(_) => "function.result",
            Self::ToolExecution(_) => "tool.execution",
            Self::AgentHandoff(_) => "agent.handoff",
            Self::Unknown(value) => value.get("type").and_then(Value::as_str).unwrap_or(""),
        }
    }
}

impl Serialize for Entry {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::MessageInput(entry) => serialize_tagged("message.input", entry, serializer),
            Self::MessageOutput(entry) => serialize_tagged("message.output", entry, serializer),
            Self::FunctionCall(entry) => serialize_tagged("function.call", entry, serializer),
            Self::FunctionResult(entry) => serialize_tagged("function.result", entry, serializer),
            Self::ToolExecution(entry) => serialize_tagged("tool.execution", entry, serializer),
            Self::AgentHandoff(entry) => serialize_tagged("agent.handoff", entry, serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = value.get("type").and_then(Value::as_str).unwrap_or("");
        Ok(match tag {
            "message.input" => match decode_variant::<MessageInputEntry>(&value) {
                Some(entry) => Self::MessageInput(entry),
                None => Self::Unknown(value),
            },
            "message.output" => match decode_variant::<MessageOutputEntry>(&value) {
                Some(entry) => Self::MessageOutput(entry),
                None => Self::Unknown(value),
            },
            "function.call" => match decode_variant::<FunctionCallEntry>(&value) {
                Some(entry) => Self::FunctionCall(entry),
                None => Self::Unknown(value),
            },
            "function.result" => match decode_variant::<FunctionResultEntry>(&value) {
                Some(entry) => Self::FunctionResult(entry),
                None => Self::Unknown(value),
            },
            "tool.execution" => match decode_variant::<ToolExecutionEntry>(&value) {
                Some(entry) => Self::ToolExecution(entry),
                None => Self::Unknown(value),
            },
            "agent.handoff" => match decode_variant::<AgentHandoffEntry>(&value) {
                Some(entry) => Self::AgentHandoff(entry),
                None => Self::Unknown(value),
            },
            _ => Self::Unknown(value),
        })
    }
}

/// The content of a message entry: a plain string or a list of chunks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    /// Plain text.
    Text(String),
    /// A list of content chunks.
    Chunks(Vec<ContentChunk>),
}

impl MessageContent {
    /// Plain text content.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }
}

/// One content chunk of a message, tagged by `type` on the wire.
#[derive(Clone, Debug, PartialEq)]
pub enum ContentChunk {
    /// A text chunk: `"text"`.
    Text(TextChunk),
    /// An image chunk: `"image_url"`.
    ImageUrl(ImageUrlChunk),
    /// A document chunk: `"document_url"`.
    DocumentUrl(DocumentUrlChunk),
    /// A thinking chunk: `"thinking"`.
    Thinking(ThinkChunk),
    /// A tool file chunk: `"tool_file"`.
    ToolFile(ToolFileChunk),
    /// A tool reference chunk: `"tool_reference"`.
    ToolReference(ToolReferenceChunk),
    /// Any other chunk, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for ContentChunk {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Text(chunk) => serialize_tagged("text", chunk, serializer),
            Self::ImageUrl(chunk) => serialize_tagged("image_url", chunk, serializer),
            Self::DocumentUrl(chunk) => serialize_tagged("document_url", chunk, serializer),
            Self::Thinking(chunk) => serialize_tagged("thinking", chunk, serializer),
            Self::ToolFile(chunk) => serialize_tagged("tool_file", chunk, serializer),
            Self::ToolReference(chunk) => serialize_tagged("tool_reference", chunk, serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ContentChunk {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = value.get("type").and_then(Value::as_str).unwrap_or("");
        Ok(match tag {
            "text" => match decode_variant::<TextChunk>(&value) {
                Some(chunk) => Self::Text(chunk),
                None => Self::Unknown(value),
            },
            "image_url" => match decode_variant::<ImageUrlChunk>(&value) {
                Some(chunk) => Self::ImageUrl(chunk),
                None => Self::Unknown(value),
            },
            "document_url" => match decode_variant::<DocumentUrlChunk>(&value) {
                Some(chunk) => Self::DocumentUrl(chunk),
                None => Self::Unknown(value),
            },
            "thinking" => match decode_variant::<ThinkChunk>(&value) {
                Some(chunk) => Self::Thinking(chunk),
                None => Self::Unknown(value),
            },
            "tool_file" => match decode_variant::<ToolFileChunk>(&value) {
                Some(chunk) => Self::ToolFile(chunk),
                None => Self::Unknown(value),
            },
            "tool_reference" => match decode_variant::<ToolReferenceChunk>(&value) {
                Some(chunk) => Self::ToolReference(chunk),
                None => Self::Unknown(value),
            },
            _ => Self::Unknown(value),
        })
    }
}

/// A text content chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextChunk {
    /// The text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An image content chunk; `image_url` is an object (`{"url": ..}`) or a
/// plain URL string on the wire, kept as-is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImageUrlChunk {
    /// The image reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<Value>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A document content chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentUrlChunk {
    /// The document URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_url: Option<String>,
    /// The document name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub document_name: Nullable<String>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A thinking content chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThinkChunk {
    /// The thinking parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<Vec<Value>>,
    /// The signature of the thinking block.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature: Nullable<String>,
    /// Whether the thinking block is closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A tool file content chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolFileChunk {
    /// The tool that produced the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// The file id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    /// The file name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub file_name: Nullable<String>,
    /// The file type.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub file_type: Nullable<String>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A tool reference content chunk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolReferenceChunk {
    /// The tool that produced the reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// The reference title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The reference URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub url: Nullable<String>,
    /// The reference favicon.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub favicon: Nullable<String>,
    /// The reference description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A message input entry (`"message.input"`): what the caller appends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MessageInputEntry {
    /// The role, `"user"` or `"assistant"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The content: a plain string or a list of chunks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<MessageContent>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The completion time, RFC 3339.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<String>,
    /// The entry id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Whether this entry is a prefix of the prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<bool>,
    /// Every other field of the entry (`type`, `object`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A message output entry (`"message.output"`): what the model produced.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MessageOutputEntry {
    /// The content: a plain string or a list of chunks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<MessageContent>,
    /// The role, `"assistant"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The completion time, RFC 3339.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<String>,
    /// The agent that produced the entry.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The model that produced the entry.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The entry id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Every other field of the entry (`type`, `object`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A function call entry (`"function.call"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionCallEntry {
    /// The id of the tool call this entry answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The function name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The arguments: a JSON object or a JSON string, kept as-is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The completion time, RFC 3339.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<String>,
    /// The agent that made the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The model that made the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The entry id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The confirmation status of the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub confirmation_status: Nullable<String>,
    /// Every other field of the entry (`type`, `object`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A function result entry (`"function.result"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionResultEntry {
    /// The id of the tool call this result answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The result, as a string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The completion time, RFC 3339.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<String>,
    /// The entry id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Every other field of the entry (`type`, `object`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A built-in tool execution entry (`"tool.execution"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionEntry {
    /// The tool name, a built-in connector name or any other string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The arguments, as a JSON string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The completion time, RFC 3339.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<String>,
    /// The agent that ran the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The model that ran the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The entry id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Extra information about the execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<Map<String, Value>>,
    /// Every other field of the entry (`type`, `object`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An agent handoff entry (`"agent.handoff"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentHandoffEntry {
    /// The id of the agent handing off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_agent_id: Option<String>,
    /// The name of the agent handing off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_agent_name: Option<String>,
    /// The id of the agent handed off to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_agent_id: Option<String>,
    /// The name of the agent handed off to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_agent_name: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The completion time, RFC 3339.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<String>,
    /// The entry id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Every other field of the entry (`type`, `object`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "entry tests pin the tag dispatch and round-trip"
)]
mod tests {
    use serde_json::json;

    use super::{ContentChunk, Entry, MessageContent};

    #[test]
    fn entries_dispatch_on_type_and_round_trip() {
        let raw = json!({
            "type": "message.input",
            "object": "entry",
            "role": "user",
            "content": "hi",
            "id": "e1",
            "future_field": 42,
        });
        let entry: Entry = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(entry.tag(), "message.input");
        assert!(matches!(entry, Entry::MessageInput(_)));
        assert_eq!(serde_json::to_value(&entry).unwrap(), raw);
    }

    #[test]
    fn unknown_entries_are_kept_verbatim() {
        let raw = json!({"type": "something.new", "payload": [1, 2]});
        let entry: Entry = serde_json::from_value(raw.clone()).unwrap();
        assert!(matches!(entry, Entry::Unknown(_)));
        assert_eq!(entry.tag(), "something.new");
        assert_eq!(serde_json::to_value(&entry).unwrap(), raw);
    }

    #[test]
    fn content_is_text_or_chunks() {
        let text: MessageContent = serde_json::from_value(json!("hello")).unwrap();
        assert!(matches!(text, MessageContent::Text(_)));
        let chunks: MessageContent =
            serde_json::from_value(json!([{"type": "text", "text": "a"}, {"type": "mystery"}]))
                .unwrap();
        match chunks {
            MessageContent::Chunks(parts) => {
                assert!(matches!(parts[0], ContentChunk::Text(_)));
                assert!(matches!(parts[1], ContentChunk::Unknown(_)));
            }
            MessageContent::Text(_) => panic!("expected chunks"),
        }
    }

    #[test]
    fn serialized_entries_carry_the_type_tag() {
        let entry = Entry::FunctionResult(super::FunctionResultEntry {
            tool_call_id: Some("call_1".to_owned()),
            result: Some("ok".to_owned()),
            ..Default::default()
        });
        let value = serde_json::to_value(&entry).unwrap();
        assert_eq!(value["type"], json!("function.result"));
        assert_eq!(value["tool_call_id"], json!("call_1"));
    }
}
