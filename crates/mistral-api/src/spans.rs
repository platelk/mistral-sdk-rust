//! Spans (`POST /v1/observability/spans/search`, `POST
//! /v1/observability/spans/aggregate`, `POST
//! /v1/observability/spans/evaluations/aggregate`, `POST
//! /v1/observability/spans/evaluations/search`, `POST
//! /v1/observability/spans/evaluations/search/latest`, `POST
//! /v1/observability/pipeline-results/search`, `GET
//! /v1/observability/pipelines/{pipeline_id}/results/fields`, `GET
//! /v1/observability/spans/fields`, `GET
//! /v1/observability/spans/evaluations/fields`, `GET
//! /v1/observability/spans/fields/{field_name}/options`, `GET
//! /v1/observability/spans/evaluations/fields/{field_name}/options`),
//! typed on top of [`Client::send`](crate::Client::send). Decoding is
//! lenient: response fields are optional and unmodelled keys are kept in
//! `extra` and re-serialised unchanged. The `metric`, `time_dimension`,
//! `order_by`, field definitions, span-evaluation and pipeline-result
//! payloads are passthrough JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the spans API.
const PATH: &str = "/v1/observability/spans";

/// The endpoint path of the pipeline-results search API.
const PIPELINE_RESULTS_PATH: &str = "/v1/observability/pipeline-results";

/// The endpoint path of the pipelines API.
const PIPELINES_PATH: &str = "/v1/observability/pipelines";

/// The wire names of the typed fields of [`SpanSearchRequest`].
const SEARCH_TYPED_KEYS: [&str; 5] = ["from", "to", "page_size", "cursor", "search_expression"];

/// The wire names of the typed fields of [`PipelineResultsSearchRequest`].
const PIPELINE_SEARCH_TYPED_KEYS: [&str; 6] = [
    "from",
    "to",
    "page_size",
    "cursor",
    "pipeline_config_slugs",
    "search_expression",
];

/// The wire names of the typed fields of [`SpanAggregationRequest`].
const AGGREGATE_TYPED_KEYS: [&str; 8] = [
    "from",
    "to",
    "metric",
    "dimensions",
    "time_dimension",
    "search_expression",
    "order_by",
    "limit",
];

impl Client {
    /// Returns the spans accessor.
    #[must_use]
    pub fn spans(&self) -> Spans<'_> {
        Spans { client: self }
    }
}

/// The typed accessor of `/v1/observability/spans*` (and
/// `/v1/observability/pipeline-results*`).
#[derive(Clone, Copy, Debug)]
pub struct Spans<'a> {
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

/// The body of `POST /v1/observability/spans/search` and of the span
/// evaluation searches (`SpansRequest` / `SpanEvaluationsRequest` with the
/// pagination fields).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpanSearchRequest {
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// Maximum number of spans to return.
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

/// The body of `POST /v1/observability/pipeline-results/search`
/// (`PipelineResultsRequest` with the pagination fields).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelineResultsSearchRequest {
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// Maximum number of results to return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// The pipeline configuration slugs to search.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_config_slugs: Vec<String>,
    /// The filter expression.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub search_expression: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/observability/spans/aggregate` and `POST
/// /v1/observability/spans/evaluations/aggregate`. `metric`,
/// `time_dimension` and `order_by` are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpanAggregationRequest {
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// The metric definition, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metric: Nullable<Value>,
    /// The dimensions to group by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<Vec<String>>,
    /// The time dimension to bucket by, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub time_dimension: Nullable<Value>,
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
    /// The customer id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_id: Option<String>,
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// The trace state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_state: Option<String>,
    /// Every other field of the span.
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

/// The response of `POST /v1/observability/spans/search` (`GetSpans`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpans {
    /// The page of spans.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spans: Option<SpanFeed>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of span evaluations (`FeedResultGetSpanEvaluation`); the
/// evaluation payloads are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpanEvaluationFeed {
    /// The span evaluations of this page, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Value>,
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

