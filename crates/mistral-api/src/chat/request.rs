//! Request types for `POST /v1/chat/completions`.

use base64::Engine as _;
use serde::de::Error as _;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::response::ToolCall;

/// Serialises an `f64` as a JSON integer when it is finite, integral and
/// within `i64` (`0.0` goes out as `0`), otherwise as a float.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::trivially_copy_pass_by_ref
)]
fn serialize_f64<S>(value: &f64, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let as_i64 = *value as i64;
    if (as_i64 as f64) == *value {
        serializer.serialize_i64(as_i64)
    } else {
        serializer.serialize_f64(*value)
    }
}

/// Serialises an optional `f64` with [`serialize_f64`].
#[allow(clippy::ref_option)]
fn serialize_f64_option<S>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(value) => serialize_f64(value, serializer),
        None => serializer.serialize_none(),
    }
}

/// A chat completion request. `None` fields are omitted from the wire body;
/// `extra` is flattened last, and `stream` is never sent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChatRequest {
    /// The model id.
    pub model: String,
    /// The sampling temperature; a non-finite value is
    /// `Error::InvalidConfig { field: "temperature" }` before any request.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_f64_option"
    )]
    pub temperature: Option<f64>,
    /// The conversation so far.
    pub messages: Vec<Message>,
    /// The requested response format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<ResponseFormat>,
    /// The reasoning effort.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<ReasoningEffort>,
    /// The nucleus sampling parameter; a non-finite value is
    /// `Error::InvalidConfig { field: "top_p" }` before any request.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_f64_option"
    )]
    pub top_p: Option<f64>,
    /// The maximum number of tokens to generate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// The random seed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_seed: Option<u64>,
    /// The stop sequences.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop: Option<Vec<String>>,
    /// The tools the model may call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    /// The tool choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// Whether the model may emit multiple tool calls in a single turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// Free-form metadata attached to the request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// The presence penalty; a non-finite value is
    /// `Error::InvalidConfig { field: "presence_penalty" }` before any
    /// request.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_f64_option"
    )]
    pub presence_penalty: Option<f64>,
    /// The frequency penalty; a non-finite value is
    /// `Error::InvalidConfig { field: "frequency_penalty" }` before any
    /// request.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_f64_option"
    )]
    pub frequency_penalty: Option<f64>,
    /// The minimum number of tokens to generate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_tokens: Option<u32>,
    /// The repetition penalty; a non-finite value is
    /// `Error::InvalidConfig { field: "repetition_penalty" }` before any
    /// request.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_f64_option"
    )]
    pub repetition_penalty: Option<f64>,
    /// The top-k sampling parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<u32>,
    /// Whether to return the output token logprobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprobs: Option<bool>,
    /// The number of most likely output tokens to return logprobs for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_logprobs: Option<u32>,
    /// Whether to return the prompt token logprobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_logprobs: Option<bool>,
    /// The number of most likely prompt tokens to return logprobs for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_prompt_logprobs: Option<u32>,
    /// The number of choices to generate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    /// A speculative prediction of the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prediction: Option<Prediction>,
    /// The prompt mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_mode: Option<PromptMode>,
    /// The guardrails to apply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guardrails: Option<Vec<GuardrailConfig>>,
    /// The prompt cache key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    /// The requested service tier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<ServiceTier>,
    /// Whether to watermark the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watermarking: Option<bool>,
    /// Whether to enable the safe prompt check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safe_prompt: Option<bool>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request (or `stream`) is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ChatRequest {
    /// A request for `model` with the given `messages` and every optional
    /// field unset.
    #[must_use]
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            model: model.into(),
            temperature: None,
            messages,
            response_format: None,
            reasoning_effort: None,
            top_p: None,
            max_tokens: None,
            random_seed: None,
            stop: None,
            tools: None,
            tool_choice: None,
            parallel_tool_calls: None,
            metadata: None,
            presence_penalty: None,
            frequency_penalty: None,
            min_tokens: None,
            repetition_penalty: None,
            top_k: None,
            logprobs: None,
            top_logprobs: None,
            prompt_logprobs: None,
            top_prompt_logprobs: None,
            n: None,
            prediction: None,
            prompt_mode: None,
            guardrails: None,
            prompt_cache_key: None,
            service_tier: None,
            watermarking: None,
            safe_prompt: None,
            extra: Map::new(),
        }
    }
}

