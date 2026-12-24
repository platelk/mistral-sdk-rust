//! Models (`GET /v1/models`, `GET /v1/models/{id}`, `DELETE
//! /v1/models/{id}`) and the fine-tuned model lifecycle (`PATCH/POST/DELETE
//! /v1/fine_tuning/models/{id}[/archive]`), typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Client::models`] returns the typed accessor [`Models`]: [`Models::list`]
//! decodes the response leniently as [`ModelList`] and [`Models::get`] as
//! [`ModelCard`], the open union of [`BaseModelCard`],
//! [`FineTunedModelCard`] and `Unknown` chosen by the card's `type`.

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser};
use serde_json::{Map, Value};

use crate::common::{Idempotency, RawBody};
use crate::files::encode_id;
use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the models API.
const PATH: &str = "/v1/models";
/// The endpoint path of the fine-tuned model lifecycle API.
const FT_PATH: &str = "/v1/fine_tuning/models";

impl Client {
    /// Returns the typed accessor of the models endpoint.
    #[must_use]
    pub fn models(&self) -> Models<'_> {
        Models { client: self }
    }
}

/// The typed accessor of `/v1/models`, returned by [`Client::models`].
#[allow(clippy::module_name_repetitions)]
#[derive(Clone, Copy, Debug)]
pub struct Models<'a> {
    client: &'a Client,
}

impl Models<'_> {
    /// Lists the available models (`GET /v1/models`, safe) and decodes the
    /// response leniently as [`ModelList`].
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object mapped to [`Error::Decode`].
    pub async fn list(&self, opts: &RequestOptions) -> Result<ModelList, Error> {
        self.list_with(&ListModels::default(), opts).await
    }

    /// Lists the available models (`GET /v1/models`, safe) with the query
    /// params of `query` (`provider`, `model`), and decodes the response
    /// leniently as [`ModelList`].
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object mapped to [`Error::Decode`].
    pub async fn list_with(
        &self,
        query: &ListModels,
        opts: &RequestOptions,
    ) -> Result<ModelList, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(provider) = &query.provider {
            request = request.query("provider", provider);
        }
        if let Some(model) = &query.model {
            request = request.query("model", model);
        }
        let resp = self.client.send(request, opts).await?;
        decode(&resp.body)
    }

    /// Retrieves one model (`GET /v1/models/{id}`, safe) and decodes the
    /// response as [`ModelCard`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `model_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn get(&self, model_id: &str, opts: &RequestOptions) -> Result<ModelCard, Error> {
        let path = format!("{PATH}/{}", encode_id(model_id)?);
        let resp = self.client.send(RawRequest::get(path), opts).await?;
        decode(&resp.body)
    }

    /// Deletes one model (`DELETE /v1/models/{id}`, unsafe: the deletion is
    /// not retried) and decodes the response as [`DeleteModelResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `model_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn delete(
        &self,
        model_id: &str,
        opts: &RequestOptions,
    ) -> Result<DeleteModelResponse, Error> {
        let path = format!("{PATH}/{}", encode_id(model_id)?);
        let resp = self.client.send(RawRequest::delete(path), opts).await?;
        decode(&resp.body)
    }

    /// Updates one fine-tuned model (`PATCH /v1/fine_tuning/models/{id}`,
    /// unsafe) with `req` and decodes the response as [`ModelCard`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `model_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn update(
        &self,
        model_id: &str,
        req: &UpdateModelRequest,
        opts: &RequestOptions,
    ) -> Result<ModelCard, Error> {
        let path = format!("{FT_PATH}/{}", encode_id(model_id)?);
        let mut request = RawRequest::post_json(
            path,
            serde_json::to_value(req).map_err(|source| Error::Decode { source })?,
        );
        request.method = reqwest::Method::PATCH;
        request.idempotency = Idempotency::Unsafe;
        let resp = self.client.send(request, opts).await?;
        decode(&resp.body)
    }

    /// Archives one fine-tuned model (`POST /v1/fine_tuning/models/{id}/archive`,
    /// unsafe) and decodes the response as [`ArchiveModelResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `model_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn archive(
        &self,
        model_id: &str,
        opts: &RequestOptions,
    ) -> Result<ArchiveModelResponse, Error> {
        let path = format!("{FT_PATH}/{}/archive", encode_id(model_id)?);
        let request = RawRequest {
            method: reqwest::Method::POST,
            path,
            query: Vec::new(),
            headers: Vec::new(),
            body: RawBody::Empty,
            idempotency: Idempotency::Unsafe,
        };
        let resp = self.client.send(request, opts).await?;
        decode(&resp.body)
    }

    /// Unarchives one fine-tuned model (`DELETE
    /// /v1/fine_tuning/models/{id}/archive`, unsafe) and decodes the
    /// response as [`ArchiveModelResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `model_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn unarchive(
        &self,
        model_id: &str,
        opts: &RequestOptions,
    ) -> Result<ArchiveModelResponse, Error> {
        let path = format!("{FT_PATH}/{}/archive", encode_id(model_id)?);
        let resp = self.client.send(RawRequest::delete(path), opts).await?;
        decode(&resp.body)
    }
}

