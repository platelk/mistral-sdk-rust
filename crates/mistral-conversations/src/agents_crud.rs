//! Agent entity CRUD (`/v1/agents*`): create, list, get, update, delete,
//! version switching and version aliases, as exposed by the v1 agents API.
//!
//! The methods live on [`AgentsV1`](crate::AgentsV1) next to the agent
//! completions. Request bodies reuse [`CompletionArgs`] and
//! [`ConversationTool`](crate::ConversationTool); responses decode leniently
//! (every field optional, unmodelled keys kept in `extra` and re-serialised
//! unchanged).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::chat::GuardrailConfig;
use mistral_api::{Error, Nullable, RawRequest, RequestOptions};

use crate::agents_v1::AgentsV1;
use crate::id_segment;
use crate::request::{AgentVersion, CompletionArgs, ConversationTool};

/// The agents path, joined onto the client's base URL.
const PATH: &str = "/v1/agents";

/// The typed field names of [`CreateAgentRequest`]; an `extra` key naming
/// one of them collides with a typed field.
const CREATE_FIELDS: [&str; 10] = [
    "model",
    "name",
    "instructions",
    "tools",
    "completion_args",
    "guardrails",
    "description",
    "handoffs",
    "metadata",
    "version_message",
];

/// The typed field names of [`UpdateAgentRequest`].
const UPDATE_FIELDS: [&str; 11] = [
    "instructions",
    "tools",
    "completion_args",
    "guardrails",
    "model",
    "name",
    "description",
    "handoffs",
    "deployment_chat",
    "metadata",
    "version_message",
];

/// Where an agent was created: `"api"`, `"playground"` or
/// `"agent_builder_v1"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestSource {
    /// `"api"`.
    Api,
    /// `"playground"`.
    Playground,
    /// `"agent_builder_v1"`.
    AgentBuilderV1,
    /// Any other value, kept as is.
    Unknown(String),
}

