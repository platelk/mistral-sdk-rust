//! Contract tests for the connectors-gateway helper
//! (`mistral-api::connectors_gateway`, the port of client-python
//! `extra/connectors_gateway.py` + `extra/connectors_gateway_errors.py`)
//! against a stub server.
//!
//! Deterministic: `start_paused` tokio time only, zero backoff base, no
//! real sleeps, no network beyond the loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use bytes::Bytes;
use mistral_api::connectors_gateway::errors::GATEWAY_MEMBER;
use mistral_api::connectors_gateway::{
    ConnectorsGatewayError, GatewayError, MCP_SUFFIX, encode_connector_ref, ensure_allowed_url,
    gateway_url, map_gateway_response, parse_proxy_status,
};
use mistral_api::{ApiKey, Client, Error, RawRequest, RawResponse, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;
use url::Url;

/// The canonical gateway error header from the client-python tests
/// (connectors-gateway/connectors_gateway/helpers/proxy_status.py).
const CANONICAL_ERROR_HEADER: &str = "connectors-gateway; error=http_request_error; status-code=400; details=\"connector_protocol_mismatch\"";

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

fn opts() -> RequestOptions {
    RequestOptions::default()
}

fn raw_response(status: u16, headers: Vec<(&str, &str)>, body: &[u8]) -> RawResponse {
    RawResponse {
        status,
        headers: headers
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        body: Bytes::copy_from_slice(body),
    }
}

// ---- URL building ----

#[test]
fn connector_ref_is_percent_encoded_with_safe_empty() {
    assert_eq!(encode_connector_ref("my/connector"), "my%2Fconnector");
    assert_eq!(encode_connector_ref("http connector"), "http%20connector");
    assert_eq!(encode_connector_ref("github"), "github");
    assert_eq!(encode_connector_ref("a-b_c.d~e"), "a-b_c.d~e");
    assert_eq!(encode_connector_ref("100%"), "100%25");
    assert_eq!(encode_connector_ref("a/b?c=d"), "a%2Fb%3Fc%3Dd");
}

#[test]
fn gateway_url_builds_the_gateway_base() {
    let base = Url::parse("https://api.example.test").unwrap();
    let url = gateway_url(&base, "my/connector", "mcp").unwrap();
    assert_eq!(
        url.as_str(),
        "https://api.example.test/v1/connectors-gateway/my%2Fconnector/mcp"
    );
    let url = gateway_url(&base, "http connector", "http").unwrap();
    assert_eq!(
        url.as_str(),
        "https://api.example.test/v1/connectors-gateway/http%20connector/http"
    );
    // A leading slash on the suffix is stripped (client-python lstrip('/')).
    let url = gateway_url(&base, "github", "/http").unwrap();
    assert_eq!(
        url.as_str(),
        "https://api.example.test/v1/connectors-gateway/github/http"
    );
}

// ---- URL validation (client-python _ensure_allowed_url) ----

fn gateway_base() -> Url {
    Url::parse("https://api.example.test/v1/connectors-gateway/github/http").unwrap()
}

#[test]
fn ensure_allowed_url_accepts_the_gateway_base_and_subpaths() {
    let base = gateway_base();
    assert!(ensure_allowed_url(&base, &base).is_ok());
    let sub =
        Url::parse("https://api.example.test/v1/connectors-gateway/github/http/items").unwrap();
    assert!(ensure_allowed_url(&sub, &base).is_ok());
    // Encoded slashes alone are allowed: "heads%2Fmain" is a valid path parameter.
    let encoded = Url::parse(
        "https://api.example.test/v1/connectors-gateway/github/http/repos/o/r/git/ref/heads%2Fmain",
    )
    .unwrap();
    assert!(ensure_allowed_url(&encoded, &base).is_ok());
    // The query string is not part of the path check.
    let with_query = Url::parse(
        "https://api.example.test/v1/connectors-gateway/github/http/items/search?q=hello%20world",
    )
    .unwrap();
    assert!(ensure_allowed_url(&with_query, &base).is_ok());
}

#[test]
fn ensure_allowed_url_rejects_other_origins() {
    let base = gateway_base();
    for url in [
        "http://api.example.test/v1/connectors-gateway/github/http/items",
        "https://other.example.test/v1/connectors-gateway/github/http/items",
        "https://api.example.test:8443/v1/connectors-gateway/github/http/items",
    ] {
        let url = Url::parse(url).unwrap();
        assert!(ensure_allowed_url(&url, &base).is_err(), "{url}");
    }
}

#[test]
fn ensure_allowed_url_rejects_paths_outside_the_gateway() {
    let base = gateway_base();
    for path in [
        "/v1/models",
        "/v1/connectors-gateway/github/mcp",
        "/v1/connectors-gateway/other/http/items",
        "/v1/connectors-gateway",
    ] {
        let url = Url::parse(&format!("https://api.example.test{path}")).unwrap();
        assert!(ensure_allowed_url(&url, &base).is_err(), "{path}");
    }
}

#[test]
fn ensure_allowed_url_rejects_dot_segments_after_percent_decoding() {
    let base = gateway_base();
    // Servers percent-decode the path, so "..%2F" can still traverse even
    // though it is not a literal dot segment (a bare "%2e%2e" segment is
    // normalised away by the URL parser itself; the raw-path check in
    // `ConnectorsGateway::path`/`send` rejects it before any request).
    for path in [
        "/v1/connectors-gateway/github/http/..%2Fmodels",
        "/v1/connectors-gateway/github/http/items%2F..%2F..%2Fmodels",
        "/v1/connectors-gateway/github/http/items/%2e%2e%2fmodels",
    ] {
        let url = Url::parse(&format!("https://api.example.test{path}")).unwrap();
        assert!(ensure_allowed_url(&url, &base).is_err(), "{path}");
    }
    // A literal ".." is normalised away by the URL parser itself, so the
    // joined URL lands outside the gateway subpath and is rejected too.
    let joined = Url::parse("https://api.example.test")
        .unwrap()
        .join("/v1/connectors-gateway/github/http/../models")
        .unwrap();
    assert!(ensure_allowed_url(&joined, &base).is_err());
}

// ---- Proxy-Status parsing (client-python _parse_proxy_status) ----

#[test]
fn parse_proxy_status_parses_members_and_parameters() {
    let members = parse_proxy_status(CANONICAL_ERROR_HEADER);
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].name, GATEWAY_MEMBER);
    assert_eq!(members[0].raw, CANONICAL_ERROR_HEADER);
    assert_eq!(members[0].parameters["error"], "http_request_error");
    assert_eq!(members[0].parameters["status-code"], "400");
    assert_eq!(
        members[0].parameters["details"],
        "connector_protocol_mismatch"
    );
}