/// One message of the conversation, tagged by `role` on the wire.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// A system message: `{"role":"system","content":..}`.
    System {
        /// The system prompt.
        content: String,
    },
    /// A user message: string content or content parts.
    User {
        /// The user content.
        content: MessageContent,
    },
    /// An assistant message.
    Assistant {
        /// The text content, when present.
        content: Option<String>,
        /// The tool calls, when present.
        tool_calls: Option<Vec<ToolCall>>,
        /// Extra fields, flattened into the message object.
        extra: Map<String, Value>,
    },
    /// A tool result: `{"role":"tool","tool_call_id":..,"content":..}`.
    Tool {
        /// The id of the tool call this answers.
        tool_call_id: String,
        /// The tool output.
        content: String,
    },
}

impl Message {
    /// A system message.
    #[must_use]
    pub fn system(content: impl Into<String>) -> Self {
        Self::System {
            content: content.into(),
        }
    }

    /// A user message with plain text content.
    #[must_use]
    pub fn user(content: impl Into<String>) -> Self {
        Self::User {
            content: MessageContent::Text(content.into()),
        }
    }

    /// A user message with content parts (text, images, …).
    #[must_use]
    pub fn user_parts(parts: Vec<ContentPart>) -> Self {
        Self::User {
            content: MessageContent::Parts(parts),
        }
    }

    /// An assistant message with plain text content.
    #[must_use]
    pub fn assistant(content: impl Into<String>) -> Self {
        Self::Assistant {
            content: Some(content.into()),
            tool_calls: None,
            extra: Map::new(),
        }
    }

    /// An assistant message that requests one or more tool calls (with optional
    /// accompanying text), for replaying multi-turn tool loops.
    #[must_use]
    pub fn assistant_tool_calls(content: Option<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self::Assistant {
            content,
            tool_calls: Some(tool_calls),
            extra: Map::new(),
        }
    }

    /// A tool result message.
    #[must_use]
    pub fn tool(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::Tool {
            tool_call_id: tool_call_id.into(),
            content: content.into(),
        }
    }
}

impl Serialize for Message {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::System { content } => {
                map.serialize_entry("role", "system")?;
                map.serialize_entry("content", content)?;
            }
            Self::User { content } => {
                map.serialize_entry("role", "user")?;
                map.serialize_entry("content", content)?;
            }
            Self::Assistant {
                content,
                tool_calls,
                extra,
            } => {
                map.serialize_entry("role", "assistant")?;
                if let Some(content) = content {
                    map.serialize_entry("content", content)?;
                }
                if let Some(tool_calls) = tool_calls {
                    map.serialize_entry("tool_calls", tool_calls)?;
                }
                for (key, value) in extra {
                    map.serialize_entry(key, value)?;
                }
            }
            Self::Tool {
                tool_call_id,
                content,
            } => {
                map.serialize_entry("role", "tool")?;
                map.serialize_entry("tool_call_id", tool_call_id)?;
                map.serialize_entry("content", content)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Message {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let object = value
            .as_object()
            .ok_or_else(|| D::Error::custom("message is not a JSON object"))?;
        let role = object
            .get("role")
            .and_then(Value::as_str)
            .ok_or_else(|| D::Error::custom("message has no string role"))?;
        match role {
            "system" => {
                let content = object
                    .get("content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| D::Error::custom("system message has no string content"))?
                    .to_owned();
                Ok(Self::System { content })
            }
            "user" => {
                let content = object
                    .get("content")
                    .ok_or_else(|| D::Error::custom("user message has no content"))?;
                let content =
                    MessageContent::deserialize(content.clone()).map_err(D::Error::custom)?;
                Ok(Self::User { content })
            }
            "assistant" => {
                let mut extra = Map::new();
                for (key, val) in object {
                    if key != "role" && key != "content" && key != "tool_calls" {
                        extra.insert(key.clone(), val.clone());
                    }
                }
                let content = object
                    .get("content")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let tool_calls = match object.get("tool_calls") {
                    Some(Value::Array(items)) => {
                        let mut calls = Vec::new();
                        for item in items {
                            calls.push(
                                ToolCall::deserialize(item.clone()).map_err(D::Error::custom)?,
                            );
                        }
                        Some(calls)
                    }
                    _ => None,
                };
                Ok(Self::Assistant {
                    content,
                    tool_calls,
                    extra,
                })
            }
            "tool" => {
                let tool_call_id = object
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| D::Error::custom("tool message has no string tool_call_id"))?
                    .to_owned();
                let content = object
                    .get("content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| D::Error::custom("tool message has no string content"))?
                    .to_owned();
                Ok(Self::Tool {
                    tool_call_id,
                    content,
                })
            }
            other => Err(D::Error::custom(format!("unknown message role: {other}"))),
        }
    }
}

/// The content of a user message: a plain string or a list of parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    /// Plain text.
    Text(String),
    /// A list of content parts.
    Parts(Vec<ContentPart>),
}

/// One part of a user message's content, tagged by `type` on the wire.
///
/// Decoding never fails: anything that is not an object with a known string
/// `type` and its required fields decodes as [`ContentPart::Unknown`].
#[derive(Clone, Debug, PartialEq)]
pub enum ContentPart {
    /// A text part: `{"type":"text","text":..}`.
    Text {
        /// The text.
        text: String,
    },
    /// An image part: `{"type":"image_url","image_url":..}`.
    ImageUrl {
        /// The image reference.
        image_url: ImageUrl,
    },
    /// Any other part, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl ContentPart {
    /// A text part.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    /// An image part.
    #[must_use]
    pub fn image_url(image_url: ImageUrl) -> Self {
        Self::ImageUrl { image_url }
    }
}

impl Serialize for ContentPart {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Text { text } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "text")?;
                map.serialize_entry("text", text)?;
                map.end()
            }
            Self::ImageUrl { image_url } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "image_url")?;
                map.serialize_entry("image_url", image_url)?;
                map.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ContentPart {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(match &value {
            Value::Object(object) => match object.get("type").and_then(Value::as_str) {
                Some("text") => match object.get("text") {
                    Some(Value::String(text)) => Self::Text { text: text.clone() },
                    _ => Self::Unknown(value.clone()),
                },
                Some("image_url") => match object.get("image_url") {
                    Some(image_url) => match ImageUrl::deserialize(image_url.clone()) {
                        Ok(image_url) => Self::ImageUrl { image_url },
                        Err(_) => Self::Unknown(value.clone()),
                    },
                    None => Self::Unknown(value.clone()),
                },
                _ => Self::Unknown(value.clone()),
            },
            _ => Self::Unknown(value.clone()),
        })
    }
}

