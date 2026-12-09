//! The server-sent events of the conversation streams (`start_stream`,
//! `append_stream`, `restart_stream`).
//!
//! Each SSE `data:` frame is one [`ConversationEvent`]: an `event` name and a
//! `data` payload. [`ConversationEventData`] is tagged by `type` inside the
//! payload; anything else decodes as [`ConversationEventData::Unknown`] and
//! re-serialises unchanged. Every event struct is lenient: all fields are
//! optional, a missing field never fails decoding, and unmodelled keys are
//! kept in `extra` and re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

use crate::entries::{MessageContent, serialize_tagged};
use crate::response::ConversationUsageInfo;

/// Decodes one known variant from a tagged value, falling back to `None`
/// when the payload does not fit the variant's shape.
fn decode_variant<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// One SSE frame of a conversation stream: `{"event": .., "data": ..}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversationEvent {
    /// The event name, e.g. `"conversation.response.started"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The event payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<ConversationEventData>,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of a [`ConversationEvent`], tagged by `type`.
#[derive(Clone, Debug, PartialEq)]
pub enum ConversationEventData {
    /// `"conversation.response.started"`.
    ResponseStarted(ResponseStartedEvent),
    /// `"conversation.response.done"`.
    ResponseDone(ResponseDoneEvent),
    /// `"conversation.response.error"`.
    ResponseError(ResponseErrorEvent),
    /// `"message.output.delta"`.
    MessageOutputDelta(MessageOutputEvent),
    /// `"tool.execution.started"`.
    ToolExecutionStarted(ToolExecutionStartedEvent),
    /// `"tool.execution.delta"`.
    ToolExecutionDelta(ToolExecutionDeltaEvent),
    /// `"tool.execution.done"`.
    ToolExecutionDone(ToolExecutionDoneEvent),
    /// `"agent.handoff.started"`.
    AgentHandoffStarted(AgentHandoffStartedEvent),
    /// `"agent.handoff.done"`.
    AgentHandoffDone(AgentHandoffDoneEvent),
    /// `"function.call.delta"`.
    FunctionCallDelta(FunctionCallEvent),
    /// Any other event, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl ConversationEventData {
    /// The wire `type` tag of this event.
    #[must_use]
    pub fn tag(&self) -> &str {
        match self {
            Self::ResponseStarted(_) => "conversation.response.started",
            Self::ResponseDone(_) => "conversation.response.done",
            Self::ResponseError(_) => "conversation.response.error",
            Self::MessageOutputDelta(_) => "message.output.delta",
            Self::ToolExecutionStarted(_) => "tool.execution.started",
            Self::ToolExecutionDelta(_) => "tool.execution.delta",
            Self::ToolExecutionDone(_) => "tool.execution.done",
            Self::AgentHandoffStarted(_) => "agent.handoff.started",
            Self::AgentHandoffDone(_) => "agent.handoff.done",
            Self::FunctionCallDelta(_) => "function.call.delta",
            Self::Unknown(value) => value.get("type").and_then(Value::as_str).unwrap_or(""),
        }
    }
}

