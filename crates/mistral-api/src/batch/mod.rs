//! Batch jobs (`/v1/batch/jobs*`): create, list, get, delete and cancel
//! batch inference jobs, typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Batch::create`] sends one [`CreateBatchJobRequest`] and decodes the
//! response as [`BatchJob`]; [`Batch::list`] decodes
//! [`ListBatchJobsResponse`]; [`Batch::get`] and [`Batch::cancel`] decode
//! [`BatchJob`]; [`Batch::delete`] decodes [`DeleteBatchJobResponse`].
//! Decoding is lenient: every field is optional and unmodelled keys are kept
//! in `extra` and re-serialised unchanged.
//!
//! The [`extra`] submodule adds the high-level helper ported from
//! client-python `extra/batch/client.py` (JSONL builder/parser, job handle,
//! lifecycle primitives and the end-to-end `run`).

pub mod extra;

pub use extra::{
    BatchClient, BatchFailure, BatchInput, BatchInputFile, BatchItem, BatchJobHandle, BatchOutput,
    BatchRequestError, BatchResponseError, BatchResult, BatchSource, RunInput, RunOptions,
    WaitError, WaitOptions, is_running, is_terminal,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::files::encode_id;
use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of batch jobs.
const PATH: &str = "/v1/batch/jobs";

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// The wire names of the typed fields of [`CreateBatchJobRequest`]; a
/// top-level `extra` key reusing one of them is rejected before any
/// request.
const CREATE_TYPED_KEYS: [&str; 7] = [
    "endpoint",
    "input_files",
    "requests",
    "model",
    "agent_id",
    "metadata",
    "timeout_hours",
];

impl Client {
    /// Returns the batch jobs accessor.
    #[must_use]
    pub fn batch(&self) -> Batch<'_> {
        Batch { client: self }
    }
}

/// The typed accessor of the batch job endpoints.
#[derive(Clone, Copy, Debug)]
pub struct Batch<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

