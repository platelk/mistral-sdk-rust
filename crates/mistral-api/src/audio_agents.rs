//! Audio agents (`/v1/audio/agents*`): list/create/get/update/delete of
//! saved voice agents, their versions and their sessions. Typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The agent `configuration` (LLM/TTS/STT/turn
//! pipeline, tool unions, telephony bridge metadata) is passthrough JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v1/audio/agents` path prefix.
const PATH: &str = "/v1/audio/agents";

/// The wire names of the typed fields of [`AudioAgentCreateRequest`] and
/// [`AudioAgentUpdateRequest`].
const AGENT_TYPED_KEYS: [&str; 3] = ["name", "configuration", "description"];

impl Client {
    /// Returns the audio-agents accessor.
    #[must_use]
    pub fn audio_agents(&self) -> AudioAgents<'_> {
        AudioAgents { client: self }
    }
}

/// The typed accessor of `/v1/audio/agents*`.
#[derive(Clone, Copy, Debug)]
pub struct AudioAgents<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`; an empty body decodes as the
/// default.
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

/// Appends a nullable query pair: `Value` sends the value, `Null` sends an
/// empty value, `Absent` sends nothing.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Null => request.query(key, String::new()),
        Nullable::Absent => request,
    }
}

/// The query of `GET /v1/audio/agents` (`ListAgentsV1AudioAgentsGetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListAudioAgentsQuery {
    /// Maximum number of agents to return (default 10 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// Cursor returned as `next_page_token` by the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub page_token: Nullable<String>,
    /// Substring match on the agent name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub search: Nullable<String>,
}

/// The query of `GET /v1/audio/agents/{agent_id}`
/// (`GetAgentV1AudioAgentsAgentIDGetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GetAudioAgentQuery {
    /// The version to return (absent = latest).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub version: Nullable<i64>,
}

/// The query of `GET .../versions` and `GET .../sessions`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AgentPageQuery {
    /// Maximum number of entries to return (default 10 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// Cursor returned as `next_page_token` by the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub page_token: Nullable<String>,
}

