//! Voice-agent configuration wire models (`/v1/audio/agents*` `configuration`
//! and `/v1/audio/sessions*` update bodies): the timeout tree upstream types
//! as `AudioTurnConfig` / `AudioInactivityConfig` / `AudioSTTConfig` /
//! `AudioTurnDetectionConfig` and the session update twins
//! `AudioSessionSTTUpdate` / `AudioSessionTurnUpdate` (client-python
//! `client/models/audio*config.py`, `audiosession*update.py` @ `b53a00c8`),
//! plus the w10-6 tool-union wire models — the six tool shapes, the
//! response-side open union `AudioAgentConfigurationResponseConfigTool` and
//! the request-side closed union `AudioAgentConfigurationRequestTool`
//! (client-python `client/models/*tool*.py`,
//! `audioagentconfiguration*request/response*.py` @ `b53a00c8`, answer
//! `answer:w10-6-tool-union-placement` seq 94242).
//!
//! Additive typed view over the passthrough JSON fields
//! (`AudioAgentResponse::configuration`, `CreateSessionRequest::stt` / `turn`,
//! `UpdateSessionRequest::stt` / `turn` stay `Value`-typed so no downstream
//! crate breaks). Decoding is lenient: every upstream-optional field is
//! optional here, unmodelled keys are kept in `extra` and re-serialised
//! unchanged. Upstream-required fields (`AudioInactivityConfig::timeout_ms`,
//! `max_reminders`) stay required, like every construct-and-serialize model
//! of this workspace; response-side decode-on-demand accessors
//! (`AudioAgentResponse::stt_config` / `turn_config`) swallow decode errors
//! into `None`, the house lenient pattern.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Nullable;

/// Decodes one field of a passthrough `configuration` object as `T`;
/// returns `None` when the configuration is absent/null, is not a JSON
/// object, lacks the key, or the field fails to decode (house lenient
/// decode-on-demand, as `AudioAgentSessionSummary::amazon_connect_contact`).
pub(crate) fn decode_configuration_field<T: serde::de::DeserializeOwned>(
    configuration: &Nullable<Value>,
    key: &str,
) -> Option<T> {
    match configuration {
        Nullable::Value(value) => match value.as_object().and_then(|obj| obj.get(key)) {
            Some(field) => serde_json::from_value(field.clone()).ok(),
            None => None,
        },
        Nullable::Absent | Nullable::Null => None,
    }
}

/// `AudioTurnDetectionConfig` — the STT turn-detection thresholds. Every
/// field is `OptionalNullable` upstream, so each is [`Nullable`] here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioTurnDetectionConfig {
    /// Speech-start threshold.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start_threshold: Nullable<f64>,
    /// Eager end-of-turn threshold.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub eager_end_threshold: Nullable<f64>,
    /// End-of-turn threshold.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_threshold: Nullable<f64>,
    /// Minimum silence before end-of-turn, in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub min_silence_ms: Nullable<i64>,
    /// End-of-turn timeout, in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_timeout_ms: Nullable<i64>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioInactivityConfig` — the inactivity reminder tree of
/// [`AudioTurnConfig`]. `timeout_ms` and `max_reminders` are required
/// upstream and stay required here; `messages` is a plain upstream
/// `Optional`, so an absent key and a JSON `null` both decode as `None`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioInactivityConfig {
    /// Inactivity timeout, in milliseconds (required upstream).
    pub timeout_ms: i64,
    /// Maximum number of reminders (required upstream).
    pub max_reminders: i64,
    /// The reminder messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<String>>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioTurnConfig` — the turn pipeline config (`configuration.turn`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioTurnConfig {
    /// Whether the caller can interrupt the agent (plain upstream
    /// `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_interruptions: Option<bool>,
    /// The inactivity reminder tree.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub inactivity: Nullable<AudioInactivityConfig>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioSTTConfig` — the STT pipeline config (`configuration.stt`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSttConfig {
    /// The STT model id (plain upstream `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The transcription language.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// Context-bias phrases.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub context_bias: Nullable<Vec<String>>,
    /// Target streaming delay, in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub target_streaming_delay_ms: Nullable<i64>,
    /// The turn-detection thresholds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub turn_detection: Nullable<AudioTurnDetectionConfig>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioSessionSTTUpdate` — the STT half of the `PATCH
