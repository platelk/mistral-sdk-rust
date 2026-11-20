//! Lead-written acceptance test for unit `contract` (plan mistral-sdk).
//! Copied into crates/mistral-api/tests/contract.rs by
//! checks/mistral-sdk/contract.sh. Deterministic: Retry-After 0 and a zero
//! backoff base, so no test sleeps.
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

use mistral_api::{
    ApiKey, Client, Error, Idempotency, RawRequest, RequestOptions, RetryPolicy, StreamOptions,
};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

fn client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

#[test]
fn api_key_debug_is_redacted() {
    assert_eq!(
        format!("{:?}", ApiKey::new("secret".to_owned())),
        "ApiKey(***)"
    );
}

#[test]
fn base_url_must_be_http_or_https() {
    let err = Client::builder(ApiKey::new("k".to_owned()))
        .base_url("ftp://example.com")
        .build()
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "base_url" }),
        "{err:?}"
    );
}

#[test]
fn plain_http_to_a_remote_host_needs_opt_in() {
    let err = Client::builder(ApiKey::new("k".to_owned()))
        .base_url("http://example.com")
        .build()
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "base_url" }),
        "{err:?}"
    );
    assert!(
        Client::builder(ApiKey::new("k".to_owned()))
            .base_url("http://example.com")
            .allow_insecure_http(true)
            .build()
            .is_ok()
    );
}

#[tokio::test]
async fn retries_429_honouring_retry_after_then_succeeds() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({"message": "slow down"})).with_header("retry-after", "0"),
        Reply::json(200, json!({"ok": true})),
    ])
    .await;
    let resp = client(&stub.base_url(), 3)
        .send(
            RawRequest::post_json("/v1/echo", json!({"a": 1})),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(body, json!({"ok": true}));
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/echo");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
    assert_eq!(reqs[1].body, Some(json!({"a": 1})));
}

#[tokio::test]
async fn exhausted_429_is_rate_limited_with_its_retry_after() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(429, json!({})).with_header("retry-after", "0"),
    ])
    .await;
    let err = client(&stub.base_url(), 2)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    match err {
        Error::RateLimited {
            attempts,
            retry_after,
        } => {
            assert_eq!(attempts, 3);
            assert_eq!(retry_after, Some(Duration::ZERO));
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
    assert_eq!(stub.requests().len(), 3);
}

#[tokio::test]
async fn status_422_with_detail_is_validation_other_4xx_is_api() {
    let stub = StubServer::start(vec![
        Reply::json(
            422,
            json!({"detail": [{"loc": ["body", "model"], "msg": "field required", "type": "missing"}]}),
        ),
        Reply::json(400, json!({"message": "bad"})),
    ])
    .await;
    let c = client(&stub.base_url(), 3);
    let err = c
        .send(
            RawRequest::post_json("/v1/x", json!({})),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    match err {
        Error::Validation { detail, .. } => assert_eq!(detail.len(), 1),
        other => panic!("expected Validation, got {other:?}"),
    }
    let err = c
        .send(
            RawRequest::post_json("/v1/x", json!({})),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 400, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 2, "4xx is never retried");
}

#[tokio::test]
async fn safe_requests_retry_5xx() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, json!({"ok": true})),
    ])
    .await;
    let resp = client(&stub.base_url(), 3)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn unsafe_requests_do_not_retry_5xx_and_report_ambiguous() {
    let stub = StubServer::start(vec![
        Reply::json(500, json!({})),
        Reply::json(200, json!({})),
    ])
    .await;
    let req = RawRequest::post_json("/v1/files", json!({})).idempotency(Idempotency::Unsafe);
    let err = client(&stub.base_url(), 3)
        .send(req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert!(!err.is_transient());
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn paths_cannot_leave_the_configured_origin() {
    let stub = StubServer::start(vec![]).await;
    let c = client(&stub.base_url(), 0);
    for path in [
        "//evil.example/x",
        "https://evil.example/x",
        "v1/no-leading-slash",
    ] {
        let err = c
            .send(RawRequest::get(path), &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "path" }),
            "{path}: {err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[test]
fn admission_rejects_zero_limits() {
    assert!(mistral_api::Admission::new(0, 1).is_err());
    assert!(mistral_api::Admission::new(1, 0).is_err());
    assert!(mistral_api::Admission::new(4, 10).is_ok());
}

#[tokio::test]
async fn any_2xx_is_success() {
    let stub = StubServer::start(vec![Reply::json(201, json!({"id": "f"}))]).await;
    let resp = client(&stub.base_url(), 0)
        .send(RawRequest::get("/v1/files/f"), &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.status, 201);
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let stub = StubServer::start(vec![
        Reply::bytes(302, Vec::new()).with_header("location", "/v1/elsewhere"),
    ])
    .await;
    let err = client(&stub.base_url(), 3)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 302, .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test]
async fn malformed_422_falls_back_to_api() {
    let stub = StubServer::start(vec![Reply::json(422, json!({"message": "nope"}))]).await;
    let err = client(&stub.base_url(), 0)
        .send(
            RawRequest::post_json("/v1/x", json!({})),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 422, .. }), "{err:?}");
}

#[tokio::test]
async fn body_over_the_cap_is_refused() {
    let stub = StubServer::start(vec![Reply::bytes(200, vec![b'x'; 4096])]).await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .max_body_bytes(1024)
        .build()
        .unwrap();
    let err = c
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::BodyTooLarge { limit: 1024 }),
        "{err:?}"
    );
}

