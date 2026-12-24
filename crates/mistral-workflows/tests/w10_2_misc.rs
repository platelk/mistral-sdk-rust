//! W10-2 slice 2 (misc cluster) contract tests — triggers `state`
//! (`TriggerState` incl. `deactivated_by_mistral`) and webhooks
//! `provider=gitlab`, per the Option A ruling (plan note seq 90255 /
//! slice plan seq 90260) vs upstream `b53a00c8`.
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
    // `google_pubsub` exists upstream but is NOT in the seq-90255 named
    // inventory — it must keep round-tripping via Unknown until its own ruling.
    let back: WebhookProvider = serde_json::from_str("\"google_pubsub\"").unwrap();
    assert_eq!(back, WebhookProvider::Unknown("google_pubsub".to_string()));
    assert_eq!(serde_json::to_string(&back).unwrap(), "\"google_pubsub\"");
}
