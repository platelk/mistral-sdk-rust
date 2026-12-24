//! W10-2 slice 3 contract tests — the observability error body
//! (`{"detail": {"message": …, "error_code": …}}`, upstream
//! `ObservabilityErrorData` @ `b53a00c8`): the `ObservabilityErrorCode`
//! open enum (65 literals + `Unknown` round-trip) and the `Error::Api`-scoped
//! `observability_code()` / `observability_message()` accessors, per the
//! Option A ruling (plan note seq 90255 / slice plan seq 90260).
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

#[test]
fn observability_error_code_wire_round_trips() {
    let cases = [
        (ObservabilityErrorCode::UnknownError, "UNKNOWN_ERROR"),
        (ObservabilityErrorCode::DatasetNotFound, "DATASET_NOT_FOUND"),
        (
            ObservabilityErrorCode::EvaluationRunTransitionIsRunningAlready,
            "EVALUATION_RUN_TRANSITION_IS_RUNNING_ALREADY",
        ),
        (
            ObservabilityErrorCode::SearchFilterToSqlConversionError,
            "SEARCH_FILTER_TO_SQL_CONVERSION_ERROR",
        ),
        (ObservabilityErrorCode::OcsfNotEnabled, "OCSF_NOT_ENABLED"),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ObservabilityErrorCode>(&format!("\"{wire}\"")).unwrap(),
            variant
        );
    }

    // Unknown values round-trip unchanged (upstream `UnrecognizedStr`).
    let unknown = serde_json::from_str::<ObservabilityErrorCode>("\"SOME_FUTURE_CODE\"").unwrap();
    assert_eq!(
        unknown,
        ObservabilityErrorCode::Unknown("SOME_FUTURE_CODE".to_owned())
    );
    assert_eq!(unknown.as_str(), "SOME_FUTURE_CODE");
    assert_eq!(
        serde_json::to_string(&unknown).unwrap(),
        "\"SOME_FUTURE_CODE\""
    );
}

/// Observability routes: an error body `{"detail": {"message": …,
/// "error_code": …}}` surfaces as `Error::Api` (a 422 with this
/// object-shaped `detail` fails the `Error::Validation` parse, which
/// expects a `detail` array) whose `observability_code()` decodes the typed
/// nested code and `observability_message()` the nested message; bodies
/// without them and non-`Api` errors give `None`.
#[tokio::test]
async fn observability_error_body_decodes_from_api_error() {
    let stub = StubServer::start(vec![
        Reply::json(
            400,
            json!({"detail": {"message": "dataset not found", "error_code": "DATASET_NOT_FOUND"}}),
        ),
        Reply::json(
            404,
            json!({"detail": {"message": "future", "error_code": "SOME_FUTURE_CODE"}}),
        ),
        Reply::json(409, json!({"detail": {"message": "no code here"}})),
        Reply::json(
            422,
            json!({"detail": {"message": "unprocessable", "error_code": "VALIDATION_ERROR"}}),
        ),
        Reply::json(
            400,
            json!({"detail": {"message": "null code", "error_code": null}}),
        ),
        Reply::json(400, json!({"detail": "plain string detail"})),
    ])
    .await;
    let client = test_client(&stub.base_url());
    let ds = client.datasets();
    let opts = RequestOptions::default();

    // Known code on a 400.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 400, .. }));
    assert_eq!(
        err.observability_code(),
        Some(ObservabilityErrorCode::DatasetNotFound)
    );
    assert_eq!(
        err.observability_message(),
        Some("dataset not found".to_owned())
    );

    // Unknown code round-trips as `Unknown`.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 404, .. }));
    assert_eq!(
        err.observability_code(),
        Some(ObservabilityErrorCode::Unknown(
            "SOME_FUTURE_CODE".to_owned()
        ))
    );
    assert_eq!(err.observability_message(), Some("future".to_owned()));

    // Absent `error_code`: code `None`, message still decodes.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert_eq!(err.observability_code(), None);
    assert_eq!(err.observability_message(), Some("no code here".to_owned()));

    // A 422 with the object-shaped `detail` lands in `Error::Api`, not
    // `Error::Validation` (the validation parse expects a `detail` array).
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 422, .. }));
    assert_eq!(
        err.observability_code(),
        Some(ObservabilityErrorCode::ValidationError)
    );
    assert_eq!(
        err.observability_message(),
        Some("unprocessable".to_owned())
    );

    // Explicit `null` `error_code` decodes to `None` (upstream Nullable).
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert_eq!(err.observability_code(), None);
    assert_eq!(err.observability_message(), Some("null code".to_owned()));

    // A non-object `detail` yields neither.
    let err = ds.fetch("d1", &opts).await.unwrap_err();
    assert_eq!(err.observability_code(), None);
    assert_eq!(err.observability_message(), None);

    // Non-Api errors never yield an observability code or message.
    assert_eq!(Error::MissingApiKey.observability_code(), None);
    assert_eq!(Error::MissingApiKey.observability_message(), None);
}