#[tokio::test]
async fn caller_authorization_header_is_refused() {
    let stub = StubServer::start(vec![]).await;
    let err = client(&stub.base_url(), 0)
        .send(
            RawRequest::get("/v1/models").header("Authorization", "Bearer other"),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "headers" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn query_and_headers_reach_the_wire() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    client(&stub.base_url(), 0)
        .send(
            RawRequest::get("/v1/files")
                .query("page", "2")
                .query("purpose", "ocr")
                .header("x-trace", "t1"),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let req = &stub.requests()[0];
    assert_eq!(req.path, "/v1/files?page=2&purpose=ocr");
    assert_eq!(req.header("x-trace"), Some("t1"));
}

#[tokio::test]
async fn exhausted_5xx_on_a_safe_request_is_api_with_the_last_status() {
    let stub = StubServer::start(vec![
        Reply::json(502, json!({})),
        Reply::json(503, json!({"last": true})),
    ])
    .await;
    let err = client(&stub.base_url(), 1)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Api { status: 503, .. }), "{err:?}");
    assert!(err.is_transient());
}

#[tokio::test]
async fn retry_after_in_the_error_is_not_capped() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({})).with_header("retry-after", "120"),
    ])
    .await;
    let err = client(&stub.base_url(), 0)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { attempts: 1, retry_after: Some(d) } if d == Duration::from_secs(120)),
        "{err:?}"
    );
}

#[tokio::test]
async fn unsafe_request_retries_a_429() {
    let stub = StubServer::start(vec![
        Reply::json(429, json!({})).with_header("retry-after", "0"),
        Reply::json(200, json!({"deleted": true})),
    ])
    .await;
    let resp = client(&stub.base_url(), 3)
        .send(
            RawRequest::delete("/v1/files/f"),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn unsafe_request_after_a_dropped_connection_is_ambiguous() {
    let stub = StubServer::start(vec![Reply::close(), Reply::json(200, json!({}))]).await;
    let err = client(&stub.base_url(), 3)
        .send(
            RawRequest::delete("/v1/files/f"),
            &RequestOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }), "{err:?}");
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn safe_request_timeout_retries_then_times_out() {
    let stub = StubServer::start(vec![Reply::hang(), Reply::hang()]).await;
    let err = client(&stub.base_url(), 1)
        .send(
            RawRequest::get("/v1/models"),
            &RequestOptions {
                timeout: Some(Duration::from_secs(1)),
                ..RequestOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Timeout), "{err:?}");
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test]
async fn from_lookup_requires_a_non_empty_key() {
    assert!(matches!(
        Client::from_lookup(|_| None),
        Err(Error::MissingApiKey)
    ));
    assert!(matches!(
        Client::from_lookup(|_| Some("  ".to_owned())),
        Err(Error::MissingApiKey)
    ));
    let c = Client::from_lookup(|k| (k == "MISTRAL_API_KEY").then(|| "x".to_owned())).unwrap();
    assert_eq!(c.base_url(), "https://api.mistral.ai");
}

#[tokio::test(start_paused = true)]
async fn admission_is_shared_by_clones_and_caps_in_flight() {
    // Each reply is answered after 1 s of (paused, auto-advanced) time; the
    // client timeout is 1 h so the only timers that fire are the stub's.
    let stub = StubServer::start(vec![
        Reply::json(200, json!({})).with_delay(Duration::from_secs(1)),
        Reply::json(200, json!({})).with_delay(Duration::from_secs(1)),
    ])
    .await;
    let c = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .timeout(Duration::from_secs(3600))
        .admission(mistral_api::Admission::new(1, 1000).unwrap())
        .build()
        .unwrap();
    let c2 = c.clone();
    let admit = RequestOptions {
        admit: true,
        ..RequestOptions::default()
    };
    let start = tokio::time::Instant::now();
    let (a, b) = tokio::join!(
        c.send(RawRequest::get("/v1/a"), &admit),
        c2.send(RawRequest::get("/v1/b"), &admit)
    );
    a.unwrap();
    b.unwrap();
    assert_eq!(stub.max_concurrent(), 1, "one permit shared by both clones");
    assert!(
        start.elapsed() >= Duration::from_secs(2),
        "second request waited for the first"
    );
}

#[tokio::test]
async fn multipart_upload_sends_the_file_bytes_and_fields() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"id": "f1"}))]).await;
    let spec = mistral_api::MultipartSpec {
        fields: vec![("purpose".to_owned(), "ocr".to_owned())],
        file_field: "file".to_owned(),
        file_name: "a.bin".to_owned(),
        bytes: bytes::Bytes::from_static(&[0, 159, 146, 150]),
        mime: Some("application/octet-stream".to_owned()),
    };
    client(&stub.base_url(), 0)
        .send(
            RawRequest::post_multipart("/v1/files", spec),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    let req = &stub.requests()[0];
    assert!(
        req.header("content-type")
            .unwrap()
            .starts_with("multipart/form-data; boundary=")
    );
    let raw = &req.body_raw;
    assert!(
        raw.windows(4).any(|w| w == [0, 159, 146, 150]),
        "binary bytes kept"
    );
    let text = req.body_text();
    assert!(text.contains("name=\"purpose\""));
    assert!(text.contains("filename=\"a.bin\""));
}