/// The query params of [`Models::list_with`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListModels {
    /// Filters the list by provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Filters the list by model id or name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// The body of [`Models::update`]: the new `name` and `description` of a
/// fine-tuned model; `None` fields are omitted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateModelRequest {
    /// The new display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The new description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of [`Models::delete`], decoded leniently.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteModelResponse {
    /// The deleted model's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"model"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Whether the model was deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of [`Models::archive`] and [`Models::unarchive`], decoded
/// leniently.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchiveModelResponse {
    /// The model's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"model"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Whether the model is archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of [`Models::list`], decoded leniently: a missing or `null`
/// field becomes its default, a present field of the wrong JSON type fails
/// the decode (except inside a [`ModelCard`], which falls back to
/// `Unknown`), and unknown fields are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelList {
    /// The object type (`"list"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The model cards, in wire order.
    #[serde(default, deserialize_with = "null_to_default")]
    pub data: Vec<ModelCard>,
    /// Every other field of the list.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One model card of a [`ModelList`], or the response of [`Models::get`]:
/// chosen by the card's `type` (`"base"`, `"fine-tuned"`); any other or
/// missing `type`, or a known type whose fields do not decode, becomes
/// [`ModelCard::Unknown`] holding the whole object, re-serialised unchanged.
/// Decoding never fails.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "the union's variants are inherently differently sized cards; boxing would change the public API"
)]
pub enum ModelCard {
    /// A base model card (`"type": "base"`).
    Base(BaseModelCard),
    /// A fine-tuned model card (`"type": "fine-tuned"`).
    FineTuned(FineTunedModelCard),
    /// Any other card, kept verbatim as the whole JSON object.
    Unknown(Value),
}

impl ModelCard {
    /// The card's id: the typed field for the known cards, the `id` string of
    /// the object for [`ModelCard::Unknown`], when present.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Base(card) => card.id.as_deref(),
            Self::FineTuned(card) => card.id.as_deref(),
            Self::Unknown(value) => value.get("id").and_then(Value::as_str),
        }
    }

    /// The card's `name` field, when present.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Base(card) => card.name.as_deref(),
            Self::FineTuned(card) => card.name.as_deref(),
            Self::Unknown(value) => value.get("name").and_then(Value::as_str),
        }
    }

    /// The dated model id this entry resolves to: its `name`, when `name` is
    /// either the entry's own `id` or listed among its `aliases`. Returns
    /// `None` when `name` is absent or is a display title outside the model's
    /// id group (for example, some audio models).
    #[must_use]
    pub fn resolved_id(&self) -> Option<&str> {
        let name = self.name()?;
        if self.id() == Some(name) {
            return Some(name);
        }
        let in_aliases = match self {
            Self::Base(card) => card.aliases.iter().any(|a| a == name),
            Self::FineTuned(card) => card.aliases.iter().any(|a| a == name),
            Self::Unknown(value) => value
                .get("aliases")
                .and_then(Value::as_array)
                .is_some_and(|arr| arr.iter().any(|a| a.as_str() == Some(name))),
        };
        in_aliases.then_some(name)
    }
}

impl Serialize for ModelCard {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (mut value, tag) = match self {
            Self::Base(card) => (
                serde_json::to_value(card).map_err(ser::Error::custom)?,
                "base",
            ),
            Self::FineTuned(card) => (
                serde_json::to_value(card).map_err(ser::Error::custom)?,
                "fine-tuned",
            ),
            Self::Unknown(value) => return value.serialize(serializer),
        };
        if let Value::Object(map) = &mut value {
            map.insert("type".to_owned(), Value::String(tag.to_owned()));
        }
        value.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ModelCard {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let tag = value.get("type").and_then(Value::as_str);
        let known = match tag {
            Some("base") => serde_json::from_value::<BaseModelCard>(value.clone())
                .ok()
                .map(Self::Base),
            Some("fine-tuned") => serde_json::from_value::<FineTunedModelCard>(value.clone())
                .ok()
                .map(Self::FineTuned),
            _ => None,
        };
        Ok(known.unwrap_or(Self::Unknown(value)))
    }
}

