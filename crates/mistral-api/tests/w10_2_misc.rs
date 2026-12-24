//! W10-2 slice 2 (misc cluster) contract tests — service accounts
//! `role_ids` on update + `kind` (`ServiceAccountKind` incl. `app`) on the
//! model and the list filter, prompts list `search`, billing
//! merged/included/windows, models base-card response fields, the
//! connectors enums (`AuthenticationType.linear_app`,
//! `AuthenticationConfiguration.scopes_outdated`, `ConnectorErrorCode`),
//! and the 422 error-body fields `message`/`object`/`param`/`type`
//! (`Error::validation_*`), per the Option A ruling (plan note seq 90255 /
//! slice plan seq 90260) vs upstream `b53a00c8`.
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

use mistral_api::connectors::{
    AuthenticationConfiguration, AuthenticationType, ConnectorErrorCode, GetConnectorQuery,
};
use mistral_api::prompts::ListPromptsQuery;
use mistral_api::service_accounts::{
    ListServiceAccountsQuery, ServiceAccountKind, UpdateServiceAccountRequest,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Map, json};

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
fn service_account_kind_wire_round_trips() {
    let cases = [
        (ServiceAccountKind::Service, "service"),
        (ServiceAccountKind::Agent, "agent"),
        (ServiceAccountKind::App, "app"),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        let back: ServiceAccountKind = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
        assert_eq!(back, variant);
    }
    let unknown: ServiceAccountKind = serde_json::from_str("\"robot\"").unwrap();
    assert_eq!(unknown, ServiceAccountKind::Unknown("robot".to_owned()));
    assert_eq!(serde_json::to_string(&unknown).unwrap(), "\"robot\"");
}

#[tokio::test]
async fn list_filters_by_kind_and_decodes_it() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"items": [
            {"id": "sa1", "name": "bot", "kind": "app", "weird": 1},
            {"id": "sa2", "name": "svc", "kind": "robot"}
        ]}),
    )])
    .await;
    let client = test_client(&stub.base_url());
    let opts = RequestOptions::default();

    let query = ListServiceAccountsQuery {
        kind: Nullable::Value(ServiceAccountKind::App),
        ..Default::default()
    };
    let page = client.service_accounts().list(&query, &opts).await.unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].kind, Some(ServiceAccountKind::App));
    assert_eq!(page.items[0].extra.get("weird"), Some(&json!(1)));
    assert_eq!(
        page.items[1].kind,
        Some(ServiceAccountKind::Unknown("robot".to_owned()))
    );
    assert_eq!(stub.requests()[0].path, "/v1/service-accounts?kind=app");
}

#[tokio::test]
async fn list_kind_null_and_unknown_query_values() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"items": []})),
        Reply::json(200, json!({"items": []})),
    ])
    .await;
    let client = test_client(&stub.base_url());
    let opts = RequestOptions::default();
    let sa = client.service_accounts();

    let null_kind = ListServiceAccountsQuery {
        kind: Nullable::Null,
        ..Default::default()
    };
    sa.list(&null_kind, &opts).await.unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/service-accounts?kind=");

    let unknown_kind = ListServiceAccountsQuery {
        kind: Nullable::Value(ServiceAccountKind::Unknown("robot".to_owned())),
        ..Default::default()
    };
    sa.list(&unknown_kind, &opts).await.unwrap();
    assert_eq!(stub.requests()[1].path, "/v1/service-accounts?kind=robot");
}

#[tokio::test]
async fn prompts_list_sends_search_query() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"data": []}))]).await;
    let client = test_client(&stub.base_url());
    let opts = RequestOptions::default();

    let query = ListPromptsQuery {
        search: Some("hello world".to_owned()),
        ..Default::default()
    };
    let page = client.prompts().list(&query, &opts).await.unwrap();
    assert!(page.data.is_empty());
    assert_eq!(stub.requests()[0].method, "GET");
    assert_eq!(stub.requests()[0].path, "/v2/prompts?search=hello+world");

    // Absent search sends no param at all.
    let stub2 = StubServer::start(vec![Reply::json(200, json!({"data": []}))]).await;
    let client2 = test_client(&stub2.base_url());
    client2
        .prompts()
        .list(&ListPromptsQuery::default(), &opts)
        .await
        .unwrap();
    assert_eq!(stub2.requests()[0].path, "/v2/prompts");
}

