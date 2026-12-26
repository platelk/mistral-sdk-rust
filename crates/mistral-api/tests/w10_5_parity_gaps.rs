//! W10-5 parity-gap pins — the typed `AmazonConnectContact` of `mistral-api`
//! and the additive `AudioAgentSessionSummary::amazon_connect_contact`
//! accessor (plan answer `answer:w10-5-parity-gaps-webhooks-voice`, seq 94041;
//! upstream `amazonconnectcontact.py` @ `b53a00c8`).
//!
//! The `bridge_metadata` field itself stays `Nullable<Value>` passthrough JSON
//! (backward compatible for existing workspace callers); the typed contact is
//! an additive view over it. Decoding is lenient: every field is optional and
//! unmodelled keys are kept in `extra` and re-serialised unchanged.
//! Deterministic: pure `serde` round-trips, no sleeps, no network.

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

use mistral_api::Nullable;
use mistral_api::audio_agents::{AmazonConnectContact, AudioAgentSessionSummary};
use serde_json::json;

/// Every upstream field plus an unmodelled key round-trips byte-identical.
#[test]
fn contact_full_round_trip() {
    let raw = json!({
        "context_id": "ctx-1",
        "type": "amazon_connect",
        "instance_arn": "arn:aws:connect:eu-west-1:1:instance/i-1",
        "instance_id": "i-1",
        "contact_arn": "arn:aws:connect:eu-west-1:1:contact/c-1",
        "contact_id": "c-1",
        "channel": "VOICE",
        "caller_number": null,
        "called_number": "+15551234",
        "unmodelled_key": {"nested": true}
    });
    let parsed: AmazonConnectContact = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.context_id.as_deref(), Some("ctx-1"));
    assert_eq!(parsed.event_type.as_deref(), Some("amazon_connect"));
    assert_eq!(
        parsed.instance_arn,
        Nullable::Value("arn:aws:connect:eu-west-1:1:instance/i-1".to_owned())
    );
    assert_eq!(parsed.caller_number, Nullable::Null);
    assert_eq!(
        parsed.called_number,
        Nullable::Value("+15551234".to_owned())
    );
    assert_eq!(
        parsed.extra.get("unmodelled_key"),
        Some(&json!({"nested": true}))
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// A partial contact decodes leniently and re-serialises without pollution:
/// absent fields stay absent (upstream requires `context_id`; this crate keeps
/// every response field optional).
#[test]
fn contact_partial_no_pollution() {
    let raw = json!({"context_id": "ctx-1"});
    let parsed: AmazonConnectContact = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.context_id.as_deref(), Some("ctx-1"));
    assert_eq!(parsed.event_type, None);
    assert_eq!(parsed.instance_arn, Nullable::Absent);
    assert!(parsed.extra.is_empty());
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// The `Nullable` tri-state round-trips: explicit null stays null, absent
/// stays absent.
#[test]
fn contact_nullable_tri_state() {
    let raw = json!({"context_id": "ctx-1", "channel": null});
    let parsed: AmazonConnectContact = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.channel, Nullable::Null);
    assert_eq!(parsed.contact_id, Nullable::Absent);
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// The accessor decodes the passthrough `bridge_metadata` into the typed
/// contact; the raw field is left untouched (backward compatible).
#[test]
fn session_accessor_typed_view() {
    let raw = json!({
        "id": "s1",
        "agent_id": "a1",
        "bridge_metadata": {"type": "amazon_connect", "context_id": "ctx-1", "queue": "q1"}
    });
    let parsed: AudioAgentSessionSummary = serde_json::from_value(raw).unwrap();
    // Raw passthrough field unchanged.
    assert_eq!(
        parsed.bridge_metadata,
        Nullable::Value(json!({"type": "amazon_connect", "context_id": "ctx-1", "queue": "q1"}))
    );
    // Typed additive view.
    let contact = parsed
        .amazon_connect_contact()
        .expect("bridge_metadata contact must decode");
    assert_eq!(contact.context_id.as_deref(), Some("ctx-1"));
    assert_eq!(contact.event_type.as_deref(), Some("amazon_connect"));
    assert_eq!(contact.extra.get("queue"), Some(&json!("q1")));
}

/// The accessor returns `None` when the field is absent, null, or not a JSON
/// object.
#[test]
fn session_accessor_none_cases() {
    let absent: AudioAgentSessionSummary = serde_json::from_value(json!({"id": "s1"})).unwrap();
    assert_eq!(absent.bridge_metadata, Nullable::Absent);
    assert!(absent.amazon_connect_contact().is_none());

    let null: AudioAgentSessionSummary =
        serde_json::from_value(json!({"id": "s1", "bridge_metadata": null})).unwrap();
    assert_eq!(null.bridge_metadata, Nullable::Null);
    assert!(null.amazon_connect_contact().is_none());

    let scalar: AudioAgentSessionSummary =
        serde_json::from_value(json!({"id": "s1", "bridge_metadata": "n/a"})).unwrap();
    assert!(scalar.amazon_connect_contact().is_none());
}
