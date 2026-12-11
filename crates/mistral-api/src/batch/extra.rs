//! High-level batch helper — the Rust port of client-python
//! `extra/batch/client.py`.
//!
//! The Batch API is one generic mechanism (upload a JSONL of requests, poll
//! the job, download a JSONL of responses) parameterized by `endpoint`. Only
//! the request/response bodies vary per endpoint; the line envelope
//! (`custom_id`/`body` on input, `custom_id`/`response.body`/`error` on
//! output) and the upload/create/poll/download lifecycle are invariant.
//!
//! The layer is split so it fits any lifecycle shape:
//!
//! * Pure wire format — [`BatchInput`] / [`BatchOutput`]. No I/O. Build the
//!   input JSONL from typed bodies (or pass raw bytes through), parse the
//!   output JSONL into typed responses plus per-`custom_id` errors.
//! * Job handle — [`BatchJobHandle`]. A serializable snapshot of one created
//!   job (just the [`BatchJob`] data). Drive it through the client:
//!   [`BatchClient::create`]/[`BatchClient::get`] return one, and
//!   `wait`/`stream_results`/`output`/`cancel` take one.
//! * Lifecycle primitives — [`BatchClient::upload`], `create`, `get`,
//!   `refresh`, `wait`, `cancel`, `stream_results`, `output`, `download`,
//!   `signed_url`, `delete`. Thin and single-shot, so an external driver can
//!   own the cadence.
//! * Convenience — [`BatchClient::run`] composes the primitives into one
//!   blocking create -> poll -> materialized [`BatchResult`] call and adds
//!   whole-job retry.
//!
//! Bind the per-endpoint response model at construction (it defaults to
//! [`serde_json::Value`] for untyped use):
//!
//! ```no_run
//! # use mistral_api::batch::extra::BatchClient;
//! # use mistral_api::batch::ApiEndpoint;
//! # use mistral_api::Client;
//! # fn f(client: &Client) {
//! let batch = BatchClient::<serde_json::Value>::new(client, ApiEndpoint::Embeddings);
//! # let _ = batch;
//! # }
//! ```
//!
//! Polling uses [`tokio::time`], so tests with
//! `#[tokio::test(start_paused = true)]` get a deterministic clock: sleeps
//! auto-advance and no real time passes (no sleep races).

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::batch::{ApiEndpoint, BatchJob, BatchJobStatus, BatchRequest, CreateBatchJobRequest};
use crate::files::{FilePurpose, UploadFile};
use crate::{Client, Error, Nullable, RawStream, RequestOptions, StreamOptions};

/// The default filename of an uploaded batch input file.
const DEFAULT_INPUT_FILE_NAME: &str = "batch_input.jsonl";

/// Whether a job status is still in flight (`QUEUED`, `RUNNING`,
/// `CANCELLATION_REQUESTED`).
#[must_use]
pub fn is_running(status: &BatchJobStatus) -> bool {
    matches!(
        status,
        BatchJobStatus::Queued | BatchJobStatus::Running | BatchJobStatus::CancellationRequested
    )
}

/// Whether a job status has settled; unknown/future statuses count as
/// terminal so a poll loop can stop.
#[must_use]
pub fn is_terminal(status: &BatchJobStatus) -> bool {
    !is_running(status)
}

/// Collapses a [`Nullable`] file id to an optional string, discarding
/// `Absent`/`Null`.
fn file_id(value: &Nullable<String>) -> Option<String> {
    match value {
        Nullable::Value(id) => Some(id.clone()),
        Nullable::Absent | Nullable::Null => None,
    }
}

// ---------------------------------------------------------------------------
// Pure wire format (no I/O)
// ---------------------------------------------------------------------------

/// Input JSONL for a batch, in memory. Pure and synchronous — owns the input
/// wire format and nothing else.
///
/// Build it via a factory; the object holds the serialized bytes and derives
/// both views ([`BatchInput::to_jsonl_bytes`] for upload,
/// [`BatchInput::to_requests`] for an inline job):
///
/// * [`BatchInput::from_payload`] — typed request bodies keyed by `custom_id`.
/// * [`BatchInput::from_jsonl_bytes`] / [`BatchInput::from_jsonl_str`] —
///   already-serialized JSONL, verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchInput {
    raw: Bytes,
}

impl BatchInput {
    /// Serializes typed request bodies (keyed by `custom_id`) to batch input
    /// JSONL, one compact `{"custom_id":…,"body":…}` object per line.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a body fails to serialize to JSON.
    pub fn from_payload<B: Serialize>(payload: &BTreeMap<String, B>) -> Result<Self, Error> {
        let mut raw = Vec::new();
        for (index, (custom_id, body)) in payload.iter().enumerate() {
            if index > 0 {
                raw.push(b'\n');
            }
            let body = serde_json::to_value(body).map_err(|source| Error::Decode { source })?;
            // Built by hand so `custom_id` leads the line, matching the
            // client-python wire format (`serde_json::Map` sorts keys).
            let mut line = String::from("{\"custom_id\":");
            line.push_str(
                &serde_json::to_string(custom_id).map_err(|source| Error::Decode { source })?,
            );
            line.push_str(",\"body\":");
            line.push_str(
                &serde_json::to_string(&body).map_err(|source| Error::Decode { source })?,
            );
            line.push('}');
            raw.extend_from_slice(line.as_bytes());
        }
        Ok(Self {
            raw: Bytes::from(raw),
        })
    }

