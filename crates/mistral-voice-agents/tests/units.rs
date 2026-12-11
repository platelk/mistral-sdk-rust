//! Unit tests for the pure SDK-side logic: event parsing, tool wire shapes,
//! handler checks, the PCM mixer, disconnect-reason mapping, connect-error
//! messages and the secure-URL guard.

use mistral_api::Nullable;
use mistral_voice_agents::tools::{
    Destination, Function, PhoneDestination, SipDestination, StaticToolFiller, ToolDeclaration,
    TransferCallTool, TransferTarget, VoiceAgentFunctionTool, VoiceAgentTool, WebSearchTool,
    check_function_handlers,
};
use mistral_voice_agents::transport::{
    PcmBuffer, client_error_status, connect_error_message, map_disconnect_reason, mix_block,
    mixer_block_samples,
};
use mistral_voice_agents::worker::{is_loopback_host, require_secure_url};
use mistral_voice_agents::{
    TransportDisconnectReason, VoiceEvent, VoiceEventName, parse_voice_agent_event,
};
use serde_json::{Map, json};

#[test]
fn parse_known_events() {
    let (name, event) = parse_voice_agent_event(&json!({
        "type": "tool_call.started", "id": "c1", "name": "add", "ts": 1.5
    }));
    assert_eq!(name, VoiceEventName::ToolCallStarted);
    let VoiceEvent::ToolCallStarted(e) = event else {
        panic!()
    };
    assert_eq!(e.event_type, "tool_call.started");
    assert_eq!(e.phase, "started");

    let (name, event) = parse_voice_agent_event(&json!({
        "type": "tool_call.ended", "id": "c1", "name": "add", "ts": 2.0,
        "arguments": "{}", "status": "done", "result": "3"
    }));
    assert_eq!(name, VoiceEventName::ToolCallEnded);
    let VoiceEvent::ToolCallEnded(e) = event else {
        panic!()
    };
    assert_eq!(e.status, mistral_voice_agents::ToolCallStatus::Done);

    let (name, _) = parse_voice_agent_event(&json!({
        "type": "agent.state.changed", "old_state": "idle", "state": "listening", "ts": 3.0
    }));
    assert_eq!(name, VoiceEventName::AgentStateChanged);

    let (name, _) = parse_voice_agent_event(&json!({
        "type": "transcription.segment", "id": "t", "role": "assistant", "content": "hi", "final": false, "ts": 4.0
    }));
    assert_eq!(name, VoiceEventName::Transcript);
}

#[test]
fn parse_unknown_and_invalid() {
    let (name, event) = parse_voice_agent_event(&json!({"type": "mystery", "x": 1}));
    assert_eq!(name, VoiceEventName::Unknown);
    let VoiceEvent::Unknown(u) = event else {
        panic!()
    };
    assert_eq!(u.event_type.as_deref(), Some("mystery"));
    assert_eq!(u.error, "unknown event type");

    let (name, event) = parse_voice_agent_event(&json!(42));
    assert_eq!(name, VoiceEventName::Unknown);
    let VoiceEvent::Unknown(u) = event else {
        panic!()
    };
    assert_eq!(u.error, "expected JSON object");

    // known type but invalid shape -> unknown with the parse error
    let (name, event) = parse_voice_agent_event(&json!({"type": "error", "source": "agent"}));
    assert_eq!(name, VoiceEventName::Unknown);
    let VoiceEvent::Unknown(u) = event else {
        panic!()
    };
    assert!(u.error.contains("code") || u.error.contains("message"));
}

#[test]
fn tool_wire_shapes() {
    let web = VoiceAgentTool::new(ToolDeclaration::WebSearch(WebSearchTool::default()))
        .with_filler(StaticToolFiller {
            text: "Searching".into(),
            event_type: "static".into(),
            extra: Map::default(),
        });
    let wire = web
        .to_wire()
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(wire["type"], "web_search");
    assert_eq!(wire["filler"]["text"], "Searching");
    assert!(wire.get("timeout_ms").is_none());

    // timeout_ms only on function tools
    let bad = VoiceAgentTool::new(ToolDeclaration::WebSearch(WebSearchTool::default()))
        .with_timeout_ms(100);
    assert!(bad.to_wire().is_err());

    // bare declaration normalizes
    let parsed = VoiceAgentTool::from_value(&json!({"type": "hang_up"}))
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert!(matches!(parsed.tool, ToolDeclaration::HangUp(_)));

    // unsupported type
    assert!(VoiceAgentTool::from_value(&json!({"type": "nope"})).is_err());

    // transfer_call with destinations
    let transfer = ToolDeclaration::TransferCall(TransferCallTool {
        destinations: vec![
            TransferTarget {
                id: "t1".into(),
                condition: "user asks".into(),
                destination: Destination::Phone(PhoneDestination {
                    number: "+15551234".into(),
                    event_type: "phone".into(),
                    extra: Map::default(),
                }),
                extra: Map::default(),
            },
            TransferTarget {
                id: "t2".into(),
                condition: "always".into(),
                destination: Destination::Sip(SipDestination {
                    uri: "sip:bot@example.com".into(),
                    event_type: "sip".into(),
                    extra: Map::default(),
                }),
                extra: Map::default(),
            },
        ],
        event_type: "transfer_call".into(),
        filler: Nullable::default(),
        extra: Map::default(),
    });
    let wire = transfer
        .to_value()
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(wire["type"], "transfer_call");
    assert_eq!(wire["destinations"][0]["destination"]["type"], "phone");
    assert_eq!(wire["destinations"][1]["destination"]["type"], "sip");
}

