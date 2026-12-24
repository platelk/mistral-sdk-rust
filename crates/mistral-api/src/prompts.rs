//! Prompts (`/v2/prompts*`): list/create/get/update/delete of registry
//! prompts, and the versioned content of one prompt (list/create/get/
//! update of versions). Typed on top of [`Client::send`](crate::Client::send).
//! Decoding is lenient: response fields are optional and unmodelled keys
//! are kept in `extra` and re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v2/prompts` path prefix.
const PATH: &str = "/v2/prompts";

/// The wire names of the typed fields of [`CreatePromptRequest`].
const CREATE_TYPED_KEYS: [&str; 8] = [
    "name",
    "definition",
    "title",
    "description",
    "notes",
    "sharingScope",
    "aliases",
    "workspaceRelation",
];

/// The wire names of the typed fields of [`UpdatePromptRequest`].
const UPDATE_TYPED_KEYS: [&str; 4] = ["title", "description", "sharingScope", "workspaceRelation"];

/// The wire names of the typed fields of [`CreatePromptVersionRequest`].
const CREATE_VERSION_TYPED_KEYS: [&str; 3] = ["definition", "notes", "aliases"];

/// The wire names of the typed fields of [`UpdatePromptVersionRequest`].
const UPDATE_VERSION_TYPED_KEYS: [&str; 2] = ["notes", "aliases"];

impl Client {
    /// Returns the prompts accessor.
    #[must_use]
    pub fn prompts(&self) -> Prompts<'_> {
        Prompts { client: self }
    }
}

/// The typed accessor of `/v2/prompts*`.
#[derive(Clone, Copy, Debug)]
pub struct Prompts<'a> {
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

/// Appends one repeated query pair per item (`style=form, explode=true`).
fn repeated_query(request: RawRequest, key: &str, values: &[String]) -> RawRequest {
    let mut request = request;
    for value in values {
        request = request.query(key, value.clone());
    }
    request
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
    /// The sharing scope of a registry object (`RegistrySharingScope`).
    RegistrySharingScope {
        SharingScopeUnspecified => "sharing_scope_unspecified",
        Private => "private",
        Workspace => "workspace",
    }
}

wire_enum! {
    /// The relation a subject holds on a shared registry object
    /// (`ShareRelation`).
    ShareRelation {
        ShareRelationUnspecified => "share_relation_unspecified",
        Reader => "reader",
        Writer => "writer",
    }
}

wire_enum! {
    /// The field a registry list is sorted by (`ListSortField`).
    ListSortField {
        ListSortFieldUnspecified => "list_sort_field_unspecified",
        CreatedAt => "list_sort_field_created_at",
        LastModifiedAt => "list_sort_field_last_modified_at",
        Name => "list_sort_field_name",
        Title => "list_sort_field_title",
    }
}

wire_enum! {
    /// The direction a registry list is sorted in (`ListSortDirection`).
    ListSortDirection {
        ListSortDirectionUnspecified => "list_sort_direction_unspecified",
        Asc => "list_sort_direction_asc",
        Desc => "list_sort_direction_desc",
    }
}

/// The query of `GET /v2/prompts` (`PromptsListRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListPromptsQuery {
    /// The page size (`pageSize`).
    pub page_size: Option<i64>,
    /// The page token (`pageToken`); `Null` sends an empty value.
    pub page_token: Nullable<String>,
    /// Filter by alias.
    pub alias: Option<String>,
    /// Case-insensitive substring match against the prompt name, title,
    /// description and content; blank values do not filter (`search`).
    pub search: Option<String>,
    /// Projection over each listed prompt, sent as repeated `fields` params.
    pub fields: Option<Vec<String>>,
    /// The sort field (`sort.field`); defaults to `created_at`.
    pub sort_field: Option<ListSortField>,
    /// The sort direction (`sort.direction`).
    pub sort_direction: Option<ListSortDirection>,
    /// REST-friendly alias for `sort.field` (`sort_by`): `created_at`,
    /// `last_modified_at`, `name`, `title`.
    pub sort_by: Option<String>,
    /// REST-friendly alias for `sort.direction` (`sort_direction`):
    /// `asc`, `desc`.
    pub sort_direction_alias: Option<String>,
}

/// The query of `GET /v2/prompts/{prompt_id}` (`PromptsGetRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetPromptQuery {
    /// Resolve this version instead of the latest.
    pub version: Option<i64>,
    /// Resolve this alias instead of the id.
    pub alias: Option<String>,
    /// Projection over the prompt, sent as repeated `fields` params.
    pub fields: Option<Vec<String>>,
}

/// The query of `GET /v2/prompts/{prompt_id}/versions/{version}`
/// (`PromptsGetVersionRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetPromptVersionQuery {
    /// Projection over the prompt, sent as repeated `fields` params.
    pub fields: Option<Vec<String>>,
}