    /// Wraps already-serialized batch input JSONL verbatim.
    #[must_use]
    pub fn from_jsonl_bytes(raw: impl Into<Bytes>) -> Self {
        Self { raw: raw.into() }
    }

    /// Wraps already-serialized batch input JSONL verbatim.
    #[must_use]
    pub fn from_jsonl_str(raw: &str) -> Self {
        Self {
            raw: Bytes::from(raw.as_bytes().to_vec()),
        }
    }

    /// The serialized JSONL bytes, for upload.
    #[must_use]
    pub fn to_jsonl_bytes(&self) -> Bytes {
        self.raw.clone()
    }

    /// The lines as [`BatchRequest`] objects, for an inline (no-upload) job.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a non-empty line is not a JSON object with a
    /// `body` field.
    pub fn to_requests(&self) -> Result<Vec<BatchRequest>, Error> {
        let mut requests = Vec::new();
        for line in self.raw.split(|byte| *byte == b'\n') {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let obj: Value =
                serde_json::from_slice(line).map_err(|source| Error::Decode { source })?;
            let request: BatchRequest =
                serde_json::from_value(obj).map_err(|source| Error::Decode { source })?;
            requests.push(request);
        }
        Ok(requests)
    }

    /// The number of requests (non-empty lines).
    #[must_use]
    pub fn len(&self) -> usize {
        self.raw
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
            .count()
    }

    /// Whether the input carries no requests.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Handle to an uploaded batch input file. Produced by
/// [`BatchClient::upload`], or constructed directly to reference a file
/// uploaded elsewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchInputFile {
    /// The file id.
    pub file_id: String,
}

/// The batch API reporting that one request failed (an `error` on the line,
/// or a `status_code >= 400`). A server-side per-request failure, distinct
/// from [`BatchResponseError`] (a response we could not parse).
#[derive(Clone, Debug, PartialEq)]
pub struct BatchRequestError {
    /// The echoed `custom_id`, when the line carried one.
    pub custom_id: Option<String>,
    /// The response status code, when the line carried one.
    pub status_code: Option<i64>,
    /// The raw `error` payload of the line (`null` when only the status code
    /// failed the request).
    pub error: Value,
}

/// A request the batch API executed and returned a success response for, but
/// whose body could not be parsed into the bound response type — a
/// client-side schema mismatch, not a server-reported request failure. Kept
/// as data (not raised) so one unparseable line does not abort the whole
/// batch; `body` retains the raw payload for inspection.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchResponseError {
    /// The echoed `custom_id`, when the line carried one.
    pub custom_id: Option<String>,
    /// The response status code, when the line carried one.
    pub status_code: Option<i64>,
    /// The raw response `body` that failed to parse.
    pub body: Value,
    /// The parse error message.
    pub message: String,
}

/// One request's failure outcome, as recorded by the batch: either
/// [`BatchRequestError`] or [`BatchResponseError`].
#[derive(Clone, Debug, PartialEq)]
pub enum BatchFailure {
    /// The API reported the request failed.
    Request(BatchRequestError),
    /// The response arrived but did not match the bound response type.
    Response(BatchResponseError),
}

/// The error of the strict [`BatchOutput::ordered`] accessor: one or more
/// requested `custom_id`s have no successful response. `failures` maps
/// every failing id (not just the first) to its outcome: the
/// [`BatchFailure`] the batch recorded, or `None` if the id never appeared
/// in the output at all.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchError {
    /// Every failing `custom_id` mapped to its recorded outcome, if any.
    pub failures: BTreeMap<String, Option<BatchFailure>>,
}

impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let detail = self
            .failures
            .iter()
            .map(|(custom_id, outcome)| match outcome {
                None => format!("{custom_id:?}: missing from output"),
                Some(BatchFailure::Request(err)) => format!("{custom_id:?}: {err:?}"),
                Some(BatchFailure::Response(err)) => format!("{custom_id:?}: {err:?}"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        write!(f, "batch output has no successful result for {detail}")
    }
}

impl std::error::Error for BatchError {}

/// One request's outcome: the parsed response body, a server-reported request
/// failure, or a response that arrived but did not parse.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchItem<R> {
    /// The parsed response body.
    Response(R),
    /// The API reported the request failed.
    RequestError(BatchRequestError),
    /// The response arrived but did not parse into `R`.
    ResponseError(BatchResponseError),
}

/// Parses one decoded output line into `(custom_id, outcome)`. The single
/// source of truth for output-line semantics, shared by [`BatchOutput`] and
/// [`BatchClient::stream_results`].
fn parse_output_obj<R: DeserializeOwned>(obj: &Value) -> (Option<String>, BatchItem<R>) {
    let custom_id = obj
        .get("custom_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let response = obj.get("response").and_then(Value::as_object);
    let status_code = response
        .and_then(|r| r.get("status_code"))
        .and_then(Value::as_i64);
    let error = obj.get("error").cloned();
    if error.is_some() || status_code.is_some_and(|code| code >= 400) {
        return (
            custom_id.clone(),
            BatchItem::RequestError(BatchRequestError {
                custom_id,
                status_code,
                error: error.unwrap_or(Value::Null),
            }),
        );
    }
    let body = response
        .and_then(|r| r.get("body"))
        .cloned()
        .unwrap_or(Value::Null);
    match serde_json::from_value::<R>(body.clone()) {
        Ok(parsed) => {
            if custom_id.is_none() {
                // A response that parsed cleanly but carries no custom_id:
                // nothing to key it by, and the API always echoes the id, so
                // treat the missing id as the defect and surface it rather
                // than drop a response silently.
                (
                    None,
                    BatchItem::ResponseError(BatchResponseError {
                        custom_id: None,
                        status_code,
                        body,
                        message: "response missing custom_id".to_owned(),
                    }),
                )
            } else {
                (custom_id, BatchItem::Response(parsed))
            }
        }
        Err(err) => (
            custom_id.clone(),
            BatchItem::ResponseError(BatchResponseError {
                custom_id,
                status_code,
                body,
                message: err.to_string(),
            }),
        ),
    }
}

/// One parsed output line: the `custom_id` and the outcome.
type ParsedLine<R> = (Option<String>, BatchItem<R>);

/// Parses one raw output line, skipping blank lines.
fn parse_output_line<R: DeserializeOwned>(line: &[u8]) -> Result<Option<ParsedLine<R>>, Error> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let obj: Value = serde_json::from_slice(line).map_err(|source| Error::Decode { source })?;
    Ok(Some(parse_output_obj::<R>(&obj)))
}

