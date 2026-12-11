//! The MCP client: a port of client-python `extra/mcp/base.py`
//! (`MCPClientProtocol` / `MCPClientBase`) with the concrete stdio / SSE /
//! streamable-HTTP clients of `extra/mcp/stdio.py`, `sse.py` and
//! `streamable_http.py`.

use std::future::Future;
use std::pin::Pin;

use mistral_api::chat::Tool;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::McpError;
use super::auth::{
    OAuthParams, OAuthToken, build_oauth_params, create_authorization_url, fetch_token,
    refresh_token,
};
use super::transport::{
    MCP_PROTOCOL_VERSION, McpSession, SseServerParams, SseTransport, StdioServerParams,
    StdioTransport, StreamableHttpServerParams, StreamableHttpTransport, Transport,
};
use crate::run::tools::{RunTool, ToolFuture};

/// A boxed future of an [`McpClient`] method.
pub type McpFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, McpError>> + Send + 'a>>;

/// An MCP client that converts MCP artifacts to Mistral format (Python
/// `MCPClientProtocol`).
pub trait McpClient: Send + Sync {
    /// The client name.
    fn name(&self) -> &str;
    /// Initializes the MCP session (idempotent).
    fn initialize(&self) -> McpFuture<'_, ()>;
    /// Closes the session.
    fn close(&self) -> McpFuture<'_, ()>;
    /// Lists the server's tools as Mistral function tools.
    fn get_tools(&self) -> McpFuture<'_, Vec<Tool>>;
    /// Calls a tool; only text content is supported (Python raises
    /// `MCPException` for other content blocks).
    fn execute_tool<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, Vec<McpTextContent>>;
    /// Gets a prompt as system/assistant messages.
    fn get_system_prompt<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, McpSystemPrompt>;
    /// Lists the server's prompts.
    fn list_system_prompts(&self) -> McpFuture<'_, Value>;
}

/// A text content block of a tool result: `{"type":"text","text":..}`
/// (Python `TextChunkTypedDict`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTextContent {
    /// The block type, `"text"`.
    #[serde(rename = "type")]
    pub content_type: String,
    /// The text.
    pub text: String,
}

impl McpTextContent {
    /// A text block.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            content_type: "text".to_owned(),
            text: text.into(),
        }
    }
}

/// A prompt rendered as messages (Python `MCPSystemPrompt`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSystemPrompt {
    /// The prompt description.
    pub description: Option<String>,
    /// The messages: `{"role": .., "content": {"type":"text","text":..}}`.
    pub messages: Vec<Value>,
}

/// Runs `initialize` + `notifications/initialized` on a fresh session.
async fn mcp_initialize<T: Transport>(
    slot: &Mutex<Option<McpSession<T>>>,
    name: &str,
    transport: T,
) -> Result<(), McpError> {
    let session = McpSession::connect(transport).await?;
    session
        .call(
            "initialize",
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": name, "version": env!("CARGO_PKG_VERSION")},
            }),
        )
        .await?;
    session
        .notify("notifications/initialized", json!({}))
        .await?;
    *slot.lock().await = Some(session);
    Ok(())
}

/// Runs a session call, initializing on demand.
async fn with_session<T: Transport, R>(
    slot: &Mutex<Option<McpSession<T>>>,
    f: impl FnOnce(McpSession<T>) -> Pin<Box<dyn Future<Output = Result<R, McpError>> + Send>>,
) -> Result<R, McpError> {
    let session = slot
        .lock()
        .await
        .clone()
        .ok_or_else(|| McpError::Protocol("mcp client is not initialized".to_owned()))?;
    f(session).await
}

