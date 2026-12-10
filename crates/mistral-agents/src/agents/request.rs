//! The request types of the agent CRUD endpoints.

use serde::Serialize;
use serde_json::{Map, Value, json};

use mistral_api::Error;

/// The body of `POST /v2/agents/agents`: creates a managed agent. There is
/// no `Default`: `is_hardened` defaults to `true`, see [`CreateAgent::new`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateAgent {
    /// The name of the agent.
    pub agent_name: String,
    /// The name of the workflow the agent runs.
    pub workflow_name: String,
    /// The GitHub URL of the agent's code.
    pub github_url: String,
    /// The revision to build, when pinned.
    pub revision: Option<String>,
    /// The working directory inside the repository.
    pub working_dir: Option<String>,
    /// The path of the Dockerfile to build.
    pub dockerfile_path: Option<String>,
    /// Whether the agent runs hardened; always sent.
    pub is_hardened: bool,
    /// The description of the agent.
    pub description: Option<String>,
    /// The harness configuration, sent as given.
    pub harness_config: Option<Value>,
    /// The sandbox configuration, sent as given.
    pub sandbox_config: Option<Value>,
    /// The skills; omitted from the body when empty.
    pub skills: Vec<Value>,
    /// The connectors; omitted from the body when empty.
    pub connectors: Vec<Value>,
    /// The connector selection, sent as given.
    pub connector_selection: Option<Value>,
    /// The MCP servers; omitted from the body when empty.
    pub mcp_servers: Vec<Value>,
    /// The secret bindings; omitted from the body when empty.
    pub secret_bindings: Vec<Value>,
    /// The session input schemas, sent as given.
    pub session_input_schemas: Option<Value>,
    /// The default subagent policy, sent as given.
    pub default_subagent_policy: Option<Value>,
    /// The SDK version that created the agent.
    pub sdk_version: Option<String>,
    /// Extra fields, flattened last in the body; a key that names a typed
    /// field of this struct is rejected before sending.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateAgent {
    /// A new agent with `is_hardened: true` and every other optional field
    /// empty.
    #[must_use]
    pub fn new(
        agent_name: impl Into<String>,
        workflow_name: impl Into<String>,
        github_url: impl Into<String>,
    ) -> Self {
        Self {
            agent_name: agent_name.into(),
            workflow_name: workflow_name.into(),
            github_url: github_url.into(),
            revision: None,
            working_dir: None,
            dockerfile_path: None,
            is_hardened: true,
            description: None,
            harness_config: None,
            sandbox_config: None,
            skills: Vec::new(),
            connectors: Vec::new(),
            connector_selection: None,
            mcp_servers: Vec::new(),
            secret_bindings: Vec::new(),
            session_input_schemas: None,
            default_subagent_policy: None,
            sdk_version: None,
            extra: Map::new(),
        }
    }

    /// The wire body: the set fields only, in struct order with `extra`
    /// flattened last. A typed field that is `None`, an empty `Vec` or a
    /// `Some(Value::Null)` is omitted — never sent as a JSON `null` — while
    /// `extra` values and nested configs are sent verbatim, `null`
    /// included.
    pub(crate) fn body(&self) -> Result<Value, Error> {
        /// The typed field names an `extra` key must not collide with.
        const TYPED: [&str; 18] = [
            "agent_name",
            "workflow_name",
            "github_url",
            "revision",
            "working_dir",
            "dockerfile_path",
            "is_hardened",
            "description",
            "harness_config",
            "sandbox_config",
            "skills",
            "connectors",
            "connector_selection",
            "mcp_servers",
            "secret_bindings",
            "session_input_schemas",
            "default_subagent_policy",
            "sdk_version",
        ];
        if self.extra.keys().any(|key| TYPED.contains(&key.as_str())) {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let mut body = Map::new();
        body.insert("agent_name".to_owned(), json!(self.agent_name));
        body.insert("workflow_name".to_owned(), json!(self.workflow_name));
        body.insert("github_url".to_owned(), json!(self.github_url));
        if let Some(revision) = &self.revision {
            body.insert("revision".to_owned(), json!(revision));
        }
        if let Some(working_dir) = &self.working_dir {
            body.insert("working_dir".to_owned(), json!(working_dir));
        }
        if let Some(dockerfile_path) = &self.dockerfile_path {
            body.insert("dockerfile_path".to_owned(), json!(dockerfile_path));
        }
        body.insert("is_hardened".to_owned(), json!(self.is_hardened));
        if let Some(description) = &self.description {
            body.insert("description".to_owned(), json!(description));
        }
        if let Some(config) = &self.harness_config
            && !config.is_null()
        {
            body.insert("harness_config".to_owned(), config.clone());
        }
        if let Some(config) = &self.sandbox_config
            && !config.is_null()
        {
            body.insert("sandbox_config".to_owned(), config.clone());
        }
        if !self.skills.is_empty() {
            body.insert("skills".to_owned(), Value::Array(self.skills.clone()));
        }
        if !self.connectors.is_empty() {
            body.insert(
                "connectors".to_owned(),
                Value::Array(self.connectors.clone()),
            );
        }
        if let Some(selection) = &self.connector_selection
            && !selection.is_null()
        {
            body.insert("connector_selection".to_owned(), selection.clone());
        }
        if !self.mcp_servers.is_empty() {
            body.insert(
                "mcp_servers".to_owned(),
                Value::Array(self.mcp_servers.clone()),
            );
        }
        if !self.secret_bindings.is_empty() {
            body.insert(
                "secret_bindings".to_owned(),
                Value::Array(self.secret_bindings.clone()),
            );
        }
        if let Some(schemas) = &self.session_input_schemas
            && !schemas.is_null()
        {
            body.insert("session_input_schemas".to_owned(), schemas.clone());
        }
        if let Some(policy) = &self.default_subagent_policy
            && !policy.is_null()
        {
            body.insert("default_subagent_policy".to_owned(), policy.clone());
        }
        if let Some(sdk_version) = &self.sdk_version {
            body.insert("sdk_version".to_owned(), json!(sdk_version));
        }
        for (key, value) in &self.extra {
            body.insert(key.clone(), value.clone());
        }
        Ok(Value::Object(body))
    }
}

