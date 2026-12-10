//! Acceptance test for unit `W2-0a` session protocol routes (plan
//! v2-mistral-sdk, Kevin charter addendum seq 66866): the
//! `/v2/agents/sessions/{id}/...` protocol endpoints' wire shape against a
//! stub server. Deterministic: zero backoff base, no sleeps, no network
//! beyond the loopback stub.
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

use mistral_agents::Agents;
use mistral_agents::session_protocol::{
    CallbackResult, ForkSession, InstructionsDelete, InstructionsUpsert, PluginsSet, SessionCancel,
    ToolCall, TurnInterrupt, TurnStart, TurnSteer,
};
use mistral_api::{ApiKey, Client, Error, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn agents(base: &str) -> Agents {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    Agents::new(client)
}

#[tokio::test]
async fn fork_posts_camel_case_body_and_parses_session_id() {
    let stub = StubServer::start(vec![Reply::json(
        201,
        json!({"sessionId": "fork-1", "x": 1}),
    )])
    .await;
    let mut req = ForkSession::new("key-1");
    req.after_turn_id = Some("t-9".to_owned());
    req.agent_config = Some(json!({"model": "m"}));
    req.metadata = Some(Value::Null);
    let got = agents(&stub.base_url())
        .session_protocol()
        .fork("s1", &req)
        .await
        .unwrap();
    assert_eq!(got.session_id.as_deref(), Some("fork-1"));
    assert_eq!(got.extra.get("x"), Some(&json!(1)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/fork");
    assert_eq!(
        reqs[0].body,
        Some(json!({
            "idempotencyKey": "key-1",
            "afterTurnId": "t-9",
            "agentConfig": {"model": "m"},
            "metadata": null,
        }))
    );
}

#[tokio::test]
async fn fork_extra_collision_is_rejected_before_sending() {
    let stub = StubServer::start(vec![]).await;
    let mut req = ForkSession::new("k");
    req.extra.insert("idempotencyKey".to_owned(), json!("x"));
    let err = agents(&stub.base_url())
        .session_protocol()
        .fork("s1", &req)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn start_turn_sends_generated_key_and_optional_fields() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"turn": {"turnId": "t1"}, "lastEventId": "e7", "future": true}),
    )])
    .await;
    let req = TurnStart {
        message: Some(json!([{ "type": "text", "text": "hi" }])),
        output_type: Some(json!({"type": "json_schema"})),
        ..TurnStart::default()
    };
    let got = agents(&stub.base_url())
        .session_protocol()
        .start_turn("s1", &req)
        .await
        .unwrap();
    assert_eq!(got.last_event_id.as_deref(), Some("e7"));
    assert_eq!(got.turn, Some(json!({"turnId": "t1"})));
    assert_eq!(got.extra.get("future"), Some(&json!(true)));
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(body["source"], json!("agents_sdk"));
    assert_eq!(body["message"], json!([{ "type": "text", "text": "hi" }]));
    assert_eq!(body["outputType"], json!({"type": "json_schema"}));
    let key = body["idempotencyKey"].as_str().unwrap();
    assert_eq!(key.len(), 36);
    assert!(body.get("contextMessages").is_none());
    assert_eq!(stub.requests()[0].path, "/v2/agents/sessions/s1/turn/start");
}

