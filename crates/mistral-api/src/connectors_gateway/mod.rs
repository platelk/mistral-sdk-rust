//! Connectors gateway (`/v1/connectors-gateway/{connector}/{http|mcp}`) —
//! the port of client-python `extra/connectors_gateway.py`.
//!
//! The gateway proxies HTTP and MCP traffic to one configured connector.
//! This module provides the plumbing the Python `http_client` /
//! `mcp_client` helpers build on:
//!
//! * URL building — [`gateway_url`] percent-encodes the connector id or name
//!   (`quote(s, safe="")`) into
//!   `{base}/v1/connectors-gateway/{connector}/{http|mcp}`.
//! * URL validation — [`ensure_allowed_url`] rejects any request that leaves
//!   the gateway base: different origin, a path outside the gateway
//!   subpath, or dot segments after percent-decoding (`%2e%2e`, `..%2F`;
//!   encoded slashes alone are allowed). Validation happens before any
//!   request, as [`Error::InvalidConfig`].
//! * Sending — [`ConnectorsGateway`] (via [`Client::connectors_gateway`])
//!   validates each request path, adds the `x-credentials-name` header
//!   when configured, sends through [`Client::send_raw`] (one attempt, any
//!   status returned) and maps the response: a gateway-authored error
//!   (`Proxy-Status` member `connectors-gateway` with an `error` parameter)
//!   becomes [`GatewayError::Gateway`], any other error status becomes
//!   [`Error::Api`]. See [`errors`] for the `Proxy-Status` parser.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_api::connectors_gateway::GatewayError> {
//! use mistral_api::{Client, RequestOptions};
//!
//! let client = Client::from_env()?;
//! let gateway = client
//!     .connectors_gateway("my/connector")
//!     .with_credentials_name("work");
//! let response = gateway
//!     .get("items/search", &RequestOptions::default())
//!     .await?;
//! println!("status: {}", response.status);
//! # Ok(())
//! # }
//! ```

pub mod errors;

pub use errors::{
    ConnectorsGatewayError, GatewayError, ProxyStatusMember, connectors_gateway_error,
    map_gateway_response, parse_proxy_status,
};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::Value;
use url::Url;

use crate::{Client, Error, RawRequest, RawResponse, RequestOptions};

/// The gateway path prefix.
pub const GATEWAY_PATH: &str = "/v1/connectors-gateway";

/// The `http` URL suffix: proxy plain HTTP to the connector.
pub const HTTP_SUFFIX: &str = "http";

/// The `mcp` URL suffix: proxy MCP (streamable HTTP) to the connector.
pub const MCP_SUFFIX: &str = "mcp";

/// The `x-credentials-name` header the gateway reads.
pub const CREDENTIALS_NAME_HEADER: &str = "x-credentials-name";

/// The percent-encode set of client-python `quote(s, safe="")`: every byte
/// but the unreserved `A-Za-z0-9-._~` is encoded.
const CONNECTOR_ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Percent-encodes a connector id or name for the gateway path
/// (`quote(connector_id_or_name, safe="")` in client-python).
#[must_use]
pub fn encode_connector_ref(connector_id_or_name: &str) -> String {
    utf8_percent_encode(connector_id_or_name, CONNECTOR_ENCODE).to_string()
}

/// Builds the gateway URL `{base}/v1/connectors-gateway/{connector}/{suffix}`
/// (client-python `_gateway_url`). The connector id or name is
/// percent-encoded with `safe=""`, so `my/connector` becomes
/// `my%2Fconnector`.
///
/// # Errors
///
/// [`Error::InvalidConfig`] when the joined URL does not parse.
pub fn gateway_url(base: &Url, connector_id_or_name: &str, suffix: &str) -> Result<Url, Error> {
    let suffix = suffix.trim_start_matches('/');
    let path = format!(
        "{GATEWAY_PATH}/{}/{suffix}",
        encode_connector_ref(connector_id_or_name)
    );
    base.join(&path)
        .map_err(|_| Error::InvalidConfig { field: "url" })
}

/// Whether a RAW path (before URL normalisation) contains dot segments
/// after percent-decoding. Servers percent-decode the path, so `%2e%2e`
/// and `..%2F` would traverse; the URL parser normalises literal and
/// `%2e%2e` dot segments away, so this check must run on the raw path
/// string, before joining. Encoded slashes alone (`heads%2Fmain`) decode
/// to a `/` inside one segment and are allowed.
fn raw_path_has_dot_segments(raw_path: &str) -> bool {
    raw_path.split('/').any(|segment| {
        let decoded = percent_decode_str(segment).decode_utf8_lossy();
        decoded.split('/').any(|part| part == "." || part == "..")
    })
}

