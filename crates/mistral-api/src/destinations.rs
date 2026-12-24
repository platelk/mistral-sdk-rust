//! Destinations (`GET/POST /v1/observability/destinations`,
//! `GET/PUT/DELETE /v1/observability/destinations/{destination_id}`), typed
//! on top of [`Client::send`](crate::Client::send). Decoding is lenient:
//! response fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. Port of client-python `client/destinations.py`
//! (tag `beta.observability.destinations`); the sampling config is an open
//! union on the `type` key, kept as a lenient struct.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the destinations collection.
const PATH: &str = "/v1/observability/destinations";

/// The wire names of the typed fields of [`CreateDestinationRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const CREATE_TYPED_KEYS: [&str; 10] = [
    "name",
    "slug",
    "selectors",
    "protocol",
    "endpoint",
    "sampling",
    "insecure",
    "headers",
    "enabled",
    "workspace_id",
];

/// The wire names of the typed fields of [`UpdateDestinationRequest`].
const UPDATE_TYPED_KEYS: [&str; 9] = [
    "name",
    "slug",
    "selectors",
    "protocol",
    "insecure",
    "endpoint",
    "enabled",
    "sampling",
    "headers",
];

impl Client {
    /// Returns the destinations accessor.
    #[must_use]
    pub fn destinations(&self) -> Destinations<'_> {
        Destinations { client: self }
    }
}

/// The typed accessor of `/v1/observability/destinations*`.
#[derive(Clone, Copy, Debug)]
pub struct Destinations<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig {
            field: "destination_id",
        });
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

/// The source kind of a pipeline selector (`SourceKind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// `"span"`.
    Span,
    /// `"log"`.
    Log,
    /// `"metric"`.
    Metric,
    /// Any other kind, kept as is.
    Unknown(String),
}

impl SourceKind {
    /// The wire string of this kind.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Span => "span",
            Self::Log => "log",
            Self::Metric => "metric",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for SourceKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SourceKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "span" => Self::Span,
            "log" => Self::Log,
            "metric" => Self::Metric,
            _ => Self::Unknown(value),
        })
    }
}

/// The export protocol of a destination (`ObservabilityDestinationProtocol`
/// on the response; a closed literal of the same three values on requests).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestinationProtocol {
    /// `"grpc"`.
    Grpc,
    /// `"http/protobuf"`.
    HttpProtobuf,
    /// `"http/json"`.
    HttpJson,
    /// Any other protocol, kept as is.
    Unknown(String),
}

impl DestinationProtocol {
    /// The wire string of this protocol.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Grpc => "grpc",
            Self::HttpProtobuf => "http/protobuf",
            Self::HttpJson => "http/json",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for DestinationProtocol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DestinationProtocol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "grpc" => Self::Grpc,
            "http/protobuf" => Self::HttpProtobuf,
            "http/json" => Self::HttpJson,
            _ => Self::Unknown(value),
        })
    }
}

/// The scope of a destinations listing (`DestinationsScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestinationsScope {
    /// `"organization"`.
    Organization,
    /// `"workspace"`.
    Workspace,
    /// Any other scope, kept as is.
    Unknown(String),
}

impl DestinationsScope {
    /// The wire string of this scope.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Organization => "organization",
            Self::Workspace => "workspace",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for DestinationsScope {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DestinationsScope {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "organization" => Self::Organization,
            "workspace" => Self::Workspace,
            _ => Self::Unknown(value),
        })
    }
}

/// One selector of a destination pipeline (`PipelineConfigSelector`).
/// `source_kind` is required by the API on create/update; it is optional
/// here so that responses decode leniently.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelineConfigSelector {
    /// The source kind (`"span"`, `"log"` or `"metric"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<SourceKind>,
    /// The optional filter expression.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filter: Nullable<String>,
    /// Every other field of the selector.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The sampling configuration of a destination pipeline
/// (`PipelineConfigSampling`), an open union on the `type` key:
/// `"attribute_hash"` with `attribute` + `percentage`, or `"probabilistic"`
/// with `percentage`. Unknown types and keys are preserved in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelineConfigSampling {
    /// The sampling type (`"attribute_hash"` or `"probabilistic"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The attribute to hash (for `"attribute_hash"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribute: Option<String>,
    /// The sampling percentage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percentage: Option<f64>,
    /// Every other field of the sampling config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One observability destination (`ObservabilityDestination`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObservabilityDestination {
    /// The destination id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The workspace id the destination belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The destination name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The destination slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// Whether the destination is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The pipeline selectors of the destination.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selectors: Vec<PipelineConfigSelector>,
    /// The sampling configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub sampling: Nullable<PipelineConfigSampling>,
    /// The export protocol (`"grpc"`, `"http/protobuf"` or `"http/json"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<DestinationProtocol>,
    /// The export endpoint URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// Whether the endpoint connection is insecure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insecure: Option<bool>,
    /// The names of the configured header keys (values are never returned).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header_names: Vec<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Every other field of the destination.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/observability/destinations`