/// The response of `POST /v1/observability/spans/evaluations/search` and
/// `.../search/latest` (`GetSpanEvaluations`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpanEvaluations {
    /// The page of span evaluations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_evaluations: Option<SpanEvaluationFeed>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of pipeline results (`FeedResultGetPipelineResult`); the
/// result payloads are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelineResultFeed {
    /// The pipeline results of this page, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Value>,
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

/// The response of `POST /v1/observability/pipeline-results/search`
/// (`GetPipelineResults`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetPipelineResults {
    /// The page of pipeline results.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipeline_results: Option<PipelineResultFeed>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/observability/spans/aggregate` and `POST
/// /v1/observability/spans/evaluations/aggregate` (`Aggregation`); rows
/// and meta are passthrough JSON.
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

/// The response of `GET /v1/observability/spans/fields` (`GetSpanFields`);
/// the definitions are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpanFields {
    /// The field definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_definitions: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/spans/evaluations/fields`
/// (`GetSpanEvaluationFields`); the definitions are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpanEvaluationFields {
    /// The field definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_definitions: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET
/// /v1/observability/pipelines/{pipeline_id}/results/fields`
/// (`GetPipelineResultFields`); the definitions are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetPipelineResultFields {
    /// The field definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_definitions: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/spans/fields/{field_name}/options`
/// (`GetSpanFieldOptions`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpanFieldOptions {
    /// The distinct values of the field.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub options: Nullable<Vec<String>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET
/// /v1/observability/spans/evaluations/fields/{field_name}/options`
/// (`GetSpanEvaluationFieldOptions`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSpanEvaluationFieldOptions {
    /// The distinct values of the field.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub options: Nullable<Vec<String>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Optional query parameters for [`Spans::fetch_span_field_options_with`]
/// and [`Spans::fetch_span_eval_field_options_with`] (additive since wave
/// 10, plan seq 95385); `from`/`to` bound the time range of the distinct
/// values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpanOptionsQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
}

/// Optional query parameters for the span search `*_with` methods
/// ([`Spans::search_with`], [`Spans::search_span_evaluations_with`],
/// [`Spans::search_latest_span_evaluations_with`],
/// [`Spans::search_pipeline_results_with`]) (additive; Owner T2 ruling
/// Q1=A, plan seq 96162); client-python sends
/// `from`/`to`/`page_size`/`cursor` as query parameters on those POST
/// routes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpanSearchQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
    /// Maximum number of results to return.
    pub page_size: Option<u32>,
    /// The pagination cursor.
    pub cursor: Nullable<String>,
}

/// Optional query parameters for the span aggregate `*_with` methods
/// ([`Spans::aggregate_with`], [`Spans::aggregate_span_evaluations_with`])
/// (additive; Owner T2 ruling Q1=A, plan seq 96162); client-python sends
/// `from`/`to` as query parameters on those POST routes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpanAggregateQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
}