/// One template variable of a prompt definition (`PromptVariable`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptVariable {
    /// The variable name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Every other field of the variable.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The versioned content of a prompt (`PromptDefinition`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PromptDefinition {
    /// The prompt template content.
    pub content: String,
    /// The template variables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<PromptVariable>,
    /// Every other field of the definition.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl PromptDefinition {
    /// Builds a definition with `content`.
    #[must_use]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            variables: Vec::new(),
            extra: Map::new(),
        }
    }
}

/// The body of `POST /v2/prompts` (`CreatePromptRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreatePromptRequest {
    /// The stable object name.
    pub name: String,
    /// The versioned prompt content.
    pub definition: PromptDefinition,
    /// The display title; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// The display description; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Notes for this version; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub notes: Nullable<String>,
    /// The sharing scope (`sharingScope`).
    #[serde(rename = "sharingScope", skip_serializing_if = "Option::is_none")]
    pub sharing_scope: Option<RegistrySharingScope>,
    /// Aliases pointing to this version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    /// The relation a subject holds on the shared object
    /// (`workspaceRelation`).
    #[serde(rename = "workspaceRelation", skip_serializing_if = "Option::is_none")]
    pub workspace_relation: Option<ShareRelation>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreatePromptRequest {
    /// Builds a create request with `name` and `definition`.
    #[must_use]
    pub fn new(name: impl Into<String>, definition: PromptDefinition) -> Self {
        Self {
            name: name.into(),
            definition,
            title: Nullable::Absent,
            description: Nullable::Absent,
            notes: Nullable::Absent,
            sharing_scope: None,
            aliases: None,
            workspace_relation: None,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v2/prompts/{prompt_id}` (`UpdatePromptRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdatePromptRequest {
    /// The new display title; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub title: Nullable<String>,
    /// The new display description; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The new sharing scope (`sharingScope`).
    #[serde(rename = "sharingScope", skip_serializing_if = "Option::is_none")]
    pub sharing_scope: Option<RegistrySharingScope>,
    /// The relation a subject holds on the shared object
    /// (`workspaceRelation`).
    #[serde(rename = "workspaceRelation", skip_serializing_if = "Option::is_none")]
    pub workspace_relation: Option<ShareRelation>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v2/prompts/{prompt_id}/versions`
/// (`CreatePromptVersionRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreatePromptVersionRequest {
    /// The versioned prompt content.
    pub definition: PromptDefinition,
    /// Notes for this version; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub notes: Nullable<String>,
    /// Aliases pointing to this version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreatePromptVersionRequest {
    /// Builds a create-version request with `definition`.
    #[must_use]
    pub fn new(definition: PromptDefinition) -> Self {
        Self {
            definition,
            notes: Nullable::Absent,
            aliases: None,
            extra: Map::new(),
        }
    }
}

/// The presence wrapper of a set of alias labels on update RPCs
/// (`AliasList`): `Some` with empty `values` clears all aliases, `None`
/// leaves them unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AliasList {
    /// The alias labels; always serialised so an empty set clears all
    /// aliases.
    #[serde(default)]
    pub values: Vec<String>,
    /// Every other field of the wrapper.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PATCH /v2/prompts/{prompt_id}/versions/{version}`
/// (`UpdatePromptVersionRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdatePromptVersionRequest {
    /// Notes for this version; `Null` clears, `Absent` omits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub notes: Nullable<String>,
    /// The alias set; `Some` replaces it (empty clears), `None` leaves it
    /// unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<AliasList>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One registry prompt (`Prompt`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prompt {
    /// The prompt id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The stable object name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The versioned prompt content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<PromptDefinition>,
    /// The resolved version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// Notes for this version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Aliases pointing to this version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// The sharing scope (`sharingScope`).
    #[serde(rename = "sharingScope", skip_serializing_if = "Option::is_none")]
    pub sharing_scope: Option<RegistrySharingScope>,
    /// The creation time (ISO 8601, `createdAt`).
    #[serde(rename = "createdAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The update time (ISO 8601, `updatedAt`).
    #[serde(rename = "updatedAt", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The latest version number (`latestVersion`).
    #[serde(rename = "latestVersion", skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<i64>,
    /// The display title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The display description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The creator (`createdBy`).
    #[serde(rename = "createdBy", skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    /// The creation time of the resolved version (ISO 8601,
    /// `versionCreatedAt`).
    #[serde(rename = "versionCreatedAt", skip_serializing_if = "Option::is_none")]
    pub version_created_at: Option<String>,
    /// Every other field of the prompt.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One version of a prompt (`PromptVersion`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptVersion {
    /// The version number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// The versioned prompt content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<PromptDefinition>,
    /// Notes for this version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Aliases pointing to this version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// The creation time (ISO 8601, `createdAt`).
    #[serde(rename = "createdAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Every other field of the version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v2/prompts` (`ListPromptsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListPromptsResponse {
    /// The prompts of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Prompt>,
    /// The next page token (`nextPageToken`).
    #[serde(rename = "nextPageToken", skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v2/prompts/{prompt_id}/versions`
/// (`ListPromptVersionsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListPromptVersionsResponse {
    /// The versions of the prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<PromptVersion>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v2/prompts/{prompt_id}/versions`
/// (`CreatePromptVersionResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreatePromptVersionResponse {
    /// The created (or deduplicated) version number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// Whether the content was deduplicated onto an existing version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deduplicated: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `DELETE /v2/prompts/{prompt_id}`
/// (`DeletePromptResponse`): an empty object; unmodelled keys are kept in
/// `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeletePromptResponse {
    /// Every field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Prompts<'_> {
    /// Lists the prompts (`GET /v2/prompts`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListPromptsQuery,
        opts: &RequestOptions,
    ) -> Result<ListPromptsResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page_size) = query.page_size {
            request = request.query("pageSize", page_size.to_string());
        }
        request = nullable_query(request, "pageToken", &query.page_token);
        if let Some(alias) = &query.alias {
            request = request.query("alias", alias.clone());
        }
        if let Some(search) = &query.search {
            request = request.query("search", search.clone());
        }
        if let Some(fields) = &query.fields {
            request = repeated_query(request, "fields", fields);
        }
        if let Some(sort_field) = &query.sort_field {
            request = request.query("sort.field", sort_field.as_str().to_owned());
        }
        if let Some(sort_direction) = &query.sort_direction {
            request = request.query("sort.direction", sort_direction.as_str().to_owned());
        }
        if let Some(sort_by) = &query.sort_by {
            request = request.query("sort_by", sort_by.clone());
        }
        if let Some(sort_direction) = &query.sort_direction_alias {
            request = request.query("sort_direction", sort_direction.clone());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one prompt (`POST /v2/prompts`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Prompts::list`].
    pub async fn create(
        &self,
        req: &CreatePromptRequest,
        opts: &RequestOptions,
    ) -> Result<Prompt, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one prompt (`GET /v2/prompts/{prompt_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `prompt_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Prompts::list`].
    pub async fn get(
        &self,
        prompt_id: &str,
        query: &GetPromptQuery,
        opts: &RequestOptions,
    ) -> Result<Prompt, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}"));
        if let Some(version) = query.version {
            request = request.query("version", version.to_string());
        }
        if let Some(alias) = &query.alias {
            request = request.query("alias", alias.clone());
        }
        if let Some(fields) = &query.fields {
            request = repeated_query(request, "fields", fields);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deletes one prompt (`DELETE /v2/prompts/{prompt_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `prompt_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Prompts::list`].
    pub async fn delete(
        &self,
        prompt_id: &str,
        opts: &RequestOptions,
    ) -> Result<DeletePromptResponse, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates the metadata of one prompt (`PATCH
    /// /v2/prompts/{prompt_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Prompts::create`], with the update typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `prompt_id`.
    pub async fn update_metadata(
        &self,
        prompt_id: &str,
        req: &UpdatePromptRequest,
        opts: &RequestOptions,
    ) -> Result<Prompt, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the versions of one prompt (`GET
    /// /v2/prompts/{prompt_id}/versions`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `prompt_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Prompts::list`].
    pub async fn list_versions(
        &self,
        prompt_id: &str,
        opts: &RequestOptions,
    ) -> Result<ListPromptVersionsResponse, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}/versions")), opts)
            .await?;
        decode(&response.body)
    }

    /// Creates one version of a prompt (`POST
    /// /v2/prompts/{prompt_id}/versions`).
    ///
    /// # Errors
    ///
    /// As in [`Prompts::create`], with the create-version typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `prompt_id`.
    pub async fn create_version(
        &self,
        prompt_id: &str,
        req: &CreatePromptVersionRequest,
        opts: &RequestOptions,
    ) -> Result<CreatePromptVersionResponse, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let body = build_body(req, &req.extra, &CREATE_VERSION_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/versions"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one version of a prompt (`GET
    /// /v2/prompts/{prompt_id}/versions/{version}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `prompt_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Prompts::list`].
    pub async fn get_version(
        &self,
        prompt_id: &str,
        version: i64,
        query: &GetPromptVersionQuery,
        opts: &RequestOptions,
    ) -> Result<Prompt, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/versions/{version}"));
        if let Some(fields) = &query.fields {
            request = repeated_query(request, "fields", fields);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Updates the metadata of one version (`PATCH
    /// /v2/prompts/{prompt_id}/versions/{version}`).
    ///
    /// # Errors
    ///
    /// As in [`Prompts::create`], with the update-version typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `prompt_id`.
    pub async fn update_version_metadata(
        &self,
        prompt_id: &str,
        version: i64,
        req: &UpdatePromptVersionRequest,
        opts: &RequestOptions,
    ) -> Result<Prompt, Error> {
        let id = encode_segment(prompt_id, "prompt_id")?;
        let body = build_body(req, &req.extra, &UPDATE_VERSION_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::patch_json(format!("{PATH}/{id}/versions/{version}"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }
}