#[tokio::test]
async fn update_sends_role_ids_and_rejects_extra_collision() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "sa1", "name": "bot", "kind": "service"}),
    )])
    .await;
    let client = test_client(&stub.base_url());
    let opts = RequestOptions::default();
    let sa = client.service_accounts();

    let mut req = UpdateServiceAccountRequest {
        description: Nullable::Absent,
        role_ids: Nullable::Value(vec!["r1".to_owned(), "r2".to_owned()]),
        extra: Map::new(),
    };
    let updated = sa.update("sa1", &req, &opts).await.unwrap();
    assert_eq!(updated.kind, Some(ServiceAccountKind::Service));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "PATCH");
    assert_eq!(
        reqs[0].body.clone().unwrap()["role_ids"],
        json!(["r1", "r2"])
    );

    // An extra key naming a now-typed field is rejected before any request.
    for key in ["role_ids", "description"] {
        let mut bad = UpdateServiceAccountRequest {
            description: Nullable::Absent,
            role_ids: Nullable::Absent,
            extra: Map::new(),
        };
        bad.extra.insert(key.to_owned(), json!(1));
        let err = sa.update("sa1", &bad, &opts).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "extra" }),
            "{key}: {err:?}"
        );
    }
    assert_eq!(stub.requests().len(), 1);

    // Absent role_ids stays absent from the wire body.
    req.role_ids = Nullable::Absent;
    let stub2 = StubServer::start(vec![Reply::json(200, json!({"id": "sa1"}))]).await;
    let client2 = test_client(&stub2.base_url());
    client2
        .service_accounts()
        .update("sa1", &req, &RequestOptions::default())
        .await
        .unwrap();
    let body = stub2.requests()[0].body.clone().unwrap();
    assert!(body.get("role_ids").is_none());
}

