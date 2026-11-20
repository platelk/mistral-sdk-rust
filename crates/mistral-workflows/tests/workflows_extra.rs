//! Extra tests for unit `workflows` (plan mistral-sdk): the rules the lead's
//! acceptance tests leave out — the SNI host split rules, the `Debug`
//! redaction shape, lenient/strict `from_lookup` and builder edges, the
//! `wf_v1` codec corners and the whoami error mapping for 422/429.
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::net::SocketAddr;
use std::time::Duration;

use mistral_api::{ApiKey, Client, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use mistral_workflows::wf_v1::{self, Payload, WF_V1_ENCODING, WfV1Error};
use mistral_workflows::whoami::{WhoamiError, WorkerInfo, fetch_worker_info, parse_worker_info};
use mistral_workflows::worker_boot::{
    BootConfig, Versioning, dial_plan, pick_dial_addr, register_body,
};
use serde_json::json;

fn v6() -> SocketAddr {
    "[2001:db8::1]:443".parse().unwrap()
}

fn v4() -> SocketAddr {
    "93.184.216.34:443".parse().unwrap()
}

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let map: std::collections::BTreeMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |key| map.get(key).cloned()
}

fn client(base: &str, max_retries: u32) -> Client {
    Client::builder(ApiKey::new("sk-w".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

// --- worker_boot: SNI host split rules (WAVE2 round-3 item 26) ---

#[test]
fn sni_host_splits_bracketed_addr_at_bracket_colon() {
    let plan = dial_plan("[2001:db8::1]:443", true, &[v6()], false).unwrap();
    assert_eq!(plan.sni_host, "[2001:db8::1]");
    assert_eq!(plan.url.host_str(), Some("[2001:db8::1]"));
}

#[test]
fn sni_host_keeps_bare_ipv6_whole() {
    // Unbracketed with more than one ':' is a bare IPv6 address, no port.
    let plan = dial_plan("2001:db8::1", true, &[v6()], false).unwrap();
    assert_eq!(plan.sni_host, "2001:db8::1");
}

#[test]
fn sni_host_splits_host_port_at_the_last_colon() {
    let plan = dial_plan("sched.example:7233", true, &[v4()], false).unwrap();
    assert_eq!(plan.sni_host, "sched.example");
    let plan = dial_plan("sched.example", false, &[v4()], false).unwrap();
    assert_eq!(plan.sni_host, "sched.example");
    assert_eq!(plan.url.scheme(), "http");
}

#[test]
fn ipv4_first_picks_ipv4_wherever_it_is() {
    let plan = dial_plan("s.example:443", true, &[v6(), v4()], true).unwrap();
    assert_eq!(plan.url.host_str(), Some("93.184.216.34"));
    // Without ipv4_first the first address wins even when it is IPv6.
    let plan = dial_plan("s.example:443", true, &[v6(), v4()], false).unwrap();
    assert_eq!(plan.url.host_str(), Some("[2001:db8::1]"));
    // IPv6 only: pick_dial_addr falls back to the first address.
    assert_eq!(pick_dial_addr(&[v6()]), Some(v6()));
}

// --- worker_boot: Debug redaction shape and field verbatim-ness ---

#[test]
fn debug_shows_star_star_star_and_every_other_field_verbatim() {
    let cfg = BootConfig::builder("sk-secret", "dep.1", "host-1")
        .api_base("https://eu.example.ai")
        .versioning(Versioning::Versioned)
        .ipv4_first(true)
        .build()
        .unwrap();
    let shown = format!("{cfg:?}");
    assert!(shown.contains("api_key: \"***\""), "{shown}");
    assert!(!shown.contains("sk-secret"), "{shown}");
    assert!(
        shown.contains("api_base: \"https://eu.example.ai\""),
        "{shown}"
    );
    assert!(shown.contains("deployment_name: \"dep.1\""), "{shown}");
    assert!(shown.contains("worker_name: \"host-1\""), "{shown}");
    assert!(shown.contains("versioning: Versioned"), "{shown}");
    assert!(shown.contains("ipv4_first: true"), "{shown}");

    let builder = BootConfig::builder("sk-secret", "d", "w");
    let shown = format!("{builder:?}");
    assert!(shown.contains("api_key: \"***\""), "{shown}");
    assert!(!shown.contains("sk-secret"), "{shown}");
}

// --- worker_boot: from_lookup / builder edges ---

#[test]
fn api_base_allows_loopback_without_port_and_https_with_path() {
    for (given, want) in [
        ("http://127.0.0.1", "http://127.0.0.1"),
        ("https://api.example.ai/v1", "https://api.example.ai/v1"),
        ("https://api.example.ai//", "https://api.example.ai/"),
    ] {
        let cfg = BootConfig::from_lookup(
            env(&[
                ("MISTRAL_API_KEY", "k"),
                ("MISTRAL_WORKFLOWS_API_BASE", given),
            ]),
            "h",
            "p",
        )
        .unwrap();
        assert_eq!(cfg.api_base, want, "{given}");
    }
    // Credentials on the loopback URL are rejected, with the env name.
    let err = BootConfig::from_lookup(
        env(&[
            ("MISTRAL_API_KEY", "k"),
            (
                "MISTRAL_WORKFLOWS_API_BASE",
                "http://user:pw@127.0.0.1:8100",
            ),
        ]),
        "h",
        "p",
    )
    .unwrap_err();
    assert_eq!(err.len(), 1, "{err:?}");
    assert!(err[0].contains("MISTRAL_WORKFLOWS_API_BASE"), "{err:?}");
}

#[test]
fn versioning_accepts_only_exactly_one() {
    for value in ["01", "1 ", " 1", "+1", "true", ""] {
        assert_eq!(
            Versioning::from_env_value(Some(value)),
            Versioning::Unversioned,
            "{value:?}"
        );
    }
    assert_eq!(Versioning::from_env_value(Some("1")), Versioning::Versioned);
    assert_eq!(Versioning::from_env_value(None), Versioning::Unversioned);
}

#[test]
fn builder_reasons_name_the_fields_and_worker_name_is_verbatim() {
    let err = BootConfig::builder("k", "", "w").build().unwrap_err();
    assert_eq!(err.len(), 1, "{err:?}");
    assert!(err[0].contains("deployment_name"), "{err:?}");

    let cfg = BootConfig::builder("k", "dep", "worker.example-1")
        .build()
        .unwrap();
    assert_eq!(cfg.worker_name, "worker.example-1");
    // The builder and the lookup agree when they see the same values.
    let looked_up = BootConfig::from_lookup(
        env(&[
            ("MISTRAL_API_KEY", "k"),
            ("MISTRAL_WORKFLOWS_DEPLOYMENT_NAME", "dep"),
        ]),
        "worker.example-1",
        "p",
    )
    .unwrap();
    assert_eq!(cfg, looked_up);
}

#[test]
fn register_body_is_stable_for_scalar_schemas() {
    let body = register_body("wf", "q", "d", "w", &json!("string"));
    assert_eq!(
        body,
        json!({
            "definitions": [{"name": "wf", "task_queue": "q", "input_schema": "string"}],
            "deployment_name": "d",
            "worker_name": "w",
        })
    );
}

// --- wf_v1: codec corners ---

#[test]
fn wf_v1_encode_sets_only_the_encoding_metadata() {
    let payload = wf_v1::encode(&json!({"a": [1, null, true]}));
    assert_eq!(payload.metadata.len(), 1);
    assert_eq!(
        payload.metadata.get("encoding").map(Vec::as_slice),
        Some(WF_V1_ENCODING.as_bytes())
    );
    let back = wf_v1::decode(&payload).unwrap();
    assert_eq!(back, json!({"a": [1, null, true]}));
}

#[test]
fn wf_v1_round_trips_scalars_and_null() {
    for value in [json!("hi"), json!(42), json!(null), json!([1, {"k": "v"}])] {
        let payload = wf_v1::encode(&value);
        assert_eq!(wf_v1::decode(&payload).unwrap(), value);
    }
}

#[test]
fn wf_v1_decode_reports_absent_encoding_as_empty_string() {
    let payload = Payload::default();
    let err = wf_v1::decode(&payload).unwrap_err();
    assert!(
        matches!(&err, WfV1Error::Encoding(e) if e.is_empty()),
        "{err:?}"
    );
    assert_eq!(err.to_string(), "unsupported payload encoding ''");
}

#[test]
fn wf_v1_decode_uses_lossy_utf8_for_non_utf8_encoding() {
    let mut payload = Payload::default();
    payload
        .metadata
        .insert("encoding".to_owned(), vec![0xff, 0xfe]);
    payload.data = b"1".to_vec();
    let err = wf_v1::decode(&payload).unwrap_err();
    assert!(
        matches!(&err, WfV1Error::Encoding(e) if e == "\u{fffd}\u{fffd}"),
        "{err:?}"
    );
}

#[test]
fn wf_v1_decode_json_error_message() {
    let mut payload = Payload::default();
    payload
        .metadata
        .insert("encoding".to_owned(), b"json/plain".to_vec());
    payload.data = b"{".to_vec();
    let err = wf_v1::decode(&payload).unwrap_err();
    assert!(matches!(err, WfV1Error::Json(_)), "{err:?}");
    assert!(
        err.to_string().starts_with("payload is not JSON: "),
        "{err}"
    );
}

// --- whoami: parse edges ---

#[test]
fn parse_rejects_wrong_types_and_non_objects() {
    for body in [
        &br#"{"scheduler_url":"x","namespace":"ns","tls":"yes"}"#[..],
        &br#"{"scheduler_url":1,"namespace":"ns","tls":true}"#[..],
        &br"[1,2]"[..],
        &br#""x""#[..],
        &b""[..],
    ] {
        let err = parse_worker_info(body).unwrap_err();
        assert!(matches!(err, WhoamiError::Parse(_)), "{body:?} -> {err:?}");
    }
}

#[test]
fn worker_info_eq_and_clone() {
    let info = WorkerInfo {
        scheduler_url: "s:443".to_owned(),
        namespace: "ns".to_owned(),
        tls: true,
    };
    assert_eq!(info.clone(), info);
}

// --- whoami: fetch error mapping for 422 and 429 ---

#[tokio::test]
async fn fetch_maps_a_422_validation_to_status_422() {
    let stub = StubServer::start(vec![Reply::json(
        422,
        json!({"detail": [{"loc": ["body", "x"], "msg": "bad", "type": "value_error"}]}),
    )])
    .await;
    let err = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap_err();
    match &err {
        WhoamiError::Status { status, body } => {
            assert_eq!(*status, 422);
            assert!(body.contains("bad"), "{body}");
        }
        other => panic!("expected Status, got {other:?}"),
    }
}

#[tokio::test]
async fn fetch_maps_an_exhausted_429_to_transport() {
    let stub = StubServer::start(vec![Reply::json(429, json!({"detail": "slow down"}))]).await;
    let err = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap_err();
    assert!(matches!(err, WhoamiError::Transport(_)), "{err:?}");
}

#[tokio::test]
async fn fetch_sends_exactly_one_request_per_attempt_with_no_extra_headers() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"scheduler_url": "s:443", "namespace": "ns", "tls": true}),
    )])
    .await;
    let info = fetch_worker_info(&client(&stub.base_url(), 0))
        .await
        .unwrap();
    assert_eq!(info.scheduler_url, "s:443");
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/workflows/workers/whoami");
    assert_eq!(reqs[0].header("authorization"), Some("Bearer sk-w"));
    assert_eq!(reqs[0].body_text(), "");
}
