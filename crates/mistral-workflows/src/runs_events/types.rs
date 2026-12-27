//! Wire types of the workflows runs / events / metrics endpoints
//! (`/v1/workflows/runs*`, `/v1/workflows/events/*`,
//! `/v1/workflows/{workflow_name}/metrics`), mirroring
//! `mistralai/client/workflows_runs.py`, `workflows_events.py`, `events.py`
//! and `metrics.py`. Decoding is lenient: every field is optional and
//! unmodelled keys are kept in `extra` and re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

use crate::control_plane::WorkflowExecutionStatus;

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

/// The field to sort runs by (`SortBy`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunSortBy {
    /// `"start_time"`.
    StartTime,
    /// `"end_time"`.
    EndTime,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(RunSortBy, StartTime => "start_time", EndTime => "end_time");

/// The scope of the event stream (`scope` of `GET
/// /v1/workflows/events/stream`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventScope {
    /// `"activity"`.
    Activity,
    /// `"workflow"`.
    Workflow,
    /// `"*"`: both.
    All,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    EventScope,
    Activity => "activity",
    Workflow => "workflow",
    All => "*",
);

/// The type of one workflow event (`WorkflowEventType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowEventType {
    /// `"WORKFLOW_EXECUTION_STARTED"`.
    WorkflowExecutionStarted,
    /// `"WORKFLOW_EXECUTION_COMPLETED"`.
    WorkflowExecutionCompleted,
    /// `"WORKFLOW_EXECUTION_FAILED"`.
    WorkflowExecutionFailed,
    /// `"WORKFLOW_EXECUTION_CANCELED"`.
    WorkflowExecutionCanceled,
    /// `"WORKFLOW_EXECUTION_CONTINUED_AS_NEW"`.
    WorkflowExecutionContinuedAsNew,
    /// `"WORKFLOW_TASK_TIMED_OUT"`.
    WorkflowTaskTimedOut,
    /// `"WORKFLOW_TASK_FAILED"`.
    WorkflowTaskFailed,
    /// `"CUSTOM_TASK_STARTED"`.
    CustomTaskStarted,
    /// `"CUSTOM_TASK_IN_PROGRESS"`.
    CustomTaskInProgress,
    /// `"CUSTOM_TASK_COMPLETED"`.
    CustomTaskCompleted,
    /// `"CUSTOM_TASK_FAILED"`.
    CustomTaskFailed,
    /// `"CUSTOM_TASK_TIMED_OUT"`.
    CustomTaskTimedOut,
    /// `"CUSTOM_TASK_CANCELED"`.
    CustomTaskCanceled,
    /// `"ACTIVITY_TASK_STARTED"`.
    ActivityTaskStarted,
    /// `"ACTIVITY_TASK_COMPLETED"`.
    ActivityTaskCompleted,
    /// `"ACTIVITY_TASK_RETRYING"`.
    ActivityTaskRetrying,
    /// `"ACTIVITY_TASK_FAILED"`.
    ActivityTaskFailed,
    /// Any other type, kept as is.
    Unknown(String),
}

wire_string!(
    WorkflowEventType,
    WorkflowExecutionStarted => "WORKFLOW_EXECUTION_STARTED",
    WorkflowExecutionCompleted => "WORKFLOW_EXECUTION_COMPLETED",
    WorkflowExecutionFailed => "WORKFLOW_EXECUTION_FAILED",
    WorkflowExecutionCanceled => "WORKFLOW_EXECUTION_CANCELED",
    WorkflowExecutionContinuedAsNew => "WORKFLOW_EXECUTION_CONTINUED_AS_NEW",
    WorkflowTaskTimedOut => "WORKFLOW_TASK_TIMED_OUT",
    WorkflowTaskFailed => "WORKFLOW_TASK_FAILED",
    CustomTaskStarted => "CUSTOM_TASK_STARTED",
    CustomTaskInProgress => "CUSTOM_TASK_IN_PROGRESS",
    CustomTaskCompleted => "CUSTOM_TASK_COMPLETED",
    CustomTaskFailed => "CUSTOM_TASK_FAILED",
    CustomTaskTimedOut => "CUSTOM_TASK_TIMED_OUT",
    CustomTaskCanceled => "CUSTOM_TASK_CANCELED",
    ActivityTaskStarted => "ACTIVITY_TASK_STARTED",
    ActivityTaskCompleted => "ACTIVITY_TASK_COMPLETED",
    ActivityTaskRetrying => "ACTIVITY_TASK_RETRYING",
    ActivityTaskFailed => "ACTIVITY_TASK_FAILED",
);

