//! Moderations and classifications (`POST /v1/moderations`,
//! `POST /v1/classifications`) and their chat variants (`POST
//! /v1/chat/moderations`, `POST /v1/chat/classifications`), typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Classifiers::moderate`] sends one [`ModerationRequest`] and decodes the
//! response as [`ModerationResponse`]; [`Classifiers::classify`] sends one
//! [`ClassificationRequest`] and decodes the response as
//! [`ClassificationResponse`]; [`Classifiers::moderate_chat`] and
//! [`Classifiers::classify_chat`] take chat message lists instead of plain
//! text and reuse the same response types. Decoding is lenient: every field
//! is optional and unmodelled keys are kept in `extra` and re-serialised
//! unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::chat::Message;
use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of moderations.
const MODERATIONS_PATH: &str = "/v1/moderations";
/// The endpoint path of classifications.
const CLASSIFICATIONS_PATH: &str = "/v1/classifications";
/// The endpoint path of chat moderations.
const CHAT_MODERATIONS_PATH: &str = "/v1/chat/moderations";
/// The endpoint path of chat classifications.
const CHAT_CLASSIFICATIONS_PATH: &str = "/v1/chat/classifications";

/// The wire names of the typed fields of [`ModerationRequest`]; a top-level
/// `extra` key reusing one of them is rejected before any request.
const MODERATION_TYPED_KEYS: [&str; 4] = ["model", "input", "metadata", "queries"];
/// The wire names of the typed fields of [`ClassificationRequest`].
const CLASSIFICATION_TYPED_KEYS: [&str; 3] = ["model", "input", "metadata"];
/// The wire names of the typed fields of [`ChatModerationRequest`] and
/// [`ChatClassificationRequest`].
const CHAT_TYPED_KEYS: [&str; 2] = ["model", "input"];

impl Client {
    /// Returns the classifiers accessor.
    #[must_use]
    pub fn classifiers(&self) -> Classifiers<'_> {
        Classifiers { client: self }
    }
}

/// The typed accessor of the moderation and classification endpoints.
#[derive(Clone, Copy, Debug)]
pub struct Classifiers<'a> {
    client: &'a Client,
}

impl Classifiers<'_> {
    /// Runs one moderation (`POST /v1/moderations`, safe to retry).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request; otherwise any [`Error`]
    /// of [`Client::send`](crate::Client::send), with a 2xx body that is not
    /// a JSON object mapped to [`Error::Decode`].
    pub async fn moderate(
        &self,
        req: &ModerationRequest,
        opts: &RequestOptions,
    ) -> Result<ModerationResponse, Error> {
        for key in MODERATION_TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(MODERATIONS_PATH, body), opts)
            .await?;
        serde_json::from_slice(&response.body).map_err(|source| Error::Decode { source })
    }

    /// Runs one classification (`POST /v1/classifications`, safe to retry).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request; otherwise any [`Error`]
    /// of [`Client::send`](crate::Client::send), with a 2xx body that is not
    /// a JSON object mapped to [`Error::Decode`].
    pub async fn classify(
        &self,
        req: &ClassificationRequest,
        opts: &RequestOptions,
    ) -> Result<ClassificationResponse, Error> {
        for key in CLASSIFICATION_TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(CLASSIFICATIONS_PATH, body), opts)
            .await?;
        serde_json::from_slice(&response.body).map_err(|source| Error::Decode { source })
    }

    /// Runs one chat moderation (`POST /v1/chat/moderations`, safe to
    /// retry): the `input` is a chat message list (or a batch of them)
    /// instead of plain text.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request; otherwise any [`Error`]
    /// of [`Client::send`](crate::Client::send), with a 2xx body that is not
    /// a JSON object mapped to [`Error::Decode`].
    pub async fn moderate_chat(
        &self,
        req: &ChatModerationRequest,
        opts: &RequestOptions,
    ) -> Result<ModerationResponse, Error> {
        for key in CHAT_TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(CHAT_MODERATIONS_PATH, body), opts)
            .await?;
        serde_json::from_slice(&response.body).map_err(|source| Error::Decode { source })
    }

    /// Runs one chat classification (`POST /v1/chat/classifications`, safe
    /// to retry): the `input` is one chat (`{"messages": [...]}`) or a list
    /// of them instead of plain text.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request; otherwise any [`Error`]
    /// of [`Client::send`](crate::Client::send), with a 2xx body that is not
    /// a JSON object mapped to [`Error::Decode`].
    pub async fn classify_chat(
        &self,
        req: &ChatClassificationRequest,
        opts: &RequestOptions,
    ) -> Result<ClassificationResponse, Error> {
        for key in CHAT_TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(CHAT_CLASSIFICATIONS_PATH, body), opts)
            .await?;
        serde_json::from_slice(&response.body).map_err(|source| Error::Decode { source })
    }
}

