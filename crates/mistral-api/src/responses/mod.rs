//! Responses API (`POST /v1/responses` + SSE stream, `POST
//! /v1/responses/input_tokens`), typed on top of
//! [`Client::send`](crate::Client::send) and
//! [`Client::stream`](crate::Client::stream).
//!
//! [`Responses::create`] sends one [`CreateResponseRequest`] and decodes the
//! response as [`ResponseObject`]; [`Responses::stream`] injects
//! `"stream": true` with `Accept: text/event-stream` and returns a
//! [`ResponseStream`] of [`ResponseStreamFrame`]s, ended by the
//! `data: [DONE]` sentinel or the end of the response;
//! [`Responses::count_input_tokens`] posts a [`CountInputTokensRequest`] to
//! `/v1/responses/input_tokens` and decodes [`CountInputTokensResponse`].
//! Decoding is lenient: response fields are optional and unmodelled keys are
//! kept in `extra` and re-serialised unchanged.

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions, StreamOptions};

pub use request::*;
pub use response::*;
pub use stream::*;

/// The endpoint path of the Responses API.
const PATH: &str = "/v1/responses";

/// The endpoint path of the input-token counter.
const INPUT_TOKENS_PATH: &str = "/v1/responses/input_tokens";

/// The `data: [DONE]` sentinel that ends a streaming response.
pub(crate) const DONE: &[u8] = b"[DONE]";

/// The wire names of the typed fields of [`CreateResponseRequest`], plus
/// `stream`, which is never part of the struct (only [`Responses::stream`]
/// injects it): a top-level `extra` key reusing one of them is rejected
/// before any request.
const TYPED_KEYS: [&str; 23] = [
    "model",
    "input",
    "instructions",
    "parallel_tool_calls",
    "previous_response_id",
    "truncation",
    "tools",
    "tool_choice",
    "reasoning",
    "conversation",
    "prompt",
    "text",
    "background",
    "stream",
    "store",
    "max_output_tokens",
    "temperature",
    "top_p",
    "metadata",
    "prompt_cache_key",
    "max_tool_calls",
    "moderation",
    "top_logprobs",
];

/// The wire names of the typed fields of [`CountInputTokensRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const COUNT_TYPED_KEYS: [&str; 12] = [
    "model",
    "input",
    "instructions",
    "parallel_tool_calls",
    "previous_response_id",
    "truncation",
    "tools",
    "tool_choice",
    "reasoning",
    "conversation",
    "prompt",
    "text",
];

/// A string-valued wire enum with an `Unknown` fallback that keeps any other
/// value as is.
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $name:ident { $($(#[$vmeta:meta])* $variant:ident => $wire:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
            /// Any other value, kept as is.
            Unknown(String),
        }

        impl $name {
            /// The wire string of this value.
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown(value) => value,
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Ok(match value.as_str() {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(value),
                })
            }
        }
    };
}

