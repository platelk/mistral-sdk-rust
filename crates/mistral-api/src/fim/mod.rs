//! FIM (fill-in-the-middle) completions (`POST /v1/fim/completions`), typed
//! on top of [`Client::send`](crate::Client::send) and
//! [`Client::stream`](crate::Client::stream).
//!
//! [`Fim::complete`] sends one [`FimRequest`] and decodes the response as the
//! chat [`ChatResponse`](crate::chat::ChatResponse) — the wire shape is the
//! chat completion envelope — and [`Fim::stream`] returns the chat
//! [`ChatStream`](crate::chat::ChatStream) of
//! [`CompletionChunk`](crate::chat::CompletionChunk)s, ended by the
//! `data: [DONE]` sentinel or the end of the response.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::chat::{ChatResponse, ChatStream};
use crate::{Client, Error, Nullable, RawRequest, RequestOptions, StreamOptions};

/// The endpoint path of FIM completions.
const PATH: &str = "/v1/fim/completions";

/// The wire names of the typed fields of [`FimRequest`], plus `stream`, which
/// is never sent by [`Fim::complete`] (only [`Fim::stream`] injects it): a
/// top-level `extra` key reusing one of them is rejected before any request.
const TYPED_KEYS: [&str; 12] = [
    "model",
    "prompt",
    "temperature",
    "top_p",
    "max_tokens",
    "stop",
    "random_seed",
    "metadata",
    "suffix",
    "min_tokens",
    "prompt_cache_key",
    "stream",
];

impl Client {
    /// Returns the FIM-completions accessor.
    #[must_use]
    pub fn fim(&self) -> Fim<'_> {
        Fim { client: self }
    }
}

/// The typed accessor of `POST /v1/fim/completions`.
#[derive(Clone, Copy, Debug)]
pub struct Fim<'a> {
    client: &'a Client,
}

impl Fim<'_> {
    /// Sends one FIM completion (`POST /v1/fim/completions`, safe to retry)
    /// and decodes the response envelope as the chat [`ChatResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the request fails validation (a
    /// non-finite `temperature`/`top_p`, or an `extra` key naming a typed
    /// field or `stream`), before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn complete(
        &self,
        req: &FimRequest,
        opts: &RequestOptions,
    ) -> Result<ChatResponse, Error> {
        let response = self
            .client
            .send(RawRequest::post_json(PATH, build_body(req)?), opts)
            .await?;
        serde_json::from_slice(&response.body).map_err(|source| Error::Decode { source })
    }

    /// Sends one streaming FIM completion (`POST /v1/fim/completions` with
    /// `"stream": true`, `Accept: text/event-stream`) and returns the chat
    /// [`ChatStream`] of [`CompletionChunk`]s. This resolves when the status
    /// line arrives: with the [`ChatStream`] at a 2xx, or with the [`Error`]
    /// after the bounded error body of a non-2xx. The stream ends at the
    /// `data: [DONE]` sentinel or when the response ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Fim::complete`], otherwise any
    /// [`Error`] of [`Client::stream`](crate::Client::stream) before the
    /// status line.
    pub async fn stream(
        &self,
        req: &FimRequest,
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

/// A request of `POST /v1/fim/completions`. `None`/`Absent` fields are
/// omitted from the wire body; `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FimRequest {
    /// The model id, e.g. `codestral-latest`.
    pub model: String,
    /// The prompt to complete.
    pub prompt: String,
    /// The sampling temperature; a non-finite value is
    /// `Error::InvalidConfig { field: "temperature" }` before any request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub temperature: Nullable<f64>,
    /// The nucleus sampling parameter; a non-finite value is
    /// `Error::InvalidConfig { field: "top_p" }` before any request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_p: Nullable<f64>,
    /// The maximum number of tokens to generate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_tokens: Nullable<u32>,
    /// The stop sequences.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub stop: Nullable<FimStop>,
    /// The random seed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub random_seed: Nullable<i64>,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The suffix to complete after.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub suffix: Nullable<String>,
    /// The minimum number of tokens to generate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub min_tokens: Nullable<u32>,
    /// The prompt cache key.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_key: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request (or `stream`) is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl FimRequest {
    /// Builds a request for `model` with `prompt` and every optional field
    /// absent.
    #[must_use]
    pub fn new(model: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            prompt: prompt.into(),
            temperature: Nullable::Absent,
            top_p: Nullable::Absent,
            max_tokens: Nullable::Absent,
            stop: Nullable::Absent,
            random_seed: Nullable::Absent,
            metadata: Nullable::Absent,
            suffix: Nullable::Absent,
            min_tokens: Nullable::Absent,
            prompt_cache_key: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// A stop sequence of a [`FimRequest`]: one string or a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FimStop {
    /// One stop sequence.
    Text(String),
    /// Several stop sequences.
    List(Vec<String>),
}

/// Validates a request before any transport call: a non-finite float field,
/// or an `extra` key naming a typed field (or `stream`).
fn validate(req: &FimRequest) -> Result<(), Error> {
    for (field, value) in [("temperature", &req.temperature), ("top_p", &req.top_p)] {
        if let Nullable::Value(value) = value
            && !value.is_finite()
        {
            return Err(Error::InvalidConfig { field });
        }
    }
    if req
        .extra
        .keys()
        .any(|key| TYPED_KEYS.contains(&key.as_str()))
    {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    Ok(())
}

/// Serialises a request to the wire body after validation.
fn build_body(req: &FimRequest) -> Result<Value, Error> {
    validate(req)?;
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}
