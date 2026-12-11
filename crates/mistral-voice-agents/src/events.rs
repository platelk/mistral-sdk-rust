//! Voice agent events — a port of `extra/voice_agents/events.py`: the
//! generated backend messages (`tool_call.started`, `tool_call.ended`,
//! `error`, `transcription.segment`, `agent.state.changed`) plus the
//! SDK-local lifecycle notifications (`connected`, `disconnected`,
//! `unhandled_tool`, `unknown`, raw `audio` bytes).
//!
//! Decoding is lenient like the rest of the SDK: `type`/`phase` default to
//! their wire constants and unmodelled keys are kept in `extra` and
//! re-serialised unchanged.

use mistral_api::Nullable;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

macro_rules! wire_default {
    ($name:ident, $value:literal) => {
        fn $name() -> String {
            $value.to_string()
        }
    };
}

wire_default!(default_type_tool_call_started, "tool_call.started");
wire_default!(default_phase_started, "started");
wire_default!(default_type_tool_call_ended, "tool_call.ended");
wire_default!(default_phase_ended, "ended");
wire_default!(default_type_transcription_segment, "transcription.segment");
wire_default!(default_type_agent_state_changed, "agent.state.changed");
wire_default!(default_type_error, "error");

/// The agent state (`mistralai.client.models.State`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// The agent is starting up.
    Initializing,
    /// Idle, waiting for the user.
    Idle,
    /// Listening to the user.
    Listening,
    /// Thinking.
    Thinking,
    /// Speaking.
    Speaking,
}

/// Why the session stopped (`DisconnectReason` in `events.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisconnectReason {
    /// The user interrupted.
    UserInterrupt,
    /// `connect()` failed.
    StartFailed,
    /// The local audio input failed.
    AudioInputError,
    /// The local audio output failed.
    AudioOutputError,
    /// A fatal error event was emitted.
    Error,
}

/// Why the media plane dropped (`TransportDisconnectReason`); closed and
/// ours so the media vendor's enum never becomes our contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportDisconnectReason {
    /// The client closed the connection.
    ClientClosed,
    /// The server closed the connection.
    ServerClosed,
    /// The room was closed, timed out or deleted.
    SessionEnded,
    /// The agent errored.
    AgentError,
    /// The connection timed out.
    Timeout,
    /// The network failed.
    NetworkFailure,
    /// Anything else.
    Unknown,
}

/// The speaker role of a transcript segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptRole {
    /// The user.
    User,
    /// The assistant.
    Assistant,
}

/// The outcome of a tool call (`VoiceAgentToolCallEndedEventStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    /// The tool ran successfully.
    Done,
    /// The tool failed.
    Error,
    /// The call was cancelled.
    Cancelled,
}

/// Who raised an [`ErrorEvent`] (`VoiceAgentErrorEventSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorSource {
    /// Speech-to-text.
    Stt,
    /// The LLM.
    Llm,
    /// Text-to-speech.
    Tts,
    /// The realtime model.
    RealtimeModel,
    /// Interruption detection.
    InterruptionDetection,
    /// The agent.
    Agent,
    /// The worker.
    Worker,
    /// The transport.
    Transport,
    /// The local audio interface.
    AudioInterface,
    /// The REST control plane.
    Rest,
}

/// `tool_call.started` — a tool call began.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallStartedEvent {
    /// The call id.
    pub id: String,
    /// The tool name.
    pub name: String,
    /// The event timestamp.
    pub ts: f64,
    /// The wire type, defaulting to `tool_call.started`.
    #[serde(rename = "type", default = "default_type_tool_call_started")]
    pub event_type: String,
    /// The phase, defaulting to `started`.
    #[serde(default = "default_phase_started")]
    pub phase: String,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `tool_call.ended` — a tool call finished. `result` is the exact text the
