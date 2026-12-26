//! W10-6 tool-union pins — the voice-agent tool wire models of
//! `mistral-api::audio_config`: the six tool shapes, the wire `ToolFiller`
//! open union, the response-side open union
//! `AudioAgentConfigurationResponseConfigTool`, the request-side closed
//! union `AudioAgentConfigurationRequestTool`, and the additive
//! `AudioAgentResponse::tools` accessor (plan answer
//! `answer:w10-6-tool-union-placement`, seq 94242; upstream `*tool*.py` /
//! `audioagentconfiguration*.py` @ `b53a00c8`).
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
use mistral_api::audio_agents::AudioAgentResponse;
use mistral_api::audio_config::{
    AudioAgentConfigurationRequestTool, AudioAgentConfigurationResponseConfigTool, Function,
    FunctionRequest, ToolConfiguration, ToolFiller, TransferCallTool, VoiceAgentCustomConnector,
    VoiceAgentFunctionTool, VoiceAgentFunctionToolRequest, VoiceAgentWebSearchTool,
};
use serde_json::json;

/// All six response-side tags decode to their variant and round-trip with
/// the canonical tag winning on serialize.
#[test]
fn response_union_six_tags_round_trip() {
    let cases = [
        (
            json!({"type": "connector", "connector_id": "c-1", "timeout_ms": 5000}),
            "connector",
        ),
        (
            json!({"type": "document_library", "library_ids": ["lib-1"]}),
            "document_library",
        ),
        (
            json!({"type": "function", "function": {"name": "f", "parameters": {}}}),
            "function",
        ),
        (json!({"type": "hang_up"}), "hang_up"),
        (
            json!({"type": "transfer_call", "destinations": [{"id": "t", "condition": "c", "destination": {"type": "phone", "number": "+1"}}]}),
            "transfer_call",
        ),
        (json!({"type": "web_search"}), "web_search"),
    ];
    for (raw, tag) in cases {
        let parsed: AudioAgentConfigurationResponseConfigTool =
            serde_json::from_value(raw).unwrap();
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["type"], json!(tag));
        let reparsed: AudioAgentConfigurationResponseConfigTool =
            serde_json::from_value(serialized).unwrap();
        assert_eq!(reparsed, parsed);
    }
    let connector: AudioAgentConfigurationResponseConfigTool =
        serde_json::from_value(json!({"type": "connector", "connector_id": "c-1"})).unwrap();
    assert!(matches!(
        &connector,
        AudioAgentConfigurationResponseConfigTool::Connector(_)
    ));
    let library: AudioAgentConfigurationResponseConfigTool =
        serde_json::from_value(json!({"type": "document_library", "library_ids": ["l"]})).unwrap();
    assert!(matches!(
        &library,
        AudioAgentConfigurationResponseConfigTool::DocumentLibrary(_)
    ));
    let function: AudioAgentConfigurationResponseConfigTool = serde_json::from_value(
        json!({"type": "function", "function": {"name": "f", "parameters": {}}}),
    )
    .unwrap();
    assert!(matches!(
        &function,
        AudioAgentConfigurationResponseConfigTool::Function(_)
    ));
    let hang_up: AudioAgentConfigurationResponseConfigTool =
        serde_json::from_value(json!({"type": "hang_up"})).unwrap();
    assert!(matches!(
        &hang_up,
        AudioAgentConfigurationResponseConfigTool::HangUp(_)
    ));
    let transfer: AudioAgentConfigurationResponseConfigTool = serde_json::from_value(json!({
        "type": "transfer_call",
        "destinations": [{"id": "t", "condition": "c", "destination": {"type": "phone"}}]
    }))
    .unwrap();
    assert!(matches!(
        &transfer,
        AudioAgentConfigurationResponseConfigTool::TransferCall(_)
    ));
    let web_search: AudioAgentConfigurationResponseConfigTool =
        serde_json::from_value(json!({"type": "web_search"})).unwrap();
    assert!(matches!(
        &web_search,
        AudioAgentConfigurationResponseConfigTool::WebSearch(_)
    ));
}

/// An unrecognized tag decodes to `Unknown` and the raw payload round-trips
/// byte-identical (upstream `Unknown...Tool.raw`).
#[test]
fn response_union_unknown_tag_preserves_raw() {
    let raw = json!({"type": "carrier_pigeon", "addr": {"loft": 7, "bands": ["a", "b"]}});
    let parsed: AudioAgentConfigurationResponseConfigTool =
        serde_json::from_value(raw.clone()).unwrap();
    assert!(matches!(
        &parsed,
        AudioAgentConfigurationResponseConfigTool::Unknown(v) if v == &raw
    ));
    assert_eq!(
        serde_json::to_value(&parsed).unwrap(),
        raw,
        "unknown payload must round-trip byte-identical"
    );
}

