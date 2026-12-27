//! Wire types of the workflows control plane (`/v1/workflows*`), mirroring
//! `mistralai/client/workflows.py` and its models. Decoding is lenient:
//! every response field is optional and unmodelled keys are kept in `extra`
//! and re-serialised unchanged; request `extra` maps are flattened last and
//! a key naming a typed field is rejected before any request.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

/// Serialises one enum variant as its wire string, keeping unknown values.
macro_rules! wire_string {
    ($name:ident, $($variant:ident => $wire:literal),+ $(,)?) => {
        impl $name {
            /// The wire string of this value.
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown(value) => value,
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Ok(match value.as_str() {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(value),
                })
            }
        }
    };
}

/// The workflow type (`WorkflowType`): only `"code"` exists today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowType {
    /// `"code"`.
    Code,
    /// Any other type, kept as is.
    Unknown(String),
}

wire_string!(WorkflowType, Code => "code");

/// The status of a workflow execution (`WorkflowExecutionStatus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowExecutionStatus {
    /// `"RUNNING"`.
    Running,
    /// `"COMPLETED"`.
    Completed,
    /// `"FAILED"`.
    Failed,
    /// `"CANCELED"`.
    Canceled,
    /// `"TERMINATED"`.
    Terminated,
    /// `"CONTINUED_AS_NEW"`.
    ContinuedAsNew,
    /// `"TIMED_OUT"`.
    TimedOut,
    /// `"RETRYING_AFTER_ERROR"`.
    RetryingAfterError,
    /// Any other status, kept as is.
    Unknown(String),
}

wire_string!(WorkflowExecutionStatus, Running => "RUNNING",
    Completed => "COMPLETED",
    Failed => "FAILED",
    Canceled => "CANCELED",
    Terminated => "TERMINATED",
    ContinuedAsNew => "CONTINUED_AS_NEW",
    TimedOut => "TIMED_OUT",
    RetryingAfterError => "RETRYING_AFTER_ERROR",
);

/// The deployment activity filter (`DeploymentStatus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeploymentStatus {
    /// `"active"`: only active deployments.
    Active,
    /// `"inactive"`: only inactive deployments.
    Inactive,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    DeploymentStatus,
    Active => "active",
    Inactive => "inactive",
);

/// The sort direction of `GET /v1/workflows` (`order`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowOrder {
    /// `"asc"`.
    Asc,
    /// `"desc"`.
    Desc,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    WorkflowOrder,
    Asc => "asc",
    Desc => "desc",
);

/// The `sort_by` field of `GET /v1/workflows` (Python
/// `Literal["display_name"]`; additive since wave 10, plan seq 95385).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowSortBy {
    /// `"display_name"`.
    DisplayName,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    WorkflowSortBy,
    DisplayName => "display_name",
);

/// The metadata of a workflow (`WorkflowMetadata`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowMetadata {
    /// Namespace for shared workflows, `null` if user-owned.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub shared_namespace: Nullable<String>,
    /// Every other field of the metadata.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workflow in `GET /v1/workflows` (`WorkflowBasicDefinition`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowBasicDefinition {
    /// Unique identifier of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The display name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Whether the workflow is archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// A description of the workflow.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The workflow metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<WorkflowMetadata>,
    /// Workflow tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Every other field of the workflow.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workflow entity (`Workflow`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    /// Unique identifier of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Display name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The workflow type.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub workflow_type: Option<WorkflowType>,
    /// Customer ID of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_id: Option<String>,
    /// Workspace ID of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// Description of the workflow.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Reserved namespace for shared workflows.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub shared_namespace: Nullable<String>,
    /// Whether the workflow is available in chat assistant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_in_chat_assistant: Option<bool>,
    /// Whether the workflow is technical (SDK-managed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_technical: Option<bool>,
    /// Whether the workflow is archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// Tags for filtering and discovery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Every other field of the workflow.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workflow with its worker status (`WorkflowWithWorkerStatus`), as
