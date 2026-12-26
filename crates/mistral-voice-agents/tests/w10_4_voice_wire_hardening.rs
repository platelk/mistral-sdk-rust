//! W10-4 voice-agents wire hardening — full (`variant`, wire) pins for the
//! 9 wire-facing `serde` enums (38 literals) and the 17
//! `wire_default!` discriminator defaults of `mistral-voice-agents` (dispatch:
//! director-core answer `answer:w10-4-dispatch-confirm` seq 93805, plan unit
//! `w10-4-wire-literal-hardening`; survey note `survey:w10-4-wire-literal-tables`
//! seq 93770; option (a), one test-only PR, zero src changes).
//!
//! Every pin is generated mechanically from the crate source (no hand
//! transcription) and cross-checked per block against upstream
//! `src/mistralai/client/models/` + `src/mistralai/extra/voice_agents/` @
//! `b53a00c8` (exact literal-set match, verified 2026-12-26; re-verify on any
//! upstream sync).
//!
//! The plain `rename_all` enums pin every (`variant`, wire) pair two ways —
//! `serde` serialize + `serde` deserialize — and pin the closed set: any other
//! string is rejected (these enums have no `Unknown` fallback variant, unlike
//! the `wire_enum!`/`wire_string!` tables). The internally tagged unions
//! (`ConnectorAuthorization`, `ToolFiller`, `Destination`) pin each tag wire to
//! its variant and back. The `wire_default!` pins deserialize each event/tool
//! struct with the discriminator field omitted and assert the default literal.
//! `Destination`'s known upstream gap (`amazon_connect`) was closed by the w10-5
//! src slice (plan answer `answer:w10-5-parity-gaps-webhooks-voice`): the union is
//! now open — an unrecognized tag decodes to `Destination::Unknown` and
//! round-trips unchanged, like `WebhookProvider`'s `Unknown` fallback in the
//! workflows half.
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
    AgentState, ConnectorAuthorization, CustomConnector, Destination, DisconnectReason,
    DocumentLibraryTool, ErrorEvent, ErrorSource, FunctionTool, GeneratedToolFiller, HangUpTool,
    PhoneDestination, SipDestination, StateChangedEvent, StaticToolFiller, ToolCallEndedEvent,
    ToolCallStartedEvent, ToolCallStatus, ToolFiller, TranscriptEvent, TranscriptRole,
    TransferCallTool, TransportDisconnectReason, VoiceAgentFunctionTool, WebSearchTool,
};

/// Every (`variant`, wire) pair of `AgentState` (`mistral_voice_agents`), in
/// crate-source order (`events.rs:34`, `rename_all = "snake_case"`).
/// Wire-literal set cross-checked against upstream `voiceagentstatechangedevent.py`
/// (`OldState`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
const AGENT_STATE_CASES: [(AgentState, &str); 5] = [
    (AgentState::Initializing, "initializing"),
    (AgentState::Idle, "idle"),
    (AgentState::Listening, "listening"),
    (AgentState::Thinking, "thinking"),
    (AgentState::Speaking, "speaking"),
];

