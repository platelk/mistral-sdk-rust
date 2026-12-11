//! The MCP OAuth2 helpers: a port of client-python `extra/mcp/auth.py`.
//!
//! Metadata discovery (`/.well-known/oauth-authorization-server` with the
//! spec's fallback endpoints), dynamic client registration, the
//! authorization URL, and the token / refresh-token exchanges.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::McpError;

/// The OAuth2 flow endpoints of an authorization server (Python
/// `Oauth2AuthorizationScheme`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Oauth2AuthorizationScheme {
    /// The authorization endpoint.
    pub authorization_url: String,
    /// The token endpoint.
    pub token_url: String,
    /// The scopes to request.
    pub scope: Vec<String>,
    /// An optional description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The refresh endpoint, when refresh tokens are supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_url: Option<String>,
}

/// The OAuth2 client registration (Python `OAuthParams`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthParams {
    /// The flow endpoints.
    pub scheme: Oauth2AuthorizationScheme,
    /// The client id.
    pub client_id: String,
    /// The client secret.
    pub client_secret: String,
}

/// An OAuth2 token (Python authlib `OAuth2Token`); unmodelled fields are
/// kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OAuthToken {
    /// The access token.
    pub access_token: String,
    /// The token type, e.g. `"Bearer"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_type: Option<String>,
    /// The refresh token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// The lifetime in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u64>,
    /// Every other field of the token response.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

fn http_client() -> Result<reqwest::Client, McpError> {
    reqwest::Client::builder()
        .build()
        .map_err(|error| McpError::Transport(error.to_string()))
}

/// Fetches the authorization server metadata from the well-known location
/// (Python `get_well_known_authorization_server_metadata`).
pub async fn get_well_known_authorization_server_metadata(
    server_url: &str,
) -> Result<Option<Value>, McpError> {
    let well_known = format!(
        "{}/.well-known/oauth-authorization-server",
        server_url.trim_end_matches('/')
    );
    let client = http_client()?;
    let response = client
        .get(&well_known)
        .send()
        .await
        .map_err(|error| McpError::Transport(format!("well-known fetch: {error}")))?;
    let status = response.status();
    if !(status.is_success()) {
        return Ok(None);
    }
    let body = response
        .json::<Value>()
        .await
        .map_err(|error| McpError::Protocol(format!("well-known json: {error}")))?;
    Ok(Some(body))
}

/// Fetches the authorization server metadata, falling back to the spec's
/// default endpoints (Python `get_oauth_server_metadata`).
pub async fn get_oauth_server_metadata(server_url: &str) -> Result<Value, McpError> {
    if let Some(metadata) = get_well_known_authorization_server_metadata(server_url).await? {
        return Ok(metadata);
    }
    let base = server_url.trim_end_matches('/');
    Ok(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "registration_endpoint": format!("{base}/register"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic"],
        "code_challenge_methods_supported": ["S256", "plain"],
    }))
}

/// Registers the client dynamically with the server (Python
/// `dynamic_client_registration`); returns `(client_id, client_secret)`.
pub async fn dynamic_client_registration(
    register_endpoint: &str,
    redirect_url: &str,
) -> Result<(String, String), McpError> {
    let client = http_client()?;
    let payload = json!({
        "client_name": "MistralSDKClient",
        "grant_types": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_method": "client_secret_basic",
        "response_types": ["code"],
        "redirect_uris": [redirect_url],
    });
    let response = client
        .post(register_endpoint)
        .json(&payload)
        .send()
        .await
        .map_err(|error| McpError::Auth(format!("registration: {error}")))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| McpError::Auth(format!("registration body: {error}")))?;
    if !status.is_success() {
        return Err(McpError::Auth(format!(
            "client registration failed: status={status}, error={body}"
        )));
    }
    let info: Value = serde_json::from_str(&body)
        .map_err(|error| McpError::Auth(format!("registration json: {error}")))?;
    let client_id = info
        .get("client_id")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Auth("registration response has no client_id".to_owned()))?
        .to_owned();
    let client_secret = info
        .get("client_secret")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Auth("registration response has no client_secret".to_owned()))?
        .to_owned();
    Ok((client_id, client_secret))
}

