//! The workflows runs / events / metrics endpoints, mirroring
//! `mistralai/client/workflows_runs.py`, `workflows_events.py`, `events.py`
//! and `metrics.py`: `GET /v1/workflows/runs`, `GET
//! /v1/workflows/runs/{run_id}`, `GET /v1/workflows/runs/{run_id}/history`,
//! `GET /v1/workflows/events/list`, the SSE stream `GET
//! /v1/workflows/events/stream` and `GET
//! /v1/workflows/{workflow_name}/metrics`. The methods hang off
//! [`Workflows`](crate::control_plane::Workflows) and go through
//! [`mistral_api::Client::send`] / [`mistral_api::Client::stream`].

pub mod types;

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use mistral_api::sse::RawSseDecoder;
use mistral_api::{Error, Nullable, RawRequest, RawStream, RequestOptions, StreamOptions};
use serde_json::Value;

use crate::control_plane::{WorkflowExecutionResponse, Workflows};

pub use types::{
    EventScope, GetRunHistory, GetWorkflowMetrics, ListRuns, ListWorkflowEventResponse,
    ListWorkflowEvents, RunSortBy, ScalarMetric, StreamEvents, TimeSeriesMetric, WorkflowEvent,
    WorkflowEventStreamFrame, WorkflowEventType, WorkflowMetrics, WorkflowRunListResponse,
    WorkflowStreamError, WorkflowStreamEventData,
};

/// The `/v1/workflows` path prefix.
const PATH: &str = "/v1/workflows";

