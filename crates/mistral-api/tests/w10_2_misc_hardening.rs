//! W10-2 misc hardening — lenient-decoding edge-case pins for the error-body
//! accessors (dispatch: director-core plan note seq 92700, Kevin overnight
//! mandate seq 92749; plan unit `w10-2-misc-hardening`).
//!
//! Complements `w10_1.rs`, `w10_2_misc.rs` and `w10_2_slice3_hardening.rs`:
//! pins the wrong-typed, `null`, extra-key and non-object-body edge cases of
//! `Error::validation_code()`, `Error::validation_message()`,
//! `Error::validation_object()`, `Error::validation_param()`,
//! `Error::validation_type()` and `Error::connector_code()` — the accessor
//! surface PR #89 left unpinned (`Error::observability_code()` /
//! `Error::observability_message()` are pinned in `w10_2_slice3_hardening.rs`;
//! the `ConnectorErrorCode` literal table in `w10_2_misc.rs`).
//!
//! Deterministic: pure accessor pins on directly-constructed `Error` values
//! plus one loopback-stub wire-chain test — no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::connectors::ConnectorErrorCode;
use mistral_api::{ApiKey, Client, Error, HttpValidationErrorCode, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

/// The `Error::Validation` a 422 `{"detail": [...]}` body surfaces as, with
/// `body` as the raw (possibly truncated at 512 bytes) response text.
fn validation_err(body: &str) -> Error {
    Error::Validation {
        detail: Vec::new(),
        body: body.to_owned(),
    }
}

/// The `Error::Api` a non-retryable status surfaces as, with `body` as the
/// raw (possibly truncated at 512 bytes) response text.
fn api_err(status: u16, body: &str) -> Error {
    Error::Api {
        status,
        body: body.to_owned(),
    }
}

fn test_client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

/// `Error::validation_code()` edge cases (upstream `HTTPValidationErrorCode`,
/// a string-or-integer union): a wrong-typed `code` matches neither untagged
/// variant, so the whole body parse fails and the accessor reports `None`;
/// an explicit `null` decodes to `None` through the `Option` field; extra
/// top-level keys are ignored (lenient decoding) and the code still decodes;
/// a body that is not a JSON object — or does not parse at all, e.g.
/// truncated at the 512-byte cap mid-token — yields `None`.
#[test]
fn validation_code_edge_cases() {
    for body in [
        r#"{"detail": [], "code": true}"#,
        r#"{"detail": [], "code": {"nested": 1}}"#,
        r#"{"detail": [], "code": ["rate_limited"]}"#,
    ] {
        assert_eq!(validation_err(body).validation_code(), None, "body: {body}");
    }

    assert_eq!(
        validation_err(r#"{"detail": [], "code": null}"#).validation_code(),
        None
    );

    assert_eq!(
        validation_err(r#"{"detail": [], "code": "rate_limited", "message": "m", "extra": 1}"#)
            .validation_code(),
        Some(HttpValidationErrorCode::Str("rate_limited".to_owned()))
    );
    assert_eq!(
        validation_err(r#"{"detail": [], "code": 42, "request_id": "r-1"}"#).validation_code(),
        Some(HttpValidationErrorCode::Int(42))
    );

    for body in ["[1, 2]", "\"just a string\"", "42", "null", "not json"] {
        assert_eq!(validation_err(body).validation_code(), None, "body: {body}");
    }
}

/// `Error::validation_message()` / `validation_object()` /
/// `validation_param()` / `validation_type()` edge cases (upstream
/// `HTTPValidationErrorData`): each accessor parses the body independently,
/// so a wrong-typed field fails only its own accessor while the correctly
/// typed siblings still decode; an explicit `null` field decodes to `None`
/// like an absent one; extra top-level keys are ignored (lenient decoding);
/// a body that is not a JSON object — or does not parse at all, e.g.
/// truncated at the 512-byte cap mid-string — yields `None` for all four.
#[test]
fn validation_string_fields_edge_cases() {
    let err = validation_err(
        r#"{"detail": [], "message": 42, "object": true, "param": {"n": 1}, "type": ["t"]}"#,
    );
    assert_eq!(err.validation_message(), None);
    assert_eq!(err.validation_object(), None);
    assert_eq!(err.validation_param(), None);
    assert_eq!(err.validation_type(), None);

    let err = validation_err(
        r#"{"detail": [], "message": 42, "object": "error", "param": "model", "type": "invalid_request_error"}"#,
    );
    assert_eq!(err.validation_message(), None);
    assert_eq!(err.validation_object().as_deref(), Some("error"));
    assert_eq!(err.validation_param().as_deref(), Some("model"));
    assert_eq!(
        err.validation_type().as_deref(),
        Some("invalid_request_error")
    );

    let err = validation_err(
        r#"{"detail": [], "message": null, "object": null, "param": null, "type": null}"#,
    );
    assert_eq!(err.validation_message(), None);
    assert_eq!(err.validation_object(), None);
    assert_eq!(err.validation_param(), None);
    assert_eq!(err.validation_type(), None);

    let err = validation_err(
        r#"{"detail": [], "message": "m", "object": "o", "param": "p", "type": "t", "extra": 1, "nested": {"a": [1, 2]}}"#,
    );
    assert_eq!(err.validation_message().as_deref(), Some("m"));
    assert_eq!(err.validation_object().as_deref(), Some("o"));
    assert_eq!(err.validation_param().as_deref(), Some("p"));
    assert_eq!(err.validation_type().as_deref(), Some("t"));

    for body in [
        "[1, 2]",
        "\"just a string\"",
        "42",
        "null",
        r#"{"detail": [], "message": "cut"#,
    ] {
        let err = validation_err(body);
        assert_eq!(err.validation_message(), None, "body: {body}");
        assert_eq!(err.validation_object(), None, "body: {body}");
        assert_eq!(err.validation_param(), None, "body: {body}");
        assert_eq!(err.validation_type(), None, "body: {body}");
    }
}

/// `Error::connector_code()` edge cases (upstream `ConnectorErrorResponse`,
/// a string `code`): a wrong-typed `code` is not a string, so the typed parse
/// fails and the accessor reports `None`; an explicit `null` decodes to
/// `None` through the `Option` field; extra top-level keys are ignored
/// (lenient decoding) — a known code still decodes to its variant and an
/// unrecognized future code still falls back to `Unknown`; a body that is
/// not a JSON object — or does not parse at all — yields `None`; and the
/// accessor is `Error::Api`-scoped, so an `Error::Validation` carrying the
/// same body never yields a connector code.
#[test]
fn connector_code_edge_cases() {
    for body in [
        r#"{"detail": "x", "code": 123}"#,
        r#"{"detail": "x", "code": true}"#,
        r#"{"detail": "x", "code": {"nested": 1}}"#,
        r#"{"detail": "x", "code": ["credentials_rejected"]}"#,
    ] {
        assert_eq!(api_err(400, body).connector_code(), None, "body: {body}");
    }

    assert_eq!(
        api_err(400, r#"{"detail": "x", "code": null}"#).connector_code(),
        None
    );

    assert_eq!(
        api_err(
            400,
            r#"{"detail": "credentials rejected", "code": "credentials_rejected", "request_id": "r-1", "extra": 1}"#,
        )
        .connector_code(),
        Some(ConnectorErrorCode::CredentialsRejected)
    );
    assert_eq!(
        api_err(
            400,
            r#"{"detail": "future", "code": "some_future_code", "x": true}"#
        )
        .connector_code(),
        Some(ConnectorErrorCode::Unknown("some_future_code".to_owned()))
    );

    for body in ["[1, 2]", "\"just a string\"", "42", "null", "not json"] {
        assert_eq!(api_err(400, body).connector_code(), None, "body: {body}");
    }

    assert_eq!(
        validation_err(r#"{"detail": [], "code": "credentials_rejected"}"#).connector_code(),
        None
    );
}

/// Wire chain: a 422 whose `detail` is an array lands in `Error::Validation`
/// even when the top-level fields are wrong-typed or extra (the variant parse
/// reads only `detail`, leniently — `client.rs` classifies 422 as
/// `Error::Validation` only when the body parses as `{"detail": [...]}` and
/// is not over the 512-byte cap), and the accessors then read the raw body:
/// wrong-typed `message` / `code` give `None`, correctly typed fields with
/// extra keys still decode.
#[tokio::test]
async fn validation_wire_chain_lenient_top_level_fields() {
    let stub = StubServer::start(vec![
        Reply::json(
            422,
            json!({
                "detail": [{"loc": ["body", "model"], "msg": "bad field", "type": "value_error"}],
                "message": 42,
                "code": {"nested": 1},
                "extra": true
            }),
        ),
        Reply::json(
            422,
            json!({
                "detail": [{"loc": ["body", "model"], "msg": "bad field", "type": "value_error"}],
                "message": "bad input",
                "object": "error",
                "param": "model",
                "type": "invalid_request_error",
                "code": "rate_limited",
                "extra": 1
            }),
        ),
    ])
    .await;
    let client = test_client(&stub.base_url());
    let ds = client.datasets();
    let opts = RequestOptions::default();

    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Validation { .. }));
    assert_eq!(err.validation_message(), None);
    assert_eq!(err.validation_code(), None);
    assert_eq!(err.validation_object(), None);
    assert_eq!(err.validation_param(), None);
    assert_eq!(err.validation_type(), None);

    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Validation { .. }));
    assert_eq!(err.validation_message().as_deref(), Some("bad input"));
    assert_eq!(err.validation_object().as_deref(), Some("error"));
    assert_eq!(err.validation_param().as_deref(), Some("model"));
    assert_eq!(
        err.validation_type().as_deref(),
        Some("invalid_request_error")
    );
    assert_eq!(
        err.validation_code(),
        Some(HttpValidationErrorCode::Str("rate_limited".to_owned()))
    );
}
