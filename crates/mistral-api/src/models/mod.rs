//! Models (`GET /v1/models`, `GET /v1/models/{id}`), typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Client::models`] returns the typed accessor [`Models`]: [`Models::list`]
//! decodes the response leniently as [`ModelList`] and [`Models::get`] as
//! [`ModelCard`], the open union of [`BaseModelCard`],
//! [`FineTunedModelCard`] and `Unknown` chosen by the card's `type`.

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser};
use serde_json::{Map, Value};

use crate::files::encode_id;
use crate::{Client, Error, RawRequest, RequestOptions};

/// The endpoint path of the models API.
const PATH: &str = "/v1/models";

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
        let resp = self.client.send(RawRequest::get(PATH), opts).await?;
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
    /// Whether the model supports audio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    /// Whether the model supports reasoning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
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
