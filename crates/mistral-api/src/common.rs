//! The wire types shared by the transport and the endpoint modules: the API
//! key, the raw request/response envelopes, the options, and the lenient
//! response helpers (`Usage`, `ValidationDetail`, `LocPart`).

use std::fmt::Write as _;
use std::future::Future;
use std::time::Duration;

use bytes::Bytes;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::error::Error;

/// The API key. `Debug` is redacted (`ApiKey(***)`); there is no `Display`,
/// so the key cannot leak through formatting.
#[derive(Clone)]
pub struct ApiKey(String);

impl ApiKey {
    /// Wraps a key read from the environment or a secret store.
    #[must_use]
    pub fn new(key: String) -> Self {
        Self(key)
    }

    /// The key itself, for callers that need to send it elsewhere.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

/// Whether a request may be retried after an unknown outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idempotency {
    /// Safe to retry: the request has no side effects (GETs, inference
    /// POSTs). Retried on 429, 5xx, timeout and transport errors.
    Safe,
    /// Unsafe: retried only on 429 and on connect errors where the request
    /// was never sent; a timeout, 5xx or dropped connection after sending
    /// is [`Error::Ambiguous`].
    Unsafe,
}

/// The retry policy of a client: how many retries after the first attempt,
/// and the base of the exponential backoff.
#[derive(Clone, Debug)]
pub struct RetryPolicy {
    /// Retries after the first attempt; at most 10.
    pub max_retries: u32,
    /// The backoff base; the wait before retry `n` is uniform in
    /// `[0, min(base * 2^(n-1), 8 s)]`, unless a `Retry-After` header wins.
    pub backoff_base: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            backoff_base: Duration::from_millis(500),
        }
    }
}

/// Per-call overrides for [`Client::send`](crate::Client::send). `None` means
/// the client's value; `admit: false` skips the client's
/// [`Admission`](crate::Admission) gate.
#[derive(Clone, Debug, Default)]
pub struct RequestOptions {
    /// The per-attempt timeout; `Some(Duration::ZERO)` is
    /// `InvalidConfig { field: "timeout" }`.
    pub timeout: Option<Duration>,
    /// The per-call retry count; above 10 is `InvalidConfig { field:
    /// "max_retries" }`.
    pub max_retries: Option<u32>,
    /// Whether this call awaits an admission permit.
    pub admit: bool,
}

/// Per-call overrides for [`Client::stream`](crate::Client::stream). `None`
/// means the default (30 s connect, 60 s idle, the client's retry count);
/// `Some(Duration::ZERO)` disables that timeout.
#[derive(Clone, Debug, Default)]
pub struct StreamOptions {
    /// Bounds reaching the status line.
    pub connect_timeout: Option<Duration>,
    /// Bounds the gap between chunks; an idle gap over it yields one
    /// `Err(Error::Timeout)` item and ends the stream.
    pub idle_timeout: Option<Duration>,
    /// The per-call retry count; above 10 is `InvalidConfig { field:
    /// "max_retries" }`.
    pub max_retries: Option<u32>,
    /// Whether this call awaits an admission permit (held until the status
    /// line arrives).
    pub admit: bool,
}

/// The body of a [`RawRequest`].
#[derive(Clone, Debug)]
pub enum RawBody {
    /// No body (GET, DELETE).
    Empty,
    /// A JSON body (`content-type: application/json`).
    Json(Value),
    /// A multipart/form-data upload, rebuilt from the spec on every attempt.
    Multipart(MultipartSpec),
    /// Raw bytes with an explicit `content-type` (a binary body, such as an
    /// upload's content PUT). The content type is validated by the
    /// constructor, so a retried request resends identical bytes.
    Bytes {
        /// The body bytes, sent verbatim.
        bytes: Bytes,
        /// The `content-type` header value, validated by the constructor.
        content_type: String,
    },
}

/// A multipart upload. The reqwest form is rebuilt from this spec on every
/// attempt, so a retried request resends identical bytes.
#[derive(Clone, Debug)]
pub struct MultipartSpec {
    /// The text fields, in order.
    pub fields: Vec<(String, String)>,
    /// The form field name of the file part.
    pub file_field: String,
    /// The filename sent in the file part's content disposition.
    pub file_name: String,
    /// The file bytes.
    pub bytes: Bytes,
    /// The file part's `content-type`; an invalid MIME type is
    /// `InvalidConfig { field: "mime" }` at call time, before any I/O.
    pub mime: Option<String>,
}

