//! Response types for the `/v1/conversations*` endpoints.
//!
//! Decoding is lenient like the rest of the SDK: every field is optional, a
//! missing field never fails decoding, and unmodelled keys are kept in
//! `extra` and re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;
use mistral_api::chat::GuardrailConfig;

use crate::entries::Entry;
use crate::request::{AgentVersion, CompletionArgs, ConversationTool};

/// The response of `start`, `append` and `restart` (`object:
/// "conversation.response"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationResponse {
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The new entries created by the call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<Entry>,
    /// The token usage of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<ConversationUsageInfo>,
    /// The object type (`"conversation.response"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The guardrails that ran.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<Map<String, Value>>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The token usage of a conversation call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationUsageInfo {
    /// The prompt tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<u64>,
    /// The completion tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u64>,
    /// The total tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    /// The connector tokens.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub connector_tokens: Nullable<u64>,
    /// The per-connector token counts.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub connectors: Nullable<std::collections::BTreeMap<String, u64>>,
    /// Every other field of the usage.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One conversation of `list` and `get` (`object: "conversation"`): an
/// agent-backed or a model-backed conversation.
#[derive(Clone, Debug, PartialEq)]
pub enum Conversation {
    /// An agent-backed conversation (carries `agent_id`).
    Agent(Box<AgentConversation>),
    /// A model-backed conversation (carries `model`).
    Model(Box<ModelConversation>),
    /// Any other conversation, kept as the whole JSON value and
    /// re-serialised unchanged.
    Unknown(Value),
}

impl Serialize for Conversation {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Agent(conversation) => conversation.serialize(serializer),
            Self::Model(conversation) => conversation.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Conversation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        if value.get("agent_id").is_some() {
            match serde_json::from_value::<AgentConversation>(value.clone()) {
                Ok(conversation) => Ok(Self::Agent(Box::new(conversation))),
                Err(_) => Ok(Self::Unknown(value)),
            }
        } else if value.get("model").is_some() {
            match serde_json::from_value::<ModelConversation>(value.clone()) {
                Ok(conversation) => Ok(Self::Model(Box::new(conversation))),
                Err(_) => Ok(Self::Unknown(value)),
            }
        } else {
            Ok(Self::Unknown(value))
        }
    }
}

/// An agent-backed conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentConversation {
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The update time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The agent id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The conversation name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The conversation description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Free-form metadata.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The object type (`"conversation"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The agent version the conversation runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_version: Nullable<AgentVersion>,
    /// Every other field of the conversation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A model-backed conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelConversation {
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The update time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The model id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The system instructions.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The tools the model may call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ConversationTool>>,
    /// The completion arguments in use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_args: Option<CompletionArgs>,
    /// The guardrails in use.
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
    /// The object type (`"conversation"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Every other field of the conversation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/conversations/{id}/history` (`object:
/// "conversation.history"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationHistory {
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The entries of the conversation, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
    /// The object type (`"conversation.history"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/conversations/{id}/messages` (`object:
/// "conversation.messages"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationMessages {
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The message entries of the conversation, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<Entry>,
    /// The object type (`"conversation.messages"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