/// A missing or non-string tag is an error, like upstream's
/// `parse_open_union`.
#[test]
fn response_union_missing_or_non_string_tag_is_error() {
    assert!(
        serde_json::from_value::<AudioAgentConfigurationResponseConfigTool>(json!({
            "connector_id": "c"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<AudioAgentConfigurationResponseConfigTool>(json!({"type": 42}))
            .is_err()
    );
    assert!(
        serde_json::from_value::<AudioAgentConfigurationResponseConfigTool>(json!("hang_up"))
            .is_err()
    );
}

/// The request-side union is CLOSED: the six tags decode (the function
/// variant is the request twin) and an unrecognized tag is an error, like
/// upstream's `Field(discriminator="type")`.
#[test]
fn request_union_closed_six_tags_round_trip() {
    let cases = [
        (
            json!({"type": "connector", "connector_id": "c-1"}),
            "connector",
        ),
        (
            json!({"type": "document_library", "library_ids": ["lib-1"]}),
            "document_library",
        ),
        (
            json!({"type": "function", "function": {"name": "f", "parameters": {}}, "timeout_ms": 7000}),
            "function",
        ),
        (json!({"type": "hang_up"}), "hang_up"),
        (
            json!({"type": "transfer_call", "destinations": [{"id": "t", "condition": "c", "destination": {"type": "sip"}}]}),
            "transfer_call",
        ),
        (json!({"type": "web_search"}), "web_search"),
    ];
    for (raw, tag) in cases {
        let parsed: AudioAgentConfigurationRequestTool = serde_json::from_value(raw).unwrap();
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["type"], json!(tag));
        let reparsed: AudioAgentConfigurationRequestTool =
            serde_json::from_value(serialized).unwrap();
        assert_eq!(reparsed, parsed);
    }
    let function: AudioAgentConfigurationRequestTool = serde_json::from_value(json!({
        "type": "function",
        "function": {"name": "f", "parameters": {}},
        "timeout_ms": 7000
    }))
    .unwrap();
    match &function {
        AudioAgentConfigurationRequestTool::Function(tool) => {
            assert_eq!(tool.timeout_ms, Nullable::Value(7000));
            assert_eq!(tool.function.name, "f");
        }
        other => panic!("expected the Function request twin, got {other:?}"),
    }
}

/// An unrecognized or missing tag is a decode error on the closed
/// request-side union.
#[test]
fn request_union_unknown_tag_is_error() {
    assert!(
        serde_json::from_value::<AudioAgentConfigurationRequestTool>(json!({
            "type": "carrier_pigeon"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<AudioAgentConfigurationRequestTool>(json!({
            "function": {"name": "f", "parameters": {}}
        }))
        .is_err()
    );
}

/// `timeout_ms` sits on BOTH function-tool twins: value, explicit null and
/// absent all round-trip with the house `Nullable` semantics.
#[test]
fn timeout_ms_on_both_function_twins() {
    let response_tool: VoiceAgentFunctionTool = serde_json::from_value(json!({
        "function": {"name": "f", "parameters": {}},
        "timeout_ms": 5000
    }))
    .unwrap();
    assert_eq!(response_tool.timeout_ms, Nullable::Value(5000));

    let request_tool: VoiceAgentFunctionToolRequest = serde_json::from_value(json!({
        "function": {"name": "f", "parameters": {}},
        "timeout_ms": null
    }))
    .unwrap();
    assert_eq!(request_tool.timeout_ms, Nullable::Null);

    let absent: VoiceAgentFunctionToolRequest = serde_json::from_value(json!({
        "function": {"name": "f", "parameters": {}}
    }))
    .unwrap();
    assert_eq!(absent.timeout_ms, Nullable::Absent);
    let serialized = serde_json::to_value(&absent).unwrap();
    assert!(serialized.get("timeout_ms").is_none());
}

/// The wire `ToolFiller` open union: `static` / `generated` decode to their
/// variants, an unrecognized tag preserves the raw payload, a missing tag is
/// an error.
#[test]
fn wire_tool_filler_open_union() {
    let static_filler: ToolFiller =
        serde_json::from_value(json!({"type": "static", "text": "hi"})).unwrap();
    assert!(matches!(&static_filler, ToolFiller::Static(f) if f.text == "hi"));

    let generated: ToolFiller =
        serde_json::from_value(json!({"type": "generated", "instructions": "say hi"})).unwrap();
    assert!(
        matches!(&generated, ToolFiller::Generated(f) if f.instructions == Nullable::Value("say hi".to_owned()))
    );

    let raw = json!({"type": "hologram", "text": "hi"});
    let unknown: ToolFiller = serde_json::from_value(raw.clone()).unwrap();
    assert!(matches!(&unknown, ToolFiller::Unknown(v) if v == &raw));
    assert_eq!(serde_json::to_value(&unknown).unwrap(), raw);

    assert!(serde_json::from_value::<ToolFiller>(json!({"text": "hi"})).is_err());
}

/// The component models round-trip with unmodelled keys preserved in
/// `extra`.
#[test]
fn component_models_round_trip_with_extra() {
    let function: Function = serde_json::from_value(json!({
        "name": "f",
        "parameters": {"type": "object"},
        "description": "d",
        "strict": true,
        "x-extra": 1
    }))
    .unwrap();
    assert_eq!(function.name, "f");
    assert_eq!(function.extra.get("x-extra"), Some(&json!(1)));
    let serialized = serde_json::to_value(&function).unwrap();
    assert_eq!(serialized["x-extra"], json!(1));

    let request_function: FunctionRequest =
        serde_json::from_value(json!({"name": "f", "parameters": {}})).unwrap();
    assert_eq!(request_function.name, "f");

    let config: ToolConfiguration =
        serde_json::from_value(json!({"include": ["a"], "exclude": null})).unwrap();
    assert_eq!(config.include, Nullable::Value(vec!["a".to_owned()]));
    assert_eq!(config.exclude, Nullable::Null);
}

/// The deep trees outside the approved slice (`authorization`,
/// `TransferTarget.destination`) stay passthrough JSON and round-trip
/// unchanged.
#[test]
fn connector_and_transfer_passthrough_trees() {
    let connector: VoiceAgentCustomConnector = serde_json::from_value(json!({
        "type": "connector",
        "connector_id": "c-1",
        "timeout_ms": 30000,
        "authorization": {"type": "api-key", "key": "secret"},
        "tool_configuration": {"include": ["t1"]}
    }))
    .unwrap();
    assert_eq!(connector.connector_id, "c-1");
    assert_eq!(connector.timeout_ms, Nullable::Value(30000));
    assert!(
        matches!(&connector.authorization, Nullable::Value(v) if v["type"] == json!("api-key"))
    );
    let serialized = serde_json::to_value(&connector).unwrap();
    assert_eq!(serialized["authorization"]["type"], json!("api-key"));

    let transfer: TransferCallTool = serde_json::from_value(json!({
        "type": "transfer_call",
        "destinations": [{"id": "t1", "condition": "always", "destination": {"type": "sip", "uri": "sip:x"}}]
    }))
    .unwrap();
    assert_eq!(transfer.destinations.len(), 1);
    assert_eq!(transfer.destinations[0].destination["type"], json!("sip"));
    let serialized = serde_json::to_value(&transfer).unwrap();
    assert_eq!(
        serialized["destinations"][0]["destination"]["uri"],
        json!("sip:x")
    );
}

/// A tool's `filler` field decodes as the wire open union and round-trips.
#[test]
fn tool_filler_field_round_trip() {
    let tool: VoiceAgentWebSearchTool = serde_json::from_value(json!({
        "type": "web_search",
        "filler": {"type": "static", "text": "searching"}
    }))
    .unwrap();
    assert!(
        matches!(&tool.filler, Nullable::Value(ToolFiller::Static(f)) if f.text == "searching")
    );
    let serialized = serde_json::to_value(&tool).unwrap();
    assert_eq!(serialized["filler"]["text"], json!("searching"));
}

/// The additive `AudioAgentResponse::tools` accessor decodes the
/// passthrough `configuration.tools` and stays lenient (`None`) on absent
/// or garbage input.
#[test]
fn response_tools_accessor_decodes_configuration_tools() {
    let response = AudioAgentResponse {
        configuration: Nullable::Value(json!({
            "tools": [
                {"type": "hang_up"},
                {"type": "web_search", "filler": {"type": "static", "text": "s"}}
            ]
        })),
        ..AudioAgentResponse::default()
    };
    let tools = response.tools().unwrap();
    assert_eq!(tools.len(), 2);
    assert!(matches!(
        &tools[0],
        AudioAgentConfigurationResponseConfigTool::HangUp(_)
    ));
    assert!(matches!(
        &tools[1],
        AudioAgentConfigurationResponseConfigTool::WebSearch(_)
    ));

    let absent = AudioAgentResponse::default();
    assert!(absent.tools().is_none());
    let garbage = AudioAgentResponse {
        configuration: Nullable::Value(json!({"tools": "not-a-list"})),
        ..AudioAgentResponse::default()
    };
    assert!(garbage.tools().is_none());
}
