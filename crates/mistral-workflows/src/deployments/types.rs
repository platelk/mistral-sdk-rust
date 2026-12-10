//! Wire types of the workflows deployments endpoints
//! (`/v1/workflows/deployments/*`), mirroring
//! `mistralai/client/deployments.py`. Decoding is lenient: every field is
//! optional and unmodelled keys are kept in `extra` and re-serialised
//! unchanged.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

use crate::control_plane::WorkflowOrder;
use crate::executions::{ExecutionLogRecord, LogOrder};
use crate::runs_events::WorkflowStreamError;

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

/// The location type of a deployment worker (`LocationType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocationType {
    /// `"local"`.
    Local,
    /// `"k8s"`.
    K8s,
    /// `"managed"`.
    Managed,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    LocationType,
    Local => "local",
    K8s => "k8s",
    Managed => "managed",
);

/// The field to sort deployments by (`ListDeployments...OrderBy`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeploymentOrderBy {
    /// `"updated_at"`.
    UpdatedAt,
    /// `"created_at"`.
    CreatedAt,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    DeploymentOrderBy,
    UpdatedAt => "updated_at",
    CreatedAt => "created_at",
);

/// The worker activity filter (`WorkerStatus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerStatus {
    /// `"active"`: only active workers.
    Active,
    /// `"inactive"`: only inactive workers.
    Inactive,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(WorkerStatus, Active => "active", Inactive => "inactive");

/// Which log stream to read (`DeploymentLogType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeploymentLogType {
    /// `"build"`: the image build output.
    Build,
    /// `"runtime"`: the workers' own logs.
    Runtime,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(DeploymentLogType, Build => "build", Runtime => "runtime");

/// The body of `POST /v1/workflows/deployments` (`CreateDeploymentRequest`).
/// `spec` and `resources` are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateDeploymentRequest {
    /// The name of the deployment.
    pub name: String,
    /// The worker spec of the deployment.
    pub spec: Value,
    /// The resource config of the deployment.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub resources: Nullable<Value>,
    /// Whether the deployment is hardened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardened: Option<bool>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PATCH /v1/workflows/deployments/{name}`
/// (`UpdateDeploymentRequest`). `spec` and `resources` are passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateDeploymentRequest {
    /// The new worker spec.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub spec: Nullable<Value>,
    /// The new resource config.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub resources: Nullable<Value>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/deployments/archives`
/// (`CreateDeploymentArchiveRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateDeploymentArchiveRequest {
    /// Size of the gzipped tar in bytes, at most 256 MiB.
    pub size: i64,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One deployment as listed by `GET /v1/workflows/deployments`
/// (`DeploymentResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentResponse {
    /// The id of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the deployment is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last heartbeat time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_heartbeat: Option<String>,
    /// The update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Whether the deployment is hardened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_hardened: Option<bool>,
    /// The owner's user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub owner: Nullable<String>,
    /// The location of the deployment.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub location: Nullable<Value>,
    /// The total worker count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_count: Option<i64>,
    /// The active worker count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_worker_count: Option<i64>,
    /// The location types of the workers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<LocationType>>,
    /// The managed deployment details, when managed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub managed: Nullable<Value>,
    /// Every other field of the deployment.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/deployments`
/// (`DeploymentListResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentListResponse {
    /// The deployments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deployments: Vec<DeploymentResponse>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// The workspace id the list is scoped to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of the create / update / delete / stop / start / restart
/// deployment endpoints (`ManagedDeploymentResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ManagedDeploymentResponse {
    /// The service id of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_id: Option<String>,
    /// The name of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The worker spec of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec: Option<Value>,
    /// The resource config of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<Value>,
    /// The observed state of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Value>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Whether the deployment is stopped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<bool>,
    /// The rollout status.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub rollout_status: Nullable<String>,
    /// The creator's user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub created_by: Nullable<String>,
    /// The updater's user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub updated_by: Nullable<String>,
    /// The deployer's user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployed_by: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One deployment worker (`DeploymentWorkerResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentWorkerResponse {
    /// The name of the worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last heartbeat time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_heartbeat: Option<String>,
    /// The update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Whether the worker is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    /// The location of the worker.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub location: Nullable<Value>,
    /// Every other field of the worker.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/deployments/{name}`
/// (`DeploymentDetailResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentDetailResponse {
    /// The id of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name of the deployment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the deployment is active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last heartbeat time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_heartbeat: Option<String>,
    /// The update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The workers of the deployment.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<DeploymentWorkerResponse>,
    /// Whether the deployment is hardened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_hardened: Option<bool>,
    /// The owner's user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub owner: Nullable<String>,
    /// The location of the deployment.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub location: Nullable<Value>,
    /// The total worker count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_count: Option<i64>,
    /// The active worker count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_worker_count: Option<i64>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../workers` (`DeploymentWorkerListResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentWorkerListResponse {
    /// The workers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<DeploymentWorkerResponse>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../archive` (`DeploymentArchiveResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentArchiveResponse {
    /// The archive id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_id: Option<String>,
    /// The download URL of the archive.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub download_url: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/deployments/archives`
/// (`DeploymentArchiveUploadResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentArchiveUploadResponse {
    /// The archive id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_id: Option<String>,
    /// The upload URL of the archive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload_url: Option<String>,
    /// The headers to send with the upload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload_headers: Option<BTreeMap<String, String>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../logs` (`DeploymentLogSearchResponse`); the
/// records reuse [`ExecutionLogRecord`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentLogSearchResponse {
    /// The matching log records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ExecutionLogRecord>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of one SSE frame of `GET .../logs/stream`: one log
/// record, a stream error, or any other payload kept as the whole JSON
/// value.
#[derive(Clone, Debug, PartialEq)]
pub enum DeploymentLogStreamData {
    /// One deployment log record.
    Log(ExecutionLogRecord),
    /// A stream error.
    Error(WorkflowStreamError),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Default for DeploymentLogStreamData {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

impl Serialize for DeploymentLogStreamData {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Log(value) => value.serialize(serializer),
            Self::Error(value) => value.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for DeploymentLogStreamData {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let has = |key: &str| value.get(key).is_some_and(|v| !v.is_null());
        Ok(if has("error") && has("reason") {
            match serde_json::from_value::<WorkflowStreamError>(value.clone()) {
                Ok(parsed) => Self::Error(parsed),
                Err(_) => Self::Unknown(value),
            }
        } else if has("body") || has("severity_text") || has("trace_id") {
            match serde_json::from_value::<ExecutionLogRecord>(value.clone()) {
                Ok(parsed) => Self::Log(parsed),
                Err(_) => Self::Unknown(value),
            }
        } else {
            Self::Unknown(value)
        })
    }
}

/// One SSE frame of `GET /v1/workflows/deployments/{name}/logs/stream`
/// (`StreamDeploymentLogsResponseBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeploymentLogStreamFrame {
    /// The event name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The SSE event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The log payload.
    #[serde(default)]
    pub data: DeploymentLogStreamData,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `POST /v1/workflows/deployments/{deployment_id}/unharden`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnhardenDeployment {
    /// Workspace ID to scope the request to.
    pub workspace_id: Nullable<String>,
}

/// The query of `GET /v1/workflows/deployments`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDeployments {
    /// Keep only active deployments.
    pub active_only: Option<bool>,
    /// Filter by hardened status.
    pub is_hardened: Nullable<bool>,
    /// Filter by workflow name.
    pub workflow_name: Nullable<String>,
    /// Filter by creator's user id.
    pub created_by: Nullable<String>,
    /// Filter by owner's user id.
    pub owner: Nullable<String>,
    /// Keep deployments with a worker on any of these location types
    /// (repeated `location_types` params, OR'd).
    pub location_types: Nullable<Vec<LocationType>>,
    /// Filter by name or ID prefix.
    pub search: Nullable<String>,
    /// Field to sort by.
    pub order_by: Nullable<DeploymentOrderBy>,
    /// Sort direction.
    pub order: Option<WorkflowOrder>,
    /// Maximum number of deployments to return.
    pub limit: Option<u32>,
    /// Cursor from a previous response for pagination.
    pub cursor: Nullable<String>,
    /// Workspace ID to scope the request to.
    pub workspace_id: Nullable<String>,
    /// Filter by repository URL.
    pub repository_url: Nullable<String>,
    /// Filter by dockerfile path.
    pub dockerfile_path: Nullable<String>,
}

/// The query of `GET /v1/workflows/deployments/{name}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetDeployment {
    /// Scope serving status to this workflow.
    pub workflow_name: Nullable<String>,
}

/// The query of `GET /v1/workflows/deployments/{name}/workers`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDeploymentWorkers {
    /// Filter by worker activity.
    pub worker_status: Nullable<WorkerStatus>,
    /// Maximum number of workers to return.
    pub limit: Option<u32>,
    /// Cursor from a previous response's `next_cursor`.
    pub cursor: Nullable<String>,
}

/// The query of `GET /v1/workflows/deployments/{name}/logs`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetDeploymentLogs {
    /// Which stream to read.
    pub log_type: Option<DeploymentLogType>,
    /// Filter logs by worker name.
    pub worker_name: Nullable<String>,
    /// Filter logs by workflow name.
    pub workflow_name: Nullable<String>,
    /// Only return logs at or after this timestamp (ISO 8601).
    pub after: Nullable<String>,
    /// Only return logs before this timestamp (ISO 8601).
    pub before: Nullable<String>,
    /// First-page sort order; ignored when `cursor` is set.
    pub order: Option<LogOrder>,
    /// Pagination cursor from a previous response's `next_cursor`.
    pub cursor: Nullable<String>,
    /// Maximum number of logs to return.
    pub limit: Option<u32>,
}

/// The query of `GET /v1/workflows/deployments/{name}/logs/stream`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamDeploymentLogs {
    /// Filter logs by worker name.
    pub worker_name: Nullable<String>,
    /// Filter logs by workflow name.
    pub workflow_name: Nullable<String>,
    /// Start a fresh stream at this timestamp (ISO 8601); ignored when
    /// resuming via `last_event_id`.
    pub after: Nullable<String>,
    /// Resume from this cursor (a prior response's SSE id).
    pub last_event_id: Nullable<String>,
}
