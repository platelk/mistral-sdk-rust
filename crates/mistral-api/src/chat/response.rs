//! Response types for `POST /v1/chat/completions`.
//!
//! Decoding is lenient: every field is optional or defaulted, a missing field
//! never fails decoding, and unmodelled keys are kept in `extra`. A present
//! field of the wrong JSON type fails decoding with [`crate::Error::Decode`].

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::content_text;
use crate::Usage;

/// The response envelope of a chat completion.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatResponse {
    /// The completion id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"chat.completion"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The model that produced the completion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The creation time, seconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    /// The token usage, when the API reported a well-formed one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// The completion choices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// Every other field of the envelope.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One completion choice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// The choice index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    /// The generated message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<AssistantMessage>,
    /// Why generation stopped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<FinishReason>,
    /// Every other field of the choice.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The assistant message of a [`Choice`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssistantMessage {
    /// The role, `"assistant"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The content: a string, an array of parts, or any other JSON value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
    /// The tool calls, when the model called tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Every other field of the message (for example `prefix`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AssistantMessage {
    /// The text content of the message, per the [`content_text`] rule.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        self.content.as_ref().and_then(content_text)
    }
}

/// One tool call of an [`AssistantMessage`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The tool call id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The function called; defaults to an empty one when absent.
    #[serde(default)]
    pub function: FunctionCall,
    /// Every other field of the tool call (for example `type`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The function of a [`ToolCall`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionCall {
    /// The function name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The arguments: a JSON string or an object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Arguments>,
    /// Every other field of the function call.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The arguments of a [`FunctionCall`]: a raw JSON string or a JSON object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Arguments {
    /// The arguments as a raw JSON string.
    String(String),
    /// The arguments as a JSON object.
    Object(Map<String, Value>),
}

/// Why generation stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinishReason {
    /// `"stop"`.
    Stop,
    /// `"length"`.
    Length,
    /// `"model_length"`.
    ModelLength,
    /// `"error"`.
    Error,
    /// `"tool_calls"`.
    ToolCalls,
    /// Any other value, kept as is.
    Unknown(String),
}

impl FinishReason {
    fn as_str(&self) -> &str {
        match self {
            Self::Stop => "stop",
            Self::Length => "length",
            Self::ModelLength => "model_length",
            Self::Error => "error",
            Self::ToolCalls => "tool_calls",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for FinishReason {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for FinishReason {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "stop" => Self::Stop,
            "length" => Self::Length,
            "model_length" => Self::ModelLength,
            "error" => Self::Error,
            "tool_calls" => Self::ToolCalls,
            _ => Self::Unknown(value),
        })
    }
}
