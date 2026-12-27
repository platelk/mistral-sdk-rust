//! Users (`/v1/users/me*`, `/v1/whoami`): the caller's identity, their
//! organizations and workspaces, and the `whoami` principal lookup. Typed
//! on top of [`Client::send`](crate::Client::send). Decoding is lenient:
//! response fields are optional and unmodelled keys are kept in `extra`
//! and re-serialised unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v1/users/me` path prefix.
const PATH: &str = "/v1/users/me";

impl Client {
    /// Returns the users accessor.
    #[must_use]
    pub fn users(&self) -> Users<'_> {
        Users { client: self }
    }
}

/// The typed accessor of `/v1/users/me*` and `/v1/whoami`.
#[derive(Clone, Copy, Debug)]
pub struct Users<'a> {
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

/// The query of `GET /v1/users/me/organizations` and
/// `GET /v1/users/me/workspaces`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListUsersQuery {
    /// The number of entries to skip before returning results.
    pub offset: Option<i64>,
    /// The maximum number of entries to return.
    pub limit: Option<i64>,
    /// Filter by organization id. Sent only by [`Users::list_workspaces`]
    /// (additive since wave 10, plan seq 95385); [`Users::list_organizations`]
    /// ignores it, matching the Python SDK.
    pub organization_id: Option<String>,
}

/// The workspace of a user identity (`UserIdentityWorkspace`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserIdentityWorkspace {
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The workspace name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Every other field of the workspace.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The organization of a user identity (`UserIdentityOrganization`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserIdentityOrganization {
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The organization name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Every other field of the organization.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The API key of a user identity (`UserIdentityAPIKey`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserIdentityAPIKey {
    /// The API key id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The API key name; `Null` when unset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// Every other field of the API key.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The caller's identity (`GET /v1/users/me`, `UserIdentity`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserIdentity {
    /// The user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The email; `Null` when unset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub email: Nullable<String>,
    /// The first name; `Null` when unset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub first_name: Nullable<String>,
    /// The last name; `Null` when unset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub last_name: Nullable<String>,
    /// The active workspace.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workspace: Nullable<UserIdentityWorkspace>,
    /// The active organization.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub organization: Nullable<UserIdentityOrganization>,
    /// The API key in use.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub api_key: Nullable<UserIdentityAPIKey>,
    /// Every other field of the identity.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One organization of the caller (`UserOrganization`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserOrganization {
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The organization name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Every other field of the organization.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/users/me/organizations`
/// (`ListOrganizationsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListOrganizationsResponse {
    /// The organizations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub organizations: Vec<UserOrganization>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One workspace of the caller (`UserWorkspace`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserWorkspace {
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The workspace name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The owning organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    /// Every other field of the workspace.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/users/me/workspaces`
/// (`ListWorkspacesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListWorkspacesResponse {
    /// The workspaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<UserWorkspace>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The organization of a `whoami` response (`WhoamiOrganization`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WhoamiOrganization {
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The organization name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The organization tier; `Null` when unset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub org_tier: Nullable<String>,
    /// Whether the organization is internal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal: Option<bool>,
    /// The organization kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Every other field of the organization.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The principal of a `whoami` response, tagged by `principal_type`
/// (`Principal`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "principal_type")]
pub enum Principal {
    /// A human user principal (`"user"`).
    #[serde(rename = "user")]
    User {
        /// The user id.
        id: String,
        /// The email; `Null` when unset.
        #[serde(default, skip_serializing_if = "Nullable::is_absent")]
        email: Nullable<String>,
        /// The first name; `Null` when unset.
        #[serde(default, skip_serializing_if = "Nullable::is_absent")]
        first_name: Nullable<String>,
        /// The last name; `Null` when unset.
        #[serde(default, skip_serializing_if = "Nullable::is_absent")]
        last_name: Nullable<String>,
        /// Every other field of the principal.
        #[serde(flatten)]
        extra: Map<String, Value>,
    },
    /// A service-account principal (`"service_account"`).
    #[serde(rename = "service_account")]
    ServiceAccount {
        /// The service account id.
        service_account_id: String,
        /// The service account name; `Null` when unset.
        #[serde(default, skip_serializing_if = "Nullable::is_absent")]
        name: Nullable<String>,
        /// Every other field of the principal.
        #[serde(flatten)]
        extra: Map<String, Value>,
    },
    /// An unrecognised principal (`"UNKNOWN"`), kept raw.
    #[serde(rename = "UNKNOWN")]
    Unknown {
        /// The raw principal payload.
        raw: Value,
        /// Always `true` for this variant.
        #[serde(default)]
        is_unknown: bool,
        /// Every other field of the principal.
        #[serde(flatten)]
        extra: Map<String, Value>,
    },
}

/// The response of `GET /v1/whoami` (`WhoamiResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WhoamiResponse {
    /// The authenticated principal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub principal: Option<Principal>,
    /// The customer id; `Null` when unset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub customer_id: Nullable<String>,
    /// The active organization.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub organization: Nullable<WhoamiOrganization>,
    /// The active workspace.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workspace: Nullable<UserIdentityWorkspace>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Users<'_> {
    /// Gets the caller's identity (`GET /v1/users/me`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the identity shape mapped to
    /// [`Error::Decode`].
    pub async fn get_identity(&self, opts: &RequestOptions) -> Result<UserIdentity, Error> {
        let response = self.client.send(RawRequest::get(PATH), opts).await?;
        decode(&response.body)
    }

    /// Lists the caller's organizations (`GET
    /// /v1/users/me/organizations`).
    ///
    /// # Errors
    ///
    /// As in [`Users::get_identity`].
    pub async fn list_organizations(
        &self,
        query: &ListUsersQuery,
        opts: &RequestOptions,
    ) -> Result<ListOrganizationsResponse, Error> {
        let mut request = RawRequest::get(format!("{PATH}/organizations"));
        if let Some(offset) = query.offset {
            request = request.query("offset", offset.to_string());
        }
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the caller's workspaces (`GET /v1/users/me/workspaces`).
    ///
    /// # Errors
    ///
    /// As in [`Users::get_identity`].
    pub async fn list_workspaces(
        &self,
        query: &ListUsersQuery,
        opts: &RequestOptions,
    ) -> Result<ListWorkspacesResponse, Error> {
        let mut request = RawRequest::get(format!("{PATH}/workspaces"));
        if let Some(offset) = query.offset {
            request = request.query("offset", offset.to_string());
        }
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        if let Some(organization_id) = &query.organization_id {
            request = request.query("organization_id", organization_id);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets the authenticated principal (`GET /v1/whoami`).
    ///
    /// # Errors
    ///
    /// As in [`Users::get_identity`].
    pub async fn whoami(&self, opts: &RequestOptions) -> Result<WhoamiResponse, Error> {
        let response = self
            .client
            .send(RawRequest::get("/v1/whoami"), opts)
            .await?;
        decode(&response.body)
    }
}
