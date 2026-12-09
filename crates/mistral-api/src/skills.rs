//! Skills (`/v2/skills*`): list/create/get/update/delete of registry
//! skills, and the versioned content of one skill (list/create/get/update
//! of versions). Typed on top of [`Client::send`](crate::Client::send).
//! Decoding is lenient: response fields are optional and unmodelled keys
//! are kept in `extra` and re-serialised unchanged. The `definition`
//! payload (description/body/assets) is modelled; asset contents keep
//! unmodelled keys in their own `extra`.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v2/skills` path prefix.
const PATH: &str = "/v2/skills";

/// The wire names of the typed fields of [`CreateSkillRequest`].
const CREATE_TYPED_KEYS: [&str; 6] = [
    "name",
    "definition",
    "notes",
    "sharingScope",
    "aliases",
    "workspaceRelation",
];

/// The wire names of the typed fields of [`UpdateSkillRequest`].
const UPDATE_TYPED_KEYS: [&str; 2] = ["sharingScope", "workspaceRelation"];

/// The wire names of the typed fields of [`CreateSkillVersionRequest`].
const CREATE_VERSION_TYPED_KEYS: [&str; 3] = ["definition", "notes", "aliases"];

/// The wire names of the typed fields of [`UpdateSkillVersionRequest`].
const UPDATE_VERSION_TYPED_KEYS: [&str; 2] = ["notes", "aliases"];

impl Client {
    /// Returns the skills accessor.
    #[must_use]
    pub fn skills(&self) -> Skills<'_> {
        Skills { client: self }
    }
}

/// The typed accessor of `/v2/skills*`.
#[derive(Clone, Copy, Debug)]
pub struct Skills<'a> {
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

/// The query of `GET /v2/skills` (`SkillsListRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSkillsQuery {
    /// The page size (`pageSize`).
    pub page_size: Option<i64>,
    /// The page token (`pageToken`); `Null` sends an empty value.
    pub page_token: Nullable<String>,
    /// Filter by alias.
    pub alias: Option<String>,
    /// Projection over each listed skill, sent as repeated `fields` params.
    /// `definition.description` is the only definition path a list
    /// accepts; body and assets are read one skill at a time with `get`.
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

/// The query of `GET /v2/skills/{skill_id}` (`SkillsGetRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetSkillQuery {
    /// Resolve this version instead of the latest.
    pub version: Option<i64>,
    /// Resolve this alias instead of the id.
    pub alias: Option<String>,
    /// Projection over the skill, sent as repeated `fields` params.
    pub fields: Option<Vec<String>>,
}

/// The query of `GET /v2/skills/{skill_id}/versions/{version}`
/// (`SkillsGetVersionRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetSkillVersionQuery {
    /// Projection over the skill, sent as repeated `fields` params.
    pub fields: Option<Vec<String>>,
}

/// One asset of a skill definition (`SkillAssetContent`): either
/// `textContent` or `rawContent` plus `isExecutable`. Decoding is lenient:
/// unmodelled keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillAssetContent {
    /// The text content (`textContent`).
    #[serde(rename = "textContent", skip_serializing_if = "Option::is_none")]
    pub text_content: Option<String>,
    /// The raw content (`rawContent`).
    #[serde(rename = "rawContent", skip_serializing_if = "Option::is_none")]
    pub raw_content: Option<String>,
    /// Whether the asset is executable (`isExecutable`).
    #[serde(rename = "isExecutable", skip_serializing_if = "Option::is_none")]
    pub is_executable: Option<bool>,
    /// Every other field of the asset.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The versioned content of a skill (`SkillDefinition`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillDefinition {
    /// The skill description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The skill body (e.g. the SKILL.md instructions).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The named assets of the skill.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub assets: BTreeMap<String, SkillAssetContent>,
    /// Every other field of the definition.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v2/skills` (`CreateSkillRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateSkillRequest {
    /// The stable object name.
    pub name: String,
    /// The versioned skill content.
    pub definition: SkillDefinition,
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