/// Builds the OAuth params for a server: metadata discovery plus either the
/// given credentials or dynamic client registration (Python
/// `build_oauth_params`).
pub async fn build_oauth_params(
    server_url: &str,
    redirect_url: &str,
    client_id: Option<String>,
    client_secret: Option<String>,
    scope: Option<Vec<String>>,
) -> Result<OAuthParams, McpError> {
    let metadata = get_oauth_server_metadata(server_url).await?;
    let authorization_endpoint = metadata
        .get("authorization_endpoint")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Auth("metadata has no authorization_endpoint".to_owned()))?;
    let token_endpoint = metadata
        .get("token_endpoint")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Auth("metadata has no token_endpoint".to_owned()))?;
    let grant_types = metadata
        .get("grant_types_supported")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let refresh_url = if grant_types.iter().any(|grant| grant == "refresh_token") {
        Some(token_endpoint.to_owned())
    } else {
        metadata
            .get("refresh_token_endpoint")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let scheme = Oauth2AuthorizationScheme {
        authorization_url: authorization_endpoint.to_owned(),
        token_url: token_endpoint.to_owned(),
        scope: scope.unwrap_or_default(),
        description: metadata
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        refresh_url,
    };
    if let (Some(client_id), Some(client_secret)) = (client_id, client_secret) {
        return Ok(OAuthParams {
            scheme,
            client_id,
            client_secret,
        });
    }
    let register_endpoint = metadata
        .get("registration_endpoint")
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::Auth("metadata has no registration_endpoint".to_owned()))?;
    let (client_id, client_secret) =
        dynamic_client_registration(register_endpoint, redirect_url).await?;
    Ok(OAuthParams {
        scheme,
        client_id,
        client_secret,
    })
}

/// Builds the authorization URL for the OAuth flow (Python
/// `create_authorization_url`).
#[must_use]
pub fn create_authorization_url(
    scheme: &Oauth2AuthorizationScheme,
    redirect_url: &str,
    state: &str,
    client_id: &str,
) -> String {
    let mut query = vec![
        ("response_type", "code".to_owned()),
        ("client_id", client_id.to_owned()),
        ("redirect_uri", redirect_url.to_owned()),
        ("state", state.to_owned()),
    ];
    if !scheme.scope.is_empty() {
        query.push(("scope", scheme.scope.join(" ")));
    }
    let pairs: Vec<String> = query
        .iter()
        .map(|(key, value)| format!("{key}={}", url_encode(value)))
        .collect();
    format!("{}?{}", scheme.authorization_url, pairs.join("&"))
}

/// Exchanges an authorization code for a token (form POST,
/// `grant_type=authorization_code`).
pub async fn fetch_token(
    token_url: &str,
    code: &str,
    redirect_url: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<OAuthToken, McpError> {
    let client = http_client()?;
    let form: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_url),
        ("client_id", client_id),
        ("client_secret", client_secret),
    ];
    post_token(token_url, &form, &client).await
}

/// Refreshes a token (form POST, `grant_type=refresh_token`).
pub async fn refresh_token(
    refresh_url: &str,
    refresh_token: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<OAuthToken, McpError> {
    let client = http_client()?;
    let form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client_id),
        ("client_secret", client_secret),
    ];
    post_token(refresh_url, &form, &client).await
}

async fn post_token(
    url: &str,
    form: &[(&str, &str)],
    client: &reqwest::Client,
) -> Result<OAuthToken, McpError> {
    let body: String = form
        .iter()
        .map(|(key, value)| format!("{key}={}", url_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let response = client
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|error| McpError::Auth(format!("token request: {error}")))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| McpError::Auth(format!("token body: {error}")))?;
    if !status.is_success() {
        return Err(McpError::Auth(format!(
            "token request failed: status={status}, error={body}"
        )));
    }
    serde_json::from_str(&body).map_err(|error| McpError::Auth(format!("token json: {error}")))
}

/// Percent-encodes a query component.
fn url_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}
