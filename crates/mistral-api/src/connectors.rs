//! Connectors (`/v1/connectors*`): create/list/get/update/delete of custom
//! MCP/HTTP connectors, auth URLs, sharing (user + organization),
//! activate/deactivate per consumer scope, tool listing and tool calls, and
//! credential management (organization/workspace/user). Typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. Deeply nested payloads (auth methods, OAuth
//! server metadata, tool-call content, credential inputs) are passthrough
//! JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Idempotency, Nullable, RawBody, RawRequest, RequestOptions};

/// The `/v1/connectors` path prefix.
const PATH: &str = "/v1/connectors";

/// The wire names of the typed fields of [`CreateConnectorRequest`].
const CREATE_TYPED_KEYS: [&str; 13] = [
    "name",
    "description",
    "server",
    "protocol",
    "headers",
    "global_headers",
    "oauth2_server_metadata",
    "oauth2_server_metadata_url",
    "title",
    "icon_url",
    "visibility",
    "auth_methods",
    "system_prompt",
];

/// The wire names of the typed fields of [`UpdateConnectorRequest`].
const UPDATE_TYPED_KEYS: [&str; 8] = [
    "protocol",
    "title",
    "name",
    "description",
    "icon_url",
    "server",
    "system_prompt",
    "auth_methods",
];

/// The wire names of the typed fields of [`CallToolRequest`].
const CALL_TOOL_TYPED_KEYS: [&str; 1] = ["arguments"];

/// The wire names of the typed fields of [`CredentialsCreateOrUpdate`].
const CREDENTIALS_TYPED_KEYS: [&str; 4] = ["name", "title", "is_default", "credentials"];

impl Client {
    /// Returns the connectors accessor.
    #[must_use]
    pub fn connectors(&self) -> Connectors<'_> {
        Connectors { client: self }
    }
}