/// One workflow execution without its result, as listed by `GET
/// /v1/workflows/runs` (`WorkflowExecutionWithoutResultResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowExecutionWithoutResult {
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
    /// Every other field of the execution.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/runs` (`WorkflowExecutionListResponse`,
/// deprecated in favour of `WorkflowRunListResponse` upstream; both shapes
/// decode into this lenient struct).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRunListResponse {
    /// A list of workflow executions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executions: Vec<WorkflowExecutionWithoutResult>,
    /// Token for the next page of results, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workflow event (`ListWorkflowEventResponseEvent` and the `data` of
/// one stream frame): the common fields of every event type, tagged by
/// `event_type`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowEvent {
    /// The event type tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_type: Option<WorkflowEventType>,
    /// Unique identifier for this event instance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    /// Unix timestamp in nanoseconds when the event was created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_timestamp: Option<i64>,
    /// Execution ID of the root workflow that initiated this chain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_workflow_exec_id: Option<String>,
    /// Execution ID of the parent workflow, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_workflow_exec_id: Option<String>,
    /// Execution ID of the workflow that emitted this event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_exec_id: Option<String>,
    /// Run ID of the workflow execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_run_id: Option<String>,
    /// The registered name of the workflow that emitted this event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/events/list`
/// (`ListWorkflowEventResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListWorkflowEventResponse {
    /// The events, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<WorkflowEvent>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One stream error of `GET /v1/workflows/events/stream`
/// (`WorkflowStreamError`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowStreamError {
    /// The error kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The error reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Every other field of the error.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of one SSE frame of `GET /v1/workflows/events/stream`
/// (`StreamEventSsePayload`): the event itself, a stream error, or any
/// other payload kept as the whole JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowStreamEventData {
    /// One workflow event payload.
    Event(WorkflowEvent),
    /// A stream error.
    Error(WorkflowStreamError),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for WorkflowStreamEventData {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Event(value) => value.serialize(serializer),
            Self::Error(value) => value.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for WorkflowStreamEventData {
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
        } else {
            match serde_json::from_value::<WorkflowEvent>(value.clone()) {
                Ok(parsed) => Self::Event(parsed),
                Err(_) => Self::Unknown(value),
            }
        })
    }
}

/// One SSE frame of `GET /v1/workflows/events/stream`: an `event` name and
/// the `data` payload (`StreamEventSsePayload`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowEventStreamFrame {
    /// The event name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The stream name of the payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<String>,
    /// The event payload.
    #[serde(default)]
    pub data: WorkflowStreamEventData,
    /// The workflow context of the payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_context: Option<Value>,
    /// The broker sequence number of the payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub broker_sequence: Option<i64>,
    /// The timestamp of the payload (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The metadata of the payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for WorkflowStreamEventData {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

/// A scalar metric with a single value (`ScalarMetric`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScalarMetric {
    /// The metric value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Every other field of the metric.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A time-series metric with timestamp-value pairs (`TimeSeriesMetric`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimeSeriesMetric {
    /// The `[timestamp, value]` pairs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Vec<Vec<Value>>>,
    /// Every other field of the metric.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/{workflow_name}/metrics`
/// (`WorkflowMetrics`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowMetrics {
    /// The number of executions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_count: Option<ScalarMetric>,
    /// The number of successful executions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success_count: Option<ScalarMetric>,
    /// The number of failed executions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_count: Option<ScalarMetric>,
    /// The average latency in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_latency_ms: Option<ScalarMetric>,
    /// The latency over time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_over_time: Option<TimeSeriesMetric>,
    /// The retry rate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_rate: Option<ScalarMetric>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/workflows/runs`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListRuns {
    /// Filter by workflow name or id.
    pub workflow_identifier: Nullable<String>,
    /// Filter by root execution id; returns the whole execution tree.
    pub root_execution_id: Nullable<String>,
    /// Search by workflow name, display name, or ID.
    pub search: Nullable<String>,
    /// Filter by workflow status (repeated `status` params).
    pub status: Option<Vec<WorkflowExecutionStatus>>,
    /// Filter by deployment name.
    pub deployment_name: Nullable<String>,
    /// Field to sort by.
    pub sort_by: Nullable<RunSortBy>,
    /// Sort direction.
    pub order: Option<crate::control_plane::WorkflowOrder>,
    /// Include runs with `start_time >=` this value (ISO 8601).
    pub start_time_after: Nullable<String>,
    /// Include runs with `start_time <=` this value (ISO 8601).
    pub start_time_before: Nullable<String>,
    /// Include runs with `end_time >=` this value (ISO 8601).
    pub end_time_after: Nullable<String>,
    /// Include runs with `end_time <=` this value (ISO 8601).
    pub end_time_before: Nullable<String>,
    /// Filter by user id; `"current"` is the authenticated user.
    pub user_id: Nullable<String>,
    /// Keep only runs of workflows tagged with all listed tags (repeated
    /// `workflow_tags` params).
    pub workflow_tags: Option<Vec<String>>,
    /// Exclude runs of workflows tagged with any of the listed tags
    /// (repeated `exclude_workflow_tags` params).
    pub exclude_workflow_tags: Option<Vec<String>>,
    /// Include runs of internal/technical workflows.
    pub include_internal: Option<bool>,
    /// Number of items per page.
    pub page_size: Option<u32>,
    /// Token for the next page of results.
    pub next_page_token: Nullable<String>,
    /// Filter executions by search key as repeated `search_key` entries
    /// (max 3, AND'd together).
    pub search_key: Option<Vec<String>>,
}