#[test]
fn parse_proxy_status_handles_reordered_and_extra_parameters() {
    let members = parse_proxy_status(
        "connectors-gateway; details=\"rate_limit_reached\"; error=http_request_denied",
    );
    assert_eq!(members[0].parameters["error"], "http_request_denied");
    assert_eq!(members[0].parameters["details"], "rate_limit_reached");

    let members = parse_proxy_status(
        "connectors-gateway; error=destination_unavailable; next-hop=\"api.test\"; details=\"upstream_unavailable\"; received-status=503",
    );
    assert_eq!(members[0].parameters["error"], "destination_unavailable");
    assert_eq!(members[0].parameters["next-hop"], "api.test");
    assert_eq!(members[0].parameters["received-status"], "503");
}

#[test]
fn parse_proxy_status_parses_multiple_members_and_string_names() {
    let members = parse_proxy_status(
        "cdn; error=dns_timeout, \"edge proxy\", connectors-gateway; error=connection_timeout; details=\"upstream_timeout\"",
    );
    assert_eq!(members.len(), 3);
    assert_eq!(members[0].name, "cdn");
    assert_eq!(members[0].parameters["error"], "dns_timeout");
    // A string member keeps its quotes in `name` (client-python group(1)).
    assert_eq!(members[1].name, "\"edge proxy\"");
    assert!(members[1].parameters.is_empty());
    assert_eq!(members[2].name, GATEWAY_MEMBER);
    assert_eq!(members[2].parameters["error"], "connection_timeout");
    assert_eq!(members[2].parameters["details"], "upstream_timeout");
}

#[test]
fn parse_proxy_status_keeps_lookalikes_inside_strings_inert() {
    let members = parse_proxy_status(
        "upstream; details=\"x, connectors-gateway; error=http_request_denied\"",
    );
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].name, "upstream");
    assert_eq!(
        members[0].parameters["details"],
        "x, connectors-gateway; error=http_request_denied"
    );
}

