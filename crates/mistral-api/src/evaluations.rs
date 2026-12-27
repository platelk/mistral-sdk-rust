//! Evaluations (`POST /v1/observability/pipelines`, `GET
//! /v1/observability/pipelines`, `GET|PUT|DELETE
//! /v1/observability/pipelines/{pipeline_id}`, `GET
//! /v1/observability/projects`, `GET
//! /v1/observability/projects/{project_slug}`, `GET
//! /v1/observability/projects/{project_slug}/evaluations_v2`, `GET
//! /v1/observability/evaluations_v2/{evaluation_slug}`, `POST
//! /v1/observability/evaluations_v2/{evaluation_slug}/runs/search`, `POST
//! /v1/observability/evaluations_v2/{evaluation_slug}/runs/compare`, `POST
//! /v1/observability/evaluation-runs_v2/search`, `GET
//! /v1/observability/evaluation-runs_v2/{run_id}`, `GET|POST
//! /v1/observability/evaluation-runs_v2/{run_id}/statistics[/compute]`,
//! `GET /v1/observability/evaluation-runs_v2/{run_id}/records/{record_id}`,
//! `POST /v1/observability/evaluation-runs_v2/{run_id}/records/search`),
//! typed on top of [`Client::send`](crate::Client::send). Decoding is
//! lenient: response fields are optional and unmodelled keys are kept in
//! `extra` and re-serialised unchanged. Selectors, definitions, filter
//! inputs, run/record payloads and statistics are passthrough JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawBody, RawRequest, RequestOptions};

/// The endpoint path of the pipelines API.
const PIPELINES_PATH: &str = "/v1/observability/pipelines";

/// The endpoint path of the projects API.
const PROJECTS_PATH: &str = "/v1/observability/projects";

/// The endpoint path of the evaluations v2 API.
const EVALUATIONS_PATH: &str = "/v1/observability/evaluations_v2";

/// The endpoint path of the evaluation runs v2 API.
const RUNS_PATH: &str = "/v1/observability/evaluation-runs_v2";

/// The wire names of the typed fields of [`CreatePipelineRequest`].
const CREATE_PIPELINE_TYPED_KEYS: [&str; 5] =
    ["name", "description", "selectors", "definitions", "enabled"];

/// The wire names of the typed fields of [`UpdatePipelineRequest`].
const UPDATE_PIPELINE_TYPED_KEYS: [&str; 5] =
    ["name", "description", "selectors", "definitions", "enabled"];

/// The wire names of the typed fields of [`RunSearchRequest`].
const RUN_SEARCH_TYPED_KEYS: [&str; 3] = ["page_size", "page", "evaluation_run_filter_input"];

/// The wire names of the typed fields of [`CompareRunsRequest`].
const COMPARE_TYPED_KEYS: [&str; 2] = ["baseline_run_id", "candidate_run_ids"];

/// The wire names of the typed fields of [`RecordSearchRequest`].
const RECORD_SEARCH_TYPED_KEYS: [&str; 3] =
    ["page_size", "page", "evaluation_run_record_filter_input"];

/// The wire names of the typed fields of [`ComputeStatisticsRequest`].
const COMPUTE_STATS_TYPED_KEYS: [&str; 1] = ["evaluation_run_record_filter_input"];

impl Client {
    /// Returns the evaluations accessor.
    #[must_use]
    pub fn evaluations(&self) -> Evaluations<'_> {
        Evaluations { client: self }
    }
}

/// The typed accessor of `/v1/observability/{pipelines,projects,
/// evaluations_v2,evaluation-runs_v2}*`.
#[derive(Clone, Copy, Debug)]
pub struct Evaluations<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`; an empty (204) body decodes
/// as `T::default()`.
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

/// One page of a paginated list (`PaginatedResult<T>`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    /// The number of items on this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The items of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<T>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The cursor of the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One pipeline (`Pipeline`); selectors and pipeline configs are
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pipeline {
    /// The pipeline id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The pipeline name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The pipeline slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The pipeline description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Whether the pipeline is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The creator id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub creator_id: Nullable<String>,
    /// The pipeline config selectors, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selectors: Vec<Value>,
    /// The pipeline configs, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_configs: Vec<Value>,
    /// Every other field of the pipeline.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/observability/pipelines`
