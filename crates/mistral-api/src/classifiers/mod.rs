//! Moderations and classifications (`POST /v1/moderations`,
//! `POST /v1/classifications`), typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Classifiers::moderate`] sends one [`ModerationRequest`] and decodes the
//! response as [`ModerationResponse`]; [`Classifiers::classify`] sends one
//! [`ClassificationRequest`] and decodes the response as
//! [`ClassificationResponse`]. Decoding is lenient: every field is optional
//! and unmodelled keys are kept in `extra` and re-serialised unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of moderations.
const MODERATIONS_PATH: &str = "/v1/moderations";
/// The endpoint path of classifications.
const CLASSIFICATIONS_PATH: &str = "/v1/classifications";

/// The wire names of the typed fields of [`ModerationRequest`]; a top-level
/// `extra` key reusing one of them is rejected before any request.
const MODERATION_TYPED_KEYS: [&str; 4] = ["model", "input", "metadata", "queries"];
/// The wire names of the typed fields of [`ClassificationRequest`].
const CLASSIFICATION_TYPED_KEYS: [&str; 3] = ["model", "input", "metadata"];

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
}

/// The text to moderate or classify: one string or a list of strings. Sent
/// under the wire key `input`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClassifierInput {
    /// One text.
    One(String),
    /// Many texts.
    Many(Vec<String>),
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