/// model received: the tool output, the error message when `status` is
/// `error`, or null when `cancelled`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallEndedEvent {
    /// The call id.
    pub id: String,
    /// The tool name.
    pub name: String,
    /// The event timestamp.
    pub ts: f64,
    /// The raw arguments the model sent.
    pub arguments: String,
    /// The outcome.
    pub status: ToolCallStatus,
    /// The wire type, defaulting to `tool_call.ended`.
    #[serde(rename = "type", default = "default_type_tool_call_ended")]
    pub event_type: String,
    /// The phase, defaulting to `ended`.
    #[serde(default = "default_phase_ended")]
    pub phase: String,
    /// The result text, when the call ended.
    #[serde(default)]
    pub result: Nullable<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `transcription.segment` — cumulative segment text; updates with the
/// same id replace earlier text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptEvent {
    /// The segment id.
    pub id: String,
    /// The speaker.
    pub role: TranscriptRole,
    /// The cumulative text.
    pub content: String,
    /// Whether the segment is final.
    #[serde(rename = "final")]
    pub is_final: bool,
    /// The event timestamp.
    pub ts: f64,
    /// The wire type, defaulting to `transcription.segment`.
    #[serde(rename = "type", default = "default_type_transcription_segment")]
    pub event_type: String,
    /// The segment start time, seconds.
    #[serde(default)]
    pub start_time: Nullable<f64>,
    /// The segment end time, seconds.
    #[serde(default)]
    pub end_time: Nullable<f64>,
    /// The segment language.
    #[serde(default)]
    pub language: Nullable<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `agent.state.changed` — the agent moved to a new state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateChangedEvent {
    /// The previous state.
    pub old_state: AgentState,
    /// The new state.
    pub state: AgentState,
    /// The event timestamp.
    pub ts: f64,
    /// The wire type, defaulting to `agent.state.changed`.
    #[serde(rename = "type", default = "default_type_agent_state_changed")]
    pub event_type: String,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `error` — the shared error envelope for worker and SDK failures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorEvent {
    /// Who raised the error.
    pub source: ErrorSource,
    /// The machine-readable code.
    pub code: String,
    /// The human-readable message.
    pub message: String,
    /// Whether the error is fatal (closes the session).
    pub fatal: bool,
    /// The wire type, defaulting to `error`.
    #[serde(rename = "type", default = "default_type_error")]
    pub event_type: String,
    /// Optional structured payload.
    #[serde(default)]
    pub payload: Nullable<Map<String, Value>>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// SDK-local `connected` notification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectedEvent {
    /// The session id.
    pub session_id: String,
}

/// SDK-local `disconnected` notification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisconnectedEvent {
    /// The session id.
    pub session_id: String,
    /// Why the session stopped, when known.
    #[serde(default)]
    pub reason: Option<DisconnectReason>,
}

/// SDK-local `unhandled_tool` notification: the agent called a function
/// with no local handler.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnhandledToolEvent {
    /// The tool name.
    pub name: String,
    /// The arguments the model sent (string or object).
    #[serde(default)]
    pub arguments: Option<Value>,
}

/// SDK-local `unknown`: a message the SDK does not recognise, kept
/// inspectable instead of dropped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnknownVoiceAgentEvent {
    /// The wire type, when present.
    #[serde(rename = "type", default)]
    pub event_type: Option<String>,
    /// The raw payload.
    pub content: Value,
    /// Why it could not be parsed.
    pub error: String,
}

/// One voice event: raw audio bytes or a typed payload.
#[derive(Clone, Debug, PartialEq)]
pub enum VoiceEvent {
    /// Raw PCM agent audio (i16 LE, [`crate::audio::SAMPLE_RATE`],
    /// [`crate::audio::CHANNELS`]).
    Audio(Vec<u8>),
    /// `connected`.
    Connected(ConnectedEvent),
    /// `disconnected`.
    Disconnected(DisconnectedEvent),
    /// `transcript`.
    Transcript(TranscriptEvent),
    /// `tool_call_started`.
    ToolCallStarted(ToolCallStartedEvent),
    /// `tool_call_ended`.
    ToolCallEnded(ToolCallEndedEvent),
    /// `unhandled_tool`.
    UnhandledTool(UnhandledToolEvent),
    /// `agent_state_changed`.
    AgentStateChanged(StateChangedEvent),
    /// `error`.
    Error(ErrorEvent),
    /// `unknown`.
    Unknown(UnknownVoiceAgentEvent),
}