/// (`CreatePipelineRequest`); selectors and definitions are passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreatePipelineRequest {
    /// The pipeline name.
    pub name: String,
    /// The pipeline description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The pipeline config selectors, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selectors: Vec<Value>,
    /// The judge definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<Value>,
    /// Whether the pipeline is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PUT /v1/observability/pipelines/{pipeline_id}`
/// (`UpdatePipelineRequest`); selectors and definitions are passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdatePipelineRequest {
    /// The new pipeline name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The new pipeline description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The new pipeline config selectors, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub selectors: Nullable<Vec<Value>>,
    /// The new judge definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub definitions: Nullable<Vec<Value>>,
    /// Whether the pipeline is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/observability/pipelines`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListPipelinesQuery {
    /// Keep only enabled/disabled pipelines.
    #[serde(skip_serializing_if = "Nullable::is_absent")]
    pub enabled: Nullable<bool>,
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The name/slug search query.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub q: Nullable<String>,
}

/// The response of `GET /v1/observability/pipelines` (`PipelinesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelinesResponse {
    /// The page of pipelines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipelines: Option<Page<Pipeline>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One project (`Project`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// The project id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The creator id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The project name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The project slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The project description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Whether the project is a favourite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_favorite: Option<bool>,
    /// Every other field of the project.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/observability/projects`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListProjectsQuery {
    /// The name/slug search query.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub q: Nullable<String>,
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// The response of `GET /v1/observability/projects` (`Projects`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectsResponse {
    /// The page of projects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projects: Option<Page<Project>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One evaluation (`EvaluationV2`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EvaluationV2 {
    /// The evaluation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The creator id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The project id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The evaluation name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The evaluation slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The evaluation description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The evaluation tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Whether the evaluation is a favourite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_favorite: Option<bool>,
    /// Every other field of the evaluation.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET
/// /v1/observability/projects/{project_slug}/evaluations_v2`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListEvaluationsQuery {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// The response of `GET
/// /v1/observability/projects/{project_slug}/evaluations_v2`
/// (`EvaluationsV2`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EvaluationsV2Response {
    /// The page of evaluations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evaluations: Option<Page<EvaluationV2>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/evaluations_v2/{evaluation_slug}/runs/search` and of
/// `POST /v1/observability/evaluation-runs_v2/search`; the filter input
/// is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunSearchRequest {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The run filter input, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub evaluation_run_filter_input: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/evaluations_v2/{evaluation_slug}/runs/compare`
/// (`CompareEvaluationRunsRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompareRunsRequest {
    /// The baseline run id.
    pub baseline_run_id: String,
    /// The candidate run ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidate_run_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The execution status of one evaluation run record
/// (`RecordExecutionStatus`): the wire values of the `statuses` filter of
/// the record search and of the statistics compute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordExecutionStatus {
    /// `"in_progress"`.
    InProgress,
    /// `"completed"`.
    Completed,
    /// `"failed"`.
    Failed,
    /// `"waiting"`.
    Waiting,
    /// Any other value, kept as is.
    Unknown(String),
}

impl RecordExecutionStatus {
    /// The wire string of this status.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Waiting => "waiting",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for RecordExecutionStatus {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RecordExecutionStatus {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "in_progress" => Self::InProgress,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "waiting" => Self::Waiting,
            _ => Self::Unknown(value),
        })
    }
}

/// Per-record live generation counters reported on heartbeats while a
/// record is in flight (`ActiveRecordProgress`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveRecordProgress {
    /// The input record id.
    pub input_record_id: String,
    /// The completed generations of this record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_generations: Option<i64>,
    /// The failed generations of this record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_generations: Option<i64>,
    /// The running generations of this record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_generations: Option<i64>,
    /// The total generations of this record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_generations: Option<i64>,
    /// Every other field of the progress entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The ephemeral live progress snapshot reported by a running client on
