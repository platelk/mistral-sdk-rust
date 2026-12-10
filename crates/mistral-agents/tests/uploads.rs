//! Lead-written acceptance test for Wave 2 unit W2-0b (plan
//! v2-mistral-sdk): the upload endpoints (reserve, read, raw-bytes content
//! PUT, session-scoped read and streaming download) and the typed
//! approval/auth callback helpers, against a stub server. Deterministic:
//! zero backoff base, no sleeps, no network beyond the loopback stub.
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

use bytes::Bytes;
use futures_util::StreamExt;
use mistral_agents::Agents;
use mistral_agents::callbacks::{
    ApprovalAnswer, ApprovalScope, AuthResult, CallbackKind, CallbackResult, SessionCallback,
};
use mistral_agents::uploads::{OwnedUploadStatus, RequestUpload, UploadScanStatus};
use mistral_api::{ApiKey, Client, Error, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn agents(base: &str, max_retries: u32) -> Agents {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    Agents::new(client)
}

#[tokio::test]
async fn request_upload_posts_the_reservation_and_parses_201() {
    let stub = StubServer::start(vec![Reply::json(
        201,
        json!({
            "upload_id": "up-1",
            "expires_at": "2026-12-10T12:00:00Z",
            "extra_field": true,
        }),
    )])
    .await;
    let req = RequestUpload::new("report.pdf", "application/pdf", 1024).idempotency_key("key-1");
    let res = agents(&stub.base_url(), 0)
        .uploads()
        .request_upload(&req)
        .await
        .unwrap();
    assert_eq!(res.upload_id, "up-1");
    assert_eq!(res.expires_at.as_deref(), Some("2026-12-10T12:00:00Z"));
    assert_eq!(res.extra.get("extra_field"), Some(&json!(true)));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/uploads");
    assert_eq!(reqs[0].header("content-type"), Some("application/json"));
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "name": "report.pdf",
            "mime_type": "application/pdf",
            "size_bytes": 1024,
            "idempotency_key": "key-1",
        }))
    );
}

#[tokio::test]
async fn request_upload_generates_an_idempotency_key() {
    let stub = StubServer::start(vec![Reply::json(201, json!({"upload_id": "up-2"}))]).await;
    let res = agents(&stub.base_url(), 0)
        .uploads()
        .request_upload(&RequestUpload::new("a.txt", "text/plain", 3))
        .await
        .unwrap();
    assert_eq!(res.upload_id, "up-2");
    let body = stub.requests()[0].body.clone().unwrap();
    let key = body.get("idempotency_key").and_then(Value::as_str).unwrap();
    assert_eq!(key.len(), 36, "a UUID v4 string: {key}");
}

#[tokio::test]
async fn get_owned_upload_reads_metadata_and_status() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "upload_id": "up-1",
            "name": "report.pdf",
            "mime_type": "application/pdf",
            "size_bytes": 1024,
            "status": "attachable",
        }),
    )])
    .await;
    let res = agents(&stub.base_url(), 0)
        .uploads()
        .get_owned_upload("up-1")
        .await
        .unwrap();
    assert_eq!(res.upload_id, "up-1");
    assert_eq!(res.name.as_deref(), Some("report.pdf"));
    assert_eq!(res.mime_type.as_deref(), Some("application/pdf"));
    assert_eq!(res.size_bytes, Some(1024));
    assert_eq!(res.status, Some(OwnedUploadStatus::Attachable));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/uploads/up-1");
}

#[tokio::test]
async fn owned_upload_status_round_trips_unknown_values() {
    for (wire, status) in [
        ("awaiting_content", OwnedUploadStatus::AwaitingContent),
        ("attachable", OwnedUploadStatus::Attachable),
        ("rejected", OwnedUploadStatus::Rejected),
        ("weird", OwnedUploadStatus::Unknown("weird".to_owned())),
    ] {
        let decoded: OwnedUploadStatus = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(decoded, status);
        assert_eq!(serde_json::to_value(&decoded).unwrap(), json!(wire));
    }
}

#[tokio::test]
async fn put_content_sends_raw_bytes_with_the_mime_content_type() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "upload_id": "up-1",
            "scan_status": "cleared",
            "resource_link": {
                "type": "resource_link",
                "uri": "upload://up-1",
                "name": "report.pdf",
                "media_type": "application/pdf",
                "size": 5,
            },
        }),
    )])
    .await;
    let res = agents(&stub.base_url(), 0)
        .uploads()
        .put_content("up-1", Bytes::from_static(b"hello"), "application/pdf")
        .await
        .unwrap();
    assert_eq!(res.upload_id, "up-1");
    assert_eq!(res.scan_status, Some(UploadScanStatus::Cleared));
    let link = res.resource_link.unwrap();
    assert_eq!(link.uri.as_deref(), Some("upload://up-1"));
    assert_eq!(link.name.as_deref(), Some("report.pdf"));
    assert_eq!(link.media_type.as_deref(), Some("application/pdf"));
    assert_eq!(link.size, Some(5));
    assert_eq!(link.extra.get("type"), Some(&json!("resource_link")));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "PUT");
    assert_eq!(reqs[0].path, "/v2/agents/uploads/up-1/content");
    assert_eq!(reqs[0].header("content-type"), Some("application/pdf"));
    assert_eq!(reqs[0].header("content-length"), Some("5"));
    assert_eq!(reqs[0].body_raw, b"hello");
}

