//! Contract tests for the MCP client integration
//! (`mistral-conversations::run::mcp`, feature `mcp`, port of client-python
//! extra/mcp) against a stub server and an in-memory transport.
//! Deterministic: zero backoff, no sleeps, loopback stub only.

#![cfg(feature = "mcp")]
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_lifetimes,
    clippy::elidable_lifetime_names,
    clippy::useless_format,
    missing_docs,
    reason = "test code"
)]

use std::sync::Arc;
use std::time::Duration;

use mistral_api::{ApiKey, Client, RequestOptions, RetryPolicy};
use mistral_conversations::Conversations;
use mistral_conversations::run::mcp::McpError;
use mistral_conversations::run::mcp::auth::{
    build_oauth_params, create_authorization_url, dynamic_client_registration, fetch_token,
    get_oauth_server_metadata, refresh_token,
};
use mistral_conversations::run::mcp::client::{McpClient, McpSseClient, McpStreamableHttpClient};
use mistral_conversations::run::mcp::transport::{
    MCP_PROTOCOL_VERSION, McpSession, SseServerParams, StreamableHttpServerParams, Transport,
    TransportFuture, TransportSink, TransportSource,
};
use mistral_conversations::run::{RunContext, RunInputs, ToolSpec};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};
use tokio::sync::mpsc;

/// An in-memory transport: `send` queues the responder's canned reply, so
/// the session's reader dispatches it.
struct LoopbackTransport {
    responder: fn(&Value) -> Value,
}

struct LoopbackSink {
    responder: fn(&Value) -> Value,
    tx: mpsc::UnboundedSender<Result<Value, McpError>>,
}

struct LoopbackSource {
    rx: mpsc::UnboundedReceiver<Result<Value, McpError>>,
}

impl LoopbackTransport {
    fn new(responder: fn(&Value) -> Value) -> Self {
        Self { responder }
    }
}

impl Transport for LoopbackTransport {
    type Sink = LoopbackSink;
    type Source = LoopbackSource;

    fn split(self) -> (Self::Sink, Self::Source) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            LoopbackSink {
                responder: self.responder,
                tx,
            },
            LoopbackSource { rx },
        )
    }
}

impl TransportSink for LoopbackSink {
    fn send<'a>(&'a mut self, message: &Value) -> TransportFuture<'a, Result<(), McpError>> {
        let message = message.clone();
        let responder = self.responder;
        let tx = self.tx.clone();
        Box::pin(async move {
            let reply = responder(&message);
            let _ = tx.send(Ok(reply));
            Ok(())
        })
    }
}

impl TransportSource for LoopbackSource {
    fn recv<'a>(&'a mut self) -> TransportFuture<'a, Option<Result<Value, McpError>>> {
        Box::pin(async move { self.rx.recv().await })
    }
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

#[tokio::test]
async fn session_call_matches_responses_by_id_and_reports_rpc_errors() {
    let transport = LoopbackTransport::new(|request| {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        match request.get("method").and_then(Value::as_str) {
            Some("tools/list") => rpc_result(
                &id,
                json!({"tools": [{"name": "echo", "description": "Echo", "inputSchema": {"type": "object"}}]}),
            ),
            Some("bad") => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}})
            }
            _ => rpc_result(&id, json!({})),
        }
    });
    let session = McpSession::connect(transport).await.unwrap();
    let tools = session.call("tools/list", json!({})).await.unwrap();
    assert_eq!(tools["tools"][0]["name"], json!("echo"));
    let error = session.call("bad", json!({})).await.unwrap_err();
    assert!(matches!(error, McpError::Rpc { code: -32601, .. }));
    session
        .notify("notifications/initialized", json!({}))
        .await
        .unwrap();
    session.close().await;
}

#[tokio::test]
async fn streamable_http_client_handshake_tools_and_call_against_stub() {
    let init = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":MCP_PROTOCOL_VERSION,"capabilities":{},"serverInfo":{"name":"stub","version":"0"}}});
    let tools = json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo","description":"Echo back","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]}});
    let call =
        json!({"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"hello world"}]}});
    let stub = StubServer::start(vec![
        Reply::json(200, init).with_header("mcp-session-id", "sess-1"),
        Reply::json(202, json!({})).with_header("mcp-session-id", "sess-1"),
        Reply::json(200, tools).with_header("mcp-session-id", "sess-1"),
        Reply::json(200, call).with_header("mcp-session-id", "sess-1"),
    ])
    .await;
    let params = StreamableHttpServerParams {
        url: format!("{}/mcp", stub.base_url()),
        ..Default::default()
    };
    let client = McpStreamableHttpClient::new(params, Some("test".to_owned()));
    client.initialize().await.unwrap();
    let tools = client.get_tools().await.unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].function.name, "echo");
    assert_eq!(tools[0].function.description.as_deref(), Some("Echo back"));
    let contents = client
        .execute_tool("echo", json!({"text": "hi"}))
        .await
        .unwrap();
    assert_eq!(contents[0].text, "hello world");
    // The session id header is sent back after initialize.
    let reqs = stub.requests();
    assert_eq!(reqs.len(), 4);
    assert_eq!(reqs[0].header("mcp-session-id"), None);
    assert_eq!(reqs[1].header("mcp-session-id"), Some("sess-1"));
    let body: Value = serde_json::from_str(&reqs[2].body_text()).unwrap();
    assert_eq!(body["method"], json!("tools/list"));
    let body: Value = serde_json::from_str(&reqs[3].body_text()).unwrap();
    assert_eq!(body["method"], json!("tools/call"));
    assert_eq!(body["params"]["name"], json!("echo"));
    client.close().await.unwrap();
}