/// /v1/audio/sessions/{session_id}` update twins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSessionSttUpdate {
    /// The new turn-detection thresholds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub turn_detection: Nullable<AudioTurnDetectionConfig>,
    /// Every other field of the update.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioSessionTurnUpdate` — the turn half of the `PATCH
/// /v1/audio/sessions/{session_id}` update twins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSessionTurnUpdate {
    /// Whether the caller can interrupt the agent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub allow_interruptions: Nullable<bool>,
    /// Every other field of the update.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ==== w10-6 tool-union wire models (answer `answer:w10-6-tool-union-placement`,
// seq 94242): the six voice-agent tool wire shapes upstream exposes
// (`hanguptool.py`, `transfercalltool.py`, `voiceagentcustomconnector.py`,
// `voiceagentdocumentlibrarytool.py`, `voiceagentfunctiontool.py`,
// `voiceagentfunctiontoolrequest.py`, `voiceagentwebsearchtool.py` @ `b53a00c8`),
// the response-side open union `AudioAgentConfigurationResponseConfigTool`
// (`audioagentconfigurationresponseconfig.py`) and the request-side closed
// discriminated union `AudioAgentConfigurationRequestTool`
// (`audioagentconfigurationrequest.py`). Additive typed views: the
// passthrough `configuration.tools` / request `tools` fields stay
// `Value`-typed so no downstream crate breaks. Deep trees outside the
// approved slice (the `Destination` open union inside `TransferTarget`, the
// deprecated connector `authorization` union, the `Fallback` filler tree)
// stay passthrough JSON with their upstream field names pinned. ====

macro_rules! wire_default {
    ($name:ident, $value:literal) => {
        fn $name() -> String {
            $value.to_string()
        }
    };
}

wire_default!(default_type_function, "function");
wire_default!(default_type_web_search, "web_search");
wire_default!(default_type_document_library, "document_library");
wire_default!(default_type_connector, "connector");
wire_default!(default_type_static, "static");
wire_default!(default_type_generated, "generated");
wire_default!(default_type_hang_up, "hang_up");
wire_default!(default_type_transfer_call, "transfer_call");

/// Serialises a tagged-union variant with its canonical `type` tag winning
/// over whatever the inner model carried (house pattern, as
/// `mistral-voice-agents` `tools::serialize_tagged`).
fn serialize_tagged<T, S>(inner: &T, tag: &str, serializer: S) -> Result<S::Ok, S::Error>
where
    T: Serialize,
    S: serde::Serializer,
{
    let mut value = serde_json::to_value(inner).map_err(serde::ser::Error::custom)?;
    let Some(obj) = value.as_object_mut() else {
        return Err(serde::ser::Error::custom(
            "A tagged-union variant must serialise to a JSON object",
        ));
    };
    obj.insert("type".to_owned(), Value::String(tag.to_owned()));
    value.serialize(serializer)
}

/// Reads the string `type` tag of a tagged-union payload; a missing or
/// non-string tag is an error, like upstream's `parse_open_union`.
fn read_tag(value: &Value, union: &str) -> Result<String, String> {
    value
        .as_object()
        .and_then(|obj| obj.get("type"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{union}: expected a JSON object with a string \"type\" tag"))
}

/// `Function` — the function declaration of a function tool (upstream
/// `function.py` `FunctionTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Function {
    /// The function name.
    pub name: String,
    /// The JSON-schema parameters object.
    pub parameters: Map<String, Value>,
    /// The human description (plain upstream `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether strict validation is enabled (plain upstream `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    /// Every other field of the function.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `FunctionRequest` — the request-side function declaration twin
/// (upstream `functionrequest.py` `FunctionRequestTypedDict` @ `b53a00c8`;
/// same fields as [`Function`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionRequest {
    /// The function name.
    pub name: String,
    /// The JSON-schema parameters object.
    pub parameters: Map<String, Value>,
    /// The human description (plain upstream `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether strict validation is enabled (plain upstream `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    /// Every other field of the function.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `ToolConfiguration` — per-tool include/exclude configuration (upstream
/// `toolconfiguration.py` `ToolConfigurationTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolConfiguration {
    /// Tool names to exclude.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub exclude: Nullable<Vec<String>>,
    /// Tool names to include.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub include: Nullable<Vec<String>>,
    /// Tool names that require confirmation.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub requires_confirmation: Nullable<Vec<String>>,
    /// Every other field of the configuration.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `StaticToolFiller` — a fixed filler phrase (`type: "static"`, upstream
