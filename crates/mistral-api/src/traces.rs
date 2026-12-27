//! Traces (`POST /v1/observability/traces/search`, `POST
//! /v1/observability/traces/aggregate`, `GET /v1/observability/traces/fields`,
//! `GET /v1/observability/traces/fields/{field_name}/options`, `GET
//! /v1/observability/traces/{trace_id}`, `GET
//! /v1/observability/traces/{trace_id}/spans`, `GET
//! /v1/observability/traces/{trace_id}/spans/{span_id}`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The `metric`, `order_by`, field definitions
//! and the deep trace/span payloads are passthrough JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the traces API.
const PATH: &str = "/v1/observability/traces";

/// The wire names of the typed fields of [`TraceSearchRequest`].
const SEARCH_TYPED_KEYS: [&str; 5] = ["from", "to", "page_size", "cursor", "search_expression"];

/// The wire names of the typed fields of [`AggregationRequest`].
const AGGREGATE_TYPED_KEYS: [&str; 8] = [
    "metric",
    "from",
    "to",
    "dimensions",
    "time_dimension",
    "search_expression",
    "order_by",
    "limit",
];

impl Client {
    /// Returns the traces accessor.
    #[must_use]
    pub fn traces(&self) -> Traces<'_> {
        Traces { client: self }
    }
}

/// The typed accessor of `/v1/observability/traces*`.
#[derive(Clone, Copy, Debug)]
pub struct Traces<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Appends one optional query parameter; `Nullable::Null` is sent as an
/// empty value, `Nullable::Absent` sends nothing.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(v) => request.query(key, v.to_string()),
        Nullable::Null => request.query(key, String::new()),
        Nullable::Absent => request,
    }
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

/// The body of `POST /v1/observability/traces/search`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TraceSearchRequest {
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// Maximum number of traces to return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// The filter expression.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub search_expression: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/observability/traces/aggregate`. `metric` and
/// `order_by` are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AggregationRequest {
    /// The metric definition, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metric: Nullable<Value>,
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// The dimensions to group by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<Vec<String>>,
    /// The time dimension to bucket by.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub time_dimension: Nullable<String>,
    /// The filter expression.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub search_expression: Nullable<String>,
    /// The ordering, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub order_by: Nullable<Value>,
    /// Maximum number of rows to return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One trace (`GetTrace`); the deep fields are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    /// The trace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The root span id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_span_id: Option<String>,
    /// The root span name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_span_name: Option<String>,
    /// The start time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    /// The end time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    /// The duration in nanoseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ns: Option<i64>,
    /// The service name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_name: Option<String>,
    /// The environment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The conversation id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The workflow name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    /// The trace status code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_code: Option<String>,
    /// The number of error spans.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_count: Option<i64>,
    /// The number of spans.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_count: Option<i64>,
    /// The models used by the trace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models_used: Option<Vec<String>>,
    /// The tools used by the trace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools_used: Option<Vec<String>>,
    /// Every other field of the trace.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One span (`GetSpan`); the deep fields are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Span {
    /// The span id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The trace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The parent span id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    /// The span name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_name: Option<String>,
    /// The start time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    /// The end time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    /// The duration in nanoseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ns: Option<i64>,
    /// The span status code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_code: Option<String>,
    /// Every other field of the span.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of traces (`FeedResultGetTrace`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TraceFeed {
    /// The traces of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Trace>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/observability/traces/search` (`GetTraces`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetTraces {
    /// The page of traces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traces: Option<TraceFeed>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of spans (`FeedResultGetSpan`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpanFeed {
    /// The spans of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Span>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/traces/{trace_id}/spans`
/// (`GetSpans`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpans {
    /// The page of spans.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spans: Option<SpanFeed>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/observability/traces/aggregate`
/// (`Aggregation`); rows and meta are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Aggregation {
    /// The aggregation rows, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Value>,
    /// The aggregation metadata, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/traces/fields`
/// (`GetTraceFields`); the definitions are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetTraceFields {
    /// The field definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_definitions: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/traces/fields/{field_name}/options`
/// (`GetTraceFieldOptions`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetTraceFieldOptions {
    /// The distinct values of the field.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub options: Nullable<Vec<String>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Optional query parameters for [`Traces::fetch_options_with`] and
/// [`Traces::get_span_by_id_with`] (additive since wave 10, plan seq
/// 95385); `from`/`to` bound the time range of the returned data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceOptionsQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
}

/// Optional query parameters for [`Traces::get_trace_spans_with`]
/// (additive since wave 10, plan seq 95385).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceSpansQuery {
    /// Pagination cursor from a previous response.
    pub cursor: Nullable<String>,
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// Maximum number of spans to return.
    pub page_size: Option<u32>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
}

/// Optional query parameters for [`Traces::search_with`] (additive;
/// Owner T2 ruling Q1=A, plan seq 96162); client-python sends
/// `from`/`to`/`page_size`/`cursor` as query parameters on
/// `POST /v1/observability/traces/search`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceSearchQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
    /// Maximum number of traces to return.
    pub page_size: Option<u32>,
    /// The pagination cursor.
    pub cursor: Nullable<String>,
}

/// Optional query parameters for [`Traces::aggregate_with`] (additive;
/// Owner T2 ruling Q1=A, plan seq 96162); client-python sends `from`/`to`
/// as query parameters on `POST /v1/observability/traces/aggregate`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceAggregateQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
}