/// Billing: `Budget.merged`, `BudgetDetail.included`/`windows` and the new
/// `BudgetWindow` struct decode and round-trip per upstream `b53a00c8`
/// (`getbudgetresponse.py`, `budgetdetail.py`, `budgetwindow.py`).
#[tokio::test]
async fn billing_budget_decodes_merged_included_and_windows() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "merged": true,
            "vibe_budget": {
                "usage_percentage": 12.5,
                "initial_budget": 100.0,
                "reset_at": null,
                "currency": "USD",
                "payg_enabled": true,
                "included": true,
                "windows": [{
                    "name": "month",
                    "counts_for": "customer",
                    "amount": null,
                    "used": 12.5,
                    "usage_percentage": 25.0,
                    "included": true,
                    "resets_at": null
                }]
            },
            "api_budget": {
                "usage_percentage": 0.0,
                "initial_budget": 50.0,
                "reset_at": null,
                "currency": null,
                "included": false,
                "windows": []
            }
        }),
    )])
    .await;
    let client = test_client(&stub.base_url());

    let budget = client
        .billing()
        .get_budget(&RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(budget.merged, Some(true));
    let vibe = budget.vibe_budget.clone().unwrap();
    assert_eq!(vibe.included, Some(true));
    let windows = vibe.windows.clone().unwrap();
    assert_eq!(windows.len(), 1);
    let w = &windows[0];
    assert_eq!(w.name.as_deref(), Some("month"));
    assert_eq!(w.counts_for.as_deref(), Some("customer"));
    assert_eq!(w.amount, Nullable::Null);
    assert_eq!(w.used, Nullable::Value(12.5));
    assert_eq!(w.usage_percentage, Some(25.0));
    assert_eq!(w.included, Some(true));
    assert_eq!(w.resets_at, Nullable::Null);
    let api = budget.api_budget.clone().unwrap();
    assert_eq!(api.included, Some(false));
    assert_eq!(api.windows, Some(Vec::new()));

    // Round-trip encode keeps the typed fields on the wire.
    let round = serde_json::to_value(&budget).unwrap();
    assert_eq!(round["merged"], json!(true));
    assert_eq!(round["vibe_budget"]["included"], json!(true));
    assert_eq!(round["vibe_budget"]["windows"][0]["used"], json!(12.5));
    assert_eq!(
        round["vibe_budget"]["windows"][0]["amount"],
        serde_json::Value::Null
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/billing/budget");
}

/// Models resp fields: `BaseModelCard` gains `max_images`,
/// `reasoning_efforts`, `internal`, `billing_model_name`,
/// `audio_transcription_capabilities`, `audio_speech_capabilities`,
/// `released_at`, and `ModelCapabilities` gains `embedding`,
/// `audio_transcription`, `audio_transcription_realtime`, `audio_speech`,
/// `unified_resources`, per upstream `b53a00c8` (`basemodelcard.py`,
/// `modelcapabilities.py`, `audiotranscriptioncapabilities.py`,
/// `audiospeechcapabilities.py`).
#[tokio::test]
async fn models_base_card_decodes_new_response_fields() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "m1",
            "object": "model",
            "type": "base",
            "created": 1_700_000_000,
            "owned_by": "mistral",
            "name": "m1",
            "max_context_length": 128_000,
            "max_images": null,
            "reasoning_efforts": ["low", "high"],
            "aliases": ["m1-alias"],
            "internal": true,
            "billing_model_name": null,
            "released_at": "2026-01-15",
            "capabilities": {
                "completion_chat": true,
                "embedding": true,
                "audio_transcription": true,
                "audio_transcription_realtime": false,
                "audio_speech": true,
                "unified_resources": true
            },
            "audio_transcription_capabilities": {
                "modes": ["file", "stream"],
                "diarization": true,
                "context_bias": true,
                "turn_detection": false,
                "timestamp_granularities": ["word"],
                "languages": ["en", "fr"],
                "multi_language": false
            },
            "audio_speech_capabilities": {
                "modes": ["stream"],
                "instruction": true,
                "expressiveness": false,
                "phoneme_hints": true,
                "response_formats": ["mp3", "wav"]
            }
        }),
    )])
    .await;
    let client = test_client(&stub.base_url());

    let card = client
        .models()
        .get("m1", &RequestOptions::default())
        .await
        .unwrap();
    let mistral_api::models::ModelCard::Base(base) = card else {
        panic!("expected a base card, got {card:?}");
    };
    assert_eq!(base.max_images, Nullable::Null);
    assert_eq!(
        base.reasoning_efforts,
        Nullable::Value(vec!["low".to_owned(), "high".to_owned()])
    );
    assert_eq!(base.internal, Some(true));
    assert_eq!(base.billing_model_name, Nullable::Null);
    assert_eq!(base.released_at, Nullable::Value("2026-01-15".to_owned()));
    let caps = base.capabilities.clone().unwrap();
    assert_eq!(caps.embedding, Some(true));
    assert_eq!(caps.audio_transcription, Some(true));
    assert_eq!(caps.audio_transcription_realtime, Some(false));
    assert_eq!(caps.audio_speech, Some(true));
    assert_eq!(caps.unified_resources, Some(true));
    let Nullable::Value(at) = base.audio_transcription_capabilities.clone() else {
        panic!(
            "expected audio_transcription_capabilities, got {:?}",
            base.audio_transcription_capabilities
        );
    };
    assert_eq!(at.modes, vec!["file".to_owned(), "stream".to_owned()]);
    assert_eq!(at.diarization, Some(true));
    assert_eq!(at.context_bias, Some(true));
    assert_eq!(at.turn_detection, Some(false));
    assert_eq!(at.timestamp_granularities, vec!["word".to_owned()]);
    assert_eq!(at.languages, vec!["en".to_owned(), "fr".to_owned()]);
    assert_eq!(at.multi_language, Some(false));
    let Nullable::Value(aspeech) = base.audio_speech_capabilities.clone() else {
        panic!(
            "expected audio_speech_capabilities, got {:?}",
            base.audio_speech_capabilities
        );
    };
    assert_eq!(aspeech.modes, vec!["stream".to_owned()]);
    assert_eq!(aspeech.instruction, Some(true));
    assert_eq!(aspeech.expressiveness, Some(false));
    assert_eq!(aspeech.phoneme_hints, Some(true));
    assert_eq!(
        aspeech.response_formats,
        vec!["mp3".to_owned(), "wav".to_owned()]
    );

    // Round-trip encode keeps the typed fields, explicit nulls included.
    let round = serde_json::to_value(&base).unwrap();
    assert_eq!(round["max_images"], serde_json::Value::Null);
    assert_eq!(round["reasoning_efforts"], json!(["low", "high"]));
    assert_eq!(round["internal"], json!(true));
    assert_eq!(round["billing_model_name"], serde_json::Value::Null);
    assert_eq!(round["released_at"], json!("2026-01-15"));
    assert_eq!(round["capabilities"]["embedding"], json!(true));
    assert_eq!(round["capabilities"]["unified_resources"], json!(true));
    assert_eq!(
        round["audio_transcription_capabilities"]["languages"],
        json!(["en", "fr"])
    );
    assert_eq!(
        round["audio_speech_capabilities"]["phoneme_hints"],
        json!(true)
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/models/m1");
}

