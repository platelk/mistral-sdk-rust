//! Tests for the W2-5 redaction policy as exposed on the client
//! (`Client::redact_attributes` with the builder-configured policy).
//!
//! Deterministic: no network, no sleeps.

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

use mistral_api::{
    ApiKey, CallbackRedactionPolicy, Client, RedactionPolicy, default_redaction_policy,
};

fn client_with(policy: Arc<dyn RedactionPolicy>) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .redaction(policy)
        .build()
        .unwrap()
}

#[test]
fn default_policy_is_installed_by_default() {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .build()
        .unwrap();
    let mut attrs = BTreeMap::new();
    attrs.insert("http.request.method".to_owned(), "POST".to_owned());
    attrs.insert(
        "http.request.header.authorization".to_owned(),
        "Bearer sk-abcdefghijklmnopqrstuvwxyz1234".to_owned(),
    );
    attrs.insert("custom.note".to_owned(), "nothing secret here".to_owned());
    let out = client.redact_attributes(&attrs);
    assert_eq!(
        out.get("http.request.method").map(String::as_str),
        Some("POST")
    );
    assert_eq!(
        out.get("http.request.header.authorization")
            .map(String::as_str),
        Some("[REDACTED]")
    );
    assert_eq!(
        out.get("custom.note").map(String::as_str),
        Some("nothing secret here")
    );
}

#[test]
fn custom_callback_policy_replaces_the_default() {
    let policy = CallbackRedactionPolicy::new(|key, value| match key {
        "drop" => None,
        "mask" => Some("***".to_owned()),
        _ => Some(value.to_owned()),
    });
    let client = client_with(Arc::new(policy));
    let mut attrs = BTreeMap::new();
    attrs.insert("drop".to_owned(), "x".to_owned());
    attrs.insert("mask".to_owned(), "secret".to_owned());
    attrs.insert("keep".to_owned(), "y".to_owned());
    let out = client.redact_attributes(&attrs);
    assert!(!out.contains_key("drop"));
    assert_eq!(out.get("mask").map(String::as_str), Some("***"));
    assert_eq!(out.get("keep").map(String::as_str), Some("y"));
}

#[test]
fn default_policy_scrubs_mistral_keys_from_kept_values() {
    let policy = default_redaction_policy();
    let redacted = policy
        .redact_attribute(
            "custom.note",
            "mistral key mstrl_0123456789abcdef0123456789abcdef_abcdef",
        )
        .unwrap_or_default();
    assert!(!redacted.contains("mstrl_0123456789abcdef0123456789abcdef_abcdef"));
    assert!(redacted.contains("[REDACTED]"));
}
