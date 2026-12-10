//! The controller info endpoint of the Agents API v2, `GET
//! {base_url}/v2/agents/controller`: the Agents API's build version and the
//! features it supports.
//!
//! [`Controller`] is the typed accessor returned by
//! [`Agents::controller`](crate::Agents::controller). The method goes
//! through [`Client::send`](mistral_api::Client::send), so bearer auth,
//! retries and the [`Error`] mapping come from the transport.

use mistral_api::{Client, Error, RawRequest, RequestOptions};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// The controller path, joined onto the client's base URL.
const PATH: &str = "/v2/agents/controller";

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The controller accessor, owning a clone of the [`Client`].
#[derive(Clone, Debug)]
pub struct Controller {
    client: Client,
}

impl Controller {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }

    /// Reads the controller info (`GET /v2/agents/controller`). Safe.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not JSON, or not an object of the response shape, is
    /// [`Error::Decode`].
    pub async fn info(&self) -> Result<ControllerInfo, Error> {
        let response = self
            .client
            .send(RawRequest::get(PATH), &RequestOptions::default())
            .await?;
        decode(&response.body)
    }
}

/// The response of `GET /v2/agents/controller`: the Agents API's build and
/// the features it supports. Lenient: a missing field never fails decoding,
/// and unknown fields are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ControllerInfo {
    /// The Agents API's `SERVICE_VERSION`, the deployed image tag; for
    /// people to read — gate on `features`, never on `version`.
    pub version: Option<String>,
    /// The features this Agents API supports; empty when missing or
    /// `null`.
    #[serde(default)]
    pub features: Vec<ControllerFeature>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An Agents API change that an SDK feature needs during a session, or a
/// request shape the Agents API takes, `snake_case` on the wire. An open
/// enum: a feature this crate does not know decodes as
/// [`ControllerFeature::Unknown`] carrying the wire string, and round-trips
/// unchanged. Members are append-only on the server: never rename or remove
/// one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControllerFeature {
    /// `"encrypted_sessions"`.
    EncryptedSessions,
    /// `"own_session_steer_turn"`.
    OwnSessionSteerTurn,
    /// `"wake_session_events"`.
    WakeSessionEvents,
    /// `"platform_agent_session_connectors"`.
    PlatformAgentSessionConnectors,
    /// `"session_inbounds"`.
    SessionInbounds,
    /// `"non_default_agents"`.
    NonDefaultAgents,
    /// `"platform_agent_session_skills"`.
    PlatformAgentSessionSkills,
    /// `"agent_config_version_2"`.
    AgentConfigVersion2,
    /// `"agent_settings_skills"`.
    AgentSettingsSkills,
    /// `"callback_routes"`.
    CallbackRoutes,
    /// `"agent_config_blokhus_sandbox"`.
    AgentConfigBlokhusSandbox,
    /// `"own_session_channels"`.
    OwnSessionChannels,
    /// `"deploy_from_archive"`.
    DeployFromArchive,
    /// `"agent_settings_sandbox_workspace_skills"`.
    AgentSettingsSandboxWorkspaceSkills,
    /// `"blokhus_root_sandbox_run_as"`.
    BlokhusRootSandboxRunAs,
    /// `"session_metadata"`.
    SessionMetadata,
    /// `"agent_settings_subagents"`.
    AgentSettingsSubagents,
    /// Any other feature string.
    Unknown(String),
}

impl ControllerFeature {
    /// The wire string of this feature.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::EncryptedSessions => "encrypted_sessions",
            Self::OwnSessionSteerTurn => "own_session_steer_turn",
            Self::WakeSessionEvents => "wake_session_events",
            Self::PlatformAgentSessionConnectors => "platform_agent_session_connectors",
            Self::SessionInbounds => "session_inbounds",
            Self::NonDefaultAgents => "non_default_agents",
            Self::PlatformAgentSessionSkills => "platform_agent_session_skills",
            Self::AgentConfigVersion2 => "agent_config_version_2",
            Self::AgentSettingsSkills => "agent_settings_skills",
            Self::CallbackRoutes => "callback_routes",
            Self::AgentConfigBlokhusSandbox => "agent_config_blokhus_sandbox",
            Self::OwnSessionChannels => "own_session_channels",
            Self::DeployFromArchive => "deploy_from_archive",
            Self::AgentSettingsSandboxWorkspaceSkills => "agent_settings_sandbox_workspace_skills",
            Self::BlokhusRootSandboxRunAs => "blokhus_root_sandbox_run_as",
            Self::SessionMetadata => "session_metadata",
            Self::AgentSettingsSubagents => "agent_settings_subagents",
            Self::Unknown(text) => text,
        }
    }
}

impl<'de> Deserialize<'de> for ControllerFeature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "encrypted_sessions" => Self::EncryptedSessions,
            "own_session_steer_turn" => Self::OwnSessionSteerTurn,
            "wake_session_events" => Self::WakeSessionEvents,
            "platform_agent_session_connectors" => Self::PlatformAgentSessionConnectors,
            "session_inbounds" => Self::SessionInbounds,
            "non_default_agents" => Self::NonDefaultAgents,
            "platform_agent_session_skills" => Self::PlatformAgentSessionSkills,
            "agent_config_version_2" => Self::AgentConfigVersion2,
            "agent_settings_skills" => Self::AgentSettingsSkills,
            "callback_routes" => Self::CallbackRoutes,
            "agent_config_blokhus_sandbox" => Self::AgentConfigBlokhusSandbox,
            "own_session_channels" => Self::OwnSessionChannels,
            "deploy_from_archive" => Self::DeployFromArchive,
            "agent_settings_sandbox_workspace_skills" => Self::AgentSettingsSandboxWorkspaceSkills,
            "blokhus_root_sandbox_run_as" => Self::BlokhusRootSandboxRunAs,
            "session_metadata" => Self::SessionMetadata,
            "agent_settings_subagents" => Self::AgentSettingsSubagents,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

impl Serialize for ControllerFeature {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