#[test]
fn parse_proxy_status_unescapes_string_values_and_bare_flags() {
    let members = parse_proxy_status(
        r#"connectors-gateway; error=http_request_error; details="a \"b\" \\ c""#,
    );
    assert_eq!(members[0].parameters["error"], "http_request_error");
    assert_eq!(members[0].parameters["details"], r#"a "b" \ c"#);

    // A valueless parameter is "?1" (RFC 8941), a bare item is kept as-is.
    let members = parse_proxy_status("connectors-gateway; flag; error=bare; k=v");
    assert_eq!(members[0].parameters["flag"], "?1");
    assert_eq!(members[0].parameters["error"], "bare");
    assert_eq!(members[0].parameters["k"], "v");
}

#[test]
fn parse_proxy_status_drops_members_after_a_malformed_one() {
    let members = parse_proxy_status("cdn; error=dns_timeout, 9bad, connectors-gateway; error=x");
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].name, "cdn");
}

// ---- Error mapping (client-python raise_connectors_gateway_error) ----

#[test]
fn gateway_error_is_extracted_from_proxy_status_on_error_responses() {
    let resp = raw_response(400, vec![("proxy-status", CANONICAL_ERROR_HEADER)], b"{}");
    let err = mistral_api::connectors_gateway::connectors_gateway_error(&resp).unwrap();
    assert_eq!(err.status, 400);
    assert_eq!(err.proxy_status, CANONICAL_ERROR_HEADER);
    assert_eq!(err.proxy_error, "http_request_error");
    assert_eq!(err.proxy_status_code, Some(400));
    assert_eq!(err.details.as_deref(), Some("connector_protocol_mismatch"));
    assert_eq!(
        err.to_string(),
        "connectors gateway request failed with status 400: connector_protocol_mismatch"
    );
}

#[test]
fn gateway_error_status_code_is_decimal_only() {
    let resp = raw_response(
        502,
        vec![(
            "proxy-status",
            "connectors-gateway; error=destination_unavailable; details=\"upstream_unavailable\"",
        )],
        b"{}",
    );
    let err = mistral_api::connectors_gateway::connectors_gateway_error(&resp).unwrap();
    assert_eq!(err.proxy_error, "destination_unavailable");
    assert_eq!(err.proxy_status_code, None);
    assert_eq!(err.details.as_deref(), Some("upstream_unavailable"));

    // A non-decimal status-code is not parsed.
    let resp = raw_response(
        502,
        vec![(
            "proxy-status",
            "connectors-gateway; error=x; status-code=12x",
        )],
        b"{}",
    );
    let err = mistral_api::connectors_gateway::connectors_gateway_error(&resp).unwrap();
    assert_eq!(err.proxy_status_code, None);
}

#[test]
fn non_gateway_proxy_status_members_are_ignored() {
    let resp = raw_response(
        502,
        vec![(
            "proxy-status",
            "upstream-proxy; error=connection_refused; details=\"origin\"",
        )],
        b"upstream",
    );
    assert!(mistral_api::connectors_gateway::connectors_gateway_error(&resp).is_none());
    // ...and the response maps to a plain API error.
    let err = map_gateway_response(resp).unwrap_err();
    match err {
        GatewayError::Sdk(Error::Api { status, body }) => {
            assert_eq!(status, 502);
            assert_eq!(body, "upstream");
        }
        GatewayError::Sdk(other) => panic!("expected Sdk(Api), got {other:?}"),
        GatewayError::Gateway(other) => panic!("expected Sdk(Api), got {other:?}"),
    }
}

#[test]
fn success_and_redirect_responses_pass_through() {
    let ok = raw_response(200, vec![], b"{}");
    assert!(map_gateway_response(ok).is_ok());
    // Redirects are not followed: a 3xx is a normal response, not an error
    // (client-python's gateway client returns it as-is).
    let redirect = raw_response(302, vec![("location", "/next")], b"");
    let resp = map_gateway_response(redirect).unwrap();
    assert_eq!(resp.status, 302);
    // A 2xx is never a gateway error even with a proxy-status header.
    let ok_with_ps = raw_response(200, vec![("proxy-status", CANONICAL_ERROR_HEADER)], b"{}");
    assert!(mistral_api::connectors_gateway::connectors_gateway_error(&ok_with_ps).is_none());
}