#[tokio::test]
async fn sse_client_lists_tools_over_the_endpoint_event() {
    let endpoint = format!("event: endpoint\ndata: /messages\n\n");
    let tools_msg = format!(
        "event: message\ndata: {}\n\n",
        json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"ping","inputSchema":{"type":"object"}}]}})
    );
    let init_msg = format!(
        "event: message\ndata: {}\n\n",
        json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":MCP_PROTOCOL_VERSION,"capabilities":{}}})
    );
    // The GET stream sends endpoint, then the initialize response, then
    // the tools/list response; POSTs answer 202.
    let stub = StubServer::start(vec![
        Reply::chunks(
            200,
            vec![
                endpoint.into_bytes(),
                init_msg.into_bytes(),
                tools_msg.into_bytes(),
            ],
        )
        .with_header("content-type", "text/event-stream"),
        Reply::json(202, json!({})),
        Reply::json(202, json!({})),
        Reply::json(202, json!({})),
    ])
    .await;
    let params = SseServerParams {
        url: format!("{}/sse", stub.base_url()),
        headers: vec![],
        timeout: Duration::from_secs(5),
        sse_read_timeout: Duration::from_secs(5),
    };
    let client = McpSseClient::new(params, Some("sse-test".to_owned()));
    client.initialize().await.unwrap();
    let tools = client.get_tools().await.unwrap();
    assert_eq!(tools[0].function.name, "ping");
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/sse");
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/messages");
    let body: Value = serde_json::from_str(&reqs[1].body_text()).unwrap();
    assert_eq!(body["method"], json!("initialize"));
    let body: Value = serde_json::from_str(&reqs[3].body_text()).unwrap();
    assert_eq!(body["method"], json!("tools/list"));
    client.close().await.unwrap();
}