/// A `type`-tagged JSON union with an `Unknown` fallback that keeps any
/// other payload as the whole JSON value.
macro_rules! tagged_union {
    (
        $(#[$meta:meta])*
        $name:ident { $($(#[$vmeta:meta])* $variant:ident($payload:ty) => $tag:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {
            $($(#[$vmeta])* $variant($payload),)+
            /// Any other payload, kept as the whole JSON value and
            /// re-serialised unchanged.
            Unknown(Value),
        }

        impl Default for $name {
            fn default() -> Self {
                Self::Unknown(Value::Null)
            }
        }

        impl $name {
            /// The wire `type` tag of this variant.
            #[must_use]
            pub fn tag(&self) -> &str {
                match self {
                    $(Self::$variant(_) => $tag,)+
                    Self::Unknown(value) => {
                        value.get("type").and_then(Value::as_str).unwrap_or("")
                    }
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                match self {
                    $(Self::$variant(payload) => serialize_tagged($tag, payload, serializer),)+
                    Self::Unknown(value) => value.serialize(serializer),
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = Value::deserialize(deserializer)?;
                Ok(match value.get("type").and_then(Value::as_str).unwrap_or("") {
                    $($tag => decode_variant::<$payload>(&value)
                        .map_or_else(|| Self::Unknown(value.clone()), Self::$variant),)+
                    _ => Self::Unknown(value),
                })
            }
        }
    };
}

impl Client {
    /// Returns the Responses API accessor.
    #[must_use]
    pub fn responses(&self) -> Responses<'_> {
        Responses { client: self }
    }
}

/// The typed accessor of the Responses API endpoints.
#[derive(Clone, Copy, Debug)]
pub struct Responses<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Serialises one tagged payload, inserting `type` when the payload is an
/// object without one.
pub(crate) fn serialize_tagged<S, T>(tag: &str, value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: Serialize,
{
    let mut tagged = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
    if let Some(object) = tagged.as_object_mut() {
        object
            .entry("type".to_owned())
            .or_insert_with(|| Value::String(tag.to_owned()));
    }
    tagged.serialize(serializer)
}

/// Decodes one known variant from a tagged value, falling back to `None`
/// when the payload does not fit the variant's shape.
pub(crate) fn decode_variant<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// Rejects an `extra` key that names a typed field of the request.
fn check_extra(extra: &Map<String, Value>, typed: &[&str]) -> Result<(), Error> {
    if extra.keys().any(|key| typed.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    Ok(())
}

/// Rejects a non-finite float field before any request.
fn check_finite(field: &'static str, value: &Nullable<f64>) -> Result<(), Error> {
    if let Nullable::Value(number) = value
        && !number.is_finite()
    {
        return Err(Error::InvalidConfig { field });
    }
    Ok(())
}

// The child modules are declared after the macros above so the
// `macro_rules!` textual scope covers them.
mod request;
mod response;
mod stream;

impl Responses<'_> {
    /// Creates one response (`POST /v1/responses`, JSON) and decodes the
    /// body as [`ResponseObject`].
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
        req: &CreateResponseRequest,
        opts: &RequestOptions,
    ) -> Result<ResponseObject, Error> {
        check_finite("temperature", &req.temperature)?;
        check_finite("top_p", &req.top_p)?;
        check_extra(&req.extra, &TYPED_KEYS)?;
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Creates one streaming response (`POST /v1/responses` with
    /// `"stream": true`, `Accept: text/event-stream`) and returns the
    /// [`ResponseStream`] of [`ResponseStreamFrame`]s. This resolves when
    /// the status line arrives: with the [`ResponseStream`] at a 2xx, or
    /// with the [`Error`] after the bounded error body of a non-2xx. The
    /// stream ends at the `data: [DONE]` sentinel or when the response
    /// ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Responses::create`], otherwise any
    /// [`Error`] of [`Client::stream`](crate::Client::stream) before the
    /// status line.
    pub async fn stream(
        &self,
        req: &CreateResponseRequest,
        opts: &StreamOptions,
    ) -> Result<ResponseStream, Error> {
        check_finite("temperature", &req.temperature)?;
        check_finite("top_p", &req.top_p)?;
        check_extra(&req.extra, &TYPED_KEYS)?;
        let mut body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        if let Some(object) = body.as_object_mut() {
            object.insert("stream".to_owned(), Value::Bool(true));
        }
        let request = RawRequest::post_json(PATH, body).header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(ResponseStream::new(raw))
    }

    /// Counts the input tokens of a would-be response (`POST
    /// /v1/responses/input_tokens`, JSON) and decodes the body as
    /// [`CountInputTokensResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key names a typed field of
    /// the request, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn count_input_tokens(
        &self,
        req: &CountInputTokensRequest,
        opts: &RequestOptions,
    ) -> Result<CountInputTokensResponse, Error> {
        check_extra(&req.extra, &COUNT_TYPED_KEYS)?;
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(INPUT_TOKENS_PATH, body), opts)
            .await?;
        decode(&response.body)
    }
}
