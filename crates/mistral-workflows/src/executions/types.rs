//! Wire types of the workflows executions endpoints
//! (`/v1/workflows/executions/*`), mirroring
//! `mistralai/client/executions.py`. Decoding is lenient: every field is
//! optional and unmodelled keys are kept in `extra` and re-serialised
//! unchanged.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

use crate::control_plane::WorkflowExecutionStatus;
use crate::runs_events::{WorkflowEvent, WorkflowStreamError};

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

/// The source of the execution event stream (`EventSource` of `GET
/// /v1/workflows/executions/{execution_id}/stream`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventSource {
    /// `"DATABASE"`: replay from the stored history.
    Database,
    /// `"LIVE"`: only new events.
    Live,
    /// `"HYBRID"`: stored history then live.
    Hybrid,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    EventSource,
    Database => "DATABASE",
    Live => "LIVE",
    Hybrid => "HYBRID",
);

/// The first-page sort order of the execution logs (`GetWorkflowExecutionLogsOrder`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogOrder {
    /// `"asc"`: oldest first.
    Asc,
    /// `"desc"`: newest first.
    Desc,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(LogOrder, Asc => "asc", Desc => "desc");

/// The body of `POST /v1/workflows/executions/{execution_id}/signals`
/// (`SignalInvocationBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignalInvocation {
    /// The name of the signal to send.
    pub name: String,
    /// Input data for the signal, matching its schema.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input: Nullable<Value>,
    /// Cleartext technical values (ids, flags) for the code this call runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub call_context: Nullable<Map<String, Value>>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/executions/{execution_id}/queries`
/// (`QueryInvocationBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryInvocation {
    /// The name of the query to request.
    pub name: String,
    /// Input data for the query, matching its schema.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input: Nullable<Value>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/executions/{execution_id}/reset`
/// (`ResetInvocationBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResetInvocation {
    /// The event id to reset the execution to.
    pub event_id: i64,
    /// The reason for the reset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reason: Nullable<String>,
    /// Whether to exclude signals from the reset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_signals: Option<bool>,
    /// Whether to exclude updates from the reset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_updates: Option<bool>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/executions/{execution_id}/updates`
/// (`UpdateInvocationBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateInvocation {
    /// The name of the update to send.
    pub name: String,
    /// Input data for the update, matching its schema.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input: Nullable<Value>,
    /// Cleartext technical values (ids, flags) for the code this call runs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub call_context: Nullable<Map<String, Value>>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/executions/cancel` and `.../terminate`
/// (`BatchExecutionBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchExecutionBody {
    /// List of execution IDs to process.
    pub execution_ids: Vec<String>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../signals` (`SignalWorkflowResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignalWorkflowResponse {
    /// The acceptance message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../queries` (`QueryWorkflowResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryWorkflowResponse {
    /// The name of the query that was answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_name: Option<String>,
    /// The result of the query.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub result: Nullable<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../updates` (`UpdateWorkflowResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateWorkflowResponse {
    /// The name of the update that was accepted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_name: Option<String>,
    /// The result of the update, if available.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub result: Nullable<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One per-execution result of a batch cancel/terminate
/// (`BatchExecutionResult`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchExecutionResult {
    /// The outcome status for this execution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The error, when the execution could not be processed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub error: Nullable<String>,
    /// Every other field of the result.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/executions/cancel` and
/// `.../terminate` (`BatchExecutionResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchExecutionResponse {
    /// The per-execution results, keyed by execution id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub results: Option<BTreeMap<String, BatchExecutionResult>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One execution log record (`ExecutionLogRecord`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionLogRecord {
    /// The timestamp of the log (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The trace id of the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The span id of the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The severity of the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity_text: Option<String>,
    /// The log message body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The structured attributes of the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_attributes: Option<BTreeMap<String, String>>,
    /// Every other field of the record.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/executions/{execution_id}/logs`
/// (`ExecutionLogSearchResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionLogSearchResponse {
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

/// The response of `GET .../trace/info` (`ExecutionTraceInfoResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionTraceInfoResponse {
    /// The OpenTelemetry trace id, when a trace exists.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub otel_trace_id: Nullable<String>,
    /// Whether trace data is available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_trace_data: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The fields shared by the three `GET .../trace/*` responses
/// (`WorkflowExecutionTrace*Response`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionTraceBase {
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
    /// The workflow id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_id: Nullable<String>,
    /// The deployment name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_name: Nullable<String>,
    /// The parent execution id, if any.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub parent_execution_id: Nullable<String>,
    /// The run id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub run_id: Nullable<String>,
    /// The user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub user_id: Nullable<String>,
    /// The total duration in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub total_duration_ms: Nullable<i64>,
    /// The search keys (metadata) of the execution.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub search_keys: Nullable<BTreeMap<String, Nullable<String>>>,
}