/// A base model card (`"type": "base"`), decoded leniently like every
/// response struct.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BaseModelCard {
    /// The model id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"model"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The UNIX timestamp of the model's creation, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    /// Who owns the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
    /// The model's capabilities.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<ModelCapabilities>,
    /// The model's display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The model's description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The maximum context length, in tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_context_length: Option<u64>,
    /// The most images one request may hold; null when the model takes no
    /// images or its limit is unknown.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_images: Nullable<u64>,
    /// The API-level `reasoning_effort` values this model accepts, ordered
    /// from lowest to highest; null when not applicable or unknown, empty
    /// when the model reasons without accepting `reasoning_effort`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reasoning_efforts: Nullable<Vec<String>>,
    /// The model's aliases.
    #[serde(default, deserialize_with = "null_to_default")]
    pub aliases: Vec<String>,
    /// The deprecation date, when the model is deprecated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecation: Option<String>,
    /// The model that replaces a deprecated one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecation_replacement_model: Option<String>,
    /// The default sampling temperature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model_temperature: Option<f64>,
    /// Whether the model is internal (not listed publicly).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    /// The name of the model used for billing.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub billing_model_name: Nullable<String>,
    /// The model's audio transcription capabilities.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub audio_transcription_capabilities: Nullable<AudioTranscriptionCapabilities>,
    /// The model's audio speech capabilities.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub audio_speech_capabilities: Nullable<AudioSpeechCapabilities>,
    /// The model's release date (ISO 8601 date).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub released_at: Nullable<String>,
    /// Every other field of the card.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A fine-tuned model card (`"type": "fine-tuned"`): the fields of
/// [`BaseModelCard`] plus the fine-tuning job's fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FineTunedModelCard {
    /// The model id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"model"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The UNIX timestamp of the model's creation, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    /// Who owns the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
    /// The model's capabilities.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<ModelCapabilities>,
    /// The model's display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The model's description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The maximum context length, in tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_context_length: Option<u64>,
    /// The model's aliases.
    #[serde(default, deserialize_with = "null_to_default")]
    pub aliases: Vec<String>,
    /// The deprecation date, when the model is deprecated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecation: Option<String>,
    /// The model that replaces a deprecated one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecation_replacement_model: Option<String>,
    /// The default sampling temperature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model_temperature: Option<f64>,
    /// The fine-tuning job that produced the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// The root model the job fine-tuned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Whether the model is archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// Every other field of the card.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The capabilities of a model card, decoded leniently like every response
/// struct.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelCapabilities {
    /// Whether the model supports chat completion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_chat: Option<bool>,
    /// Whether the model supports function calling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_calling: Option<bool>,
    /// Whether the model supports FIM completion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_fim: Option<bool>,
    /// Whether the model can be fine-tuned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fine_tuning: Option<bool>,
    /// Whether the model accepts images.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    /// Whether the model supports OCR.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ocr: Option<bool>,
    /// Whether the model supports classification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classification: Option<bool>,
    /// Whether the model supports moderation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moderation: Option<bool>,
    /// Whether the model supports embeddings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding: Option<bool>,
    /// Whether the model supports audio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    /// Whether the model supports audio transcription.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_transcription: Option<bool>,
    /// Whether the model supports realtime audio transcription.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_transcription_realtime: Option<bool>,
    /// Whether the model supports audio speech.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_speech: Option<bool>,
    /// Whether the model uses unified resources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unified_resources: Option<bool>,
    /// Whether the model supports reasoning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    /// Every other capability field.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The audio transcription capabilities of a base model card
/// (`AudioTranscriptionCapabilities`), decoded leniently.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioTranscriptionCapabilities {
    /// The transcription modes (for example `file`, `stream`).
    #[serde(default, deserialize_with = "null_to_default")]
    pub modes: Vec<String>,
    /// Whether the model supports speaker diarization.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diarization: Option<bool>,
    /// Whether the model supports context biasing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_bias: Option<bool>,
    /// Whether the model supports turn detection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_detection: Option<bool>,
    /// The timestamp granularities the model can emit.
    #[serde(default, deserialize_with = "null_to_default")]
    pub timestamp_granularities: Vec<String>,
    /// The languages the model transcribes.
    #[serde(default, deserialize_with = "null_to_default")]
    pub languages: Vec<String>,
    /// Whether the model transcribes multiple languages in one request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multi_language: Option<bool>,
    /// Every other capability field.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The audio speech capabilities of a base model card
/// (`AudioSpeechCapabilities`), decoded leniently.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSpeechCapabilities {
    /// The speech modes (for example `stream`).
    #[serde(default, deserialize_with = "null_to_default")]
    pub modes: Vec<String>,
    /// Whether the model follows spoken instructions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instruction: Option<bool>,
    /// Whether the model supports expressiveness controls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expressiveness: Option<bool>,
    /// Whether the model accepts phoneme hints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phoneme_hints: Option<bool>,
    /// The audio response formats the model can emit.
    #[serde(default, deserialize_with = "null_to_default")]
    pub response_formats: Vec<String>,
    /// Every other capability field.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Decodes a present `null` field as `T::default()` (a missing field already
/// falls back to `#[serde(default)]`).
fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