/// The typed accessor of `/v1/connectors*`.
#[derive(Clone, Copy, Debug)]
pub struct Connectors<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`; an empty body decodes as the
/// default.
fn decode<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> Result<T, Error> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str, field: &'static str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig { field });
    }
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    Ok(out)
}

/// Serialises a request body, rejecting an `extra` key that names a typed
/// field of the request.
fn build_body<T: Serialize>(
    req: &T,
    extra: &Map<String, Value>,
    typed: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// Appends a nullable query pair: `Value` sends the value, `Null` sends an
/// empty value, `Absent` sends nothing.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Null => request.query(key, String::new()),
        Nullable::Absent => request,
    }
}

/// A string enum with an `Unknown` fallback, serialised as its wire string.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $(#[doc = concat!("`", $wire, "`.")] $variant,)+
            /// Any other value, kept as is.
            Unknown(String),
        }

        impl $name {
            /// The wire string of this value.
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown(value) => value,
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Ok(match value.as_str() {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(value),
                })
            }
        }
    };
}

wire_enum! {
    /// The connector protocol (`protocol` discriminator): `mcp` or `http`.
    ConnectorProtocol {
        Mcp => "mcp",
        Http => "http",
    }
}

wire_enum! {
    /// An authentication method type (`AuthenticationType`).
    AuthenticationType {
        Oauth2 => "oauth2",
        Bearer => "bearer",
        None => "none",
        GithubApp => "github_app",
        SlackApp => "slack_app",
        LinearApp => "linear_app",
    }
}

wire_enum! {
    /// A consumer type (`ConsumerType`): who owns a resource.
    ConsumerType {
        User => "user",
        Org => "org",
        Workspace => "workspace",
        System => "system",
    }
}

wire_enum! {
    /// The consumer scope of an activate/deactivate/credentials path
    /// segment (`user`, `workspace` or `organization`).
    ConsumerScope {
        User => "user",
        Workspace => "workspace",
        Organization => "organization",
    }
}

wire_enum! {
    /// The visibility of a connector (`ResourceVisibility`).
    ResourceVisibility {
        SharedGlobal => "shared_global",
        SharedOrg => "shared_org",
        SharedWorkspace => "shared_workspace",
        Private => "private",
    }
}

wire_enum! {
    /// The visibility accepted when creating a connector
    /// (`PublicResourceVisibility`).
    PublicResourceVisibility {
        SharedOrg => "shared_org",
        SharedWorkspace => "shared_workspace",
        Private => "private",
    }
}

wire_enum! {
    /// An `OAuth2` grant type (`OAuth2GrantType`).
    OAuth2GrantType {
        AuthorizationCode => "authorization_code",
        ClientCredentials => "client_credentials",
    }
}

wire_enum! {
    /// An `OAuth2` token-endpoint auth method
    /// (`OAuth2TokenEndpointAuthMethod`).
    TokenEndpointAuthMethod {
        ClientSecretPost => "client_secret_post",
        ClientSecretBasic => "client_secret_basic",
        PrivateKeyJwt => "private_key_jwt",
    }
}

wire_enum! {
    /// The status of stored credentials (`AuthStatus`).
    AuthStatus {
        Valid => "valid",
        Invalid => "invalid",
        Error => "error",
    }
}

wire_enum! {
    /// A connector error code (`ConnectorErrorCode`), carried in the `code`
    /// field of a connector error response body (`{"detail": …, "code": …}`,
    /// e.g. a 400 from a `/v1/connectors*` call).
    ConnectorErrorCode {
        ConnectorsCountLimitReached => "connectors_count_limit_reached",
        CredentialsRejected => "credentials_rejected",
        OauthClientRegistrationFailed => "oauth_client_registration_failed",
        ServerUnreachable => "server_unreachable",
        CustomConnectorsDisabled => "custom_connectors_disabled",
        ConnectorInAnotherWorkspace => "connector_in_another_workspace",
        ConnectionInAnotherWorkspace => "connection_in_another_workspace",
        SharedConnectorUrlsLocked => "shared_connector_urls_locked",
        ServiceAccountShareNotSupported => "service_account_share_not_supported",
        SharedCredentialsAmbiguous => "shared_credentials_ambiguous",
    }
}

/// The body of `POST /v1/connectors` (`ConnectorCreateV1Payload`); the
/// `protocol` discriminator selects the MCP or HTTP variant and the
/// nested auth-method / OAuth metadata payloads are passthrough JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateConnectorRequest {
    /// The connector name (at most 64 chars of alnum/`_`/`-`).
    pub name: String,
    /// The connector description.
    pub description: String,
    /// The connector server URL.
    pub server: String,
    /// The protocol discriminator (`mcp` or `http`).
    pub protocol: ConnectorProtocol,
    /// Scoped credentials sent with requests, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub headers: Nullable<Value>,
    /// Global headers, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub global_headers: Nullable<Value>,
    /// Inline `OAuth2` server metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub oauth2_server_metadata: Nullable<Value>,
    /// RFC 8414 metadata URL (mutually exclusive with
    /// `oauth2_server_metadata`).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub oauth2_server_metadata_url: Nullable<String>,
    /// The display title.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// The icon URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub icon_url: Nullable<String>,
    /// The visibility of the new connector.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub visibility: Nullable<PublicResourceVisibility>,
    /// The supported auth methods, passthrough JSON list.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub auth_methods: Nullable<Vec<Value>>,
    /// The system prompt of the connector.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub system_prompt: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateConnectorRequest {
    /// Builds an MCP create request with `name`, `description` and `server`.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        server: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            server: server.into(),
            protocol: ConnectorProtocol::Mcp,
            headers: Nullable::Absent,
            global_headers: Nullable::Absent,
            oauth2_server_metadata: Nullable::Absent,
            oauth2_server_metadata_url: Nullable::Absent,
            title: Nullable::Absent,
            icon_url: Nullable::Absent,
            visibility: Nullable::Absent,
            auth_methods: Nullable::Absent,
            system_prompt: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v1/connectors/{connector_id}`