/// A raw HTTP request to send through the client.
#[derive(Clone, Debug)]
pub struct RawRequest {
    /// The HTTP method.
    pub method: reqwest::Method,
    /// The path, joined onto the client's base URL; must start with `/` and
    /// never leave the configured origin.
    pub path: String,
    /// The query pairs, appended in order.
    pub query: Vec<(String, String)>,
    /// Extra headers, appended in order; `authorization`, `user-agent`,
    /// `content-type`, `content-length` and `host` (any case) are reserved.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: RawBody,
    /// The idempotency class, set by the constructor and overridable.
    pub idempotency: Idempotency,
}

impl RawRequest {
    /// A `GET` (safe, no body).
    #[must_use]
    pub fn get(path: impl Into<String>) -> Self {
        Self::with(
            reqwest::Method::GET,
            path,
            RawBody::Empty,
            Idempotency::Safe,
        )
    }

    /// A `POST` with a JSON body (safe: inference POSTs have no side
    /// effects).
    #[must_use]
    pub fn post_json(path: impl Into<String>, body: Value) -> Self {
        Self::with(
            reqwest::Method::POST,
            path,
            RawBody::Json(body),
            Idempotency::Safe,
        )
    }

    /// A `DELETE` (unsafe).
    #[must_use]
    pub fn delete(path: impl Into<String>) -> Self {
        Self::with(
            reqwest::Method::DELETE,
            path,
            RawBody::Empty,
            Idempotency::Unsafe,
        )
    }

    /// A `PATCH` (unsafe: a mutation), no body.
    #[must_use]
    pub fn patch(path: impl Into<String>) -> Self {
        Self::with(
            reqwest::Method::PATCH,
            path,
            RawBody::Empty,
            Idempotency::Unsafe,
        )
    }

    /// A `PATCH` with a JSON body (unsafe: a mutation).
    #[must_use]
    pub fn patch_json(path: impl Into<String>, body: Value) -> Self {
        Self::with(
            reqwest::Method::PATCH,
            path,
            RawBody::Json(body),
            Idempotency::Unsafe,
        )
    }

    /// A `PUT` (unsafe: a mutation), no body.
    #[must_use]
    pub fn put(path: impl Into<String>) -> Self {
        Self::with(
            reqwest::Method::PUT,
            path,
            RawBody::Empty,
            Idempotency::Unsafe,
        )
    }

    /// A `PUT` with a JSON body (unsafe: a mutation).
    #[must_use]
    pub fn put_json(path: impl Into<String>, body: Value) -> Self {
        Self::with(
            reqwest::Method::PUT,
            path,
            RawBody::Json(body),
            Idempotency::Unsafe,
        )
    }

    /// A `PUT` with a raw bytes body and an explicit `content-type` (unsafe:
    /// a mutation).
    ///
    /// # Errors
    ///
    /// `Error::InvalidConfig { field: "mime" }` when `content_type` does not
    /// parse as a `type/subtype` essence (parameters after `;` are allowed),
    /// before any I/O.
    pub fn put_bytes(
        path: impl Into<String>,
        bytes: Bytes,
        content_type: impl Into<String>,
    ) -> Result<Self, Error> {
        let content_type = content_type.into();
        if !valid_mime(&content_type) {
            return Err(Error::InvalidConfig { field: "mime" });
        }
        Ok(Self::with(
            reqwest::Method::PUT,
            path,
            RawBody::Bytes {
                bytes,
                content_type,
            },
            Idempotency::Unsafe,
        ))
    }

    /// A `POST` with a multipart/form-data body (unsafe: an upload).
    #[must_use]
    pub fn post_multipart(path: impl Into<String>, spec: MultipartSpec) -> Self {
        Self::with(
            reqwest::Method::POST,
            path,
            RawBody::Multipart(spec),
            Idempotency::Unsafe,
        )
    }

    fn with(
        method: reqwest::Method,
        path: impl Into<String>,
        body: RawBody,
        idempotency: Idempotency,
    ) -> Self {
        Self {
            method,
            path: path.into(),
            query: Vec::new(),
            headers: Vec::new(),
            body,
            idempotency,
        }
    }

    /// Overrides the idempotency class.
    #[must_use]
    pub fn idempotency(mut self, idempotency: Idempotency) -> Self {
        self.idempotency = idempotency;
        self
    }

    /// Appends a query pair (order is kept).
    #[must_use]
    pub fn query(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((key.into(), value.into()));
        self
    }