/// (`CreateDestinationRequest`). `insecure` and `enabled` are always sent,
/// defaulting to `false` and `true` as in client-python.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateDestinationRequest {
    /// The destination name.
    pub name: String,
    /// The destination slug.
    pub slug: String,
    /// The pipeline selectors.
    #[serde(default)]
    pub selectors: Vec<PipelineConfigSelector>,
    /// The export protocol.
    pub protocol: DestinationProtocol,
    /// The export endpoint URL.
    pub endpoint: String,
    /// The sampling configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub sampling: Nullable<PipelineConfigSampling>,
    /// Whether the endpoint connection is insecure.
    pub insecure: bool,
    /// The header key/value pairs sent with each export.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub headers: Nullable<Map<String, Value>>,
    /// Whether the destination is enabled.
    pub enabled: bool,
    /// The workspace to create the destination in (the API key's workspace
    /// when absent).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workspace_id: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateDestinationRequest {
    /// Creates a request with the required fields; `insecure` defaults to
    /// `false`, `enabled` to `true`, and the optional fields to absent.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        slug: impl Into<String>,
        selectors: Vec<PipelineConfigSelector>,
        protocol: DestinationProtocol,
        endpoint: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            slug: slug.into(),
            selectors,
            protocol,
            endpoint: endpoint.into(),
            sampling: Nullable::Absent,
            insecure: false,
            headers: Nullable::Absent,
            enabled: true,
            workspace_id: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PUT /v1/observability/destinations/{destination_id}`
/// (`UpdateDestinationRequest`). `name`, `slug`, `selectors`, `protocol`,
/// `insecure`, `endpoint` and `enabled` are required by the API and always
/// sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateDestinationRequest {
    /// The destination name.
    pub name: String,
    /// The destination slug.
    pub slug: String,
    /// The pipeline selectors.
    #[serde(default)]
    pub selectors: Vec<PipelineConfigSelector>,
    /// The export protocol.
    pub protocol: DestinationProtocol,
    /// Whether the endpoint connection is insecure.
    pub insecure: bool,
    /// The export endpoint URL.
    pub endpoint: String,
    /// Whether the destination is enabled.
    pub enabled: bool,
    /// The sampling configuration.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub sampling: Nullable<PipelineConfigSampling>,
    /// The header key/value pairs sent with each export.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub headers: Nullable<Map<String, Value>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl UpdateDestinationRequest {
    /// Creates a request with the required fields; the optional fields
    /// default to absent.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        slug: impl Into<String>,
        selectors: Vec<PipelineConfigSelector>,
        protocol: DestinationProtocol,
        insecure: bool,
        endpoint: impl Into<String>,
        enabled: bool,
    ) -> Self {
        Self {
            name: name.into(),
            slug: slug.into(),
            selectors,
            protocol,
            insecure,
            endpoint: endpoint.into(),
            enabled,
            sampling: Nullable::Absent,
            headers: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The query of `GET /v1/observability/destinations`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDestinations {
    /// The maximum number of destinations to return (API default 50).
    pub page_size: Option<u32>,
    /// The page number (API default 1).
    pub page: Option<u32>,
    /// The case-insensitive search query.
    pub q: Nullable<String>,
}

/// One page of destinations (`PaginatedResultDestination`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PaginatedResultDestination {
    /// The total number of destinations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The destinations of the page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ObservabilityDestination>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The cursor of the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/destinations`
/// (`DestinationsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DestinationsResponse {
    /// The page of destinations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destinations: Option<PaginatedResultDestination>,
    /// The scope of the listing (`"organization"` or `"workspace"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<DestinationsScope>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Destinations<'_> {
    /// Lists destinations (`GET /v1/observability/destinations`) with the
    /// query params of `query`.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListDestinations,
        opts: &RequestOptions,
    ) -> Result<DestinationsResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        if let Nullable::Value(q) = &query.q {
            request = request.query("q", q);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one destination (`POST /v1/observability/destinations`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Destinations::list`].
    pub async fn create(
        &self,
        req: &CreateDestinationRequest,
        opts: &RequestOptions,
    ) -> Result<ObservabilityDestination, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one destination (`GET
    /// /v1/observability/destinations/{destination_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `destination_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Destinations::create`].
    pub async fn get(
        &self,
        destination_id: &str,
        opts: &RequestOptions,
    ) -> Result<ObservabilityDestination, Error> {
        let path = format!("{PATH}/{}", encode_segment(destination_id)?);
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Replaces one destination (`PUT
    /// /v1/observability/destinations/{destination_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Destinations::get`], with an `extra` key of `req` naming a
    /// typed field rejected before any request.
    pub async fn update(
        &self,
        destination_id: &str,
        req: &UpdateDestinationRequest,
        opts: &RequestOptions,
    ) -> Result<ObservabilityDestination, Error> {
        let path = format!("{PATH}/{}", encode_segment(destination_id)?);
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::put_json(path, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one destination (`DELETE
    /// /v1/observability/destinations/{destination_id}`); the API returns no
    /// content.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `destination_id` is empty/`.`/`..`,
    /// before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send).
    pub async fn delete(&self, destination_id: &str, opts: &RequestOptions) -> Result<(), Error> {
        let path = format!("{PATH}/{}", encode_segment(destination_id)?);
        self.client.send(RawRequest::delete(path), opts).await?;
        Ok(())
    }
}
