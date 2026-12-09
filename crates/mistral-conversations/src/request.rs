//! Request types for the `/v1/conversations*` endpoints.
//!
//! `None`/`Absent` fields are omitted from the wire body; `extra` is
//! flattened last. The streaming endpoints reuse the non-streaming request
//! types — the accessor injects `"stream": true` into the body.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;
use mistral_api::chat::{
    GuardrailConfig, Prediction, ReasoningEffort, ResponseFormat, Tool, ToolChoice,
};

use crate::entries::{Entry, decode_variant};

/// The `inputs` of a conversation request: a plain string or a list of
/// entries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConversationInputs {
    /// A plain text input.
    Text(String),
    /// A list of entries.
    Entries(Vec<Entry>),
}

impl ConversationInputs {
    /// A plain text input.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }
}

/// Where a handoff is executed: `"client"` or `"server"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandoffExecution {
    /// `"client"`.
    Client,
    /// `"server"`.
    Server,
    /// Any other value, kept as is.
    Unknown(String),
}

impl HandoffExecution {
    fn as_str(&self) -> &str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for HandoffExecution {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for HandoffExecution {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "client" => Self::Client,
            "server" => Self::Server,
            _ => Self::Unknown(value),
        })
    }
}

/// An agent version: a string tag or a number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentVersion {
    /// A string tag, e.g. `"latest"`.
    Text(String),
    /// A numeric version.
    Number(i64),
}

/// A stop sequence of [`CompletionArgs`]: one string or a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Stop {
    /// One stop sequence.
    Text(String),
    /// Several stop sequences.
    List(Vec<String>),
}

/// The confirmation of a tool call: `"allow"` or `"deny"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// `"allow"`.
    Allow,
    /// `"deny"`.
    Deny,
    /// Any other value, kept as is.
    Unknown(String),
}

impl Confirmation {
    fn as_str(&self) -> &str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for Confirmation {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Confirmation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "allow" => Self::Allow,
            "deny" => Self::Deny,
            _ => Self::Unknown(value),
        })
    }
}

/// A tool call confirmation sent with `append`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallConfirmation {
    /// The id of the tool call being confirmed.
    pub tool_call_id: String,
    /// The confirmation.
    pub confirmation: Confirmation,
    /// Every other field of the confirmation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The white-listed completion arguments of a conversation request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompletionArgs {
    /// The stop sequences.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub stop: Nullable<Stop>,
    /// The presence penalty.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub presence_penalty: Nullable<f64>,
    /// The frequency penalty.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub frequency_penalty: Nullable<f64>,
    /// The sampling temperature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub temperature: Nullable<f64>,
    /// The nucleus sampling parameter.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_p: Nullable<f64>,
    /// The maximum number of tokens to generate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_tokens: Nullable<u32>,
    /// The random seed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub random_seed: Nullable<i64>,
    /// A speculative prediction of the output.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prediction: Nullable<Prediction>,
    /// The requested response format.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub response_format: Nullable<ResponseFormat>,
    /// The tool choice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_choice: Nullable<ToolChoice>,
    /// The reasoning effort.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reasoning_effort: Nullable<ReasoningEffort>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A tool of a conversation request, tagged by `type` on the wire.
