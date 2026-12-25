//! W10-2 slice 3 test hardening — grown stub contract coverage for the
//! observability error surface (dispatch: director-core plan note seq 92700,
//! Kevin overnight mandate req 897b8dda; plan unit
//! `w10-2-slice3-test-hardening`).
//!
//! Complements `w10_2_slice3.rs`: pins all 65 `ObservabilityErrorCode`
//! (variant, wire) pairs — cross-checked verbatim against upstream
//! `src/mistralai/client/models/observabilityerrorcode.py` @ `b53a00c8`
//! (65/65 literal set match, verified 2026-12-25) — plus the lenient-decoding
//! edge cases of the nested `{"detail": {"message": …, "error_code": …}}`
//! error body on `Error::observability_code()` / `observability_message()`.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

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

use std::time::Duration;

use mistral_api::{ApiKey, Client, Error, ObservabilityErrorCode, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

fn test_client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

/// Every (`variant`, wire literal) pair of the open enum, in upstream order.
/// Cross-checked verbatim against upstream `observabilityerrorcode.py`
/// @ `b53a00c8`: 65 literals, exact set match with the Rust enum
/// (verified 2026-12-25; re-verify on any upstream sync).
#[allow(clippy::too_many_lines, reason = "the pin table is the test")]
const CASES: [(ObservabilityErrorCode, &str); 65] = [
    (ObservabilityErrorCode::UnknownError, "UNKNOWN_ERROR"),
    (ObservabilityErrorCode::ValidationError, "VALIDATION_ERROR"),
    (ObservabilityErrorCode::AuthForbidden, "AUTH_FORBIDDEN"),
    (
        ObservabilityErrorCode::AuthForbiddenNotWorkspaceAdmin,
        "AUTH_FORBIDDEN_NOT_WORKSPACE_ADMIN",
    ),
    (
        ObservabilityErrorCode::AuthForbiddenWorkspaceNotFound,
        "AUTH_FORBIDDEN_WORKSPACE_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::AuthForbiddenRoleNotFound,
        "AUTH_FORBIDDEN_ROLE_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::AuthUnauthorized,
        "AUTH_UNAUTHORIZED",
    ),
    (
        ObservabilityErrorCode::FeatureNotSupported,
        "FEATURE_NOT_SUPPORTED",
    ),
    (
        ObservabilityErrorCode::FieldsBadRequest,
        "FIELDS_BAD_REQUEST",
    ),
    (
        ObservabilityErrorCode::SearchBadRequest,
        "SEARCH_BAD_REQUEST",
    ),
    (ObservabilityErrorCode::DatabaseError, "DATABASE_ERROR"),
    (ObservabilityErrorCode::DatabaseTimeout, "DATABASE_TIMEOUT"),
    (
        ObservabilityErrorCode::DatabaseUnavailable,
        "DATABASE_UNAVAILABLE",
    ),
    (
        ObservabilityErrorCode::DatabaseQueryError,
        "DATABASE_QUERY_ERROR",
    ),
    (
        ObservabilityErrorCode::SearchFilterToSqlConversionError,
        "SEARCH_FILTER_TO_SQL_CONVERSION_ERROR",
    ),
    (
        ObservabilityErrorCode::JudgeConversationFormatError,
        "JUDGE_CONVERSATION_FORMAT_ERROR",
    ),
    (
        ObservabilityErrorCode::JudgeMistralApiError,
        "JUDGE_MISTRAL_API_ERROR",
    ),
    (
        ObservabilityErrorCode::JudgeMistralApiTimeout,
        "JUDGE_MISTRAL_API_TIMEOUT",
    ),
    (
        ObservabilityErrorCode::JudgeNameAlreadyExists,
        "JUDGE_NAME_ALREADY_EXISTS",
    ),
    (ObservabilityErrorCode::JudgeNotFound, "JUDGE_NOT_FOUND"),
    (
        ObservabilityErrorCode::JudgeDidNotChange,
        "JUDGE_DID_NOT_CHANGE",
    ),
    (
        ObservabilityErrorCode::JudgeWritesFrozen,
        "JUDGE_WRITES_FROZEN",
    ),
    (ObservabilityErrorCode::DatasetNotFound, "DATASET_NOT_FOUND"),
    (
        ObservabilityErrorCode::DatasetTaskNotFound,
        "DATASET_TASK_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::DatasetRecordNotFound,
        "DATASET_RECORD_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::DatasetRecordIdConflict,
        "DATASET_RECORD_ID_CONFLICT",
    ),
    (
        ObservabilityErrorCode::DatasetRecordFormatError,
        "DATASET_RECORD_FORMAT_ERROR",
    ),
    (ObservabilityErrorCode::AgentNotFound, "AGENT_NOT_FOUND"),
    (
        ObservabilityErrorCode::AgentMistralApiError,
        "AGENT_MISTRAL_API_ERROR",
    ),
    (
        ObservabilityErrorCode::EvaluationNotFound,
        "EVALUATION_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::EvaluationCurrentlyRunning,
        "EVALUATION_CURRENTLY_RUNNING",
    ),
    (
        ObservabilityErrorCode::EvaluationRecordNotFound,
        "EVALUATION_RECORD_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::EvaluationRunNotFound,
        "EVALUATION_RUN_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::EvaluationRunTransitionIsInvalid,
        "EVALUATION_RUN_TRANSITION_IS_INVALID",
    ),
    (
        ObservabilityErrorCode::EvaluationRunTransitionIsRunningAlready,
        "EVALUATION_RUN_TRANSITION_IS_RUNNING_ALREADY",
    ),
    (
        ObservabilityErrorCode::EvaluationRunTransitionError,
        "EVALUATION_RUN_TRANSITION_ERROR",
    ),
    (
        ObservabilityErrorCode::EvaluationRunOutputRecordConflict,
        "EVALUATION_RUN_OUTPUT_RECORD_CONFLICT",
    ),
    (
        ObservabilityErrorCode::EvaluationRunInputRecordConflict,
        "EVALUATION_RUN_INPUT_RECORD_CONFLICT",
    ),
    (ObservabilityErrorCode::TemplateError, "TEMPLATE_ERROR"),
    (
        ObservabilityErrorCode::TemplateSyntaxError,
        "TEMPLATE_SYNTAX_ERROR",
    ),
    (ObservabilityErrorCode::ProjectNotFound, "PROJECT_NOT_FOUND"),
    (
        ObservabilityErrorCode::ProjectNameAlreadyExists,
        "PROJECT_NAME_ALREADY_EXISTS",
    ),
    (
        ObservabilityErrorCode::PipelineConfigNotFound,
        "PIPELINE_CONFIG_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::PipelineConfigAlreadyExists,
        "PIPELINE_CONFIG_ALREADY_EXISTS",
    ),
    (
        ObservabilityErrorCode::DestinationNotFound,
        "DESTINATION_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::DestinationAlreadyExists,
        "DESTINATION_ALREADY_EXISTS",
    ),
    (
        ObservabilityErrorCode::WorkspaceNotFound,
        "WORKSPACE_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::PipelineNotFound,
        "PIPELINE_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::PipelineAlreadyExists,
        "PIPELINE_ALREADY_EXISTS",
    ),
    (ObservabilityErrorCode::ScorerNotFound, "SCORER_NOT_FOUND"),
    (
        ObservabilityErrorCode::ScorerAlreadyExists,
        "SCORER_ALREADY_EXISTS",
    ),
    (ObservabilityErrorCode::ScorerInUse, "SCORER_IN_USE"),
    (
        ObservabilityErrorCode::ScorerConfigKindMismatch,
        "SCORER_CONFIG_KIND_MISMATCH",
    ),
    (
        ObservabilityErrorCode::ScorerTemplateNotFound,
        "SCORER_TEMPLATE_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::EvaluationNameAlreadyExists,
        "EVALUATION_NAME_ALREADY_EXISTS",
    ),
    (
        ObservabilityErrorCode::EvaluationRunNotInEvaluation,
        "EVALUATION_RUN_NOT_IN_EVALUATION",
    ),
    (
        ObservabilityErrorCode::ComparisonWorkLimitExceeded,
        "COMPARISON_WORK_LIMIT_EXCEEDED",
    ),
    (
        ObservabilityErrorCode::ComparisonRunsChanged,
        "COMPARISON_RUNS_CHANGED",
    ),
    (
        ObservabilityErrorCode::OptimizationNotFound,
        "OPTIMIZATION_NOT_FOUND",
    ),
    (
        ObservabilityErrorCode::OptimizationTrialKeyAlreadyExists,
        "OPTIMIZATION_TRIAL_KEY_ALREADY_EXISTS",
    ),
    (
        ObservabilityErrorCode::OptimizationTrialObservationAlreadyExists,
        "OPTIMIZATION_TRIAL_OBSERVATION_ALREADY_EXISTS",
    ),
    (
        ObservabilityErrorCode::TracesFilterQueryParseError,
        "TRACES_FILTER_QUERY_PARSE_ERROR",
    ),
    (ObservabilityErrorCode::TraceNotFound, "TRACE_NOT_FOUND"),
    (ObservabilityErrorCode::SpanNotFound, "SPAN_NOT_FOUND"),
    (ObservabilityErrorCode::OcsfNotEnabled, "OCSF_NOT_ENABLED"),
];

#[test]
fn all_65_literals_round_trip_verbatim() {
    assert_eq!(CASES.len(), 65, "the pin table must cover the whole enum");
    for (variant, wire) in CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ObservabilityErrorCode>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
}

#[test]
fn unknown_fallback_is_exact_match_and_round_trips() {
    // The open-enum fallback is an exact, case-sensitive match (upstream
    // `UnrecognizedStr`): any other string — lowercase, empty, padded —
    // lands in `Unknown` and serializes back unchanged.
    for wire in [
        "dataset_not_found",
        "",
        " Dataset_Not_Found",
        "UNKNOWN_ERROR ",
    ] {
        let parsed =
            serde_json::from_str::<ObservabilityErrorCode>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ObservabilityErrorCode::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Lenient-decoding edge cases of the nested observability error body on the
/// `Error::Api`-scoped accessors (upstream `ObservabilityErrorData`): extra
/// fields are ignored, a wrong-typed `error_code` fails only the code parse
/// (the message still decodes — the two accessors parse the body
/// independently), a non-string `message` fails only the message, a `null`
/// `detail` yields neither, a 408 surfaces as `Error::Api` like the other
/// observability statuses (only 429/5xx are retryable), and a 422 whose
/// `detail` is an array lands in `Error::Validation`, where the observability
/// accessors are always `None`.
#[tokio::test]
async fn error_body_lenient_decoding_edge_cases() {
    let stub = StubServer::start(vec![
        Reply::json(
            408,
            json!({"detail": {"message": "timeout", "error_code": "DATABASE_TIMEOUT"}}),
        ),
        Reply::json(
            400,
            json!({"detail": {"message": "extra fields", "error_code": "DATASET_NOT_FOUND", "trace_id": "t-1"}, "request_id": "r-1"}),
        ),
        Reply::json(
            400,
            json!({"detail": {"message": "wrong-typed code", "error_code": 123}}),
        ),
        Reply::json(
            400,
            json!({"detail": {"message": 42, "error_code": "SPAN_NOT_FOUND"}}),
        ),
        Reply::json(400, json!({"detail": null})),
        Reply::json(
            422,
            json!({"detail": [{"loc": ["body", "model"], "msg": "bad field", "type": "value_error"}]}),
        ),
    ])
    .await;
    let client = test_client(&stub.base_url());
    let ds = client.datasets();
    let opts = RequestOptions::default();

    // 408 surfaces as `Error::Api` and the nested code decodes like on
    // 400/404/409/422.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 408, .. }));
    assert_eq!(
        err.observability_code(),
        Some(ObservabilityErrorCode::DatabaseTimeout)
    );
    assert_eq!(err.observability_message(), Some("timeout".to_owned()));

    // Extra fields — inside `detail` and at the top level — are ignored
    // (lenient decoding): the code and message still decode.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 400, .. }));
    assert_eq!(
        err.observability_code(),
        Some(ObservabilityErrorCode::DatasetNotFound)
    );
    assert_eq!(err.observability_message(), Some("extra fields".to_owned()));

    // A wrong-typed `error_code` (a number) fails the typed code parse only:
    // `observability_code()` is `None` while `observability_message()` still
    // decodes — the two accessors parse the body independently.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert_eq!(err.observability_code(), None);
    assert_eq!(
        err.observability_message(),
        Some("wrong-typed code".to_owned())
    );

    // A non-string `message` fails only the message parse.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert_eq!(
        err.observability_code(),
        Some(ObservabilityErrorCode::SpanNotFound)
    );
    assert_eq!(err.observability_message(), None);

    // A `null` `detail` yields neither.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert_eq!(err.observability_code(), None);
    assert_eq!(err.observability_message(), None);

    // A 422 whose `detail` is an array parses as `Error::Validation` — the
    // observability accessors are `Error::Api`-scoped and stay `None`.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Validation { .. }));
    assert_eq!(err.observability_code(), None);
    assert_eq!(err.observability_message(), None);
}
