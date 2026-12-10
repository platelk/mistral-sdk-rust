//! Tests for local webhook signature verification (`webhooks::verify`),
//! matching the `WebhookSigningSecret` / `SignatureHashAlgorithm` /
//! `SignatureEncoding` model. Deterministic: fixed secrets, fixed
//! timestamps, no network.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use mistral_api::Nullable;
use mistral_workflows::webhooks::types::{SignatureEncoding, SignatureHashAlgorithm, Webhook};
use mistral_workflows::webhooks::verify::{VerifyError, WebhookVerifier, sign, verify_signature};

const SECRET: &[u8] = b"whsec_test-secret";
const BODY: &[u8] = br#"{"event":"workflow.completed","id":"evt_1"}"#;

fn header_lookup(headers: &[(String, String)]) -> impl Fn(&str) -> Option<String> + '_ {
    move |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }
}

#[test]
fn sign_and_verify_round_trip_hex_sha256() {
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        BODY,
        &SignatureEncoding::Hex,
    )
    .unwrap();
    assert_eq!(signature.len(), 64);
    verify_signature(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        &SignatureEncoding::Hex,
        BODY,
        &signature,
    )
    .unwrap();
}

#[test]
fn sign_and_verify_round_trip_base64_sha1() {
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha1,
        BODY,
        &SignatureEncoding::Base64,
    )
    .unwrap();
    verify_signature(
        SECRET,
        &SignatureHashAlgorithm::Sha1,
        &SignatureEncoding::Base64,
        BODY,
        &signature,
    )
    .unwrap();
}

#[test]
fn tampered_body_fails_with_signature_mismatch() {
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        BODY,
        &SignatureEncoding::Hex,
    )
    .unwrap();
    let err = verify_signature(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        &SignatureEncoding::Hex,
        br#"{"event":"tampered"}"#,
        &signature,
    )
    .unwrap_err();
    assert!(matches!(err, VerifyError::SignatureMismatch));
}

#[test]
fn wrong_secret_fails() {
    let signature = sign(
        b"other-secret",
        &SignatureHashAlgorithm::Sha256,
        BODY,
        &SignatureEncoding::Hex,
    )
    .unwrap();
    let err = verify_signature(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        &SignatureEncoding::Hex,
        BODY,
        &signature,
    )
    .unwrap_err();
    assert!(matches!(err, VerifyError::SignatureMismatch));
}

#[test]
fn malformed_signature_encoding_is_rejected() {
    let err = verify_signature(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        &SignatureEncoding::Hex,
        BODY,
        "not-hex!",
    )
    .unwrap_err();
    assert!(matches!(err, VerifyError::InvalidSignatureEncoding { .. }));
}

fn webhook() -> Webhook {
    Webhook {
        signature_hash_algorithm: Nullable::Value(SignatureHashAlgorithm::Sha256),
        signature_header_name: Nullable::Value("X-Hub-Signature-256".to_owned()),
        signature_extractor_regex: Nullable::Value("sha256=([0-9a-f]+)".to_owned()),
        timestamp_extractor_regex: Nullable::Value("t=(\\d+)".to_owned()),
        signature_payload_pattern: Nullable::Value("{timestamp}.{body}".to_owned()),
        signature_encoding: Nullable::Value(SignatureEncoding::Hex),
        validity_period_second: Nullable::Value(300),
        ..Default::default()
    }
}

#[test]
fn full_request_verification_with_extractor_regex_and_replay_window() {
    let verifier = WebhookVerifier::from_webhook(&webhook(), SECRET).unwrap();
    let now = 1_800_000_000_i64;
    let timestamp = now - 10;
    let payload = format!("{timestamp}.{}", String::from_utf8_lossy(BODY));
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        payload.as_bytes(),
        &SignatureEncoding::Hex,
    )
    .unwrap();
    let headers = vec![
        (
            "x-hub-signature-256".to_owned(),
            format!("sha256={signature},t={timestamp}"),
        ),
        ("content-type".to_owned(), "application/json".to_owned()),
    ];
    verifier
        .verify(&header_lookup(&headers), BODY, now)
        .unwrap();
}

#[test]
fn replay_outside_the_validity_window_is_rejected() {
    let verifier = WebhookVerifier::from_webhook(&webhook(), SECRET).unwrap();
    let now = 1_800_000_000_i64;
    let timestamp = now - 1000; // older than the 300s window
    let payload = format!("{timestamp}.{}", String::from_utf8_lossy(BODY));
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        payload.as_bytes(),
        &SignatureEncoding::Hex,
    )
    .unwrap();
    let headers = vec![(
        "X-Hub-Signature-256".to_owned(),
        format!("sha256={signature},t={timestamp}"),
    )];
    let err = verifier
        .verify(&header_lookup(&headers), BODY, now)
        .unwrap_err();
    assert!(matches!(err, VerifyError::TimestampExpired { .. }));
}

#[test]
fn missing_signature_header_is_reported() {
    let verifier = WebhookVerifier::from_webhook(&webhook(), SECRET).unwrap();
    let err = verifier
        .verify(&header_lookup(&[]), BODY, 1_800_000_000)
        .unwrap_err();
    assert!(matches!(err, VerifyError::MissingHeader { .. }));
}

#[test]
fn validity_window_without_timestamp_is_rejected() {
    let mut wf = webhook();
    wf.timestamp_extractor_regex = Nullable::Absent;
    let verifier = WebhookVerifier::from_webhook(&wf, SECRET).unwrap();
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        BODY,
        &SignatureEncoding::Hex,
    )
    .unwrap();
    // Pattern still references {timestamp}, but no timestamp was extracted.
    let headers = vec![(
        "X-Hub-Signature-256".to_owned(),
        format!("sha256={signature}"),
    )];
    let err = verifier
        .verify(&header_lookup(&headers), BODY, 1_800_000_000)
        .unwrap_err();
    assert!(matches!(err, VerifyError::MissingTimestamp));
}

#[test]
fn default_pattern_is_body_only_without_replay_window() {
    let wf = Webhook {
        signature_header_name: Nullable::Value("x-signature".to_owned()),
        ..Default::default()
    };
    let verifier = WebhookVerifier::from_webhook(&wf, SECRET).unwrap();
    let signature = sign(
        SECRET,
        &SignatureHashAlgorithm::Sha256,
        BODY,
        &SignatureEncoding::Hex,
    )
    .unwrap();
    let headers = vec![("X-Signature".to_owned(), signature)];
    verifier
        .verify(&header_lookup(&headers), BODY, 1_800_000_000)
        .unwrap();
}