#[test]
fn check_handlers_unpaired_and_mismatch() {
    let definition = VoiceAgentFunctionTool {
        function: Function {
            name: "add".into(),
            parameters: json!({"type": "object", "properties": {"a": {"type": "number"}, "b": {"type": "number"}}}),
            description: None,
            strict: None,
            extra: Map::default(),
        },
        event_type: "function".into(),
        filler: Nullable::default(),
        timeout_ms: Nullable::default(),
        extra: Map::default(),
    };
    // unpaired declaration -> recoverable error event
    let event = match check_function_handlers(std::slice::from_ref(&definition), &[]) {
        Ok(Some(event)) => event,
        other => panic!("expected Ok(Some(event)), got {other:?}"),
    };
    assert_eq!(event.code, "function_handler_configuration_error");
    assert!(!event.fatal);
    assert!(event.message.contains("no local handler"));

    // matching handler -> None
    let handler = mistral_voice_agents::function_tool(
        "add",
        None,
        json!({"type": "object", "properties": {"a": {"type": "number"}, "b": {"type": "number"}}}),
        |_args| async move { Ok::<_, String>(json!(0)) },
    );
    let handler: std::sync::Arc<dyn mistral_voice_agents::FunctionHandler> =
        std::sync::Arc::new(handler);
    assert!(
        check_function_handlers(
            std::slice::from_ref(&definition),
            std::slice::from_ref(&handler)
        )
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"))
        .is_none()
    );

    // mismatching handler -> Configuration error
    let bad_handler = mistral_voice_agents::function_tool(
        "add",
        None,
        json!({"type": "object", "properties": {"a": {"type": "number"}}}),
        |_args| async move { Ok::<_, String>(json!(0)) },
    );
    let bad: std::sync::Arc<dyn mistral_voice_agents::FunctionHandler> =
        std::sync::Arc::new(bad_handler);
    let err = check_function_handlers(&[definition], &[bad])
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert!(matches!(
        err,
        mistral_voice_agents::VoiceAgentError::Configuration(_)
    ));
}

#[test]
fn pcm_buffer_and_mixer() {
    let mut buf = PcmBuffer::new();
    buf.push(&[1, 2, 3]);
    let taken = buf.take(5);
    assert_eq!(taken, vec![1, 2, 3, 0, 0], "zero-padded");
    // cap at ~1s
    let big = vec![7i16; 2 * 48_000];
    buf.push(&big);
    let taken = buf.take(48_000);
    assert_eq!(taken.len(), 48_000);
    assert!(
        taken.iter().all(|&s| s == 7),
        "capped at ~1s, keeps the tail"
    );

    let mut a = PcmBuffer::new();
    let mut b = PcmBuffer::new();
    a.push(&[i16::MAX, 100]);
    b.push(&[i16::MAX, 100]);
    let block = mixer_block_samples();
    let mut buffers = vec![a, b];
    let mixed = mix_block(&mut buffers, block);
    assert_eq!(mixed.len(), block * 2);
    // clipped at i16::MAX, not wrapped
    let first = i16::from_le_bytes([mixed[0], mixed[1]]);
    assert_eq!(first, i16::MAX);
}

#[test]
fn disconnect_reason_mapping() {
    assert_eq!(
        map_disconnect_reason("CLIENT_INITIATED"),
        TransportDisconnectReason::ClientClosed
    );
    assert_eq!(
        map_disconnect_reason("ROOM_DELETED"),
        TransportDisconnectReason::SessionEnded
    );
    assert_eq!(
        map_disconnect_reason("AGENT_ERROR"),
        TransportDisconnectReason::AgentError
    );
    assert_eq!(
        map_disconnect_reason("SIGNAL_CLOSE"),
        TransportDisconnectReason::NetworkFailure
    );
    assert_eq!(
        map_disconnect_reason("SOMETHING_ELSE"),
        TransportDisconnectReason::Unknown
    );
}

#[test]
fn connect_error_messages() {
    assert_eq!(
        client_error_status("... client error: 401 Unauthorized ..."),
        Some(401)
    );
    assert_eq!(client_error_status("no status here"), None);
    let msg = connect_error_message("s1", "client error: 401 Unauthorized - token is expired");
    assert!(msg.contains("token expired"), "{msg}");
    let msg = connect_error_message("s1", "client error: 404 Not Found");
    assert!(msg.contains("has ended"), "{msg}");
    let msg = connect_error_message("s1", "client error: 401 Unauthorized - bad claims");
    assert!(msg.contains("rejected its participant token"), "{msg}");
    let msg = connect_error_message("s1", "connection refused");
    assert!(msg.contains("Failed to connect"), "{msg}");
}

#[test]
fn secure_url_guard() {
    assert!(is_loopback_host("localhost"));
    assert!(is_loopback_host("127.0.0.1"));
    assert!(is_loopback_host("::1"));
    assert!(!is_loopback_host("example.com"));
    assert!(!is_loopback_host("10.0.0.1"));

    assert!(require_secure_url("https://api.mistral.ai", "https", "http", "base_url").is_ok());
    assert!(require_secure_url("http://localhost:8080", "https", "http", "base_url").is_ok());
    assert!(require_secure_url("http://127.0.0.1:9000", "https", "http", "base_url").is_ok());
    assert!(require_secure_url("http://example.com", "https", "http", "base_url").is_err());
    assert!(require_secure_url("api.mistral.ai", "https", "http", "base_url").is_err());
    assert!(require_secure_url("wss://livekit.example", "wss", "ws", "ws_url").is_ok());
    assert!(require_secure_url("ws://livekit.example", "wss", "ws", "ws_url").is_err());
    assert!(require_secure_url("ws://localhost:7880", "wss", "ws", "ws_url").is_ok());
}