/// One content chunk of a moderation input (`ModerationContentChunk`): a
/// text chunk (`{"type":"text","text":..}`) or an image-url chunk
/// (`{"type":"image_url","image_url":..}`). Decoding is lenient: an
/// unknown chunk type is kept in `kind` and every unmodelled member in
/// `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModerationContentChunk {
    /// The chunk type: `"text"` or `"image_url"`; any other value is kept.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The text of a text chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The image url of an image-url chunk: a plain URL/data-URI string or
    /// an object with `url` and an optional `detail` — passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<Value>,
    /// Every other member of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ModerationContentChunk {
    /// Builds a text chunk.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            kind: Some("text".to_owned()),
            text: Some(text.into()),
            image_url: None,
            extra: Map::new(),
        }
    }

    /// Builds an image-url chunk from a plain URL or data-URI string.
    #[must_use]
    pub fn image_url(url: impl Into<String>) -> Self {
        Self {
            kind: Some("image_url".to_owned()),
            text: None,
            image_url: Some(Value::String(url.into())),
            extra: Map::new(),
        }
    }
}

/// The text or content chunks to moderate or classify: one string, a list
/// of strings, or — for `POST /v1/moderations` only, upstream
/// `ClassificationRequest` inputs stay text-only — content chunks, one
/// list or a batch of lists. Sent under the wire key `input`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClassifierInput {
    /// One text.
    One(String),
    /// Many texts.
    Many(Vec<String>),
    /// One list of content chunks (moderations only upstream).
    Chunks(Vec<ModerationContentChunk>),
    /// A batch of content-chunk lists (moderations only upstream).
    ChunkBatches(Vec<Vec<ModerationContentChunk>>),
}

/// A request of `POST /v1/moderations`. `None`/`Absent` fields are omitted
/// from the wire body; `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModerationRequest {
    /// The model id, e.g. `mistral-moderation-latest`.
    pub model: String,
    /// The text to moderate, sent as `input`.
    #[serde(rename = "input")]
    pub inputs: ClassifierInput,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// Named moderation queries to evaluate.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub queries: Nullable<std::collections::BTreeMap<String, String>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ModerationRequest {
    /// Builds a request for `model` on `inputs` with every optional field
    /// absent.
    #[must_use]
    pub fn new(model: impl Into<String>, inputs: ClassifierInput) -> Self {
        Self {
            model: model.into(),
            inputs,
            metadata: Nullable::Absent,
            queries: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// A request of `POST /v1/classifications`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClassificationRequest {
    /// The model id.
    pub model: String,
    /// The text to classify, sent as `input`.
    #[serde(rename = "input")]
    pub inputs: ClassifierInput,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ClassificationRequest {
    /// Builds a request for `model` on `inputs` with every optional field
    /// absent.
    #[must_use]
    pub fn new(model: impl Into<String>, inputs: ClassifierInput) -> Self {
        Self {
            model: model.into(),
            inputs,
            metadata: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The chat to moderate in `POST /v1/chat/moderations`: one message list or
/// a batch of message lists. Sent under the wire key `input`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChatModerationInput {
    /// One chat: a list of messages.
    Chat(Vec<Message>),
    /// A batch of chats.
    Batch(Vec<Vec<Message>>),
}

/// A request of `POST /v1/chat/moderations`. `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChatModerationRequest {
    /// The model id, e.g. `mistral-moderation-latest`.
    pub model: String,
    /// The chat to moderate, sent as `input`.
    #[serde(rename = "input")]
    pub inputs: ChatModerationInput,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ChatModerationRequest {
    /// Builds a request for `model` on `inputs` with `extra` empty.
    #[must_use]
    pub fn new(model: impl Into<String>, inputs: ChatModerationInput) -> Self {
        Self {
            model: model.into(),
            inputs,
            extra: Map::new(),
        }
    }
}

/// One chat to classify in `POST /v1/chat/classifications`:
/// `{"messages": [...]}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstructRequest {
    /// The messages of the chat.
    pub messages: Vec<Message>,
    /// Every other field of the chat.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The chat to classify in `POST /v1/chat/classifications`: one chat or a
/// list of chats. Sent under the wire key `input`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChatClassificationInput {
    /// One chat.
    One(InstructRequest),
    /// Many chats.
    Many(Vec<InstructRequest>),
}

/// A request of `POST /v1/chat/classifications`. `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChatClassificationRequest {
    /// The model id.
    pub model: String,
    /// The chat to classify, sent as `input`.
    #[serde(rename = "input")]
    pub input: ChatClassificationInput,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ChatClassificationRequest {
    /// Builds a request for `model` on `input` with `extra` empty.
    #[must_use]
    pub fn new(model: impl Into<String>, input: ChatClassificationInput) -> Self {
        Self {
            model: model.into(),
            input,
            extra: Map::new(),
        }
    }
}

/// The response of `POST /v1/moderations`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModerationResponse {
    /// The response id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The model that ran the moderation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// One result per input, in input order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ModerationObject>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One moderation result: the category flags and scores.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModerationObject {
    /// The category flags, e.g. `{"sexual": false, "hate": false}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<std::collections::BTreeMap<String, bool>>,
    /// The category scores.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_scores: Option<std::collections::BTreeMap<String, f64>>,
    /// Every other field of the result.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/classifications`: one result per input, each a
/// map of target name to its scores.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClassificationResponse {
    /// The response id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The model that ran the classification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// One result per input, in input order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<std::collections::BTreeMap<String, ClassificationTargetResult>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The scores of one classification target.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClassificationTargetResult {
    /// The score per class label.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub scores: std::collections::BTreeMap<String, f64>,
    /// Every other field of the target result.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
