//! Libraries (`GET/POST /v1/libraries`, `GET/DELETE/PATCH/PUT
//! /v1/libraries/{library_id}`) and library sharing (`GET/PUT/DELETE
//! /v1/libraries/{library_id}/share`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawBody, RawRequest, RequestOptions};

/// The `/v1/libraries` path prefix.
const PATH: &str = "/v1/libraries";

/// The wire names of the typed fields of [`ShareCreateRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const SHARE_TYPED_KEYS: [&str; 4] = ["level", "share_with_uuid", "share_with_type", "org_id"];

/// The wire names of the typed fields of [`CreateLibraryRequest`].
const CREATE_TYPED_KEYS: [&str; 4] = ["name", "description", "chunk_size", "owner_type"];

/// The wire names of the typed fields of [`UpdateLibraryRequest`].
const UPDATE_TYPED_KEYS: [&str; 2] = ["name", "description"];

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

/// The owner type of a library (`TriggersOwnerType`): `"workspace"` or
/// `"user"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnerType {
    /// `"workspace"`.
    Workspace,
    /// `"user"`.
    User,
    /// Any other value, kept as is.
    Unknown(String),
}

impl OwnerType {
    /// The wire string of this owner type.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Workspace => "workspace",
            Self::User => "user",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for OwnerType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for OwnerType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "workspace" => Self::Workspace,
            "user" => Self::User,
            _ => Self::Unknown(value),
        })
    }
}

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query(request: RawRequest, key: &str, value: &Nullable<String>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Appends the `Nullable<bool>` query pair when it carries a value.
fn nullable_bool_query(request: RawRequest, key: &str, value: &Nullable<bool>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Absent | Nullable::Null => request,
    }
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

/// The query of `GET /v1/libraries` (`LibrariesListV1Request`).
#[derive(Clone, Debug, Default)]
pub struct ListLibraries {
    /// Maximum number of libraries to return.
    pub page_size: Option<u32>,
    /// Continuation token from a previous response's `next_page_token`.
    pub page_token: Nullable<String>,
    /// Deprecated offset page; re-scans earlier pages.
    pub page: Option<u32>,
    /// Case-insensitive search on the library name.
    pub search: Nullable<String>,
    /// Deprecated upstream; kept for parity.
    pub filter_owned_by_me: Nullable<bool>,
}

/// The body of `POST /v1/libraries` (`CreateLibraryRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateLibraryRequest {
    /// The library name.
    #[serde(default)]
    pub name: String,
    /// The library description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The chunk size in characters (deprecated upstream, 256..=32768).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub chunk_size: Nullable<i64>,
    /// Who owns the created library.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub owner_type: Nullable<OwnerType>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PATCH /v1/libraries/{library_id}` and of the deprecated
/// `PUT /v1/libraries/{library_id}` (`UpdateLibraryRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateLibraryRequest {
    /// The new library name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The new library description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One library (`Library`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// The library id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The library name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The owner id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub owner_id: Nullable<String>,
    /// The owner type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<OwnerType>,
    /// The total size in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_size: Option<i64>,
    /// The number of documents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nb_documents: Option<i64>,
    /// The chunk size in characters.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub chunk_size: Nullable<i64>,
    /// The library emoji.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub emoji: Nullable<String>,
    /// The library description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The generated description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub generated_description: Nullable<String>,
    /// The number of explicit user members.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub explicit_user_members_count: Nullable<i64>,
    /// The number of explicit workspace members.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub explicit_workspace_members_count: Nullable<i64>,
    /// The organization sharing role.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub org_sharing_role: Nullable<String>,
    /// The generated name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub generated_name: Nullable<String>,
    /// Every other field of the library.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/libraries` (`ListLibrariesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListLibrariesResponse {
    /// The libraries of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Library>,
    /// The deprecated offset pagination metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub pagination: Nullable<Value>,
    /// The continuation token of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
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

    /// Lists libraries (`GET /v1/libraries`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListLibraries,
        opts: &RequestOptions,
    ) -> Result<ListLibrariesResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "page_token", &query.page_token);
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        request = nullable_query(request, "search", &query.search);
        request = nullable_bool_query(request, "filter_owned_by_me", &query.filter_owned_by_me);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one library (`POST /v1/libraries`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the library shape mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateLibraryRequest,
        opts: &RequestOptions,
    ) -> Result<Library, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH.to_owned(), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one library (`GET /v1/libraries/{library_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `library_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Libraries::list`].
    pub async fn get(&self, library_id: &str, opts: &RequestOptions) -> Result<Library, Error> {
        let id = encode_segment(library_id, "library_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one library with all its documents (`DELETE
    /// /v1/libraries/{library_id}`); the API answers `200` with the deleted
    /// library or `204` with an empty body.
    ///
    /// # Errors
    ///
    /// As in [`Libraries::get`].
    pub async fn delete(&self, library_id: &str, opts: &RequestOptions) -> Result<Library, Error> {
        let id = encode_segment(library_id, "library_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one library (`PATCH /v1/libraries/{library_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Libraries::create`], with the update typed keys.
    pub async fn update(
        &self,
        library_id: &str,
        req: &UpdateLibraryRequest,
        opts: &RequestOptions,
    ) -> Result<Library, Error> {
        let id = encode_segment(library_id, "library_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one library through the deprecated `PUT
    /// /v1/libraries/{library_id}` alias of [`Libraries::update`].
    ///
    /// # Errors
    ///
    /// As in [`Libraries::update`].
    pub async fn update_v1(
        &self,
        library_id: &str,
        req: &UpdateLibraryRequest,
        opts: &RequestOptions,
    ) -> Result<Library, Error> {
        let id = encode_segment(library_id, "library_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{id}"));
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
