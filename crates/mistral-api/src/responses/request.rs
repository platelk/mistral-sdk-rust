//! Request-side types of the Responses API: [`CreateResponseRequest`],
//! [`CountInputTokensRequest`], the input items, content parts, tools and
//! wire enums they are built from.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::{decode_variant, serialize_tagged};
use crate::Nullable;

// ---------------------------------------------------------------------------
// Wire enums
// ---------------------------------------------------------------------------

wire_enum! {
    /// The truncation strategy of a response.
    Truncation {
        /// `"auto"`.
        Auto => "auto",
        /// `"disabled"`.
        Disabled => "disabled",
    }
}

wire_enum! {
    /// The reasoning effort.
    ReasoningEffort {
        /// `"none"`.
        None => "none",
        /// `"minimal"`.
        Minimal => "minimal",
        /// `"low"`.
        Low => "low",
        /// `"medium"`.
        Medium => "medium",
        /// `"high"`.
        High => "high",
        /// `"xhigh"`.
        XHigh => "xhigh",
        /// `"max"`.
        Max => "max",
    }
}

wire_enum! {
    /// The output verbosity.
    Verbosity {
        /// `"low"`.
        Low => "low",
        /// `"medium"`.
        Medium => "medium",
        /// `"high"`.
        High => "high",
    }
}

wire_enum! {
    /// The role of an easy input message.
    EasyRole {
        /// `"user"`.
        User => "user",
        /// `"assistant"`.
        Assistant => "assistant",
        /// `"system"`.
        System => "system",
        /// `"developer"`.
        Developer => "developer",
    }
}

wire_enum! {
    /// The role of a full input message.
    MessageRole {
        /// `"user"`.
        User => "user",
        /// `"system"`.
        System => "system",
        /// `"developer"`.
        Developer => "developer",
    }
}

wire_enum! {
    /// The phase of a message.
    Phase {
        /// `"commentary"`.
        Commentary => "commentary",
        /// `"final_answer"`.
        FinalAnswer => "final_answer",
    }
}

wire_enum! {
    /// The status of a message, reasoning item, function call or function
    /// call output.
    ItemStatus {
        /// `"in_progress"`.
        InProgress => "in_progress",
        /// `"completed"`.
        Completed => "completed",
        /// `"incomplete"`.
        Incomplete => "incomplete",
    }
}

wire_enum! {
    /// The detail level of an input image.
    ImageDetail {
        /// `"low"`.
        Low => "low",
        /// `"high"`.
        High => "high",
        /// `"auto"`.
        Auto => "auto",
        /// `"original"`.
        Original => "original",
    }
}

wire_enum! {
    /// The detail level of an input file.
    FileDetail {
        /// `"auto"`.
        Auto => "auto",
        /// `"low"`.
        Low => "low",
        /// `"high"`.
        High => "high",
    }
}

wire_enum! {
    /// The TTL of a prompt-cache breakpoint.
    CacheTtl {
        /// `"30m"`.
        M30 => "30m",
        /// `"12h"`.
        H12 => "12h",
    }
}

wire_enum! {
    /// Who may call a tool.
    AllowedCaller {
        /// `"direct"`.
        Direct => "direct",
        /// `"programmatic"`.
        Programmatic => "programmatic",
    }
}

wire_enum! {
    /// The syntax of a custom-tool grammar.
    Syntax {
        /// `"lark"`.
        Lark => "lark",
        /// `"regex"`.
        Regex => "regex",
    }
}

wire_enum! {
    /// The mode of a [`ToolChoice`]: `"none"`, `"auto"` or `"required"`.
    ToolChoiceMode {
        /// `"none"`.
        None => "none",
        /// `"auto"`.
        Auto => "auto",
        /// `"required"`.
        Required => "required",
    }
}

// ---------------------------------------------------------------------------
// Request bodies
// ---------------------------------------------------------------------------

/// The `input` of a Responses request: one prompt string or the full list
/// of input items.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ResponseInput {
    /// One prompt string.
    Text(String),
    /// The full input history: messages, prior output items and function
    /// results.
    Items(Vec<InputItem>),
}

impl ResponseInput {
    /// Builds a one-string input.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    /// Builds a list-of-items input.
    #[must_use]
    pub fn items(items: Vec<InputItem>) -> Self {
        Self::Items(items)
    }
}