impl VoiceEvent {
    /// The event name this payload is emitted under.
    #[must_use]
    pub fn name(&self) -> VoiceEventName {
        match self {
            Self::Audio(_) => VoiceEventName::Audio,
            Self::Connected(_) => VoiceEventName::Connected,
            Self::Disconnected(_) => VoiceEventName::Disconnected,
            Self::Transcript(_) => VoiceEventName::Transcript,
            Self::ToolCallStarted(_) => VoiceEventName::ToolCallStarted,
            Self::ToolCallEnded(_) => VoiceEventName::ToolCallEnded,
            Self::UnhandledTool(_) => VoiceEventName::UnhandledTool,
            Self::AgentStateChanged(_) => VoiceEventName::AgentStateChanged,
            Self::Error(_) => VoiceEventName::Error,
            Self::Unknown(_) => VoiceEventName::Unknown,
        }
    }
}

/// The name of a voice event (`VoiceEventName` in `events.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VoiceEventName {
    /// `connected`.
    Connected,
    /// `disconnected`.
    Disconnected,
    /// `transcript`.
    Transcript,
    /// `audio`.
    Audio,
    /// `tool_call_started`.
    ToolCallStarted,
    /// `tool_call_ended`.
    ToolCallEnded,
    /// `unhandled_tool`.
    UnhandledTool,
    /// `agent_state_changed`.
    AgentStateChanged,
    /// `error`.
    Error,
    /// `unknown`.
    Unknown,
}

impl VoiceEventName {
    /// The wire name of the event.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Transcript => "transcript",
            Self::Audio => "audio",
            Self::ToolCallStarted => "tool_call_started",
            Self::ToolCallEnded => "tool_call_ended",
            Self::UnhandledTool => "unhandled_tool",
            Self::AgentStateChanged => "agent_state_changed",
            Self::Error => "error",
            Self::Unknown => "unknown",
        }
    }
}

fn unknown_event(
    kind: Option<&str>,
    content: Value,
    error: impl Into<String>,
) -> (VoiceEventName, VoiceEvent) {
    (
        VoiceEventName::Unknown,
        VoiceEvent::Unknown(UnknownVoiceAgentEvent {
            event_type: kind.map(str::to_string),
            content,
            error: error.into(),
        }),
    )
}

/// Parses one backend message, preserving known wire models exactly;
/// unknown or invalid messages remain inspectable as
/// [`VoiceEventName::Unknown`]. Port of `parse_voice_agent_event`.
#[must_use]
pub fn parse_voice_agent_event(payload: &Value) -> (VoiceEventName, VoiceEvent) {
    let Some(obj) = payload.as_object() else {
        return unknown_event(None, payload.clone(), "expected JSON object");
    };
    let kind = obj.get("type").and_then(Value::as_str);
    let Some(kind) = kind else {
        return unknown_event(None, payload.clone(), "unknown event type");
    };
    let parsed =
        match kind {
            "tool_call.started" => serde_json::from_value::<ToolCallStartedEvent>(payload.clone())
                .map(|e| {
                    (
                        VoiceEventName::ToolCallStarted,
                        VoiceEvent::ToolCallStarted(e),
                    )
                }),
            "tool_call.ended" => serde_json::from_value::<ToolCallEndedEvent>(payload.clone())
                .map(|e| (VoiceEventName::ToolCallEnded, VoiceEvent::ToolCallEnded(e))),
            "transcription.segment" => serde_json::from_value::<TranscriptEvent>(payload.clone())
                .map(|e| (VoiceEventName::Transcript, VoiceEvent::Transcript(e))),
            "agent.state.changed" => serde_json::from_value::<StateChangedEvent>(payload.clone())
                .map(|e| {
                    (
                        VoiceEventName::AgentStateChanged,
                        VoiceEvent::AgentStateChanged(e),
                    )
                }),
            "error" => serde_json::from_value::<ErrorEvent>(payload.clone())
                .map(|e| (VoiceEventName::Error, VoiceEvent::Error(e))),
            _ => return unknown_event(Some(kind), payload.clone(), "unknown event type"),
        };
    match parsed {
        Ok(event) => event,
        Err(err) => unknown_event(Some(kind), payload.clone(), err.to_string()),
    }
}
