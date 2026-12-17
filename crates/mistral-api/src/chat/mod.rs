//! Chat completions (`POST /v1/chat/completions`).
//!
//! [`Client::chat`] returns the typed accessor [`Chat`], which builds on
//! [`Client::send`](crate::Client::send) and [`Client::stream`](crate::Client::stream):
//! [`Chat::create`] decodes the response as [`ChatResponse`], [`Chat::create_json`]
//! parses the first choice's text as `T`, [`Chat::create_value`] returns the raw
//! envelope, and [`Chat::stream`] returns the SSE stream of
//! [`CompletionChunk`]s. [`content_text`] gathers the text of a
//! `message.content` value. [`StreamAccumulator`] (or
//! [`ChatStream::collect_response`]) folds the chunks of a stream back into
//! one [`ChatResponse`].

mod accumulate;
mod request;
mod response;
mod schema;
mod stream;

#[cfg(feature = "schemars")]
mod parse;

#[cfg(feature = "schemars")]
pub use parse::{ParsedAssistantMessage, ParsedChatResponse, ParsedChoice};

pub use accumulate::StreamAccumulator;
pub use request::{
    ChatRequest, ContentPart, FunctionDef, GuardrailConfig, ImageUrl, Message, MessageContent,
    Prediction, PromptMode, ReasoningEffort, ResponseFormat, ServiceTier, Tool, ToolChoice,
};
pub use response::{
    Arguments, AssistantMessage, ChatResponse, Choice, FinishReason, FunctionCall, ToolCall,
};
pub use schema::{
    json_type_name, parse_json_object, response_format_json_schema, strict_json_schema,
};
pub use stream::{
    ChatStream, ChoiceLogprobs, ChunkChoice, CompletionChunk, DeltaContent, DeltaContentPart,
    DeltaMessage, DeltaToolCall, Thinking, TokenLogprob,
};

use serde::de::Error as _;
use serde_json::Value;

use crate::{Client, Error, RawRequest, RequestOptions, StreamOptions};

/// The endpoint path of chat completions.
const PATH: &str = "/v1/chat/completions";

/// The typed chat-completions accessor, returned by [`Client::chat`].
#[allow(clippy::module_name_repetitions)]
pub struct Chat<'a> {
    client: &'a Client,
}

impl Client {
    /// Returns the chat-completions accessor.
    #[must_use]
    pub fn chat(&self) -> Chat<'_> {
        Chat { client: self }
    }
}

impl Chat<'_> {
    /// Sends one chat completion (`POST /v1/chat/completions`, idempotent)
    /// and decodes the response envelope as [`ChatResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the request fails validation (a
    /// non-finite `temperature`/`top_p`, or an `extra` key naming a typed
    /// field or `stream`), before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &ChatRequest,
        opts: &RequestOptions,
    ) -> Result<ChatResponse, Error> {
        let response = self
            .client
            .send(RawRequest::post_json(PATH, build_body(req)?), opts)
            .await?;
        decode(&response.body)
    }

    /// Sends one chat completion and parses the first choice's text content
    /// as `T`.
    ///
    /// # Errors
    ///
    /// The errors of [`Chat::create`], plus [`Error::EmptyResponse`] when
    /// there is no choice, the first choice has no `message`, or its content
    /// gathers no text, and [`Error::Decode`] when the gathered text does
    /// not parse as `T`.
    pub async fn create_json<T: serde::de::DeserializeOwned>(
        &self,
        req: &ChatRequest,
        opts: &RequestOptions,
    ) -> Result<T, Error> {
        let response = self.create(req, opts).await?;
        let choice = response.choices.first().ok_or(Error::EmptyResponse)?;
        let message = choice.message.as_ref().ok_or(Error::EmptyResponse)?;
        let text = message
            .content
            .as_ref()
            .and_then(content_text)
            .ok_or(Error::EmptyResponse)?;
        serde_json::from_str(&text).map_err(|source| Error::Decode { source })
    }

    /// Sends one chat completion and returns the raw response envelope,
    /// unchanged.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Chat::create`], otherwise any
    /// [`Error`] of [`Client::send`](crate::Client::send), with a 2xx body
    /// that is not a JSON object mapped to [`Error::Decode`].
    pub async fn create_value(
        &self,
        req: &ChatRequest,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let response = self
            .client
            .send(RawRequest::post_json(PATH, build_body(req)?), opts)
            .await?;
        let value: Value = decode(&response.body)?;
        if !value.is_object() {
            return Err(Error::Decode {
                source: serde_json::Error::custom("response is not a JSON object"),
            });
        }
        Ok(value)
    }

    /// Sends one streaming chat completion (`POST /v1/chat/completions`
    /// with `"stream": true`, `Accept: text/event-stream`) and returns the
    /// SSE stream of [`CompletionChunk`]s. This resolves when the status
    /// line arrives: with the [`ChatStream`] at a 2xx, or with the [`Error`]
    /// after the bounded error body of a non-2xx. The stream ends at the
    /// `data: [DONE]` sentinel or when the response ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Chat::create`], otherwise any
    /// [`Error`] of [`Client::stream`](crate::Client::stream) before the
    /// status line.
    pub async fn stream(
        &self,
        req: &ChatRequest,
        opts: &StreamOptions,
    ) -> Result<ChatStream, Error> {
        let mut body = build_body(req)?;
        if let Some(object) = body.as_object_mut() {
            object.insert("stream".to_owned(), Value::Bool(true));
        }
        let request = RawRequest::post_json(PATH, body).header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(ChatStream::new(raw))
    }
}