/// A batch's parsed output, split by outcome. Build it from server JSONL via
/// [`BatchOutput::from_jsonl_bytes`].
///
/// * `responses` — `custom_id -> parsed R` for every successful request.
///   Keyed, because a success is only usable if you can attribute it;
///   `custom_id` is unique across the output, so a duplicate fails the parse.
/// * `request_errors` — the API reported the request failed.
/// * `response_errors` — a response arrived but did not parse into `R`.
///
/// Errors are lists, not maps: a failure can legitimately lack a `custom_id`,
/// so there is no key to hang it on. [`BatchOutput::results`] gives a unified
/// `custom_id -> outcome` view for callers that want one, dropping the (rare)
/// error with no id.
///
/// No ordering or completeness guarantee: a strict/ordered consumer should
/// use [`BatchOutput::ordered`], which returns successes aligned to its own
/// ids and fails with [`BatchError`] on any gap rather than misaligning.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchOutput<R = Value> {
    /// `custom_id -> parsed response body` for every successful request.
    pub responses: BTreeMap<String, R>,
    /// Server-reported request failures.
    pub request_errors: Vec<BatchRequestError>,
    /// Responses that arrived but could not be parsed into `R`.
    pub response_errors: Vec<BatchResponseError>,
}

impl<R: DeserializeOwned> BatchOutput<R> {
    /// Parses batch output JSONL (one line per request) into a `BatchOutput`.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a non-empty line is not valid JSON, or when two
    /// successful lines carry the same `custom_id` (a broken emitter —
    /// overwriting would silently lose an outcome).
    pub fn from_jsonl_bytes(raw: &[u8]) -> Result<Self, Error> {
        let mut responses: BTreeMap<String, R> = BTreeMap::new();
        let mut request_errors = Vec::new();
        let mut response_errors = Vec::new();
        for line in raw.split(|byte| *byte == b'\n') {
            let Some((custom_id, item)) = parse_output_line::<R>(line)? else {
                continue;
            };
            match item {
                BatchItem::RequestError(err) => request_errors.push(err),
                BatchItem::ResponseError(err) => response_errors.push(err),
                BatchItem::Response(parsed) => {
                    // `parse_output_obj` only yields `Response` with an id.
                    let custom_id = custom_id.unwrap_or_default();
                    if responses.contains_key(&custom_id) {
                        return Err(Error::Decode {
                            source: serde::de::Error::custom(format!(
                                "duplicate custom_id in batch output: {custom_id:?}"
                            )),
                        });
                    }
                    responses.insert(custom_id, parsed);
                }
            }
        }
        Ok(Self {
            responses,
            request_errors,
            response_errors,
        })
    }
}

impl<R: Clone> BatchOutput<R> {
    /// The unified `custom_id -> outcome` view across all three collections.
    /// Errors with no `custom_id` are dropped (they cannot be keyed); read
    /// them off `request_errors`/`response_errors` directly.
    #[must_use]
    pub fn results(&self) -> BTreeMap<String, BatchItem<R>> {
        let mut merged: BTreeMap<String, BatchItem<R>> = self
            .responses
            .iter()
            .map(|(id, response)| (id.clone(), BatchItem::Response(response.clone())))
            .collect();
        for err in &self.request_errors {
            if let Some(id) = &err.custom_id {
                merged
                    .entry(id.clone())
                    .or_insert_with(|| BatchItem::RequestError(err.clone()));
            }
        }
        for err in &self.response_errors {
            if let Some(id) = &err.custom_id {
                merged
                    .entry(id.clone())
                    .or_insert_with(|| BatchItem::ResponseError(err.clone()));
            }
        }
        merged
    }

    /// Successful responses aligned positionally to `custom_ids` — the
    /// caller's own ids, in the order they want back. All-or-nothing: fails
    /// with [`BatchError`] reporting every id with no successful response
    /// (each with its recorded error), so results can never silently misalign
    /// with inputs.
    ///
    /// # Errors
    ///
    /// [`BatchError`] when any of `custom_ids` has no successful response.
    pub fn ordered(&self, custom_ids: &[impl AsRef<str>]) -> Result<Vec<R>, BatchError> {
        let errors_by_id = self.errors_by_id();
        let mut failures: BTreeMap<String, Option<BatchFailure>> = BTreeMap::new();
        let mut slots: Vec<Option<R>> = Vec::with_capacity(custom_ids.len());
        for custom_id in custom_ids {
            let id = custom_id.as_ref();
            if let Some(response) = self.responses.get(id) {
                slots.push(Some(response.clone()));
            } else {
                failures
                    .entry(id.to_owned())
                    .or_insert_with(|| errors_by_id.get(id).cloned());
                slots.push(None);
            }
        }
        match slots.into_iter().collect::<Option<Vec<R>>>() {
            Some(ordered) => Ok(ordered),
            None => Err(BatchError { failures }),
        }
    }

