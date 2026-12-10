//! The response types of the agent CRUD endpoints. All are lenient: the id
//! is a `String` that decodes to an empty string when missing or `null`,
//! every other field is an `Option` or a container with a default, so a
//! missing or `null` field never fails decoding while a present field of
//! the wrong type is a decode error; unknown fields are kept in `extra`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Deserializes a `#[serde(default)]` field, mapping a JSON `null` to the
/// default as well: a missing field is handled by `#[serde(default)]`
/// itself, a present `null` becomes `None` here and so the default.
fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// The response of `POST /v2/agents/agents`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ManagedAgent {
    /// The agent id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub agent_id: String,
    /// The name of the agent.
    pub agent_name: Option<String>,
    /// The service id of the agent's deployment.
    pub service_id: Option<String>,
    /// The chat URL of the agent.
    pub chat_url: Option<String>,
    /// The console URL of the agent.
    pub console_url: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One agent as `GET /v2/agents/agents/{id}` and
/// `GET /v2/agents/agents/by-name/{name}` report it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AgentDetail {
    /// The agent id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub agent_id: String,
    /// The name of the agent.
    pub agent_name: Option<String>,
    /// The name of the agent's deployment.
    pub deployment_name: Option<String>,
    /// Where the agent's code comes from.
    pub source: Option<AgentSource>,
    /// Whether the agent is active.
    pub is_active: Option<bool>,
    /// Whether the agent is managed by the API.
    pub managed: Option<bool>,
    /// The rollout status of the agent's deployment.
    pub rollout_status: Option<String>,
    /// The status message of the agent.
    pub message: Option<String>,
    /// The current build phase.
    pub build_phase: Option<String>,
    /// The current build message.
    pub build_message: Option<String>,
    /// The commit sha being built.
    pub build_commit_sha: Option<String>,
    /// When the build started, as an ISO 8601 string.
    pub build_started_at: Option<String>,
    /// The chat URL of the agent.
    pub chat_url: Option<String>,
    /// The console URL of the agent.
    pub console_url: Option<String>,
    /// The schemas of the inputs a session of this agent requires.
    pub session_input_schemas: Option<Value>,
    /// The ids of the required session inputs.
    pub required_session_input_ids: Option<Vec<String>>,
    /// The service id of the agent's deployment.
    pub service_id: Option<String>,
    /// Every other field of the agent object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One item of the [`AgentPage`].
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AgentSummary {
    /// The agent id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub agent_id: String,
    /// The name of the agent.
    pub agent_name: Option<String>,
    /// The name of the workflow the agent runs.
    pub workflow_name: Option<String>,
    /// The name of the agent's deployment.
    pub deployment_name: Option<String>,
    /// Where the agent's code comes from.
    pub source: Option<AgentSource>,
    /// Whether the agent is active.
    pub is_active: Option<bool>,
    /// Whether the agent is managed by the API.
    pub managed: Option<bool>,
    /// The chat URL of the agent.
    pub chat_url: Option<String>,
    /// The console URL of the agent.
    pub console_url: Option<String>,
    /// Every other field of the summary object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of `GET /v2/agents/agents`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AgentPage {
    /// The agents of the page; empty when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub items: Vec<AgentSummary>,
    /// The cursor of the next page; the wire sends `nextCursor`,
    /// `next_cursor` is accepted too.
    #[serde(alias = "nextCursor")]
    pub next_cursor: Option<String>,
    /// Every other field of the page object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Where an agent's code comes from, `snake_case` on the wire. An open
/// enum: a source this crate does not know decodes as
/// [`AgentSource::Unknown`] carrying the wire string, and round-trips
/// unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentSource {
    /// `"workspace"`.
    Workspace,
    /// `"builtin"`.
    Builtin,
    /// Any other source string.
    Unknown(String),
}

impl AgentSource {
    /// The wire string of this source.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Workspace => "workspace",
            Self::Builtin => "builtin",
            Self::Unknown(text) => text,
        }
    }
}

impl<'de> Deserialize<'de> for AgentSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "workspace" => Self::Workspace,
            "builtin" => Self::Builtin,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

impl Serialize for AgentSource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The response of `POST /v2/agents/agents/register`: a registered agent,
/// with the triggers of its declared inbounds in `channels`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct RegisteredAgent {
    /// The agent id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub agent_id: String,
    /// The name of the agent.
    pub agent_name: Option<String>,
    /// The description of the agent.
    pub description: Option<String>,
    /// The workspace the agent belongs to.
    pub workspace_id: Option<String>,
    /// The name of the workflow the agent runs.
    pub workflow_name: Option<String>,
    /// The name of the agent's deployment.
    pub deployment_name: Option<String>,
    /// Where the agent's code comes from.
    pub source: Option<AgentSource>,
    /// Whether a worker is polling the agent's deployment.
    pub is_active: Option<bool>,
    /// Whether the agent is managed by the API.
    pub managed: Option<bool>,
    /// The chat URL of the agent.
    pub chat_url: Option<String>,
    /// The console URL of the agent.
    pub console_url: Option<String>,
    /// The schemas of the inputs a session of this agent requires.
    pub session_input_schemas: Option<Value>,
    /// The ids of the required session inputs.
    pub required_session_input_ids: Option<Vec<String>>,
    /// When the agent was deployed, as an ISO 8601 string.
    pub deployment_time: Option<String>,
    /// The user that deployed the agent.
    pub deployed_by_user_id: Option<String>,
    /// Whether the agent runs on the shared worker.
    pub shared_worker: Option<bool>,
    /// Whether the agent has been shut down.
    pub shutdown: Option<bool>,
    /// Whether a shutdown is ending the agent's open sessions.
    pub shutting_down: Option<bool>,
    /// The caller's sessions of this agent that run a turn.
    pub active_session_count: Option<i64>,
    /// Whether the agent name resolves to this version.
    pub is_default: Option<bool>,
    /// The triggers of the declared inbounds.
    pub channels: Option<Value>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v2/agents/agents/{agent_id}/live-session-count`:
/// the RUNNING and WAITING root sessions that shutting the agent down stops.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AgentLiveSessionCount {
    /// The live session count; decodes to 0 when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub live_session_count: i64,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
