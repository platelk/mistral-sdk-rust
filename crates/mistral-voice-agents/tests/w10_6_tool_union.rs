//! W10-6 tool-union pins — the collision-free `mistral-api::audio_config`
//! re-exports at the `mistral-voice-agents` root (plan answer
//! `answer:w10-6-tool-union-placement`, seq 94242): `FunctionRequest`,
//! `VoiceAgentCustomConnector`, `VoiceAgentDocumentLibraryTool`,
//! `VoiceAgentFunctionToolRequest`, `VoiceAgentWebSearchTool`. The existing
//! `tools` port types stay untouched (zero downstream breakage).
//!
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
    FunctionRequest, ToolFiller as PortToolFiller, VoiceAgentCustomConnector,
    VoiceAgentDocumentLibraryTool, VoiceAgentFunctionToolRequest, VoiceAgentWebSearchTool,
};
use serde_json::json;

/// All five approved re-exports are reachable from the crate root and
/// round-trip their upstream wire shape.
#[test]
fn reexported_wire_models_round_trip_from_root() {
    let function_request: FunctionRequest =
        serde_json::from_value(json!({"name": "f", "parameters": {}})).unwrap();
    assert_eq!(function_request.name, "f");

    let connector: VoiceAgentCustomConnector =
        serde_json::from_value(json!({"type": "connector", "connector_id": "c-1"})).unwrap();
    assert_eq!(connector.connector_id, "c-1");

    let library: VoiceAgentDocumentLibraryTool =
        serde_json::from_value(json!({"type": "document_library", "library_ids": ["l1"]})).unwrap();
    assert_eq!(library.library_ids, vec!["l1".to_owned()]);

    let function_tool: VoiceAgentFunctionToolRequest = serde_json::from_value(json!({
        "type": "function",
        "function": {"name": "f", "parameters": {}},
        "timeout_ms": 5000
    }))
    .unwrap();
    assert_eq!(function_tool.timeout_ms, Nullable::Value(5000));

    let web_search: VoiceAgentWebSearchTool =
        serde_json::from_value(json!({"type": "web_search"})).unwrap();
    let serialized = serde_json::to_value(&web_search).unwrap();
    assert_eq!(serialized["type"], json!("web_search"));
}

/// The port-side `ToolFiller` of `tools.rs` is untouched: the same
/// open-union behaviour pinned in `w10_6_timeout_tree.rs`, distinct from
/// the wire union of `mistral_api::audio_config` (which is deliberately not
/// re-exported at the root).
#[test]
fn port_tool_filler_untouched() {
    let raw = json!({"type": "carrier_pigeon", "addr": 7});
    let parsed: PortToolFiller = serde_json::from_value(raw.clone()).unwrap();
    assert!(matches!(&parsed, PortToolFiller::Unknown(v) if v == &raw));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
    assert!(serde_json::from_value::<PortToolFiller>(json!({"text": "hi"})).is_err());
}
