//! Structured outputs behind the `schemars` feature: [`Chat::parse`] and
//! [`Chat::parse_stream`] generate a strict `json_schema` response format
//! from `T`'s schema (mirroring client-python's `extra/struct_chat.py` +
//! `extra/utils/response_format.py`), send the completion, and — for
//! `parse` — decode each choice's text content as `T`. `create_json` stays
//! unchanged: it never sets a response format.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Error, RequestOptions, StreamOptions, Usage};

use super::{
    AssistantMessage, Chat, ChatRequest, ChatResponse, ChatStream, Choice, FinishReason, ToolCall,
    content_text, parse_json_object, response_format_json_schema,
};

impl Chat<'_> {
    /// Sends one chat completion with a strict `json_schema` response format
    /// generated from `T`'s schema (`name` = `T::schema_name()`, `strict` =
    /// `true`, overriding any `response_format` of `req`), then parses each
    /// choice's text content as `T` into
    /// [`ParsedAssistantMessage::parsed`].
    ///
    /// # Errors
    ///
    /// The errors of [`Chat::create`], plus [`Error::Decode`] when a
    /// choice's gathered text does not parse as `T` (a choice with no
    /// message, or no text content, gets `parsed: None` instead).
    pub async fn parse<T: serde::de::DeserializeOwned + schemars::JsonSchema>(
        &self,
        req: &ChatRequest,
        opts: &RequestOptions,
    ) -> Result<ParsedChatResponse<T>, Error> {
        let response = self.create(&with_schema::<T>(req), opts).await?;
        parse_response(response)
    }

    /// Sends one streaming chat completion with the same strict
    /// `json_schema` response format as [`Chat::parse`], and returns the
    /// SSE stream of chunks unchanged — the content stays JSON text, it is
    /// not parsed into `T` (as in client-python's `parse_stream`).
    ///
    /// # Errors
    ///
    /// The errors of [`Chat::stream`].
    pub async fn parse_stream<T: schemars::JsonSchema>(
        &self,
        req: &ChatRequest,
        opts: &StreamOptions,
    ) -> Result<ChatStream, Error> {
        self.stream(&with_schema::<T>(req), opts).await
    }
}

/// Clones `req` with `response_format` set to the strict JSON schema of `T`:
/// `schemars::schema_for!(T)` made strict by
/// [`strict_json_schema`](super::strict_json_schema), like client-python's
/// `response_format_from_pydantic_model`.
fn with_schema<T: schemars::JsonSchema>(req: &ChatRequest) -> ChatRequest {
    let mut req = req.clone();
    let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap_or(Value::Null);
    req.response_format = Some(response_format_json_schema(
        T::schema_name().into_owned(),
        schema,
    ));
    req
}

/// Parses every choice of `response` into `T`.
fn parse_response<T: serde::de::DeserializeOwned>(
    response: ChatResponse,
) -> Result<ParsedChatResponse<T>, Error> {
    let mut choices = Vec::with_capacity(response.choices.len());
    for choice in response.choices {
        choices.push(parse_choice(choice)?);
    }
    Ok(ParsedChatResponse {
        id: response.id,
        object: response.object,
        model: response.model,
        created: response.created,
        usage: response.usage,
        choices,
        extra: response.extra,
    })
}

/// Parses one choice's message into `T`.
fn parse_choice<T: serde::de::DeserializeOwned>(choice: Choice) -> Result<ParsedChoice<T>, Error> {
    let message = match choice.message {
        Some(message) => Some(parse_message(message)?),
        None => None,
    };
    Ok(ParsedChoice {
        index: choice.index,
        message,
        finish_reason: choice.finish_reason,
        extra: choice.extra,
    })
}

/// Parses one message's text content into `T`, per the [`content_text`]
/// rule: a string is parsed as-is, an array is the concatenation of its
/// text parts; no gathered text means `parsed: None`. The gathered text
/// is decoded with [`parse_json_object`], like client-python's
/// `pydantic_model_from_json` (a non-object JSON value is a decode error
/// naming `T` and the JSON type received).
fn parse_message<T: serde::de::DeserializeOwned>(
    message: AssistantMessage,
) -> Result<ParsedAssistantMessage<T>, Error> {
    let parsed = message
        .content
        .as_ref()
        .and_then(content_text)
        .map(|text| {
            let value: Value =
                serde_json::from_str(&text).map_err(|source| Error::Decode { source })?;
            parse_json_object(std::any::type_name::<T>(), value)
        })
        .transpose()?;
    Ok(ParsedAssistantMessage {
        role: message.role,
        content: message.content,
        tool_calls: message.tool_calls,
        parsed,
        extra: message.extra,
    })
}

/// The response envelope of [`Chat::parse`]: the same fields as
/// [`ChatResponse`], with each choice's message carrying the parsed `T`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParsedChatResponse<T> {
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
    /// The completion choices, with parsed messages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ParsedChoice<T>>,
    /// Every other field of the envelope.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One completion choice of a [`ParsedChatResponse`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParsedChoice<T> {
    /// The choice index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    /// The generated message, with its parsed content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<ParsedAssistantMessage<T>>,
    /// Why generation stopped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<FinishReason>,
    /// Every other field of the choice.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The assistant message of a [`ParsedChoice`], with the parsed content.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParsedAssistantMessage<T> {
    /// The role, `"assistant"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The content: a string, an array of parts, or any other JSON value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
    /// The tool calls, when the model called tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// The content parsed as `T`; `None` when there was no text to parse.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsed: Option<T>,
    /// Every other field of the message (for example `prefix`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