/// Connectors: `AuthenticationType` gains `linear_app` per upstream
/// `authenticationtype.py`; every known variant round-trips and unknown
/// values still round-trip via `Unknown`.
#[test]
fn authentication_type_linear_app_round_trips() {
    let cases = [
        (AuthenticationType::Oauth2, "oauth2"),
        (AuthenticationType::Bearer, "bearer"),
        (AuthenticationType::None, "none"),
        (AuthenticationType::GithubApp, "github_app"),
        (AuthenticationType::SlackApp, "slack_app"),
        (AuthenticationType::LinearApp, "linear_app"),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        let back: AuthenticationType = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
        assert_eq!(back, variant);
    }
    let unknown: AuthenticationType = serde_json::from_str("\"linear_app_v2\"").unwrap();
    assert_eq!(
        unknown,
        AuthenticationType::Unknown("linear_app_v2".to_owned())
    );
    assert_eq!(
        serde_json::to_string(&unknown).unwrap(),
        "\"linear_app_v2\""
    );
}

/// Connectors: `AuthenticationConfiguration.scopes_outdated` decodes,
/// stays absent from the wire when unset, and unknown fields still land in
/// `extra` (upstream `authenticationconfiguration.py`).
#[test]
fn authentication_configuration_decodes_scopes_outdated() {
    let with: AuthenticationConfiguration = serde_json::from_value(json!({
        "name": "creds1",
        "authentication_type": "linear_app",
        "scope": "user",
        "is_default": true,
        "scopes_outdated": true,
        "future_field": 7
    }))
    .unwrap();
    assert_eq!(
        with.authentication_type,
        Some(AuthenticationType::LinearApp)
    );
    assert_eq!(with.is_default, Some(true));
    assert_eq!(with.scopes_outdated, Some(true));
    assert_eq!(with.extra.get("future_field"), Some(&json!(7)));

    let without: AuthenticationConfiguration = serde_json::from_value(json!({
        "name": "creds2",
        "authentication_type": "oauth2",
        "scope": "user"
    }))
    .unwrap();
    assert_eq!(without.scopes_outdated, None);

    let round = serde_json::to_value(&with).unwrap();
    assert_eq!(round["scopes_outdated"], json!(true));
    assert_eq!(round["authentication_type"], json!("linear_app"));
    assert_eq!(round["future_field"], json!(7));
    let round_without = serde_json::to_value(&without).unwrap();
    assert!(round_without.get("scopes_outdated").is_none());
}

/// Connectors: every `ConnectorErrorCode` literal of upstream
/// `connectorerrorcode.py` round-trips; unknown codes round-trip via
/// `Unknown`.
#[test]
fn connector_error_code_wire_round_trips() {
    let cases = [
        (
            ConnectorErrorCode::ConnectorsCountLimitReached,
            "connectors_count_limit_reached",
        ),
        (
            ConnectorErrorCode::CredentialsRejected,
            "credentials_rejected",
        ),
        (
            ConnectorErrorCode::OauthClientRegistrationFailed,
            "oauth_client_registration_failed",
        ),
        (ConnectorErrorCode::ServerUnreachable, "server_unreachable"),
        (
            ConnectorErrorCode::CustomConnectorsDisabled,
            "custom_connectors_disabled",
        ),
        (
            ConnectorErrorCode::ConnectorInAnotherWorkspace,
            "connector_in_another_workspace",
        ),
        (
            ConnectorErrorCode::ConnectionInAnotherWorkspace,
            "connection_in_another_workspace",
        ),
        (
            ConnectorErrorCode::SharedConnectorUrlsLocked,
            "shared_connector_urls_locked",
        ),
        (
            ConnectorErrorCode::ServiceAccountShareNotSupported,
            "service_account_share_not_supported",
        ),
        (
            ConnectorErrorCode::SharedCredentialsAmbiguous,
            "shared_credentials_ambiguous",
        ),
    ];
    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        let back: ConnectorErrorCode = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
        assert_eq!(back, variant);
    }
    let unknown: ConnectorErrorCode = serde_json::from_str("\"some_future_code\"").unwrap();
    assert_eq!(
        unknown,
        ConnectorErrorCode::Unknown("some_future_code".to_owned())
    );
    assert_eq!(
        serde_json::to_string(&unknown).unwrap(),
        "\"some_future_code\""
    );
}