// ---- Gateway requests against the stub ----

#[tokio::test(start_paused = true)]
async fn gateway_get_sends_through_gateway_with_credentials_header() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let client = client(&stub.base_url());
    let gateway = client
        .connectors_gateway("github")
        .with_credentials_name("work");
    let resp = gateway.get("test", &opts()).await.unwrap();
    assert_eq!(resp.status, 200);

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/connectors-gateway/github/http/test");
    assert_eq!(reqs[0].header("x-credentials-name"), Some("work"));
    assert_eq!(reqs[0].header("authorization"), Some("Bearer k"));
}

#[tokio::test(start_paused = true)]
async fn gateway_post_json_sends_body_and_query() {
    let stub = StubServer::start(vec![Reply::json(200, json!({"ok": true}))]).await;
    let client = client(&stub.base_url());
    let gateway = client.connectors_gateway("my/connector");
    let req = RawRequest::post_json(gateway.path("items/search").unwrap(), json!({"limit": 10}))
        .query("q", "hello world");
    let resp = gateway.send(req, &opts()).await.unwrap();
    assert_eq!(resp.status, 200);

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(
        reqs[0].path,
        "/v1/connectors-gateway/my%2Fconnector/http/items/search?q=hello+world"
    );
    assert_eq!(reqs[0].body, Some(json!({"limit": 10})));
    // No credentials name configured: no header.
    assert_eq!(reqs[0].header("x-credentials-name"), None);
}

#[tokio::test(start_paused = true)]
async fn gateway_error_response_maps_to_typed_connectors_gateway_error() {
    let stub = StubServer::start(vec![
        Reply::json(400, json!({"detail": "no http"}))
            .with_header("proxy-status", CANONICAL_ERROR_HEADER),
    ])
    .await;
    let client = client(&stub.base_url());
    let gateway = client.connectors_gateway("mcp-only");
    let err = gateway.get("test", &opts()).await.unwrap_err();
    match err {
        GatewayError::Gateway(e) => {
            assert_eq!(e.status, 400);
            assert_eq!(e.proxy_status, CANONICAL_ERROR_HEADER);
            assert_eq!(e.proxy_error, "http_request_error");
            assert_eq!(e.proxy_status_code, Some(400));
            assert_eq!(e.details.as_deref(), Some("connector_protocol_mismatch"));
        }
        GatewayError::Sdk(other) => panic!("expected Gateway, got {other:?}"),
    }
    // The request did go out through the gateway path.
    assert_eq!(
        stub.requests()[0].path,
        "/v1/connectors-gateway/mcp-only/http/test"
    );
}

