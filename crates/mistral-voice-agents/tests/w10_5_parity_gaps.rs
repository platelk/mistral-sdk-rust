//! W10-5 parity-gap pins — the `Destination` open union of `mistral-voice-agents`
//! (plan answer `answer:w10-5-parity-gaps-webhooks-voice`, seq 94041; upstream
//! `transfertarget.py` / `amazonconnectdestination.py` @ `b53a00c8`).
//!
//! Pins the behavior the w10-4 slice could not (test-only then): the
//! `amazon_connect` tag decodes to `Destination::AmazonConnect`, and an
//! unrecognized tag decodes to `Destination::Unknown` with the raw payload
//! preserved and re-serialised unchanged (house lenient round-trip). A missing
//! or non-string `type` tag stays an error, like upstream's `parse_open_union`.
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

use mistral_voice_agents::{
    AmazonConnectDestination, Destination, PhoneDestination, TransferTarget,
};
use serde_json::{Map, json};

/// `amazon_connect` decodes to `AmazonConnect` and round-trips, extra keys
/// preserved (`AmazonConnectDestination` carries no required field besides the
/// tag upstream).
#[test]
fn amazon_connect_round_trip() {
    let raw = json!({"type": "amazon_connect", "queue": "support", "priority": 1});
    let parsed: Destination = serde_json::from_value(raw.clone()).unwrap();
    let Destination::AmazonConnect(inner) = &parsed else {
        panic!("amazon_connect must decode to Destination::AmazonConnect");
    };
    assert_eq!(inner.event_type, "amazon_connect");
    assert_eq!(inner.extra.get("queue"), Some(&json!("support")));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// The `wire_default!` discriminator default of `AmazonConnectDestination`:
/// deserializing without the field fills the pinned wire literal.
#[test]
fn amazon_connect_wire_default() {
    let parsed: AmazonConnectDestination = serde_json::from_value(json!({})).unwrap();
    assert_eq!(parsed.event_type, "amazon_connect");
    let parsed: Destination = serde_json::from_value(json!({"type": "amazon_connect"})).unwrap();
    let Destination::AmazonConnect(inner) = &parsed else {
        panic!("amazon_connect must decode to Destination::AmazonConnect");
    };
    assert_eq!(inner.event_type, "amazon_connect");
    assert!(inner.extra.is_empty());
}

/// Open union: an unrecognized tag decodes to `Unknown` and the raw payload
/// round-trips byte-identical, nested keys included.
#[test]
fn unknown_tag_round_trip() {
    let raw = json!({"type": "carrier_pigeon", "addr": {"loft": 7, "bands": ["a", "b"]}});
    let parsed: Destination = serde_json::from_value(raw.clone()).unwrap();
    assert!(
        matches!(&parsed, Destination::Unknown(_)),
        "unrecognized tag must decode to Destination::Unknown"
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// A missing, non-string, or non-object payload stays an error (upstream's
/// `parse_open_union` deliberately raises there so sibling union branches can
/// try).
#[test]
fn malformed_payloads_rejected() {
    assert!(serde_json::from_value::<Destination>(json!({"number": "+1555"})).is_err());
    assert!(serde_json::from_value::<Destination>(json!({"type": 42})).is_err());
    assert!(serde_json::from_value::<Destination>(json!("phone")).is_err());
    assert!(serde_json::from_value::<Destination>(json!(null)).is_err());
}

/// Serialize writes the canonical tag even when the inner discriminator field
/// was hand-set to something else (the tag is the variant discriminator).
#[test]
fn canonical_tag_wins_on_serialize() {
    let destination = Destination::Phone(PhoneDestination {
        number: "+15551234".into(),
        event_type: "hand_set".into(),
        extra: Map::default(),
    });
    let v = serde_json::to_value(&destination).unwrap();
    assert_eq!(v["type"], "phone");
    assert_eq!(v["number"], "+15551234");
}

/// A `TransferTarget` holding an `amazon_connect` destination round-trips
/// end to end (the shape `TransferCallTool.destinations` carries on the wire).
#[test]
fn transfer_target_with_amazon_connect() {
    let raw = json!({
        "id": "t1",
        "condition": "user asks for a human",
        "destination": {"type": "amazon_connect", "contact_flow": "cf-1"}
    });
    let parsed: TransferTarget = serde_json::from_value(raw.clone()).unwrap();
    assert!(
        matches!(&parsed.destination, Destination::AmazonConnect(_)),
        "nested amazon_connect must decode to AmazonConnect"
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}
