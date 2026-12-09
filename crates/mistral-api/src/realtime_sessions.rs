//! Realtime client sessions (`POST /v1/client/sessions`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v1/client/sessions` path.
const PATH: &str = "/v1/client/sessions";

/// The wire names of the typed fields of [`CreateSessionRequest`].
const CREATE_TYPED_KEYS: [&str; 4] = ["model", "purpose", "ttl_seconds", "metadata"];

impl Client {
    /// Returns the realtime-sessions accessor.
    #[must_use]
    pub fn realtime_sessions(&self) -> RealtimeSessions<'_> {
        RealtimeSessions { client: self }
    }
}

/// The typed accessor of `/v1/client/sessions`.
#[derive(Clone, Copy, Debug)]
pub struct RealtimeSessions<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The body of `POST /v1/client/sessions` (`Body` /
/// `CreateRealtimeSessionRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateSessionRequest {
    /// The model the session is for.
    pub model: String,
    /// The session purpose; always `"realtime"` on the wire.
    #[serde(default = "default_purpose")]
    pub purpose: String,
    /// The time-to-live in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub ttl_seconds: Nullable<i64>,
    /// Session metadata.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The default `purpose` wire value.
fn default_purpose() -> String {
    "realtime".to_owned()
}

impl CreateSessionRequest {
    /// Builds a create-session request with `model`.
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            purpose: default_purpose(),
            ttl_seconds: Nullable::Absent,
            metadata: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The client secret of a session (`ClientSecret`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClientSecret {
    /// The secret value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The expiry time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expires_at: Nullable<String>,
    /// Every other field of the secret.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/client/sessions` (`201`,
/// `CreateRealtimeSessionResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// The session purpose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// The expiry time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expires_at: Nullable<String>,
    /// The client secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<ClientSecret>,
    /// The object type; always `"client.session"` on the wire.
    #[serde(rename = "object", skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl RealtimeSessions<'_> {
    /// Creates a realtime client session (`POST /v1/client/sessions`,
    /// `201`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the session shape mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateSessionRequest,
        opts: &RequestOptions,
    ) -> Result<Session, Error> {
        if req
            .extra
            .keys()
            .any(|key| CREATE_TYPED_KEYS.contains(&key.as_str()))
        {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }
}