#[test]
fn agent_state_pins_round_trip() {
    assert_eq!(
        AGENT_STATE_CASES.len(),
        5,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in AGENT_STATE_CASES {
        let json = serde_json::to_string(wire).unwrap();
        assert_eq!(serde_json::to_string(&variant).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<AgentState>(&json).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // Closed set: any other string is rejected — no `Unknown` fallback.
    for probe in ["INITIALIZING", "__w10_4_voice_probe__", ""] {
        let json = serde_json::to_string(probe).unwrap();
        assert!(
            serde_json::from_str::<AgentState>(&json).is_err(),
            "closed enum must reject {probe}"
        );
    }
}

/// Every (`variant`, wire) pair of `DisconnectReason` (`mistral_voice_agents`), in
/// crate-source order (`events.rs:50`, `rename_all = "snake_case"`).
/// Wire-literal set cross-checked against upstream `events.py`
/// (`DisconnectReason`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
const DISCONNECT_REASON_CASES: [(DisconnectReason, &str); 5] = [
    (DisconnectReason::UserInterrupt, "user_interrupt"),
    (DisconnectReason::StartFailed, "start_failed"),
    (DisconnectReason::AudioInputError, "audio_input_error"),
    (DisconnectReason::AudioOutputError, "audio_output_error"),
    (DisconnectReason::Error, "error"),
];

#[test]
fn disconnect_reason_pins_round_trip() {
    assert_eq!(
        DISCONNECT_REASON_CASES.len(),
        5,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in DISCONNECT_REASON_CASES {
        let json = serde_json::to_string(wire).unwrap();
        assert_eq!(serde_json::to_string(&variant).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<DisconnectReason>(&json).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // Closed set: any other string is rejected — no `Unknown` fallback.
    for probe in ["USER_INTERRUPT", "__w10_4_voice_probe__", ""] {
        let json = serde_json::to_string(probe).unwrap();
        assert!(
            serde_json::from_str::<DisconnectReason>(&json).is_err(),
            "closed enum must reject {probe}"
        );
    }
}

/// Every (`variant`, wire) pair of `TransportDisconnectReason` (`mistral_voice_agents`), in
/// crate-source order (`events.rs:67`, `rename_all = "snake_case"`).
/// Wire-literal set cross-checked against upstream `events.py`
/// (`TransportDisconnectReason`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// `Unknown` here is an ordinary pinned variant of the closed set (wire
/// `"unknown"`), not a lenient fallback.
const TRANSPORT_DISCONNECT_REASON_CASES: [(TransportDisconnectReason, &str); 7] = [
    (TransportDisconnectReason::ClientClosed, "client_closed"),
    (TransportDisconnectReason::ServerClosed, "server_closed"),
    (TransportDisconnectReason::SessionEnded, "session_ended"),
    (TransportDisconnectReason::AgentError, "agent_error"),
    (TransportDisconnectReason::Timeout, "timeout"),
    (TransportDisconnectReason::NetworkFailure, "network_failure"),
    (TransportDisconnectReason::Unknown, "unknown"),
];

#[test]
fn transport_disconnect_reason_pins_round_trip() {
    assert_eq!(
        TRANSPORT_DISCONNECT_REASON_CASES.len(),
        7,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TRANSPORT_DISCONNECT_REASON_CASES {
        let json = serde_json::to_string(wire).unwrap();
        assert_eq!(serde_json::to_string(&variant).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<TransportDisconnectReason>(&json).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // Closed set: any other string is rejected (`unknown` is a pinned
    // variant here, not a lenient fallback).
    for probe in ["CLIENT_CLOSED", "__w10_4_voice_probe__", ""] {
        let json = serde_json::to_string(probe).unwrap();
        assert!(
            serde_json::from_str::<TransportDisconnectReason>(&json).is_err(),
            "closed enum must reject {probe}"
        );
    }
}

/// Every (`variant`, wire) pair of `TranscriptRole` (`mistral_voice_agents`), in
/// crate-source order (`events.rs:87`, `rename_all = "snake_case"`).
/// Wire-literal set cross-checked against upstream `voiceagenttranscriptevent.py`
/// (`VoiceAgentTranscriptEventRole`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
const TRANSCRIPT_ROLE_CASES: [(TranscriptRole, &str); 2] = [
    (TranscriptRole::User, "user"),
    (TranscriptRole::Assistant, "assistant"),
];

#[test]
fn transcript_role_pins_round_trip() {
    assert_eq!(
        TRANSCRIPT_ROLE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TRANSCRIPT_ROLE_CASES {
        let json = serde_json::to_string(wire).unwrap();
        assert_eq!(serde_json::to_string(&variant).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<TranscriptRole>(&json).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // Closed set: any other string is rejected — no `Unknown` fallback.
    for probe in ["USER", "__w10_4_voice_probe__", ""] {
        let json = serde_json::to_string(probe).unwrap();
        assert!(
            serde_json::from_str::<TranscriptRole>(&json).is_err(),
            "closed enum must reject {probe}"
        );
    }
}

/// Every (`variant`, wire) pair of `ToolCallStatus` (`mistral_voice_agents`), in
/// crate-source order (`events.rs:97`, `rename_all = "snake_case"`).
/// Wire-literal set cross-checked against upstream `voiceagenttoolcallendedevent.py`
/// (`VoiceAgentToolCallEndedEventStatus`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
const TOOL_CALL_STATUS_CASES: [(ToolCallStatus, &str); 3] = [
    (ToolCallStatus::Done, "done"),
    (ToolCallStatus::Error, "error"),
    (ToolCallStatus::Cancelled, "cancelled"),
];

#[test]
fn tool_call_status_pins_round_trip() {
    assert_eq!(
        TOOL_CALL_STATUS_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TOOL_CALL_STATUS_CASES {
        let json = serde_json::to_string(wire).unwrap();
        assert_eq!(serde_json::to_string(&variant).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<ToolCallStatus>(&json).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // Closed set: any other string is rejected — no `Unknown` fallback.
    for probe in ["DONE", "__w10_4_voice_probe__", ""] {
        let json = serde_json::to_string(probe).unwrap();
        assert!(
            serde_json::from_str::<ToolCallStatus>(&json).is_err(),
            "closed enum must reject {probe}"
        );
    }
}

/// Every (`variant`, wire) pair of `ErrorSource` (`mistral_voice_agents`), in
/// crate-source order (`events.rs:109`, `rename_all = "snake_case"`).
/// Wire-literal set cross-checked against upstream `voiceagenterrorevent.py`
/// (`VoiceAgentErrorEventSource`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
const ERROR_SOURCE_CASES: [(ErrorSource, &str); 10] = [
    (ErrorSource::Stt, "stt"),
    (ErrorSource::Llm, "llm"),
    (ErrorSource::Tts, "tts"),
    (ErrorSource::RealtimeModel, "realtime_model"),
    (ErrorSource::InterruptionDetection, "interruption_detection"),
    (ErrorSource::Agent, "agent"),
    (ErrorSource::Worker, "worker"),
    (ErrorSource::Transport, "transport"),
    (ErrorSource::AudioInterface, "audio_interface"),
    (ErrorSource::Rest, "rest"),
];

#[test]
fn error_source_pins_round_trip() {
    assert_eq!(
        ERROR_SOURCE_CASES.len(),
        10,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in ERROR_SOURCE_CASES {
        let json = serde_json::to_string(wire).unwrap();
        assert_eq!(serde_json::to_string(&variant).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<ErrorSource>(&json).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // Closed set: any other string is rejected — no `Unknown` fallback.
    for probe in ["STT", "__w10_4_voice_probe__", ""] {
        let json = serde_json::to_string(probe).unwrap();
        assert!(
            serde_json::from_str::<ErrorSource>(&json).is_err(),
            "closed enum must reject {probe}"
        );
    }
}

/// Tag-wire pins for the internally tagged union `ConnectorAuthorization`
/// (`tools.rs:122`, `tag = "type"`, `rename_all = "kebab-case"`): each tag wire decodes to its variant and
/// serializes back under the same tag.
/// Wire-literal set cross-checked against upstream `voiceagentcustomconnector.py`
/// (`_VOICE_AGENT_CUSTOM_CONNECTOR_AUTHORIZATION_VARIANTS`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
#[test]
fn connector_authorization_tag_pins() {
    // `api-key` <-> `ApiKey` (tools.rs:122).
    let parsed: ConnectorAuthorization =
        serde_json::from_value(serde_json::json!({"type": "api-key", "value": "sample"})).unwrap();
    assert!(
        matches!(&parsed, ConnectorAuthorization::ApiKey { .. }),
        "wire tag api-key must decode to ApiKey"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "api-key");
    assert_eq!(v["value"], "sample");
    // `oauth2-token` <-> `Oauth2Token` (tools.rs:122).
    let parsed: ConnectorAuthorization =
        serde_json::from_value(serde_json::json!({"type": "oauth2-token", "value": "sample"}))
            .unwrap();
    assert!(
        matches!(&parsed, ConnectorAuthorization::Oauth2Token { .. }),
        "wire tag oauth2-token must decode to Oauth2Token"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "oauth2-token");
    assert_eq!(v["value"], "sample");
    // Closed set: an unmodelled tag is rejected.
    assert!(
        serde_json::from_value::<ConnectorAuthorization>(
            serde_json::json!({"type": "__w10_4_voice_probe__", "value": "sample"})
        )
        .is_err(),
        "closed union must reject an unmodelled tag"
    );
}

/// Tag-wire pins for the open union `ToolFiller` (`tools.rs`, manual
/// `Serialize`/`Deserialize` over the `type` tag since w10-6, answer
/// `answer:w10-6-voice-agent-timeout-tree` seq 94214): each known tag wire
/// decodes to its variant and serializes back under the same tag.
/// Wire-literal set cross-checked against upstream `hanguptool.py`
/// (`_HANG_UP_TOOL_FILLER_VARIANTS`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
#[test]
fn tool_filler_tag_pins() {
    // `static` <-> `Static` (tools.rs:188).
    let parsed: ToolFiller =
        serde_json::from_value(serde_json::json!({"type": "static", "text": "sample"})).unwrap();
    assert!(
        matches!(&parsed, ToolFiller::Static(_)),
        "wire tag static must decode to Static"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "static");
    assert_eq!(v["text"], "sample");
    // `generated` <-> `Generated` (tools.rs:188).
    let parsed: ToolFiller =
        serde_json::from_value(serde_json::json!({"type": "generated"})).unwrap();
    assert!(
        matches!(&parsed, ToolFiller::Generated(_)),
        "wire tag generated must decode to Generated"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "generated");
    // Open union since w10-6 (seq 94214): an unmodelled tag decodes to
    // `Unknown` with the raw payload preserved and re-serialised unchanged.
    let raw = serde_json::json!({"type": "__w10_4_voice_probe__", "kept": {"nested": [1, 2]}});
    let parsed: ToolFiller = serde_json::from_value(raw.clone()).unwrap();
    assert!(
        matches!(&parsed, ToolFiller::Unknown(_)),
        "open union must decode an unmodelled tag to Unknown"
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
}

/// Tag-wire pins for the open union `Destination` (`tools.rs:252`, manual
/// `Serialize`/`Deserialize` over the `type` tag): each known tag wire decodes
/// to its variant and serializes back under the same tag.
/// Wire-literal set cross-checked against upstream `transfertarget.py`
/// (`_DESTINATION_VARIANTS`) @ `b53a00c8` — exact tag-set match (3 tags),
/// verified 2026-12-26; the `amazon_connect` gap noted at w10-4 delivery was
/// closed by the w10-5 src slice (plan answer
/// `answer:w10-5-parity-gaps-webhooks-voice`).
#[test]
fn destination_tag_pins() {
    // `phone` <-> `Phone` (tools.rs:252).
    let parsed: Destination =
        serde_json::from_value(serde_json::json!({"type": "phone", "number": "sample"})).unwrap();
    assert!(
        matches!(&parsed, Destination::Phone(_)),
        "wire tag phone must decode to Phone"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "phone");
    assert_eq!(v["number"], "sample");
    // `sip` <-> `Sip` (tools.rs:252).
    let parsed: Destination =
        serde_json::from_value(serde_json::json!({"type": "sip", "uri": "sample"})).unwrap();
    assert!(
        matches!(&parsed, Destination::Sip(_)),
        "wire tag sip must decode to Sip"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "sip");
    assert_eq!(v["uri"], "sample");
    // `amazon_connect` <-> `AmazonConnect` (tools.rs:252).
    let parsed: Destination =
        serde_json::from_value(serde_json::json!({"type": "amazon_connect"})).unwrap();
    assert!(
        matches!(&parsed, Destination::AmazonConnect(_)),
        "wire tag amazon_connect must decode to AmazonConnect"
    );
    let v = serde_json::to_value(&parsed).unwrap();
    assert_eq!(v["type"], "amazon_connect");
    // Open union: an unmodelled tag decodes to `Unknown` and round-trips
    // unchanged (raw payload preserved).
    let raw = serde_json::json!({"type": "__w10_4_voice_probe__", "kept": 1});
    let parsed: Destination = serde_json::from_value(raw.clone()).unwrap();
    assert!(
        matches!(&parsed, Destination::Unknown(_)),
        "open union must decode an unmodelled tag to Unknown"
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
    // A missing tag is still an error, like upstream's `parse_open_union`.
    assert!(
        serde_json::from_value::<Destination>(serde_json::json!({"number": "sample"})).is_err(),
        "missing type tag must be rejected"
    );
}

/// `wire_default!` discriminator defaults of `ToolCallStartedEvent`
/// (`events.rs:134`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn tool_call_started_event_wire_defaults() {
    let parsed: ToolCallStartedEvent =
        serde_json::from_value(serde_json::json!({"id": "sample", "name": "sample", "ts": 1.5}))
            .unwrap();
    assert_eq!(parsed.event_type, "tool_call.started");
    assert_eq!(parsed.phase, "started");
}

/// `wire_default!` discriminator defaults of `ToolCallEndedEvent`
/// (`events.rs:156`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn tool_call_ended_event_wire_defaults() {
    let parsed: ToolCallEndedEvent = serde_json::from_value(serde_json::json!({"id": "sample", "name": "sample", "ts": 1.5, "arguments": "sample", "status": "done"})).unwrap();
    assert_eq!(parsed.event_type, "tool_call.ended");
    assert_eq!(parsed.phase, "ended");
}

/// `wire_default!` discriminator defaults of `TranscriptEvent`
/// (`events.rs:184`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn transcript_event_wire_defaults() {
    let parsed: TranscriptEvent = serde_json::from_value(serde_json::json!({"id": "sample", "role": "user", "content": "sample", "final": true, "ts": 1.5})).unwrap();
    assert_eq!(parsed.event_type, "transcription.segment");
}

/// `wire_default!` discriminator defaults of `StateChangedEvent`
/// (`events.rs:215`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn state_changed_event_wire_defaults() {
    let parsed: StateChangedEvent = serde_json::from_value(
        serde_json::json!({"old_state": "initializing", "state": "initializing", "ts": 1.5}),
    )
    .unwrap();
    assert_eq!(parsed.event_type, "agent.state.changed");
}

/// `wire_default!` discriminator defaults of `ErrorEvent`
/// (`events.rs:232`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn error_event_wire_defaults() {
    let parsed: ErrorEvent = serde_json::from_value(
        serde_json::json!({"source": "stt", "code": "sample", "message": "sample", "fatal": true}),
    )
    .unwrap();
    assert_eq!(parsed.event_type, "error");
}

/// `wire_default!` discriminator defaults of `FunctionTool`
/// (`tools.rs:61`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn function_tool_wire_defaults() {
    let parsed: FunctionTool = serde_json::from_value(
        serde_json::json!({"function": {"name": "sample", "parameters": {}}}),
    )
    .unwrap();
    assert_eq!(parsed.event_type, "function");
}

/// `wire_default!` discriminator defaults of `WebSearchTool`
/// (`tools.rs:91`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn web_search_tool_wire_defaults() {
    let parsed: WebSearchTool = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(parsed.event_type, "web_search");
}

/// `wire_default!` discriminator defaults of `DocumentLibraryTool`
/// (`tools.rs:105`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn document_library_tool_wire_defaults() {
    let parsed: DocumentLibraryTool =
        serde_json::from_value(serde_json::json!({"library_ids": []})).unwrap();
    assert_eq!(parsed.event_type, "document_library");
}

/// `wire_default!` discriminator defaults of `CustomConnector`
/// (`tools.rs:137`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn custom_connector_wire_defaults() {
    let parsed: CustomConnector =
        serde_json::from_value(serde_json::json!({"connector_id": "sample"})).unwrap();
    assert_eq!(parsed.event_type, "connector");
}

/// `wire_default!` discriminator defaults of `StaticToolFiller`
/// (`tools.rs:156`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn static_tool_filler_wire_defaults() {
    let parsed: StaticToolFiller =
        serde_json::from_value(serde_json::json!({"text": "sample"})).unwrap();
    assert_eq!(parsed.event_type, "static");
}

/// `wire_default!` discriminator defaults of `GeneratedToolFiller`
/// (`tools.rs:170`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn generated_tool_filler_wire_defaults() {
    let parsed: GeneratedToolFiller = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(parsed.event_type, "generated");
}

/// `wire_default!` discriminator defaults of `HangUpTool`
/// (`tools.rs:197`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn hang_up_tool_wire_defaults() {
    let parsed: HangUpTool = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(parsed.event_type, "hang_up");
}

/// `wire_default!` discriminator defaults of `PhoneDestination`
/// (`tools.rs:211`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn phone_destination_wire_defaults() {
    let parsed: PhoneDestination =
        serde_json::from_value(serde_json::json!({"number": "sample"})).unwrap();
    assert_eq!(parsed.event_type, "phone");
}

/// `wire_default!` discriminator defaults of `SipDestination`
/// (`tools.rs:224`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn sip_destination_wire_defaults() {
    let parsed: SipDestination =
        serde_json::from_value(serde_json::json!({"uri": "sample"})).unwrap();
    assert_eq!(parsed.event_type, "sip");
}

/// `wire_default!` discriminator defaults of `TransferCallTool`
/// (`tools.rs:261`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn transfer_call_tool_wire_defaults() {
    let parsed: TransferCallTool =
        serde_json::from_value(serde_json::json!({"destinations": []})).unwrap();
    assert_eq!(parsed.event_type, "transfer_call");
}

/// `wire_default!` discriminator defaults of `VoiceAgentFunctionTool`
/// (`tools.rs:480`): deserializing without the field must
/// fill the pinned wire literal.
#[test]
fn voice_agent_function_tool_wire_defaults() {
    let parsed: VoiceAgentFunctionTool = serde_json::from_value(
        serde_json::json!({"function": {"name": "sample", "parameters": {}}}),
    )
    .unwrap();
    assert_eq!(parsed.event_type, "function");
}