impl Traces<'_> {
    /// Searches traces (`POST /v1/observability/traces/search`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the search response shape mapped to
    /// [`Error::Decode`].
    pub async fn search(
        &self,
        req: &TraceSearchRequest,
        opts: &RequestOptions,
    ) -> Result<GetTraces, Error> {
        self.search_with(req, &TraceSearchQuery::default(), opts)
            .await
    }

    /// As in [`Traces::search`], with the optional
    /// `from`/`to`/`page_size`/`cursor` query parameters that
    /// client-python sends on this route (additive; Owner T2 ruling
    /// Q1=A, plan seq 96162). The request body is unchanged and the
    /// plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Traces::search`].
    pub async fn search_with(
        &self,
        req: &TraceSearchRequest,
        query: &TraceSearchQuery,
        opts: &RequestOptions,
    ) -> Result<GetTraces, Error> {
        let body = build_body(req, &req.extra, &SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/search"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "cursor", &query.cursor);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Aggregates traces (`POST /v1/observability/traces/aggregate`).
    ///
    /// # Errors
    ///
    /// As in [`Traces::search`], with the aggregate typed keys.
    pub async fn aggregate(
        &self,
        req: &AggregationRequest,
        opts: &RequestOptions,
    ) -> Result<Aggregation, Error> {
        self.aggregate_with(req, &TraceAggregateQuery::default(), opts)
            .await
    }

    /// As in [`Traces::aggregate`], with the optional `from`/`to` query
    /// parameters that client-python sends on this route (additive;
    /// Owner T2 ruling Q1=A, plan seq 96162). The request body is
    /// unchanged and the plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Traces::aggregate`].
    pub async fn aggregate_with(
        &self,
        req: &AggregationRequest,
        query: &TraceAggregateQuery,
        opts: &RequestOptions,
    ) -> Result<Aggregation, Error> {
        let body = build_body(req, &req.extra, &AGGREGATE_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/aggregate"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the trace field definitions (`GET
    /// /v1/observability/traces/fields`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the fields shape mapped to
    /// [`Error::Decode`].
    pub async fn get_trace_fields(&self, opts: &RequestOptions) -> Result<GetTraceFields, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/fields")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the distinct values of one trace field (`GET
    /// /v1/observability/traces/fields/{field_name}/options`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `field_name` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Traces::get_trace_fields`].
    pub async fn fetch_options(
        &self,
        field_name: &str,
        opts: &RequestOptions,
    ) -> Result<GetTraceFieldOptions, Error> {
        self.fetch_options_with(field_name, &TraceOptionsQuery::default(), opts)
            .await
    }

    /// As in [`Traces::fetch_options`], with optional `from`/`to` query
    /// parameters (additive since wave 10, plan seq 95385).
    ///
    /// # Errors
    ///
    /// As in [`Traces::fetch_options`].
    pub async fn fetch_options_with(
        &self,
        field_name: &str,
        query: &TraceOptionsQuery,
        opts: &RequestOptions,
    ) -> Result<GetTraceFieldOptions, Error> {
        let field = encode_segment(field_name, "field_name")?;
        let mut request = RawRequest::get(format!("{PATH}/fields/{field}/options"));
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one trace (`GET /v1/observability/traces/{trace_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `trace_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Traces::get_trace_fields`], with a
    /// 2xx body that is not a JSON object of the trace shape mapped to
    /// [`Error::Decode`].
    pub async fn get_trace_by_id(
        &self,
        trace_id: &str,
        opts: &RequestOptions,
    ) -> Result<Trace, Error> {
        let id = encode_segment(trace_id, "trace_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the spans of one trace (`GET
    /// /v1/observability/traces/{trace_id}/spans`).
    ///
    /// # Errors
    ///
    /// As in [`Traces::get_trace_by_id`], with a 2xx body that is not a
    /// JSON object of the spans shape mapped to [`Error::Decode`].
    pub async fn get_trace_spans(
        &self,
        trace_id: &str,
        opts: &RequestOptions,
    ) -> Result<GetSpans, Error> {
        self.get_trace_spans_with(trace_id, &TraceSpansQuery::default(), opts)
            .await
    }

    /// As in [`Traces::get_trace_spans`], with optional `cursor`/`from`/
    /// `page_size`/`to` query parameters (additive since wave 10, plan
    /// seq 95385).
    ///
    /// # Errors
    ///
    /// As in [`Traces::get_trace_spans`].
    pub async fn get_trace_spans_with(
        &self,
        trace_id: &str,
        query: &TraceSpansQuery,
        opts: &RequestOptions,
    ) -> Result<GetSpans, Error> {
        let id = encode_segment(trace_id, "trace_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/spans"));
        request = nullable_query(request, "cursor", &query.cursor);
        request = nullable_query(request, "from", &query.from);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one span of one trace (`GET
    /// /v1/observability/traces/{trace_id}/spans/{span_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `trace_id` or `span_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Traces::get_trace_by_id`], with a 2xx body that is not a JSON
    /// object of the span shape mapped to [`Error::Decode`].
    pub async fn get_span_by_id(
        &self,
        trace_id: &str,
        span_id: &str,
        opts: &RequestOptions,
    ) -> Result<Span, Error> {
        self.get_span_by_id_with(trace_id, span_id, &TraceOptionsQuery::default(), opts)
            .await
    }

    /// As in [`Traces::get_span_by_id`], with optional `from`/`to` query
    /// parameters (additive since wave 10, plan seq 95385).
    ///
    /// # Errors
    ///
    /// As in [`Traces::get_span_by_id`].
    pub async fn get_span_by_id_with(
        &self,
        trace_id: &str,
        span_id: &str,
        query: &TraceOptionsQuery,
        opts: &RequestOptions,
    ) -> Result<Span, Error> {
        let trace = encode_segment(trace_id, "trace_id")?;
        let span = encode_segment(span_id, "span_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{trace}/spans/{span}"));
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