/// Connectors: a 400 body `{"detail": …, "code": …}` surfaces as
/// `Error::Api` whose `connector_code()` decodes the typed code (upstream
/// `connectorerrorresponse.py`); a body without a `code` and non-`Api`
/// errors give `None`.
#[tokio::test]
async fn connector_error_code_decodes_from_api_error_body() {
    let stub = StubServer::start(vec![
        Reply::json(
            400,
            json!({"detail": "credentials rejected", "code": "credentials_rejected"}),
        ),
        Reply::json(400, json!({"detail": "plain failure"})),
        Reply::json(400, json!({"detail": "future", "code": "some_future_code"})),
    ])
    .await;
    let client = test_client(&stub.base_url());
    let cx = client.connectors();
    let opts = RequestOptions::default();

    let err = cx
        .get("c1", &GetConnectorQuery::default(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 400, .. }));
    assert_eq!(
        err.connector_code(),
        Some(ConnectorErrorCode::CredentialsRejected)
    );

    let err = cx
        .get("c1", &GetConnectorQuery::default(), &opts)
        .await
        .unwrap_err();
    assert_eq!(err.connector_code(), None);

    let err = cx
        .get("c1", &GetConnectorQuery::default(), &opts)
        .await
        .unwrap_err();
    assert_eq!(
        err.connector_code(),
        Some(ConnectorErrorCode::Unknown("some_future_code".to_owned()))
    );

    // Non-Api errors never yield a connector code.
    assert_eq!(Error::MissingApiKey.connector_code(), None);
}

/// Error body: the 422 validation body's top-level `message`, `object`,
/// `param` and `type` decode through the `validation_*` accessors
/// (upstream `HTTPValidationErrorData`; `detail` is the variant field and
/// `code` was W10-1's `validation_code()`).
#[test]
fn validation_body_message_object_param_type_decode() {
    let err = Error::Validation {
        detail: Vec::new(),
        body: "{\"detail\": [], \"message\": \"bad input\", \"object\": \"error\", \"param\": \"model\", \"type\": \"invalid_request_error\"}".to_owned(),
    };
    assert_eq!(err.validation_message().as_deref(), Some("bad input"));
    assert_eq!(err.validation_object().as_deref(), Some("error"));
    assert_eq!(err.validation_param().as_deref(), Some("model"));
    assert_eq!(
        err.validation_type().as_deref(),
        Some("invalid_request_error")
    );

    // Absent and explicit-null fields decode to None (upstream defaults an
    // absent `message` to "" and treats `param` as OptionalNullable; the
    // accessors report None for both absent and null).
    let err = Error::Validation {
        detail: Vec::new(),
        body: "{\"detail\": [], \"param\": null}".to_owned(),
    };
    assert_eq!(err.validation_message(), None);
    assert_eq!(err.validation_object(), None);
    assert_eq!(err.validation_param(), None);
    assert_eq!(err.validation_type(), None);

    // Non-Validation errors, non-string fields and unparseable bodies
    // give None.
    let err = Error::Api {
        status: 400,
        body: "{\"message\": \"x\"}".to_owned(),
    };
    assert_eq!(err.validation_message(), None);
    assert_eq!(Error::MissingApiKey.validation_type(), None);
    let err = Error::Validation {
        detail: Vec::new(),
        body: "{\"detail\": [], \"message\": 42}".to_owned(),
    };
    assert_eq!(err.validation_message(), None);
    let err = Error::Validation {
        detail: Vec::new(),
        body: "not json".to_owned(),
    };
    assert_eq!(err.validation_object(), None);
}