/// heartbeats (`RunProgressSnapshot`). Cleared when the run reaches a
/// terminal status; older clients omit it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunProgressSnapshot {
    /// The completed generations of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_generations: Option<i64>,
    /// The failed generations of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_generations: Option<i64>,
    /// The running generations of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_generations: Option<i64>,
    /// The total generations of the run.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub total_generations: Nullable<i64>,
    /// The currently active records (up to 50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_records: Option<Vec<ActiveRecordProgress>>,
    /// The total number of active records.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub active_records_total: Nullable<i64>,
    /// Every other field of the snapshot.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One evaluation run (`EvaluationRunV2Response`); the deep fields are
/// kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EvaluationRun {
    /// The run id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The creator id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The evaluation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evaluation_id: Option<String>,
    /// The run name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The expected total number of input records in this run. Null for
    /// runs created before this counter existed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input_record_count: Nullable<i64>,
    /// The timestamp of the most recent liveness heartbeat while the run
    /// is in flight (ISO 8601). Null when the client never sent a
    /// heartbeat.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub last_heartbeat_at: Nullable<String>,
    /// The short machine-readable reason when a run settled abnormally
    /// (for example `heartbeat_timeout`).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status_reason: Nullable<String>,
    /// The ephemeral live progress snapshot reported by the running
    /// worker. Cleared once the run reaches a terminal status.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub progress_snapshot: Nullable<RunProgressSnapshot>,
    /// Every other field of the run.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of the run searches (`ListEvaluationRunsResponse`,
/// `SearchAllEvaluationRunsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunsResponse {
    /// The page of runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<Page<EvaluationRun>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST
/// /v1/observability/evaluations_v2/{evaluation_slug}/runs/compare`
/// (`EvaluationRunsComparison`); the compared runs are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunsComparison {
    /// The baseline run, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Value>,
    /// The compared candidates, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One bin of a numeric evaluator's score histogram (`HistogramBin`): the
/// scores from `start` up to `end`. A bin includes `start` and excludes
/// `end`, except the last bin, which includes `end`; the first and last
/// bins also count the scores below and above the range.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HistogramBin {
    /// The inclusive lower bound of the bin.
    pub start: f64,
    /// The exclusive upper bound of the bin (inclusive on the last bin).
    pub end: f64,
    /// The number of scores in the bin.
    pub count: i64,
    /// Every other field of the bin.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The statistics of one numeric evaluator (`NumericStatistics`); a value
/// of the [`RunStatistics::statistics`] map decodes into this shape. The
/// per-score `values` stay passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NumericStatistics {
    /// The statistics type, `"numeric"`.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The per-score values, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub values: Nullable<Vec<Value>>,
    /// The number of scored samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_count: Option<i64>,
    /// The average score.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub avg: Nullable<f64>,
    /// The minimum score.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub min: Nullable<f64>,
    /// The maximum score.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max: Nullable<f64>,
    /// The standard deviation of the scores.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub std: Nullable<f64>,
    /// The number of scores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The expected number of scores.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expected_count: Nullable<i64>,
    /// The number of failed tasks.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub task_error_count: Nullable<i64>,
    /// The number of failed scorers.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub scorer_error_count: Nullable<i64>,
    /// The standard error of the average.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub std_error: Nullable<f64>,
    /// The score histogram bins.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub histogram: Nullable<Vec<HistogramBin>>,
    /// Every other field of the statistics.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET|POST