    /// Appends an extra header (duplicates are kept, in order).
    #[must_use]
    pub fn header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((key.into(), value.into()));
        self
    }
}

/// A raw HTTP response: any 2xx is success.
#[derive(Clone, Debug)]
pub struct RawResponse {
    /// The HTTP status code.
    pub status: u16,
    /// The response headers: names lowercased, values lossy UTF-8,
    /// duplicates kept in arrival order.
    pub headers: Vec<(String, String)>,
    /// The full body (at most the client's `max_body_bytes`).
    pub body: Bytes,
}

/// Token usage of one response, leniently decoded: a field of the wrong type,
/// negative, fractional or `null` becomes `None`; unknown fields are kept in
/// `extra`. Serialising omits the `None` fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Usage {
    /// The prompt tokens, when the API reported them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<u64>,
    /// The completion tokens, when the API reported them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u64>,
    /// The total tokens, when the API reported them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    /// Every other field of the usage object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl<'de> Deserialize<'de> for Usage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut map = Map::<String, Value>::deserialize(deserializer)?;
        let take = |map: &mut Map<String, Value>, key: &str| -> Option<u64> {
            // `as_u64` is `Some` only for a non-negative integer that fits a
            // u64: a wrong type, a negative, a fractional or null value all
            // become `None`.
            map.remove(key).and_then(|value| value.as_u64())
        };
        let prompt_tokens = take(&mut map, "prompt_tokens");
        let completion_tokens = take(&mut map, "completion_tokens");
        let total_tokens = take(&mut map, "total_tokens");
        Ok(Self {
            prompt_tokens,
            completion_tokens,
            total_tokens,
            extra: map,
        })
    }
}

/// One entry of a 422 `detail` array.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationDetail {
    /// The location of the offending field, as wire parts (`"body"`, `"model"`
    /// → [`LocPart::Key`], `0` → [`LocPart::Index`]).
    pub loc: Vec<LocPart>,
    /// The human-readable message.
    pub msg: String,
    /// The wire `type` field.
    #[serde(rename = "type")]
    pub kind: String,
    /// Every other field of the entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One part of a [`ValidationDetail::loc`]: a JSON string is a key, a number
/// is an index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LocPart {
    /// A object key.
    Key(String),
    /// An array index.
    Index(u64),
}

/// The 422 envelope: `{"detail": [...]}`.
#[derive(Deserialize)]
pub(crate) struct ValidationBody {
    pub(crate) detail: Vec<ValidationDetail>,
}

/// The top-level `code` of a 422 validation error body
/// (`HTTPValidationErrorCode`): a string or an integer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HttpValidationErrorCode {
    /// A string code.
    Str(String),
    /// An integer code.
    Int(i64),
}

/// A string enum with an `Unknown` fallback, serialised as its wire string.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $(#[doc = concat!("`", $wire, "`.")] $variant,)+
            /// Any other value, kept as is.
            Unknown(String),
        }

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

