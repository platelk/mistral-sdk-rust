//! W10-4 wire-string hardening — full (`variant`, wire) pins for the 19
//! `wire_string!` literal tables of `mistral-workflows` (dispatch:
//! director-core question `question:w10-4-dispatch-confirm`, plan unit
//! `w10-4-wire-literal-hardening`; survey note
//! `survey:w10-4-wire-literal-tables`; option (a), one test-only PR, zero src
//! changes). The `WebhookProvider` `google_pubsub` gap noted at w10-4
//! delivery was closed by the w10-5 src slice (plan answer
//! `answer:w10-5-parity-gaps-webhooks-voice`): all 12 upstream literals
//! are now pinned.
//!
//! Every pin table is generated mechanically from the crate source (no hand
//! transcription) and each wire-literal set is cross-checked per `Literal`
//! block against upstream `src/mistralai/client/models/` @ `b53a00c8`
//! (exact set match, verified 2026-12-26; re-verify on any upstream sync).
//!
//! Each table pins every (`variant`, wire) pair three ways — `as_str()`,
//! `serde` serialize, `serde` deserialize — plus the `Unknown` fallback
//! round-trip. Where upstream keeps unrecognized values (`UnrecognizedStr`)
//! the fallback mirrors it; where upstream is a closed `Literal[...]` the
//! fallback is a Rust-side lenient-behavior pin (house policy) and is labelled
//! as such. Deterministic: pure `serde` round-trips, no sleeps, no network.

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

use mistral_workflows::control_plane::{
    DeploymentStatus, WorkflowExecutionStatus, WorkflowOrder, WorkflowType,
};
use mistral_workflows::deployments::{
    DeploymentLogType, DeploymentOrderBy, LocationType, WorkerStatus,
};
use mistral_workflows::executions::{EventSource, LogOrder};
use mistral_workflows::runs_events::{EventScope, RunSortBy, WorkflowEventType};
use mistral_workflows::triggers::{OwnerType as TriggersOwnerType, TriggerState};
use mistral_workflows::webhooks::{
    OwnerType as WebhooksOwnerType, SignatureEncoding, SignatureHashAlgorithm, WebhookProvider,
};

/// Every (`variant`, wire) pair of `EventSource` (`mistral_workflows::executions`), in
/// crate-source order (`executions/types.rs:69`).
/// Wire-literal set cross-checked against upstream `eventsource.py`
/// (`EventSource`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const EVENT_SOURCE_CASES: [(EventSource, &str); 3] = [
    (EventSource::Database, "DATABASE"),
    (EventSource::Live, "LIVE"),
    (EventSource::Hybrid, "HYBRID"),
];