/// `statictoolfiller.py` `StaticToolFillerTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StaticToolFiller {
    /// The filler text (required upstream).
    pub text: String,
    /// The wire type, defaulting to `static`.
    #[serde(rename = "type", default = "default_type_static")]
    pub event_type: String,
    /// Every other field of the filler.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `GeneratedToolFiller` — a model-generated filler (`type: "generated"`,
/// upstream `generatedtoolfiller.py` `GeneratedToolFillerTypedDict` @
/// `b53a00c8`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GeneratedToolFiller {
    /// The wire type, defaulting to `generated`.
    #[serde(rename = "type", default = "default_type_generated")]
    pub event_type: String,
    /// Generation instructions.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The fallback filler, passthrough JSON (the upstream `Fallback` tree
    /// is outside the approved w10-6 slice; matches the port-side
    /// `mistral-voice-agents` `GeneratedToolFiller`).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub fallback: Nullable<Value>,
    /// Every other field of the filler.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The wire tool-call filler — the upstream per-tool open union over
/// `static` and `generated` plus an unrecognized-tag raw catch-all (every
/// upstream `*_FILLER_VARIANTS` set is exactly `{generated, static}` @
/// `b53a00c8`). A missing or non-string tag is an error, like upstream's
/// `parse_open_union`; an unrecognized tag decodes to [`ToolFiller::Unknown`]
/// with the raw payload preserved and re-serialised byte-identical.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolFiller {
    /// A fixed phrase.
    Static(StaticToolFiller),
    /// Model-generated.
    Generated(GeneratedToolFiller),
    /// Any other `type` tag; the raw payload is preserved (upstream keeps it
    /// in `Unknown*ToolFiller.raw`).
    Unknown(Value),
}