#[tokio::test]
async fn put_content_rejects_a_bad_mime_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let err = agents(&stub.base_url(), 0)
        .uploads()
        .put_content("up-1", Bytes::from_static(b"x"), "not a mime")
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "mime" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn session_upload_routes_use_both_ids_as_path_segments() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({
                "upload_id": "up 1",
                "name": "a.png",
                "mime_type": "image/png",
                "size_bytes": 9,
            }),
        ),
        Reply::chunks(200, vec![b"abc".to_vec(), b"def".to_vec()])
            .with_header("content-type", "image/png")
            .with_header("content-length", "6")
            .with_header("content-disposition", "attachment; filename*=UTF-8''a.png"),
    ])
    .await;
    let uploads = agents(&stub.base_url(), 0).uploads();

    let meta = uploads.get_session_upload("s 1", "up 1").await.unwrap();
    assert_eq!(meta.upload_id, "up 1");
    assert_eq!(meta.name.as_deref(), Some("a.png"));
    assert_eq!(meta.size_bytes, Some(9));

    let mut download = uploads
        .download_session_upload("s 1", "up 1")
        .await
        .unwrap();
    assert_eq!(download.status(), 200);
    let headers = download.headers();
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "content-type" && v == "image/png")
    );
    let mut body = Vec::new();
    while let Some(chunk) = download.next().await {
        body.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(body, b"abcdef");

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s%201/uploads/up%201");
    assert_eq!(reqs[1].method, "GET");
    assert_eq!(
        reqs[1].path,
        "/v2/agents/sessions/s%201/uploads/up%201/content"
    );
}

#[tokio::test]
async fn upload_ids_are_validated_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let uploads = agents(&stub.base_url(), 0).uploads();
    for id in ["", ".", ".."] {
        let err = uploads.get_owned_upload(id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "upload_id" }),
            "{err:?}"
        );
        let err = uploads
            .put_content(id, Bytes::from_static(b"x"), "text/plain")
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "upload_id" }),
            "{err:?}"
        );
        let err = uploads.get_session_upload("s1", id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "upload_id" }),
            "{err:?}"
        );
        let err = uploads.download_session_upload("s1", id).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "upload_id" }),
            "{err:?}"
        );
        let err = uploads.get_session_upload(id, "up1").await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn upload_responses_are_lenient_and_round_trip() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"upload_id": "up-1", "status": "future_status", "n": null}),
        ),
        Reply::json(200, json!({})),
    ])
    .await;
    let uploads = agents(&stub.base_url(), 0).uploads();
    let res = uploads.get_owned_upload("up-1").await.unwrap();
    assert_eq!(
        res.status,
        Some(OwnedUploadStatus::Unknown("future_status".to_owned()))
    );
    assert!(res.name.is_none());
    // A decoded object without explicit nulls re-serialises equal to the input.
    let mut value = json!({"upload_id": "up-1", "status": "future_status", "n": null});
    // An explicit null is not required to survive; drop it before comparing.
    value.as_object_mut().unwrap().remove("n");
    let decoded: mistral_agents::uploads::OwnedUploadResponse =
        serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), value);

    let empty = uploads.get_owned_upload("up-1").await.unwrap();
    assert_eq!(empty.upload_id, "");
    assert!(empty.status.is_none());
}

#[test]
fn approval_callback_view_takes_typed_fields_out_of_extra() {
    let callback: SessionCallback = serde_json::from_value(json!({
        "id": "cb1",
        "kind": "approval",
        "turn_id": "t1",
        "tool_call_id": "tc1",
        "tool_id": "perm-1",
        "name": "shell",
        "tool_kind": "mcp",
        "title": "Run rm?",
        "description": "remove files",
        "input": {"cmd": "rm -rf /"},
        "hook": "pre_tool_call",
    }))
    .unwrap();
    let approval = callback.as_approval().unwrap();
    assert_eq!(approval.id, "cb1");
    assert_eq!(approval.turn_id.as_deref(), Some("t1"));
    assert_eq!(approval.tool_call_id.as_deref(), Some("tc1"));
    assert_eq!(approval.tool_id.as_deref(), Some("perm-1"));
    assert_eq!(approval.name.as_deref(), Some("shell"));
    assert_eq!(approval.tool_kind.as_deref(), Some("mcp"));
    assert_eq!(approval.title.as_deref(), Some("Run rm?"));
    assert_eq!(approval.description.as_deref(), Some("remove files"));
    assert_eq!(approval.input, Some(json!({"cmd": "rm -rf /"})));
    assert_eq!(approval.extra.get("hook"), Some(&json!("pre_tool_call")));
    assert!(approval.extra.get("tool_call_id").is_none());

    // A non-approval callback has no approval view.
    let other: SessionCallback =
        serde_json::from_value(json!({"id": "cb2", "kind": "auth"})).unwrap();
    assert!(other.as_approval().is_none());
}