/// (`ConnectorUpdateV1Payload`); every field but the `protocol`
/// discriminator is optional.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpdateConnectorRequest {
    /// The protocol discriminator (`mcp` or `http`).
    pub protocol: ConnectorProtocol,
    /// The display title.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// The connector name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The connector description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The icon URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub icon_url: Nullable<String>,
    /// The connector server URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub server: Nullable<String>,
    /// The system prompt of the connector (MCP variant).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub system_prompt: Nullable<String>,
    /// The supported auth methods, passthrough JSON list.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub auth_methods: Nullable<Vec<Value>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl UpdateConnectorRequest {
    /// Builds an update request for the given `protocol`.
    #[must_use]
    pub fn new(protocol: ConnectorProtocol) -> Self {
        Self {
            protocol,
            title: Nullable::Absent,
            name: Nullable::Absent,
            description: Nullable::Absent,
            icon_url: Nullable::Absent,
            server: Nullable::Absent,
            system_prompt: Nullable::Absent,
            auth_methods: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The query of `GET /v1/connectors` (`ConnectorListV1Request`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListConnectorsQuery {
    /// Filter by MCP-compatible tool interface.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub supports_mcp: Nullable<bool>,
    /// Keyset pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// Maximum number of connectors to return (default 100 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
}

/// The query of `GET /v1/connectors/{connector_id_or_name}`
/// (`ConnectorGetV1Request`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GetConnectorQuery {
    /// Fetch user-level data (e.g. connection credentials).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetch_user_data: Option<bool>,
}

/// The query of `GET /v1/connectors/{connector_id_or_name}/auth_url`
/// (`ConnectorGetAuthURLV1Request`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AuthUrlQuery {
    /// Where the provider should return the user after authorization.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub app_return_url: Nullable<String>,
    /// The interactive auth method to use when the connector supports
    /// several.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub method_type: Nullable<AuthenticationType>,
    /// The name of the credentials to authorize.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub credentials_name: Nullable<String>,
    /// The title of the credentials to authorize.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub credentials_title: Nullable<String>,
    /// Return a GitHub App installation URL (only with
    /// `method_type=oauth2`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_installation_link: Option<bool>,
}

/// The query of `POST .../tools/{tool_name}/call`
/// (`ConnectorCallToolV1Request`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CallToolQuery {
    /// The name of the credentials to call the tool with.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub credentials_name: Nullable<String>,
}

/// The body of `POST .../tools/{tool_name}/call`
/// (`ConnectorCallToolRequest`); the arguments are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CallToolRequest {
    /// Free-form tool arguments, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub arguments: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CallToolRequest {
    /// Builds a call request with `arguments`.
    #[must_use]
    pub fn new(arguments: Value) -> Self {
        Self {
            arguments: Nullable::Value(arguments),
            extra: Map::new(),
        }
    }
}

/// The query of `GET .../tools` (`ConnectorListToolsV1Request`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListToolsQuery {
    /// Maximum number of tools to return (default 100 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// Refresh the tool list from the connector server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    /// Return a simplified payload (name/description/annotations/
    /// compact inputSchema only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pretty: Option<bool>,
    /// The name of the credentials to list tools with.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub credentials_name: Nullable<String>,
}

/// The query of the `GET .../{scope}/credentials` endpoints
/// (`ConnectorList*CredentialsV1Request`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CredentialsQuery {
    /// Filter by authentication type.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub auth_type: Nullable<AuthenticationType>,
    /// Also fetch the default credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetch_default: Option<bool>,
}

/// The body of `POST`/`PATCH .../{consumer_scope}/credentials`
/// (`CredentialsCreateOrUpdate`); the credential input is passthrough
/// JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CredentialsCreateOrUpdate {
    /// The credentials name.
    pub name: String,
    /// The display title.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// Whether these are the default credentials for the auth method.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub is_default: Nullable<bool>,
    /// The credential input (`ConnectionCredentialsInput`), passthrough
    /// JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub credentials: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CredentialsCreateOrUpdate {
    /// Builds a credentials request with `name`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            title: Nullable::Absent,
            is_default: Nullable::Absent,
            credentials: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// One connector (`Connector`, open union on `protocol`); the MCP/HTTP
