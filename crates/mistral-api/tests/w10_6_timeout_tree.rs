//! W10-6 timeout-tree pins — the typed voice-agent configuration wire models
//! of `mistral-api::audio_config` and the additive
//! `AudioAgentResponse::stt_config` / `turn_config` accessors (plan answer
//! `answer:w10-6-voice-agent-timeout-tree`, seq 94214; upstream
//! `audioturnconfig.py` / `audioinactivityconfig.py` / `audiosttconfig.py` /
//! `audioturndetectionconfig.py` / `audiosessionsttupdate.py` /
//! `audiosessionturnupdate.py` @ `b53a00c8`).
//!
//! The passthrough fields (`AudioAgentResponse::configuration`,
//! `CreateSessionRequest::stt` / `turn`, `UpdateSessionRequest::stt` / `turn`)
//! stay `Value`-typed (backward compatible); the typed models are an additive
//! view over them. Decoding is lenient: upstream-optional fields are optional
//! here and unmodelled keys are kept in `extra` and re-serialised unchanged.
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
use mistral_api::audio_agents::AudioAgentResponse;
use mistral_api::audio_config::{
    AudioInactivityConfig, AudioSessionSttUpdate, AudioSessionTurnUpdate, AudioSttConfig,
    AudioTurnConfig, AudioTurnDetectionConfig,
};
use serde_json::{Map, json};

/// `AudioTurnDetectionConfig`: every upstream field round-trips, unmodelled
/// keys preserved in `extra`.
#[test]
fn turn_detection_full_round_trip() {
    let raw = json!({
        "start_threshold": 0.5,
        "eager_end_threshold": 0.7,
        "end_threshold": 0.9,
        "min_silence_ms": 800,
        "end_timeout_ms": 5000,
        "unmodelled_key": {"nested": true}
    });
    let parsed: AudioTurnDetectionConfig = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.start_threshold, Nullable::Value(0.5));
    assert_eq!(parsed.eager_end_threshold, Nullable::Value(0.7));
    assert_eq!(parsed.end_threshold, Nullable::Value(0.9));
    assert_eq!(parsed.min_silence_ms, Nullable::Value(800));
    assert_eq!(parsed.end_timeout_ms, Nullable::Value(5000));
    assert_eq!(
        parsed.extra.get("unmodelled_key"),
        Some(&json!({"nested": true}))
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// `AudioTurnDetectionConfig` nullable semantics: absent key omits the wire
/// key, explicit `null` keeps it, matching upstream `OptionalNullable`.
#[test]
fn turn_detection_nullable_semantics() {
    let parsed: AudioTurnDetectionConfig =
        serde_json::from_value(json!({"end_threshold": null})).unwrap();
    assert_eq!(parsed.start_threshold, Nullable::Absent);
    assert_eq!(parsed.end_threshold, Nullable::Null);
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v, json!({"end_threshold": null}));
    let default = AudioTurnDetectionConfig::default();
    assert_eq!(serde_json::to_value(&default).unwrap(), json!({}));
}

/// `AudioInactivityConfig`: the two upstream-required fields plus optional
/// `messages` round-trip; unmodelled keys preserved.
#[test]
fn inactivity_full_round_trip() {
    let raw = json!({
        "timeout_ms": 30000,
        "max_reminders": 2,
        "messages": ["Are you still there?", "Hello?"],
        "unmodelled_key": 1
    });
    let parsed: AudioInactivityConfig = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.timeout_ms, 30000);
    assert_eq!(parsed.max_reminders, 2);
    assert_eq!(
        parsed.messages,
        Some(vec![
            "Are you still there?".to_string(),
            "Hello?".to_string()
        ])
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// `AudioInactivityConfig` keeps the upstream-required fields required: a
/// payload missing `timeout_ms` or `max_reminders` fails to decode (the
/// response-side accessors swallow this into `None`, house lenient pattern).
#[test]
fn inactivity_required_fields() {
    assert!(serde_json::from_value::<AudioInactivityConfig>(json!({"max_reminders": 2})).is_err());
    assert!(serde_json::from_value::<AudioInactivityConfig>(json!({"timeout_ms": 1})).is_err());
    // `messages` is a plain upstream Optional: absent and null both decode.
    let parsed: AudioInactivityConfig =
        serde_json::from_value(json!({"timeout_ms": 1, "max_reminders": 1, "messages": null}))
            .unwrap();
    assert_eq!(parsed.messages, None);
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        json!({"timeout_ms": 1, "max_reminders": 1})
    );
}

/// `AudioTurnConfig`: `allow_interruptions` is a plain upstream `Optional`,
/// `inactivity` an `OptionalNullable`; both round-trip with `extra`.
#[test]
fn turn_config_full_round_trip() {
    let raw = json!({
        "allow_interruptions": true,
        "inactivity": {"timeout_ms": 1000, "max_reminders": 3},
        "unmodelled_key": "kept"
    });
    let parsed: AudioTurnConfig = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.allow_interruptions, Some(true));
    let Nullable::Value(inactivity) = &parsed.inactivity else {
        panic!("inactivity must decode to Nullable::Value");
    };
    assert_eq!(inactivity.timeout_ms, 1000);
    assert_eq!(inactivity.max_reminders, 3);
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
    // Explicit null inactivity stays null on the wire.
    let parsed: AudioTurnConfig = serde_json::from_value(json!({"inactivity": null})).unwrap();
    assert_eq!(parsed.inactivity, Nullable::Null);
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        json!({"inactivity": null})
    );
}