#[test]
fn auth_callback_view_parses_requests() {
    let callback: SessionCallback = serde_json::from_value(json!({
        "id": "cb9",
        "kind": "auth",
        "tool_call_id": "tc9",
        "requests": [
            {"source": "connector", "id": "github", "name": "GitHub", "mode": "connect"},
            {"source": "mcp", "id": "srv", "extra_req": 1},
        ],
        "reason": "needs access",
    }))
    .unwrap();
    let auth = callback.as_auth().unwrap();
    assert_eq!(auth.id, "cb9");
    assert_eq!(auth.tool_call_id.as_deref(), Some("tc9"));
    assert_eq!(auth.reason.as_deref(), Some("needs access"));
    assert_eq!(auth.requests.len(), 2);
    assert_eq!(auth.requests[0].source.as_deref(), Some("connector"));
    assert_eq!(auth.requests[0].id.as_deref(), Some("github"));
    assert_eq!(auth.requests[0].name.as_deref(), Some("GitHub"));
    assert_eq!(auth.requests[0].mode.as_deref(), Some("connect"));
    assert_eq!(auth.requests[1].source.as_deref(), Some("mcp"));
    assert_eq!(auth.requests[1].extra.get("extra_req"), Some(&json!(1)));

    let approval: SessionCallback =
        serde_json::from_value(json!({"id": "cb1", "kind": "approval"})).unwrap();
    assert!(approval.as_auth().is_none());
}

#[test]
fn approval_answer_serialises_with_the_decision_tag() {
    assert_eq!(
        serde_json::to_value(ApprovalAnswer::allow()).unwrap(),
        json!({"decision": "allow", "scope": "once"})
    );
    assert_eq!(
        serde_json::to_value(ApprovalAnswer::allow_session()).unwrap(),
        json!({"decision": "allow", "scope": "session"})
    );
    assert_eq!(
        serde_json::to_value(ApprovalAnswer::deny("nope")).unwrap(),
        json!({"decision": "deny", "reason": "nope"})
    );
    assert_eq!(
        serde_json::to_value(ApprovalAnswer::deny_without_reason()).unwrap(),
        json!({"decision": "deny"})
    );
    assert_eq!(
        serde_json::to_value(ApprovalScope::Session).unwrap(),
        json!("session")
    );
}

#[test]
fn auth_result_serialises_and_omits_empty_next_steps() {
    let result = AuthResult::new()
        .connect("github")
        .deny("slack")
        .next_steps("retry without slack");
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({
            "connected": ["github"],
            "denied": ["slack"],
            "next_steps": "retry without slack",
        })
    );
    assert_eq!(
        serde_json::to_value(AuthResult::new()).unwrap(),
        json!({"connected": [], "denied": []})
    );
}

#[tokio::test]
async fn typed_answers_land_in_the_submit_body_output() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"callback_id": "cb1"})),
        Reply::json(200, json!({"callback_id": "cb9"})),
    ])
    .await;
    let cbs = agents(&stub.base_url(), 0).callbacks();

    cbs.submit(
        "s1",
        "cb1",
        &CallbackResult::approval(&ApprovalAnswer::allow_session()),
    )
    .await
    .unwrap();
    cbs.submit(
        "s1",
        "cb9",
        &CallbackResult::auth(&AuthResult::new().connect("github")),
    )
    .await
    .unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/callbacks/cb1");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(
        body.pointer("/result/payload/result/output/value"),
        Some(&json!({"decision": "allow", "scope": "session"}))
    );
    assert_eq!(
        body.pointer("/result/payload/result/output/status"),
        Some(&json!("completed"))
    );
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(
        body.pointer("/result/payload/result/output/value"),
        Some(&json!({"connected": ["github"], "denied": []}))
    );
}

#[test]
fn callback_kind_still_covers_the_typed_kinds() {
    assert_eq!(CallbackKind::Approval.as_str(), "approval");
    assert_eq!(CallbackKind::Auth.as_str(), "auth");
}