/// specific payloads are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Connector {
    /// The connector id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The connector name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The connector description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The protocol discriminator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<ConnectorProtocol>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The modification time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
    /// Who owns the connector.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<ConsumerType>,
    /// The connector visibility.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<ResourceVisibility>,
    /// Whether tool execution is private.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_tool_execution: Option<bool>,
    /// Whether the connector exposes an MCP-compatible tool interface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports_mcp: Option<bool>,
    /// The display title.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// The connector server URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub server: Nullable<String>,
    /// The icon URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub icon_url: Nullable<String>,
    /// The MCP server card, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub server_card: Nullable<Value>,
    /// The owner id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub owner_id: Nullable<String>,
    /// The creator id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub creator_id: Nullable<String>,
    /// The locale, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub locale: Nullable<Value>,
    /// The system prompt.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub system_prompt: Nullable<String>,
    /// The supported auth methods.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub supported_auth_methods: Nullable<Vec<PublicAuthenticationMethod>>,
    /// The connection preferences, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub connection_preferences: Nullable<Vec<Value>>,
    /// The connection credentials, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub connection_credentials: Nullable<Vec<Value>>,
    /// Whether the caller is authenticated to the connector.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub is_authenticated: Nullable<bool>,
    /// The connector tools, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tools: Nullable<Vec<Value>>,
    /// The consumer types blocked from the connector.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_by: Vec<ConsumerType>,
    /// Whether this is a Mistral-built-in connector.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mistral: Option<bool>,
    /// The `OpenAPI` spec of an HTTP connector, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub openapi_spec: Nullable<Value>,
    /// Every other field of the connector.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The pagination block of [`PaginatedConnectors`] (`PaginationResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PaginationResponse {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<i64>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_cursor: Nullable<String>,
    /// Every other field of the pagination block.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/connectors` (`PaginatedConnectors`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PaginatedConnectors {
    /// The connectors of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Connector>,
    /// The pagination block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pagination: Option<PaginationResponse>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of the share/activate/credentials mutation endpoints
/// (`MessageResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MessageResponse {
    /// The human-readable message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../auth_url` (`AuthURLResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AuthUrlResponse {
    /// The authorization URL to open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_url: Option<String>,
    /// The time-to-live of the URL, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<i64>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One stored credential (`AuthenticationConfiguration`); the status
/// payload is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AuthenticationConfiguration {
    /// The credentials name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The authentication type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authentication_type: Option<AuthenticationType>,
    /// The consumer scope of the credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<ConsumerType>,
    /// The display title.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// The credential status, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<Value>,
    /// The creator id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub creator_id: Nullable<String>,
    /// Whether these are the default credentials for the auth method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    /// Whether the connector now requests `OAuth2` scopes these credentials
    /// were not obtained with; reconnecting obtains credentials for the
    /// current scopes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scopes_outdated: Option<bool>,
    /// Every other field of the credential.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of the `GET .../{scope}/credentials` endpoints
/// (`CredentialsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CredentialsResponse {
    /// The stored credentials.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credentials: Vec<AuthenticationConfiguration>,
    /// The auth types with connector-preset credentials (deprecated).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connector_preset_credentials_for_auth: Vec<AuthenticationType>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One public authentication method
