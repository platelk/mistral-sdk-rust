//! Client-side observability: W3C `traceparent` propagation (see
//! [`crate::traceparent`]), configurable redaction of telemetry attributes
//! ([`redaction`]), `OTEL` `GenAI` payload formatting ([`formatting`]), and —
//! behind the `otel` feature — OpenTelemetry spans for every request
//! ([`otel`]).
//!
//! Matches `client-python`'s `_hooks/tracing.py`, `_hooks/traceparent.py`
//! and `extra/observability/`.

pub mod formatting;
pub mod redaction;

#[cfg(feature = "otel")]
pub mod otel;

pub use formatting::{
    content_to_parts, format_input_message, format_output_message, format_tool_definition,
    tool_calls_to_parts,
};
pub use redaction::{
    CallbackRedactionPolicy, DEFAULT_REDACTED_VALUE, RedactionPolicy, RegexRedactionPolicy,
    default_redaction_policy,
};