#[tokio::test(start_paused = true)]
async fn gateway_error_without_status_code_has_none_code() {
    let stub = StubServer::start(vec![Reply::json(502, json!({"detail": "up"})).with_header(
        "proxy-status",
        "connectors-gateway; error=destination_unavailable; details=\"upstream_unavailable\"",
    )])
    .await;
    let client = client(&stub.base_url());
    let err = client
        .connectors_gateway("unavailable")
        .get("test", &opts())
        .await
        .unwrap_err();
    match err {
        GatewayError::Gateway(ConnectorsGatewayError {
            status,
            proxy_error,
            proxy_status_code,
            details,
            ..
        }) => {
            assert_eq!(status, 502);
            assert_eq!(proxy_error, "destination_unavailable");
            assert_eq!(proxy_status_code, None);
            assert_eq!(details.as_deref(), Some("upstream_unavailable"));
        }
        GatewayError::Sdk(other) => panic!("expected Gateway, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn upstream_error_without_gateway_member_maps_to_api_error() {
    let stub = StubServer::start(vec![
        Reply::bytes(502, b"upstream response".to_vec()).with_header(
            "proxy-status",
            "upstream-proxy; error=connection_refused; details=\"origin\"",
        ),
    ])
    .await;
    let client = client(&stub.base_url());
    let err = client
        .connectors_gateway("github")
        .get("test", &opts())
        .await
        .unwrap_err();
    match err {
        GatewayError::Sdk(Error::Api { status, body }) => {
            assert_eq!(status, 502);
            assert_eq!(body, "upstream response");
        }
        GatewayError::Sdk(other) => panic!("expected Sdk(Api), got {other:?}"),
        GatewayError::Gateway(other) => panic!("expected Sdk(Api), got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn redirect_response_is_returned_not_followed() {
    let stub = StubServer::start(vec![
        Reply::json(302, json!({})).with_header("location", "/next"),
    ])
    .await;
    let client = client(&stub.base_url());
    let resp = client
        .connectors_gateway("github")
        .get("start", &opts())
        .await
        .unwrap();
    assert_eq!(resp.status, 302);
    assert_eq!(stub.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn send_rejects_paths_outside_the_gateway_before_any_request() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let client = client(&stub.base_url());
    let gateway = client.connectors_gateway("github");

    for path in [
        "/v1/models",
        "https://api.github.com/user",
        "/v1/connectors-gateway/github/http/items/%2e%2e/models",
        "/v1/connectors-gateway/github/http/..%2Fmodels",
        "/v1/connectors-gateway/github/http/items%2F..%2F..%2Fmodels",
        "/v1/connectors-gateway/github/http/../models",
    ] {
        let err = gateway
            .send(RawRequest::get(path), &opts())
            .await
            .unwrap_err();
        match err {
            GatewayError::Sdk(Error::InvalidConfig { field }) => assert_eq!(field, "url"),
            GatewayError::Sdk(other) => {
                panic!("expected Sdk(InvalidConfig) for {path}, got {other:?}")
            }
            GatewayError::Gateway(other) => {
                panic!("expected Sdk(InvalidConfig) for {path}, got {other:?}")
            }
        }
    }
    // Also via the convenience builder.
    assert!(gateway.path("../models").is_err());
    assert!(gateway.path("/items/%2e%2e/models").is_err());
    assert!(gateway.path("..%2Fmodels").is_err());
    assert!(gateway.path("items%2F..%2F..%2Fmodels").is_err());
    assert!(gateway.path("https://api.github.com/user").is_err());

    // Nothing was sent.
    assert!(stub.requests().is_empty());
}

#[tokio::test(start_paused = true)]
async fn encoded_slash_subpath_is_allowed() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let client = client(&stub.base_url());
    let gateway = client.connectors_gateway("github");
    let resp = gateway
        .get("repos/o/r/git/ref/heads%2Fmain", &opts())
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(
        stub.requests()[0].path,
        "/v1/connectors-gateway/github/http/repos/o/r/git/ref/heads%2Fmain"
    );
}

#[tokio::test(start_paused = true)]
async fn mcp_suffix_builds_the_mcp_gateway_url() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let client = client(&stub.base_url());
    let gateway = client.connectors_gateway("github").mcp();
    assert_eq!(gateway.suffix(), MCP_SUFFIX);
    let base = gateway.base_url().unwrap();
    assert!(base.as_str().ends_with("/v1/connectors-gateway/github/mcp"));
    let resp = gateway.get("", &opts()).await.unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(stub.requests()[0].path, "/v1/connectors-gateway/github/mcp");
}

// ---- Client::send_raw ----

#[tokio::test(start_paused = true)]
async fn send_raw_returns_any_status_with_headers_and_body() {
    let stub = StubServer::start(vec![
        Reply::bytes(418, b"upstream response".to_vec())
            .with_header("set-cookie", "a=1")
            .with_header("set-cookie", "b=2"),
    ])
    .await;
    let client = client(&stub.base_url());
    let resp = client
        .send_raw(RawRequest::get("/anything"), &opts())
        .await
        .unwrap();
    assert_eq!(resp.status, 418);
    assert_eq!(resp.body.as_ref(), b"upstream response");
    // Duplicate headers are kept in arrival order.
    let cookies: Vec<&str> = resp
        .headers
        .iter()
        .filter(|(k, _)| k == "set-cookie")
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(cookies, ["a=1", "b=2"]);
}

#[tokio::test(start_paused = true)]
async fn send_raw_validates_config_before_io() {
    let stub = StubServer::start(vec![Reply::json(200, json!({}))]).await;
    let client = client(&stub.base_url());
    // A path leaving the origin is rejected before any request.
    let err = client
        .send_raw(RawRequest::get("https://evil.test/x"), &opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidConfig { field: "path" }));
    assert!(stub.requests().is_empty());
}