impl Serialize for ToolFiller {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Static(inner) => serialize_tagged(inner, "static", serializer),
            Self::Generated(inner) => serialize_tagged(inner, "generated", serializer),
            Self::Unknown(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ToolFiller {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = read_tag(&value, "ToolFiller").map_err(serde::de::Error::custom)?;
        match tag.as_str() {
            "static" => serde_json::from_value(value)
                .map(Self::Static)
                .map_err(serde::de::Error::custom),
            "generated" => serde_json::from_value(value)
                .map(Self::Generated)
                .map_err(serde::de::Error::custom),
            _ => Ok(Self::Unknown(value)),
        }
    }
}

/// `VoiceAgentFunctionTool` — the response-side function tool
/// (`type: "function"`, upstream `voiceagentfunctiontool.py`
/// `VoiceAgentFunctionToolTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceAgentFunctionTool {
    /// The function declaration (required upstream).
    pub function: Function,
    /// The wire type, defaulting to `function`.
    #[serde(rename = "type", default = "default_type_function")]
    pub event_type: String,
    /// The filler played while the call runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Maximum time in milliseconds the agent waits for the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timeout_ms: Nullable<i64>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `VoiceAgentFunctionToolRequest` — the request-side function tool twin
/// (upstream `voiceagentfunctiontoolrequest.py`
/// `VoiceAgentFunctionToolRequestTypedDict` @ `b53a00c8`; `function` is a
/// [`FunctionRequest`] and `timeout_ms` sits on this twin too).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceAgentFunctionToolRequest {
    /// The function declaration (required upstream).
    pub function: FunctionRequest,
    /// The wire type, defaulting to `function`.
    #[serde(rename = "type", default = "default_type_function")]
    pub event_type: String,
    /// The filler played while the call runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Maximum time in milliseconds the agent waits for the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timeout_ms: Nullable<i64>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `VoiceAgentWebSearchTool` — the web-search tool (`type: "web_search"`,
/// upstream `voiceagentwebsearchtool.py`
/// `VoiceAgentWebSearchToolTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceAgentWebSearchTool {
    /// The tool configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_configuration: Nullable<ToolConfiguration>,
    /// The wire type, defaulting to `web_search`.
    #[serde(rename = "type", default = "default_type_web_search")]
    pub event_type: String,
    /// The filler played while the search runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `VoiceAgentDocumentLibraryTool` — the document-library tool
/// (`type: "document_library"`, upstream `voiceagentdocumentlibrarytool.py`
/// `VoiceAgentDocumentLibraryToolTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceAgentDocumentLibraryTool {
    /// Ids of the libraries in which to search (required upstream).
    pub library_ids: Vec<String>,
    /// The tool configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_configuration: Nullable<ToolConfiguration>,
    /// The wire type, defaulting to `document_library`.
    #[serde(rename = "type", default = "default_type_document_library")]
    pub event_type: String,
    /// The filler played while the search runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `VoiceAgentCustomConnector` — the custom-connector tool
/// (`type: "connector"`, upstream `voiceagentcustomconnector.py`
/// `VoiceAgentCustomConnectorTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceAgentCustomConnector {
    /// The connector id (required upstream).
    pub connector_id: String,
    /// The wire type, defaulting to `connector`.
    #[serde(rename = "type", default = "default_type_connector")]
    pub event_type: String,
    /// The tool configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tool_configuration: Nullable<ToolConfiguration>,
    /// The filler played while the connector call runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Maximum time in milliseconds the agent waits for each tool call on
    /// this connector (upstream: defaults to 30000 when unset, between 5000
    /// and 60000).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timeout_ms: Nullable<i64>,
    /// Deprecated per-request connector credentials, passthrough JSON (the
    /// upstream `authorization` open union — `api-key` / `oauth2-token` plus
    /// an unknown raw catch-all — is outside the approved w10-6 slice).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub authorization: Nullable<Value>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `HangUpTool` — the hang-up tool (`type: "hang_up"`, upstream
/// `hanguptool.py` `HangUpToolTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HangUpTool {
    /// The wire type, defaulting to `hang_up`.
    #[serde(rename = "type", default = "default_type_hang_up")]
    pub event_type: String,
    /// The filler played while hanging up.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `TransferTarget` — one allowed hand-off of a transfer call (upstream
/// `transfertarget.py` `TransferTargetTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransferTarget {
    /// The target id (required upstream).
    pub id: String,
    /// The condition under which the transfer happens (required upstream).
    pub condition: String,
    /// The hand-off destination, passthrough JSON (required upstream; the
    /// typed wire `Destination` open union — `phone` / `sip` /
    /// `amazon_connect` plus an unknown raw catch-all — is a follow-up
    /// slice; the port-side open union lives in `mistral-voice-agents`).
    pub destination: Value,
    /// Every other field of the target.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `TransferCallTool` — the transfer-call tool (`type: "transfer_call"`,
/// upstream `transfercalltool.py` `TransferCallToolTypedDict` @ `b53a00c8`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransferCallTool {
    /// The allowed hand-off targets (required upstream).
    pub destinations: Vec<TransferTarget>,
    /// The wire type, defaulting to `transfer_call`.
    #[serde(rename = "type", default = "default_type_transfer_call")]
    pub event_type: String,
    /// The filler played while the transfer runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filler: Nullable<ToolFiller>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response-side tool union of `configuration.tools` — upstream
/// `AudioAgentConfigurationResponseConfigTool`
/// (`audioagentconfigurationresponseconfig.py` @ `b53a00c8`), an OPEN union
/// over the six tool tags plus an unrecognized-tag raw catch-all. A missing
/// or non-string tag is an error; an unrecognized tag decodes to
/// [`AudioAgentConfigurationResponseConfigTool::Unknown`] with the raw
/// payload preserved and re-serialised byte-identical; the canonical tag
/// wins on serialize.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAgentConfigurationResponseConfigTool {
    /// `type: "connector"`.
    Connector(VoiceAgentCustomConnector),
    /// `type: "document_library"`.
    DocumentLibrary(VoiceAgentDocumentLibraryTool),
    /// `type: "function"`.
    Function(VoiceAgentFunctionTool),
    /// `type: "hang_up"`.
    HangUp(HangUpTool),
    /// `type: "transfer_call"`.
    TransferCall(TransferCallTool),
    /// `type: "web_search"`.
    WebSearch(VoiceAgentWebSearchTool),
    /// Any other `type` tag; the raw payload is preserved (upstream keeps it
    /// in `UnknownAudioAgentConfigurationResponseConfigTool.raw`).
    Unknown(Value),
}