impl Batch<'_> {
    /// Lists batch jobs (`GET /v1/batch/jobs?page&page_size&...`); only the
    /// set query fields are sent, `status` as repeated params and `metadata`
    /// in Python's top-level explode form (`?key=value` per entry, Owner T2
    /// ruling Q2=A, plan seq 96162).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for a `metadata` key that is not a valid
    /// query key, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListBatchJobs,
        opts: &RequestOptions,
    ) -> Result<ListBatchJobsResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(model) = &query.model {
            request = request.query("model", model);
        }
        if let Some(agent_id) = &query.agent_id {
            request = request.query("agent_id", agent_id);
        }
        if let Some(metadata) = &query.metadata {
            for (key, value) in metadata {
                let rendered = match value.as_str() {
                    Some(text) => text.to_owned(),
                    None => {
                        serde_json::to_string(value).map_err(|source| Error::Decode { source })?
                    }
                };
                request = request.query(key, rendered);
            }
        }
        if let Some(created_after) = &query.created_after {
            request = request.query("created_after", created_after);
        }
        if let Some(created_by_me) = query.created_by_me {
            request = request.query("created_by_me", created_by_me.to_string());
        }
        if let Some(statuses) = &query.status {
            for status in statuses {
                request = request.query("status", status.as_str());
            }
        }
        if let Some(order_by) = &query.order_by {
            request = request.query("order_by", order_by.as_str());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates a batch job (`POST /v1/batch/jobs`, safe to retry).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request; otherwise any [`Error`]
    /// of [`Client::send`](crate::Client::send), with a 2xx body that is not
    /// a JSON object mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateBatchJobRequest,
        opts: &RequestOptions,
    ) -> Result<BatchJob, Error> {
        for key in CREATE_TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Retrieves one batch job (`GET /v1/batch/jobs/{job_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn get(&self, job_id: &str, opts: &RequestOptions) -> Result<BatchJob, Error> {
        self.get_with(job_id, &GetBatchJobQuery::default(), opts)
            .await
    }

    /// Retrieves one batch job (`GET /v1/batch/jobs/{job_id}`) with the
    /// `inline` query param of `query` ("return results inline in the
    /// response", additive since wave 10, plan seq 94889).
    ///
    /// # Errors
    ///
    /// As in [`Batch::get`].
    pub async fn get_with(
        &self,
        job_id: &str,
        query: &GetBatchJobQuery,
        opts: &RequestOptions,
    ) -> Result<BatchJob, Error> {
        let mut request = RawRequest::get(format!("{PATH}/{}", encode_id(job_id)?));
        request = nullable_query(request, "inline", &query.inline);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deletes one batch job (`DELETE /v1/batch/jobs/{job_id}`, unsafe).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn delete(
        &self,
        job_id: &str,
        opts: &RequestOptions,
    ) -> Result<DeleteBatchJobResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::delete(format!("{PATH}/{}", encode_id(job_id)?)),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Cancels one batch job (`POST /v1/batch/jobs/{job_id}/cancel`,
    /// unsafe).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn cancel(&self, job_id: &str, opts: &RequestOptions) -> Result<BatchJob, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{}/cancel", encode_id(job_id)?), Value::Null)
                    .idempotency(crate::Idempotency::Unsafe),
                opts,
            )
            .await?;
        decode(&response.body)
    }
}

/// The API endpoint a batch job runs: e.g. `"/v1/chat/completions"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiEndpoint {
    /// `"/v1/chat/completions"`.
    ChatCompletions,
    /// `"/v1/embeddings"`.
    Embeddings,
    /// `"/v1/fim/completions"`.
    FimCompletions,
    /// `"/v1/moderations"`.
    Moderations,
    /// `"/v1/chat/moderations"`.
    ChatModerations,
    /// `"/v1/ocr"`.
    Ocr,
    /// `"/v1/classifications"`.
    Classifications,
    /// `"/v1/chat/classifications"`.
    ChatClassifications,
    /// `"/v1/conversations"`.
    Conversations,
    /// `"/v1/audio/transcriptions"`.
    AudioTranscriptions,
    /// Any other endpoint path, kept as is.
    Unknown(String),
}

impl ApiEndpoint {
    fn as_str(&self) -> &str {
        match self {
            Self::ChatCompletions => "/v1/chat/completions",
            Self::Embeddings => "/v1/embeddings",
            Self::FimCompletions => "/v1/fim/completions",
            Self::Moderations => "/v1/moderations",
            Self::ChatModerations => "/v1/chat/moderations",
            Self::Ocr => "/v1/ocr",
            Self::Classifications => "/v1/classifications",
            Self::ChatClassifications => "/v1/chat/classifications",
            Self::Conversations => "/v1/conversations",
            Self::AudioTranscriptions => "/v1/audio/transcriptions",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ApiEndpoint {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ApiEndpoint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "/v1/chat/completions" => Self::ChatCompletions,
            "/v1/embeddings" => Self::Embeddings,
            "/v1/fim/completions" => Self::FimCompletions,
            "/v1/moderations" => Self::Moderations,
            "/v1/chat/moderations" => Self::ChatModerations,
            "/v1/ocr" => Self::Ocr,
            "/v1/classifications" => Self::Classifications,
            "/v1/chat/classifications" => Self::ChatClassifications,
            "/v1/conversations" => Self::Conversations,
            "/v1/audio/transcriptions" => Self::AudioTranscriptions,
            _ => Self::Unknown(value),
        })
    }
}

/// The status of a batch job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchJobStatus {
    /// `"QUEUED"`.
    Queued,
    /// `"RUNNING"`.
    Running,
    /// `"SUCCESS"`.
    Success,
    /// `"FAILED"`.
    Failed,
    /// `"TIMEOUT_EXCEEDED"`.
    TimeoutExceeded,
    /// `"CANCELLATION_REQUESTED"`.
    CancellationRequested,
    /// `"CANCELLED"`.
    Cancelled,
    /// Any other status, kept as is.
    Unknown(String),
}

impl BatchJobStatus {
    fn as_str(&self) -> &str {
        match self {
            Self::Queued => "QUEUED",
            Self::Running => "RUNNING",
            Self::Success => "SUCCESS",
            Self::Failed => "FAILED",
            Self::TimeoutExceeded => "TIMEOUT_EXCEEDED",
            Self::CancellationRequested => "CANCELLATION_REQUESTED",
            Self::Cancelled => "CANCELLED",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for BatchJobStatus {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BatchJobStatus {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "QUEUED" => Self::Queued,
            "RUNNING" => Self::Running,
            "SUCCESS" => Self::Success,
            "FAILED" => Self::Failed,
            "TIMEOUT_EXCEEDED" => Self::TimeoutExceeded,
            "CANCELLATION_REQUESTED" => Self::CancellationRequested,
            "CANCELLED" => Self::Cancelled,
            _ => Self::Unknown(value),
        })
    }
}

/// The ordering of `GET /v1/batch/jobs`: `"created"` or `"-created"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchJobOrderBy {
    /// `"created"` (ascending).
    Created,
    /// `"-created"` (descending, the default).
    DescCreated,
    /// Any other value, kept as is.
    Unknown(String),
}

impl BatchJobOrderBy {
    fn as_str(&self) -> &str {
        match self {
            Self::Created => "created",
            Self::DescCreated => "-created",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for BatchJobOrderBy {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BatchJobOrderBy {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "created" => Self::Created,
            "-created" => Self::DescCreated,
            _ => Self::Unknown(value),
        })
    }
}

/// One request line of a batch job: a `body` payload and an optional
/// `custom_id`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchRequest {
    /// The request payload sent to the endpoint.
    pub body: Map<String, Value>,
    /// The caller-chosen id echoed back in the results.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub custom_id: Nullable<String>,
    /// Every other field of the request line.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/batch/jobs`. `None`/`Absent` fields are omitted
/// from the wire body; `extra` is flattened last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateBatchJobRequest {
    /// The endpoint the batch runs.
    pub endpoint: ApiEndpoint,
    /// The `.jsonl` input files for batch inference.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub input_files: Nullable<Vec<String>>,
    /// Inline request lines, as an alternative to `input_files`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub requests: Nullable<Vec<BatchRequest>>,
    /// The model used for batch inference.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The agent id, for the deprecated agents API.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// Metadata associated with the job.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<std::collections::BTreeMap<String, String>>,
    /// The timeout of the job, in hours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_hours: Option<u32>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateBatchJobRequest {
    /// Builds a request for `endpoint` with every optional field absent.
    #[must_use]
    pub fn new(endpoint: ApiEndpoint) -> Self {
        Self {
            endpoint,
            input_files: Nullable::Absent,
            requests: Nullable::Absent,
            model: Nullable::Absent,
            agent_id: Nullable::Absent,
            metadata: Nullable::Absent,
            timeout_hours: None,
            extra: Map::new(),
        }
    }
}

/// The query of `GET /v1/batch/jobs`; only the set fields are sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListBatchJobs {
    /// The page number, 0-based.
    pub page: Option<u32>,
    /// The number of jobs per page.
    pub page_size: Option<u32>,
    /// Filter by model.
    pub model: Option<String>,
    /// Filter by agent id.
    pub agent_id: Option<String>,
    /// A metadata filter, sent in Python's top-level explode form (one
    /// `?key=value` pair per entry; Owner T2 ruling Q2=A, plan seq 96162).
    pub metadata: Option<Map<String, Value>>,
    /// Only jobs created after this RFC 3339 time.
    pub created_after: Option<String>,
    /// Only jobs created by the caller.
    pub created_by_me: Option<bool>,
    /// Filter by status, sent as repeated `status` params.
    pub status: Option<Vec<BatchJobStatus>>,
    /// The ordering, `"created"` or `"-created"`.
    pub order_by: Option<BatchJobOrderBy>,
}

