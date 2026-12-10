//! Acceptance tests for service-account auth (Wave 2 unit W2-1):
//! `Auth::ServiceAccount` with a token file (re-read per request, like
//! `MISTRAL_SA_TOKEN_PATH` in client-python) and an `OAuth2`
//! `client_credentials` exchange with a cached token refreshed before
//! expiry. Deterministic: fixed wall clock, zero backoff, loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::path::PathBuf;
use std::time::Duration;

use mistral_api::auth::{OAuth2ClientCredentials, ServiceAccountAuth};
use mistral_api::{
    ApiKey, Auth, Client, ClientSecret, Error, RawRequest, RequestOptions, RetryPolicy,
};
use mistral_test_support::{Recorded, Reply, StubServer};
use serde_json::json;

fn fixed_clock() -> jiff::Timestamp {
    jiff::Timestamp::from_second(1_700_000_000).unwrap()
}

fn client(base: &str, auth: Auth) -> Client {
    Client::builder_auth(auth)
        .base_url(base)
        .wall_clock(fixed_clock)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

fn token_file(name: &str, contents: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "mistral-sdk-rust-auth-test-{}-{name}.token",
        std::process::id()
    ));
    std::fs::write(&path, contents).unwrap();
    path
}

fn oauth2(token_url: &str) -> Auth {
    Auth::ServiceAccount(ServiceAccountAuth::OAuth2ClientCredentials(Box::new(
        OAuth2ClientCredentials {
            client_id: "sa-1".to_owned(),
            client_secret: ClientSecret::new("sekret".to_owned()),
            token_url: token_url.to_owned(),
            refresh_margin: Duration::from_secs(30),
        },
    )))
}

async fn get_models(client: &Client) -> Result<(), Error> {
    client
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await?;
    Ok(())
}

fn has_auth(req: &Recorded, expected: &str) -> bool {
    req.header("authorization") == Some(expected)
}

#[tokio::test]
async fn api_key_auth_is_unchanged() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let client = client(&stub.base_url(), Auth::ApiKey(ApiKey::new("k".to_owned())));
    get_models(&client).await.unwrap();
    assert!(has_auth(&stub.requests()[0], "Bearer k"));
}

#[tokio::test]
async fn token_file_is_reread_on_every_request() {
    let path = token_file("rotate", "tok-1\n");
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let client = client(
        &stub.base_url(),
        Auth::ServiceAccount(ServiceAccountAuth::TokenFile { path: path.clone() }),
    );
    get_models(&client).await.unwrap();
    // kubelet rotation: the file changes between requests, no restart.
    std::fs::write(&path, "tok-2").unwrap();
    get_models(&client).await.unwrap();
    let reqs = stub.requests();
    assert!(has_auth(&reqs[0], "Bearer tok-1"));
    assert!(has_auth(&reqs[1], "Bearer tok-2"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn missing_or_empty_token_file_is_an_auth_error_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let missing = std::env::temp_dir().join(format!(
        "mistral-sdk-rust-auth-test-{}-missing.token",
        std::process::id()
    ));
    let client1 = client(
        &stub.base_url(),
        Auth::ServiceAccount(ServiceAccountAuth::TokenFile { path: missing }),
    );
    let err = get_models(&client1).await.unwrap_err();
    assert!(matches!(err, Error::Auth { .. }), "{err:?}");

    let empty = token_file("empty", "  \n");
    let client2 = client(
        &stub.base_url(),
        Auth::ServiceAccount(ServiceAccountAuth::TokenFile {
            path: empty.clone(),
        }),
    );
    let err = get_models(&client2).await.unwrap_err();
    assert!(matches!(err, Error::Auth { .. }), "{err:?}");
    assert!(stub.requests().is_empty());
    let _ = std::fs::remove_file(&empty);
}

#[tokio::test]
async fn oauth2_client_credentials_caches_the_token_until_close_to_expiry() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"access_token": "at-1", "token_type": "Bearer", "expires_in": 3600}),
        ),
        Reply::json(200, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let token_url = format!("{}/oauth2/token", stub.base_url());
    let client = client(&stub.base_url(), oauth2(&token_url));
    get_models(&client).await.unwrap();
    get_models(&client).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/oauth2/token");
    let form = String::from_utf8_lossy(&reqs[0].body_raw);
    assert!(form.contains("grant_type=client_credentials"), "{form}");
    assert!(form.contains("client_id=sa-1"), "{form}");
    assert!(form.contains("client_secret=sekret"), "{form}");
    assert!(reqs[0].header("authorization").is_none());
    assert!(has_auth(&reqs[1], "Bearer at-1"));
    // The second call reused the cached token: no second exchange.
    assert!(has_auth(&reqs[2], "Bearer at-1"));
}

#[tokio::test]
async fn oauth2_token_is_exchanged_again_once_expired() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"access_token": "at-1", "expires_in": 0})),
        Reply::json(200, json!({})),
        Reply::json(200, json!({"access_token": "at-2", "expires_in": 0})),
        Reply::json(200, json!({})),
    ])
    .await;
    let token_url = format!("{}/oauth2/token", stub.base_url());
    let client = client(&stub.base_url(), oauth2(&token_url));
    get_models(&client).await.unwrap();
    get_models(&client).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].path, "/oauth2/token");
    assert_eq!(reqs[2].path, "/oauth2/token");
    assert!(has_auth(&reqs[1], "Bearer at-1"));
    assert!(has_auth(&reqs[3], "Bearer at-2"));
}

#[tokio::test]
async fn oauth2_token_endpoint_error_is_an_auth_error() {
    let stub = StubServer::start(vec![Reply::json(400, json!({"error": "invalid_client"}))]).await;
    let token_url = format!("{}/oauth2/token", stub.base_url());
    let client = client(&stub.base_url(), oauth2(&token_url));
    let err = get_models(&client).await.unwrap_err();
    assert!(matches!(err, Error::Auth { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn build_rejects_bad_oauth2_config() {
    let mut cfg = OAuth2ClientCredentials {
        client_id: "  ".to_owned(),
        client_secret: ClientSecret::new("s".to_owned()),
        token_url: "https://auth.example.com/oauth2/token".to_owned(),
        refresh_margin: Duration::from_secs(30),
    };
    let err = Client::builder_auth(Auth::ServiceAccount(
        ServiceAccountAuth::OAuth2ClientCredentials(Box::new(cfg.clone())),
    ))
    .build()
    .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "client_id" }),
        "{err:?}"
    );
    cfg.client_id = "sa-1".to_owned();
    cfg.token_url = "http://auth.example.com/oauth2/token".to_owned();
    let auth = Auth::ServiceAccount(ServiceAccountAuth::OAuth2ClientCredentials(Box::new(cfg)));
    let err = Client::builder_auth(auth).build().unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "token_url" }),
        "{err:?}"
    );
}
