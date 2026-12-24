//! The error type of every call: a `thiserror` enum, no catch-all `String`
//! variant. Display strings are lowercase, carry no trailing period and never
//! contain the API key.

use std::time::Duration;

use serde::Deserialize;

use crate::common::{HttpValidationErrorCode, ObservabilityErrorCode, ValidationDetail};
use crate::connectors::ConnectorErrorCode;

/// Why a call to the Mistral API failed.
#[non_exhaustive]
#[derive(thiserror::Error, Debug)]
pub enum Error {
    /// `MISTRAL_API_KEY` was missing, empty or whitespace-only at
    /// configuration time.
    #[error("MISTRAL_API_KEY is not set")]
    MissingApiKey,

    /// Service-account authentication failed: the token file could not be
    /// read or was empty, or the `OAuth2` token endpoint answered an error
    /// or an undecodable body.
    #[error("authentication failed: {message}")]
    Auth {
        /// What failed; never contains the token or the client secret.
        message: String,
    },

    /// A field of the client configuration or of a request failed validation;
    /// `field` names the offending field.
    #[error("invalid config field: {field}")]
    InvalidConfig {
        /// The name of the offending field.
        field: &'static str,
    },

    /// The HTTP transport failed (connect error, DNS, a connection dropped
    /// mid-response, …) after all retries.
    #[error("transport error: {source}")]
    Transport {
        /// The underlying reqwest error.
        #[source]
        source: reqwest::Error,
    },

    /// Every attempt timed out after the configured `timeout`.
    #[error("request timed out after all retries")]
    Timeout,

    /// The API answered 429 until the retries ran out.
    #[error("rate limited after {attempts} requests")]
    RateLimited {
        /// How many HTTP requests were sent (`max_retries + 1`).
        attempts: u32,
        /// The wait the last 429's `Retry-After` header asked for, uncapped:
        /// delta-seconds taken as given, an HTTP-date taken as date minus now
        /// (a date in the past gives `Duration::ZERO`). `None` when the last
        /// 429 carried no parsable `Retry-After`.
        retry_after: Option<Duration>,
    },

    /// The API answered a non-2xx status that is not retryable (or a
    /// retryable one once the retries ran out).
    #[error("api answered http {status}: {body}")]
    Api {
        /// The HTTP status code.
        status: u16,
        /// The response body: lossy UTF-8, truncated to at most 512 bytes at
        /// the last char boundary.
        body: String,
    },

    /// The API answered 422 with a parseable `{"detail": [...]}` body.
    #[error("validation failed: {body}")]
    Validation {
        /// The parsed `detail` entries.
        detail: Vec<ValidationDetail>,
        /// The response body: lossy UTF-8, truncated to at most 512 bytes.
        body: String,
    },

    /// The response body was not the expected JSON.
    #[error("could not decode the response: {source}")]
    Decode {
        /// The underlying `serde_json` error.
        #[source]
        source: serde_json::Error,
    },

    /// A 2xx response body exceeded the configured `max_body_bytes` cap; the
    /// cap is enforced while reading, so the body was never buffered past it.
    #[error("response body exceeds the {limit} byte limit")]
    BodyTooLarge {
        /// The configured cap in bytes.
        limit: usize,
    },

    /// An unsafe (non-idempotent) request met a timeout, a 5xx or a transport
    /// failure after the request may have been sent: the outcome is unknown.
    #[error("the request may have been applied: {source}")]
    Ambiguous {
        /// The underlying failure.
        #[source]
        source: Box<Error>,
    },

    /// The API answered 2xx with an empty body where content was required.
    #[error("the api returned an empty response")]
    EmptyResponse,

    /// A response held a different number of entries than expected.
    #[error("count mismatch: expected {expected}, got {got}")]
    CountMismatch {
        /// The expected number of entries.
        expected: usize,
        /// The number of entries in the response.
        got: usize,
    },

    /// A response entry carried an out-of-range or duplicate index.
    #[error("bad index: {index}")]
    BadIndex {
        /// The offending (or smallest missing) index.
        index: usize,
    },

    /// A stream item was malformed (an SSE frame over the limit, broken
    /// framing).
    #[error("stream error: {reason}")]
    Stream {
        /// What was wrong with the frame.
        reason: String,
    },

    /// A realtime WebSocket call failed: the handshake, the transport, or
    /// the server closed the connection at an unexpected point.
    #[error("websocket error: {reason}")]
    WebSocket {
        /// What went wrong.
        reason: String,
    },
}

