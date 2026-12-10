//! Contract tests for the W2-5 OpenTelemetry tracing (feature `otel`):
//! one span per request against a stub server, named `"{METHOD} {path}"`,
//! with the response status recorded and every attribute passed through the
//! configured redaction policy.
//!
//! Deterministic: in-memory exporter, zero backoff base, loopback stub.

#![cfg(feature = "otel")]
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use mistral_api::observability::otel::Tracing;
use mistral_api::{
    ApiKey, CallbackRedactionPolicy, Client, RawRequest, RedactionPolicy, RequestOptions,
    RetryPolicy, StreamOptions,
};
use mistral_test_support::{Reply, StubServer};
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};
use serde_json::json;

fn provider() -> (SdkTracerProvider, InMemorySpanExporter) {
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    (provider, exporter)
}

fn client(base: &str, tracing: Tracing, redaction: Arc<dyn RedactionPolicy>) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .tracing(tracing)
        .redaction(redaction)
        .build()
        .unwrap()
}

#[tokio::test]
async fn send_creates_one_span_with_status_and_redacted_attributes() {
    let (provider, exporter) = provider();
    let stub = StubServer::start(vec![Reply::json(200, json!({"models": []}))]).await;
    // A policy that masks the operation name, to prove redaction is applied.
    let redaction: Arc<dyn RedactionPolicy> =
        Arc::new(CallbackRedactionPolicy::new(|key, value| {
            if key == "gen_ai.operation.name" {
                Some("[MASKED]".to_owned())
            } else {
                Some(value.to_owned())
            }
        }));
    let tracing = Tracing::new(&provider);
    let client = client(&stub.base_url(), tracing, redaction);
    client
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap();
    drop(client);
    // The simple processor exports on span end; read before shutdown,
    // which resets the in-memory exporter.
    let spans = exporter.get_finished_spans().unwrap();
    provider.shutdown().unwrap();
    assert_eq!(spans.len(), 1);
    let span = &spans[0];
    assert_eq!(span.name.as_ref(), "GET /v1/models");
    let attrs: BTreeMap<&str, String> = span
        .attributes
        .iter()
        .map(|kv| (kv.key.as_str(), kv.value.to_string()))
        .collect();
    assert_eq!(
        attrs.get("http.request.method").map(String::as_str),
        Some("GET")
    );
    assert_eq!(
        attrs.get("http.response.status_code").map(String::as_str),
        Some("200")
    );
    assert_eq!(
        attrs.get("gen_ai.provider.name").map(String::as_str),
        Some("mistral")
    );
    // The redaction policy masked the operation name.
    assert_eq!(
        attrs.get("gen_ai.operation.name").map(String::as_str),
        Some("[MASKED]")
    );
    // The default-sensitive url attributes are not set at all.
    assert!(!attrs.contains_key("url.full"));
}

#[tokio::test]
async fn error_response_records_error_status() {
    let (provider, exporter) = provider();
    let stub = StubServer::start(vec![Reply::json(404, json!({"message": "nope"}))]).await;
    let tracing = Tracing::new(&provider);
    let client = client(
        &stub.base_url(),
        tracing,
        mistral_api::default_redaction_policy(),
    );
    let err = client
        .send(RawRequest::get("/v1/nope"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("404"));
    drop(client);
    // The simple processor exports on span end; read before shutdown,
    // which resets the in-memory exporter.
    let spans = exporter.get_finished_spans().unwrap();
    provider.shutdown().unwrap();
    assert_eq!(spans.len(), 1);
    match &spans[0].status {
        opentelemetry::trace::Status::Error { description } => {
            assert!(description.contains("404"), "description: {description}");
        }
        other => panic!("expected error status, got {other:?}"),
    }
}

#[tokio::test]
async fn stream_creates_one_span_ending_at_the_status_line() {
    let (provider, exporter) = provider();
    let stub = StubServer::start(vec![Reply::chunks(
        200,
        vec![b"data: {}\n\n".to_vec(), b"data: {}\n\n".to_vec()],
    )])
    .await;
    let tracing = Tracing::new(&provider);
    let client = client(
        &stub.base_url(),
        tracing,
        mistral_api::default_redaction_policy(),
    );
    let mut stream = client
        .stream(RawRequest::get("/v1/models"), &StreamOptions::default())
        .await
        .unwrap();
    use futures_util::StreamExt as _;
    while let Some(chunk) = stream.next().await {
        drop(chunk);
    }
    drop(stream);
    drop(client);
    // The simple processor exports on span end; read before shutdown,
    // which resets the in-memory exporter.
    let spans = exporter.get_finished_spans().unwrap();
    provider.shutdown().unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name.as_ref(), "GET /v1/models");
    let attrs: BTreeMap<&str, String> = spans[0]
        .attributes
        .iter()
        .map(|kv| (kv.key.as_str(), kv.value.to_string()))
        .collect();
    assert_eq!(
        attrs.get("http.response.status_code").map(String::as_str),
        Some("200")
    );
}