#[tokio::test]
async fn mcp_client_registers_tools_into_run_context() {
    let init = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":MCP_PROTOCOL_VERSION,"capabilities":{}}});
    let tools = json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}},{"name":"skip_me","inputSchema":{"type":"object"}}]}});
    let stub = StubServer::start(vec![
        Reply::json(200, init),
        Reply::json(202, json!({})),
        Reply::json(200, tools),
    ])
    .await;
    let params = StreamableHttpServerParams {
        url: format!("{}/mcp", stub.base_url()),
        ..Default::default()
    };
    let client: Arc<dyn McpClient> = Arc::new(McpStreamableHttpClient::new(params, None));
    let mut ctx = RunContext::new().with_model("m");
    ctx.register_mcp_client(
        client,
        Some(mistral_conversations::run::McpToolFilter {
            include: vec!["echo".to_owned()],
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(ctx.tool_names(), vec!["echo"]);
    assert_eq!(ctx.get_tools().len(), 1);
}

#[tokio::test]
async fn run_executes_mcp_tool_through_the_context() {
    let init = json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":MCP_PROTOCOL_VERSION,"capabilities":{}}});
    let tools = json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}});
    let call = json!({"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"pong"}]}});
    let conv = json!({"object":"conversation.response","conversation_id":"c1","outputs":[
        {"type":"function.call","id":"fc1","tool_call_id":"tc1","name":"echo","arguments":"{}"}
    ]});
    let conv2 = json!({"object":"conversation.response","conversation_id":"c1","outputs":[
        {"type":"message.output","id":"e1","role":"assistant","content":"done"}
    ]});
    let stub = StubServer::start(vec![
        Reply::json(200, init),
        Reply::json(202, json!({})),
        Reply::json(200, tools),
        Reply::json(200, conv),
        Reply::json(200, call),
        Reply::json(200, conv2),
    ])
    .await;
    let mcp_params = StreamableHttpServerParams {
        url: format!("{}/mcp", stub.base_url()),
        ..Default::default()
    };
    let client: Arc<dyn McpClient> = Arc::new(McpStreamableHttpClient::new(mcp_params, None));
    let mut ctx = RunContext::new().with_model("mistral-large-latest");
    ctx.register_mcp_client(client, None).await.unwrap();

    let api_client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(stub.base_url())
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    let result = Conversations::new(api_client)
        .run(
            &mut ctx,
            RunInputs::text("ping"),
            &RequestOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(result.output_as_text().unwrap(), "done");
    assert!(result.output_entries.iter().any(|entry| matches!(
        entry,
        mistral_conversations::Entry::FunctionResult(r) if r.result.as_deref() == Some(json!([{"type":"text","text":"pong"}]).to_string().as_str())
    )));
}

#[tokio::test]
async fn oauth_metadata_registration_and_token_exchange_against_stub() {
    let stub = StubServer::start(vec![
        Reply::json(404, json!({"error": "no metadata"})),
        Reply::json(404, json!({"error": "no metadata"})),
        Reply::json(200, json!({"client_id": "cid", "client_secret": "sec"})),
        Reply::json(200, json!({"access_token": "at", "token_type": "Bearer", "refresh_token": "rt", "expires_in": 3600})),
        Reply::json(200, json!({"access_token": "at2", "token_type": "Bearer"})),
    ])
    .await;
    let base = stub.base_url();
    let meta = get_oauth_server_metadata(&base).await.unwrap();
    assert_eq!(meta["token_endpoint"], json!(format!("{base}/token")));
    assert_eq!(
        meta["authorization_endpoint"],
        json!(format!("{base}/authorize"))
    );

    let params = build_oauth_params(
        &base,
        "https://app.example/callback",
        None,
        None,
        Some(vec!["mcp".to_owned()]),
    )
    .await
    .unwrap();
    assert_eq!(params.client_id, "cid");
    assert_eq!(params.client_secret, "sec");
    assert_eq!(
        params.scheme.refresh_url.as_deref(),
        Some(format!("{base}/token").as_str())
    );

    let url = create_authorization_url(
        &params.scheme,
        "https://app.example/callback",
        "st-1",
        &params.client_id,
    );
    assert!(url.starts_with(&format!("{base}/authorize?")));
    assert!(url.contains("response_type=code"));
    assert!(url.contains("state=st-1"));
    assert!(url.contains("scope=mcp"));

    let token = fetch_token(
        &format!("{base}/token"),
        "code-1",
        "https://app.example/callback",
        "cid",
        "sec",
    )
    .await
    .unwrap();
    assert_eq!(token.access_token, "at");
    assert_eq!(token.refresh_token.as_deref(), Some("rt"));
    let refreshed = refresh_token(&format!("{base}/token"), "rt", "cid", "sec")
        .await
        .unwrap();
    assert_eq!(refreshed.access_token, "at2");

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/.well-known/oauth-authorization-server");
    assert_eq!(reqs[1].path, "/.well-known/oauth-authorization-server");
    assert_eq!(reqs[2].path, "/register");
    let reg_body: Value = serde_json::from_str(&reqs[2].body_text()).unwrap();
    assert_eq!(reg_body["client_name"], json!("MistralSDKClient"));
    let token_body = reqs[3].body_text();
    assert!(token_body.contains("grant_type=authorization_code"));
    assert!(token_body.contains("code=code-1"));
    assert!(reqs[4].body_text().contains("grant_type=refresh_token"));
}

#[tokio::test]
async fn oauth_falls_back_to_default_endpoints_without_metadata() {
    let stub = StubServer::start(vec![Reply::json(404, json!({"error": "not found"}))]).await;
    let meta = get_oauth_server_metadata(&stub.base_url()).await.unwrap();
    assert_eq!(
        meta["authorization_endpoint"],
        json!(format!("{}/authorize", stub.base_url()))
    );
    assert_eq!(
        meta["token_endpoint"],
        json!(format!("{}/token", stub.base_url()))
    );
}

#[tokio::test]
async fn dynamic_registration_error_is_an_auth_error() {
    let stub = StubServer::start(vec![Reply::json(400, json!({"error": "invalid_client"}))]).await;
    let error =
        dynamic_client_registration(&format!("{}/register", stub.base_url()), "https://app/cb")
            .await
            .unwrap_err();
    assert!(matches!(error, McpError::Auth(_)));
}

#[test]
fn tool_spec_builds_the_wire_function_tool() {
    let spec = ToolSpec::new("f", "does f", json!({"type":"object"}));
    let tool = spec.tool();
    let value = serde_json::to_value(&tool).unwrap();
    assert_eq!(value["type"], json!("function"));
    assert_eq!(value["function"]["name"], json!("f"));
    assert_eq!(value["function"]["parameters"]["type"], json!("object"));
}