wire_enum! {
    /// An observability error code (`ObservabilityErrorCode`), carried in the
    /// nested `detail.error_code` of an observability error response body
    /// (`{"detail": {"message": …, "error_code": …}}`, raised on
    /// 400/404/408/409/422 from the `/v1/observability/*` routes; upstream
    /// `observabilityerrorcode.py` @ `b53a00c8`, 65 literals with an
    /// `UnrecognizedStr` fallback).
    ObservabilityErrorCode {
        UnknownError => "UNKNOWN_ERROR",
        ValidationError => "VALIDATION_ERROR",
        AuthForbidden => "AUTH_FORBIDDEN",
        AuthForbiddenNotWorkspaceAdmin => "AUTH_FORBIDDEN_NOT_WORKSPACE_ADMIN",
        AuthForbiddenWorkspaceNotFound => "AUTH_FORBIDDEN_WORKSPACE_NOT_FOUND",
        AuthForbiddenRoleNotFound => "AUTH_FORBIDDEN_ROLE_NOT_FOUND",
        AuthUnauthorized => "AUTH_UNAUTHORIZED",
        FeatureNotSupported => "FEATURE_NOT_SUPPORTED",
        FieldsBadRequest => "FIELDS_BAD_REQUEST",
        SearchBadRequest => "SEARCH_BAD_REQUEST",
        DatabaseError => "DATABASE_ERROR",
        DatabaseTimeout => "DATABASE_TIMEOUT",
        DatabaseUnavailable => "DATABASE_UNAVAILABLE",
        DatabaseQueryError => "DATABASE_QUERY_ERROR",
        SearchFilterToSqlConversionError => "SEARCH_FILTER_TO_SQL_CONVERSION_ERROR",
        JudgeConversationFormatError => "JUDGE_CONVERSATION_FORMAT_ERROR",
        JudgeMistralApiError => "JUDGE_MISTRAL_API_ERROR",
        JudgeMistralApiTimeout => "JUDGE_MISTRAL_API_TIMEOUT",
        JudgeNameAlreadyExists => "JUDGE_NAME_ALREADY_EXISTS",
        JudgeNotFound => "JUDGE_NOT_FOUND",
        JudgeDidNotChange => "JUDGE_DID_NOT_CHANGE",
        JudgeWritesFrozen => "JUDGE_WRITES_FROZEN",
        DatasetNotFound => "DATASET_NOT_FOUND",
        DatasetTaskNotFound => "DATASET_TASK_NOT_FOUND",
        DatasetRecordNotFound => "DATASET_RECORD_NOT_FOUND",
        DatasetRecordIdConflict => "DATASET_RECORD_ID_CONFLICT",
        DatasetRecordFormatError => "DATASET_RECORD_FORMAT_ERROR",
        AgentNotFound => "AGENT_NOT_FOUND",
        AgentMistralApiError => "AGENT_MISTRAL_API_ERROR",
        EvaluationNotFound => "EVALUATION_NOT_FOUND",
        EvaluationCurrentlyRunning => "EVALUATION_CURRENTLY_RUNNING",
        EvaluationRecordNotFound => "EVALUATION_RECORD_NOT_FOUND",
        EvaluationRunNotFound => "EVALUATION_RUN_NOT_FOUND",
        EvaluationRunTransitionIsInvalid => "EVALUATION_RUN_TRANSITION_IS_INVALID",
        EvaluationRunTransitionIsRunningAlready => "EVALUATION_RUN_TRANSITION_IS_RUNNING_ALREADY",
        EvaluationRunTransitionError => "EVALUATION_RUN_TRANSITION_ERROR",
        EvaluationRunOutputRecordConflict => "EVALUATION_RUN_OUTPUT_RECORD_CONFLICT",
        EvaluationRunInputRecordConflict => "EVALUATION_RUN_INPUT_RECORD_CONFLICT",
        TemplateError => "TEMPLATE_ERROR",
        TemplateSyntaxError => "TEMPLATE_SYNTAX_ERROR",
        ProjectNotFound => "PROJECT_NOT_FOUND",
        ProjectNameAlreadyExists => "PROJECT_NAME_ALREADY_EXISTS",
        PipelineConfigNotFound => "PIPELINE_CONFIG_NOT_FOUND",
        PipelineConfigAlreadyExists => "PIPELINE_CONFIG_ALREADY_EXISTS",
        DestinationNotFound => "DESTINATION_NOT_FOUND",
        DestinationAlreadyExists => "DESTINATION_ALREADY_EXISTS",
        WorkspaceNotFound => "WORKSPACE_NOT_FOUND",
        PipelineNotFound => "PIPELINE_NOT_FOUND",
        PipelineAlreadyExists => "PIPELINE_ALREADY_EXISTS",
        ScorerNotFound => "SCORER_NOT_FOUND",
        ScorerAlreadyExists => "SCORER_ALREADY_EXISTS",
        ScorerInUse => "SCORER_IN_USE",
        ScorerConfigKindMismatch => "SCORER_CONFIG_KIND_MISMATCH",
        ScorerTemplateNotFound => "SCORER_TEMPLATE_NOT_FOUND",
        EvaluationNameAlreadyExists => "EVALUATION_NAME_ALREADY_EXISTS",
        EvaluationRunNotInEvaluation => "EVALUATION_RUN_NOT_IN_EVALUATION",
        ComparisonWorkLimitExceeded => "COMPARISON_WORK_LIMIT_EXCEEDED",
        ComparisonRunsChanged => "COMPARISON_RUNS_CHANGED",
        OptimizationNotFound => "OPTIMIZATION_NOT_FOUND",
        OptimizationTrialKeyAlreadyExists => "OPTIMIZATION_TRIAL_KEY_ALREADY_EXISTS",
        OptimizationTrialObservationAlreadyExists => "OPTIMIZATION_TRIAL_OBSERVATION_ALREADY_EXISTS",
        TracesFilterQueryParseError => "TRACES_FILTER_QUERY_PARSE_ERROR",
        TraceNotFound => "TRACE_NOT_FOUND",
        SpanNotFound => "SPAN_NOT_FOUND",
        OcsfNotEnabled => "OCSF_NOT_ENABLED",
    }
}