    /// Both error collections keyed by `custom_id` (errors without an id
    /// are dropped).
    fn errors_by_id(&self) -> BTreeMap<String, BatchFailure> {
        let mut map = BTreeMap::new();
        for err in &self.request_errors {
            if let Some(id) = &err.custom_id {
                map.entry(id.clone())
                    .or_insert_with(|| BatchFailure::Request(err.clone()));
            }
        }
        for err in &self.response_errors {
            if let Some(id) = &err.custom_id {
                map.entry(id.clone())
                    .or_insert_with(|| BatchFailure::Response(err.clone()));
            }
        }
        map
    }
}

/// A pure, serializable snapshot of one created job — just the [`BatchJob`]
/// data, no client reference, so it survives a process boundary (stash
/// `handle.job`, rehydrate with [`BatchClient::get`]).
#[derive(Clone, Debug, PartialEq)]
pub struct BatchJobHandle {
    /// The job snapshot.
    pub job: BatchJob,
}

impl BatchJobHandle {
    /// The job id, when the job carries one.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.job.id.as_deref()
    }

    /// The job status, when the job carries one.
    #[must_use]
    pub fn status(&self) -> Option<&BatchJobStatus> {
        self.job.status.as_ref()
    }
}

/// The settled outcome of [`BatchClient::run`]: the job is terminal and the
/// output/error files are already downloaded and parsed, so every accessor
/// is synchronous over data already in hand.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchResult<R = Value> {
    /// The terminal job.
    pub job: BatchJob,
    output: BatchOutput<R>,
    error_output: Option<BatchOutput<R>>,
}

impl<R: Clone> BatchResult<R> {
    /// The terminal job status.
    #[must_use]
    pub fn status(&self) -> Option<&BatchJobStatus> {
        self.job.status.as_ref()
    }

    /// How many requests succeeded.
    #[must_use]
    pub fn succeeded(&self) -> i64 {
        self.job.succeeded_requests.unwrap_or(0)
    }

    /// How many requests failed.
    #[must_use]
    pub fn failed(&self) -> i64 {
        self.job.failed_requests.unwrap_or(0)
    }

    /// The parsed output file (successful responses + inline per-request
    /// errors).
    #[must_use]
    pub fn output(&self) -> &BatchOutput<R> {
        &self.output
    }

    /// The parsed error file, or `None` if the job produced none.
    #[must_use]
    pub fn error_output(&self) -> Option<&BatchOutput<R>> {
        self.error_output.as_ref()
    }

    /// `custom_id -> parsed response body`, successful requests only, merged
    /// across the output and error files. No ordering or completeness
    /// guarantee — strict/ordered consumers should use [`BatchResult::ordered`].
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when the same `custom_id` appears in both files (a
    /// broken emitter — the API contract puts each request in exactly one).
    pub fn by_id(&self) -> Result<BTreeMap<String, R>, Error> {
        let mut merged = self.output.responses.clone();
        if let Some(error_output) = &self.error_output {
            for (id, response) in &error_output.responses {
                if merged.insert(id.clone(), response.clone()).is_some() {
                    return Err(Error::Decode {
                        source: serde::de::Error::custom(format!(
                            "duplicate custom_id in batch output: {id:?}"
                        )),
                    });
                }
            }
        }
        Ok(merged)
    }

    /// Server-reported request failures, concatenated across the output and
    /// error files. For responses that arrived but did not parse, see
    /// [`BatchResult::response_errors`].
    #[must_use]
    pub fn errors(&self) -> Vec<BatchRequestError> {
        let mut errors = self.output.request_errors.clone();
        if let Some(error_output) = &self.error_output {
            errors.extend(error_output.request_errors.iter().cloned());
        }
        errors
    }

    /// Responses that arrived but could not be parsed into `R`, concatenated
    /// across the output and error files.
    #[must_use]
    pub fn response_errors(&self) -> Vec<BatchResponseError> {
        let mut errors = self.output.response_errors.clone();
        if let Some(error_output) = &self.error_output {
            errors.extend(error_output.response_errors.iter().cloned());
        }
        errors
    }

    /// Successful responses aligned positionally to `custom_ids`, merged
    /// across the output and error files. All-or-nothing: fails with
    /// [`BatchError`] reporting every id with no successful response.
    ///
    /// # Errors
    ///
    /// [`BatchError`] when any of `custom_ids` has no successful response, or
    /// when the same `custom_id` appears in both files (a broken emitter).
    pub fn ordered(&self, custom_ids: &[impl AsRef<str>]) -> Result<Vec<R>, BatchError> {
        let mut responses = self.output.responses.clone();
        let mut failures: BTreeMap<String, Option<BatchFailure>> = BTreeMap::new();
        if let Some(error_output) = &self.error_output {
            for (id, response) in &error_output.responses {
                if responses.insert(id.clone(), response.clone()).is_some() {
                    failures.insert(
                        id.clone(),
                        Some(BatchFailure::Response(BatchResponseError {
                            custom_id: Some(id.clone()),
                            status_code: None,
                            body: Value::Null,
                            message: "duplicate custom_id in batch output".to_owned(),
                        })),
                    );
                }
            }
        }
        let mut errors_by_id: BTreeMap<String, BatchFailure> = BTreeMap::new();
        for err in self.errors() {
            if let Some(id) = &err.custom_id {
                errors_by_id
                    .entry(id.clone())
                    .or_insert_with(|| BatchFailure::Request(err.clone()));
            }
        }
        for err in self.response_errors() {
            if let Some(id) = &err.custom_id {
                errors_by_id
                    .entry(id.clone())
                    .or_insert_with(|| BatchFailure::Response(err.clone()));
            }
        }
        let mut slots: Vec<Option<R>> = Vec::with_capacity(custom_ids.len());
        for custom_id in custom_ids {
            let id = custom_id.as_ref();
            if let Some(response) = responses.get(id) {
                slots.push(Some(response.clone()));
            } else {
                failures
                    .entry(id.to_owned())
                    .or_insert_with(|| errors_by_id.get(id).cloned());
                slots.push(None);
            }
        }
        match slots.into_iter().collect::<Option<Vec<R>>>() {
            Some(ordered) => Ok(ordered),
            None => Err(BatchError { failures }),
        }
    }
}

// ---------------------------------------------------------------------------
// Client: lifecycle primitives + run() convenience
// ---------------------------------------------------------------------------

/// The error of [`BatchClient::wait`] and [`BatchClient::run`]: either the
/// wait deadline passed, or an underlying [`Error`].
#[derive(Debug, thiserror::Error)]
pub enum WaitError {
    /// The job did not reach a terminal state before the deadline.
    #[error(
        "batch job timed out while polling (job_id: {})",
        job_id.as_deref().unwrap_or("<unknown>")
    )]
    Timeout {
        /// The job id, when one was known.
        job_id: Option<String>,
    },
    /// An underlying SDK error.
    #[error(transparent)]
    Sdk(#[from] Error),
}