/// Gathers the JSON text from a `message.content` value: a string is the
/// text as-is (even empty); an array is the concatenation (no separator) of
/// its parts whose `"type"` is `"text"` and whose `"text"` is a string, in
/// order — every other part is skipped. Returns `None` when no text was
/// gathered or `content` is missing, null or of any other JSON type.
#[must_use]
pub fn content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if part.get("type").and_then(Value::as_str) == Some("text")
                    && let Some(text) = part.get("text").and_then(Value::as_str)
                {
                    out.push_str(text);
                }
            }
            if out.is_empty() { None } else { Some(out) }
        }
        _ => None,
    }
}

/// Validates a request in struct field order (the first failing field wins)
/// and serialises it to the wire body.
fn build_body(req: &ChatRequest) -> Result<Value, Error> {
    validate(req)?;
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// The typed field names of [`ChatRequest`], plus `stream`, which is never
/// sent by [`Chat::create`] (only [`Chat::stream`] injects it): an `extra`
/// key naming one of them collides with a typed field.
const TYPED_FIELDS: [&str; 31] = [
    "model",
    "temperature",
    "messages",
    "response_format",
    "reasoning_effort",
    "top_p",
    "max_tokens",
    "random_seed",
    "stop",
    "tools",
    "tool_choice",
    "parallel_tool_calls",
    "metadata",
    "presence_penalty",
    "frequency_penalty",
    "min_tokens",
    "repetition_penalty",
    "top_k",
    "logprobs",
    "top_logprobs",
    "prompt_logprobs",
    "top_prompt_logprobs",
    "n",
    "prediction",
    "prompt_mode",
    "guardrails",
    "prompt_cache_key",
    "service_tier",
    "watermarking",
    "safe_prompt",
    "stream",
];

/// Validates a request before any transport call: a non-finite float
/// field, or an `extra` key naming a typed field (or `stream`).
fn validate(req: &ChatRequest) -> Result<(), Error> {
    for (field, value) in [
        ("temperature", req.temperature),
        ("top_p", req.top_p),
        ("presence_penalty", req.presence_penalty),
        ("frequency_penalty", req.frequency_penalty),
        ("repetition_penalty", req.repetition_penalty),
    ] {
        if let Some(value) = value
            && !value.is_finite()
        {
            return Err(Error::InvalidConfig { field });
        }
    }
    if req
        .extra
        .keys()
        .any(|key| TYPED_FIELDS.contains(&key.as_str()))
    {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    Ok(())
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}