/// Lists the server's tools as Mistral function tools (Python
/// `MCPClientBase.get_tools`).
async fn mcp_get_tools<T: Transport>(
    slot: &Mutex<Option<McpSession<T>>>,
) -> Result<Vec<Tool>, McpError> {
    with_session(slot, |session| {
        Box::pin(async move {
            let result = session.call("tools/list", json!({})).await?;
            let tools = result
                .get("tools")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut converted = Vec::with_capacity(tools.len());
            for tool in tools {
                let name = tool
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let description = tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let parameters = tool
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                converted.push(Tool::function(name, description, parameters));
            }
            Ok(converted)
        })
    })
    .await
}

/// Calls a tool and converts the text content blocks (Python
/// `MCPClientBase.execute_tool` + `_convert_content_list`).
async fn mcp_execute_tool<T: Transport>(
    slot: &Mutex<Option<McpSession<T>>>,
    name: String,
    arguments: Value,
) -> Result<Vec<McpTextContent>, McpError> {
    with_session(slot, |session| {
        Box::pin(async move {
            let result = session
                .call("tools/call", json!({"name": name, "arguments": arguments}))
                .await?;
            let contents = result
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut converted = Vec::with_capacity(contents.len());
            for content in contents {
                if content.get("type").and_then(Value::as_str) != Some("text") {
                    return Err(McpError::Protocol(
                        "only supporting text tool responses for now".to_owned(),
                    ));
                }
                converted.push(McpTextContent::new(
                    content.get("text").and_then(Value::as_str).unwrap_or(""),
                ));
            }
            Ok(converted)
        })
    })
    .await
}

/// A stdio MCP client (Python `MCPClientSTDIO`).
pub struct McpStdioClient {
    name: String,
    params: StdioServerParams,
    session: Mutex<Option<McpSession<StdioTransport>>>,
}

impl McpStdioClient {
    /// A stdio client for the given server params.
    #[must_use]
    pub fn new(params: StdioServerParams, name: Option<String>) -> Self {
        Self {
            name: name.unwrap_or_else(|| "McpStdioClient".to_owned()),
            params,
            session: Mutex::new(None),
        }
    }
}

impl McpClient for McpStdioClient {
    fn name(&self) -> &str {
        &self.name
    }

    fn initialize(&self) -> McpFuture<'_, ()> {
        Box::pin(async move {
            if self.session.lock().await.is_some() {
                return Ok(());
            }
            let transport = StdioTransport::spawn(&self.params).await?;
            mcp_initialize(&self.session, &self.name, transport).await
        })
    }

    fn close(&self) -> McpFuture<'_, ()> {
        Box::pin(async move {
            if let Some(session) = self.session.lock().await.take() {
                session.close().await;
            }
            Ok(())
        })
    }

    fn get_tools(&self) -> McpFuture<'_, Vec<Tool>> {
        Box::pin(mcp_get_tools(&self.session))
    }

    fn execute_tool<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, Vec<McpTextContent>> {
        Box::pin(mcp_execute_tool(&self.session, name.to_owned(), arguments))
    }

    fn get_system_prompt<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, McpSystemPrompt> {
        let name = name.to_owned();
        Box::pin(async move {
            with_session(&self.session, |session| {
                Box::pin(async move {
                    let result = session
                        .call("prompts/get", json!({"name": name, "arguments": arguments}))
                        .await?;
                    let messages = result
                        .get("messages")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|message| {
                            let content = message.get("content").cloned().unwrap_or(Value::Null);
                            json!({"role": message.get("role").cloned().unwrap_or(Value::Null), "content": content})
                        })
                        .collect();
                    Ok(McpSystemPrompt {
                        description: result
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        messages,
                    })
                })
            })
            .await
        })
    }

    fn list_system_prompts(&self) -> McpFuture<'_, Value> {
        Box::pin(async move {
            with_session(&self.session, |session| {
                Box::pin(async move { session.call("prompts/list", json!({})).await })
            })
            .await
        })
    }
}

/// A streamable-HTTP MCP client (Python `MCPClientStreamableHTTP`).
pub struct McpStreamableHttpClient {
    name: String,
    params: StreamableHttpServerParams,
    session: Mutex<Option<McpSession<StreamableHttpTransport>>>,
}