/// Polling cadence and deadline of [`BatchClient::wait`]. Times are
/// [`tokio::time`] values, so `#[tokio::test(start_paused = true)]` makes the
/// poll loop deterministic.
#[derive(Clone, Debug)]
pub struct WaitOptions {
    /// The interval between two status polls.
    pub poll_interval: Duration,
    /// The wall-clock cap of the whole wait.
    pub timeout: Duration,
}

impl Default for WaitOptions {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(30),
            timeout: Duration::from_secs(24 * 3600),
        }
    }
}

/// The knobs of [`BatchClient::run`].
#[derive(Clone, Debug)]
pub struct RunOptions {
    /// The model override sent with the job.
    pub model: Option<String>,
    /// Metadata sent with the job.
    pub metadata: Option<BTreeMap<String, String>>,
    /// The wall-clock cap of the whole run.
    pub timeout: Duration,
    /// The interval between two status polls.
    pub poll_interval: Duration,
    /// How many times the WHOLE job is re-run while any request failed
    /// (every request is resubmitted, not just the failures). `0` disables
    /// whole-job retry.
    pub max_failed_job_retries: u32,
    /// Inputs with more requests than this are uploaded first and run from
    /// the file; smaller inputs are sent inline. Counts requests, not bytes.
    pub inline_threshold: usize,
    /// Whether `run` also deletes the job's output/error files after
    /// materializing them (the file ids on the returned job then refer to
    /// deleted files).
    pub cleanup_result_files: bool,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            model: None,
            metadata: None,
            timeout: Duration::from_secs(24 * 3600),
            poll_interval: Duration::from_secs(30),
            max_failed_job_retries: 0,
            inline_threshold: 1000,
            cleanup_result_files: false,
        }
    }
}

/// The input of [`BatchClient::run`]: any of the accepted shapes.
#[derive(Clone, Debug)]
pub enum RunInput {
    /// A built [`BatchInput`].
    Input(BatchInput),
    /// A previously uploaded input file.
    File(BatchInputFile),
    /// Request bodies keyed by `custom_id` (serialized via
    /// [`BatchInput::from_payload`]).
    Payload(BTreeMap<String, Value>),
    /// Already-serialized JSONL bytes.
    JsonlBytes(Bytes),
    /// Already-serialized JSONL text.
    JsonlStr(String),
}

/// An owned input source after coercion.
#[derive(Clone, Debug)]
enum OwnedSource {
    Input(BatchInput),
    File(BatchInputFile),
}

impl RunInput {
    fn coerce(self) -> Result<OwnedSource, Error> {
        Ok(match self {
            Self::Input(input) => OwnedSource::Input(input),
            Self::File(file) => OwnedSource::File(file),
            Self::Payload(payload) => OwnedSource::Input(BatchInput::from_payload(&payload)?),
            Self::JsonlBytes(bytes) => OwnedSource::Input(BatchInput::from_jsonl_bytes(bytes)),
            Self::JsonlStr(text) => OwnedSource::Input(BatchInput::from_jsonl_str(&text)),
        })
    }
}

/// The input of [`BatchClient::create`]: an inline [`BatchInput`] or an
/// uploaded [`BatchInputFile`].
#[derive(Clone, Copy, Debug)]
pub enum BatchSource<'a> {
    /// Send the lines inline (no upload).
    Input(&'a BatchInput),
    /// Run from the uploaded file.
    File(&'a BatchInputFile),
}

impl<'a> From<&'a BatchInput> for BatchSource<'a> {
    fn from(input: &'a BatchInput) -> Self {
        Self::Input(input)
    }
}

impl<'a> From<&'a BatchInputFile> for BatchSource<'a> {
    fn from(file: &'a BatchInputFile) -> Self {
        Self::File(file)
    }
}