/// The body of `POST /v1/responses`. `None`/`Absent` fields are omitted from
/// the wire body; `extra` is flattened last. `stream` is not a field:
/// [`Responses::stream`](super::Responses::stream) injects it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateResponseRequest {
    /// The model id, e.g. `mistral-large-latest`.
    pub model: String,
    /// The input: one prompt string or the list of input items.
    pub input: ResponseInput,
    /// System-level instructions prepended to the input.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// Whether the model may call several tools in one turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// The id of the previous response, for multi-turn stateless chains.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous_response_id: Nullable<Value>,
    /// The truncation strategy; only `"disabled"` is currently supported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncation: Option<Truncation>,
    /// The tools the model may call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ResponseTool>>,
    /// Which tool the model must call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// The reasoning configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reasoning: Nullable<ReasoningConfig>,
    /// The conversation to continue, when the API stores one.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub conversation: Nullable<Value>,
    /// A prompt template to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt: Nullable<Value>,
    /// The output text configuration (format, verbosity).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub text: Nullable<TextConfig>,
    /// Whether the response runs in the background; only `false` is
    /// currently supported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// Whether the response is stored; only `false` is currently supported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<bool>,
    /// The maximum number of output tokens.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_output_tokens: Nullable<u32>,
    /// The sampling temperature; a non-finite value is
    /// `Error::InvalidConfig { field: "temperature" }` before any request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub temperature: Nullable<f64>,
    /// The nucleus sampling parameter; a non-finite value is
    /// `Error::InvalidConfig { field: "top_p" }` before any request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_p: Nullable<f64>,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<BTreeMap<String, String>>,
    /// The prompt cache key.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_key: Nullable<String>,
    /// The maximum number of tool calls.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_tool_calls: Nullable<u32>,
    /// The moderation configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub moderation: Nullable<Value>,
    /// The number of top logprobs; only `0` is currently supported.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_logprobs: Nullable<i64>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request (or `stream`) is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateResponseRequest {
    /// Builds a request for `model` and `input` with every optional field
    /// absent.
    #[must_use]
    pub fn new(model: impl Into<String>, input: ResponseInput) -> Self {
        Self {
            model: model.into(),
            input,
            instructions: Nullable::Absent,
            parallel_tool_calls: None,
            previous_response_id: Nullable::Absent,
            truncation: None,
            tools: None,
            tool_choice: None,
            reasoning: Nullable::Absent,
            conversation: Nullable::Absent,
            prompt: Nullable::Absent,
            text: Nullable::Absent,
            background: None,
            store: None,
            max_output_tokens: Nullable::Absent,
            temperature: Nullable::Absent,
            top_p: Nullable::Absent,
            metadata: Nullable::Absent,
            prompt_cache_key: Nullable::Absent,
            max_tool_calls: Nullable::Absent,
            moderation: Nullable::Absent,
            top_logprobs: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `POST /v1/responses/input_tokens`: the same input-side fields
/// as [`CreateResponseRequest`], without the generation parameters.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CountInputTokensRequest {
    /// The model id.
    pub model: String,
    /// The input whose tokens are counted.
    pub input: ResponseInput,
    /// System-level instructions prepended to the input.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// Whether the model may call several tools in one turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// The id of the previous response.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous_response_id: Nullable<Value>,
    /// The truncation strategy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncation: Option<Truncation>,
    /// The tools the model may call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ResponseTool>>,
    /// Which tool the model must call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// The reasoning configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reasoning: Nullable<ReasoningConfig>,
    /// The conversation to continue.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub conversation: Nullable<Value>,
    /// A prompt template to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt: Nullable<Value>,
    /// The output text configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub text: Nullable<TextConfig>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CountInputTokensRequest {
    /// Builds a request for `model` and `input` with every optional field
    /// absent.
    #[must_use]
    pub fn new(model: impl Into<String>, input: ResponseInput) -> Self {
        Self {
            model: model.into(),
            input,
            instructions: Nullable::Absent,
            parallel_tool_calls: None,
            previous_response_id: Nullable::Absent,
            truncation: None,
            tools: None,
            tool_choice: None,
            reasoning: Nullable::Absent,
            conversation: Nullable::Absent,
            prompt: Nullable::Absent,
            text: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Input items
// ---------------------------------------------------------------------------

/// One input item of a Responses request, tagged by `type`. The three
/// message shapes share the `"message"` tag, so decoding tries the most
/// specific shape first: an `id` means an output message, an array `content`
/// an input message, anything else an easy input message.
#[derive(Clone, Debug, PartialEq)]
pub enum InputItem {
    /// An easy input message: `"message"` with a string or part-list
    /// content.
    EasyMessage(EasyInputMessage),
    /// A full input message: `"message"` with a part-list content.
    Message(InputMessage),
    /// A prior output message: `"message"` with an `id`.
    OutputMessage(OutputMessage),
    /// A reasoning item: `"reasoning"`.
    Reasoning(ReasoningItem),
    /// A function call result: `"function_call_output"`.
    FunctionCallOutput(FunctionCallOutput),
    /// A function call: `"function_call"`.
    FunctionToolCall(FunctionToolCall),
    /// Any other item, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl InputItem {
    /// The wire `type` tag of this item.
    #[must_use]
    pub fn tag(&self) -> &str {
        match self {
            Self::EasyMessage(_) | Self::Message(_) | Self::OutputMessage(_) => "message",
            Self::Reasoning(_) => "reasoning",
            Self::FunctionCallOutput(_) => "function_call_output",
            Self::FunctionToolCall(_) => "function_call",
            Self::Unknown(value) => value.get("type").and_then(Value::as_str).unwrap_or(""),
        }
    }
}

impl Serialize for InputItem {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::EasyMessage(item) => serialize_tagged("message", item, serializer),
            Self::Message(item) => serialize_tagged("message", item, serializer),
            Self::OutputMessage(item) => serialize_tagged("message", item, serializer),
            Self::Reasoning(item) => serialize_tagged("reasoning", item, serializer),
            Self::FunctionCallOutput(item) => {
                serialize_tagged("function_call_output", item, serializer)
            }
            Self::FunctionToolCall(item) => serialize_tagged("function_call", item, serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for InputItem {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let unknown = || Self::Unknown(value.clone());
        Ok(
            match value.get("type").and_then(Value::as_str).unwrap_or("") {
                "message" => {
                    if value.get("id").is_some() {
                        decode_variant::<OutputMessage>(&value)
                            .map_or_else(unknown, Self::OutputMessage)
                    } else if value.get("content").and_then(Value::as_array).is_some() {
                        decode_variant::<InputMessage>(&value).map_or_else(unknown, Self::Message)
                    } else {
                        decode_variant::<EasyInputMessage>(&value)
                            .map_or_else(unknown, Self::EasyMessage)
                    }
                }
                "reasoning" => {
                    decode_variant::<ReasoningItem>(&value).map_or_else(unknown, Self::Reasoning)
                }
                "function_call_output" => decode_variant::<FunctionCallOutput>(&value)
                    .map_or_else(unknown, Self::FunctionCallOutput),
                "function_call" => decode_variant::<FunctionToolCall>(&value)
                    .map_or_else(unknown, Self::FunctionToolCall),
                _ => unknown(),
            },
        )
    }
}

/// The content of an easy input message or a function call output: one
/// string or a list of parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EasyMessageContent {
    /// One plain string.
    Text(String),
    /// A list of content parts.
    Parts(Vec<InputContent>),
}

/// An easy input message (`type: "message"` with a string or part-list
/// content).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EasyInputMessage {
    /// The message content.
    pub content: EasyMessageContent,
    /// The role of the message author.
    pub role: EasyRole,
    /// The phase of the message.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub phase: Nullable<Phase>,
    /// The object type (`"message"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Every other field of the message.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A full input message (`type: "message"` with a part-list content).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputMessage {
    /// The message content parts.
    pub content: Vec<InputContent>,
    /// The role of the message author.
    pub role: MessageRole,
    /// The status of the message.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ItemStatus>,
    /// The object type (`"message"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Every other field of the message.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A prior output message (`type: "message"` with an `id`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputMessage {
    /// The item id.
    pub id: String,
    /// The message content parts.
    pub content: Vec<OutputContent>,
    /// The status of the message.
    pub status: ItemStatus,
    /// The role, always `"assistant"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The phase of the message.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub phase: Nullable<Phase>,
    /// The object type (`"message"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Every other field of the message.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A reasoning item (`type: "reasoning"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReasoningItem {
    /// The item id.
    pub id: String,
    /// The reasoning summary parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summary: Vec<SummaryText>,
    /// The reasoning content parts.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub content: Nullable<Vec<ReasoningContent>>,
    /// The encrypted reasoning content.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub encrypted_content: Nullable<String>,
    /// The status of the item.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ItemStatus>,
    /// The object type (`"reasoning"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Every other field of the item.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A function call (`type: "function_call"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionToolCall {
    /// The JSON-encoded arguments of the call.
    pub arguments: String,
    /// The id of the call.
    pub call_id: String,
    /// The name of the called function.
    pub name: String,
    /// The item id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub id: Nullable<String>,
    /// Whether the call is asynchronous.
    #[serde(rename = "async", default, skip_serializing_if = "Nullable::is_absent")]
    pub async_: Nullable<bool>,
    /// Who issued the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub caller: Nullable<Caller>,
    /// The namespace of the called function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub namespace: Nullable<String>,
    /// The status of the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ItemStatus>,
    /// The object type (`"function_call"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Every other field of the call.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The output of a function call (`type: "function_call_output"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionCallOutput {
    /// The output: one string or a list of content parts.
    pub output: EasyMessageContent,
    /// The id of the call this output answers.
    pub call_id: String,
    /// The item id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub id: Nullable<String>,
    /// Who issued the call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub caller: Nullable<Caller>,
    /// The name of the called function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The namespace of the called function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub namespace: Nullable<String>,
    /// The status of the output.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ItemStatus>,
    /// The object type (`"function_call_output"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Every other field of the output.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// Who issued a function call or produced its output.
    /// The caller of a function call: `"direct"` or `"program"`.
    Caller {
        /// `"direct"`: called by the client directly.
        Direct(CallerDirect) => "direct",
        /// `"program"`: called by a program, with a `caller_id`.
        Program(CallerProgram) => "program",
    }
}

/// A `"direct"` caller.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CallerDirect {
    /// The object type (`"direct"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub caller_type: Option<String>,
    /// Every other field of the caller.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"program"` caller.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CallerProgram {
    /// The id of the calling program.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller_id: Option<String>,
    /// The object type (`"program"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub caller_type: Option<String>,
    /// Every other field of the caller.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------
// Content parts
// ---------------------------------------------------------------------------

tagged_union! {
/// One content part of an input message, tagged by `type`.
    /// A content part of an input message.
    InputContent {
        /// `"input_text"`.
        Text(InputText) => "input_text",
        /// `"input_image"`.
        Image(InputImage) => "input_image",
        /// `"input_file"`.
        File(InputFile) => "input_file",
    }
}

/// A `"input_text"` part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputText {
    /// The text.
    pub text: String,
    /// A prompt-cache breakpoint on this part.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_breakpoint: Nullable<PromptCacheBreakpoint>,
    /// The object type (`"input_text"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"input_image"` part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputImage {
    /// The detail level of the image.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub detail: Nullable<ImageDetail>,
    /// The id of an uploaded image file.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub file_id: Nullable<String>,
    /// The URL of the image.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub image_url: Nullable<String>,
    /// A prompt-cache breakpoint on this part.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_breakpoint: Nullable<PromptCacheBreakpoint>,
    /// The object type (`"input_image"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"input_file"` part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputFile {
    /// The detail level of the file.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub detail: Nullable<FileDetail>,
    /// The file as a base64 data URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub file_data: Nullable<String>,
    /// The id of an uploaded file.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub file_id: Nullable<String>,
    /// The URL of the file.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub file_url: Nullable<String>,
    /// The file name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filename: Nullable<String>,
    /// A prompt-cache breakpoint on this part.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_breakpoint: Nullable<PromptCacheBreakpoint>,
    /// The object type (`"input_file"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A prompt-cache breakpoint (`mode: "explicit"` with a TTL).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptCacheBreakpoint {
    /// The breakpoint mode (`"explicit"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The TTL of the cached prefix.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub ttl: Nullable<CacheTtl>,
    /// Every other field of the breakpoint.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// One content part of an output message, tagged by `type`.
    /// A content part of an output message.
    OutputContent {
        /// `"output_text"`.
        Text(OutputText) => "output_text",
        /// `"refusal"`.
        Refusal(OutputRefusal) => "refusal",
    }
}

/// A `"output_text"` part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputText {
    /// The citations attached to the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<Annotation>,
    /// The text.
    pub text: String,
    /// The logprobs of the text tokens.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub logprobs: Nullable<Vec<OutputTextLogprob>>,
    /// The object type (`"output_text"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"refusal"` part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputRefusal {
    /// The refusal text.
    pub refusal: String,
    /// The object type (`"refusal"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"reasoning_text"` content part of a reasoning item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReasoningContent {
    /// The reasoning text.
    pub text: String,
    /// The object type (`"reasoning_text"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"summary_text"` part of a reasoning summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SummaryText {
    /// The summary text.
    pub text: String,
    /// The object type (`"summary_text"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Every other field of the part.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// One annotation of an [`OutputText`], tagged by `type`.
    /// An annotation of an output text.
    Annotation {
        /// `"file_citation"`.
        FileCitation(AnnotationFileCitation) => "file_citation",
        /// `"url_citation"`.
        UrlCitation(AnnotationUrlCitation) => "url_citation",
        /// `"container_file_citation"`.
        ContainerFileCitation(AnnotationContainerFileCitation) => "container_file_citation",
        /// `"file_path"`.
        FilePath(AnnotationFilePath) => "file_path",
    }
}

/// A `"file_citation"` annotation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationFileCitation {
    /// The cited file id.
    pub file_id: String,
    /// The cited file name.
    pub filename: String,
    /// The citation index.
    pub index: i64,
    /// The object type (`"file_citation"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub annotation_type: Option<String>,
    /// Every other field of the annotation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"url_citation"` annotation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationUrlCitation {
    /// The end index of the cited span.
    pub end_index: i64,
    /// The start index of the cited span.
    pub start_index: i64,
    /// The title of the cited page.
    pub title: String,
    /// The cited URL.
    pub url: String,
    /// The object type (`"url_citation"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub annotation_type: Option<String>,
    /// Every other field of the annotation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"container_file_citation"` annotation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationContainerFileCitation {
    /// The container id.
    pub container_id: String,
    /// The end index of the cited span.
    pub end_index: i64,
    /// The cited file id.
    pub file_id: String,
    /// The cited file name.
    pub filename: String,
    /// The start index of the cited span.
    pub start_index: i64,
    /// The object type (`"container_file_citation"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub annotation_type: Option<String>,
    /// Every other field of the annotation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"file_path"` annotation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationFilePath {
    /// The cited file id.
    pub file_id: String,
    /// The citation index.
    pub index: i64,
    /// The object type (`"file_path"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub annotation_type: Option<String>,
    /// Every other field of the annotation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One logprob of an output text token.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputTextLogprob {
    /// The token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The token bytes.
    #[serde(rename = "bytes", default, skip_serializing_if = "Vec::is_empty")]
    pub bytes: Vec<i64>,
    /// The logprob of the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprob: Option<f64>,
    /// The top alternative tokens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_logprobs: Vec<OutputTopLogprob>,
    /// Every other field of the logprob.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One top alternative token of an [`OutputTextLogprob`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputTopLogprob {
    /// The token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The token bytes.
    #[serde(rename = "bytes", default, skip_serializing_if = "Vec::is_empty")]
    pub bytes: Vec<i64>,
    /// The logprob of the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprob: Option<f64>,
    /// Every other field of the top logprob.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------
// Tools and tool choice
// ---------------------------------------------------------------------------

tagged_union! {
/// One tool of a Responses request or response, tagged by `type`.
    /// A tool the model may call.
    ResponseTool {
        /// `"function"`.
        Function(FunctionTool) => "function",
        /// `"namespace"`.
        Namespace(NamespaceTool) => "namespace",
    }
}

/// A `"function"` tool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionTool {
    /// The function name.
    pub name: String,
    /// The JSON-schema parameters of the function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub parameters: Nullable<Map<String, Value>>,
    /// Whether the model must follow the schema strictly.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub strict: Nullable<bool>,
    /// Who may call the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub allowed_callers: Nullable<Vec<AllowedCaller>>,
    /// Whether the call is asynchronous.
    #[serde(rename = "async", default, skip_serializing_if = "Nullable::is_absent")]
    pub async_: Nullable<bool>,
    /// Whether loading the tool is deferred.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub defer_loading: Nullable<bool>,
    /// The description of the function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The JSON schema of the function output.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub output_schema: Nullable<Map<String, Value>>,
    /// The object type (`"function"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub tool_type: Option<String>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"namespace"` tool: a named group of tools.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamespaceTool {
    /// The description of the namespace.
    pub description: String,
    /// The namespace name.
    pub name: String,
    /// The tools of the namespace.
    pub tools: Vec<NamespaceToolTool>,
    /// The object type (`"namespace"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub tool_type: Option<String>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// One tool inside a [`NamespaceTool`], tagged by `type`.
    /// A tool of a namespace.
    NamespaceToolTool {
        /// `"function"`.
        Function(ToolFunction) => "function",
        /// `"custom"`.
        Custom(CustomTool) => "custom",
    }
}

