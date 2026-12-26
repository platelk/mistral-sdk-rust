//! W10-2 slice 2 (misc cluster) contract tests — triggers `state`
//! (`TriggerState` incl. `deactivated_by_mistral`), webhooks
//! `provider=gitlab`, and workflow stream error fields
//! (`ExecutionLogStreamData::Error`, `RunHistoryStreamFrame::stream_error`),
//! per the Option A ruling (plan note seq 90255 / slice plan seq 90260) vs
//! upstream `b53a00c8`.
//!
//! Deterministic: pure serde wire round-trips, no network, no sleeps.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use mistral_workflows::executions::ExecutionLogStreamData;
use mistral_workflows::runs_events::RunHistoryStreamFrame;
use mistral_workflows::triggers::{Trigger, TriggerState};
use mistral_workflows::webhooks::WebhookProvider;
use serde_json::json;

#[test]
fn trigger_state_wire_strings_round_trip() {
    let cases = [
        (TriggerState::Active, "active"),
        (TriggerState::DeactivatedByUser, "deactivated_by_user"),
        (
            TriggerState::DeactivatedAfterRepeatedFailures,
            "deactivated_after_repeated_failures",
        ),
        (TriggerState::DeactivatedByMistral, "deactivated_by_mistral"),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        let back: TriggerState = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
        assert_eq!(back, variant);
    }
}

#[test]
fn trigger_state_unknown_value_preserved() {
    let back: TriggerState = serde_json::from_str("\"paused_by_ops\"").unwrap();
    assert_eq!(back, TriggerState::Unknown("paused_by_ops".to_string()));
    assert_eq!(back.as_str(), "paused_by_ops");
    assert_eq!(serde_json::to_string(&back).unwrap(), "\"paused_by_ops\"");
}

#[test]
fn trigger_decodes_and_encodes_state() {
    let body = json!({
        "id": "trg_1",
        "creator_id": "usr_1",
        "workspace_id": "ws_1",
        "organization_id": "org_1",
        "customer_id": "cus_1",
        "owner_type": "workspace",
        "handler": "workflow",
        "title": "t",
        "state": "deactivated_by_mistral",
    });
    let trigger: Trigger = serde_json::from_value(body).unwrap();
    assert_eq!(trigger.state, Some(TriggerState::DeactivatedByMistral));
    let encoded = serde_json::to_value(&trigger).unwrap();
    assert_eq!(encoded["state"], json!("deactivated_by_mistral"));

    // Absent state stays absent (skip_serializing_if), unknown state round-trips.
    let mut no_state = json!({
        "id": "trg_2",
        "handler": "workflow",
    });
    let trigger: Trigger = serde_json::from_value(no_state.clone()).unwrap();
    assert_eq!(trigger.state, None);
    assert!(
        serde_json::to_value(&trigger)
            .unwrap()
            .get("state")
            .is_none()
    );

    no_state["state"] = json!("deactivated_after_repeated_failures");
    let trigger: Trigger = serde_json::from_value(no_state).unwrap();
    assert_eq!(
        trigger.state,
        Some(TriggerState::DeactivatedAfterRepeatedFailures)
    );
}

#[test]
fn webhook_provider_gitlab_round_trip() {
    assert_eq!(WebhookProvider::Gitlab.as_str(), "gitlab");
    assert_eq!(
        serde_json::to_string(&WebhookProvider::Gitlab).unwrap(),
        "\"gitlab\""
    );
    let back: WebhookProvider = serde_json::from_str("\"gitlab\"").unwrap();
    assert_eq!(back, WebhookProvider::Gitlab);
}

#[test]
fn webhook_provider_unlisted_values_stay_unknown() {
    // w10-5 (plan answer `answer:w10-5-parity-gaps-webhooks-voice`, OPTION (a))
    // closed the `google_pubsub` gap: it is now a named variant and round-trips
    // as itself, no longer via Unknown.
    let back: WebhookProvider = serde_json::from_str("\"google_pubsub\"").unwrap();
    assert_eq!(back, WebhookProvider::GooglePubsub);
    assert_eq!(serde_json::to_string(&back).unwrap(), "\"google_pubsub\"");

    // Genuinely unlisted values still round-trip via Unknown.
    let unlisted: WebhookProvider = serde_json::from_str("\"__w10_2_probe__\"").unwrap();
    assert_eq!(
        unlisted,
        WebhookProvider::Unknown("__w10_2_probe__".to_string())
    );
    assert_eq!(
        serde_json::to_string(&unlisted).unwrap(),
        "\"__w10_2_probe__\""
    );
}

#[test]
fn execution_log_stream_error_frame_decodes() {
    // Upstream `StreamError` payload on the execution-logs stream:
    // `{"error": …, "reason": …}` must decode as the Error variant.
    let data: ExecutionLogStreamData =
        serde_json::from_value(json!({"error": "boom", "reason": "quota"})).unwrap();
    match &data {
        ExecutionLogStreamData::Error(err) => {
            assert_eq!(err.error.as_deref(), Some("boom"));
            assert_eq!(err.reason.as_deref(), Some("quota"));
        }
        other => panic!("expected Error, got {other:?}"),
    }

    // Detector order: error+reason wins over log keys; log records still
    // decode as Log; anything else stays Unknown.
    let log: ExecutionLogStreamData =
        serde_json::from_value(json!({"body": "hi", "severity_text": "INFO"})).unwrap();
    assert!(matches!(log, ExecutionLogStreamData::Log(_)));
    let unknown: ExecutionLogStreamData = serde_json::from_value(json!({"raw": 1})).unwrap();
    assert!(matches!(unknown, ExecutionLogStreamData::Unknown(_)));
}

#[test]
fn execution_log_stream_error_round_trips() {
    // Error payloads re-serialize unchanged, extra fields included.
    let wire = json!({"error": "boom", "reason": "quota", "extra_key": 1});
    let data: ExecutionLogStreamData = serde_json::from_value(wire.clone()).unwrap();
    assert!(matches!(data, ExecutionLogStreamData::Error(_)));
    assert_eq!(serde_json::to_value(&data).unwrap(), wire);
}

#[test]
fn run_history_frame_stream_error_accessor() {
    // Upstream keeps run-history `data` as a raw dict; the accessor types
    // the `StreamError` shape when present without changing the field type.
    let error_frame = RunHistoryStreamFrame {
        data: Some(json!({"error": "boom", "reason": "x"})),
        ..Default::default()
    };
    let err = error_frame.stream_error().expect("error frame");
    assert_eq!(err.error.as_deref(), Some("boom"));
    assert_eq!(err.reason.as_deref(), Some("x"));

    // History-event payloads, done frames, absent data, and partial or
    // null error/reason pairs all yield None.
    let history = RunHistoryStreamFrame {
        data: Some(json!({"event": {"type": "x"}})),
        ..Default::default()
    };
    assert!(history.stream_error().is_none());
    let done = RunHistoryStreamFrame::default();
    assert!(done.stream_error().is_none());
    let partial = RunHistoryStreamFrame {
        data: Some(json!({"error": "boom"})),
        ..Default::default()
    };
    assert!(partial.stream_error().is_none());
    let null_reason = RunHistoryStreamFrame {
        data: Some(json!({"error": "boom", "reason": null})),
        ..Default::default()
    };
    assert!(null_reason.stream_error().is_none());
}