/// returned by `GET /v1/workflows/{workflow_identifier}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowWithWorkerStatus {
    /// Unique identifier of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Display name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The workflow type.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub workflow_type: Option<WorkflowType>,
    /// Customer ID of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_id: Option<String>,
    /// Workspace ID of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// Whether the workflow is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// Description of the workflow.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Reserved namespace for shared workflows.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub shared_namespace: Nullable<String>,
    /// Whether the workflow is available in chat assistant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_in_chat_assistant: Option<bool>,
    /// Whether the workflow is technical (SDK-managed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_technical: Option<bool>,
    /// Whether the workflow is archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// Tags for filtering and discovery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Every other field of the workflow.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One signal handler of a workflow definition (`SignalDefinition`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignalDefinition {
    /// Name of the signal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Input JSON schema of the signal's model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Map<String, Value>>,
    /// Description of the signal.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Every other field of the signal.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One query handler of a workflow definition (`QueryDefinition`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryDefinition {
    /// Name of the query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Input JSON schema of the query's model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Map<String, Value>>,
    /// Description of the query.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Output JSON schema of the query's model.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub output_schema: Nullable<Map<String, Value>>,
    /// Every other field of the query.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One update handler of a workflow definition (`UpdateDefinition`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateDefinition {
    /// Name of the update.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Input JSON schema of the update's model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Map<String, Value>>,
    /// Description of the update.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Output JSON schema of the update's model.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub output_schema: Nullable<Map<String, Value>>,
    /// Every other field of the update.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The code definition of a workflow registration (`WorkflowCodeDefinition`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowCodeDefinition {
    /// Input schema of the workflow's run method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Map<String, Value>>,
    /// Output schema of the workflow's run method.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub output_schema: Nullable<Map<String, Value>>,
    /// Signal handlers defined by the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signals: Option<Vec<SignalDefinition>>,
    /// Query handlers defined by the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queries: Option<Vec<QueryDefinition>>,
    /// Update handlers defined by the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updates: Option<Vec<UpdateDefinition>>,
    /// Whether the workflow enforces deterministic execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enforce_determinism: Option<bool>,
    /// Whether the workflow must run associated to a user's identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<bool>,
    /// Maximum total execution time including retries and continue-as-new.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_timeout: Option<f64>,
    /// Plugin-specific metadata (e.g. connector declarations).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub plugin_metadata: Nullable<Map<String, Value>>,
    /// Every other field of the definition.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workflow registration (`WorkflowRegistration`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRegistration {
    /// Unique identifier of the workflow registration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The code definition of the registration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<WorkflowCodeDefinition>,
    /// Workflow ID of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    /// Deprecated deployment id; use `deployment_name`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_id: Nullable<String>,
    /// Deprecated task queue; use `deployment_name`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub task_queue: Nullable<String>,
    /// The workflow of the registration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow: Nullable<Workflow>,
    /// Name of the deployment this registration belongs to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_name: Nullable<String>,
    /// Whether the workflow is compatible with chat assistant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatible_with_chat_assistant: Option<bool>,
    /// Every other field of the registration.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workflow registration with its worker status
/// (`WorkflowRegistrationWithWorkerStatus`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRegistrationWithWorkerStatus {
    /// Unique identifier of the workflow registration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The code definition of the registration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<WorkflowCodeDefinition>,
    /// Workflow ID of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    /// Whether the workflow registration is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// Deprecated deployment id; use `deployment_name`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_id: Nullable<String>,
    /// Deprecated task queue; use `deployment_name`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub task_queue: Nullable<String>,
    /// The workflow of the registration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow: Nullable<Workflow>,
    /// Name of the deployment this registration belongs to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_name: Nullable<String>,
    /// Whether the workflow is compatible with chat assistant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatible_with_chat_assistant: Option<bool>,
    /// Every other field of the registration.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/{workflow_identifier}/execute` and
/// `POST /v1/workflows/registrations/{workflow_registration_id}/execute`
/// (`WorkflowExecutionRequest`). `None`/`Absent` fields are omitted from
/// the wire body; `extra` is flattened last.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkflowExecutionRequest {
    /// A custom execution ID; a random one is generated when absent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub execution_id: Nullable<String>,
    /// The input to the workflow, matching the workflow's input schema.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input: Nullable<Value>,
    /// When true, wait for the workflow to complete and return the result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_for_result: Option<bool>,
    /// Maximum time to wait for completion when `wait_for_result` is true.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timeout_seconds: Nullable<f64>,
    /// Custom tracing attributes.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub custom_tracing_attributes: Nullable<std::collections::BTreeMap<String, String>>,
    /// When true, start a new independent trace instead of joining the
    /// caller's trace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force_new_trace: Option<bool>,
    /// W3C trace context to join this execution to the caller's trace.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub traceparent: Nullable<String>,
    /// Plugin-specific data propagated into `WorkflowContext.extensions`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub extensions: Nullable<Map<String, Value>>,
    /// Cleartext technical values for the code this call runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub call_context: Nullable<Map<String, Value>>,
    /// Deprecated task queue; use `deployment_name`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub task_queue: Nullable<String>,
    /// Name of the deployment to route this execution to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_name: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowExecutionRequest {
    /// Builds an empty execution request (server-generated execution ID,
    /// no input).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// The body of `PUT /v1/workflows/{workflow_identifier}`
