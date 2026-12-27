//! Logs (`POST /v1/observability/logs/search`, `GET
//! /v1/observability/logs/fields`, `GET
//! /v1/observability/logs/fields/{field_name}/options`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The field definitions and the deep log
//! payloads are passthrough JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the logs API.
const PATH: &str = "/v1/observability/logs";

/// The wire names of the typed fields of [`LogSearchRequest`].
const SEARCH_TYPED_KEYS: [&str; 6] = [
    "from",
    "to",
    "page_size",
    "cursor",
    "search_expression",
    "order",
];

impl Client {
    /// Returns the logs accessor.
    #[must_use]
    pub fn logs(&self) -> Logs<'_> {
        Logs { client: self }
    }
}

/// The typed accessor of `/v1/observability/logs*`.
#[derive(Clone, Copy, Debug)]
pub struct Logs<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Appends one optional query parameter; `Nullable::Null` is sent as an
/// empty value, `Nullable::Absent` sends nothing.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(v) => request.query(key, v.to_string()),
        Nullable::Null => request.query(key, String::new()),
        Nullable::Absent => request,
    }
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

/// The sort order of a logs search (`Order`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// `"asc"`.
    Asc,
    /// `"desc"`.
    Desc,
    /// Any other value, kept as is.
    Unknown(String),
}

impl Order {
    /// The wire string of this order.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for Order {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Order {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "asc" => Self::Asc,
            "desc" => Self::Desc,
            _ => Self::Unknown(value),
        })
    }
}

/// The body of `POST /v1/observability/logs/search` (`LogsRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LogSearchRequest {
    /// The start of the time range (ISO 8601, wire key `from`).
    #[serde(rename = "from", default, skip_serializing_if = "Nullable::is_absent")]
    pub from: Nullable<String>,
    /// The end of the time range (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub to: Nullable<String>,
    /// Maximum number of logs to return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// The filter expression.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub search_expression: Nullable<String>,
    /// The sort order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Order>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One log entry (`GetLog`); the deep attribute maps are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Log {
    /// The timestamp (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The trace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The span id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The severity text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity_text: Option<String>,
    /// The severity number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity_number: Option<i64>,
    /// The service name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_name: Option<String>,
    /// The log body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The event name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_name: Option<String>,
    /// Every other field of the log.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of logs (`FeedResultGetLog`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LogFeed {
    /// The logs of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Log>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The pagination cursor.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub cursor: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/observability/logs/search` (`GetLogs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetLogs {
    /// The page of logs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logs: Option<LogFeed>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/logs/fields` (`GetLogFields`);
/// the definitions are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetLogFields {
    /// The field definitions, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_definitions: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/logs/fields/{field_name}/options`
/// (`GetLogFieldOptions`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetLogFieldOptions {
    /// The distinct values of the field.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub options: Nullable<Vec<String>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Optional query parameters for [`Logs::fetch_options_with`] (additive
/// since wave 10, plan seq 95385); `from`/`to` bound the time range of
/// the distinct values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogOptionsQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
}

/// Optional query parameters for [`Logs::search_with`] (additive; Owner
/// T2 ruling Q1=A, plan seq 96162); client-python sends
/// `from`/`to`/`page_size`/`cursor` as query parameters on
/// `POST /v1/observability/logs/search`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogSearchQuery {
    /// Start of the time range, RFC 3339.
    pub from: Nullable<String>,
    /// End of the time range, RFC 3339.
    pub to: Nullable<String>,
    /// Maximum number of logs to return.
    pub page_size: Option<u32>,
    /// The pagination cursor.
    pub cursor: Nullable<String>,
}

impl Logs<'_> {
    /// Searches logs (`POST /v1/observability/logs/search`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the search response shape mapped to
    /// [`Error::Decode`].
    pub async fn search(
        &self,
        req: &LogSearchRequest,
        opts: &RequestOptions,
    ) -> Result<GetLogs, Error> {
        self.search_with(req, &LogSearchQuery::default(), opts)
            .await
    }

    /// As in [`Logs::search`], with the optional `from`/`to`/`page_size`/
    /// `cursor` query parameters that client-python sends on this route
    /// (additive; Owner T2 ruling Q1=A, plan seq 96162). The request body
    /// is unchanged and the plain method sends no query string.
    ///
    /// # Errors
    ///
    /// As in [`Logs::search`].
    pub async fn search_with(
        &self,
        req: &LogSearchRequest,
        query: &LogSearchQuery,
        opts: &RequestOptions,
    ) -> Result<GetLogs, Error> {
        let body = build_body(req, &req.extra, &SEARCH_TYPED_KEYS)?;
        let mut request = RawRequest::post_json(format!("{PATH}/search"), body);
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "cursor", &query.cursor);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the log field definitions (`GET
    /// /v1/observability/logs/fields`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the fields shape mapped to
    /// [`Error::Decode`].
    pub async fn list_fields(&self, opts: &RequestOptions) -> Result<GetLogFields, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/fields")), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the distinct values of one log field (`GET
    /// /v1/observability/logs/fields/{field_name}/options`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `field_name` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Logs::list_fields`].
    pub async fn fetch_options(
        &self,
        field_name: &str,
        opts: &RequestOptions,
    ) -> Result<GetLogFieldOptions, Error> {
        self.fetch_options_with(field_name, &LogOptionsQuery::default(), opts)
            .await
    }

    /// As in [`Logs::fetch_options`], with optional `from`/`to` query
    /// parameters (additive since wave 10, plan seq 95385).
    ///
    /// # Errors
    ///
    /// As in [`Logs::fetch_options`].
    pub async fn fetch_options_with(
        &self,
        field_name: &str,
        query: &LogOptionsQuery,
        opts: &RequestOptions,
    ) -> Result<GetLogFieldOptions, Error> {
        let field = encode_segment(field_name, "field_name")?;
        let mut request = RawRequest::get(format!("{PATH}/fields/{field}/options"));
        request = nullable_query(request, "from", &query.from);
        request = nullable_query(request, "to", &query.to);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
