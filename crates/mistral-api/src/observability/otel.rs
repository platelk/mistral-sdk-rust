//! OpenTelemetry tracing for the client, behind the `otel` feature.
//!
//! Matches `client-python`'s `_hooks/tracing.py` + `extra/observability/otel.py`:
//! one span per request, named `"{METHOD} {path}"`, carrying the GenAI/HTTP
//! semantic attributes, with every attribute passed through the configured
//! [`RedactionPolicy`](super::redaction::RedactionPolicy) before it is set,
//! so PII and secrets never leave the process. The span ends when the
//! response status is known (or the request fails), via [`SpanGuard`]'s
//! `Drop`.

use std::sync::Arc;

use opentelemetry::global::{BoxedSpan, BoxedTracer};
use opentelemetry::trace::{Span as _, Tracer as _, TracerProvider as _};
use opentelemetry::{KeyValue, trace::Status};

use super::redaction::{RedactionPolicy, default_redaction_policy};

/// The tracer name the SDK's spans are created under.
pub const TRACER_NAME: &str = "mistral-sdk-rust";

/// A configured tracer plus the redaction policy applied to span
/// attributes. Build with [`Tracing::new`] (an SDK provider) or
/// [`Tracing::global`] (the process-global provider), then install on the
/// client with `ClientBuilder::tracing`.
pub struct Tracing {
    tracer: BoxedTracer,
    redaction: Arc<dyn RedactionPolicy>,
}

impl std::fmt::Debug for Tracing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tracing")
            .field("tracer", &TRACER_NAME)
            .field("redaction", &true)
            .finish_non_exhaustive()
    }
}

impl Tracing {
    /// Traces into the given SDK tracer provider.
    #[must_use]
    pub fn new(provider: &opentelemetry_sdk::trace::SdkTracerProvider) -> Self {
        Self {
            tracer: BoxedTracer::new(Box::new(provider.tracer(TRACER_NAME))),
            redaction: default_redaction_policy(),
        }
    }

    /// Traces into the process-global provider
    /// (`opentelemetry::global::set_tracer_provider`).
    #[must_use]
    pub fn global() -> Self {
        Self {
            tracer: opentelemetry::global::tracer(TRACER_NAME),
            redaction: default_redaction_policy(),
        }
    }

    /// Replaces the redaction policy applied to span attributes (default:
    /// [`default_redaction_policy`]).
    #[must_use]
    pub fn with_redaction(mut self, policy: Arc<dyn RedactionPolicy>) -> Self {
        self.redaction = policy;
        self
    }

    /// Starts one request span with this tracer's redaction policy.
    #[must_use]
    pub fn start_span(&self, method: &str, path: &str) -> SpanGuard {
        self.start_span_with(method, path, &self.redaction)
    }

    /// Starts one request span with the given redaction policy applied to
    /// the span name and every attribute.
    pub(crate) fn start_span_with(
        &self,
        method: &str,
        path: &str,
        redaction: &Arc<dyn RedactionPolicy>,
    ) -> SpanGuard {
        let name = format!("{method} {path}");
        let name = redaction.redact_span_name(&name);
        let mut span = self.tracer.start(name);
        set_redacted(&mut span, redaction, "agent.trace.public", "");
        set_redacted(&mut span, redaction, "http.request.method", method);
        set_redacted(&mut span, redaction, "gen_ai.operation.name", path);
        set_redacted(&mut span, redaction, "gen_ai.provider.name", "mistral");
        SpanGuard {
            span,
            redaction: redaction.clone(),
        }
    }
}

/// One in-flight request span; ends the span on drop.
pub struct SpanGuard {
    span: BoxedSpan,
    redaction: Arc<dyn RedactionPolicy>,
}

impl SpanGuard {
    /// Records the HTTP response status code.
    pub fn set_status_code(&mut self, code: u16) {
        if let Some(redacted) = self
            .redaction
            .redact_attribute("http.response.status_code", &code.to_string())
        {
            self.span
                .set_attribute(KeyValue::new("http.response.status_code", redacted));
        }
    }

    /// Records a failure as an error status with a redacted description.
    pub fn record_error(&mut self, description: &str) {
        let description = self.redaction.redact_status_description(Some(description));
        self.span.set_status(Status::error(
            description.unwrap_or_else(|| "request failed".to_owned()),
        ));
    }
}

impl Drop for SpanGuard {
    fn drop(&mut self) {
        self.span.end();
    }
}

/// Sets one attribute after redaction; dropped attributes are not set.
fn set_redacted(
    span: &mut BoxedSpan,
    redaction: &Arc<dyn RedactionPolicy>,
    key: &str,
    value: &str,
) {
    if let Some(redacted) = redaction.redact_attribute(key, value) {
        span.set_attribute(KeyValue::new(key.to_owned(), redacted));
    }
}
