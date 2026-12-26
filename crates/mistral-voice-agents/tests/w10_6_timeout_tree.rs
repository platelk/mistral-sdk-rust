//! W10-6 timeout-tree pins — the `ToolFiller` open union of
//! `mistral-voice-agents` and the `mistral-api::audio_config` re-exports
//! (plan answer `answer:w10-6-voice-agent-timeout-tree`, seq 94214; upstream
//! `*toolfiller` variant sets `{generated, static}` @ `b53a00c8`).
//!
//! `ToolFiller` gained the `Unknown(Value)` raw catch-all in w10-6 (it was a
//! closed two-variant union before): an unrecognized `type` tag now decodes
//! to `Unknown` with the raw payload preserved and re-serialised unchanged,
//! like upstream's `parse_open_union` response-context fallback and the w10-5
//! `Destination` open union. A missing or non-string tag stays an error.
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
use mistral_voice_agents::{
    AudioInactivityConfig, AudioSessionSttUpdate, AudioSessionTurnUpdate, AudioSttConfig,
    AudioTurnConfig, AudioTurnDetectionConfig, GeneratedToolFiller, StaticToolFiller, ToolFiller,
};
use serde_json::{Map, json};

/// An unrecognized tag decodes to `Unknown` and the raw payload round-trips
/// byte-identical, nested keys included.
#[test]
fn unknown_tag_round_trip() {
    let raw = json!({"type": "carrier_pigeon", "addr": {"loft": 7, "bands": ["a", "b"]}});
    let parsed: ToolFiller = serde_json::from_value(raw.clone()).unwrap();
    assert!(
        matches!(&parsed, ToolFiller::Unknown(_)),
        "unrecognized tag must decode to ToolFiller::Unknown"
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// A missing, non-string, or non-object payload stays an error (upstream's
/// `parse_open_union` deliberately raises there so sibling union branches can
/// try).
#[test]
fn malformed_payloads_rejected() {
    assert!(serde_json::from_value::<ToolFiller>(json!({"text": "hi"})).is_err());
    assert!(serde_json::from_value::<ToolFiller>(json!({"type": 42})).is_err());
    assert!(serde_json::from_value::<ToolFiller>(json!("static")).is_err());
    assert!(serde_json::from_value::<ToolFiller>(json!(null)).is_err());
}

/// The known tags keep their exact pre-w10-6 wire behavior: decode to their
/// variant and serialize back under the same tag.
#[test]
fn known_tags_unchanged() {
    let parsed: ToolFiller =
        serde_json::from_value(json!({"type": "static", "text": "sample"})).unwrap();
    let ToolFiller::Static(inner) = &parsed else {
        panic!("static must decode to ToolFiller::Static");
    };
    assert_eq!(inner.text, "sample");
    assert_eq!(inner.event_type, "static");
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        json!({"type": "static", "text": "sample"})
    );
    let parsed: ToolFiller = serde_json::from_value(json!({"type": "generated"})).unwrap();
    assert!(matches!(&parsed, ToolFiller::Generated(_)));
    // The `instructions`/`fallback` null emission is pre-existing
    // `GeneratedToolFiller` behavior (Nullable fields without
    // `skip_serializing_if`), byte-identical before and after w10-6.
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        json!({"type": "generated", "instructions": null, "fallback": null})
    );
    // A known tag whose payload fails variant validation stays an error,
    // like the w10-5 `Destination` open union.
    assert!(serde_json::from_value::<ToolFiller>(json!({"type": "static"})).is_err());
}

/// Serialize writes the canonical tag even when the inner discriminator field
/// was hand-set to something else (the tag is the variant discriminator).
#[test]
fn canonical_tag_wins_on_serialize() {
    let filler = ToolFiller::Static(StaticToolFiller {
        text: "hi".into(),
        event_type: "hand_set".into(),
        extra: Map::default(),
    });
    let v = serde_json::to_value(&filler).unwrap();
    assert_eq!(v["type"], "static");
    assert_eq!(v["text"], "hi");
    let filler = ToolFiller::Generated(GeneratedToolFiller {
        event_type: "hand_set".into(),
        ..GeneratedToolFiller::default()
    });
    assert_eq!(serde_json::to_value(&filler).unwrap()["type"], "generated");
}

/// A filler nested in a tool declaration round-trips end to end, unknown tag
/// included (the shape `HangUpTool.filler` carries on the wire).
#[test]
fn filler_inside_tool_declaration() {
    let raw = json!({
        "type": "hang_up",
        "filler": {"type": "holdeck", "phrase": "hold please"}
    });
    let parsed: mistral_voice_agents::HangUpTool = serde_json::from_value(raw.clone()).unwrap();
    let Nullable::Value(filler) = &parsed.filler else {
        panic!("filler must decode to Nullable::Value");
    };
    assert!(matches!(filler, ToolFiller::Unknown(_)));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// The `mistral-api::audio_config` re-exports resolve at the crate root and
/// round-trip (the `mistral-api <- mistral-voice-agents` DAG is preserved).
#[test]
fn audio_config_reexports_round_trip() {
    let raw = json!({
        "model": "voxtral-mini-latest",
        "turn_detection": {"end_threshold": 0.6}
    });
    let parsed: AudioSttConfig = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);

    let turn = AudioTurnConfig {
        inactivity: Nullable::Value(AudioInactivityConfig {
            timeout_ms: 1000,
            max_reminders: 2,
            messages: None,
            extra: Map::new(),
        }),
        ..AudioTurnConfig::default()
    };
    assert_eq!(
        serde_json::to_value(&turn).unwrap(),
        json!({"inactivity": {"timeout_ms": 1000, "max_reminders": 2}})
    );

    let detection = AudioTurnDetectionConfig {
        min_silence_ms: Nullable::Value(500),
        ..AudioTurnDetectionConfig::default()
    };
    assert_eq!(
        serde_json::to_value(&detection).unwrap(),
        json!({"min_silence_ms": 500})
    );

    let stt_update = AudioSessionSttUpdate {
        turn_detection: Nullable::Value(detection),
        extra: Map::new(),
    };
    assert_eq!(
        serde_json::to_value(&stt_update).unwrap(),
        json!({"turn_detection": {"min_silence_ms": 500}})
    );
    let turn_update = AudioSessionTurnUpdate {
        allow_interruptions: Nullable::Value(true),
        extra: Map::new(),
    };
    assert_eq!(
        serde_json::to_value(&turn_update).unwrap(),
        json!({"allow_interruptions": true})
    );
}