/// An image reference: a bare URL string or the object form with `url` and an
/// optional `detail`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ImageUrl {
    /// A bare URL string.
    Url(String),
    /// The object form: `{"url":..,"detail":..}`; `detail` is omitted when
    /// `None`.
    Object {
        /// The image URL or data URI.
        url: String,
        /// The detail level.
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

impl ImageUrl {
    /// The object form with a `data:image/png;base64,` URI holding the
    /// standard (padded) base64 of `png`.
    #[must_use]
    pub fn png_data_uri(png: &[u8]) -> Self {
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        );
        Self::Object { url, detail: None }
    }
}

/// The requested response format of a chat request.
#[derive(Clone, Debug, PartialEq)]
pub enum ResponseFormat {
    /// Strict JSON output:
    /// `{"type":"json_schema","json_schema":{"name","strict","schema"}}`.
    JsonSchema {
        /// The schema name.
        name: String,
        /// The JSON schema.
        schema: Value,
        /// Whether the schema is enforced strictly.
        strict: bool,
    },
}

impl ResponseFormat {
    /// A strict JSON-schema response format (`strict: true`).
    #[must_use]
    pub fn json_schema(name: impl Into<String>, schema: Value) -> Self {
        Self::JsonSchema {
            name: name.into(),
            schema,
            strict: true,
        }
    }
}

/// The wire body of the `json_schema` object: `name`, `strict`, `schema`.
#[derive(Serialize, Deserialize)]
struct JsonSchemaBody {
    name: String,
    strict: bool,
    schema: Value,
}

impl Serialize for ResponseFormat {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let Self::JsonSchema {
            name,
            schema,
            strict,
        } = self;
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("type", "json_schema")?;
        map.serialize_entry(
            "json_schema",
            &JsonSchemaBody {
                name: name.clone(),
                strict: *strict,
                schema: schema.clone(),
            },
        )?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for ResponseFormat {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let object = value
            .as_object()
            .ok_or_else(|| D::Error::custom("response_format is not a JSON object"))?;
        if object.get("type").and_then(Value::as_str) != Some("json_schema") {
            return Err(D::Error::custom("unknown response_format type"));
        }
        let body = object
            .get("json_schema")
            .ok_or_else(|| D::Error::custom("response_format has no json_schema object"))?;
        let body = JsonSchemaBody::deserialize(body.clone()).map_err(D::Error::custom)?;
        Ok(Self::JsonSchema {
            name: body.name,
            schema: body.schema,
            strict: body.strict,
        })
    }
}

