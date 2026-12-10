//! The agent CRUD endpoints of the Agents API v2, under
//! `{base_url}/v2/agents/agents`: create, list, get one by id, get one by
//! name, delete.
//!
//! [`AgentsApi`] is the typed accessor returned by
//! [`Agents::agents`](crate::Agents::agents). Every method goes through
//! [`Client::send`](mistral_api::Client::send), so bearer auth, retries and
//! the [`Error`] mapping come from the transport: the GETs are safe and
//! retried on 5xx/429, while `create` and `delete` are unsafe, so a 5xx or a
//! timeout is [`Error::Ambiguous`]. Agent ids and names are inserted as one
//! percent-encoded path segment; an empty, `.` or `..` value is
//! [`Error::InvalidConfig`] before any request.

mod request;
mod response;

pub use request::{CreateAgent, ListAgents, RegisterAgent};
pub use response::{
    AgentDetail, AgentLiveSessionCount, AgentPage, AgentSource, AgentSummary, ManagedAgent,
    RegisteredAgent,
};

use mistral_api::{Client, Error, Idempotency, RawRequest, RequestOptions};

use crate::sessions::id_segment;

/// The agents path, joined onto the client's base URL.
const PATH: &str = "/v2/agents/agents";

/// Validates `value` like a session id and returns its percent-encoded path
/// segment, reporting `field` as the offending config field.
fn segment(value: &str, field: &'static str) -> Result<String, Error> {
    id_segment(value).map_err(|_| Error::InvalidConfig { field })
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The agent CRUD accessor, owning a clone of the [`Client`].
#[allow(clippy::module_name_repetitions)]
#[derive(Clone, Debug)]
pub struct AgentsApi {
    client: Client,
}

impl AgentsApi {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }

    /// Creates an agent (`POST /v2/agents/agents`). Unsafe: a 5xx or a
    /// timeout is [`Error::Ambiguous`], one request, never retried.
    ///
    /// The body carries the set fields only: `None`, an empty `Vec` and a
    /// `Some(Value::Null)` are omitted, never sent as a JSON `null`; the
    /// `extra` entries are sent verbatim. An `extra` key that names a typed
    /// field of [`CreateAgent`] is [`Error::InvalidConfig`] before any
    /// request.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an `extra` collision, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn create(&self, req: &CreateAgent) -> Result<ManagedAgent, Error> {
        let request = RawRequest::post_json(PATH, req.body()?).idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Lists agents (`GET /v2/agents/agents?limit&cursor`); only the set
    /// query fields are sent, `limit` as a decimal. Safe.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not JSON, or not an object of the response shape, is
    /// [`Error::Decode`].
    pub async fn list(&self, query: &ListAgents) -> Result<AgentPage, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        if let Some(cursor) = &query.cursor {
            request = request.query("cursor", cursor.as_str());
        }
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Gets one agent (`GET /v2/agents/agents/{id}`). Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn get(&self, id: &str) -> Result<AgentDetail, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{}", id_segment(id)?)),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one agent by name (`GET /v2/agents/agents/by-name/{name}`).
    /// Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` name, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn get_by_name(&self, name: &str) -> Result<AgentDetail, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/by-name/{}", segment(name, "name")?)),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Deletes one agent (`DELETE /v2/agents/agents/{id}`). Unsafe: a 5xx or
    /// a timeout is [`Error::Ambiguous`], one request, never retried.
    ///
    /// The call returns `()` and ignores the 2xx body whatever it is (empty,
    /// JSON or not JSON); a 2xx body over the client's body cap is
    /// [`Error::BodyTooLarge`], passed through like every other transport
    /// error.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send).
    pub async fn delete(&self, id: &str) -> Result<(), Error> {
        self.client
            .send(
                RawRequest::delete(format!("{PATH}/{}", id_segment(id)?)),
                &RequestOptions::default(),
            )
            .await?;
        Ok(())
    }

    /// Registers a self-hosted worker's agent (`POST
    /// /v2/agents/agents/register`, answered 201). Unsafe: a 5xx or a
    /// timeout is [`Error::Ambiguous`], one request, never retried.
    ///
    /// The body carries the set fields only: `None`, an empty `Vec` and a
    /// `Some(Value::Null)` are omitted, never sent as a JSON `null`; the
    /// `extra` entries are sent verbatim. An `extra` key that names a typed
    /// field of [`RegisterAgent`] is [`Error::InvalidConfig`] before any
    /// request.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an `extra` collision, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn register(&self, req: &RegisterAgent) -> Result<RegisteredAgent, Error> {
        let request = RawRequest::post_json(format!("{PATH}/register"), req.body()?)
            .idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Counts the live sessions of one agent (`GET
    /// /v2/agents/agents/{agent_id}/live-session-count`): the RUNNING and
    /// WAITING root sessions that shutting the agent down stops. Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn live_session_count(&self, id: &str) -> Result<AgentLiveSessionCount, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{}/live-session-count", id_segment(id)?)),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }
}