/// The query of `GET /v1/workflows/runs/{run_id}/history`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetRunHistory {
    /// Whether to decode the payloads of the history entries.
    pub decode_payloads: Option<bool>,
}

/// The query of `GET /v1/workflows/events/list`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListWorkflowEvents {
    /// Execution ID of the root workflow that initiated this chain.
    pub root_workflow_exec_id: Nullable<String>,
    /// Execution ID of the workflow that emitted the events.
    pub workflow_exec_id: Nullable<String>,
    /// Run ID of the workflow that emitted the events.
    pub workflow_run_id: Nullable<String>,
    /// Maximum number of events to return.
    pub limit: Option<u32>,
    /// Cursor for pagination.
    pub cursor: Nullable<String>,
}

/// The query of `GET /v1/workflows/events/stream`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamEvents {
    /// The event scope.
    pub scope: Option<EventScope>,
    /// Filter by activity name.
    pub activity_name: Option<String>,
    /// Filter by activity id.
    pub activity_id: Option<String>,
    /// Filter by workflow name.
    pub workflow_name: Option<String>,
    /// Filter by workflow execution id.
    pub workflow_exec_id: Option<String>,
    /// Filter by root workflow execution id.
    pub root_workflow_exec_id: Option<String>,
    /// Filter by parent workflow execution id.
    pub parent_workflow_exec_id: Option<String>,
    /// The stream name to read.
    pub stream: Option<String>,
    /// The first sequence number to read.
    pub start_seq: Option<i64>,
    /// Metadata filters, sent in Python's top-level explode form (one
    /// `?key=value` pair per entry; Owner T2 ruling Q2=A, plan seq 96162).
    pub metadata_filters: Nullable<Map<String, Value>>,
    /// Filter by event types (repeated `workflow_event_types` params).
    pub workflow_event_types: Option<Vec<WorkflowEventType>>,
    /// The last event id already seen.
    pub last_event_id: Nullable<String>,
}

/// The query of `GET /v1/workflows/{workflow_name}/metrics`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetWorkflowMetrics {
    /// Filter workflows started after this time (ISO 8601).
    pub start_time: Nullable<String>,
    /// Filter workflows started before this time (ISO 8601).
    pub end_time: Nullable<String>,
}

/// The query of `GET /v1/workflows/runs/{run_id}/history/stream`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StreamRunHistory {
    /// Decode the event payloads server-side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decode_payloads: Option<bool>,
    /// Resume after this event id, sent as the `last_event_id` query
    /// parameter.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub last_event_id_query_parameter: Nullable<String>,
    /// Resume after this event id, sent as the `Last-Event-ID` header;
    /// takes precedence over the query parameter.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub last_event_id: Nullable<String>,
}

/// One SSE frame of the run-history stream
/// (`StreamRunHistoryResponseBody`); `event` and `data` are passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunHistoryStreamFrame {
    /// The event payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<Value>,
    /// The SSE event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The SSE retry hint (ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<i64>,
    /// The SSE data payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl RunHistoryStreamFrame {
    /// The stream error of an `error` frame (upstream `StreamError`:
    /// `{"error": …, "reason": …}` carried in `data`), when `data` is an
    /// object with both a non-null `error` and `reason`. `None` for
    /// history-event and `done` payloads.
    #[must_use]
    pub fn stream_error(&self) -> Option<WorkflowStreamError> {
        let value = self.data.as_ref()?;
        let has = |key: &str| value.get(key).is_some_and(|v| !v.is_null());
        if has("error") && has("reason") {
            serde_json::from_value::<WorkflowStreamError>(value.clone()).ok()
        } else {
            None
        }
    }
}