/// A tool the model may call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    /// The tool type, `"function"`.
    pub r#type: String,
    /// The function definition.
    pub function: FunctionDef,
}

impl Tool {
    /// A function tool: `{"type":"function","function":{"name","description","parameters"}}`.
    #[must_use]
    pub fn function(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: Value,
    ) -> Self {
        Self {
            r#type: "function".to_owned(),
            function: FunctionDef {
                name: name.into(),
                description: Some(description.into()),
                parameters,
            },
        }
    }
}

/// The function definition of a [`Tool`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionDef {
    /// The function name.
    pub name: String,
    /// The function description, omitted when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The parameters JSON schema.
    pub parameters: Value,
}

/// The tool choice of a chat request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolChoice {
    /// `"auto"`.
    Auto,
    /// `"none"`.
    None,
    /// `"any"`.
    Any,
    /// `"required"`.
    Required,
    /// Any other value, kept as is.
    Unknown(String),
}

impl ToolChoice {
    fn as_str(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::None => "none",
            Self::Any => "any",
            Self::Required => "required",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ToolChoice {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ToolChoice {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "auto" => Self::Auto,
            "none" => Self::None,
            "any" => Self::Any,
            "required" => Self::Required,
            _ => Self::Unknown(value),
        })
    }
}

/// The reasoning effort of a chat request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReasoningEffort {
    /// `"none"`.
    None,
    /// `"minimal"`.
    Minimal,
    /// `"low"`.
    Low,
    /// `"medium"`.
    Medium,
    /// `"high"`.
    High,
    /// `"xhigh"`.
    Xhigh,
    /// `"max"`.
    Max,
    /// Any other value, kept as is.
    Unknown(String),
}

impl ReasoningEffort {
    fn as_str(&self) -> &str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ReasoningEffort {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ReasoningEffort {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "none" => Self::None,
            "minimal" => Self::Minimal,
            "low" => Self::Low,
            "medium" => Self::Medium,
            "high" => Self::High,
            "xhigh" => Self::Xhigh,
            "max" => Self::Max,
            _ => Self::Unknown(value),
        })
    }
}

/// A speculative prediction of the completion:
/// `{"type":"content","content":..}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prediction {
    /// The prediction type, `"content"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// The predicted content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Every other field of the prediction.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Prediction {
    /// A content prediction: `{"type":"content","content":..}`.
    #[must_use]
    pub fn content(content: impl Into<String>) -> Self {
        Self {
            r#type: Some("content".to_owned()),
            content: Some(content.into()),
            extra: Map::new(),
        }
    }
}

/// The prompt mode of a chat request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptMode {
    /// `"reasoning"`.
    Reasoning,
    /// Any other value, kept as is.
    Unknown(String),
}

impl PromptMode {
    fn as_str(&self) -> &str {
        match self {
            Self::Reasoning => "reasoning",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for PromptMode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PromptMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "reasoning" => Self::Reasoning,
            _ => Self::Unknown(value),
        })
    }
}

/// The requested service tier of a chat request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceTier {
    /// `"auto"`.
    Auto,
    /// `"priority"`.
    Priority,
    /// `"fast"`.
    Fast,
    /// `"standard_only"`.
    StandardOnly,
    /// Any other value, kept as is.
    Unknown(String),
}

impl ServiceTier {
    fn as_str(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::Priority => "priority",
            Self::Fast => "fast",
            Self::StandardOnly => "standard_only",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ServiceTier {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ServiceTier {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "auto" => Self::Auto,
            "priority" => Self::Priority,
            "fast" => Self::Fast,
            "standard_only" => Self::StandardOnly,
            _ => Self::Unknown(value),
        })
    }
}

/// One guardrail of a chat request. The moderation LLM configs are kept in
/// `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuardrailConfig {
    /// Whether to block on a moderation error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_on_error: Option<bool>,
    /// Every other field of the guardrail (for example
    /// `moderation_llm_v1`, `moderation_llm_v2`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