/// The response headers as `(lowercased name, lossy value)` pairs, duplicates
/// kept in arrival order.
pub(crate) fn response_headers(resp: &reqwest::Response) -> Vec<(String, String)> {
    resp.headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_lowercase(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect()
}

/// Every header whose lowercased name starts with `x-ratelimit` or
/// `ratelimit`, in response order.
pub(crate) fn rate_limit_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str().to_lowercase();
            name.starts_with("x-ratelimit") || name.starts_with("ratelimit")
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_owned(), v.to_owned()))
        })
        .collect()
}

/// Header names a caller may not set (any case): the client owns them.
pub(crate) const RESERVED_HEADERS: [&str; 5] = [
    "authorization",
    "user-agent",
    "content-type",
    "content-length",
    "host",
];

/// Validates the caller headers into reqwest values; reserved names and
/// invalid header bytes are `InvalidConfig { field: "headers" }`.
pub(crate) fn validate_headers(
    headers: &[(String, String)],
) -> Result<Vec<(HeaderName, HeaderValue)>, Error> {
    let mut out = Vec::with_capacity(headers.len());
    for (name, value) in headers {
        if RESERVED_HEADERS.contains(&name.to_lowercase().as_str()) {
            return Err(Error::InvalidConfig { field: "headers" });
        }
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| Error::InvalidConfig { field: "headers" })?;
        let value =
            HeaderValue::from_str(value).map_err(|_| Error::InvalidConfig { field: "headers" })?;
        out.push((name, value));
    }
    Ok(out)
}

/// Whether `mime` is a parseable `type/subtype` essence.
pub(crate) fn valid_mime(mime: &str) -> bool {
    let token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    };
    let essence = mime.split(';').next().unwrap_or(mime).trim();
    let mut parts = essence.split('/');
    let (Some(typ), Some(sub)) = (parts.next(), parts.next()) else {
        return false;
    };
    parts.next().is_none() && token(typ) && token(sub)
}