impl Serialize for ConversationEventData {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::ResponseStarted(event) => {
                serialize_tagged("conversation.response.started", event, serializer)
            }
            Self::ResponseDone(event) => {
                serialize_tagged("conversation.response.done", event, serializer)
            }
            Self::ResponseError(event) => {
                serialize_tagged("conversation.response.error", event, serializer)
            }
            Self::MessageOutputDelta(event) => {
                serialize_tagged("message.output.delta", event, serializer)
            }
            Self::ToolExecutionStarted(event) => {
                serialize_tagged("tool.execution.started", event, serializer)
            }
            Self::ToolExecutionDelta(event) => {
                serialize_tagged("tool.execution.delta", event, serializer)
            }
            Self::ToolExecutionDone(event) => {
                serialize_tagged("tool.execution.done", event, serializer)
            }
            Self::AgentHandoffStarted(event) => {
                serialize_tagged("agent.handoff.started", event, serializer)
            }
            Self::AgentHandoffDone(event) => {
                serialize_tagged("agent.handoff.done", event, serializer)
            }
            Self::FunctionCallDelta(event) => {
                serialize_tagged("function.call.delta", event, serializer)
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ConversationEventData {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = value.get("type").and_then(Value::as_str).unwrap_or("");
        Ok(match tag {
            "conversation.response.started" => match decode_variant::<ResponseStartedEvent>(&value)
            {
                Some(event) => Self::ResponseStarted(event),
                None => Self::Unknown(value),
            },
            "conversation.response.done" => match decode_variant::<ResponseDoneEvent>(&value) {
                Some(event) => Self::ResponseDone(event),
                None => Self::Unknown(value),
            },
            "conversation.response.error" => match decode_variant::<ResponseErrorEvent>(&value) {
                Some(event) => Self::ResponseError(event),
                None => Self::Unknown(value),
            },
            "message.output.delta" => match decode_variant::<MessageOutputEvent>(&value) {
                Some(event) => Self::MessageOutputDelta(event),
                None => Self::Unknown(value),
            },
            "tool.execution.started" => match decode_variant::<ToolExecutionStartedEvent>(&value) {
                Some(event) => Self::ToolExecutionStarted(event),
                None => Self::Unknown(value),
            },
            "tool.execution.delta" => match decode_variant::<ToolExecutionDeltaEvent>(&value) {
                Some(event) => Self::ToolExecutionDelta(event),
                None => Self::Unknown(value),
            },
            "tool.execution.done" => match decode_variant::<ToolExecutionDoneEvent>(&value) {
                Some(event) => Self::ToolExecutionDone(event),
                None => Self::Unknown(value),
            },
            "agent.handoff.started" => match decode_variant::<AgentHandoffStartedEvent>(&value) {
                Some(event) => Self::AgentHandoffStarted(event),
                None => Self::Unknown(value),
            },
            "agent.handoff.done" => match decode_variant::<AgentHandoffDoneEvent>(&value) {
                Some(event) => Self::AgentHandoffDone(event),
                None => Self::Unknown(value),
            },
            "function.call.delta" => match decode_variant::<FunctionCallEvent>(&value) {
                Some(event) => Self::FunctionCallDelta(event),
                None => Self::Unknown(value),
            },
            _ => Self::Unknown(value),
        })
    }
}

/// `"conversation.response.started"`: the conversation id of the run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseStartedEvent {
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"conversation.response.done"`: the run finished.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseDoneEvent {
    /// The token usage of the run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<ConversationUsageInfo>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"conversation.response.error"`: the run failed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseErrorEvent {
    /// The error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The error code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<i64>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"message.output.delta"`: a fragment of an output message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MessageOutputEvent {
    /// The id of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The content fragment: a plain string or a list of chunks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<MessageContent>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// The index of the content part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_index: Option<u32>,
    /// The model that produced the fragment.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The agent that produced the fragment.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The role, `"assistant"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"tool.execution.started"`: a built-in tool started running.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionStartedEvent {
    /// The execution id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The tool name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The arguments, as a JSON string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// The model that runs the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The agent that runs the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"tool.execution.delta"`: a fragment of the tool arguments.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionDeltaEvent {
    /// The execution id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The tool name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The arguments fragment, as a JSON string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"tool.execution.done"`: a built-in tool finished running.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionDoneEvent {
    /// The execution id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The tool name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// Extra information about the execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<Map<String, Value>>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"agent.handoff.started"`: a handoff to another agent started.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentHandoffStartedEvent {
    /// The handoff id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The id of the agent handing off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_agent_id: Option<String>,
    /// The name of the agent handing off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_agent_name: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"agent.handoff.done"`: a handoff to another agent finished.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentHandoffDoneEvent {
    /// The handoff id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The id of the agent handed off to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_agent_id: Option<String>,
    /// The name of the agent handed off to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_agent_name: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"function.call.delta"`: a fragment of a function call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionCallEvent {
    /// The id of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The function name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The id of the tool call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The arguments fragment, as a JSON string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// The creation time, RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The index of the output entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_index: Option<u32>,
    /// The model that made the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The agent that made the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The confirmation status of the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub confirmation_status: Nullable<String>,
    /// Every other field of the event (`type`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "event tests pin the tag dispatch and round-trip"
)]
mod tests {
    use serde_json::{Map, json};

    use super::{ConversationEvent, ConversationEventData};

    #[test]
    fn events_dispatch_on_type_and_round_trip() {
        let raw = json!({
            "event": "conversation.response.started",
            "data": {"type": "conversation.response.started", "conversation_id": "c1", "future": 1},
        });
        let event: ConversationEvent = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(
            event.event.as_deref(),
            Some("conversation.response.started")
        );
        let data = event.data.as_ref().unwrap();
        assert_eq!(data.tag(), "conversation.response.started");
        assert!(matches!(data, ConversationEventData::ResponseStarted(_)));
        assert_eq!(serde_json::to_value(&event).unwrap(), raw);
    }

    #[test]
    fn unknown_event_data_is_kept_verbatim() {
        let raw = json!({"event": "brand.new", "data": {"type": "brand.new", "x": true}});
        let event: ConversationEvent = serde_json::from_value(raw.clone()).unwrap();
        let data = event.data.as_ref().unwrap();
        assert!(matches!(data, ConversationEventData::Unknown(_)));
        assert_eq!(data.tag(), "brand.new");
        assert_eq!(serde_json::to_value(&event).unwrap(), raw);
    }

    #[test]
    fn serialized_event_data_carries_the_type_tag() {
        let event = ConversationEvent {
            event: Some("conversation.response.done".to_owned()),
            data: Some(ConversationEventData::ResponseDone(
                super::ResponseDoneEvent::default(),
            )),
            extra: Map::default(),
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["data"]["type"], json!("conversation.response.done"));
    }
}
