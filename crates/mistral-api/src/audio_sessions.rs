//! Audio sessions (`POST /v1/audio/sessions`, `GET|PATCH|DELETE
//! /v1/audio/sessions/{session_id}`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The llm/tts/stt/turn configs and tools are
//! passthrough JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the audio sessions API.
const PATH: &str = "/v1/audio/sessions";

/// The wire names of the typed fields of [`CreateSessionRequest`].
const CREATE_TYPED_KEYS: [&str; 10] = [
    "llm",
    "tts",
    "stt",
    "turn",
    "instructions",
    "tools",
    "welcome_message",
    "agent_id",
    "agent_version",
    "worker_name",
];

/// The wire names of the typed fields of [`UpdateSessionRequest`].
const UPDATE_TYPED_KEYS: [&str; 4] = ["instructions", "tools", "turn", "stt"];

impl Client {
    /// Returns the audio sessions accessor.
    #[must_use]
    pub fn audio_sessions(&self) -> AudioSessions<'_> {
        AudioSessions { client: self }
    }
}

/// The typed accessor of `/v1/audio/sessions*`.
#[derive(Clone, Copy, Debug)]
pub struct AudioSessions<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`; an empty (204) body decodes
/// as `T::default()`.
fn decode<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> Result<T, Error> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str, field: &'static str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig { field });
    }
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    Ok(out)
}

/// Serialises a request body, rejecting an `extra` key that names a typed
/// field of the request.
fn build_body<T: Serialize>(
    req: &T,
    extra: &Map<String, Value>,
    typed: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// The body of `POST /v1/audio/sessions` (`AudioSessionCreateRequest`);
/// the llm/tts/stt/turn configs and tools are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateSessionRequest {
    /// The LLM config, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm: Option<Value>,
    /// The TTS config, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tts: Option<Value>,
    /// The STT config, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stt: Option<Value>,
    /// The turn-detection config, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<Value>,
    /// The session instructions.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The session tools, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tools: Nullable<Vec<Value>>,
    /// The welcome message.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub welcome_message: Nullable<String>,
    /// The agent id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The agent version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_version: Nullable<i64>,
    /// The worker name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub worker_name: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/audio/sessions`
/// (`AudioSessionCreateResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateSessionResponse {
    /// The session id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The participant token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub participant_token: Option<String>,
    /// The server URL of the realtime session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_url: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The expiry time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One audio session (`AudioSessionResponse` /
/// `AudioSessionUpdateResponse`); the deep fields are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSession {
    /// The session id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The session status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The number of participants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_participants: Option<i64>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Every other field of the session.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PATCH /v1/audio/sessions/{session_id}`
/// (`AudioSessionUpdateRequest`); tools/turn/stt are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateSessionRequest {
    /// The new session instructions.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The new session tools, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tools: Nullable<Vec<Value>>,
    /// The new turn-detection config, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub turn: Nullable<Value>,
    /// The new STT config, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub stt: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudioSessions<'_> {
    /// Creates an audio session (`POST /v1/audio/sessions`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the create response shape mapped to
    /// [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateSessionRequest,
        opts: &RequestOptions,
    ) -> Result<CreateSessionResponse, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one audio session (`GET /v1/audio/sessions/{session_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `session_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`AudioSessions::create`].
    pub async fn get(
        &self,
        session_id: &str,
        opts: &RequestOptions,
    ) -> Result<AudioSession, Error> {
        let id = encode_segment(session_id, "session_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one audio session (`PATCH /v1/audio/sessions/{session_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `session_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`AudioSessions::create`].
    pub async fn update(
        &self,
        session_id: &str,
        req: &UpdateSessionRequest,
        opts: &RequestOptions,
    ) -> Result<AudioSession, Error> {
        let id = encode_segment(session_id, "session_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Closes one audio session (`DELETE /v1/audio/sessions/{session_id}`);
    /// the API answers `204` with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `session_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`AudioSessions::create`].
    pub async fn close(&self, session_id: &str, opts: &RequestOptions) -> Result<Value, Error> {
        let id = encode_segment(session_id, "session_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }
}

impl AudioSessions<'_> {
    /// Closes one audio session (`POST
    /// /v1/audio/sessions/{session_id}/close`, `204` with an empty body;
    /// the non-deprecated replacement of the `DELETE` close). Closing a
    /// closed session succeeds.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `session_id` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send).
    pub async fn close_session(
        &self,
        session_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(session_id, "session_id")?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/close"), Value::Null);
        request.body = crate::RawBody::Empty;
        self.client.send(request, opts).await?;
        Ok(())
    }
}