impl RequestSource {
    fn as_str(&self) -> &str {
        match self {
            Self::Api => "api",
            Self::Playground => "playground",
            Self::AgentBuilderV1 => "agent_builder_v1",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for RequestSource {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RequestSource {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "api" => Self::Api,
            "playground" => Self::Playground,
            "agent_builder_v1" => Self::AgentBuilderV1,
            _ => Self::Unknown(value),
        })
    }
}

/// The body of `POST /v1/agents`: create an agent. `None`/`Absent` fields
/// are omitted from the wire body; `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateAgentRequest {
    /// The model the agent runs.
    pub model: String,
    /// The agent name.
    pub name: String,
    /// Instruction prompt the model will follow during the conversation.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// List of tools which are available to the model during the
    /// conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ConversationTool>>,
    /// White-listed arguments from the completion API.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_args: Option<CompletionArgs>,
    /// The guardrails to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<GuardrailConfig>>,
    /// The agent description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The agent ids this agent can hand off to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub handoffs: Nullable<Vec<String>>,
    /// Free-form metadata attached to the agent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The message recorded with the first version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub version_message: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateAgentRequest {
    /// A request to create an agent with `model` and `name` and every
    /// optional field absent.
    #[must_use]
    pub fn new(model: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            name: name.into(),
            instructions: Nullable::Absent,
            tools: None,
            completion_args: None,
            guardrails: Nullable::Absent,
            description: Nullable::Absent,
            handoffs: Nullable::Absent,
            metadata: Nullable::Absent,
            version_message: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v1/agents/{agent_id}`: update an agent. Every field
/// is optional; `None`/`Absent` fields are omitted from the wire body.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdateAgentRequest {
    /// Instruction prompt the model will follow during the conversation.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// List of tools which are available to the model during the
    /// conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ConversationTool>>,
    /// White-listed arguments from the completion API.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_args: Option<CompletionArgs>,
    /// The guardrails to apply.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<GuardrailConfig>>,
    /// The model the agent runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The agent name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The agent description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The agent ids this agent can hand off to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub handoffs: Nullable<Vec<String>>,
    /// Whether the agent is deployed for chat.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_chat: Nullable<bool>,
    /// Free-form metadata attached to the agent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The message recorded with the new version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub version_message: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The filters shared by `GET /v1/agents` and `GET /v1/agents/pages`; only
/// the set fields are sent, `sources` as repeated params and `metadata` as a
/// JSON-encoded query value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentListFilter {
    /// The number of agents per page.
    pub page_size: Option<u32>,
    /// Filter by chat deployment.
    pub deployment_chat: Option<bool>,
    /// Filter by creation source, sent as repeated `sources` params.
    pub sources: Option<Vec<RequestSource>>,
    /// Filter by agent name.
    pub name: Option<String>,
    /// Search agents by name or id.
    pub search: Option<String>,
    /// Filter by agent id.
    pub id: Option<String>,
    /// A metadata filter, sent as a JSON-encoded query value.
    pub metadata: Option<Map<String, Value>>,
}

/// The query of `GET /v1/agents` (deprecated in favour of
/// [`ListAgentsPages`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListAgents {
    /// The page number, 0-based.
    pub page: Option<u32>,
    /// The shared list filters.
    pub filter: AgentListFilter,
}

/// The query of `GET /v1/agents/pages` (cursor-paginated).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListAgentsPages {
    /// The opaque cursor from a previous response's `next_page_token`.
    pub page_token: Option<String>,
    /// The shared list filters.
    pub filter: AgentListFilter,
}

/// One agent entity (`object: "agent"`), as returned by `create`, `get`,
/// `update`, `update_version`, `get_version` and the list endpoints.
/// Decoding is lenient: every field is optional and unmodelled keys are kept
/// in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    /// The model the agent runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The agent name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The agent id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The current version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// Every version of the agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<i64>,
    /// The creation time, as an RFC 3339 string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time, as an RFC 3339 string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Whether the agent is deployed for chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deployment_chat: Option<bool>,
    /// Where the agent was created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Instruction prompt the model will follow during the conversation.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The tools available to the model during the conversation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ConversationTool>,
    /// White-listed arguments from the completion API.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_args: Option<CompletionArgs>,
    /// The guardrails applied to the agent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub guardrails: Nullable<Vec<GuardrailConfig>>,
    /// The agent description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The agent ids this agent can hand off to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub handoffs: Nullable<Vec<String>>,
    /// Free-form metadata attached to the agent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The object type (`"agent"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The owner id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub owner_id: Nullable<String>,
    /// The message recorded with the current version.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub version_message: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of `GET /v1/agents/pages` (`object: "list"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentListPage {
    /// The agents of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Agent>,
    /// The object type (`"list"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The opaque cursor for the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One version alias of an agent, as returned by the alias endpoints.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentAliasResponse {
    /// The alias label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// The version the alias points to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// The creation time, as an RFC 3339 string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time, as an RFC 3339 string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Serialises a request to the wire body, rejecting an `extra` key that
/// names a typed field of the request.
fn build_body<T: Serialize>(
    req: &T,
    extra: &Map<String, Value>,
    typed_fields: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed_fields.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The path of an agent-scoped endpoint.
fn agent_path(agent_id: &str, suffix: &str) -> Result<String, Error> {
    Ok(format!("{PATH}/{}/{suffix}", id_segment(agent_id)?))
}

/// Validates an alias label: non-empty.
fn alias_segment(alias: &str) -> Result<(), Error> {
    if alias.is_empty() {
        return Err(Error::InvalidConfig { field: "alias" });
    }
    Ok(())
}

/// Appends the shared [`AgentListFilter`] fields of `GET /v1/agents` and
/// `GET /v1/agents/pages` to `request`.
fn list_query(mut request: RawRequest, filter: &AgentListFilter) -> Result<RawRequest, Error> {
    if let Some(page_size) = filter.page_size {
        request = request.query("page_size", page_size.to_string());
    }
    if let Some(deployment_chat) = filter.deployment_chat {
        request = request.query("deployment_chat", deployment_chat.to_string());
    }
    if let Some(sources) = &filter.sources {
        for source in sources {
            request = request.query("sources", source.as_str());
        }
    }
    if let Some(name) = &filter.name {
        request = request.query("name", name);
    }
    if let Some(search) = &filter.search {
        request = request.query("search", search);
    }
    if let Some(id) = &filter.id {
        request = request.query("id", id);
    }
    if let Some(metadata) = &filter.metadata {
        let json = serde_json::to_string(metadata).map_err(|source| Error::Decode { source })?;
        request = request.query("metadata", json);
    }
    Ok(request)
}

/// The optional query of `GET /v1/agents/{agent_id}` (additive since
/// wave 10, plan seq 95385).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetAgentQuery {
    /// The version selector (Python `agent_version`, `Union[int, str]`).
    pub agent_version: Option<AgentVersion>,
}

/// The optional query of `GET /v1/agents/{agent_id}/versions` (additive
/// since wave 10, plan seq 95385).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListAgentVersionsQuery {
    /// The page number (Python `page`).
    pub page: Option<u32>,
    /// The page size (Python `page_size`).
    pub page_size: Option<u32>,
}

impl AgentsV1 {
    /// Creates an agent (`POST /v1/agents`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not a JSON object of the agent shape mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateAgentRequest,
        opts: &RequestOptions,
    ) -> Result<Agent, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_json(PATH, build_body(req, &req.extra, &CREATE_FIELDS)?),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists agent entities (`GET /v1/agents?page&page_size&...`).
    /// Deprecated upstream in favour of [`AgentsV1::list_pages`].
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not a JSON array of agents is [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListAgents,
        opts: &RequestOptions,
    ) -> Result<Vec<Agent>, Error> {
        let request = list_query(RawRequest::get(PATH), &query.filter)?;
        let request = match query.page {
            Some(page) => request.query("page", page.to_string()),
            None => request,
        };
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists one cursor-paginated page of agent entities (`GET
    /// /v1/agents/pages?page_size&...&page_token`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not a JSON object of the page shape is
    /// [`Error::Decode`].
    pub async fn list_pages(
        &self,
        query: &ListAgentsPages,
        opts: &RequestOptions,
    ) -> Result<AgentListPage, Error> {
        let mut request = list_query(RawRequest::get(format!("{PATH}/pages")), &query.filter)?;
        if let Some(page_token) = &query.page_token {
            request = request.query("page_token", page_token);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Retrieves one agent (`GET /v1/agents/{agent_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not a JSON object of the agent shape mapped to [`Error::Decode`].
    pub async fn get(&self, agent_id: &str, opts: &RequestOptions) -> Result<Agent, Error> {
        self.get_with(agent_id, &GetAgentQuery::default(), opts)
            .await
    }

    /// As in [`AgentsV1::get`], with the optional `agent_version` query
    /// parameter (additive since wave 10, plan seq 95385).
    ///
    /// # Errors
    ///
    /// As in [`AgentsV1::get`].
    pub async fn get_with(
        &self,
        agent_id: &str,
        query: &GetAgentQuery,
        opts: &RequestOptions,
    ) -> Result<Agent, Error> {
        let mut request = RawRequest::get(format!("{PATH}/{}", id_segment(agent_id)?));
        if let Some(version) = &query.agent_version {
            let rendered = match version {
                AgentVersion::Number(n) => n.to_string(),
                AgentVersion::Text(s) => s.clone(),
            };
            request = request.query("agent_version", rendered);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Updates one agent (`PATCH /v1/agents/{agent_id}`, unsafe).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, or an `extra`
    /// key of `req` naming a typed field, before any request; otherwise any
    /// [`Error`] of [`Client::send`](mistral_api::Client::send), with a 2xx
    /// body that is not a JSON object of the agent shape mapped to
    /// [`Error::Decode`].
    pub async fn update(
        &self,
        agent_id: &str,
        req: &UpdateAgentRequest,
        opts: &RequestOptions,
    ) -> Result<Agent, Error> {
        let response = self
            .client
            .send(
                RawRequest::patch_json(
                    format!("{PATH}/{}", id_segment(agent_id)?),
                    build_body(req, &req.extra, &UPDATE_FIELDS)?,
                ),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Deletes one agent (`DELETE /v1/agents/{agent_id}`, answered
    /// `204 No Content`). Unsafe: a 5xx or timeout is
    /// [`Error::Ambiguous`], never retried.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send).
    pub async fn delete(&self, agent_id: &str, opts: &RequestOptions) -> Result<(), Error> {
        self.client
            .send(
                RawRequest::delete(format!("{PATH}/{}", id_segment(agent_id)?)),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Switches the current version of an agent (`PATCH
    /// /v1/agents/{agent_id}/version?version=`, unsafe).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not a JSON object of the agent shape mapped to [`Error::Decode`].
    pub async fn update_version(
        &self,
        agent_id: &str,
        version: i64,
        opts: &RequestOptions,
    ) -> Result<Agent, Error> {
        let response = self
            .client
            .send(
                RawRequest::patch(agent_path(agent_id, "version")?)
                    .query("version", version.to_string()),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists every version of an agent (`GET
    /// /v1/agents/{agent_id}/versions`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send); a 2xx body that is not
    /// a JSON array of agents is [`Error::Decode`].
    pub async fn list_versions(
        &self,
        agent_id: &str,
        opts: &RequestOptions,
    ) -> Result<Vec<Agent>, Error> {
        self.list_versions_with(agent_id, &ListAgentVersionsQuery::default(), opts)
            .await
    }

    /// As in [`AgentsV1::list_versions`], with the optional `page`/
    /// `page_size` query parameters (additive since wave 10, plan seq
    /// 95385).
    ///
    /// # Errors
    ///
    /// As in [`AgentsV1::list_versions`].
    pub async fn list_versions_with(
        &self,
        agent_id: &str,
        query: &ListAgentVersionsQuery,
        opts: &RequestOptions,
    ) -> Result<Vec<Agent>, Error> {
        let mut request = RawRequest::get(agent_path(agent_id, "versions")?);
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Retrieves one version of an agent (`GET
    /// /v1/agents/{agent_id}/versions/{version}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not a JSON object of the agent shape mapped to [`Error::Decode`].
    pub async fn get_version(
        &self,
        agent_id: &str,
        version: i64,
        opts: &RequestOptions,
    ) -> Result<Agent, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(agent_path(agent_id, &format!("versions/{version}"))?),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Creates or updates a version alias (`PUT
    /// /v1/agents/{agent_id}/aliases?alias=&version=`, unsafe).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, or an empty
    /// alias, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not a JSON object of the alias shape mapped to [`Error::Decode`].
    pub async fn create_version_alias(
        &self,
        agent_id: &str,
        alias: &str,
        version: i64,
        opts: &RequestOptions,
    ) -> Result<AgentAliasResponse, Error> {
        alias_segment(alias)?;
        let response = self
            .client
            .send(
                RawRequest::put(agent_path(agent_id, "aliases")?)
                    .query("alias", alias)
                    .query("version", version.to_string()),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists all version aliases of an agent (`GET
    /// /v1/agents/{agent_id}/aliases`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send); a 2xx body that is not
    /// a JSON array of aliases is [`Error::Decode`].
    pub async fn list_version_aliases(
        &self,
        agent_id: &str,
        opts: &RequestOptions,
    ) -> Result<Vec<AgentAliasResponse>, Error> {
        let response = self
            .client
            .send(RawRequest::get(agent_path(agent_id, "aliases")?), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one version alias (`DELETE
    /// /v1/agents/{agent_id}/aliases?alias=`, answered `204 No Content`).
    /// Unsafe: a 5xx or timeout is [`Error::Ambiguous`], never retried.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, or an empty
    /// alias, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send).
    pub async fn delete_version_alias(
        &self,
        agent_id: &str,
        alias: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        alias_segment(alias)?;
        self.client
            .send(
                RawRequest::delete(agent_path(agent_id, "aliases")?).query("alias", alias),
                opts,
            )
            .await?;
        Ok(())
    }
}