/// The query of `GET /v1/batch/jobs/{job_id}` (`BatchJobGetRequest`):
/// `inline` asks the API to return the job results inline in the response.
#[derive(Clone, Debug, Default)]
pub struct GetBatchJobQuery {
    /// Return the results inline in the response.
    pub inline: Nullable<bool>,
}

/// One batch job (`object: "batch"`). Decoding is lenient: every field is
/// optional and unmodelled keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchJob {
    /// The job id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The input file ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_files: Vec<String>,
    /// The endpoint the job runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// The errors of the job.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<BatchError>,
    /// The job status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<BatchJobStatus>,
    /// The creation time, as a unix timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    /// The total number of requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_requests: Option<i64>,
    /// The completed requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_requests: Option<i64>,
    /// The succeeded requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub succeeded_requests: Option<i64>,
    /// The failed requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_requests: Option<i64>,
    /// The object type (`"batch"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The job metadata.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The model used for batch inference.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub model: Nullable<String>,
    /// The agent id, for the deprecated agents API.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub agent_id: Nullable<String>,
    /// The output file id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub output_file: Nullable<String>,
    /// The error file id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub error_file: Nullable<String>,
    /// The inline outputs.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub outputs: Nullable<Vec<Map<String, Value>>>,
    /// The start time, as a unix timestamp.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub started_at: Nullable<i64>,
    /// The completion time, as a unix timestamp.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<i64>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One error of a batch job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BatchError {
    /// The error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// How many requests failed with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// Every other field of the error.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/batch/jobs` (`object: "list"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListBatchJobsResponse {
    /// The total number of jobs matching the filters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    /// The jobs of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<BatchJob>,
    /// The object type (`"list"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `DELETE /v1/batch/jobs/{job_id}` (`object: "batch"`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteBatchJobResponse {
    /// The deleted job id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"batch"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Whether the job was deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