#[tokio::test]
async fn steer_interrupt_and_cancel_hit_their_routes() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"accepted": true, "lastEventId": "e1"})),
        Reply::json(200, json!({"accepted": true, "lastEventId": "e2"})),
        Reply::json(200, json!({"accepted": true})),
    ])
    .await;
    let proto = agents(&stub.base_url()).session_protocol();
    let mut steer = TurnSteer::new("t1");
    steer.idempotency_key = Some("sk".to_owned());
    let got = proto.steer_turn("s1", &steer).await.unwrap();
    assert_eq!(got.accepted, Some(true));
    assert_eq!(got.last_event_id.as_deref(), Some("e1"));
    let mut interrupt = TurnInterrupt::new("t1");
    interrupt.reason = Some("stop".to_owned());
    let got = proto.interrupt_turn("s1", &interrupt).await.unwrap();
    assert_eq!(got.last_event_id.as_deref(), Some("e2"));
    let cancel = SessionCancel::default();
    let got = proto.cancel("s1", &cancel).await.unwrap();
    assert_eq!(got.accepted, Some(true));

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/turn/steer");
    assert_eq!(
        reqs[0].body,
        Some(json!({"idempotencyKey": "sk", "expectedTurnId": "t1", "source": "agents_sdk"}))
    );
    assert_eq!(reqs[1].path, "/v2/agents/sessions/s1/turn/interrupt");
    assert_eq!(
        reqs[1].body,
        Some(json!({"expectedTurnId": "t1", "reason": "stop", "source": "agents_sdk"}))
    );
    assert_eq!(reqs[2].path, "/v2/agents/sessions/s1/cancel");
    assert_eq!(reqs[2].body.clone().unwrap()["source"], json!("agents_sdk"));
}

#[tokio::test]
async fn instructions_plugins_tool_and_callback_hit_their_routes() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({"accepted": true})),
        Reply::json(200, json!({"accepted": true})),
        Reply::json(200, json!({"applied": true})),
        Reply::json(
            200,
            json!({
                "content": [{"type": "text", "text": "ok"}],
                "structuredContent": {"a": 1},
                "isError": false,
            }),
        ),
        Reply::json(200, json!({"accepted": true, "lastEventId": "e9"})),
    ])
    .await;
    let proto = agents(&stub.base_url()).session_protocol();
    let got = proto
        .upsert_instructions(
            "s1",
            &InstructionsUpsert::new("k1", "rules", json!("be brief")),
        )
        .await
        .unwrap();
    assert_eq!(got.accepted, Some(true));
    let got = proto
        .delete_instructions("s1", &InstructionsDelete::new("k2", "rules"))
        .await
        .unwrap();
    assert_eq!(got.accepted, Some(true));
    let got = proto
        .set_plugins("s1", &PluginsSet::new("k3", vec![json!({"name": "p"})]))
        .await
        .unwrap();
    assert_eq!(got.extra.get("applied"), Some(&json!(true)));
    let mut call = ToolCall::new("c1", "g", "t");
    call.arguments = json!({"x": 1});
    let got = proto.call_tool("s1", &call).await.unwrap();
    assert_eq!(got.structured_content, Some(json!({"a": 1})));
    assert_eq!(got.is_error, Some(false));
    assert_eq!(got.content.as_ref().map(Vec::len), Some(1));
    let got = proto
        .callback_result("s1", &CallbackResult::new(json!({"approved": true})))
        .await
        .unwrap();
    assert_eq!(got.last_event_id.as_deref(), Some("e9"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v2/agents/sessions/s1/instructions/upsert");
    assert_eq!(
        reqs[0].body,
        Some(
            json!({"idempotencyKey": "k1", "key": "rules", "content": "be brief", "source": "agents_sdk"})
        )
    );
    assert_eq!(reqs[1].path, "/v2/agents/sessions/s1/instructions/delete");
    assert_eq!(reqs[2].path, "/v2/agents/sessions/s1/plugins/set");
    assert_eq!(
        reqs[2].body.clone().unwrap()["plugins"],
        json!([{"name": "p"}])
    );
    assert_eq!(reqs[3].path, "/v2/agents/sessions/s1/tool/call");
    assert_eq!(
        reqs[3].body,
        Some(
            json!({"callId": "c1", "toolGroup": "g", "toolName": "t", "arguments": {"x": 1}, "source": "agents_sdk"})
        )
    );
    assert_eq!(reqs[4].path, "/v2/agents/sessions/s1/callback/result");
    assert_eq!(reqs[4].body, Some(json!({"result": {"approved": true}})));
}

#[tokio::test]
async fn protocol_rejects_a_bad_id_before_sending() {
    let stub = StubServer::start(vec![]).await;
    let err = agents(&stub.base_url())
        .session_protocol()
        .cancel("..", &SessionCancel::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "id" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}