/// The `data: [DONE]` sentinel that ends a streaming response.
const DONE: &[u8] = b"[DONE]";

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

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query(request: RawRequest, key: &str, value: &Nullable<String>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Appends the `Nullable` query pair of an enum when it carries a value.
fn nullable_enum_query<T>(
    request: RawRequest,
    key: &str,
    value: &Nullable<T>,
    as_str: impl Fn(&T) -> &str,
) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, as_str(value)),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Builds the query of `GET /v1/workflows/runs` (form style, explode:
/// repeated keys for list params).
fn runs_query(mut request: RawRequest, query: &ListRuns) -> RawRequest {
    request = nullable_query(request, "workflow_identifier", &query.workflow_identifier);
    request = nullable_query(request, "root_execution_id", &query.root_execution_id);
    request = nullable_query(request, "search", &query.search);
    if let Some(status) = &query.status {
        for status in status {
            request = request.query("status", status.as_str());
        }
    }
    request = nullable_query(request, "deployment_name", &query.deployment_name);
    request = nullable_enum_query(request, "sort_by", &query.sort_by, RunSortBy::as_str);
    if let Some(order) = &query.order {
        request = request.query("order", order.as_str());
    }
    request = nullable_query(request, "start_time_after", &query.start_time_after);
    request = nullable_query(request, "start_time_before", &query.start_time_before);
    request = nullable_query(request, "end_time_after", &query.end_time_after);
    request = nullable_query(request, "end_time_before", &query.end_time_before);
    request = nullable_query(request, "user_id", &query.user_id);
    if let Some(tags) = &query.workflow_tags {
        for tag in tags {
            request = request.query("workflow_tags", tag);
        }
    }
    if let Some(tags) = &query.exclude_workflow_tags {
        for tag in tags {
            request = request.query("exclude_workflow_tags", tag);
        }
    }
    if let Some(include_internal) = query.include_internal {
        request = request.query("include_internal", include_internal.to_string());
    }
    if let Some(page_size) = query.page_size {
        request = request.query("page_size", page_size.to_string());
    }
    request = nullable_query(request, "next_page_token", &query.next_page_token);
    if let Some(keys) = &query.search_key {
        for key in keys {
            request = request.query("search_key", key);
        }
    }
    request
}

/// Builds the query of `GET /v1/workflows/events/list`.
fn events_query(mut request: RawRequest, query: &ListWorkflowEvents) -> RawRequest {
    request = nullable_query(
        request,
        "root_workflow_exec_id",
        &query.root_workflow_exec_id,
    );
    request = nullable_query(request, "workflow_exec_id", &query.workflow_exec_id);
    request = nullable_query(request, "workflow_run_id", &query.workflow_run_id);
    if let Some(limit) = query.limit {
        request = request.query("limit", limit.to_string());
    }
    request = nullable_query(request, "cursor", &query.cursor);
    request
}

/// Builds the query of `GET /v1/workflows/events/stream`.
fn stream_query(mut request: RawRequest, query: &StreamEvents) -> RawRequest {
    if let Some(scope) = &query.scope {
        request = request.query("scope", scope.as_str());
    }
    if let Some(value) = &query.activity_name {
        request = request.query("activity_name", value);
    }
    if let Some(value) = &query.activity_id {
        request = request.query("activity_id", value);
    }
    if let Some(value) = &query.workflow_name {
        request = request.query("workflow_name", value);
    }
    if let Some(value) = &query.workflow_exec_id {
        request = request.query("workflow_exec_id", value);
    }
    if let Some(value) = &query.root_workflow_exec_id {
        request = request.query("root_workflow_exec_id", value);
    }
    if let Some(value) = &query.parent_workflow_exec_id {
        request = request.query("parent_workflow_exec_id", value);
    }
    if let Some(value) = &query.stream {
        request = request.query("stream", value);
    }
    if let Some(start_seq) = query.start_seq {
        request = request.query("start_seq", start_seq.to_string());
    }
    if let Nullable::Value(filters) = &query.metadata_filters {
        for (key, value) in filters {
            let rendered = match value {
                Value::String(text) => text.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            };
            request = request.query(format!("metadata_filters[{key}]"), rendered);
        }
    }
    if let Some(types) = &query.workflow_event_types {
        for event_type in types {
            request = request.query("workflow_event_types", event_type.as_str());
        }
    }
    request = nullable_query(request, "last_event_id", &query.last_event_id);
    request
}

impl Workflows {
    /// Lists workflow runs (`GET /v1/workflows/runs`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with a 2xx body that
    /// is not a JSON object of the list shape mapped to [`Error::Decode`].
    pub async fn list_runs(
        &self,
        query: &ListRuns,
        opts: &RequestOptions,
    ) -> Result<WorkflowRunListResponse, Error> {
        let response = self
            .client()
            .send(
                runs_query(RawRequest::get(format!("{PATH}/runs")), query),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one run (`GET /v1/workflows/runs/{run_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` is empty/`.`/`..`, before any
    /// request; otherwise as in [`Workflows::list_runs`].
    pub async fn get_run(
        &self,
        run_id: &str,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionResponse, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/runs/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the history of one run (`GET /v1/workflows/runs/{run_id}/history`),
    /// decoded as raw JSON (the upstream response is untyped `Any`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_run`].
    pub async fn get_run_history(
        &self,
        run_id: &str,
        query: &GetRunHistory,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let mut request = RawRequest::get(format!("{PATH}/runs/{id}/history"));
        if let Some(decode_payloads) = query.decode_payloads {
            request = request.query("decode_payloads", decode_payloads.to_string());
        }
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the events of one execution (`GET /v1/workflows/events/list`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::list_runs`].
    pub async fn list_events(
        &self,
        query: &ListWorkflowEvents,
        opts: &RequestOptions,
    ) -> Result<ListWorkflowEventResponse, Error> {
        let response = self
            .client()
            .send(
                events_query(RawRequest::get(format!("{PATH}/events/list")), query),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Streams workflow events as SSE (`GET /v1/workflows/events/stream`,
    /// `Accept: text/event-stream`) and returns the
    /// [`WorkflowEventStream`] of [`WorkflowEventStreamFrame`]s. This
    /// resolves when the status line arrives. The stream ends at the
    /// `data: [DONE]` sentinel or when the response ends.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::stream`] before the status
    /// line.
    pub async fn stream_events(
        &self,
        query: &StreamEvents,
        opts: &StreamOptions,
    ) -> Result<WorkflowEventStream, Error> {
        let request = stream_query(RawRequest::get(format!("{PATH}/events/stream")), query)
            .header("accept", "text/event-stream");
        let raw = self.client().stream(request, opts).await?;
        Ok(WorkflowEventStream::new(raw))
    }

    /// Gets the metrics of one workflow (`GET
    /// /v1/workflows/{workflow_name}/metrics`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `workflow_name` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Workflows::list_runs`].
    pub async fn metrics(
        &self,
        workflow_name: &str,
        query: &GetWorkflowMetrics,
        opts: &RequestOptions,
    ) -> Result<WorkflowMetrics, Error> {
        let name = encode_segment(workflow_name, "workflow_name")?;
        let mut request = RawRequest::get(format!("{PATH}/{name}/metrics"));
        request = nullable_query(request, "start_time", &query.start_time);
        request = nullable_query(request, "end_time", &query.end_time);
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }
}

/// The SSE stream of workflow events returned by
/// [`Workflows::stream_events`]: one [`WorkflowEventStreamFrame`] per
/// `data:` frame, ended by the `data: [DONE]` sentinel or the end of the
/// response. Transport errors pass through unchanged as `Err` items (one
/// item, then the stream ends); SSE framing and event-decoding errors are
/// [`Error::Stream`] items and decoding continues with the next frame.
#[derive(Debug)]
pub struct WorkflowEventStream {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<WorkflowEventStreamFrame, Error>>,
    done: bool,
}

impl WorkflowEventStream {
    fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: RawSseDecoder::new(),
            pending: VecDeque::new(),
            done: false,
        }
    }

    /// Decodes one raw `data:` payload into a pending item; the `[DONE]`
    /// sentinel ends the stream.
    fn push_payload(&mut self, payload: Result<Vec<u8>, Error>) {
        match payload {
            Ok(bytes) if bytes == DONE => self.done = true,
            Ok(bytes) => match serde_json::from_slice::<WorkflowEventStreamFrame>(&bytes) {
                Ok(frame) => self.pending.push_back(Ok(frame)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

impl Stream for WorkflowEventStream {
    type Item = Result<WorkflowEventStreamFrame, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Poll::Ready(Some(item));
            }
            if self.done {
                return Poll::Ready(None);
            }
            match Pin::new(&mut self.raw).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    for payload in self.decoder.push(&chunk) {
                        self.push_payload(payload);
                    }
                }
                Poll::Ready(Some(Err(err))) => {
                    self.done = true;
                    return Poll::Ready(Some(Err(err)));
                }
                Poll::Ready(None) => {
                    for payload in self.decoder.finish() {
                        self.push_payload(payload);
                    }
                    self.done = true;
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

pub use types::{RunHistoryStreamFrame, StreamRunHistory};

impl Workflows {
    /// Streams the history of one run as SSE (`GET
    /// /v1/workflows/runs/{run_id}/history/stream`, `Accept:
    /// text/event-stream`) and returns the [`RunHistoryStream`] of
    /// [`RunHistoryStreamFrame`]s. This resolves when the status line
    /// arrives. The stream ends at the `data: [DONE]` sentinel or when the
    /// response ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `run_id` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`mistral_api::Client::stream`] before the status line.
    pub async fn stream_run_history(
        &self,
        run_id: &str,
        query: &StreamRunHistory,
        opts: &StreamOptions,
    ) -> Result<RunHistoryStream, Error> {
        let id = encode_segment(run_id, "run_id")?;
        let mut request = RawRequest::get(format!("{PATH}/runs/{id}/history/stream"));
        if let Some(decode_payloads) = query.decode_payloads {
            request = request.query("decode_payloads", decode_payloads.to_string());
        }
        if let Nullable::Value(last) = &query.last_event_id_query_parameter {
            request = request.query("last_event_id", last);
        }
        if let Nullable::Value(last) = &query.last_event_id {
            request = request.header("Last-Event-ID", last);
        }
        let request = request.header("accept", "text/event-stream");
        let raw = self.client().stream(request, opts).await?;
        Ok(RunHistoryStream::new(raw))
    }
}

/// The SSE stream of run history returned by
/// [`Workflows::stream_run_history`]: one [`RunHistoryStreamFrame`] per
/// `data:` frame, ended by the `data: [DONE]` sentinel or the end of the
/// response. Transport errors pass through unchanged as `Err` items (one
/// item, then the stream ends); SSE framing and event-decoding errors are
/// [`Error::Stream`] items and decoding continues with the next frame.
#[derive(Debug)]
pub struct RunHistoryStream {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<RunHistoryStreamFrame, Error>>,
    done: bool,
}

impl RunHistoryStream {
    fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: RawSseDecoder::new(),
            pending: VecDeque::new(),
            done: false,
        }
    }

    /// Decodes one raw `data:` payload into a pending item; the `[DONE]`
    /// sentinel ends the stream.
    fn push_payload(&mut self, payload: Result<Vec<u8>, Error>) {
        match payload {
            Ok(bytes) if bytes == DONE => self.done = true,
            Ok(bytes) => match serde_json::from_slice::<RunHistoryStreamFrame>(&bytes) {
                Ok(frame) => self.pending.push_back(Ok(frame)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

impl Stream for RunHistoryStream {
    type Item = Result<RunHistoryStreamFrame, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Poll::Ready(Some(item));
            }
            if self.done {
                return Poll::Ready(None);
            }
            match Pin::new(&mut self.raw).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    for payload in self.decoder.push(&chunk) {
                        self.push_payload(payload);
                    }
                }
                Poll::Ready(Some(Err(err))) => {
                    self.done = true;
                    return Poll::Ready(Some(Err(err)));
                }
                Poll::Ready(None) => {
                    for payload in self.decoder.finish() {
                        self.push_payload(payload);
                    }
                    self.done = true;
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