impl Spans<'_> {
    /// Searches spans (`POST /v1/observability/spans/search`).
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
        req: &SpanSearchRequest,
        opts: &RequestOptions,
    ) -> Result<GetSpans, Error> {
        self.search_with(req, &SpanSearchQuery::default(), opts)
            .await
    }

    /// As in [`Spans::search`], with the optional
    /// `from`/`to`/`page_size`/`cursor` query parameters that
    /// client-python sends on this route (additive; Owner T2 ruling
    /// Q1=A, plan seq 96162). The request body is unchanged and the
    /// plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Spans::search`].
    pub async fn search_with(
        &self,
        req: &SpanSearchRequest,
        query: &SpanSearchQuery,
        opts: &RequestOptions,
    ) -> Result<GetSpans, Error> {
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

    /// Aggregates spans (`POST /v1/observability/spans/aggregate`).
    ///
    /// # Errors
    ///
    /// As in [`Spans::search`], with the aggregate typed keys.
    pub async fn aggregate(
        &self,
        req: &SpanAggregationRequest,
        opts: &RequestOptions,
    ) -> Result<Aggregation, Error> {
        self.aggregate_with(req, &SpanAggregateQuery::default(), opts)
            .await
    }

    /// As in [`Spans::aggregate`], with the optional `from`/`to` query
    /// parameters that client-python sends on this route (additive; Owner
    /// T2 ruling Q1=A, plan seq 96162). The request body is unchanged and
    /// the plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Spans::aggregate`].
    pub async fn aggregate_with(
        &self,
        req: &SpanAggregationRequest,
        query: &SpanAggregateQuery,
        opts: &RequestOptions,
    ) -> Result<Aggregation, Error> {
        let body = build_body(req, &req.extra, &AGGREGATE_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/aggregate"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Aggregates span evaluations (`POST
    /// /v1/observability/spans/evaluations/aggregate`).
    ///
    /// # Errors
    ///
    /// As in [`Spans::aggregate`].
    pub async fn aggregate_span_evaluations(
        &self,
        req: &SpanAggregationRequest,
        opts: &RequestOptions,
    ) -> Result<Aggregation, Error> {
        self.aggregate_span_evaluations_with(req, &SpanAggregateQuery::default(), opts)
            .await
    }

    /// As in [`Spans::aggregate_span_evaluations`], with the optional
    /// `from`/`to` query parameters that client-python sends on this route
    /// (additive; Owner T2 ruling Q1=A, plan seq 96162). The request body
    /// is unchanged and the plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Spans::aggregate_span_evaluations`].
    pub async fn aggregate_span_evaluations_with(
        &self,
        req: &SpanAggregationRequest,
        query: &SpanAggregateQuery,
        opts: &RequestOptions,
    ) -> Result<Aggregation, Error> {
        let body = build_body(req, &req.extra, &AGGREGATE_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/evaluations/aggregate"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Searches span evaluations (`POST
    /// /v1/observability/spans/evaluations/search`).
    ///
    /// # Errors
    ///
    /// As in [`Spans::search`].
    pub async fn search_span_evaluations(
        &self,
        req: &SpanSearchRequest,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluations, Error> {
        self.search_span_evaluations_with(req, &SpanSearchQuery::default(), opts)
            .await
    }

    /// As in [`Spans::search_span_evaluations`], with the optional
    /// `from`/`to`/`page_size`/`cursor` query parameters that
    /// client-python sends on this route (additive; Owner T2 ruling
    /// Q1=A, plan seq 96162). The request body is unchanged and the
    /// plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Spans::search_span_evaluations`].
    pub async fn search_span_evaluations_with(
        &self,
        req: &SpanSearchRequest,
        query: &SpanSearchQuery,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluations, Error> {
        let body = build_body(req, &req.extra, &SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/evaluations/search"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "cursor", &query.cursor);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Searches the latest span evaluations (`POST
    /// /v1/observability/spans/evaluations/search/latest`).
    ///
    /// # Errors
    ///
    /// As in [`Spans::search`].
    pub async fn search_latest_span_evaluations(
        &self,
        req: &SpanSearchRequest,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluations, Error> {
        self.search_latest_span_evaluations_with(req, &SpanSearchQuery::default(), opts)
            .await
    }

    /// As in [`Spans::search_latest_span_evaluations`], with the
    /// optional `from`/`to`/`page_size`/`cursor` query parameters that
    /// client-python sends on this route (additive; Owner T2 ruling
    /// Q1=A, plan seq 96162). The request body is unchanged and the
    /// plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Spans::search_latest_span_evaluations`].
    pub async fn search_latest_span_evaluations_with(
        &self,
        req: &SpanSearchRequest,
        query: &SpanSearchQuery,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluations, Error> {
        let body = build_body(req, &req.extra, &SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/evaluations/search/latest"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "cursor", &query.cursor);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Searches pipeline results (`POST
    /// /v1/observability/pipeline-results/search`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Spans::search`].
    pub async fn search_pipeline_results(
        &self,
        req: &PipelineResultsSearchRequest,
        opts: &RequestOptions,
    ) -> Result<GetPipelineResults, Error> {
        self.search_pipeline_results_with(req, &SpanSearchQuery::default(), opts)
            .await
    }

    /// As in [`Spans::search_pipeline_results`], with the optional
    /// `from`/`to`/`page_size`/`cursor` query parameters that
    /// client-python sends on this route (additive; Owner T2 ruling
    /// Q1=A, plan seq 96162). The request body is unchanged and the
    /// plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Spans::search_pipeline_results`].
    pub async fn search_pipeline_results_with(
        &self,
        req: &PipelineResultsSearchRequest,
        query: &SpanSearchQuery,
        opts: &RequestOptions,
    ) -> Result<GetPipelineResults, Error> {
        let body = build_body(req, &req.extra, &PIPELINE_SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PIPELINE_RESULTS_PATH}/search"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "cursor", &query.cursor);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the pipeline result field definitions (`GET
    /// /v1/observability/pipelines/{pipeline_id}/results/fields`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `pipeline_id` is empty/`.`/`..`,
    /// before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the fields shape mapped to [`Error::Decode`].
    pub async fn list_pipeline_result_fields(
        &self,
        pipeline_id: &str,
        opts: &RequestOptions,
    ) -> Result<GetPipelineResultFields, Error> {
        let id = encode_segment(pipeline_id, "pipeline_id")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PIPELINES_PATH}/{id}/results/fields")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists the span field definitions (`GET
    /// /v1/observability/spans/fields`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the fields shape mapped to
    /// [`Error::Decode`].
    pub async fn list_span_fields(&self, opts: &RequestOptions) -> Result<GetSpanFields, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/fields")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the span evaluation field definitions (`GET
    /// /v1/observability/spans/evaluations/fields`).
    ///
    /// # Errors
    ///
    /// As in [`Spans::list_span_fields`].
    pub async fn list_span_eval_fields(
        &self,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluationFields, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/evaluations/fields")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the distinct values of one span field (`GET
    /// /v1/observability/spans/fields/{field_name}/options`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `field_name` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Spans::list_span_fields`].
    pub async fn fetch_span_field_options(
        &self,
        field_name: &str,
        opts: &RequestOptions,
    ) -> Result<GetSpanFieldOptions, Error> {
        self.fetch_span_field_options_with(field_name, &SpanOptionsQuery::default(), opts)
            .await
    }

    /// As in [`Spans::fetch_span_field_options`], with optional `from`/`to`
    /// query parameters (additive since wave 10, plan seq 95385).
    ///
    /// # Errors
    ///
    /// As in [`Spans::fetch_span_field_options`].
    pub async fn fetch_span_field_options_with(
        &self,
        field_name: &str,
        query: &SpanOptionsQuery,
        opts: &RequestOptions,
    ) -> Result<GetSpanFieldOptions, Error> {
        let field = encode_segment(field_name, "field_name")?;
        let mut request = RawRequest::get(format!("{PATH}/fields/{field}/options"));
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the distinct values of one span evaluation field (`GET
    /// /v1/observability/spans/evaluations/fields/{field_name}/options`).
    ///
    /// # Errors
    ///
    /// As in [`Spans::fetch_span_field_options`].
    pub async fn fetch_span_eval_field_options(
        &self,
        field_name: &str,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluationFieldOptions, Error> {
        self.fetch_span_eval_field_options_with(field_name, &SpanOptionsQuery::default(), opts)
            .await
    }

    /// As in [`Spans::fetch_span_eval_field_options`], with optional
    /// `from`/`to` query parameters (additive since wave 10, plan seq
    /// 95385).
    ///
    /// # Errors
    ///
    /// As in [`Spans::fetch_span_eval_field_options`].
    pub async fn fetch_span_eval_field_options_with(
        &self,
        field_name: &str,
        query: &SpanOptionsQuery,
        opts: &RequestOptions,
    ) -> Result<GetSpanEvaluationFieldOptions, Error> {
        let field = encode_segment(field_name, "field_name")?;
        let mut request = RawRequest::get(format!("{PATH}/evaluations/fields/{field}/options"));
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