/// The response of `GET .../trace/events`
/// (`WorkflowExecutionTraceEventsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowExecutionTraceEventsResponse {
    /// The shared trace fields.
    #[serde(flatten)]
    pub base: ExecutionTraceBase,
    /// The trace events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<Value>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../trace/otel`
/// (`WorkflowExecutionTraceOTelResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowExecutionTraceOtelResponse {
    /// The shared trace fields.
    #[serde(flatten)]
    pub base: ExecutionTraceBase,
    /// The OpenTelemetry trace id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub otel_trace_id: Nullable<String>,
    /// The raw `OTel` trace data.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub otel_trace_data: Nullable<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../trace/summary`
/// (`WorkflowExecutionTraceSummaryResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowExecutionTraceSummaryResponse {
    /// The shared trace fields.
    #[serde(flatten)]
    pub base: ExecutionTraceBase,
    /// The span tree of the execution.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub span_tree: Nullable<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of one SSE frame of `GET
/// /v1/workflows/executions/{execution_id}/stream`: one workflow event, a
/// stream error, or any other payload kept as the whole JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionStreamData {
    /// One workflow event payload.
    Event(WorkflowEvent),
    /// A stream error.
    Error(WorkflowStreamError),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Default for ExecutionStreamData {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

impl Serialize for ExecutionStreamData {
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

impl<'de> Deserialize<'de> for ExecutionStreamData {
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

/// One SSE frame of `GET /v1/workflows/executions/{execution_id}/stream`
/// (`StreamV1WorkflowsExecutionsExecutionIDStreamGetResponseBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionStreamFrame {
    /// The event name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The event payload.
    #[serde(default)]
    pub data: ExecutionStreamData,
    /// The SSE event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The SSE retry hint in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<i64>,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `data` payload of one SSE frame of `GET
/// /v1/workflows/executions/{execution_id}/logs/stream`: one log record, a
/// stream error, or any other payload kept as the whole JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionLogStreamData {
    /// One execution log record.
    Log(ExecutionLogRecord),
    /// A stream error.
    Error(WorkflowStreamError),
    /// Any other payload, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Default for ExecutionLogStreamData {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

impl Serialize for ExecutionLogStreamData {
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

impl<'de> Deserialize<'de> for ExecutionLogStreamData {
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

/// One SSE frame of `GET /v1/workflows/executions/{execution_id}/logs/stream`
/// (`StreamWorkflowExecutionLogsResponseBody`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExecutionLogStreamFrame {
    /// The event name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The SSE event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The log payload.
    #[serde(default)]
    pub data: ExecutionLogStreamData,
    /// Every other field of the frame.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/workflows/executions/{execution_id}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetExecution {
    /// Include the execution's search keys (metadata) in the response.
    pub include_search_keys: Option<bool>,
}

/// The query of `GET /v1/workflows/executions/{execution_id}/history`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetExecutionHistory {
    /// Whether to decode the payloads of the history entries.
    pub decode_payloads: Option<bool>,
}

/// The query of `GET /v1/workflows/executions/{execution_id}/stream`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamExecution {
    /// The source of the event stream.
    pub event_source: Nullable<EventSource>,
    /// The last event id already seen; resumes the stream.
    pub last_event_id: Nullable<String>,
}

/// The query of `GET /v1/workflows/executions/{execution_id}/logs`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetExecutionLogs {
    /// Filter logs by workflow run ID.
    pub run_id: Nullable<String>,
    /// Filter logs by activity ID.
    pub activity_id: Nullable<String>,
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

/// The query of `GET /v1/workflows/executions/{execution_id}/logs/stream`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamExecutionLogs {
    /// Filter logs by workflow run ID.
    pub run_id: Nullable<String>,
    /// Filter logs by activity ID.
    pub activity_id: Nullable<String>,
    /// Start a fresh stream at this timestamp (ISO 8601); ignored when
    /// resuming via `last_event_id`.
    pub after: Nullable<String>,
    /// Resume from this cursor (a prior response's SSE id).
    pub last_event_id: Nullable<String>,
}

/// The query of `GET /v1/workflows/executions/{execution_id}/trace/events`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetExecutionTraceEvents {
    /// Merge events that share an id.
    pub merge_same_id_events: Option<bool>,
    /// Include internal events.
    pub include_internal_events: Option<bool>,
}