/// (`PublicAuthenticationMethod`); the nested payloads are passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PublicAuthenticationMethod {
    /// The auth method type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method_type: Option<AuthenticationType>,
    /// The required headers, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub headers: Nullable<Vec<Value>>,
    /// The global headers, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub global_headers: Nullable<Value>,
    /// Whether default credentials exist (deprecated).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_default_credentials: Option<bool>,
    /// The `OAuth2` grant type.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub grant_type: Nullable<OAuth2GrantType>,
    /// The `OAuth2` token-endpoint auth method.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub token_endpoint_auth_method: Nullable<TokenEndpointAuthMethod>,
    /// The `OAuth2` server metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub oauth2_server_metadata: Nullable<Value>,
    /// Every other field of the auth method.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../tools/{tool_name}/call`
/// (`ConnectorToolCallResponse`); the content items and metadata are
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectorToolCallResponse {
    /// The content items of the tool result.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<Value>,
    /// The tool-call metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Connectors<'_> {
    /// Creates one connector (`POST /v1/connectors`, `201`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key names a typed field,
    /// before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not
    /// a JSON object of the connector shape mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateConnectorRequest,
        opts: &RequestOptions,
    ) -> Result<Connector, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the connectors (`GET /v1/connectors`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the page shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListConnectorsQuery,
        opts: &RequestOptions,
    ) -> Result<PaginatedConnectors, Error> {
        let mut request = RawRequest::get(PATH);
        request = nullable_query(request, "supports_mcp", &query.supports_mcp);
        request = nullable_query(request, "cursor", &query.cursor);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one connector by id or name (`GET
    /// /v1/connectors/{connector_id_or_name}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id_or_name` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Connectors::list`].
    pub async fn get(
        &self,
        connector_id_or_name: &str,
        query: &GetConnectorQuery,
        opts: &RequestOptions,
    ) -> Result<Connector, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}"));
        if let Some(fetch_user_data) = query.fetch_user_data {
            request = request.query("fetch_user_data", fetch_user_data.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Updates one connector (`PATCH /v1/connectors/{connector_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::create`], with the update typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `connector_id`.
    pub async fn update(
        &self,
        connector_id: &str,
        req: &UpdateConnectorRequest,
        opts: &RequestOptions,
    ) -> Result<Connector, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one connector (`DELETE /v1/connectors/{connector_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Connectors::list`].
    pub async fn delete(
        &self,
        connector_id: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the authorization URL of one connector (`GET
    /// /v1/connectors/{connector_id_or_name}/auth_url`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id_or_name` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Connectors::list`].
    pub async fn get_auth_url(
        &self,
        connector_id_or_name: &str,
        query: &AuthUrlQuery,
        opts: &RequestOptions,
    ) -> Result<AuthUrlResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/auth_url"));
        request = nullable_query(request, "app_return_url", &query.app_return_url);
        if let Nullable::Value(method_type) = &query.method_type {
            request = request.query("method_type", method_type.as_str().to_owned());
        }
        if query.method_type == Nullable::Null {
            request = request.query("method_type", String::new());
        }
        request = nullable_query(request, "credentials_name", &query.credentials_name);
        request = nullable_query(request, "credentials_title", &query.credentials_title);
        if let Some(github_installation_link) = query.github_installation_link {
            request = request.query(
                "github_installation_link",
                github_installation_link.to_string(),
            );
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Shares one connector with the caller's workspace (`PUT
    /// /v1/connectors/{connector_id}/share`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Connectors::list`].
    pub async fn share(
        &self,
        connector_id: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let response = self
            .client
            .send(RawRequest::put(format!("{PATH}/{id}/share")), opts)
            .await?;
        decode(&response.body)
    }

    /// Removes the workspace share of one connector (`DELETE
    /// /v1/connectors/{connector_id}/share`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::share`].
    pub async fn unshare(
        &self,
        connector_id: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}/share")), opts)
            .await?;
        decode(&response.body)
    }

    /// Shares one connector with the whole organization (`PUT
    /// /v1/connectors/{connector_id}/organization/share`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::share`].
    pub async fn share_to_organization(
        &self,
        connector_id: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let response = self
            .client
            .send(
                RawRequest::put(format!("{PATH}/{id}/organization/share")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Removes the organization share of one connector (`DELETE
    /// /v1/connectors/{connector_id}/organization/share`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::share`].
    pub async fn unshare_from_organization(
        &self,
        connector_id: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let response = self
            .client
            .send(
                RawRequest::delete(format!("{PATH}/{id}/organization/share")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Activates one connector for a consumer scope (`POST
    /// /v1/connectors/{connector_id}/{consumer_scope}/activate`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Connectors::list`].
    pub async fn activate_for_consumer(
        &self,
        connector_id: &str,
        consumer_scope: &ConsumerScope,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let scope = encode_segment(consumer_scope.as_str(), "consumer_scope")?;
        let request = RawRequest {
            method: reqwest::Method::POST,
            path: format!("{PATH}/{id}/{scope}/activate"),
            query: Vec::new(),
            headers: Vec::new(),
            body: RawBody::Empty,
            idempotency: Idempotency::Unsafe,
        };
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deactivates one connector for a consumer scope (`POST
    /// /v1/connectors/{connector_id}/{consumer_scope}/deactivate`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::activate_for_consumer`].
    pub async fn deactivate_for_consumer(
        &self,
        connector_id: &str,
        consumer_scope: &ConsumerScope,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id, "connector_id")?;
        let scope = encode_segment(consumer_scope.as_str(), "consumer_scope")?;
        let request = RawRequest {
            method: reqwest::Method::POST,
            path: format!("{PATH}/{id}/{scope}/deactivate"),
            query: Vec::new(),
            headers: Vec::new(),
            body: RawBody::Empty,
            idempotency: Idempotency::Unsafe,
        };
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Calls one tool of one connector (`POST
    /// /v1/connectors/{connector_id_or_name}/tools/{tool_name}/call`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::create`], with the call-tool typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..`
    /// `connector_id_or_name` or `tool_name`.
    pub async fn call_tool(
        &self,
        connector_id_or_name: &str,
        tool_name: &str,
        query: &CallToolQuery,
        req: &CallToolRequest,
        opts: &RequestOptions,
    ) -> Result<ConnectorToolCallResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let tool = encode_segment(tool_name, "tool_name")?;
        let body = build_body(req, &req.extra, &CALL_TOOL_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/tools/{tool}/call"), body);
        request = nullable_query(request, "credentials_name", &query.credentials_name);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the tools of one connector (`GET
    /// /v1/connectors/{connector_id_or_name}/tools`); the tools are
    /// passthrough JSON (full `MCPTool` objects, or simplified dicts in
    /// `pretty` mode).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id_or_name` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Connectors::list`], with a 2xx body that is not a JSON array
    /// mapped to [`Error::Decode`].
    pub async fn list_tools(
        &self,
        connector_id_or_name: &str,
        query: &ListToolsQuery,
        opts: &RequestOptions,
    ) -> Result<Vec<Value>, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/tools"));
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(refresh) = query.refresh {
            request = request.query("refresh", refresh.to_string());
        }
        if let Some(pretty) = query.pretty {
            request = request.query("pretty", pretty.to_string());
        }
        request = nullable_query(request, "credentials_name", &query.credentials_name);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the authentication methods of one connector (`GET
    /// /v1/connectors/{connector_id_or_name}/authentication_methods`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id_or_name` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Connectors::list_tools`].
    pub async fn get_authentication_methods(
        &self,
        connector_id_or_name: &str,
        opts: &RequestOptions,
    ) -> Result<Vec<PublicAuthenticationMethod>, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{id}/authentication_methods")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists the organization credentials of one connector (`GET
    /// /v1/connectors/{connector_id_or_name}/organization/credentials`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `connector_id_or_name` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Connectors::list`].
    pub async fn list_organization_credentials(
        &self,
        connector_id_or_name: &str,
        query: &CredentialsQuery,
        opts: &RequestOptions,
    ) -> Result<CredentialsResponse, Error> {
        self.list_credentials(connector_id_or_name, "organization", query, opts)
            .await
    }

    /// Lists the workspace credentials of one connector (`GET
    /// /v1/connectors/{connector_id_or_name}/workspace/credentials`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::list_organization_credentials`].
    pub async fn list_workspace_credentials(
        &self,
        connector_id_or_name: &str,
        query: &CredentialsQuery,
        opts: &RequestOptions,
    ) -> Result<CredentialsResponse, Error> {
        self.list_credentials(connector_id_or_name, "workspace", query, opts)
            .await
    }

    /// Lists the user credentials of one connector (`GET
    /// /v1/connectors/{connector_id_or_name}/user/credentials`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::list_organization_credentials`].
    pub async fn list_user_credentials(
        &self,
        connector_id_or_name: &str,
        query: &CredentialsQuery,
        opts: &RequestOptions,
    ) -> Result<CredentialsResponse, Error> {
        self.list_credentials(connector_id_or_name, "user", query, opts)
            .await
    }

    /// Deletes all user credentials of one connector (`DELETE
    /// /v1/connectors/{connector_id_or_name}/user/credentials`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::list_organization_credentials`].
    pub async fn delete_all_user_credentials(
        &self,
        connector_id_or_name: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let response = self
            .client
            .send(
                RawRequest::delete(format!("{PATH}/{id}/user/credentials")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Creates credentials of one connector for a consumer scope (`POST
    /// /v1/connectors/{connector_id_or_name}/{consumer_scope}/credentials`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::create`], with the credentials typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..`
    /// `connector_id_or_name`.
    pub async fn create_credentials(
        &self,
        connector_id_or_name: &str,
        consumer_scope: &ConsumerScope,
        req: &CredentialsCreateOrUpdate,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let scope = encode_segment(consumer_scope.as_str(), "consumer_scope")?;
        let body = build_body(req, &req.extra, &CREDENTIALS_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/{scope}/credentials"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Updates credentials of one connector for a consumer scope (`PATCH
    /// /v1/connectors/{connector_id_or_name}/{consumer_scope}/credentials`).
    ///
    /// # Errors
    ///
    /// As in [`Connectors::create_credentials`].
    pub async fn update_credentials(
        &self,
        connector_id_or_name: &str,
        consumer_scope: &ConsumerScope,
        req: &CredentialsCreateOrUpdate,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let scope = encode_segment(consumer_scope.as_str(), "consumer_scope")?;
        let body = build_body(req, &req.extra, &CREDENTIALS_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::patch_json(format!("{PATH}/{id}/{scope}/credentials"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Deletes one credentials entry of one connector (`DELETE
    /// /v1/connectors/{connector_id_or_name}/{consumer_scope}/credentials/{credentials_name}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when any path segment is empty/`.`/`..`,
    /// before any request; otherwise as in [`Connectors::list`].
    pub async fn delete_credentials(
        &self,
        connector_id_or_name: &str,
        consumer_scope: &ConsumerScope,
        credentials_name: &str,
        opts: &RequestOptions,
    ) -> Result<MessageResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let scope = encode_segment(consumer_scope.as_str(), "consumer_scope")?;
        let name = encode_segment(credentials_name, "credentials_name")?;
        let response = self
            .client
            .send(
                RawRequest::delete(format!("{PATH}/{id}/{scope}/credentials/{name}")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// The shared `GET .../{scope}/credentials` implementation.
    async fn list_credentials(
        &self,
        connector_id_or_name: &str,
        scope: &str,
        query: &CredentialsQuery,
        opts: &RequestOptions,
    ) -> Result<CredentialsResponse, Error> {
        let id = encode_segment(connector_id_or_name, "connector_id_or_name")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/{scope}/credentials"));
        if let Nullable::Value(auth_type) = &query.auth_type {
            request = request.query("auth_type", auth_type.as_str().to_owned());
        }
        if query.auth_type == Nullable::Null {
            request = request.query("auth_type", String::new());
        }
        if let Some(fetch_default) = query.fetch_default {
            request = request.query("fetch_default", fetch_default.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
