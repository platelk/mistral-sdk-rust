//! Acceptance tests for the webhooks endpoints (`/v1/webhooks*`) against
//! a stub server.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::Workflows;
use mistral_workflows::webhooks::{
    CreateWebhook, OwnerType, SignatureEncoding, SignatureHashAlgorithm, Webhook, WebhookProvider,
};
use serde_json::{Map, Value, json};

fn client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

fn workflows(base: &str) -> Workflows {
    Workflows::new(client(base))
}

fn create_body() -> CreateWebhook {
    CreateWebhook {
        provider: WebhookProvider::Slack,
        name: "CI alerts".to_owned(),
        owner_type: Some(OwnerType::Workspace),
        description: Nullable::Value("Slack CI alerts".to_owned()),
        secret: Nullable::Value("s3cret".to_owned()),
        encryption_key: Nullable::Absent,
        url_verification_token: Nullable::Null,
        expires_at: Nullable::Value("2027-01-01T00:00:00Z".to_owned()),
        signature_hash_algorithm: Nullable::Value(SignatureHashAlgorithm::Sha256),
        signature_header_name: Nullable::Value("X-Slack-Signature".to_owned()),
        validity_period_second: Nullable::Value(300),
        signature_extractor_regex: Nullable::Value("sha256=(.*)".to_owned()),
        timestamp_extractor_regex: Nullable::Value("t=([^,]+)".to_owned()),
        timestamp_pattern: Nullable::Value("{headers.X-Slack-Request-Timestamp}".to_owned()),
        signature_payload_pattern: Nullable::Value("{timestamp}.{body}".to_owned()),
        signature_encoding: Nullable::Value(SignatureEncoding::Hex),
        success_status_code: Nullable::Value(200),
        event_type_pattern: Nullable::Value("{headers.X-Slack-Event}".to_owned()),
        event_id_pattern: Nullable::Value("{body.event_id}".to_owned()),
        extra: Map::from_iter([("custom".to_owned(), json!(true))]),
    }
}