/// A `"function"` tool inside a namespace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolFunction {
    /// The function name.
    pub name: String,
    /// Who may call the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub allowed_callers: Nullable<Vec<AllowedCaller>>,
    /// Whether the call is asynchronous.
    #[serde(rename = "async", default, skip_serializing_if = "Nullable::is_absent")]
    pub async_: Nullable<bool>,
    /// Whether loading the tool is deferred.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub defer_loading: Nullable<bool>,
    /// The description of the function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The JSON schema of the function output.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub output_schema: Nullable<Map<String, Value>>,
    /// The parameters of the function.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub parameters: Nullable<Value>,
    /// Whether the model must follow the schema strictly.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub strict: Nullable<bool>,
    /// The object type (`"function"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub tool_type: Option<String>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"custom"` tool inside a namespace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomTool {
    /// The tool name.
    pub name: String,
    /// The custom format of the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub format: Nullable<CustomToolFormat>,
    /// Who may call the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub allowed_callers: Nullable<Vec<AllowedCaller>>,
    /// Whether the call is asynchronous.
    #[serde(rename = "async", default, skip_serializing_if = "Nullable::is_absent")]
    pub async_: Nullable<bool>,
    /// Whether loading the tool is deferred.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub defer_loading: Nullable<bool>,
    /// The description of the tool.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The object type (`"custom"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub tool_type: Option<String>,
    /// Every other field of the tool.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// The format of a [`CustomTool`], tagged by `type`.
    /// The format of a custom tool.
    CustomToolFormat {
        /// `"text"`.
        Text(CustomTextFormat) => "text",
        /// `"grammar"`.
        Grammar(GrammarFormat) => "grammar",
    }
}