#[test]
fn event_source_pins_round_trip() {
    assert_eq!(
        EVENT_SOURCE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in EVENT_SOURCE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<EventSource>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<EventSource>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, EventSource::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `LogOrder` (`mistral_workflows::executions`), in
/// crate-source order (`executions/types.rs:87`).
/// Wire-literal set cross-checked against upstream `get_deployment_logsop.py`
/// (`GetDeploymentLogsOrder`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const LOG_ORDER_CASES: [(LogOrder, &str); 2] = [(LogOrder::Asc, "asc"), (LogOrder::Desc, "desc")];

#[test]
fn log_order_pins_round_trip() {
    assert_eq!(
        LOG_ORDER_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in LOG_ORDER_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<LogOrder>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ASC", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<LogOrder>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, LogOrder::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `RunSortBy` (`mistral_workflows::runs_events`), in
/// crate-source order (`runs_events/types.rs:64`).
/// Wire-literal set cross-checked against upstream `list_runs_v1_workflows_runs_getop.py`
/// (`SortBy`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const RUN_SORT_BY_CASES: [(RunSortBy, &str); 2] = [
    (RunSortBy::StartTime, "start_time"),
    (RunSortBy::EndTime, "end_time"),
];

#[test]
fn run_sort_by_pins_round_trip() {
    assert_eq!(
        RUN_SORT_BY_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in RUN_SORT_BY_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<RunSortBy>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["START_TIME", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<RunSortBy>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, RunSortBy::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `EventScope` (`mistral_workflows::runs_events`), in
/// crate-source order (`runs_events/types.rs:80`).
/// Wire-literal set cross-checked against upstream `get_stream_events_v1_workflows_events_stream_getop.py`
/// (`Scope`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const EVENT_SCOPE_CASES: [(EventScope, &str); 3] = [
    (EventScope::Activity, "activity"),
    (EventScope::Workflow, "workflow"),
    (EventScope::All, "*"),
];

#[test]
fn event_scope_pins_round_trip() {
    assert_eq!(
        EVENT_SCOPE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in EVENT_SCOPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<EventScope>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ACTIVITY", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<EventScope>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, EventScope::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WorkflowEventType` (`mistral_workflows::runs_events`), in
/// crate-source order (`runs_events/types.rs:128`).
/// Wire-literal set cross-checked against upstream `workfloweventtype.py`
/// (`WorkflowEventType`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const WORKFLOW_EVENT_TYPE_CASES: [(WorkflowEventType, &str); 17] = [
    (
        WorkflowEventType::WorkflowExecutionStarted,
        "WORKFLOW_EXECUTION_STARTED",
    ),
    (
        WorkflowEventType::WorkflowExecutionCompleted,
        "WORKFLOW_EXECUTION_COMPLETED",
    ),
    (
        WorkflowEventType::WorkflowExecutionFailed,
        "WORKFLOW_EXECUTION_FAILED",
    ),
    (
        WorkflowEventType::WorkflowExecutionCanceled,
        "WORKFLOW_EXECUTION_CANCELED",
    ),
    (
        WorkflowEventType::WorkflowExecutionContinuedAsNew,
        "WORKFLOW_EXECUTION_CONTINUED_AS_NEW",
    ),
    (
        WorkflowEventType::WorkflowTaskTimedOut,
        "WORKFLOW_TASK_TIMED_OUT",
    ),
    (
        WorkflowEventType::WorkflowTaskFailed,
        "WORKFLOW_TASK_FAILED",
    ),
    (WorkflowEventType::CustomTaskStarted, "CUSTOM_TASK_STARTED"),
    (
        WorkflowEventType::CustomTaskInProgress,
        "CUSTOM_TASK_IN_PROGRESS",
    ),
    (
        WorkflowEventType::CustomTaskCompleted,
        "CUSTOM_TASK_COMPLETED",
    ),
    (WorkflowEventType::CustomTaskFailed, "CUSTOM_TASK_FAILED"),
    (
        WorkflowEventType::CustomTaskTimedOut,
        "CUSTOM_TASK_TIMED_OUT",
    ),
    (
        WorkflowEventType::CustomTaskCanceled,
        "CUSTOM_TASK_CANCELED",
    ),
    (
        WorkflowEventType::ActivityTaskStarted,
        "ACTIVITY_TASK_STARTED",
    ),
    (
        WorkflowEventType::ActivityTaskCompleted,
        "ACTIVITY_TASK_COMPLETED",
    ),
    (
        WorkflowEventType::ActivityTaskRetrying,
        "ACTIVITY_TASK_RETRYING",
    ),
    (
        WorkflowEventType::ActivityTaskFailed,
        "ACTIVITY_TASK_FAILED",
    ),
];

#[test]
fn workflow_event_type_pins_round_trip() {
    assert_eq!(
        WORKFLOW_EVENT_TYPE_CASES.len(),
        17,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WORKFLOW_EVENT_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WorkflowEventType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<WorkflowEventType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WorkflowEventType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WebhooksOwnerType` (`mistral_workflows::webhooks`), in
/// crate-source order (`webhooks/types.rs:60`).
/// Wire-literal set cross-checked against upstream `triggersownertype.py`
/// (`TriggersOwnerType`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const WEBHOOKS_OWNER_TYPE_CASES: [(WebhooksOwnerType, &str); 2] = [
    (WebhooksOwnerType::Workspace, "workspace"),
    (WebhooksOwnerType::User, "user"),
];

#[test]
fn webhooks_owner_type_pins_round_trip() {
    assert_eq!(
        WEBHOOKS_OWNER_TYPE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WEBHOOKS_OWNER_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WebhooksOwnerType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["WORKSPACE", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<WebhooksOwnerType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WebhooksOwnerType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WebhookProvider` (`mistral_workflows::webhooks`), in
/// crate-source order (`webhooks/types.rs:93`).
/// Wire-literal set cross-checked against upstream `webhookprovider.py`
/// (`WebhookProvider`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const WEBHOOK_PROVIDER_CASES: [(WebhookProvider, &str); 12] = [
    (WebhookProvider::Slack, "slack"),
    (WebhookProvider::Github, "github"),
    (WebhookProvider::Notion, "notion"),
    (WebhookProvider::Lucca, "lucca"),
    (WebhookProvider::Linear, "linear"),
    (WebhookProvider::Microsoft, "microsoft"),
    (WebhookProvider::Ashby, "ashby"),
    (WebhookProvider::Whatsapp, "whatsapp"),
    (WebhookProvider::Rootly, "rootly"),
    (WebhookProvider::GooglePubsub, "google_pubsub"),
    (WebhookProvider::Gitlab, "gitlab"),
    (WebhookProvider::Custom, "custom"),
];

#[test]
fn webhook_provider_pins_round_trip() {
    assert_eq!(
        WEBHOOK_PROVIDER_CASES.len(),
        12,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WEBHOOK_PROVIDER_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WebhookProvider>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SLACK", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<WebhookProvider>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WebhookProvider::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SignatureHashAlgorithm` (`mistral_workflows::webhooks`), in
/// crate-source order (`webhooks/types.rs:121`).
/// Wire-literal set cross-checked against upstream `webhooksignaturehashalgorithm.py`
/// (`WebhookSignatureHashAlgorithm`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const SIGNATURE_HASH_ALGORITHM_CASES: [(SignatureHashAlgorithm, &str); 2] = [
    (SignatureHashAlgorithm::Sha256, "sha256"),
    (SignatureHashAlgorithm::Sha1, "sha1"),
];

#[test]
fn signature_hash_algorithm_pins_round_trip() {
    assert_eq!(
        SIGNATURE_HASH_ALGORITHM_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SIGNATURE_HASH_ALGORITHM_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SignatureHashAlgorithm>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHA256", "__w10_4_unknown_probe__", ""] {
        let parsed =
            serde_json::from_str::<SignatureHashAlgorithm>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SignatureHashAlgorithm::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SignatureEncoding` (`mistral_workflows::webhooks`), in
/// crate-source order (`webhooks/types.rs:134`).
/// Wire-literal set cross-checked against upstream `webhooksignatureencoding.py`
/// (`WebhookSignatureEncoding`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const SIGNATURE_ENCODING_CASES: [(SignatureEncoding, &str); 2] = [
    (SignatureEncoding::Hex, "hex"),
    (SignatureEncoding::Base64, "base64"),
];

#[test]
fn signature_encoding_pins_round_trip() {
    assert_eq!(
        SIGNATURE_ENCODING_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SIGNATURE_ENCODING_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SignatureEncoding>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["HEX", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SignatureEncoding>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SignatureEncoding::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `LocationType` (`mistral_workflows::deployments`), in
/// crate-source order (`deployments/types.rs:69`).
/// Wire-literal set cross-checked against upstream `locationtype.py`
/// (`LocationType`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const LOCATION_TYPE_CASES: [(LocationType, &str); 3] = [
    (LocationType::Local, "local"),
    (LocationType::K8s, "k8s"),
    (LocationType::Managed, "managed"),
];

#[test]
fn location_type_pins_round_trip() {
    assert_eq!(
        LOCATION_TYPE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in LOCATION_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<LocationType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["LOCAL", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<LocationType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, LocationType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `DeploymentOrderBy` (`mistral_workflows::deployments`), in
/// crate-source order (`deployments/types.rs:87`).
/// Wire-literal set cross-checked against upstream `list_deployments_v1_workflows_deployments_getop.py`
/// (`ListDeploymentsV1WorkflowsDeploymentsGetOrderBy`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const DEPLOYMENT_ORDER_BY_CASES: [(DeploymentOrderBy, &str); 2] = [
    (DeploymentOrderBy::UpdatedAt, "updated_at"),
    (DeploymentOrderBy::CreatedAt, "created_at"),
];

#[test]
fn deployment_order_by_pins_round_trip() {
    assert_eq!(
        DEPLOYMENT_ORDER_BY_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in DEPLOYMENT_ORDER_BY_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<DeploymentOrderBy>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["UPDATED_AT", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<DeploymentOrderBy>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, DeploymentOrderBy::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WorkerStatus` (`mistral_workflows::deployments`), in
/// crate-source order (`deployments/types.rs:104`).
/// Wire-literal set cross-checked against upstream `list_deployment_workers_v1_workflows_deployments_name_workers_getop.py`
/// (`WorkerStatus`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const WORKER_STATUS_CASES: [(WorkerStatus, &str); 2] = [
    (WorkerStatus::Active, "active"),
    (WorkerStatus::Inactive, "inactive"),
];

#[test]
fn worker_status_pins_round_trip() {
    assert_eq!(
        WORKER_STATUS_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WORKER_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WorkerStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ACTIVE", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<WorkerStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WorkerStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `DeploymentLogType` (`mistral_workflows::deployments`), in
/// crate-source order (`deployments/types.rs:117`).
/// Wire-literal set cross-checked against upstream `deploymentlogtype.py`
/// (`DeploymentLogType`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const DEPLOYMENT_LOG_TYPE_CASES: [(DeploymentLogType, &str); 2] = [
    (DeploymentLogType::Build, "build"),
    (DeploymentLogType::Runtime, "runtime"),
];

#[test]
fn deployment_log_type_pins_round_trip() {
    assert_eq!(
        DEPLOYMENT_LOG_TYPE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in DEPLOYMENT_LOG_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<DeploymentLogType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["BUILD", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<DeploymentLogType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, DeploymentLogType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WorkflowType` (`mistral_workflows::control_plane`), in
/// crate-source order (`control_plane/types.rs:59`).
/// Wire-literal set cross-checked against upstream `workflowtype.py`
/// (`WorkflowType`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const WORKFLOW_TYPE_CASES: [(WorkflowType, &str); 1] = [(WorkflowType::Code, "code")];

#[test]
fn workflow_type_pins_round_trip() {
    assert_eq!(
        WORKFLOW_TYPE_CASES.len(),
        1,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WORKFLOW_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WorkflowType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["CODE", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<WorkflowType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WorkflowType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WorkflowExecutionStatus` (`mistral_workflows::control_plane`), in
/// crate-source order (`control_plane/types.rs:84`).
/// Wire-literal set cross-checked against upstream `workflowexecutionstatus.py`
/// (`WorkflowExecutionStatus`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const WORKFLOW_EXECUTION_STATUS_CASES: [(WorkflowExecutionStatus, &str); 8] = [
    (WorkflowExecutionStatus::Running, "RUNNING"),
    (WorkflowExecutionStatus::Completed, "COMPLETED"),
    (WorkflowExecutionStatus::Failed, "FAILED"),
    (WorkflowExecutionStatus::Canceled, "CANCELED"),
    (WorkflowExecutionStatus::Terminated, "TERMINATED"),
    (WorkflowExecutionStatus::ContinuedAsNew, "CONTINUED_AS_NEW"),
    (WorkflowExecutionStatus::TimedOut, "TIMED_OUT"),
    (
        WorkflowExecutionStatus::RetryingAfterError,
        "RETRYING_AFTER_ERROR",
    ),
];

#[test]
fn workflow_execution_status_pins_round_trip() {
    assert_eq!(
        WORKFLOW_EXECUTION_STATUS_CASES.len(),
        8,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WORKFLOW_EXECUTION_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WorkflowExecutionStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["__w10_4_unknown_probe__", ""] {
        let parsed =
            serde_json::from_str::<WorkflowExecutionStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WorkflowExecutionStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `DeploymentStatus` (`mistral_workflows::control_plane`), in
/// crate-source order (`control_plane/types.rs:105`).
/// Wire-literal set cross-checked against upstream `get_workflows_v1_workflows_getop.py`
/// (`DeploymentStatus`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const DEPLOYMENT_STATUS_CASES: [(DeploymentStatus, &str); 2] = [
    (DeploymentStatus::Active, "active"),
    (DeploymentStatus::Inactive, "inactive"),
];

#[test]
fn deployment_status_pins_round_trip() {
    assert_eq!(
        DEPLOYMENT_STATUS_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in DEPLOYMENT_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<DeploymentStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ACTIVE", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<DeploymentStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, DeploymentStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `WorkflowOrder` (`mistral_workflows::control_plane`), in
/// crate-source order (`control_plane/types.rs:122`).
/// Wire-literal set cross-checked against upstream `get_deployment_logsop.py`
/// (`GetDeploymentLogsOrder`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these literals as a closed set.
const WORKFLOW_ORDER_CASES: [(WorkflowOrder, &str); 2] =
    [(WorkflowOrder::Asc, "asc"), (WorkflowOrder::Desc, "desc")];

#[test]
fn workflow_order_pins_round_trip() {
    assert_eq!(
        WORKFLOW_ORDER_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in WORKFLOW_ORDER_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<WorkflowOrder>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ASC", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<WorkflowOrder>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, WorkflowOrder::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `TriggersOwnerType` (`mistral_workflows::triggers`), in
/// crate-source order (`triggers/types.rs:60`).
/// Wire-literal set cross-checked against upstream `triggersownertype.py`
/// (`TriggersOwnerType`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const TRIGGERS_OWNER_TYPE_CASES: [(TriggersOwnerType, &str); 2] = [
    (TriggersOwnerType::Workspace, "workspace"),
    (TriggersOwnerType::User, "user"),
];

#[test]
fn triggers_owner_type_pins_round_trip() {
    assert_eq!(
        TRIGGERS_OWNER_TYPE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TRIGGERS_OWNER_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<TriggersOwnerType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["WORKSPACE", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<TriggersOwnerType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, TriggersOwnerType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `TriggerState` (`mistral_workflows::triggers`), in
/// crate-source order (`triggers/types.rs:77`).
/// Wire-literal set cross-checked against upstream `triggerstate.py`
/// (`TriggerState`) @ `b53a00c8` — exact literal-set match,
/// verified 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const TRIGGER_STATE_CASES: [(TriggerState, &str); 4] = [
    (TriggerState::Active, "active"),
    (TriggerState::DeactivatedByUser, "deactivated_by_user"),
    (
        TriggerState::DeactivatedAfterRepeatedFailures,
        "deactivated_after_repeated_failures",
    ),
    (TriggerState::DeactivatedByMistral, "deactivated_by_mistral"),
];

#[test]
fn trigger_state_pins_round_trip() {
    assert_eq!(
        TRIGGER_STATE_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TRIGGER_STATE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<TriggerState>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ACTIVE", "__w10_4_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<TriggerState>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, TriggerState::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}