#[tokio::test]
async fn unscripted_requests_get_500() {
    let stub = StubServer::start(vec![]).await;
    let err = client(&stub.base_url(), 0)
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Api { status: 500, ref body } if body == "unscripted"),
        "{err:?}"
    );
}

#[tokio::test]
async fn stream_delivers_status_headers_and_chunks() {
    use futures_util::StreamExt;
    let stub = StubServer::start(vec![
        Reply::chunks(200, vec![b"data: 1\n".to_vec(), b"\ndata: 2\n\n".to_vec()])
            .with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut s = client(&stub.base_url(), 0)
        .stream(
            RawRequest::get("/v2/agents/sessions/s/events"),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(s.status(), 200);
    assert!(
        s.headers()
            .iter()
            .any(|(k, v)| k == "content-type" && v == "text/event-stream")
    );
    let mut all = Vec::new();
    while let Some(chunk) = s.next().await {
        all.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(all, b"data: 1\n\ndata: 2\n\n");
}

#[tokio::test]
async fn stream_retries_before_the_status_line_only() {
    let stub = StubServer::start(vec![
        Reply::json(503, json!({})),
        Reply::chunks(200, vec![b"ok".to_vec()]),
    ])
    .await;
    let s = client(&stub.base_url(), 3)
        .stream(RawRequest::get("/v1/x"), &StreamOptions::default())
        .await
        .unwrap();
    assert_eq!(s.status(), 200);
    assert_eq!(stub.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn stream_idle_gap_ends_with_timeout() {
    use futures_util::StreamExt;
    let stub = StubServer::start(vec![Reply::stall(200, vec![b"first".to_vec()])]).await;
    let mut s = client(&stub.base_url(), 0)
        .stream(
            RawRequest::get("/v1/x"),
            &StreamOptions {
                idle_timeout: Some(Duration::from_secs(5)),
                ..StreamOptions::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(&s.next().await.unwrap().unwrap()[..], b"first");
    assert!(matches!(s.next().await, Some(Err(Error::Timeout))));
    assert!(s.next().await.is_none());
}

#[test]
fn usage_is_lenient_and_nullable_tristate() {
    let u: mistral_api::Usage = serde_json::from_value(
        json!({"prompt_tokens": 3, "completion_tokens": -1, "total_tokens": "x", "x": 1}),
    )
    .unwrap();
    assert_eq!(u.prompt_tokens, Some(3));
    assert_eq!(u.completion_tokens, None);
    assert_eq!(u.total_tokens, None);
    assert_eq!(u.extra.get("x"), Some(&json!(1)));

    #[derive(serde::Serialize, serde::Deserialize)]
    struct T {
        #[serde(default, skip_serializing_if = "mistral_api::Nullable::is_absent")]
        title: mistral_api::Nullable<String>,
    }
    use mistral_api::Nullable;
    assert_eq!(
        serde_json::to_value(T {
            title: Nullable::Null
        })
        .unwrap(),
        json!({"title": null})
    );
    assert_eq!(
        serde_json::to_value(T {
            title: Nullable::Absent
        })
        .unwrap(),
        json!({})
    );
    assert!(matches!(
        serde_json::from_value::<T>(json!({})).unwrap().title,
        Nullable::Absent
    ));
    assert!(matches!(
        serde_json::from_value::<T>(json!({"title": null}))
            .unwrap()
            .title,
        Nullable::Null
    ));
}