/// A generic typed client for ONE Batch-API endpoint. Exposes the lifecycle
/// as single-shot primitives plus a blocking [`BatchClient::run`] that
/// composes them. The response body type `R` is bound at construction and
/// defaults to [`serde_json::Value`] for untyped use.
#[derive(Debug)]
pub struct BatchClient<'a, R = Value> {
    client: &'a Client,
    endpoint: ApiEndpoint,
    response: PhantomData<fn() -> R>,
}

impl<'a, R> BatchClient<'a, R> {
    /// Binds `client` to one `endpoint` with response body type `R`.
    #[must_use]
    pub fn new(client: &'a Client, endpoint: ApiEndpoint) -> Self {
        Self {
            client,
            endpoint,
            response: PhantomData,
        }
    }

    /// The endpoint this client runs.
    #[must_use]
    pub fn endpoint(&self) -> &ApiEndpoint {
        &self.endpoint
    }
}

impl<R: DeserializeOwned> BatchClient<'_, R> {
    // -- file primitives ----------------------------------------------------

    /// Uploads input JSONL (`purpose=batch`) and returns its file handle.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`crate::files::Files::upload`], or
    /// [`Error::InvalidConfig`] when the upload response carries no file id.
    pub async fn upload(
        &self,
        input: &BatchInput,
        opts: &RequestOptions,
    ) -> Result<BatchInputFile, Error> {
        let mut file = UploadFile::new(DEFAULT_INPUT_FILE_NAME, input.to_jsonl_bytes());
        file.purpose = Some(FilePurpose::Batch);
        let uploaded = self.client.files().upload(file, opts).await?;
        let file_id = uploaded.id.ok_or(Error::InvalidConfig { field: "id" })?;
        Ok(BatchInputFile { file_id })
    }

    /// Downloads a result/error file's bytes in full.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`crate::files::Files::download`], or of reading the
    /// returned stream.
    pub async fn download(&self, file_id: &str, opts: &StreamOptions) -> Result<Bytes, Error> {
        let mut stream = self.client.files().download(file_id, opts).await?;
        let mut buf = Vec::new();
        while let Some(chunk) = stream.next().await {
            buf.extend_from_slice(&chunk?);
        }
        Ok(Bytes::from(buf))
    }

    /// A temporary signed URL for a file, to stream large results directly.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`crate::files::Files::signed_url`], or
    /// [`Error::InvalidConfig`] when the response carries no `url`.
    pub async fn signed_url(
        &self,
        file_id: &str,
        expiry_hours: Option<u32>,
        opts: &RequestOptions,
    ) -> Result<String, Error> {
        let response = self
            .client
            .files()
            .signed_url(file_id, expiry_hours, opts)
            .await?;
        response.url.ok_or(Error::InvalidConfig { field: "url" })
    }

    /// Deletes a batch file (input, output, or error).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`crate::files::Files::delete`].
    pub async fn delete(&self, file_id: &str, opts: &RequestOptions) -> Result<(), Error> {
        self.client.files().delete(file_id, opts).await?;
        Ok(())
    }

    // -- job primitives -----------------------------------------------------

    /// Creates a job and returns a handle. A [`BatchSource::File`] runs from
    /// the uploaded file; a [`BatchSource::Input`] is sent inline (no
    /// upload) — upload large inputs first.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when the inline input's lines do not parse, or any
    /// [`Error`] of [`crate::batch::Batch::create`].
    pub async fn create(
        &self,
        source: &BatchSource<'_>,
        model: Option<&str>,
        metadata: Option<&BTreeMap<String, String>>,
        timeout_hours: Option<u32>,
        opts: &RequestOptions,
    ) -> Result<BatchJobHandle, Error> {
        let mut req = CreateBatchJobRequest::new(self.endpoint.clone());
        match source {
            BatchSource::Input(input) => {
                req.requests = Nullable::Value(input.to_requests()?);
            }
            BatchSource::File(file) => {
                req.input_files = Nullable::Value(vec![file.file_id.clone()]);
            }
        }
        if let Some(model) = model {
            req.model = Nullable::Value(model.to_owned());
        }
        if let Some(metadata) = metadata {
            req.metadata = Nullable::Value(metadata.clone());
        }
        req.timeout_hours = timeout_hours;
        let job = self.client.batch().create(&req, opts).await?;
        Ok(BatchJobHandle { job })
    }

    /// Fetches a job's current state once (no polling) and wraps it in a
    /// handle. This is how you rehydrate a handle for a job created in a
    /// prior process.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`crate::batch::Batch::get`].
    pub async fn get(&self, job_id: &str, opts: &RequestOptions) -> Result<BatchJobHandle, Error> {
        let job = self.client.batch().get(job_id, opts).await?;
        Ok(BatchJobHandle { job })
    }

    /// Re-fetches a job's state, returning a fresh handle.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the handle carries no job id, otherwise
    /// any [`Error`] of [`BatchClient::get`].
    pub async fn refresh(
        &self,
        handle: &BatchJobHandle,
        opts: &RequestOptions,
    ) -> Result<BatchJobHandle, Error> {
        let job_id = handle
            .job
            .id
            .clone()
            .ok_or(Error::InvalidConfig { field: "id" })?;
        self.get(&job_id, opts).await
    }

    /// Requests cancellation of a job. Returns its updated handle: the job
    /// first moves to `CANCELLATION_REQUESTED` (still in flight, see
    /// [`is_running`]) then settles on `CANCELLED`. Poll with
    /// [`BatchClient::wait`]/[`BatchClient::refresh`] to observe it.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the handle carries no job id, otherwise
    /// any [`Error`] of [`crate::batch::Batch::cancel`].
    pub async fn cancel(
        &self,
        handle: &BatchJobHandle,
        opts: &RequestOptions,
    ) -> Result<BatchJobHandle, Error> {
        let job_id = handle
            .job
            .id
            .clone()
            .ok_or(Error::InvalidConfig { field: "id" })?;
        let job = self.client.batch().cancel(&job_id, opts).await?;
        Ok(BatchJobHandle { job })
    }

    /// Polls until the job reaches a terminal state, returning the terminal
    /// handle. The deadline is a [`tokio::time::Instant`] computed from
    /// `wait.timeout`, so paused-clock tests are deterministic.
    ///
    /// # Errors
    ///
    /// [`WaitError::Timeout`] once the deadline passes, or [`WaitError::Sdk`]
    /// for any underlying [`Error`].
    pub async fn wait(
        &self,
        handle: &BatchJobHandle,
        wait: &WaitOptions,
        opts: &RequestOptions,
    ) -> Result<BatchJobHandle, WaitError> {
        let job_id = handle
            .job
            .id
            .clone()
            .ok_or(Error::InvalidConfig { field: "id" })?;
        let deadline = tokio::time::Instant::now() + wait.timeout;
        loop {
            let current = self.get(&job_id, opts).await?;
            if current.job.status.as_ref().is_none_or(is_terminal) {
                return Ok(current);
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(WaitError::Timeout {
                    job_id: Some(job_id),
                });
            }
            let remaining = deadline - now;
            tokio::time::sleep(wait.poll_interval.min(remaining)).await;
        }
    }

    // -- job readers --------------------------------------------------------

    /// Streams `(custom_id, outcome)` for an existing job, one line at a time
    /// from the output file then the error file, consuming each file's
    /// stream incrementally. Waits for the job to settle first if it has not.
    ///
    /// Reads only — it never uploads, creates, cancels, or deletes — so the
    /// caller owns the job and its files. The contract is "every item
    /// exactly once"; today that means wait to terminal, then stream the
    /// files line by line.
    ///
    /// # Errors
    ///
    /// [`WaitError`] of [`BatchClient::wait`] when the job never settles, or
    /// [`Error`] of the downloads and line parses.
    pub async fn stream_results(
        &self,
        handle: &BatchJobHandle,
        wait: &WaitOptions,
        opts: &RequestOptions,
        stream_opts: &StreamOptions,
    ) -> Result<Vec<(Option<String>, BatchItem<R>)>, WaitError> {
        let handle = self.ensure_terminal(handle, wait, opts).await?;
        let mut items = Vec::new();
        if let Some(output_file) = file_id(&handle.job.output_file) {
            let mut stream = self
                .client
                .files()
                .download(&output_file, stream_opts)
                .await?;
            collect_items(&mut stream, &mut items).await?;
        }
        if let Some(error_file) = file_id(&handle.job.error_file) {
            let mut stream = self
                .client
                .files()
                .download(&error_file, stream_opts)
                .await?;
            collect_items(&mut stream, &mut items).await?;
        }
        Ok(items)
    }

    /// Downloads and parses the whole output file (random access via
    /// [`BatchOutput::results`]/[`BatchOutput::ordered`]). Waits for the job
    /// to settle first if it has not. For very large results, prefer
    /// [`BatchClient::stream_results`].
    ///
    /// # Errors
    ///
    /// [`WaitError`] of [`BatchClient::wait`] when the job never settles, or
    /// [`Error`] of the download and parse.
    pub async fn output(
        &self,
        handle: &BatchJobHandle,
        wait: &WaitOptions,
        opts: &RequestOptions,
    ) -> Result<BatchOutput<R>, WaitError> {
        let handle = self.ensure_terminal(handle, wait, opts).await?;
        let raw = match file_id(&handle.job.output_file) {
            Some(output_file) => {
                self.download(&output_file, &StreamOptions::default())
                    .await?
            }
            None => Bytes::new(),
        };
        Ok(BatchOutput::from_jsonl_bytes(&raw)?)
    }

    /// The parsed error file, or `None` if the job produced none. Waits first.
    ///
    /// # Errors
    ///
    /// [`WaitError`] of [`BatchClient::wait`] when the job never settles, or
    /// [`Error`] of the download and parse.
    pub async fn error_output(
        &self,
        handle: &BatchJobHandle,
        wait: &WaitOptions,
        opts: &RequestOptions,
    ) -> Result<Option<BatchOutput<R>>, WaitError> {
        let handle = self.ensure_terminal(handle, wait, opts).await?;
        let Some(error_file) = file_id(&handle.job.error_file) else {
            return Ok(None);
        };
        let raw = self
            .download(&error_file, &StreamOptions::default())
            .await?;
        Ok(Some(BatchOutput::from_jsonl_bytes(&raw)?))
    }

    // -- convenience --------------------------------------------------------

    /// Runs a batch end to end, blocking until the job reaches a terminal
    /// state, then materializes the output/error files into a
    /// [`BatchResult`].
    ///
    /// Small inputs are sent inline; inputs over `run.inline_threshold`
    /// requests are uploaded first and the uploaded input file is deleted on
    /// success (a caller-supplied [`RunInput::File`] is left alone). The
    /// job's output/error files are KEPT unless `run.cleanup_result_files` is
    /// set: their bytes are materialized into the result, but the console
    /// still lists them. If the run aborts (timeout or error) while the job
    /// is still running, it best-effort cancels it so it does not keep
    /// billing, and deletes an input file it uploaded.
    ///
    /// `run.max_failed_job_retries` re-runs the WHOLE job on the same input
    /// while any request failed — every request is resubmitted, not just the
    /// failures.
    ///
    /// # Errors
    ///
    /// [`WaitError::Timeout`] when the run exceeds `run.timeout`, or
    /// [`WaitError::Sdk`] for any underlying [`Error`].
    pub async fn run(
        &self,
        input: RunInput,
        run: &RunOptions,
        opts: &RequestOptions,
    ) -> Result<BatchResult<R>, WaitError> {
        let source = input.coerce()?;
        let (source, created_input) = match source {
            OwnedSource::Input(input) if input.len() > run.inline_threshold => {
                let file = self.upload(&input, opts).await?;
                (OwnedSource::File(file.clone()), Some(file.file_id.clone()))
            }
            other => (other, None),
        };
        let deadline = tokio::time::Instant::now() + run.timeout;
        let mut last_handle: Option<BatchJobHandle> = None;
        let inner = self
            .run_attempts(&source, run, deadline, &mut last_handle, opts)
            .await;
        match inner {
            Ok((result, result_files)) => {
                let mut to_delete: Vec<String> = Vec::new();
                if let Some(file) = &created_input {
                    to_delete.push(file.clone());
                }
                if run.cleanup_result_files {
                    to_delete.extend(result_files.into_iter().flatten());
                }
                for file in to_delete {
                    self.delete_quietly(&file, opts).await;
                }
                Ok(result)
            }
            Err(err) => {
                if let Some(handle) = &last_handle
                    && handle.job.status.as_ref().is_some_and(is_running)
                {
                    self.cancel_quietly(handle, opts).await;
                }
                if let Some(file) = &created_input {
                    self.delete_quietly(file, opts).await;
                }
                Err(err)
            }
        }
    }

    // -- internals ----------------------------------------------------------

    async fn run_attempts(
        &self,
        source: &OwnedSource,
        run: &RunOptions,
        deadline: tokio::time::Instant,
        last_handle: &mut Option<BatchJobHandle>,
        opts: &RequestOptions,
    ) -> Result<(BatchResult<R>, Vec<Option<String>>), WaitError> {
        let mut result_files: Vec<Option<String>> = Vec::new();
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(WaitError::Timeout { job_id: None });
            }
            let timeout_hours =
                u32::try_from(remaining.as_secs().div_ceil(3600)).unwrap_or(u32::MAX);
            let source = match source {
                OwnedSource::Input(input) => BatchSource::Input(input),
                OwnedSource::File(file) => BatchSource::File(file),
            };
            let created = self
                .create(
                    &source,
                    run.model.as_deref(),
                    run.metadata.as_ref(),
                    Some(timeout_hours),
                    opts,
                )
                .await?;
            // Record the created handle before waiting: if the wait aborts,
            // the abort path still cancels this still-running job.
            *last_handle = Some(created.clone());
            let waited = self
                .wait(
                    &created,
                    &WaitOptions {
                        poll_interval: run.poll_interval,
                        timeout: remaining,
                    },
                    opts,
                )
                .await?;
            result_files.push(file_id(&waited.job.output_file));
            result_files.push(file_id(&waited.job.error_file));
            let failed = waited.job.failed_requests.unwrap_or(0);
            *last_handle = Some(waited.clone());
            if failed == 0 || attempt > run.max_failed_job_retries {
                let wait = WaitOptions {
                    poll_interval: run.poll_interval,
                    timeout: deadline.saturating_duration_since(tokio::time::Instant::now()),
                };
                let output = self.output(&waited, &wait, opts).await?;
                let error_output = self.error_output(&waited, &wait, opts).await?;
                return Ok((
                    BatchResult {
                        job: waited.job,
                        output,
                        error_output,
                    },
                    result_files,
                ));
            }
        }
    }

    async fn ensure_terminal(
        &self,
        handle: &BatchJobHandle,
        wait: &WaitOptions,
        opts: &RequestOptions,
    ) -> Result<BatchJobHandle, WaitError> {
        if handle.job.status.as_ref().is_none_or(is_terminal) {
            return Ok(handle.clone());
        }
        self.wait(handle, wait, opts).await
    }

    /// Best-effort file delete for `run`'s cleanup — a failed delete must
    /// never mask the real result (or the real exception on the abort path),
    /// so the error is deliberately discarded.
    async fn delete_quietly(&self, file_id: &str, opts: &RequestOptions) {
        let _ = self.delete(file_id, opts).await;
    }

    /// Best-effort cancel when `run` aborts — same deliberate discard.
    async fn cancel_quietly(&self, handle: &BatchJobHandle, opts: &RequestOptions) {
        let _ = self.cancel(handle, opts).await;
    }
}

/// Reads one downloaded file stream line by line, parsing each non-empty line
/// into an item as it completes (the stream is consumed incrementally; only
/// the parsed items are held).
async fn collect_items<R: DeserializeOwned>(
    stream: &mut RawStream,
    items: &mut Vec<ParsedLine<R>>,
) -> Result<(), Error> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk?);
        while let Some(pos) = buf.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            if let Some(item) = parse_output_line::<R>(&line)? {
                items.push(item);
            }
        }
    }
    if let Some(item) = parse_output_line::<R>(&buf)? {
        items.push(item);
    }
    Ok(())
}
