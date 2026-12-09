//! The workflows executions endpoints, mirroring
//! `mistralai/client/executions.py`: `GET
//! /v1/workflows/executions/{execution_id}` (+ `/history`), `POST
//! .../signals`, `.../queries`, `.../cancel`, `.../terminate`,
//! `.../reset`, `.../updates`, the bulk `POST
//! /v1/workflows/executions/cancel` and `.../terminate`, `GET .../logs`
//! (+ the SSE `.../logs/stream`), the SSE `GET .../stream` and the `GET
//! .../trace/info|events|otel|summary`. The methods hang off
//! [`Workflows`](crate::control_plane::Workflows) and go through
//! [`mistral_api::Client::send`] / [`mistral_api::Client::stream`].

pub mod types;

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use mistral_api::sse::RawSseDecoder;
use mistral_api::{Error, Nullable, RawRequest, RawStream, RequestOptions, StreamOptions};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::control_plane::{WorkflowExecutionResponse, Workflows};

pub use types::{
    BatchExecutionBody, BatchExecutionResponse, BatchExecutionResult, EventSource,
    ExecutionLogRecord, ExecutionLogSearchResponse, ExecutionLogStreamData,
    ExecutionLogStreamFrame, ExecutionStreamData, ExecutionStreamFrame, ExecutionTraceBase,
    ExecutionTraceInfoResponse, GetExecution, GetExecutionHistory, GetExecutionLogs,
    GetExecutionTraceEvents, LogOrder, QueryInvocation, QueryWorkflowResponse, ResetInvocation,
    SignalInvocation, SignalWorkflowResponse, StreamExecution, StreamExecutionLogs,
    UpdateInvocation, UpdateWorkflowResponse, WorkflowExecutionTraceEventsResponse,
    WorkflowExecutionTraceOtelResponse, WorkflowExecutionTraceSummaryResponse,
};

/// The `/v1/workflows/executions` path prefix.
const PATH: &str = "/v1/workflows/executions";

/// The `data: [DONE]` sentinel that ends a streaming response.
const DONE: &[u8] = b"[DONE]";

const SIGNAL_TYPED_KEYS: [&str; 3] = ["name", "input", "call_context"];
const QUERY_TYPED_KEYS: [&str; 2] = ["name", "input"];
const RESET_TYPED_KEYS: [&str; 4] = ["event_id", "reason", "exclude_signals", "exclude_updates"];
const UPDATE_TYPED_KEYS: [&str; 3] = ["name", "input", "call_context"];
const BATCH_TYPED_KEYS: [&str; 1] = ["execution_ids"];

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

/// Builds the query of `GET .../logs`.
fn logs_query(mut request: RawRequest, query: &GetExecutionLogs) -> RawRequest {
    request = nullable_query(request, "run_id", &query.run_id);
    request = nullable_query(request, "activity_id", &query.activity_id);
    request = nullable_query(request, "after", &query.after);
    request = nullable_query(request, "before", &query.before);
    if let Some(order) = &query.order {
        request = request.query("order", order.as_str());
    }
    request = nullable_query(request, "cursor", &query.cursor);
    if let Some(limit) = query.limit {
        request = request.query("limit", limit.to_string());
    }
    request
}

/// Builds the query of `GET .../logs/stream`.
fn logs_stream_query(mut request: RawRequest, query: &StreamExecutionLogs) -> RawRequest {
    request = nullable_query(request, "run_id", &query.run_id);
    request = nullable_query(request, "activity_id", &query.activity_id);
    request = nullable_query(request, "after", &query.after);
    request = nullable_query(request, "last_event_id", &query.last_event_id);
    request
}