impl CreateSkillRequest {
    /// Builds a create request with `name` and `definition`.
    #[must_use]
    pub fn new(name: impl Into<String>, definition: SkillDefinition) -> Self {
        Self {
            name: name.into(),
            definition,
            notes: Nullable::Absent,
            sharing_scope: None,
            aliases: None,
            workspace_relation: None,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v2/skills/{skill_id}` (`UpdateSkillRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdateSkillRequest {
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

/// The body of `POST /v2/skills/{skill_id}/versions`
/// (`CreateSkillVersionRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateSkillVersionRequest {
    /// The versioned skill content.
    pub definition: SkillDefinition,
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

impl CreateSkillVersionRequest {
    /// Builds a create-version request with `definition`.
    #[must_use]
    pub fn new(definition: SkillDefinition) -> Self {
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

/// The body of `PATCH /v2/skills/{skill_id}/versions/{version}`
/// (`UpdateSkillVersionRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdateSkillVersionRequest {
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

/// One registry skill (`Skill`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    /// The skill id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The stable object name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The versioned skill content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<SkillDefinition>,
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
    /// Every other field of the skill.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One version of a skill (`SkillVersion`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillVersion {
    /// The version number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// The versioned skill content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<SkillDefinition>,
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

/// The response of `GET /v2/skills` (`ListSkillsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListSkillsResponse {
    /// The skills of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Skill>,
    /// The next page token (`nextPageToken`).
    #[serde(rename = "nextPageToken", skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v2/skills/{skill_id}/versions`
/// (`ListSkillVersionsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListSkillVersionsResponse {
    /// The versions of the skill.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<SkillVersion>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v2/skills/{skill_id}/versions`
/// (`CreateSkillVersionResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateSkillVersionResponse {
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

/// The response of `DELETE /v2/skills/{skill_id}`
/// (`DeleteSkillResponse`): an empty object; unmodelled keys are kept in
/// `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteSkillResponse {
    /// Every field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Skills<'_> {
    /// Lists the skills (`GET /v2/skills`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListSkillsQuery,
        opts: &RequestOptions,
    ) -> Result<ListSkillsResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page_size) = query.page_size {
            request = request.query("pageSize", page_size.to_string());
        }
        request = nullable_query(request, "pageToken", &query.page_token);
        if let Some(alias) = &query.alias {
            request = request.query("alias", alias.clone());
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

    /// Creates one skill (`POST /v2/skills`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Skills::list`].
    pub async fn create(
        &self,
        req: &CreateSkillRequest,
        opts: &RequestOptions,
    ) -> Result<Skill, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one skill (`GET /v2/skills/{skill_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `skill_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Skills::list`].
    pub async fn get(
        &self,
        skill_id: &str,
        query: &GetSkillQuery,
        opts: &RequestOptions,
    ) -> Result<Skill, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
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

    /// Deletes one skill (`DELETE /v2/skills/{skill_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `skill_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Skills::list`].
    pub async fn delete(
        &self,
        skill_id: &str,
        opts: &RequestOptions,
    ) -> Result<DeleteSkillResponse, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates the metadata of one skill (`PATCH
    /// /v2/skills/{skill_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Skills::create`], with the update typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `skill_id`.
    pub async fn update_metadata(
        &self,
        skill_id: &str,
        req: &UpdateSkillRequest,
        opts: &RequestOptions,
    ) -> Result<Skill, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the versions of one skill (`GET
    /// /v2/skills/{skill_id}/versions`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `skill_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Skills::list`].
    pub async fn list_versions(
        &self,
        skill_id: &str,
        opts: &RequestOptions,
    ) -> Result<ListSkillVersionsResponse, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}/versions")), opts)
            .await?;
        decode(&response.body)
    }

    /// Creates one version of a skill (`POST
    /// /v2/skills/{skill_id}/versions`).
    ///
    /// # Errors
    ///
    /// As in [`Skills::create`], with the create-version typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `skill_id`.
    pub async fn create_version(
        &self,
        skill_id: &str,
        req: &CreateSkillVersionRequest,
        opts: &RequestOptions,
    ) -> Result<CreateSkillVersionResponse, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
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

    /// Gets one version of a skill (`GET
    /// /v2/skills/{skill_id}/versions/{version}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `skill_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Skills::list`].
    pub async fn get_version(
        &self,
        skill_id: &str,
        version: i64,
        query: &GetSkillVersionQuery,
        opts: &RequestOptions,
    ) -> Result<Skill, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/versions/{version}"));
        if let Some(fields) = &query.fields {
            request = repeated_query(request, "fields", fields);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Updates the metadata of one version (`PATCH
    /// /v2/skills/{skill_id}/versions/{version}`).
    ///
    /// # Errors
    ///
    /// As in [`Skills::create`], with the update-version typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `skill_id`.
    pub async fn update_version_metadata(
        &self,
        skill_id: &str,
        version: i64,
        req: &UpdateSkillVersionRequest,
        opts: &RequestOptions,
    ) -> Result<Skill, Error> {
        let id = encode_segment(skill_id, "skill_id")?;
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