impl McpStreamableHttpClient {
    /// A streamable-HTTP client for the given server params.
    #[must_use]
    pub fn new(params: StreamableHttpServerParams, name: Option<String>) -> Self {
        Self {
            name: name.unwrap_or_else(|| "McpStreamableHttpClient".to_owned()),
            params,
            session: Mutex::new(None),
        }
    }
}

impl McpClient for McpStreamableHttpClient {
    fn name(&self) -> &str {
        &self.name
    }

    fn initialize(&self) -> McpFuture<'_, ()> {
        Box::pin(async move {
            if self.session.lock().await.is_some() {
                return Ok(());
            }
            let transport = StreamableHttpTransport::new(&self.params)?;
            mcp_initialize(&self.session, &self.name, transport).await
        })
    }

    fn close(&self) -> McpFuture<'_, ()> {
        Box::pin(async move {
            if let Some(session) = self.session.lock().await.take() {
                session.close().await;
            }
            Ok(())
        })
    }

    fn get_tools(&self) -> McpFuture<'_, Vec<Tool>> {
        Box::pin(mcp_get_tools(&self.session))
    }

    fn execute_tool<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, Vec<McpTextContent>> {
        Box::pin(mcp_execute_tool(&self.session, name.to_owned(), arguments))
    }

    fn get_system_prompt<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, McpSystemPrompt> {
        let name = name.to_owned();
        Box::pin(async move {
            with_session(&self.session, |session| {
                Box::pin(async move {
                    let result = session
                        .call("prompts/get", json!({"name": name, "arguments": arguments}))
                        .await?;
                    let messages = result
                        .get("messages")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|message| {
                            json!({"role": message.get("role").cloned().unwrap_or(Value::Null), "content": message.get("content").cloned().unwrap_or(Value::Null)})
                        })
                        .collect();
                    Ok(McpSystemPrompt {
                        description: result
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        messages,
                    })
                })
            })
            .await
        })
    }

    fn list_system_prompts(&self) -> McpFuture<'_, Value> {
        Box::pin(async move {
            with_session(&self.session, |session| {
                Box::pin(async move { session.call("prompts/list", json!({})).await })
            })
            .await
        })
    }
}

/// An SSE MCP client with OAuth2 support (Python `MCPClientSSE`).
pub struct McpSseClient {
    name: String,
    params: SseServerParams,
    oauth_params: Mutex<Option<OAuthParams>>,
    auth_token: Mutex<Option<OAuthToken>>,
    session: Mutex<Option<McpSession<SseTransport>>>,
}

impl McpSseClient {
    /// An SSE client for the given server params.
    #[must_use]
    pub fn new(params: SseServerParams, name: Option<String>) -> Self {
        Self {
            name: name.unwrap_or_else(|| "McpSseClient".to_owned()),
            params,
            oauth_params: Mutex::new(None),
            auth_token: Mutex::new(None),
            session: Mutex::new(None),
        }
    }

    /// The base URL of the server (the SSE url without a trailing `/sse`).
    #[must_use]
    pub fn base_url(&self) -> String {
        self.params
            .url
            .trim_end_matches('/')
            .trim_end_matches("/sse")
            .to_owned()
    }

    /// Sets the OAuth params (Python `set_oauth_params`).
    pub async fn set_oauth_params(&self, oauth_params: OAuthParams) {
        *self.oauth_params.lock().await = Some(oauth_params);
    }

    /// Sets the auth token (Python `set_auth_token`).
    pub async fn set_auth_token(&self, token: OAuthToken) {
        *self.auth_token.lock().await = Some(token);
    }

    /// Builds the authorization URL and state for the OAuth flow (Python
    /// `get_auth_url_and_state`).
    pub async fn get_auth_url_and_state(
        &self,
        redirect_url: &str,
    ) -> Result<(String, String), McpError> {
        let oauth_params = self
            .oauth_params
            .lock()
            .await
            .clone()
            .ok_or_else(|| McpError::Auth("no oauth params set".to_owned()))?;
        let state = uuid_state();
        let url = create_authorization_url(
            &oauth_params.scheme,
            redirect_url,
            &state,
            &oauth_params.client_id,
        );
        Ok((url, state))
    }