impl Workflows {
    /// Gets one execution (`GET /v1/workflows/executions/{execution_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `execution_id` is empty/`.`/`..`,
    /// before any request; otherwise any [`Error`] of
    /// [`mistral_api::Client::send`], with a 2xx body that is not a JSON
    /// object of the execution shape mapped to [`Error::Decode`].
    pub async fn get_execution(
        &self,
        execution_id: &str,
        query: &GetExecution,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}"));
        if let Some(include_search_keys) = query.include_search_keys {
            request = request.query("include_search_keys", include_search_keys.to_string());
        }
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets the history of one execution (`GET
    /// /v1/workflows/executions/{execution_id}/history`), decoded as raw
    /// JSON (the upstream response is untyped `Any`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn get_execution_history(
        &self,
        execution_id: &str,
        query: &GetExecutionHistory,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/history"));
        if let Some(decode_payloads) = query.decode_payloads {
            request = request.query("decode_payloads", decode_payloads.to_string());
        }
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Sends a signal to one execution (`POST
    /// /v1/workflows/executions/{execution_id}/signals`, 202).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`], with the signal typed keys.
    pub async fn signal_execution(
        &self,
        execution_id: &str,
        req: &SignalInvocation,
        opts: &RequestOptions,
    ) -> Result<SignalWorkflowResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let body = build_body(req, &req.extra, &SIGNAL_TYPED_KEYS)?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/signals"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Sends a query to one execution (`POST
    /// /v1/workflows/executions/{execution_id}/queries`, 200).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`], with the query typed keys.
    pub async fn query_execution(
        &self,
        execution_id: &str,
        req: &QueryInvocation,
        opts: &RequestOptions,
    ) -> Result<QueryWorkflowResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let body = build_body(req, &req.extra, &QUERY_TYPED_KEYS)?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/queries"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Cancels one execution (`POST
    /// /v1/workflows/executions/{execution_id}/cancel`, 204).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn cancel_execution(
        &self,
        execution_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        self.client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/cancel"), Value::Null),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Terminates one execution (`POST
    /// /v1/workflows/executions/{execution_id}/terminate`, 204).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn terminate_execution(
        &self,
        execution_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        self.client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/terminate"), Value::Null),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Cancels many executions at once (`POST
    /// /v1/workflows/executions/cancel`, 200).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with the batch
    /// typed keys.
    pub async fn batch_cancel_executions(
        &self,
        req: &BatchExecutionBody,
        opts: &RequestOptions,
    ) -> Result<BatchExecutionResponse, Error> {
        let body = build_body(req, &req.extra, &BATCH_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::post_json(format!("{PATH}/cancel"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Terminates many executions at once (`POST
    /// /v1/workflows/executions/terminate`, 200).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::batch_cancel_executions`].
    pub async fn batch_terminate_executions(
        &self,
        req: &BatchExecutionBody,
        opts: &RequestOptions,
    ) -> Result<BatchExecutionResponse, Error> {
        let body = build_body(req, &req.extra, &BATCH_TYPED_KEYS)?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/terminate"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Resets one execution to an earlier event (`POST
    /// /v1/workflows/executions/{execution_id}/reset`, 204).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`], with the reset typed keys.
    pub async fn reset_execution(
        &self,
        execution_id: &str,
        req: &ResetInvocation,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let body = build_body(req, &req.extra, &RESET_TYPED_KEYS)?;
        self.client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/reset"), body),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Sends an update to one execution (`POST
    /// /v1/workflows/executions/{execution_id}/updates`, 200).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`], with the update typed keys.
    pub async fn update_execution(
        &self,
        execution_id: &str,
        req: &UpdateInvocation,
        opts: &RequestOptions,
    ) -> Result<UpdateWorkflowResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/updates"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets the logs of one execution (`GET
    /// /v1/workflows/executions/{execution_id}/logs`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn get_execution_logs(
        &self,
        execution_id: &str,
        query: &GetExecutionLogs,
        opts: &RequestOptions,
    ) -> Result<ExecutionLogSearchResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let response = self
            .client()
            .send(
                logs_query(RawRequest::get(format!("{PATH}/{id}/logs")), query),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Streams the logs of one execution as SSE (`GET
    /// /v1/workflows/executions/{execution_id}/logs/stream`, `Accept:
    /// text/event-stream`) and returns the [`ExecutionLogStream`] of
    /// [`ExecutionLogStreamFrame`]s. This resolves when the status line
    /// arrives. The stream ends at the `data: [DONE]` sentinel or when
    /// the response ends.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::stream`] before the status
    /// line.
    pub async fn stream_execution_logs(
        &self,
        execution_id: &str,
        query: &StreamExecutionLogs,
        opts: &StreamOptions,
    ) -> Result<ExecutionLogStream, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let request = logs_stream_query(RawRequest::get(format!("{PATH}/{id}/logs/stream")), query)
            .header("accept", "text/event-stream");
        let raw = self.client().stream(request, opts).await?;
        Ok(FrameStream::new(raw))
    }

    /// Streams the events of one execution as SSE (`GET
    /// /v1/workflows/executions/{execution_id}/stream`, `Accept:
    /// text/event-stream`) and returns the [`ExecutionStream`] of
    /// [`ExecutionStreamFrame`]s. This resolves when the status line
    /// arrives. The stream ends at the `data: [DONE]` sentinel or when
    /// the response ends.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::stream`] before the status
    /// line.
    pub async fn stream_execution(
        &self,
        execution_id: &str,
        query: &StreamExecution,
        opts: &StreamOptions,
    ) -> Result<ExecutionStream, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/stream"));
        request = nullable_enum_query(
            request,
            "event_source",
            &query.event_source,
            EventSource::as_str,
        );
        request = nullable_query(request, "last_event_id", &query.last_event_id);
        let request = request.header("accept", "text/event-stream");
        let raw = self.client().stream(request, opts).await?;
        Ok(FrameStream::new(raw))
    }

    /// Gets the trace info of one execution (`GET
    /// /v1/workflows/executions/{execution_id}/trace/info`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn get_execution_trace_info(
        &self,
        execution_id: &str,
        opts: &RequestOptions,
    ) -> Result<ExecutionTraceInfoResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}/trace/info")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the trace events of one execution (`GET
    /// /v1/workflows/executions/{execution_id}/trace/events`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn get_execution_trace_events(
        &self,
        execution_id: &str,
        query: &GetExecutionTraceEvents,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionTraceEventsResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/trace/events"));
        if let Some(merge) = query.merge_same_id_events {
            request = request.query("merge_same_id_events", merge.to_string());
        }
        if let Some(include) = query.include_internal_events {
            request = request.query("include_internal_events", include.to_string());
        }
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets the OpenTelemetry trace of one execution (`GET
    /// /v1/workflows/executions/{execution_id}/trace/otel`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn get_execution_trace_otel(
        &self,
        execution_id: &str,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionTraceOtelResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}/trace/otel")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the trace summary of one execution (`GET
    /// /v1/workflows/executions/{execution_id}/trace/summary`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_execution`].
    pub async fn get_execution_trace_summary(
        &self,
        execution_id: &str,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionTraceSummaryResponse, Error> {
        let id = encode_segment(execution_id, "execution_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}/trace/summary")), opts)
            .await?;
        decode(&response.body)
    }
}

/// The SSE stream of execution frames returned by
/// [`Workflows::stream_execution`] and [`Workflows::stream_execution_logs`]:
/// one frame per `data:` payload, ended by the `data: [DONE]` sentinel or
/// the end of the response. Transport errors pass through unchanged as
/// `Err` items (one item, then the stream ends); SSE framing and
/// event-decoding errors are [`Error::Stream`] items and decoding
/// continues with the next frame.
#[derive(Debug)]
pub struct FrameStream<T> {
    raw: RawStream,
    decoder: RawSseDecoder,
    pending: VecDeque<Result<T, Error>>,
    done: bool,
}

impl<T: serde::de::DeserializeOwned> FrameStream<T> {
    /// Wraps a raw response stream into a frame stream.
    #[must_use]
    pub fn new(raw: RawStream) -> Self {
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
            Ok(bytes) => match serde_json::from_slice::<T>(&bytes) {
                Ok(frame) => self.pending.push_back(Ok(frame)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            },
            Err(err) => self.pending.push_back(Err(err)),
        }
    }
}

// Every field is owned behind a boxed stream, so the stream is `Unpin`
// for any frame type.
impl<T: serde::de::DeserializeOwned> Unpin for FrameStream<T> {}

impl<T: serde::de::DeserializeOwned> Stream for FrameStream<T> {
    type Item = Result<T, Error>;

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

/// The SSE stream of execution event frames returned by
/// [`Workflows::stream_execution`].
pub type ExecutionStream = FrameStream<ExecutionStreamFrame>;

/// The SSE stream of execution log frames returned by
/// [`Workflows::stream_execution_logs`].
pub type ExecutionLogStream = FrameStream<ExecutionLogStreamFrame>;