/// (`WorkflowUpdateRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkflowUpdateRequest {
    /// New display name value.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub display_name: Nullable<String>,
    /// New description value.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Whether to make the workflow available in the chat assistant.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub available_in_chat_assistant: Nullable<bool>,
    /// New tags; replaces the existing tag list.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tags: Nullable<Vec<String>>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/archive` (`WorkflowBulkArchiveRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowBulkArchiveRequest {
    /// List of workflow IDs to archive.
    pub workflow_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowBulkArchiveRequest {
    /// Builds a bulk archive request for `workflow_ids`.
    #[must_use]
    pub fn new(workflow_ids: Vec<String>) -> Self {
        Self {
            workflow_ids,
            extra: Map::new(),
        }
    }
}

/// The body of `POST /v1/workflows/unarchive`
/// (`WorkflowBulkUnarchiveRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowBulkUnarchiveRequest {
    /// List of workflow IDs to unarchive.
    pub workflow_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowBulkUnarchiveRequest {
    /// Builds a bulk unarchive request for `workflow_ids`.
    #[must_use]
    pub fn new(workflow_ids: Vec<String>) -> Self {
        Self {
            workflow_ids,
            extra: Map::new(),
        }
    }
}

/// The body of `POST /v1/workflows/{workflow_identifier}/tags`
/// (`WorkflowTagsAddRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowTagsAddRequest {
    /// Tags to add to the workflow; existing tags are kept.
    pub tags: Vec<String>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowTagsAddRequest {
    /// Builds a tags-add request for `tags`.
    #[must_use]
    pub fn new(tags: Vec<String>) -> Self {
        Self {
            tags,
            extra: Map::new(),
        }
    }
}

/// The query of `GET /v1/workflows`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListWorkflows {
    /// Filter by workflow status (sent as repeated `status` params).
    pub status: Option<Vec<WorkflowExecutionStatus>>,
    /// Whether to include shared workflows.
    pub include_shared: Option<bool>,
    /// Whether to only return workflows available in chat assistant.
    pub available_in_chat_assistant: Nullable<bool>,
    /// Filter by deployment name(s) (repeated `deployment_name` params).
    pub deployment_name: Option<Vec<String>>,
    /// Filter by deployment activity.
    pub deployment_status: Nullable<DeploymentStatus>,
    /// Filter by archived state: `false` excludes archived, `true` keeps
    /// only archived, absent includes all.
    pub archived: Nullable<bool>,
    /// Keep only workflows tagged with all listed tags (AND, repeated
    /// `tags` params).
    pub tags: Option<Vec<String>>,
    /// Exclude workflows tagged with any of the listed tags (repeated
    /// `exclude_tags` params).
    pub exclude_tags: Option<Vec<String>>,
    /// Sort direction.
    pub order: Option<WorkflowOrder>,
    /// The cursor for pagination.
    pub cursor: Nullable<String>,
    /// The maximum number of workflows to return.
    pub limit: Option<u32>,
    /// Deprecated: use `deployment_status` instead.
    pub active_only: Option<bool>,
    /// Fuzzy search over workflow name, display name, description, or ID.
    pub search: Nullable<String>,
    /// Sort field (Python `sort_by`, `Literal["display_name"]`; additive
    /// since wave 10, plan seq 95385).
    pub sort_by: Option<WorkflowSortBy>,
}

/// The query of `GET /v1/workflows/registrations`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListRegistrations {
    /// The workflow ID to filter by.
    pub workflow_id: Nullable<String>,
    /// The task queue to filter by.
    pub task_queue: Nullable<String>,
    /// Whether to only return active workflow versions.
    pub active_only: Option<bool>,
    /// Whether to include shared workflow versions.
    pub include_shared: Option<bool>,
    /// Exact workflow name to filter by.
    pub workflow_name: Nullable<String>,
    /// The workflow name to search by.
    pub workflow_search: Nullable<String>,
    /// Filter by archived state.
    pub archived: Nullable<bool>,
    /// Whether to include the workflow definition.
    pub with_workflow: Option<bool>,
    /// Whether to only return workflows available in chat assistant.
    pub available_in_chat_assistant: Nullable<bool>,
    /// Exclude registrations of workflows tagged with any of the listed
    /// tags (repeated `exclude_tags` params).
    pub exclude_tags: Option<Vec<String>>,
    /// The maximum number of workflow versions to return.
    pub limit: Option<u32>,
    /// The cursor for pagination.
    pub cursor: Nullable<String>,
}