/// /v1/observability/evaluation-runs_v2/{run_id}/statistics[/compute]`
/// (`RunStatisticsResponse`); the per-evaluator statistics are
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunStatistics {
    /// The run id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// The per-evaluator statistics, passthrough JSON.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub statistics: Map<String, Value>,
    /// The goal results, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub goal_results: Nullable<Map<String, Value>>,
    /// Whether the run passed its goals.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub passed: Nullable<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/evaluation-runs_v2/{run_id}/statistics/compute`;
/// the filter input is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ComputeStatisticsRequest {
    /// The record filter input, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub evaluation_run_record_filter_input: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One evaluation run record (`EvaluationRunRecordV2Response`); the
/// input/output payloads are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    /// The record id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The record input, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input: Nullable<Value>,
    /// The dataset record id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub dataset_record_id: Nullable<String>,
    /// Every other field of the record.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/evaluation-runs_v2/{run_id}/records/search`; the
/// filter input is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordSearchRequest {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The record filter input, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub evaluation_run_record_filter_input: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST
/// /v1/observability/evaluation-runs_v2/{run_id}/records/search`
/// (`ListEvaluationRunRecordsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordsResponse {
    /// The page of records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records: Option<Page<RunRecord>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The page query of the POST run/records search routes
/// (`POST /v1/observability/evaluations_v2/{evaluation_slug}/runs/search`,
/// `POST /v1/observability/evaluation-runs_v2/search`,
/// `POST /v1/observability/evaluation-runs_v2/{run_id}/records/search`),
/// additive since wave 10 (Owner T2 ruling Q1=A, plan seq 96162);
/// client-python sends `page_size`/`page` as query parameters on them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageQuery {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// Appends the optional query pairs of a paginated list.
fn add_page_query(request: RawRequest, page_size: Option<u32>, page: Option<u32>) -> RawRequest {
    let mut request = request;
    if let Some(page_size) = page_size {
        request = request.query("page_size", page_size.to_string());
    }
    if let Some(page) = page {
        request = request.query("page", page.to_string());
    }
    request
}

impl Evaluations<'_> {
    /// Creates a pipeline (`POST /v1/observability/pipelines`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the pipeline shape mapped to [`Error::Decode`].
    pub async fn create_pipeline(
        &self,
        req: &CreatePipelineRequest,
        opts: &RequestOptions,
    ) -> Result<Pipeline, Error> {
        let body = build_body(req, &req.extra, &CREATE_PIPELINE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PIPELINES_PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists pipelines (`GET /v1/observability/pipelines`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the pipelines response shape
    /// mapped to [`Error::Decode`].
    pub async fn list_pipelines(
        &self,
        query: &ListPipelinesQuery,
        opts: &RequestOptions,
    ) -> Result<PipelinesResponse, Error> {
        let mut request = RawRequest::get(PIPELINES_PATH);
        if let Nullable::Value(enabled) = &query.enabled {
            request = request.query("enabled", enabled.to_string());
        }
        if query.enabled == Nullable::Null {
            request = request.query("enabled", String::new());
        }
        if let Nullable::Value(from) = &query.from {
            request = request.query("from", from.clone());
        }
        if query.from == Nullable::Null {
            request = request.query("from", String::new());
        }
        if let Nullable::Value(to) = &query.to {
            request = request.query("to", to.clone());
        }
        if query.to == Nullable::Null {
            request = request.query("to", String::new());
        }
        if let Nullable::Value(q) = &query.q {
            request = request.query("q", q.clone());
        }
        if query.q == Nullable::Null {
            request = request.query("q", String::new());
        }
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one pipeline (`GET
    /// /v1/observability/pipelines/{pipeline_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `pipeline_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn get_pipeline(
        &self,
        pipeline_id: &str,
        opts: &RequestOptions,
    ) -> Result<Pipeline, Error> {
        let id = encode_segment(pipeline_id, "pipeline_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PIPELINES_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one pipeline (`PUT
    /// /v1/observability/pipelines/{pipeline_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `pipeline_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Evaluations::list_pipelines`].
    pub async fn update_pipeline(
        &self,
        pipeline_id: &str,
        req: &UpdatePipelineRequest,
        opts: &RequestOptions,
    ) -> Result<Pipeline, Error> {
        let id = encode_segment(pipeline_id, "pipeline_id")?;
        let body = build_body(req, &req.extra, &UPDATE_PIPELINE_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PIPELINES_PATH}/{id}"));
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deletes one pipeline (`DELETE
    /// /v1/observability/pipelines/{pipeline_id}`); the API answers `204`
    /// with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `pipeline_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn delete_pipeline(
        &self,
        pipeline_id: &str,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let id = encode_segment(pipeline_id, "pipeline_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PIPELINES_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists projects (`GET /v1/observability/projects`).
    ///
    /// # Errors
    ///
    /// As in [`Evaluations::list_pipelines`].
    pub async fn list_projects(
        &self,
        query: &ListProjectsQuery,
        opts: &RequestOptions,
    ) -> Result<ProjectsResponse, Error> {
        let mut request = RawRequest::get(PROJECTS_PATH);
        if let Nullable::Value(q) = &query.q {
            request = request.query("q", q.clone());
        }
        if query.q == Nullable::Null {
            request = request.query("q", String::new());
        }
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one project (`GET
    /// /v1/observability/projects/{project_slug}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `project_slug` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn get_project(
        &self,
        project_slug: &str,
        opts: &RequestOptions,
    ) -> Result<Project, Error> {
        let slug = encode_segment(project_slug, "project_slug")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PROJECTS_PATH}/{slug}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the evaluations of one project (`GET
    /// /v1/observability/projects/{project_slug}/evaluations_v2`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `project_slug` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn list_evaluations(
        &self,
        project_slug: &str,
        query: &ListEvaluationsQuery,
        opts: &RequestOptions,
    ) -> Result<EvaluationsV2Response, Error> {
        let slug = encode_segment(project_slug, "project_slug")?;
        let request = add_page_query(
            RawRequest::get(format!("{PROJECTS_PATH}/{slug}/evaluations_v2")),
            query.page_size,
            query.page,
        );
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one evaluation (`GET
    /// /v1/observability/evaluations_v2/{evaluation_slug}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `evaluation_slug` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn get_evaluation(
        &self,
        evaluation_slug: &str,
        opts: &RequestOptions,
    ) -> Result<EvaluationV2, Error> {
        let slug = encode_segment(evaluation_slug, "evaluation_slug")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{EVALUATIONS_PATH}/{slug}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Searches the runs of one evaluation (`POST
    /// /v1/observability/evaluations_v2/{evaluation_slug}/runs/search`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `evaluation_slug` is empty/`.`/`..`
    /// or an `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Evaluations::list_pipelines`].
    pub async fn search_runs(
        &self,
        evaluation_slug: &str,
        req: &RunSearchRequest,
        opts: &RequestOptions,
    ) -> Result<RunsResponse, Error> {
        self.search_runs_with(evaluation_slug, req, &PageQuery::default(), opts)
            .await
    }

    /// As in [`Evaluations::search_runs`], with the optional
    /// `page_size`/`page` query parameters that client-python sends on
    /// this route (additive; Owner T2 ruling Q1=A, plan seq 96162). The
    /// request body is unchanged and the plain method sends no query
    /// string.
    ///
    /// # Errors
    ///
    /// As in [`Evaluations::search_runs`].
    pub async fn search_runs_with(
        &self,
        evaluation_slug: &str,
        req: &RunSearchRequest,
        query: &PageQuery,
        opts: &RequestOptions,
    ) -> Result<RunsResponse, Error> {
        let slug = encode_segment(evaluation_slug, "evaluation_slug")?;
        let body = build_body(req, &req.extra, &RUN_SEARCH_TYPED_KEYS)?;
        let mut request =
            RawRequest::post_json(format!("{EVALUATIONS_PATH}/{slug}/runs/search"), body);
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Compares runs of one evaluation (`POST
    /// /v1/observability/evaluations_v2/{evaluation_slug}/runs/compare`).
    ///
    /// **Deprecated**: this route has no counterpart in upstream
    /// client-python @ `b53a00c8` (slice plan seq 90260). It is kept for
    /// backward compatibility with existing consumers (hivemind-v2,
    /// axiomrift) pending a removal ruling; new code should not call it.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `evaluation_slug` is empty/`.`/`..`
    /// or an `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Evaluations::list_pipelines`].
    #[deprecated(
        since = "0.2.1",
        note = "no upstream counterpart in client-python @ b53a00c8; kept for backward compatibility pending a removal ruling (plan seq 90260)"
    )]
    pub async fn compare_runs(
        &self,
        evaluation_slug: &str,
        req: &CompareRunsRequest,
        opts: &RequestOptions,
    ) -> Result<RunsComparison, Error> {
        let slug = encode_segment(evaluation_slug, "evaluation_slug")?;
        let body = build_body(req, &req.extra, &COMPARE_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{EVALUATIONS_PATH}/{slug}/runs/compare"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Searches all evaluation runs (`POST
    /// /v1/observability/evaluation-runs_v2/search`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in
    /// [`Evaluations::list_pipelines`].
    pub async fn search_all_runs(
        &self,
        req: &RunSearchRequest,
        opts: &RequestOptions,
    ) -> Result<RunsResponse, Error> {
        self.search_all_runs_with(req, &PageQuery::default(), opts)
            .await
    }

    /// As in [`Evaluations::search_all_runs`], with the optional
    /// `page_size`/`page` query parameters that client-python sends on
    /// this route (additive; Owner T2 ruling Q1=A, plan seq 96162). The
    /// request body is unchanged and the plain method sends no query
    /// string.
    ///
    /// # Errors
    ///
    /// As in [`Evaluations::search_all_runs`].
    pub async fn search_all_runs_with(
        &self,
        req: &RunSearchRequest,
        query: &PageQuery,
        opts: &RequestOptions,
    ) -> Result<RunsResponse, Error> {
        let body = build_body(req, &req.extra, &RUN_SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{RUNS_PATH}/search"), body);
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one evaluation run (`GET
    /// /v1/observability/evaluation-runs_v2/{run_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn get_run(
        &self,
        run_id: &str,
        opts: &RequestOptions,
    ) -> Result<EvaluationRun, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{RUNS_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the statistics of one run (`GET
    /// /v1/observability/evaluation-runs_v2/{run_id}/statistics`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Evaluations::list_pipelines`].
    pub async fn get_run_statistics(
        &self,
        run_id: &str,
        opts: &RequestOptions,
    ) -> Result<RunStatistics, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{RUNS_PATH}/{id}/statistics")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Computes filtered statistics of one run (`POST
    /// /v1/observability/evaluation-runs_v2/{run_id}/statistics/compute`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Evaluations::list_pipelines`].
    pub async fn compute_run_statistics(
        &self,
        run_id: &str,
        req: &ComputeStatisticsRequest,
        opts: &RequestOptions,
    ) -> Result<RunStatistics, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let body = build_body(req, &req.extra, &COMPUTE_STATS_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{RUNS_PATH}/{id}/statistics/compute"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one record of one run (`GET
    /// /v1/observability/evaluation-runs_v2/{run_id}/records/{record_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` or `record_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Evaluations::list_pipelines`].
    pub async fn get_run_record(
        &self,
        run_id: &str,
        record_id: &str,
        opts: &RequestOptions,
    ) -> Result<RunRecord, Error> {
        let run = encode_segment(run_id, "run_id")?;
        let record = encode_segment(record_id, "record_id")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{RUNS_PATH}/{run}/records/{record}")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Searches the records of one run (`POST
    /// /v1/observability/evaluation-runs_v2/{run_id}/records/search`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Evaluations::list_pipelines`].
    pub async fn search_run_records(
        &self,
        run_id: &str,
        req: &RecordSearchRequest,
        opts: &RequestOptions,
    ) -> Result<RecordsResponse, Error> {
        self.search_run_records_with(run_id, req, &PageQuery::default(), opts)
            .await
    }

    /// As in [`Evaluations::search_run_records`], with the optional
    /// `page_size`/`page` query parameters that client-python sends on
    /// this route (additive; Owner T2 ruling Q1=A, plan seq 96162). The
    /// request body is unchanged and the plain method sends no query
    /// string.
    ///
    /// # Errors
    ///
    /// As in [`Evaluations::search_run_records`].
    pub async fn search_run_records_with(
        &self,
        run_id: &str,
        req: &RecordSearchRequest,
        query: &PageQuery,
        opts: &RequestOptions,
    ) -> Result<RecordsResponse, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let body = build_body(req, &req.extra, &RECORD_SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{RUNS_PATH}/{id}/records/search"), body);
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