/// The body of `POST /v2/agents/agents/register`: a self-hosted worker
/// binding its agent, optionally with the agent's full configuration. There
/// is no `Default`: `makes_own_sandbox` defaults to `false`, see
/// [`RegisterAgent::new`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RegisterAgent {
    /// The name of the agent.
    pub agent_name: String,
    /// The name of the workflow the agent runs.
    pub workflow_name: String,
    /// The task queue the worker polls; when `None`, the control plane
    /// chooses one and the response carries it.
    pub deployment_name: Option<String>,
    /// The GitHub URL of the agent's code.
    pub github_url: Option<String>,
    /// The revision to build, when pinned.
    pub revision: Option<String>,
    /// The working directory inside the repository.
    pub working_dir: Option<String>,
    /// The entrypoint of the worker.
    pub entrypoint: Option<String>,
    /// The session input schemas, as input id to JSON schema; sent as given.
    pub session_input_schemas: Option<Value>,
    /// The subagent policy of every session tree this agent roots, sent as
    /// given.
    pub default_subagent_policy: Option<Value>,
    /// Whether the worker makes its own sandbox from its code; always sent.
    pub makes_own_sandbox: bool,
    /// The payload encryption of the worker for encrypted sessions, sent as
    /// given.
    pub content_encryption: Option<Value>,
    /// The code version that declares the configuration.
    pub code_version: Option<String>,
    /// Where the code version comes from (`"explicit"` or `"computed"`).
    pub code_version_source: Option<String>,
    /// The description of the agent.
    pub description: Option<String>,
    /// The harness configuration, sent as given.
    pub harness_config: Option<Value>,
    /// The sandbox configuration, sent as given.
    pub sandbox_config: Option<Value>,
    /// The skills; omitted from the body when empty.
    pub skills: Vec<Value>,
    /// The connectors; omitted from the body when empty.
    pub connectors: Vec<Value>,
    /// The connector selection, sent as given.
    pub connector_selection: Option<Value>,
    /// The MCP servers; omitted from the body when empty.
    pub mcp_servers: Vec<Value>,
    /// The skill settings of the agent's settings, sent as given.
    pub skill_settings: Option<Value>,
    /// The subagent settings of the agent's settings, sent as given.
    pub subagent_settings: Option<Value>,
    /// The channels the agent declares, sent as given.
    pub channels: Option<Value>,
    /// How many outbounds the agent declares, for the usage report only.
    pub outbound_count: Option<u32>,
    /// Extra fields, flattened last in the body; a key that names a typed
    /// field of this struct is rejected before sending.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl RegisterAgent {
    /// A new registration with `makes_own_sandbox: false` and every other
    /// optional field empty.
    #[must_use]
    pub fn new(agent_name: impl Into<String>, workflow_name: impl Into<String>) -> Self {
        Self {
            agent_name: agent_name.into(),
            workflow_name: workflow_name.into(),
            deployment_name: None,
            github_url: None,
            revision: None,
            working_dir: None,
            entrypoint: None,
            session_input_schemas: None,
            default_subagent_policy: None,
            makes_own_sandbox: false,
            content_encryption: None,
            code_version: None,
            code_version_source: None,
            description: None,
            harness_config: None,
            sandbox_config: None,
            skills: Vec::new(),
            connectors: Vec::new(),
            connector_selection: None,
            mcp_servers: Vec::new(),
            skill_settings: None,
            subagent_settings: None,
            channels: None,
            outbound_count: None,
            extra: Map::new(),
        }
    }

    /// The wire body: the set fields only, in struct order with `extra`
    /// flattened last. A typed field that is `None`, an empty `Vec` or a
    /// `Some(Value::Null)` is omitted — never sent as a JSON `null` — while
    /// `extra` values and nested configs are sent verbatim, `null`
    /// included.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn body(&self) -> Result<Value, Error> {
        /// The typed field names an `extra` key must not collide with.
        const TYPED: [&str; 24] = [
            "agent_name",
            "workflow_name",
            "deployment_name",
            "github_url",
            "revision",
            "working_dir",
            "entrypoint",
            "session_input_schemas",
            "default_subagent_policy",
            "makes_own_sandbox",
            "content_encryption",
            "code_version",
            "code_version_source",
            "description",
            "harness_config",
            "sandbox_config",
            "skills",
            "connectors",
            "connector_selection",
            "mcp_servers",
            "skill_settings",
            "subagent_settings",
            "channels",
            "outbound_count",
        ];
        if self.extra.keys().any(|key| TYPED.contains(&key.as_str())) {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let mut body = Map::new();
        body.insert("agent_name".to_owned(), json!(self.agent_name));
        body.insert("workflow_name".to_owned(), json!(self.workflow_name));
        if let Some(deployment_name) = &self.deployment_name {
            body.insert("deployment_name".to_owned(), json!(deployment_name));
        }
        if let Some(github_url) = &self.github_url
            && !github_url.is_empty()
        {
            body.insert("github_url".to_owned(), json!(github_url));
        }
        if let Some(revision) = &self.revision {
            body.insert("revision".to_owned(), json!(revision));
        }
        if let Some(working_dir) = &self.working_dir {
            body.insert("working_dir".to_owned(), json!(working_dir));
        }
        if let Some(entrypoint) = &self.entrypoint {
            body.insert("entrypoint".to_owned(), json!(entrypoint));
        }
        if let Some(schemas) = &self.session_input_schemas
            && !schemas.is_null()
        {
            body.insert("session_input_schemas".to_owned(), schemas.clone());
        }
        if let Some(policy) = &self.default_subagent_policy
            && !policy.is_null()
        {
            body.insert("default_subagent_policy".to_owned(), policy.clone());
        }
        body.insert(
            "makes_own_sandbox".to_owned(),
            json!(self.makes_own_sandbox),
        );
        if let Some(encryption) = &self.content_encryption
            && !encryption.is_null()
        {
            body.insert("content_encryption".to_owned(), encryption.clone());
        }
        if let Some(code_version) = &self.code_version {
            body.insert("code_version".to_owned(), json!(code_version));
        }
        if let Some(source) = &self.code_version_source {
            body.insert("code_version_source".to_owned(), json!(source));
        }
        if let Some(description) = &self.description {
            body.insert("description".to_owned(), json!(description));
        }
        if let Some(config) = &self.harness_config
            && !config.is_null()
        {
            body.insert("harness_config".to_owned(), config.clone());
        }
        if let Some(config) = &self.sandbox_config
            && !config.is_null()
        {
            body.insert("sandbox_config".to_owned(), config.clone());
        }
        if !self.skills.is_empty() {
            body.insert("skills".to_owned(), Value::Array(self.skills.clone()));
        }
        if !self.connectors.is_empty() {
            body.insert(
                "connectors".to_owned(),
                Value::Array(self.connectors.clone()),
            );
        }
        if let Some(selection) = &self.connector_selection
            && !selection.is_null()
        {
            body.insert("connector_selection".to_owned(), selection.clone());
        }
        if !self.mcp_servers.is_empty() {
            body.insert(
                "mcp_servers".to_owned(),
                Value::Array(self.mcp_servers.clone()),
            );
        }
        if let Some(settings) = &self.skill_settings
            && !settings.is_null()
        {
            body.insert("skill_settings".to_owned(), settings.clone());
        }
        if let Some(settings) = &self.subagent_settings
            && !settings.is_null()
        {
            body.insert("subagent_settings".to_owned(), settings.clone());
        }
        if let Some(channels) = &self.channels
            && !channels.is_null()
        {
            body.insert("channels".to_owned(), channels.clone());
        }
        if let Some(count) = self.outbound_count {
            body.insert("outbound_count".to_owned(), json!(count));
        }
        for (key, value) in &self.extra {
            body.insert(key.clone(), value.clone());
        }
        Ok(Value::Object(body))
    }
}

/// The query of `GET /v2/agents/agents`: only the set fields are sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListAgents {
    /// The maximum number of agents in the page.
    pub limit: Option<u32>,
    /// The cursor of the previous page.
    pub cursor: Option<String>,
}
