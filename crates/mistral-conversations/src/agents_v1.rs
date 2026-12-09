//! Agent completions (`POST /v1/agents/completions`): run an agent over a
//! chat-style message list.
//!
//! [`AgentsV1::complete`] decodes the response as the chat
//! [`ChatResponse`](mistral_api::chat::ChatResponse) — the wire shape is the
//! chat completion envelope — and [`AgentsV1::stream`] returns the chat
//! [`ChatStream`](mistral_api::chat::ChatStream) of
//! [`CompletionChunk`](mistral_api::chat::CompletionChunk)s, ended by the
//! `data: [DONE]` sentinel or the end of the response.

use serde::Serialize;
use serde_json::{Map, Value};

use mistral_api::chat::{
    ChatResponse, ChatStream, GuardrailConfig, Message, Prediction, PromptMode, ReasoningEffort,
    ResponseFormat, ServiceTier, ToolChoice,
};
use mistral_api::{Client, Error, RawRequest, RequestOptions, StreamOptions};

use crate::request::{ConversationTool, Stop};
use mistral_api::Nullable;

/// The endpoint path of agent completions.
const PATH: &str = "/v1/agents/completions";

/// The typed field names of [`AgentCompletionRequest`], plus `stream`, which
/// is never sent by [`AgentsV1::complete`] (only [`AgentsV1::stream`]
/// injects it): an `extra` key naming one of them collides with a typed
/// field.
const TYPED_FIELDS: [&str; 27] = [
    "agent_id",
    "messages",
    "max_tokens",
    "stop",
    "random_seed",
    "metadata",
    "response_format",
    "tools",
    "tool_choice",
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
    "parallel_tool_calls",
    "reasoning_effort",
    "prompt_mode",
    "guardrails",
    "prompt_cache_key",
    "service_tier",
    "stream",
];

/// The body of `POST /v1/agents/completions`: an agent id, a chat-style
/// message list and the white-listed completion fields. `None`/`Absent`
/// fields are omitted from the wire body; `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AgentCompletionRequest {
    /// The agent to run.
    pub agent_id: String,
    /// The conversation so far.
    pub messages: Vec<Message>,
    /// The maximum number of tokens to generate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_tokens: Nullable<u32>,
    /// The stop sequences.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub stop: Nullable<Stop>,
    /// The random seed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub random_seed: Nullable<i64>,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The requested response format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<ResponseFormat>,
    /// The tools the agent may call.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tools: Nullable<Vec<ConversationTool>>,
    /// The tool choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// The presence penalty; a non-finite value is
    /// `Error::InvalidConfig { field: "presence_penalty" }` before any
    /// request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub presence_penalty: Nullable<f64>,
    /// The frequency penalty; a non-finite value is
    /// `Error::InvalidConfig { field: "frequency_penalty" }` before any
    /// request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub frequency_penalty: Nullable<f64>,
    /// The minimum number of tokens to generate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub min_tokens: Nullable<u32>,
    /// The repetition penalty; a non-finite value is
    /// `Error::InvalidConfig { field: "repetition_penalty" }` before any
    /// request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub repetition_penalty: Nullable<f64>,
    /// The top-k sampling parameter.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_k: Nullable<u32>,
    /// Whether to return the output token logprobs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub logprobs: Nullable<bool>,
    /// The number of most likely output tokens to return logprobs for.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_logprobs: Nullable<u32>,
    /// Whether to return the prompt token logprobs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_logprobs: Nullable<bool>,
    /// The number of most likely prompt tokens to return logprobs for.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_prompt_logprobs: Nullable<u32>,
    /// The number of choices to generate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub n: Nullable<u32>,
    /// A speculative prediction of the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prediction: Option<Prediction>,
    /// Whether the agent may emit multiple tool calls in a single turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// The reasoning effort.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reasoning_effort: Nullable<ReasoningEffort>,
    /// The prompt mode.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_mode: Nullable<PromptMode>,
    /// The guardrails to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<GuardrailConfig>>,
    /// The prompt cache key.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_key: Nullable<String>,
    /// The requested service tier.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub service_tier: Nullable<ServiceTier>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request (or `stream`) is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AgentCompletionRequest {
    /// A request for `agent_id` with the given `messages` and every optional
    /// field absent.
    #[must_use]
    pub fn new(agent_id: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            agent_id: agent_id.into(),
            messages,
            max_tokens: Nullable::Absent,
            stop: Nullable::Absent,
            random_seed: Nullable::Absent,
            metadata: Nullable::Absent,
            response_format: None,
            tools: Nullable::Absent,
            tool_choice: None,
            presence_penalty: Nullable::Absent,
            frequency_penalty: Nullable::Absent,
            min_tokens: Nullable::Absent,
            repetition_penalty: Nullable::Absent,
            top_k: Nullable::Absent,
            logprobs: Nullable::Absent,
            top_logprobs: Nullable::Absent,
            prompt_logprobs: Nullable::Absent,
            top_prompt_logprobs: Nullable::Absent,
            n: Nullable::Absent,
            prediction: None,
            parallel_tool_calls: None,
            reasoning_effort: Nullable::Absent,
            prompt_mode: Nullable::Absent,
            guardrails: Nullable::Absent,
            prompt_cache_key: Nullable::Absent,
            service_tier: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// Validates a request before any transport call: a non-finite float field,
/// or an `extra` key naming a typed field (or `stream`).
fn validate(req: &AgentCompletionRequest) -> Result<(), Error> {
    for (field, value) in [
        ("presence_penalty", &req.presence_penalty),
        ("frequency_penalty", &req.frequency_penalty),
        ("repetition_penalty", &req.repetition_penalty),
    ] {
        if let Nullable::Value(value) = value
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

/// Serialises a request to the wire body after validation.
fn build_body(req: &AgentCompletionRequest) -> Result<Value, Error> {
    validate(req)?;
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The entry point of the v1 agents client: completions
/// (`POST /v1/agents/completions`) and the agent entity CRUD of
/// [`crate::agents_crud`].
#[derive(Clone, Debug)]
pub struct AgentsV1 {
    pub(crate) client: Client,
}

impl AgentsV1 {
    /// Wraps a configured [`Client`].
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Runs one agent completion (`POST /v1/agents/completions`) and decodes
    /// the response envelope as the chat [`ChatResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the request fails validation (a
    /// non-finite penalty, or an `extra` key naming a typed field or
    /// `stream`), before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not a JSON object mapped to [`Error::Decode`].
    pub async fn complete(
        &self,
        req: &AgentCompletionRequest,
        opts: &RequestOptions,
    ) -> Result<ChatResponse, Error> {
        let response = self
            .client
            .send(RawRequest::post_json(PATH, build_body(req)?), opts)
            .await?;
        decode(&response.body)
    }

    /// Runs one streaming agent completion (`POST /v1/agents/completions`
    /// with `"stream": true`, `Accept: text/event-stream`) and returns the
    /// chat [`ChatStream`] of [`CompletionChunk`]s. This resolves when the
    /// status line arrives: with the [`ChatStream`] at a 2xx, or with the
    /// [`Error`] after the bounded error body of a non-2xx. The stream ends
    /// at the `data: [DONE]` sentinel or when the response ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`AgentsV1::complete`], otherwise any
    /// [`Error`] of [`Client::stream`](mistral_api::Client::stream) before
    /// the status line.
    pub async fn stream(
        &self,
        req: &AgentCompletionRequest,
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