impl Serialize for AudioAgentConfigurationResponseConfigTool {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Connector(inner) => serialize_tagged(inner, "connector", serializer),
            Self::DocumentLibrary(inner) => serialize_tagged(inner, "document_library", serializer),
            Self::Function(inner) => serialize_tagged(inner, "function", serializer),
            Self::HangUp(inner) => serialize_tagged(inner, "hang_up", serializer),
            Self::TransferCall(inner) => serialize_tagged(inner, "transfer_call", serializer),
            Self::WebSearch(inner) => serialize_tagged(inner, "web_search", serializer),
            Self::Unknown(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for AudioAgentConfigurationResponseConfigTool {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = read_tag(&value, "AudioAgentConfigurationResponseConfigTool")
            .map_err(serde::de::Error::custom)?;
        match tag.as_str() {
            "connector" => serde_json::from_value(value)
                .map(Self::Connector)
                .map_err(serde::de::Error::custom),
            "document_library" => serde_json::from_value(value)
                .map(Self::DocumentLibrary)
                .map_err(serde::de::Error::custom),
            "function" => serde_json::from_value(value)
                .map(Self::Function)
                .map_err(serde::de::Error::custom),
            "hang_up" => serde_json::from_value(value)
                .map(Self::HangUp)
                .map_err(serde::de::Error::custom),
            "transfer_call" => serde_json::from_value(value)
                .map(Self::TransferCall)
                .map_err(serde::de::Error::custom),
            "web_search" => serde_json::from_value(value)
                .map(Self::WebSearch)
                .map_err(serde::de::Error::custom),
            _ => Ok(Self::Unknown(value)),
        }
    }
}

/// The request-side tool union of request `tools` — upstream
/// `AudioAgentConfigurationRequestTool` (`audioagentconfigurationrequest.py`
/// @ `b53a00c8`), a CLOSED discriminated union on `type` over the same six
/// tags (the function variant is the request twin
/// [`VoiceAgentFunctionToolRequest`]). An unrecognized, missing or
/// non-string tag is a decode error, like upstream's
/// `Field(discriminator="type")`.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAgentConfigurationRequestTool {
    /// `type: "connector"`.
    Connector(VoiceAgentCustomConnector),
    /// `type: "document_library"`.
    DocumentLibrary(VoiceAgentDocumentLibraryTool),
    /// `type: "function"` (request twin).
    Function(VoiceAgentFunctionToolRequest),
    /// `type: "hang_up"`.
    HangUp(HangUpTool),
    /// `type: "transfer_call"`.
    TransferCall(TransferCallTool),
    /// `type: "web_search"`.
    WebSearch(VoiceAgentWebSearchTool),
}

impl Serialize for AudioAgentConfigurationRequestTool {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Connector(inner) => serialize_tagged(inner, "connector", serializer),
            Self::DocumentLibrary(inner) => serialize_tagged(inner, "document_library", serializer),
            Self::Function(inner) => serialize_tagged(inner, "function", serializer),
            Self::HangUp(inner) => serialize_tagged(inner, "hang_up", serializer),
            Self::TransferCall(inner) => serialize_tagged(inner, "transfer_call", serializer),
            Self::WebSearch(inner) => serialize_tagged(inner, "web_search", serializer),
        }
    }
}

impl<'de> Deserialize<'de> for AudioAgentConfigurationRequestTool {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = read_tag(&value, "AudioAgentConfigurationRequestTool")
            .map_err(serde::de::Error::custom)?;
        match tag.as_str() {
            "connector" => serde_json::from_value(value)
                .map(Self::Connector)
                .map_err(serde::de::Error::custom),
            "document_library" => serde_json::from_value(value)
                .map(Self::DocumentLibrary)
                .map_err(serde::de::Error::custom),
            "function" => serde_json::from_value(value)
                .map(Self::Function)
                .map_err(serde::de::Error::custom),
            "hang_up" => serde_json::from_value(value)
                .map(Self::HangUp)
                .map_err(serde::de::Error::custom),
            "transfer_call" => serde_json::from_value(value)
                .map(Self::TransferCall)
                .map_err(serde::de::Error::custom),
            "web_search" => serde_json::from_value(value)
                .map(Self::WebSearch)
                .map_err(serde::de::Error::custom),
            _ => Err(serde::de::Error::custom(format!(
                "AudioAgentConfigurationRequestTool: unrecognized \"type\" tag {tag:?} (closed union)"
            ))),
        }
    }
}