/// Validates that `url` targets the configured connector gateway
/// (client-python `_ensure_allowed_url`): same origin as `allowed_base`, a
/// subpath of the gateway base path, and no dot segments after
/// percent-decoding. Servers percent-decode the path, so `..%2F` would
/// traverse even though it is not a literal dot segment; encoded slashes
/// alone (`heads%2Fmain`) are allowed as path parameters. (A bare `%2e%2e`
/// segment is normalised away by the URL parser itself, so
/// [`ConnectorsGateway::path`]/[`ConnectorsGateway::send`] additionally
/// check the raw path string with [`raw_path_has_dot_segments`].)
///
/// # Errors
///
/// [`Error::InvalidConfig`] when any check fails — before any request.
pub fn ensure_allowed_url(url: &Url, allowed_base: &Url) -> Result<(), Error> {
    let same_origin = url.scheme() == allowed_base.scheme()
        && url.host_str() == allowed_base.host_str()
        && url.port_or_known_default() == allowed_base.port_or_known_default();
    let base_path = allowed_base.path().trim_end_matches('/');
    let request_path = url.path();
    let is_subpath =
        request_path == base_path || request_path.starts_with(&format!("{base_path}/"));
    if !same_origin || !is_subpath {
        return Err(Error::InvalidConfig { field: "url" });
    }
    let relative_path = request_path[base_path.len()..].trim_start_matches('/');
    let has_dot_segments = relative_path.split('/').any(|segment| {
        let decoded = percent_decode_str(segment).decode_utf8_lossy();
        decoded.split('/').any(|part| part == "." || part == "..")
    });
    if has_dot_segments {
        return Err(Error::InvalidConfig { field: "url" });
    }
    Ok(())
}

impl Client {
    /// Returns the connectors-gateway accessor for one connector, on the
    /// `http` suffix; call [`ConnectorsGateway::mcp`] for the `mcp` suffix.
    #[must_use]
    pub fn connectors_gateway(&self, connector_id_or_name: &str) -> ConnectorsGateway<'_> {
        ConnectorsGateway::new(self, connector_id_or_name, HTTP_SUFFIX)
    }
}

/// A connectors-gateway endpoint for one connector: builds and validates
/// gateway URLs and sends requests through the gateway.
#[derive(Clone, Debug)]
pub struct ConnectorsGateway<'a> {
    client: &'a Client,
    connector: String,
    suffix: &'static str,
    credentials_name: Option<String>,
}

impl<'a> ConnectorsGateway<'a> {
    /// A gateway endpoint for `connector_id_or_name` on `suffix`
    /// ([`HTTP_SUFFIX`] or [`MCP_SUFFIX`]).
    #[must_use]
    pub fn new(
        client: &'a Client,
        connector_id_or_name: impl Into<String>,
        suffix: &'static str,
    ) -> Self {
        Self {
            client,
            connector: connector_id_or_name.into(),
            suffix,
            credentials_name: None,
        }
    }