/// A `"text"` custom-tool format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomTextFormat {
    /// The object type (`"text"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub format_type: Option<String>,
    /// Every other field of the format.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"grammar"` custom-tool format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GrammarFormat {
    /// The grammar definition.
    pub definition: String,
    /// The grammar syntax.
    pub syntax: Syntax,
    /// The object type (`"grammar"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub format_type: Option<String>,
    /// Every other field of the format.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `tool_choice` of a Responses request: a mode string or one named
/// function.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolChoice {
    /// `{"type": "function", "name": ...}`: the model must call this
    /// function.
    Function {
        /// The function name.
        name: String,
    },
    /// A mode: `"none"`, `"auto"` or `"required"`.
    Mode(ToolChoiceMode),
    /// Any other value, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for ToolChoice {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Function { name } => {
                let mut object = Map::new();
                object.insert("type".to_owned(), Value::String("function".to_owned()));
                object.insert("name".to_owned(), Value::String(name.clone()));
                Value::Object(object).serialize(serializer)
            }
            Self::Mode(mode) => mode.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ToolChoice {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        if value.is_string() {
            return ToolChoiceMode::deserialize(value)
                .map(Self::Mode)
                .map_err(serde::de::Error::custom);
        }
        if value.get("type").and_then(Value::as_str) == Some("function")
            && let Some(name) = value.get("name").and_then(Value::as_str)
        {
            return Ok(Self::Function {
                name: name.to_owned(),
            });
        }
        Ok(Self::Unknown(value))
    }
}

