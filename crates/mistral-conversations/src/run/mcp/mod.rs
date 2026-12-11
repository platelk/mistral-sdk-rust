//! The MCP client integration (W3-5, port of client-python `extra/mcp/`):
//! a JSON-RPC 2.0 session ([`transport::McpSession`]) over stdio, SSE or
//! streamable-HTTP ([`transport`]), the [`McpClient`] trait with the three
//! concrete clients ([`client`]), and the OAuth2 helpers ([`auth`]).
//!
//! Register a client in a [`RunContext`](super::RunContext) with
//! [`RunContext::register_mcp_client`](super::RunContext::register_mcp_client);
//! its tools become [`RunMcpTool`]s executed through the client.

pub mod auth;
pub mod client;
pub mod transport;

use std::fmt;

use serde_json::Value;

pub use auth::{
    OAuthParams, OAuthToken, Oauth2AuthorizationScheme, build_oauth_params,
    create_authorization_url, dynamic_client_registration, fetch_token, get_oauth_server_metadata,
    get_well_known_authorization_server_metadata, refresh_token,
};
pub use client::{
    McpClient, McpFuture, McpSseClient, McpStdioClient, McpStreamableHttpClient, McpSystemPrompt,
    McpTextContent, RunMcpTool,
};
pub use transport::{
    MCP_PROTOCOL_VERSION, SseServerParams, SseTransport, StdioServerParams, StdioTransport,
    StreamableHttpServerParams, StreamableHttpTransport, Transport,
};

/// The MCP error type (Python `MCPException` / `MCPAuthException`).
#[derive(Debug)]
pub enum McpError {
    /// A transport failure (io, HTTP status, spawn).
    Transport(String),
    /// A JSON-RPC error response.
    Rpc {
        /// The JSON-RPC error code.
        code: i64,
        /// The error message.
        message: String,
        /// The optional error data.
        data: Option<Value>,
    },
    /// A protocol violation (malformed message, uninitialized client).
    Protocol(String),
    /// The server answered 401.
    AuthRequired,
    /// An OAuth flow failure (Python `MCPAuthException`).
    Auth(String),
    /// The session closed while a call was pending.
    Closed,
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(message) => write!(f, "mcp transport error: {message}"),
            Self::Rpc {
                code,
                message,
                data,
            } => write!(f, "mcp rpc error {code}: {message} (data: {data:?})"),
            Self::Protocol(message) => write!(f, "mcp protocol error: {message}"),
            Self::AuthRequired => f.write_str("mcp authentication required"),
            Self::Auth(message) => write!(f, "mcp auth error: {message}"),
            Self::Closed => f.write_str("mcp session closed"),
        }
    }
}

impl std::error::Error for McpError {}
