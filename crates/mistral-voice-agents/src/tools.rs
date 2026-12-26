//! Voice agent tools — a port of `extra/voice_agents/tools.py`: the flat
//! backend tool declarations (`web_search`, `document_library`, `connector`,
//! `function`, `transfer_call`, `hang_up`), the SDK convenience wrapper
//! [`VoiceAgentTool`] (declaration + filler + timeout), and the local
//! [`FunctionHandler`]s executed over RPC.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use mistral_api::Nullable;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::errors::VoiceAgentError;
use crate::events::{ErrorEvent, ErrorSource};

/// A boxed future, the repo's async-port convention.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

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
wire_default!(default_type_phone, "phone");
wire_default!(default_type_sip, "sip");
wire_default!(default_type_amazon_connect, "amazon_connect");
wire_default!(default_type_transfer_call, "transfer_call");

/// `Function` — the function declaration inside a [`FunctionTool`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Function {
    /// The function name the model calls.
    pub name: String,
    /// The arguments JSON Schema.
    pub parameters: Value,
    /// The description shown to the model.
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the model must strictly follow the schema.
    #[serde(default)]
    pub strict: Option<bool>,
    /// Every other field of the declaration.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `FunctionTool` — a function the agent can call (`type: "function"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionTool {
    /// The function declaration.
    pub function: Function,
    /// The wire type, defaulting to `function`.
    #[serde(rename = "type", default = "default_type_function")]
    pub event_type: String,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `ToolConfiguration` — include/exclude/requires_confirmation filters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolConfiguration {
    /// Tool names to exclude.
    #[serde(default)]
    pub exclude: Nullable<Vec<String>>,
    /// Tool names to include.
    #[serde(default)]
    pub include: Nullable<Vec<String>>,
    /// Tool names that require confirmation.
    #[serde(default)]
    pub requires_confirmation: Nullable<Vec<String>>,
    /// Every other field of the configuration.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `WebSearchTool` (`type: "web_search"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebSearchTool {
    /// The tool configuration.
    #[serde(default)]
    pub tool_configuration: Nullable<ToolConfiguration>,
    /// The wire type, defaulting to `web_search`.
    #[serde(rename = "type", default = "default_type_web_search")]
    pub event_type: String,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `DocumentLibraryTool` (`type: "document_library"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocumentLibraryTool {
    /// The library ids the tool searches.
    pub library_ids: Vec<String>,
    /// The tool configuration.
    #[serde(default)]
    pub tool_configuration: Nullable<ToolConfiguration>,
    /// The wire type, defaulting to `document_library`.
    #[serde(rename = "type", default = "default_type_document_library")]
    pub event_type: String,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `CustomConnectorAuthorization` — how a connector is authorised.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ConnectorAuthorization {
    /// `api-key` authorization.
    ApiKey {
        /// The API key value.
        value: String,
    },
    /// `oauth2-token` authorization.
    Oauth2Token {
        /// The OAuth2 token value.
        value: String,
    },
}

/// `CustomConnector` (`type: "connector"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomConnector {
    /// The connector id.
    pub connector_id: String,
    /// The wire type, defaulting to `connector`.
    #[serde(rename = "type", default = "default_type_connector")]
    pub event_type: String,
    /// The authorization.
    #[serde(default)]
    pub authorization: Nullable<ConnectorAuthorization>,
    /// The tool configuration.
    #[serde(default)]
    pub tool_configuration: Nullable<ToolConfiguration>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `StaticToolFiller` (`type: "static"`) — a fixed filler phrase.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticToolFiller {
    /// The filler text.
    pub text: String,
    /// The wire type, defaulting to `static`.
    #[serde(rename = "type", default = "default_type_static")]
    pub event_type: String,
    /// Every other field of the filler.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `GeneratedToolFiller` (`type: "generated"`) — the model generates the
/// filler.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GeneratedToolFiller {
    /// The wire type, defaulting to `generated`.
    #[serde(rename = "type", default = "default_type_generated")]
    pub event_type: String,
    /// Generation instructions.
    #[serde(default)]
    pub instructions: Nullable<String>,
    /// The fallback filler.
    #[serde(default)]
    pub fallback: Nullable<Value>,
    /// Every other field of the filler.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A tool-call filler — the upstream per-tool open union over `static` and
/// `generated` plus an unrecognized-tag fallback that preserves the raw
/// payload (every upstream `*ToolFiller` variant set is exactly
/// `{generated, static}` @ `b53a00c8`; w10-6, answer
/// `answer:w10-6-voice-agent-timeout-tree`).
#[derive(Clone, Debug, PartialEq)]
pub enum ToolFiller {
    /// A fixed phrase.
    Static(StaticToolFiller),
    /// Model-generated.
    Generated(GeneratedToolFiller),
    /// Any other `type` tag; the raw payload is preserved and re-serialised
    /// unchanged (house lenient round-trip; upstream keeps the payload in
    /// `Unknown*ToolFiller.raw`). A missing or non-string tag is an error,
    /// like upstream's `parse_open_union`.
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
        let tag = value
            .as_object()
            .and_then(|obj| obj.get("type"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(tag) = tag else {
            return Err(serde::de::Error::custom(
                "ToolFiller: expected a JSON object with a string \"type\" tag",
            ));
        };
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

/// `HangUpTool` (`type: "hang_up"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HangUpTool {
    /// The wire type, defaulting to `hang_up`.
    #[serde(rename = "type", default = "default_type_hang_up")]
    pub event_type: String,
    /// The filler played while hanging up.
    #[serde(default)]
    pub filler: Nullable<ToolFiller>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `PhoneDestination` (`type: "phone"`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneDestination {
    /// The phone number.
    pub number: String,
    /// The wire type, defaulting to `phone`.
    #[serde(rename = "type", default = "default_type_phone")]
    pub event_type: String,
    /// Every other field of the destination.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `SipDestination` (`type: "sip"`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SipDestination {
    /// The SIP URI.
    pub uri: String,
    /// The wire type, defaulting to `sip`.
    #[serde(rename = "type", default = "default_type_sip")]
    pub event_type: String,
    /// Every other field of the destination.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AmazonConnectDestination` (`type: "amazon_connect"`): hand the contact
/// back to Amazon Connect with FINISH(ESCALATE).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmazonConnectDestination {
    /// The wire type, defaulting to `amazon_connect`.
    #[serde(rename = "type", default = "default_type_amazon_connect")]
    pub event_type: String,
    /// Every other field of the destination.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A transfer destination — the upstream `Destination` open union (`phone`,
/// `sip`, `amazon_connect`, plus an unrecognized-tag fallback that preserves
/// the raw payload).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// A phone number.
    Phone(PhoneDestination),
    /// A SIP URI.
    Sip(SipDestination),
    /// Hand the contact back to Amazon Connect with FINISH(ESCALATE).
    AmazonConnect(AmazonConnectDestination),
    /// Any other `type` tag; the raw payload is preserved and re-serialised
    /// unchanged (house lenient round-trip; upstream keeps the payload in
    /// `UnknownDestination.raw`). A missing or non-string tag is an error,
    /// like upstream's `parse_open_union`.
    Unknown(Value),
}

impl Serialize for Destination {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Phone(inner) => serialize_tagged(inner, "phone", serializer),
            Self::Sip(inner) => serialize_tagged(inner, "sip", serializer),
            Self::AmazonConnect(inner) => serialize_tagged(inner, "amazon_connect", serializer),
            Self::Unknown(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Destination {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let tag = value
            .as_object()
            .and_then(|obj| obj.get("type"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(tag) = tag else {
            return Err(serde::de::Error::custom(
                "Destination: expected a JSON object with a string \"type\" tag",
            ));
        };
        match tag.as_str() {
            "phone" => serde_json::from_value(value)
                .map(Self::Phone)
                .map_err(serde::de::Error::custom),
            "sip" => serde_json::from_value(value)
                .map(Self::Sip)
                .map_err(serde::de::Error::custom),
            "amazon_connect" => serde_json::from_value(value)
                .map(Self::AmazonConnect)
                .map_err(serde::de::Error::custom),
            _ => Ok(Self::Unknown(value)),
        }
    }
}

/// Serialises one tagged-union variant: the inner struct's fields plus the
/// canonical `type` tag, which wins over a hand-set discriminator field.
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

/// `TransferTarget` — one destination of a transfer with its condition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransferTarget {
    /// The target id.
    pub id: String,
    /// The condition under which the transfer happens.
    pub condition: String,
    /// The destination.
    pub destination: Destination,
    /// Every other field of the target.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `TransferCallTool` (`type: "transfer_call"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransferCallTool {
    /// The possible destinations.
    pub destinations: Vec<TransferTarget>,
    /// The wire type, defaulting to `transfer_call`.
    #[serde(rename = "type", default = "default_type_transfer_call")]
    pub event_type: String,
    /// The filler played while transferring.
    #[serde(default)]
    pub filler: Nullable<ToolFiller>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A flat backend tool declaration. The backend accepts only these flat
/// variants; [`VoiceAgentTool`] is the SDK convenience wrapper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToolDeclaration {
    /// `web_search`.
    WebSearch(WebSearchTool),
    /// `document_library`.
    DocumentLibrary(DocumentLibraryTool),
    /// `connector`.
    Connector(CustomConnector),
    /// `function`.
    Function(FunctionTool),
    /// `transfer_call`.
    TransferCall(TransferCallTool),
    /// `hang_up`.
    HangUp(HangUpTool),
}

impl ToolDeclaration {
    /// The wire `type` tag of the declaration.
    #[must_use]
    pub fn type_tag(&self) -> &'static str {
        match self {
            Self::WebSearch(_) => "web_search",
            Self::DocumentLibrary(_) => "document_library",
            Self::Connector(_) => "connector",
            Self::Function(_) => "function",
            Self::TransferCall(_) => "transfer_call",
            Self::HangUp(_) => "hang_up",
        }
    }

    /// Serialises the declaration to its wire JSON (with the `type` tag).
    pub fn to_value(&self) -> Result<Value, VoiceAgentError> {
        let err = |e: serde_json::Error| VoiceAgentError::configuration(e.to_string());
        let mut value = match self {
            Self::WebSearch(t) => serde_json::to_value(t).map_err(err)?,
            Self::DocumentLibrary(t) => serde_json::to_value(t).map_err(err)?,
            Self::Connector(t) => serde_json::to_value(t).map_err(err)?,
            Self::Function(t) => serde_json::to_value(t).map_err(err)?,
            Self::TransferCall(t) => serde_json::to_value(t).map_err(err)?,
            Self::HangUp(t) => serde_json::to_value(t).map_err(err)?,
        };
        if let Some(obj) = value.as_object_mut() {
            obj.insert("type".to_string(), self.type_tag().into());
        }
        Ok(value)
    }

    /// Parses a wire declaration, rejecting unsupported `type` tags.
    pub fn from_value(value: &Value) -> Result<Self, VoiceAgentError> {
        let Some(obj) = value.as_object() else {
            return Err(VoiceAgentError::configuration(
                "tool declaration must be a JSON object",
            ));
        };
        let tag = obj.get("type").and_then(Value::as_str).unwrap_or("");
        let parse = |tag: &str| -> Result<Value, VoiceAgentError> {
            let mut v = value.clone();
            if let Some(o) = v.as_object_mut() {
                o.insert("type".to_string(), tag.into());
            }
            Ok(v)
        };
        match tag {
            "web_search" => Ok(Self::WebSearch(
                serde_json::from_value(parse(tag)?)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            )),
            "document_library" => Ok(Self::DocumentLibrary(
                serde_json::from_value(parse(tag)?)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            )),
            "connector" => Ok(Self::Connector(
                serde_json::from_value(parse(tag)?)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            )),
            "function" => Ok(Self::Function(
                serde_json::from_value(parse(tag)?)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            )),
            "transfer_call" => Ok(Self::TransferCall(
                serde_json::from_value(parse(tag)?)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            )),
            "hang_up" => Ok(Self::HangUp(
                serde_json::from_value(parse(tag)?)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            )),
            other => Err(VoiceAgentError::configuration(format!(
                "Unsupported voice tool type: {other:?}"
            ))),
        }
    }
}

/// `VoiceAgentTool` — the SDK convenience composition. The backend accepts
/// only flat declarations, so this serialises as the declaration plus
/// `filler` / `timeout_ms`.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceAgentTool {
    /// The wrapped declaration.
    pub tool: ToolDeclaration,
    /// The filler played while the tool runs.
    pub filler: Option<StaticToolFiller>,
    /// The call timeout in milliseconds (function tools only, 1..=u32::MAX).
    pub timeout_ms: Option<u32>,
}

impl VoiceAgentTool {
    /// Wraps a bare declaration.
    #[must_use]
    pub fn new(tool: ToolDeclaration) -> Self {
        Self {
            tool,
            filler: None,
            timeout_ms: None,
        }
    }

    /// Sets the filler.
    #[must_use]
    pub fn with_filler(mut self, filler: StaticToolFiller) -> Self {
        self.filler = Some(filler);
        self
    }

    /// Sets the timeout (function tools only).
    #[must_use]
    pub fn with_timeout_ms(mut self, timeout_ms: u32) -> Self {
        self.timeout_ms = Some(timeout_ms);
        self
    }

    /// Serialises as the flat wire declaration plus `filler`/`timeout_ms`.
    pub fn to_wire(&self) -> Result<Value, VoiceAgentError> {
        if self.timeout_ms.is_some() && !matches!(self.tool, ToolDeclaration::Function(_)) {
            return Err(VoiceAgentError::configuration(
                "timeout_ms is only supported for function tools",
            ));
        }
        if let Some(t) = self.timeout_ms {
            if t == 0 {
                return Err(VoiceAgentError::configuration("timeout_ms must be >= 1"));
            }
        }
        let mut payload = self.tool.to_value()?;
        if let Some(filler) = &self.filler {
            let obj = payload
                .as_object_mut()
                .ok_or_else(|| VoiceAgentError::configuration("tool wire is not an object"))?;
            obj.insert(
                "filler".to_string(),
                serde_json::to_value(filler)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            );
        }
        if let Some(t) = self.timeout_ms {
            payload
                .as_object_mut()
                .ok_or_else(|| VoiceAgentError::configuration("tool wire is not an object"))?
                .insert("timeout_ms".to_string(), t.into());
        }
        Ok(payload)
    }

    /// Normalises a bare declaration or a `{tool, filler, timeout_ms}` wrapper.
    pub fn from_value(value: &Value) -> Result<Self, VoiceAgentError> {
        let Some(obj) = value.as_object() else {
            return Err(VoiceAgentError::configuration(
                "voice tool must be a JSON object",
            ));
        };
        if obj.contains_key("tool") {
            let tool = ToolDeclaration::from_value(
                obj.get("tool")
                    .ok_or_else(|| VoiceAgentError::configuration("missing tool"))?,
            )?;
            let filler = match obj.get("filler") {
                Some(Value::Null) | None => None,
                Some(v) => Some(
                    serde_json::from_value(v.clone())
                        .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
                ),
            };
            let timeout_ms = match obj.get("timeout_ms") {
                Some(Value::Null) | None => None,
                Some(v) => Some(v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(
                    || VoiceAgentError::configuration("timeout_ms must be an integer"),
                )?),
            };
            Ok(Self {
                tool,
                filler,
                timeout_ms,
            })
        } else {
            Ok(Self::new(ToolDeclaration::from_value(value)?))
        }
    }
}

/// `VoiceAgentFunctionTool` — the effective function declaration the backend
/// returns in the session response (`function_tools`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceAgentFunctionTool {
    /// The function declaration.
    pub function: Function,
    /// The wire type, defaulting to `function`.
    #[serde(rename = "type", default = "default_type_function")]
    pub event_type: String,
    /// The filler.
    #[serde(default)]
    pub filler: Nullable<ToolFiller>,
    /// The timeout in milliseconds.
    #[serde(default)]
    pub timeout_ms: Nullable<u32>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A local function the voice agent can call over RPC. Carries both the
/// declaration sent to the backend (`to_wire`) and the local handler invoked
/// when the agent calls it (`invoke`), so the tool name the model calls and
/// the handler that runs can never drift apart. Build these with
/// [`function_tool`].
pub trait FunctionHandler: Send + Sync {
    /// The function name the model calls.
    fn name(&self) -> &str;
    /// The description shown to the model.
    fn description(&self) -> Option<&str>;
    /// The arguments JSON Schema sent to the backend.
    fn parameters(&self) -> &Value;
    /// The filler played while the tool runs.
    fn filler(&self) -> Option<&StaticToolFiller> {
        None
    }
    /// The call timeout in milliseconds (default 15000).
    fn timeout_ms(&self) -> u32 {
        15_000
    }
    /// The argument names the handler accepts, when statically known; `None`
    /// means the check is skipped (e.g. the handler takes arbitrary kwargs).
    fn accepted_arguments(&self) -> Option<Vec<String>> {
        None
    }
    /// Validates JSON arguments, runs the handler and returns a string for
    /// the model.
    fn invoke(&self, raw_arguments: Option<&str>)
    -> BoxFuture<'_, Result<String, VoiceAgentError>>;

    /// The wire declaration of this handler.
    fn to_wire(&self) -> Result<Value, VoiceAgentError> {
        let tool = VoiceAgentTool {
            tool: ToolDeclaration::Function(FunctionTool {
                function: Function {
                    name: self.name().to_string(),
                    parameters: self.parameters().clone(),
                    description: self.description().map(str::to_string),
                    strict: None,
                    extra: Map::new(),
                },
                event_type: "function".to_string(),
                extra: Map::new(),
            }),
            filler: self.filler().cloned(),
            timeout_ms: Some(self.timeout_ms()),
        };
        tool.to_wire()
    }

    /// Compares the declared argument names against the accepted ones once at
    /// startup; this is not JSON Schema validation.
    fn signature_mismatch(&self, parameters: &Value) -> Option<String> {
        let accepted = self.accepted_arguments()?;
        let accepted: std::collections::HashSet<&str> =
            accepted.iter().map(String::as_str).collect();
        let properties = parameters.get("properties").and_then(Value::as_object);
        if let Some(props) = properties {
            let declared: std::collections::HashSet<&str> =
                props.keys().map(String::as_str).collect();
            let dropped: Vec<&str> = declared.difference(&accepted).copied().collect();
            let mut problems = Vec::new();
            if !dropped.is_empty() {
                let mut dropped = dropped;
                dropped.sort_unstable();
                problems.push(format!("does not accept {}", dropped.join(", ")));
            }
            return if problems.is_empty() {
                None
            } else {
                Some(problems.join("; "))
            };
        }
        None
    }
}

type HandlerFn = Arc<dyn Fn(Value) -> BoxFuture<'static, Result<Value, String>> + Send + Sync>;

/// A [`FunctionHandler`] built from a closure by [`function_tool`].
pub struct FunctionHandlerFn {
    name: String,
    description: Option<String>,
    parameters: Value,
    filler: Option<StaticToolFiller>,
    timeout_ms: u32,
    f: HandlerFn,
}

impl FunctionHandlerFn {
    /// Builds a handler from its parts.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        description: Option<String>,
        parameters: Value,
        filler: Option<StaticToolFiller>,
        timeout_ms: u32,
        f: HandlerFn,
    ) -> Self {
        Self {
            name: name.into(),
            description,
            parameters,
            filler,
            timeout_ms,
            f,
        }
    }
}

impl FunctionHandler for FunctionHandlerFn {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    fn parameters(&self) -> &Value {
        &self.parameters
    }

    fn filler(&self) -> Option<&StaticToolFiller> {
        self.filler.as_ref()
    }

    fn timeout_ms(&self) -> u32 {
        self.timeout_ms
    }

    fn accepted_arguments(&self) -> Option<Vec<String>> {
        self.parameters
            .get("properties")
            .and_then(Value::as_object)
            .map(|props| props.keys().cloned().collect())
    }

    fn invoke(
        &self,
        raw_arguments: Option<&str>,
    ) -> BoxFuture<'_, Result<String, VoiceAgentError>> {
        let f = self.f.clone();
        let raw = raw_arguments.map(str::to_string);
        Box::pin(async move {
            let args = match &raw {
                Some(raw) if !raw.is_empty() => {
                    serde_json::from_str::<Value>(raw).map_err(|e| {
                        VoiceAgentError::configuration(format!("invalid JSON arguments: {e}"))
                    })?
                }
                _ => Value::Object(Map::new()),
            };
            let result = f(args).await.map_err(VoiceAgentError::configuration)?;
            Ok(match result {
                Value::Null => String::new(),
                Value::String(s) => s,
                other => serde_json::to_string(&other)
                    .map_err(|e| VoiceAgentError::configuration(e.to_string()))?,
            })
        })
    }
}

/// Turns a closure into a locally executed function tool. The parameter JSON
/// Schema is supplied explicitly (Rust has no type-hint reflection like
/// Python's decorator); calls always await the handler result.
///
/// ```
/// use mistral_voice_agents::{function_tool, FunctionHandler};
/// use serde_json::json;
///
/// let handler = function_tool(
///     "get_weather",
///     Some("Return the current weather for a city.".to_string()),
///     json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}),
///     |args| async move {
///         let city = args.get("city").and_then(|v| v.as_str()).unwrap_or("").to_string();
///         Ok::<_, String>(serde_json::json!({"temp_c": 21, "city": city}))
///     },
/// );
/// assert_eq!(handler.name(), "get_weather");
/// ```
pub fn function_tool<F, Fut>(
    name: impl Into<String>,
    description: Option<String>,
    parameters: Value,
    f: F,
) -> FunctionHandlerFn
where
    F: Fn(Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value, String>> + Send + 'static,
{
    FunctionHandlerFn::new(
        name,
        description,
        parameters,
        None,
        15_000,
        Arc::new(move |args| Box::pin(f(args))),
    )
}

/// Checks the local handlers against the session's effective function
/// declarations. Handler/declaration argument mismatches raise
/// [`VoiceAgentError::Configuration`]; unpaired handlers or declarations are
/// returned as a recoverable `function_handler_configuration_error` event
/// (the session works, but calls to an unhandled function fail). Port of
/// `check_function_handlers`.
pub fn check_function_handlers(
    definitions: &[VoiceAgentFunctionTool],
    handlers: &[Arc<dyn FunctionHandler>],
) -> Result<Option<ErrorEvent>, VoiceAgentError> {
    let by_name: HashMap<&str, &Function> = definitions
        .iter()
        .map(|d| (d.function.name.as_str(), &d.function))
        .collect();
    let mut mismatches = Vec::new();
    let mut problems = Vec::new();
    for handler in handlers {
        let Some(definition) = by_name.get(handler.name()) else {
            problems.push(format!(
                "Handler `{}` has no function declaration",
                handler.name()
            ));
            continue;
        };
        if let Some(mismatch) = handler.signature_mismatch(&definition.parameters) {
            mismatches.push(format!("Handler `{}` {mismatch}", handler.name()));
        }
    }
    if !mismatches.is_empty() {
        return Err(VoiceAgentError::configuration(format!(
            "Invalid function handlers: {}",
            mismatches.join("; ")
        )));
    }
    let handler_names: std::collections::HashSet<&str> =
        handlers.iter().map(|h| h.name()).collect();
    for name in by_name.keys() {
        if !handler_names.contains(name) {
            problems.push(format!("Function `{name}` has no local handler"));
        }
    }
    problems.sort();
    if problems.is_empty() {
        return Ok(None);
    }
    Ok(Some(ErrorEvent {
        source: ErrorSource::Transport,
        code: "function_handler_configuration_error".to_string(),
        message: format!("Invalid function handlers: {}", problems.join("; ")),
        fatal: false,
        event_type: "error".to_string(),
        payload: Nullable::Absent,
        extra: Map::new(),
    }))
}