    /// Exchanges an authorization response for a token (Python
    /// `get_token_from_auth_response`).
    pub async fn get_token_from_auth_response(
        &self,
        authorization_response: &str,
        redirect_url: &str,
        state: &str,
    ) -> Result<OAuthToken, McpError> {
        let oauth_params = self
            .oauth_params
            .lock()
            .await
            .clone()
            .ok_or_else(|| McpError::Auth("no oauth params set".to_owned()))?;
        let code = authorization_code(authorization_response, state)?;
        let token = fetch_token(
            &oauth_params.scheme.token_url,
            &code,
            redirect_url,
            &oauth_params.client_id,
            &oauth_params.client_secret,
        )
        .await?;
        self.set_auth_token(token.clone()).await;
        Ok(token)
    }

    /// Refreshes the auth token (Python `refresh_auth_token`).
    pub async fn refresh_auth_token(&self) -> Result<(), McpError> {
        let oauth_params = self
            .oauth_params
            .lock()
            .await
            .clone()
            .ok_or_else(|| McpError::Auth("no oauth params set".to_owned()))?;
        let refresh_url = oauth_params
            .scheme
            .refresh_url
            .clone()
            .ok_or_else(|| McpError::Auth("no refresh url in the oauth scheme".to_owned()))?;
        let token = self
            .auth_token
            .lock()
            .await
            .clone()
            .ok_or_else(|| McpError::Auth("no auth token set".to_owned()))?;
        let refresh_value = token
            .refresh_token
            .clone()
            .ok_or_else(|| McpError::Auth("no refresh token".to_owned()))?;
        let new_token = refresh_token(
            &refresh_url,
            &refresh_value,
            &oauth_params.client_id,
            &oauth_params.client_secret,
        )
        .await?;
        self.set_auth_token(new_token).await;
        Ok(())
    }

    /// Whether the server answers the SSE endpoint with 401 (Python
    /// `requires_auth`).
    pub async fn requires_auth(&self) -> Result<bool, McpError> {
        let client = reqwest::Client::builder()
            .timeout(self.params.timeout)
            .build()
            .map_err(|error| McpError::Transport(error.to_string()))?;
        let mut request = client.get(&self.params.url);
        for (name, value) in self.headers().await {
            request = request.header(name, value);
        }
        let response = request
            .send()
            .await
            .map_err(|error| McpError::Transport(format!("requires_auth: {error}")))?;
        Ok(response.status() == reqwest::StatusCode::UNAUTHORIZED)
    }

    /// Builds the headers of the SSE requests: the params' headers plus the
    /// bearer token when set (Python `_format_headers`).
    async fn headers(&self) -> Vec<(String, String)> {
        let mut headers = self.params.headers.clone();
        if let Some(token) = self.auth_token.lock().await.as_ref() {
            headers.push((
                "authorization".to_owned(),
                format!("Bearer {}", token.access_token),
            ));
        }
        headers
    }

    /// Builds OAuth params for this server, discovering the metadata and
    /// dynamically registering the client when no credentials are given
    /// (Python `build_oauth_params`).
    pub async fn build_oauth_params(
        &self,
        redirect_url: &str,
        client_id: Option<String>,
        client_secret: Option<String>,
        scope: Option<Vec<String>>,
    ) -> Result<OAuthParams, McpError> {
        build_oauth_params(
            &self.base_url(),
            redirect_url,
            client_id,
            client_secret,
            scope,
        )
        .await
    }
}

impl McpClient for McpSseClient {
    fn name(&self) -> &str {
        &self.name
    }

