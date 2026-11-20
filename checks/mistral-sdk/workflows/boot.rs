//! Lead-written acceptance test for unit `workflows` (plan mistral-sdk): the
//! register body, the dial plan (plaintext vs TLS, `ipv4_first`) and the
//! `json/wf_v1` codec. Copied into crates/mistral-workflows/tests/boot.rs by
//! checks/mistral-sdk/workflows.sh. No Temporal server, no network.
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

use mistral_workflows::wf_v1::{self, Payload, WF_V1_ENCODING, WfV1Error};
use mistral_workflows::worker_boot::{DialPlanError, dial_plan, pick_dial_addr, register_body};
use serde_json::json;

fn v6() -> SocketAddr {
    "[2001:db8::1]:443".parse().unwrap()
}

fn v4() -> SocketAddr {
    "93.184.216.34:443".parse().unwrap()
}

#[test]
fn register_body_takes_the_input_schema_and_nothing_else() {
    let schema = json!({
        "type": "object",
        "properties": {"run": {"type": "string"}},
        "required": ["run"],
    });
    let body = register_body("review", "q-review", "dep-1", "host1", &schema);
    assert_eq!(
        body,
        json!({
            "definitions": [{
                "name": "review",
                "task_queue": "q-review",
                "input_schema": schema,
            }],
            "deployment_name": "dep-1",
            "worker_name": "host1",
        })
    );
    let mut keys: Vec<&str> = body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["definitions", "deployment_name", "worker_name"]);
}

#[test]
fn pick_dial_addr_prefers_ipv4_then_any_then_none() {
    assert_eq!(pick_dial_addr(&[v6(), v4()]), Some(v4()));
    assert_eq!(pick_dial_addr(&[v6()]), Some(v6()));
    assert_eq!(pick_dial_addr(&[]), None);
}

#[test]
fn tls_dial_plan_with_ipv4_first() {
    let plan = dial_plan("wf-scheduler.mistral.ai:443", true, &[v6(), v4()], true).unwrap();
    assert_eq!(plan.url.scheme(), "https");
    assert_eq!(plan.url.host_str(), Some("93.184.216.34"));
    assert_eq!(plan.url.port_or_known_default(), Some(443));
    assert_eq!(plan.sni_host, "wf-scheduler.mistral.ai");
}

#[test]
fn default_dial_takes_the_first_address() {
    let plan = dial_plan("wf-scheduler.mistral.ai:443", true, &[v6(), v4()], false).unwrap();
    assert_eq!(plan.url.scheme(), "https");
    assert_eq!(plan.url.host_str(), Some("[2001:db8::1]"));
    assert_eq!(plan.sni_host, "wf-scheduler.mistral.ai");
}

#[test]
fn plaintext_only_when_tls_is_false() {
    let addr: SocketAddr = "10.0.0.9:8443".parse().unwrap();
    let plan = dial_plan("10.0.0.9:8443", false, &[addr], false).unwrap();
    assert_eq!(plan.url.scheme(), "http");
    assert_eq!(plan.url.host_str(), Some("10.0.0.9"));
    assert_eq!(plan.url.port_or_known_default(), Some(8443));
    assert_eq!(plan.sni_host, "10.0.0.9");

    let plan = dial_plan("10.0.0.9:8443", true, &[addr], false).unwrap();
    assert_eq!(plan.url.scheme(), "https");
}

#[test]
fn no_port_uses_the_scheme_default() {
    let plan = dial_plan("wf-scheduler.mistral.ai", true, &[v4()], false).unwrap();
    assert_eq!(plan.url.port_or_known_default(), Some(443));
    assert_eq!(plan.sni_host, "wf-scheduler.mistral.ai");
}

#[test]
fn empty_addresses_is_an_error() {
    for ipv4_first in [false, true] {
        let err = dial_plan("wf-scheduler.mistral.ai:443", true, &[], ipv4_first).unwrap_err();
        assert!(matches!(err, DialPlanError::NoAddresses), "{err:?}");
    }
}

#[test]
fn wf_v1_round_trips_plain_json() {
    let value = json!({"text": "hi", "n": [1, 2]});
    let payload = wf_v1::encode(&value);
    assert_eq!(
        payload.metadata.get("encoding").map(Vec::as_slice),
        Some(WF_V1_ENCODING.as_bytes())
    );
    assert_eq!(WF_V1_ENCODING, "json/wf_v1");
    let data: serde_json::Value = serde_json::from_slice(&payload.data).unwrap();
    assert_eq!(data, value, "data is the plain JSON, no wrapper");
    assert_eq!(wf_v1::decode(&payload).unwrap(), value);
}

#[test]
fn wf_v1_accepts_json_plain_and_rejects_other_encodings() {
    let mut plain = Payload::default();
    plain
        .metadata
        .insert("encoding".to_owned(), b"json/plain".to_vec());
    plain.data = b"[1]".to_vec();
    assert_eq!(wf_v1::decode(&plain).unwrap(), json!([1]));

    let mut binary = Payload::default();
    binary
        .metadata
        .insert("encoding".to_owned(), b"binary/plain".to_vec());
    binary.data = b"[1]".to_vec();
    let err = wf_v1::decode(&binary).unwrap_err();
    assert!(
        matches!(&err, WfV1Error::Encoding(e) if e == "binary/plain"),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "unsupported payload encoding 'binary/plain'"
    );

    let missing = Payload::default();
    let err = wf_v1::decode(&missing).unwrap_err();
    assert!(
        matches!(&err, WfV1Error::Encoding(e) if e.is_empty()),
        "{err:?}"
    );

    let mut bad = Payload::default();
    bad.metadata
        .insert("encoding".to_owned(), WF_V1_ENCODING.as_bytes().to_vec());
    bad.data = b"{nope".to_vec();
    let err = wf_v1::decode(&bad).unwrap_err();
    assert!(matches!(err, WfV1Error::Json(_)), "{err:?}");
    assert!(err.to_string().starts_with("payload is not JSON: "));
}