impl Error {
    /// Whether this error is transient: the same call may succeed later,
    /// unchanged — a rate limit, a timeout, a transport failure, or a server
    /// error (5xx). Every other variant and status is permanent: a config or
    /// client error, a malformed response — retrying the same call would fail
    /// the same way. An [`Error::Ambiguous`] is never transient: the outcome
    /// may already have been applied.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::RateLimited { .. } | Self::Timeout | Self::Transport { .. } => true,
            Self::Api { status, .. } => *status >= 500,
            _ => false,
        }
    }

    /// The top-level `code` of a 422 validation error body
    /// ([`HttpValidationErrorCode`]), when this is an [`Error::Validation`]
    /// and the body — possibly truncated at 512 bytes — still parses as a
    /// JSON object with a string or integer `code`. `None` for every other
    /// error and for a body without a parseable `code`.
    #[must_use]
    pub fn validation_code(&self) -> Option<HttpValidationErrorCode> {
        let Self::Validation { body, .. } = self else {
            return None;
        };
        #[derive(Deserialize)]
        struct CodeBody {
            code: Option<HttpValidationErrorCode>,
        }
        serde_json::from_str::<CodeBody>(body).ok()?.code
    }

    /// The top-level `code` of a connector error body
    /// ([`ConnectorErrorCode`]), when this is an [`Error::Api`] and the body
    /// — possibly truncated at 512 bytes — still parses as a JSON object
    /// with a string `code`. `None` for every other error and for a body
    /// without a parseable `code`.
    #[must_use]
    pub fn connector_code(&self) -> Option<ConnectorErrorCode> {
        let Self::Api { body, .. } = self else {
            return None;
        };
        #[derive(Deserialize)]
        struct CodeBody {
            code: Option<ConnectorErrorCode>,
        }
        serde_json::from_str::<CodeBody>(body).ok()?.code
    }

    /// The nested `detail.error_code` of an observability error body
    /// ([`ObservabilityErrorCode`]), when this is an [`Error::Api`] and the
    /// body — possibly truncated at 512 bytes — still parses as a JSON
    /// object whose `detail` is an object with a string-or-null
    /// `error_code` (upstream `ObservabilityErrorData.detail.error_code`,
    /// raised on 400/404/408/409/422 from the `/v1/observability/*` routes;
    /// a 422 with this object-shaped `detail` fails the [`Error::Validation`]
    /// parse and lands here). `None` for every other error and for a body
    /// without a parseable `detail.error_code`.
    #[must_use]
    pub fn observability_code(&self) -> Option<ObservabilityErrorCode> {
        let Self::Api { body, .. } = self else {
            return None;
        };
        #[derive(Deserialize)]
        struct DetailBody {
            detail: Option<Detail>,
        }
        #[derive(Deserialize)]
        struct Detail {
            error_code: Option<ObservabilityErrorCode>,
        }
        serde_json::from_str::<DetailBody>(body)
            .ok()?
            .detail?
            .error_code
    }

    /// The nested `detail.message` of an observability error body (upstream
    /// `ObservabilityErrorData.detail.message`), on the same terms as
    /// [`Error::observability_code`]: a string decodes to `Some`, an absent,
    /// `null` or non-string `detail.message` — or a non-object `detail` —
    /// to `None`.
    #[must_use]
    pub fn observability_message(&self) -> Option<String> {
        let Self::Api { body, .. } = self else {
            return None;
        };
        let value: serde_json::Value = serde_json::from_str(body).ok()?;
        value
            .get("detail")?
            .get("message")?
            .as_str()
            .map(str::to_owned)
    }

    /// The top-level `message` of a 422 validation error body (upstream
    /// `HTTPValidationErrorData.message`), when this is an
    /// [`Error::Validation`] and the body — possibly truncated at 512
    /// bytes — still parses as a JSON object with a string `message`.
    /// Upstream defaults an absent `message` to `""`; it decodes to `None`
    /// here. `None` for every other error and for a body without a
    /// parseable string `message`.
    #[must_use]
    pub fn validation_message(&self) -> Option<String> {
        self.validation_body_str("message")
    }

    /// The top-level `object` of a 422 validation error body (upstream
    /// `HTTPValidationErrorData.object`), on the same terms as
    /// [`Error::validation_message`].
    #[must_use]
    pub fn validation_object(&self) -> Option<String> {
        self.validation_body_str("object")
    }

    /// The top-level `param` of a 422 validation error body (upstream
    /// `HTTPValidationErrorData.param`, `OptionalNullable`): a string
    /// decodes to `Some`, an absent or explicit `null` `param` to `None`,
    /// on the same terms as [`Error::validation_message`].
    #[must_use]
    pub fn validation_param(&self) -> Option<String> {
        self.validation_body_str("param")
    }

    /// The top-level `type` of a 422 validation error body (upstream
    /// `HTTPValidationErrorData.type`), on the same terms as
    /// [`Error::validation_message`].
    #[must_use]
    pub fn validation_type(&self) -> Option<String> {
        self.validation_body_str("type")
    }

    /// The string of one top-level field of a 422 validation error body;
    /// `None` when this is not an [`Error::Validation`], the body does not
    /// parse as a JSON object, or the field is absent, `null` or not a
    /// string.
    fn validation_body_str(&self, field: &str) -> Option<String> {
        let Self::Validation { body, .. } = self else {
            return None;
        };
        let value: serde_json::Value = serde_json::from_str(body).ok()?;
        value.get(field)?.as_str().map(str::to_owned)
    }
}

/// Truncates `bytes` to lossy UTF-8 of at most 512 bytes, cut at the last
/// char boundary so the result is always valid UTF-8.
pub(crate) fn lossy_body(bytes: &[u8]) -> String {
    const MAX: usize = 512;
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= MAX {
        return text.into_owned();
    }
    let mut end = MAX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