    fn initialize(&self) -> McpFuture<'_, ()> {
        Box::pin(async move {
            if self.session.lock().await.is_some() {
                return Ok(());
            }
            let mut params = self.params.clone();
            params.headers = self.headers().await;
            let transport = SseTransport::connect(&params)
                .await
                .map_err(|error| match error {
                    McpError::AuthRequired => McpError::Auth(
                        "authentication required but no auth params provided".to_owned(),
                    ),
                    other => other,
                })?;
            mcp_initialize(&self.session, &self.name, transport).await
        })
    }

    fn close(&self) -> McpFuture<'_, ()> {
        Box::pin(async move {
            if let Some(session) = self.session.lock().await.take() {
                session.close().await;
            }
            Ok(())
        })
    }

    fn get_tools(&self) -> McpFuture<'_, Vec<Tool>> {
        Box::pin(mcp_get_tools(&self.session))
    }

    fn execute_tool<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, Vec<McpTextContent>> {
        Box::pin(mcp_execute_tool(&self.session, name.to_owned(), arguments))
    }

    fn get_system_prompt<'a>(
        &'a self,
        name: &str,
        arguments: Value,
    ) -> McpFuture<'a, McpSystemPrompt> {
        let name = name.to_owned();
        Box::pin(async move {
            with_session(&self.session, |session| {
                Box::pin(async move {
                    let result = session
                        .call("prompts/get", json!({"name": name, "arguments": arguments}))
                        .await?;
                    let messages = result
                        .get("messages")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|message| {
                            json!({"role": message.get("role").cloned().unwrap_or(Value::Null), "content": message.get("content").cloned().unwrap_or(Value::Null)})
                        })
                        .collect();
                    Ok(McpSystemPrompt {
                        description: result
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        messages,
                    })
                })
            })
            .await
        })
    }

    fn list_system_prompts(&self) -> McpFuture<'_, Value> {
        Box::pin(async move {
            with_session(&self.session, |session| {
                Box::pin(async move { session.call("prompts/list", json!({})).await })
            })
            .await
        })
    }
}

/// Extracts the `code` from an authorization response URL, checking the
/// state (Python authlib's `fetch_token(authorization_response=...)`).
fn authorization_code(authorization_response: &str, state: &str) -> Result<String, McpError> {
    let query = authorization_response
        .split_once('?')
        .map(|(_, query)| query.to_owned())
        .unwrap_or_else(|| authorization_response.to_owned());
    let mut code = None;
    let mut returned_state = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "code" => code = Some(value.to_owned()),
            "state" => returned_state = Some(value.to_owned()),
            _ => {}
        }
    }
    if returned_state.as_deref() != Some(state) {
        return Err(McpError::Auth("oauth state mismatch".to_owned()));
    }
    code.ok_or_else(|| McpError::Auth("no code in the authorization response".to_owned()))
}

/// A random state for the OAuth flow.
fn uuid_state() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{:x}", std::process::id())
}

/// An MCP tool registered in a [`RunContext`](super::super::RunContext)
/// (Python `RunMCPTool`): executes through the MCP client.
pub struct RunMcpTool {
    name: String,
    tool: Tool,
    client: std::sync::Arc<dyn McpClient>,
}

impl RunMcpTool {
    /// An MCP tool from its name, wire tool and client.
    #[must_use]
    pub fn new(name: String, tool: Tool, client: std::sync::Arc<dyn McpClient>) -> Self {
        Self { name, tool, client }
    }
}

impl RunTool for RunMcpTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn tool(&self) -> &Tool {
        &self.tool
    }

    fn execute(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            let contents = self.client.execute_tool(&self.name, arguments).await?;
            // Python json.dumps the list of text chunks into the result.
            let value = serde_json::to_value(&contents).map_err(|error| {
                super::super::RunError::ToolExecutionFailed {
                    name: self.name.clone(),
                    arguments: Value::Null,
                    source: error.to_string(),
                }
            })?;
            Ok(value.to_string())
        })
    }
}
