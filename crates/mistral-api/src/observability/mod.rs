//! Client-side observability: W3C `traceparent` propagation (see
//! [`crate::traceparent`]), configurable redaction of telemetry attributes
//! ([`redaction`]), `OTEL` `GenAI` payload formatting ([`formatting`]),
//! opt-in telemetry configuration ([`telemetry`]), and — behind the `otel`
//! feature — OpenTelemetry spans for every request ([`otel`]).
//!
//! Matches `client-python`'s `_hooks/tracing.py`, `_hooks/traceparent.py`
//! and `extra/observability/`.

pub mod formatting;
pub mod redaction;
pub mod telemetry;

#[cfg(feature = "otel")]
pub mod otel;

pub use formatting::{
    content_to_parts, format_input_message, format_output_message, format_tool_definition,
    tool_calls_to_parts,
};
pub use redaction::{
    AttributeRedactionPolicy, CREDIT_CARD_PATTERN, CallbackRedactionPolicy,
    DEFAULT_PII_SECRET_PATTERNS, DEFAULT_REDACTED_VALUE, EMAIL_PATTERN, IPV4_PATTERN,
    REDACTION_METADATA_SUFFIXES, RedactionPattern, RedactionPolicy, RegexRedactionPolicy,
    default_pii_secret_patterns, default_redaction_policy, is_redaction_metadata, redact_text,
    redact_text_counting, redact_value, redact_value_counting, redaction_metadata,
};
pub use telemetry::{
    DEFAULT_TELEMETRY_SERVER, MISTRAL_OTLP_TRACES_ENDPOINT_ENV, MISTRAL_SDK_TELEMETRY_ENV,
    MISTRAL_TELEMETRY_PATH, OTEL_SERVICE_NAME, TelemetryConfigurationError, TelemetryMode,
    TelemetrySetting, as_bearer_token, resolve_provider_mode, resolve_telemetry_endpoint,
    resolve_telemetry_env, resolve_telemetry_mode,
};
