//! Library sharing (`GET/PUT/DELETE /v1/libraries/{library_id}/share`),
//! typed on top of [`Client::send`](crate::Client::send). Decoding is
//! lenient: response fields are optional and unmodelled keys are kept in
//! `extra` and re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawBody, RawRequest, RequestOptions};

/// The `/v1/libraries` path prefix.
const PATH: &str = "/v1/libraries";

/// The wire names of the typed fields of [`ShareCreateRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const SHARE_TYPED_KEYS: [&str; 4] = ["level", "share_with_uuid", "share_with_type", "org_id"];

impl Client {
    /// Returns the libraries accessor.
    #[must_use]
    pub fn libraries(&self) -> Libraries<'_> {
        Libraries { client: self }
    }
}

/// The typed accessor of `/v1/libraries*`.
#[derive(Clone, Copy, Debug)]
pub struct Libraries<'a> {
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

/// The share level (`ShareEnum`): `"Viewer"` or `"Editor"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareLevel {
    /// `"Viewer"`.
    Viewer,
    /// `"Editor"`.
    Editor,
    /// Any other value, kept as is.
    Unknown(String),
}

impl ShareLevel {
    /// The wire string of this level.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Viewer => "Viewer",
            Self::Editor => "Editor",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ShareLevel {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ShareLevel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "Viewer" => Self::Viewer,
            "Editor" => Self::Editor,
            _ => Self::Unknown(value),
        })
    }
}

/// The body of `PUT /v1/libraries/{library_id}/share`
/// (`LibrariesShareCreateV1Request`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShareCreateRequest {
    /// The share level.
    pub level: ShareLevel,
    /// The id of the user or workspace to share with.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub share_with_uuid: Nullable<String>,
    /// The type of entity, used to share a library.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub share_with_type: Nullable<String>,
    /// The organization id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub org_id: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ShareCreateRequest {
    /// Builds a share request with `level`.
    #[must_use]
    pub fn new(level: ShareLevel) -> Self {
        Self {
            level,
            share_with_uuid: Nullable::Absent,
            share_with_type: Nullable::Absent,
            org_id: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// One sharing entry (`Sharing`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sharing {
    /// The library id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    /// The organization id (deprecated upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_id: Option<String>,
    /// The role.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The type of entity shared with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_with_type: Option<String>,
    /// The id of the user or workspace shared with.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub share_with_uuid: Nullable<String>,
    /// The user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub user_id: Nullable<String>,
    /// Every other field of the sharing entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/libraries/{library_id}/share`
/// (`ListSharingResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListSharingResponse {
    /// The sharing entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Sharing>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Libraries<'_> {
    /// Lists the sharing entries of one library (`GET
    /// /v1/libraries/{library_id}/share`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `library_id` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the list shape mapped to [`Error::Decode`].
    pub async fn list_shares(
        &self,
        library_id: &str,
        opts: &RequestOptions,
    ) -> Result<ListSharingResponse, Error> {
        let id = encode_segment(library_id, "library_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}/share")), opts)
            .await?;
        decode(&response.body)
    }

    /// Shares one library (`PUT /v1/libraries/{library_id}/share`).
    ///
    /// # Errors
    ///
    /// As in [`Libraries::list_shares`], plus [`Error::InvalidConfig`] for an
    /// `extra` key naming a typed field.
    pub async fn share(
        &self,
        library_id: &str,
        req: &ShareCreateRequest,
        opts: &RequestOptions,
    ) -> Result<Sharing, Error> {
        let id = encode_segment(library_id, "library_id")?;
        if req
            .extra
            .keys()
            .any(|key| SHARE_TYPED_KEYS.contains(&key.as_str()))
        {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let mut request = RawRequest::put(format!("{PATH}/{id}/share"));
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Removes one sharing entry (`DELETE
    /// /v1/libraries/{library_id}/share`); the API answers `200` with the
    /// removed entry or `204` with an empty body.
    ///
    /// # Errors
    ///
    /// As in [`Libraries::list_shares`].
    pub async fn unshare(&self, library_id: &str, opts: &RequestOptions) -> Result<Sharing, Error> {
        let id = encode_segment(library_id, "library_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}/share")), opts)
            .await?;
        decode(&response.body)
    }
}