    /// The URL suffix of this endpoint ([`HTTP_SUFFIX`] or [`MCP_SUFFIX`]).
    #[must_use]
    pub fn suffix(&self) -> &'static str {
        self.suffix
    }

    /// Switches the endpoint to the `mcp` suffix.
    #[must_use]
    pub fn mcp(mut self) -> Self {
        self.suffix = MCP_SUFFIX;
        self
    }

    /// Sets the `x-credentials-name` header sent with every request.
    #[must_use]
    pub fn with_credentials_name(mut self, credentials_name: impl Into<String>) -> Self {
        self.credentials_name = Some(credentials_name.into());
        self
    }

    /// The gateway base URL `{base}/v1/connectors-gateway/{connector}/{suffix}`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the joined URL does not parse.
    pub fn base_url(&self) -> Result<Url, Error> {
        gateway_url(self.client.base(), &self.connector, self.suffix)
    }

    /// The full gateway path for `subpath` (`{gateway base path}/{subpath}`),
    /// validated against the gateway base. No request is sent.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `subpath` is an absolute URL or
    /// leaves the gateway base (see [`ensure_allowed_url`]).
    pub fn path(&self, subpath: &str) -> Result<String, Error> {
        if subpath.contains("://") {
            return Err(Error::InvalidConfig { field: "url" });
        }
        let base = self.base_url()?;
        let sub = subpath.trim_start_matches('/');
        let path = if sub.is_empty() {
            base.path().to_owned()
        } else {
            format!("{}/{sub}", base.path().trim_end_matches('/'))
        };
        // Raw-path dot-segment check before the URL parser normalises
        // `%2e%2e` away (servers decode the path, so it would traverse).
        if raw_path_has_dot_segments(&path) {
            return Err(Error::InvalidConfig { field: "url" });
        }
        let url = self
            .client
            .base()
            .join(&path)
            .map_err(|_| Error::InvalidConfig { field: "url" })?;
        ensure_allowed_url(&url, &base)?;
        Ok(path)
    }

    /// Validates `req`'s path against the gateway base, adds the
    /// `x-credentials-name` header when configured, sends the request
    /// through [`Client::send_raw`] (one attempt, any status returned) and
    /// maps the response with [`map_gateway_response`].
    ///
    /// # Errors
    ///
    /// [`GatewayError::Sdk`] with [`Error::InvalidConfig`] when the path
    /// leaves the gateway base (before any request), or any transport
    /// failure; [`GatewayError::Gateway`] when the gateway authored an
    /// error response; [`GatewayError::Sdk`] with [`Error::Api`] for any
    /// other error status.
    pub async fn send(
        &self,
        mut req: RawRequest,
        opts: &RequestOptions,
    ) -> Result<RawResponse, GatewayError> {
        if req.path.contains("://") {
            return Err(Error::InvalidConfig { field: "url" }.into());
        }
        let base = self.base_url()?;
        // Raw-path dot-segment check before the URL parser normalises
        // `%2e%2e` away (servers decode the path, so it would traverse).
        if raw_path_has_dot_segments(&req.path) {
            return Err(Error::InvalidConfig { field: "url" }.into());
        }
        let url = self
            .client
            .base()
            .join(&req.path)
            .map_err(|_| Error::InvalidConfig { field: "url" })?;
        ensure_allowed_url(&url, &base)?;
        if let Some(name) = &self.credentials_name {
            req = req.header(CREDENTIALS_NAME_HEADER, name.clone());
        }
        let resp = self.client.send_raw(req, opts).await?;
        map_gateway_response(resp)
    }

    /// A validated `GET {subpath}` through the gateway.
    ///
    /// # Errors
    ///
    /// Any [`GatewayError`].
    pub async fn get(
        &self,
        subpath: &str,
        opts: &RequestOptions,
    ) -> Result<RawResponse, GatewayError> {
        let path = self.path(subpath)?;
        self.send(RawRequest::get(path), opts).await
    }

    /// A validated `POST {subpath}` with a JSON body through the gateway.
    ///
    /// # Errors
    ///
    /// Any [`GatewayError`].
    pub async fn post_json(
        &self,
        subpath: &str,
        body: Value,
        opts: &RequestOptions,
    ) -> Result<RawResponse, GatewayError> {
        let path = self.path(subpath)?;
        self.send(RawRequest::post_json(path, body), opts).await
    }

    /// A validated `PUT {subpath}` with a JSON body through the gateway.
    ///
    /// # Errors
    ///
    /// Any [`GatewayError`].
    pub async fn put_json(
        &self,
        subpath: &str,
        body: Value,
        opts: &RequestOptions,
    ) -> Result<RawResponse, GatewayError> {
        let path = self.path(subpath)?;
        self.send(RawRequest::put_json(path, body), opts).await
    }

    /// A validated `PATCH {subpath}` with a JSON body through the gateway.
    ///
    /// # Errors
    ///
    /// Any [`GatewayError`].
    pub async fn patch_json(
        &self,
        subpath: &str,
        body: Value,
        opts: &RequestOptions,
    ) -> Result<RawResponse, GatewayError> {
        let path = self.path(subpath)?;
        self.send(RawRequest::patch_json(path, body), opts).await
    }

    /// A validated `DELETE {subpath}` through the gateway.
    ///
    /// # Errors
    ///
    /// Any [`GatewayError`].
    pub async fn delete(
        &self,
        subpath: &str,
        opts: &RequestOptions,
    ) -> Result<RawResponse, GatewayError> {
        let path = self.path(subpath)?;
        self.send(RawRequest::delete(path), opts).await
    }
}