#[derive(Clone, Debug, PartialEq)]
pub enum ConversationTool {
    /// A function tool: `"function"`.
    Function(Tool),
    /// A web search tool: `"web_search"`.
    WebSearch(BuiltinTool),
    /// A premium web search tool: `"web_search_premium"`.
    WebSearchPremium(BuiltinTool),
    /// A code interpreter tool: `"code_interpreter"`.
    CodeInterpreter(BuiltinTool),
    /// An image generation tool: `"image_generation"`.
    ImageGeneration(BuiltinTool),
    /// A document library tool: `"document_library"`.
    DocumentLibrary(DocumentLibraryTool),
    /// A custom connector tool: `"custom_connector"` (or `"mistral_mcp"`).
    CustomConnector(CustomConnectorTool),
    /// Any other tool, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for ConversationTool {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Function(tool) => tool.serialize(serializer),
            Self::WebSearch(tool) => {
                crate::entries::serialize_tagged("web_search", tool, serializer)
            }
            Self::WebSearchPremium(tool) => {
                crate::entries::serialize_tagged("web_search_premium", tool, serializer)
            }
            Self::CodeInterpreter(tool) => {
                crate::entries::serialize_tagged("code_interpreter", tool, serializer)
            }
            Self::ImageGeneration(tool) => {
                crate::entries::serialize_tagged("image_generation", tool, serializer)
            }
            Self::DocumentLibrary(tool) => {
                crate::entries::serialize_tagged("document_library", tool, serializer)
            }
            Self::CustomConnector(tool) => {
                crate::entries::serialize_tagged("custom_connector", tool, serializer)
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ConversationTool {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = value.get("type").and_then(Value::as_str).unwrap_or("");
        Ok(match tag {
            "function" => match serde_json::from_value::<Tool>(value.clone()) {
                Ok(tool) => Self::Function(tool),
                Err(_) => Self::Unknown(value),
            },
            "web_search" => match decode_variant::<BuiltinTool>(&value) {
                Some(tool) => Self::WebSearch(tool),
                None => Self::Unknown(value),
            },
            "web_search_premium" => match decode_variant::<BuiltinTool>(&value) {
                Some(tool) => Self::WebSearchPremium(tool),
                None => Self::Unknown(value),
            },
            "code_interpreter" => match decode_variant::<BuiltinTool>(&value) {
                Some(tool) => Self::CodeInterpreter(tool),
                None => Self::Unknown(value),
            },
            "image_generation" => match decode_variant::<BuiltinTool>(&value) {
                Some(tool) => Self::ImageGeneration(tool),
                None => Self::Unknown(value),
            },
            "document_library" => {
                match serde_json::from_value::<DocumentLibraryTool>(value.clone()) {
                    Ok(tool) => Self::DocumentLibrary(tool),
                    Err(_) => Self::Unknown(value),
                }
            }
            "custom_connector" | "mistral_mcp" => {
                match serde_json::from_value::<CustomConnectorTool>(value.clone()) {
                    Ok(tool) => Self::CustomConnector(tool),
                    Err(_) => Self::Unknown(value),
                }
            }
            _ => Self::Unknown(value),
        })
    }
}

/// A built-in tool with an opaque `tool_configuration`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BuiltinTool {
    /// The tool configuration, kept as-is.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_configuration: Nullable<Value>,
    /// Every other field of the tool (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A document library tool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentLibraryTool {
    /// The library ids to search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_ids: Option<Vec<String>>,
    /// The tool configuration, kept as-is.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_configuration: Nullable<Value>,
    /// Every other field of the tool (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A custom connector tool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomConnectorTool {
    /// The connector id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector_id: Option<String>,
    /// The authorization, kept as-is.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub authorization: Nullable<Value>,
    /// The tool configuration, kept as-is.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_configuration: Nullable<Value>,
    /// Every other field of the tool (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/conversations` (start): create a conversation with
/// a base model or an agent and append entries.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StartConversation {
    /// The inputs to append.
    pub inputs: ConversationInputs,
    /// Whether to store the conversation server-side.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub store: Nullable<bool>,
    /// Where a handoff is executed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub handoff_execution: Nullable<HandoffExecution>,
    /// The system instructions.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The tools the model may call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tools: Nullable<Vec<ConversationTool>>,
    /// The white-listed completion arguments.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completion_args: Nullable<CompletionArgs>,
    /// The guardrails to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<GuardrailConfig>>,
    /// The conversation name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The conversation description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Free-form metadata.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The agent to run the conversation with.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The agent version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_version: Nullable<AgentVersion>,
    /// The base model to run the conversation with.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl StartConversation {
    /// A start request with the given `inputs` and every optional field
    /// absent.
    #[must_use]
    pub fn new(inputs: ConversationInputs) -> Self {
        Self {
            inputs,
            store: Nullable::Absent,
            handoff_execution: Nullable::Absent,
            instructions: Nullable::Absent,
            tools: Nullable::Absent,
            completion_args: Nullable::Absent,
            guardrails: Nullable::Absent,
            name: Nullable::Absent,
            description: Nullable::Absent,
            metadata: Nullable::Absent,
            agent_id: Nullable::Absent,
            agent_version: Nullable::Absent,
            model: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `POST /v1/conversations/{id}` (append).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AppendConversation {
    /// The entries to append.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<ConversationInputs>,
    /// Whether to store the results server-side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<bool>,
    /// Where a handoff is executed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_execution: Option<HandoffExecution>,
    /// The white-listed completion arguments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_args: Option<CompletionArgs>,
    /// The tool call confirmations.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_confirmations: Nullable<Vec<ToolCallConfirmation>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/conversations/{id}/restart`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RestartConversation {
    /// The id of the entry to restart from.
    pub from_entry_id: String,
    /// The entries to append after the restart point.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<ConversationInputs>,
    /// Whether to store the results server-side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<bool>,
    /// Where a handoff is executed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_execution: Option<HandoffExecution>,
    /// The white-listed completion arguments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_args: Option<CompletionArgs>,
    /// The guardrails to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<GuardrailConfig>>,
    /// Free-form metadata.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The agent version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_version: Nullable<AgentVersion>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl RestartConversation {
    /// A restart request from `from_entry_id` with every optional field
    /// absent.
    #[must_use]
    pub fn new(from_entry_id: impl Into<String>) -> Self {
        Self {
            from_entry_id: from_entry_id.into(),
            inputs: None,
            store: None,
            handoff_execution: None,
            completion_args: None,
            guardrails: Nullable::Absent,
            metadata: Nullable::Absent,
            agent_version: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The query of `GET /v1/conversations`: only the set fields are sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ListConversations {
    /// The page number, 0-based.
    pub page: Option<u32>,
    /// The number of conversations per page.
    pub page_size: Option<u32>,
    /// A metadata filter, sent as a JSON-encoded query value.
    pub metadata: Option<Map<String, Value>>,
}