/// The query of `GET /v1/workflows/registrations/{workflow_registration_id}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetRegistration {
    /// Whether to include the workflow definition.
    pub with_workflow: Option<bool>,
    /// Whether to include shared workflow versions.
    pub include_shared: Option<bool>,
}

/// The response of `GET /v1/workflows` (`WorkflowListResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowListResponse {
    /// A list of workflows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<WorkflowBasicDefinition>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/registrations`
/// (`WorkflowRegistrationListResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRegistrationListResponse {
    /// A list of workflow registrations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflow_registrations: Vec<WorkflowRegistration>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// Deprecated: use `workflow_registrations`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workflow_versions: Vec<WorkflowRegistration>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/{workflow_identifier}`
/// (`WorkflowGetResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowGetResponse {
    /// The workflow with its worker status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<WorkflowWithWorkerStatus>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `PUT /v1/workflows/{workflow_identifier}`
/// (`WorkflowUpdateResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowUpdateResponse {
    /// The updated workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/registrations/{workflow_registration_id}`
/// (`WorkflowRegistrationGetResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRegistrationGetResponse {
    /// The workflow registration with its worker status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_registration: Option<WorkflowRegistrationWithWorkerStatus>,
    /// The same registration under its deprecated name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_version: Option<WorkflowRegistrationWithWorkerStatus>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One errored workflow of a bulk archive/unarchive response
/// (`WorkflowBulkError`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowBulkError {
    /// The requested workflow ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    /// Error message describing why the operation failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The workflow, if found.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow: Nullable<Workflow>,
    /// Every other field of the error.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/archive`
/// (`WorkflowBulkArchiveResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowBulkArchiveResponse {
    /// Workflows that were successfully archived or were already archived.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archived: Vec<Workflow>,
    /// Workflows that could not be archived, with the error messages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errored: Option<Vec<WorkflowBulkError>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/unarchive`
/// (`WorkflowBulkUnarchiveResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowBulkUnarchiveResponse {
    /// Workflows that were successfully unarchived or were already
    /// unarchived.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unarchived: Vec<Workflow>,
    /// Workflows that could not be unarchived, with the error messages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errored: Option<Vec<WorkflowBulkError>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/{workflow_identifier}/archive`
/// (`WorkflowArchiveResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowArchiveResponse {
    /// The archived workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/{workflow_identifier}/unarchive`
/// (`WorkflowUnarchiveResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowUnarchiveResponse {
    /// The unarchived workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The asynchronous response of `POST .../execute`
/// (`WorkflowExecutionResponse`): the execution was started and its status
/// can be polled.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowExecutionResponse {
    /// The name of the workflow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    /// The ID of the workflow execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<String>,
    /// The root execution ID of the workflow execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_execution_id: Option<String>,
    /// The status of the workflow execution.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<WorkflowExecutionStatus>,
    /// The start time of the workflow execution (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    /// The end time of the workflow execution, if available (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_time: Nullable<String>,
    /// The result of the workflow execution, if available.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub result: Nullable<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The synchronous response of `POST .../execute` with
/// `wait_for_result: true` (`WorkflowExecutionSyncResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowExecutionSyncResponse {
    /// Name of the workflow that was executed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    /// ID of the workflow execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<String>,
    /// The result of the workflow execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/{workflow_identifier}/execute` and
/// `POST /v1/workflows/registrations/{workflow_registration_id}/execute`:
/// the synchronous result when `wait_for_result` was set, otherwise the
/// started execution.
#[derive(Clone, Debug, PartialEq)]
pub enum ExecuteWorkflowResponse {
    /// `wait_for_result: true`: the workflow ran to completion and this is
    /// its result.
    Sync(WorkflowExecutionSyncResponse),
    /// The execution was started asynchronously.
    Async(WorkflowExecutionResponse),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for ExecuteWorkflowResponse {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Sync(value) => value.serialize(serializer),
            Self::Async(value) => value.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ExecuteWorkflowResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let has = |key: &str| value.get(key).is_some_and(|v| !v.is_null());
        Ok(
            if has("status") || has("start_time") || has("root_execution_id") {
                match serde_json::from_value::<WorkflowExecutionResponse>(value.clone()) {
                    Ok(parsed) => Self::Async(parsed),
                    Err(_) => Self::Unknown(value),
                }
            } else if has("result") {
                match serde_json::from_value::<WorkflowExecutionSyncResponse>(value.clone()) {
                    Ok(parsed) => Self::Sync(parsed),
                    Err(_) => Self::Unknown(value),
                }
            } else {
                Self::Unknown(value)
            },
        )
    }
}