/// The reasoning configuration of a Responses request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReasoningConfig {
    /// The reasoning effort.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub effort: Nullable<ReasoningEffort>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The output text configuration of a Responses request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextConfig {
    /// The output format.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub format: Nullable<ResponseFormat>,
    /// The output verbosity.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub verbosity: Nullable<Verbosity>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
/// The output format, tagged by `type`.
    /// The `format` of a [`TextConfig`].
    ResponseFormat {
        /// `"text"`.
        Text(FormatText) => "text",
        /// `"json_object"`.
        JsonObject(FormatJsonObject) => "json_object",
        /// `"json_schema"`.
        JsonSchema(FormatJsonSchema) => "json_schema",
    }
}

/// A `"text"` output format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FormatText {
    /// The object type (`"text"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub format_type: Option<String>,
    /// Every other field of the format.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"json_object"` output format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FormatJsonObject {
    /// The object type (`"json_object"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub format_type: Option<String>,
    /// Every other field of the format.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `"json_schema"` output format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormatJsonSchema {
    /// The schema name.
    pub name: String,
    /// The JSON schema.
    #[serde(rename = "schema")]
    pub schema: Map<String, Value>,
    /// The schema description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Whether the schema is enforced strictly.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub strict: Nullable<bool>,
    /// The object type (`"json_schema"`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub format_type: Option<String>,
    /// Every other field of the format.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