/// `AudioSttConfig`: all five upstream fields round-trip, nested
/// `turn_detection` included, unmodelled keys preserved.
#[test]
fn stt_config_full_round_trip() {
    let raw = json!({
        "model": "voxtral-mini-latest",
        "language": "en",
        "context_bias": ["Mistral", "SDK"],
        "target_streaming_delay_ms": 300,
        "turn_detection": {"end_threshold": 0.6, "min_silence_ms": 500},
        "unmodelled_key": [1, 2]
    });
    let parsed: AudioSttConfig = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.model.as_deref(), Some("voxtral-mini-latest"));
    assert_eq!(parsed.language, Nullable::Value("en".to_string()));
    assert_eq!(
        parsed.context_bias,
        Nullable::Value(vec!["Mistral".to_string(), "SDK".to_string()])
    );
    assert_eq!(parsed.target_streaming_delay_ms, Nullable::Value(300));
    let Nullable::Value(turn_detection) = &parsed.turn_detection else {
        panic!("turn_detection must decode to Nullable::Value");
    };
    assert_eq!(turn_detection.end_threshold, Nullable::Value(0.6));
    assert_eq!(turn_detection.min_silence_ms, Nullable::Value(500));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// The update twins round-trip with their single upstream field each.
#[test]
fn update_twins_round_trip() {
    let raw = json!({"turn_detection": {"end_timeout_ms": 4000}, "extra_key": true});
    let parsed: AudioSessionSttUpdate = serde_json::from_value(raw.clone()).unwrap();
    let Nullable::Value(turn_detection) = &parsed.turn_detection else {
        panic!("turn_detection must decode to Nullable::Value");
    };
    assert_eq!(turn_detection.end_timeout_ms, Nullable::Value(4000));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);

    let raw = json!({"allow_interruptions": false});
    let parsed: AudioSessionTurnUpdate = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(parsed.allow_interruptions, Nullable::Value(false));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
    // Explicit null stays null; absent omits the key.
    let parsed: AudioSessionTurnUpdate =
        serde_json::from_value(json!({"allow_interruptions": null})).unwrap();
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        json!({"allow_interruptions": null})
    );
    assert_eq!(
        serde_json::to_value(AudioSessionTurnUpdate::default()).unwrap(),
        json!({})
    );
}

/// The additive accessors decode the passthrough `configuration` subtrees.
#[test]
fn response_accessors_decode_configuration() {
    let response = AudioAgentResponse {
        configuration: Nullable::Value(json!({
            "stt": {"model": "voxtral-mini-latest", "turn_detection": {"end_threshold": 0.6}},
            "turn": {"allow_interruptions": true, "inactivity": {"timeout_ms": 5, "max_reminders": 1}},
            "llm": {"model": "unmodelled-passthrough"}
        })),
        ..AudioAgentResponse::default()
    };
    let stt = response.stt_config().expect("stt subtree must decode");
    assert_eq!(stt.model.as_deref(), Some("voxtral-mini-latest"));
    let turn = response.turn_config().expect("turn subtree must decode");
    assert_eq!(turn.allow_interruptions, Some(true));
    let Nullable::Value(inactivity) = &turn.inactivity else {
        panic!("inactivity must decode to Nullable::Value");
    };
    assert_eq!(inactivity.timeout_ms, 5);
}

/// The accessors are lenient: absent, null, non-object, missing-key and
/// undecodable subtrees all yield `None` instead of an error.
#[test]
fn response_accessors_lenient_none() {
    let absent = AudioAgentResponse::default();
    assert!(absent.stt_config().is_none());
    assert!(absent.turn_config().is_none());
    let null = AudioAgentResponse {
        configuration: Nullable::Null,
        ..AudioAgentResponse::default()
    };
    assert!(null.stt_config().is_none());
    let not_object = AudioAgentResponse {
        configuration: Nullable::Value(json!(["not", "an", "object"])),
        ..AudioAgentResponse::default()
    };
    assert!(not_object.turn_config().is_none());
    let missing_key = AudioAgentResponse {
        configuration: Nullable::Value(json!({"llm": {}})),
        ..AudioAgentResponse::default()
    };
    assert!(missing_key.stt_config().is_none());
    // A subtree that fails typed decoding (inactivity missing its required
    // fields) swallows into `None`; the raw JSON stays in `configuration`.
    let undecodable = AudioAgentResponse {
        configuration: Nullable::Value(json!({"turn": {"inactivity": {"timeout_ms": 5}}})),
        ..AudioAgentResponse::default()
    };
    assert!(undecodable.turn_config().is_none());
    assert!(undecodable.stt_config().is_none());
}

/// A hand-built typed config serializes into the exact wire shape the
/// passthrough fields carry (additive view, no field changes).
#[test]
fn typed_build_serializes_to_wire_shape() {
    let config = AudioSttConfig {
        model: Some("voxtral-mini-latest".to_string()),
        turn_detection: Nullable::Value(AudioTurnDetectionConfig {
            end_threshold: Nullable::Value(0.6),
            extra: Map::new(),
            ..AudioTurnDetectionConfig::default()
        }),
        extra: Map::new(),
        ..AudioSttConfig::default()
    };
    assert_eq!(
        serde_json::to_value(&config).unwrap(),
        json!({
            "model": "voxtral-mini-latest",
            "turn_detection": {"end_threshold": 0.6}
        })
    );
}