/// The body of `POST /v1/audio/agents` (`AudioAgentCreateRequest`); the
/// `configuration` (pipeline + tool unions) is passthrough JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioAgentCreateRequest {
    /// The agent name.
    pub name: String,
    /// The agent configuration, passthrough JSON.
    pub configuration: Value,
    /// The agent description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudioAgentCreateRequest {
    /// Builds a create request with `name` and `configuration`.
    #[must_use]
    pub fn new(name: impl Into<String>, configuration: Value) -> Self {
        Self {
            name: name.into(),
            configuration,
            description: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PUT /v1/audio/agents/{agent_id}`
/// (`AudioAgentUpdateRequest`); same shape as the create body.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioAgentUpdateRequest {
    /// The agent name.
    pub name: String,
    /// The agent configuration, passthrough JSON.
    pub configuration: Value,
    /// The agent description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudioAgentUpdateRequest {
    /// Builds an update request with `name` and `configuration`.
    #[must_use]
    pub fn new(name: impl Into<String>, configuration: Value) -> Self {
        Self {
            name: name.into(),
            configuration,
            description: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// One audio agent (`AudioAgentResponse`); also the item of the versions
/// page. The `configuration` is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioAgentResponse {
    /// The agent id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The owner id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The agent name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The agent description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The agent version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub version: Nullable<i64>,
    /// The agent configuration, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub configuration: Nullable<Value>,
    /// Every other field of the agent.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudioAgentResponse {
    /// The passthrough `configuration.stt` decoded as a typed
    /// [`AudioSttConfig`](crate::audio_config::AudioSttConfig), or `None`
    /// when the configuration is absent, null, not an object, lacks `stt`,
    /// or the subtree fails to decode. The raw passthrough JSON stays
    /// available in [`AudioAgentResponse::configuration`]; unmodelled keys
    /// are kept in the decoded model's `extra`.
    #[must_use]
    pub fn stt_config(&self) -> Option<crate::audio_config::AudioSttConfig> {
        crate::audio_config::decode_configuration_field(&self.configuration, "stt")
    }

    /// The passthrough `configuration.turn` decoded as a typed
    /// [`AudioTurnConfig`](crate::audio_config::AudioTurnConfig), or `None`
    /// under the same conditions as [`AudioAgentResponse::stt_config`].
    #[must_use]
    pub fn turn_config(&self) -> Option<crate::audio_config::AudioTurnConfig> {
        crate::audio_config::decode_configuration_field(&self.configuration, "turn")
    }

    /// The passthrough `configuration.tools` decoded as the typed
    /// response-side tool union
    /// [`AudioAgentConfigurationResponseConfigTool`](crate::audio_config::AudioAgentConfigurationResponseConfigTool),
    /// or `None` under the same conditions as
    /// [`AudioAgentResponse::stt_config`].
    #[must_use]
    pub fn tools(
        &self,
    ) -> Option<Vec<crate::audio_config::AudioAgentConfigurationResponseConfigTool>> {
        crate::audio_config::decode_configuration_field(&self.configuration, "tools")
    }
}

/// The response of `GET /v1/audio/agents` and `GET .../versions`
/// (`AudioAgentListPage`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioAgentListPage {
    /// The agents (or versions) of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<AudioAgentResponse>,
    /// The cursor of the next page (null on the last page).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Contact metadata recorded when Amazon Connect starts a session
/// (`AmazonConnectContact`). Decoding is lenient: every field is optional
/// and unmodelled keys are kept in `extra` and re-serialised unchanged.
/// Upstream requires `context_id`; like every response field of this crate
/// it stays optional here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AmazonConnectContact {
    /// Amazon Connect session context ID (required upstream).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_id: Option<String>,
    /// The wire type (`amazon_connect`).
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// The Amazon Connect instance ARN.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instance_arn: Nullable<String>,
    /// The Amazon Connect instance ID.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instance_id: Nullable<String>,
    /// The contact ARN.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub contact_arn: Nullable<String>,
    /// The contact ID.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub contact_id: Nullable<String>,
    /// The channel.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub channel: Nullable<String>,
    /// Deprecated upstream: no longer recorded, always null.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub caller_number: Nullable<String>,
    /// Deprecated upstream: no longer recorded, always null.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub called_number: Nullable<String>,
    /// Every other field of the contact.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One audio-agent session summary (`AudioAgentSessionSummary`); the
/// telephony bridge metadata is passthrough JSON, decoded on demand as a
/// typed [`AmazonConnectContact`] via
/// [`AudioAgentSessionSummary::amazon_connect_contact`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioAgentSessionSummary {
    /// The session id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The agent id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// When the first participant joined (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub started_at: Nullable<String>,
    /// The session duration in seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub duration: Nullable<i64>,
    /// The phone number id, when the session came in over telephony.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub phone_number_id: Nullable<String>,
    /// The bridge metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub bridge_metadata: Nullable<Value>,
    /// Every other field of the session.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudioAgentSessionSummary {
    /// The bridge metadata decoded as a typed [`AmazonConnectContact`]
    /// (upstream types `bridge_metadata` as
    /// `OptionalNullable[AmazonConnectContact]`), or `None` when the field is
    /// absent, null, or not a JSON object. The raw passthrough JSON stays
    /// available in [`AudioAgentSessionSummary::bridge_metadata`]; unmodelled
    /// contact keys are kept in [`AmazonConnectContact::extra`].
    #[must_use]
    pub fn amazon_connect_contact(&self) -> Option<AmazonConnectContact> {
        match &self.bridge_metadata {
            Nullable::Value(value) => serde_json::from_value(value.clone()).ok(),
            Nullable::Absent | Nullable::Null => None,
        }
    }
}

/// The response of `GET .../sessions` (`AudioAgentSessionListPage`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioAgentSessionListPage {
    /// The sessions of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<AudioAgentSessionSummary>,
    /// The cursor of the next page (null on the last page).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl AudioAgents<'_> {
    /// Lists the audio agents (`GET /v1/audio/agents`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the page shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListAudioAgentsQuery,
        opts: &RequestOptions,
    ) -> Result<AudioAgentListPage, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "page_token", &query.page_token);
        request = nullable_query(request, "search", &query.search);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one audio agent (`POST /v1/audio/agents`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`AudioAgents::list`].
    pub async fn create(
        &self,
        req: &AudioAgentCreateRequest,
        opts: &RequestOptions,
    ) -> Result<AudioAgentResponse, Error> {
        let body = build_body(req, &req.extra, &AGENT_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one audio agent (`GET /v1/audio/agents/{agent_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `agent_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`AudioAgents::list`].
    pub async fn get(
        &self,
        agent_id: &str,
        query: &GetAudioAgentQuery,
        opts: &RequestOptions,
    ) -> Result<AudioAgentResponse, Error> {
        let id = encode_segment(agent_id, "agent_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}"));
        request = nullable_query(request, "version", &query.version);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Updates one audio agent (`PUT /v1/audio/agents/{agent_id}`).
    ///
    /// # Errors
    ///
    /// As in [`AudioAgents::create`], plus [`Error::InvalidConfig`] for an
    /// empty/`.`/`..` `agent_id`.
    pub async fn update(
        &self,
        agent_id: &str,
        req: &AudioAgentUpdateRequest,
        opts: &RequestOptions,
    ) -> Result<AudioAgentResponse, Error> {
        let id = encode_segment(agent_id, "agent_id")?;
        let body = build_body(req, &req.extra, &AGENT_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{id}"));
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deletes one audio agent (`DELETE /v1/audio/agents/{agent_id}`,
    /// `204` with an empty body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `agent_id` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send).
    pub async fn delete(&self, agent_id: &str, opts: &RequestOptions) -> Result<(), Error> {
        let id = encode_segment(agent_id, "agent_id")?;
        self.client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        Ok(())
    }

    /// Lists the versions of one audio agent (`GET
    /// /v1/audio/agents/{agent_id}/versions`); each version is an
    /// [`AudioAgentResponse`] carrying its `version`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `agent_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`AudioAgents::list`].
    pub async fn list_versions(
        &self,
        agent_id: &str,
        query: &AgentPageQuery,
        opts: &RequestOptions,
    ) -> Result<AudioAgentListPage, Error> {
        let id = encode_segment(agent_id, "agent_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/versions"));
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "page_token", &query.page_token);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the sessions of one audio agent (`GET
    /// /v1/audio/agents/{agent_id}/sessions`).
    ///
    /// # Errors
    ///
    /// As in [`AudioAgents::list_versions`].
    pub async fn list_sessions(
        &self,
        agent_id: &str,
        query: &AgentPageQuery,
        opts: &RequestOptions,
    ) -> Result<AudioAgentSessionListPage, Error> {
        let id = encode_segment(agent_id, "agent_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/sessions"));
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "page_token", &query.page_token);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