#[tokio::test]
async fn create_list_get_delete_signing_secret_decode() {
    let stub = StubServer::start(vec![
        Reply::json(201, json!({
            "id": "wh1", "creator_id": "u1", "organization_id": "o1", "workspace_id": "w1",
            "owner_type": "workspace", "provider": "slack", "name": "CI alerts",
            "url": "https://hooks.slack.com/x", "http_method": "POST", "url_verified": true,
            "signature_hash_algorithm": "sha256", "signature_header_name": "X-Slack-Signature",
            "validity_period_second": 300, "signature_extractor_regex": "sha256=(.*)",
            "timestamp_extractor_regex": "t=([^,]+)", "signature_payload_pattern": "{timestamp}.{body}",
            "signature_encoding": "hex", "success_status_code": 200,
            "expires_at": "2027-01-01T00:00:00Z", "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-02T00:00:00Z", "description": "Slack CI alerts",
            "event_type_pattern": "{headers.X-Slack-Event}", "event_id_pattern": "{body.event_id}",
            "timestamp_pattern": "{headers.X-Slack-Request-Timestamp}", "weird": 1
        })),
        Reply::json(200, json!([
            {"id": "wh1", "provider": "slack", "name": "CI alerts"},
            {"id": "wh2", "provider": "whatsapp", "owner_type": "user", "url_verified": null}
        ])),
        Reply::json(200, json!({"id": "wh1", "provider": "github", "url_verified": false, "filters": null})),
        Reply::bytes(204, vec![]),
        Reply::json(200, json!({"signing_secret": "whsec_123", "extra": 2})),
    ])
    .await;
    let wf = workflows(&stub.base_url());
    let opts = RequestOptions::default();

    let created = wf.create_webhook(&create_body(), &opts).await.unwrap();
    assert_eq!(created.id.as_deref(), Some("wh1"));
    assert_eq!(created.provider, Some(WebhookProvider::Slack));
    assert_eq!(created.owner_type, Some(OwnerType::Workspace));
    assert_eq!(created.url_verified, Nullable::Value(true));
    assert_eq!(
        created.signature_hash_algorithm,
        Nullable::Value(SignatureHashAlgorithm::Sha256)
    );
    assert_eq!(created.extra.get("weird"), Some(&json!(1)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/webhooks");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["provider"], json!("slack"));
    assert_eq!(body["name"], json!("CI alerts"));
    assert_eq!(body["owner_type"], json!("workspace"));
    assert_eq!(body["description"], json!("Slack CI alerts"));
    assert_eq!(body["secret"], json!("s3cret"));
    assert_eq!(body["url_verification_token"], Value::Null);
    assert_eq!(body["expires_at"], json!("2027-01-01T00:00:00Z"));
    assert_eq!(body["signature_hash_algorithm"], json!("sha256"));
    assert_eq!(body["signature_encoding"], json!("hex"));
    assert_eq!(body["validity_period_second"], json!(300));
    assert_eq!(body["success_status_code"], json!(200));
    assert_eq!(body["custom"], json!(true));
    assert!(body.get("encryption_key").is_none());

    let list = wf.list_webhooks(&opts).await.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].provider, Some(WebhookProvider::Whatsapp));
    assert_eq!(list[1].owner_type, Some(OwnerType::User));
    assert_eq!(list[1].url_verified, Nullable::Null);
    assert_eq!(stub.requests()[1].method, "GET");
    assert_eq!(stub.requests()[1].path, "/v1/webhooks");

    let got = wf.get_webhook("wh 1", &opts).await.unwrap();
    assert_eq!(got.id.as_deref(), Some("wh1"));
    assert_eq!(got.provider, Some(WebhookProvider::Github));
    assert_eq!(got.url_verified, Nullable::Value(false));
    assert_eq!(stub.requests()[2].path, "/v1/webhooks/wh%201");

    wf.delete_webhook("wh1", &opts).await.unwrap();
    assert_eq!(stub.requests()[3].method, "DELETE");
    assert_eq!(stub.requests()[3].path, "/v1/webhooks/wh1");

    let secret = wf.get_webhook_signing_secret("wh1", &opts).await.unwrap();
    assert_eq!(secret.signing_secret.as_deref(), Some("whsec_123"));
    assert_eq!(secret.extra.get("extra"), Some(&json!(2)));
    assert_eq!(stub.requests()[4].path, "/v1/webhooks/wh1/signing-secret");
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    for bad in ["", ".", ".."] {
        let err = wf
            .get_webhook(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "webhook_id"
                }
            ),
            "{err:?}"
        );
        let err = wf
            .delete_webhook(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "webhook_id"
                }
            ),
            "{err:?}"
        );
        let err = wf
            .get_webhook_signing_secret(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "webhook_id"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn extra_keys_naming_typed_fields_are_rejected() {
    let stub = StubServer::start(vec![]).await;
    let wf = workflows(&stub.base_url());
    let mut req = create_body();
    req.extra = Map::from_iter([("name".to_owned(), json!("dupe"))]);
    let err = wf
        .create_webhook(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn webhook_round_trips_through_serde() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "wh1", "provider": "some-new-provider", "owner_type": "weird-owner",
            "signature_encoding": "base64", "url_verified": null, "weird": [1]
        }),
    )])
    .await;
    let webhook = workflows(&stub.base_url())
        .get_webhook("wh1", &RequestOptions::default())
        .await
        .unwrap();
    let encoded = serde_json::to_value(&webhook).unwrap();
    let decoded: Webhook = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(webhook, decoded);
    assert_eq!(encoded["provider"], json!("some-new-provider"));
    assert_eq!(encoded["owner_type"], json!("weird-owner"));
    assert_eq!(encoded["signature_encoding"], json!("base64"));
    assert_eq!(encoded["url_verified"], Value::Null);
    assert_eq!(encoded["weird"], json!([1]));
    let _: Value = encoded;
}