/// Encodes a multipart/form-data body with the given `boundary`, returning
/// the body bytes and the `content-type` header value. The boundary is drawn
/// once per call, so every attempt of a retried request resends identical
/// bytes.
pub(crate) fn multipart_body(
    spec: &MultipartSpec,
    boundary: &str,
) -> Result<(Bytes, String), Error> {
    if let Some(mime) = &spec.mime
        && !valid_mime(mime)
    {
        return Err(Error::InvalidConfig { field: "mime" });
    }
    let mut body = Vec::new();
    for (name, value) in &spec.fields {
        body.extend_from_slice(
            format!("--{boundary}\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    let mut head = format!(
        "--{boundary}\r\ncontent-disposition: form-data; name=\"{}\"; filename=\"{}\"\r\n",
        spec.file_field, spec.file_name
    );
    if let Some(mime) = &spec.mime {
        let _ = write!(head, "content-type: {mime}\r\n");
    }
    head.push_str("\r\n");
    body.extend_from_slice(head.as_bytes());
    body.extend_from_slice(&spec.bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let content_type = format!("multipart/form-data; boundary={boundary}");
    Ok((Bytes::from(body), content_type))
}

/// Draws a random multipart boundary (64 hex chars, like reqwest's).
pub(crate) fn gen_boundary() -> String {
    let a = fastrand::u64(..);
    let b = fastrand::u64(..);
    let c = fastrand::u64(..);
    let d = fastrand::u64(..);
    format!("{a:016x}-{b:016x}-{c:016x}-{d:016x}")
}

/// A source of body chunks, so the capped readers stay testable without a
/// live response.
pub(crate) trait Chunks {
    /// The chunk error type.
    type Err;
    /// The next chunk, `None` at end of body.
    fn next(&mut self) -> impl Future<Output = Result<Option<Bytes>, Self::Err>> + Send;
}

/// A [`reqwest::Response`] as a chunk source.
pub(crate) struct RespChunks<'a>(pub &'a mut reqwest::Response);

impl Chunks for RespChunks<'_> {
    type Err = reqwest::Error;

    fn next(&mut self) -> impl Future<Output = Result<Option<Bytes>, reqwest::Error>> + Send {
        self.0.chunk()
    }
}

/// How a capped body read ended.
pub(crate) enum BodyRead {
    /// The whole body, at most `limit` bytes.
    Body(Bytes),
    /// The body exceeded `limit`; reading stopped without buffering past it.
    TooLarge,
}

/// Reads a 2xx body with a cap: stops as soon as the body is known to exceed
/// `limit`, never buffering more than `limit` bytes.
pub(crate) async fn read_capped<C: Chunks>(
    limit: usize,
    source: &mut C,
) -> Result<BodyRead, C::Err> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = source.next().await? {
        if buf.len() + chunk.len() > limit {
            return Ok(BodyRead::TooLarge);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(BodyRead::Body(Bytes::from(buf)))
}

/// Reads an error body up to `cap` bytes, stopping there; the caller keeps at
/// most the first `cap` bytes.
pub(crate) async fn read_up_to<C: Chunks>(cap: usize, source: &mut C) -> Result<Bytes, C::Err> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = source.next().await? {
        let room = cap.saturating_sub(buf.len());
        if chunk.len() > room {
            buf.extend_from_slice(&chunk[..room]);
            break;
        }
        buf.extend_from_slice(&chunk);
        if buf.len() == cap {
            break;
        }
    }
    Ok(Bytes::from(buf))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests pin the capped readers deterministically"
)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::convert::Infallible;

    /// A fake chunk source over a queue, counting pulls.
    struct FakeChunks {
        queue: VecDeque<Result<Bytes, Infallible>>,
        pulls: usize,
    }

    impl Chunks for FakeChunks {
        type Err = Infallible;

        fn next(&mut self) -> impl Future<Output = Result<Option<Bytes>, Infallible>> + Send {
            self.pulls += 1;
            let item = self.queue.pop_front();
            async move { item.transpose() }
        }
    }

    fn fake(parts: Vec<&[u8]>) -> FakeChunks {
        FakeChunks {
            queue: parts
                .into_iter()
                .map(|p| Ok(Bytes::from(p.to_vec())))
                .collect(),
            pulls: 0,
        }
    }

    #[tokio::test]
    async fn capped_read_returns_the_body_when_it_fits_exactly() {
        let mut source = fake(vec![b"ab", b"cd", b"e"]);
        let read = read_capped(5, &mut source).await.unwrap();
        assert!(matches!(read, BodyRead::Body(b) if &b[..] == b"abcde"));
        assert_eq!(source.pulls, 4, "one pull per chunk plus the end-of-body");
    }

    #[tokio::test]
    async fn capped_read_refuses_a_body_over_the_limit_without_buffering_past_it() {
        // A single huge chunk: the read must stop at the first chunk, having
        // pulled exactly one.
        let mut source = fake(vec![&[b'x'; 1000]]);
        let read = read_capped(4, &mut source).await.unwrap();
        assert!(matches!(read, BodyRead::TooLarge));
        assert_eq!(source.pulls, 1, "reading stopped at the limit");
        // One byte over, split across chunks.
        let mut source = fake(vec![b"abcd", b"e"]);
        let read = read_capped(4, &mut source).await.unwrap();
        assert!(matches!(read, BodyRead::TooLarge));
        // Exactly at the limit is fine.
        let mut source = fake(vec![b"abcd"]);
        let read = read_capped(4, &mut source).await.unwrap();
        assert!(matches!(read, BodyRead::Body(b) if &b[..] == b"abcd"));
    }

    struct FailingChunks;

    impl Chunks for FailingChunks {
        type Err = String;

        async fn next(&mut self) -> Result<Option<Bytes>, String> {
            Err("boom".to_owned())
        }
    }

    #[tokio::test]
    async fn capped_read_propagates_chunk_errors() {
        let mut source = FailingChunks;
        let read = read_capped(10, &mut source).await;
        assert!(matches!(read, Err(ref e) if e == "boom"));
    }

    #[tokio::test]
    async fn read_up_to_stops_at_the_cap_and_keeps_the_first_cap_bytes() {
        let mut source = fake(vec![&[b'a'; 10], &[b'b'; 10]]);
        let bytes = read_up_to(12, &mut source).await.unwrap();
        assert_eq!(&bytes[..], b"aaaaaaaaaabb");
        assert_eq!(source.pulls, 2, "stopped reading at the cap");
    }

    #[test]
    fn mime_essence_must_be_type_slash_subtype_tokens() {
        assert!(valid_mime("application/octet-stream"));
        assert!(valid_mime("text/plain; charset=utf-8"));
        assert!(!valid_mime("not a mime"));
        assert!(!valid_mime("noslash"));
        assert!(!valid_mime("a/b/c"));
        assert!(!valid_mime("/sub"));
    }
}
