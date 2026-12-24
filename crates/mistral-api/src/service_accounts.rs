//! Service accounts (`/v1/service-accounts*`): list/create/get/update/
//! delete of workspace service accounts, the assignable roles, and the
//! role assignment of one account. Typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v1/service-accounts` path prefix.
const PATH: &str = "/v1/service-accounts";

/// The wire names of the typed fields of [`CreateServiceAccountRequest`].
const CREATE_TYPED_KEYS: [&str; 4] = ["name", "workspace_id", "description", "role_ids"];

/// The wire names of the typed fields of [`UpdateServiceAccountRequest`].
const UPDATE_TYPED_KEYS: [&str; 2] = ["description", "role_ids"];

/// The wire names of the typed fields of [`SetServiceAccountRolesRequest`].
const SET_ROLES_TYPED_KEYS: [&str; 1] = ["role_ids"];

impl Client {
    /// Returns the service-accounts accessor.
    #[must_use]
    pub fn service_accounts(&self) -> ServiceAccounts<'_> {
        ServiceAccounts { client: self }
    }
}

/// The typed accessor of `/v1/service-accounts*`.
#[derive(Clone, Copy, Debug)]
pub struct ServiceAccounts<'a> {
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
    /// The sort order of the service-account list (`SortOrder`).
    SortOrder {
        Asc => "asc",
        Desc => "desc",
    }
}

wire_enum! {
    /// The immutable kind of a service account (`ServiceAccountKind`).
    ServiceAccountKind {
        Service => "service",
        Agent => "agent",
        App => "app",
    }
}

impl std::fmt::Display for ServiceAccountKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The query of `GET /v1/service-accounts`
/// (`ListServiceAccountsV1ServiceAccountsGetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListServiceAccountsQuery {
    /// Filter by workspace.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workspace_id: Nullable<String>,
    /// Include soft-deleted accounts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_deleted: Option<bool>,
    /// Substring match on the account name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub q: Nullable<String>,
    /// Filter by the immutable kind of the account.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub kind: Nullable<ServiceAccountKind>,
    /// Sort order of the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<SortOrder>,
    /// Pagination offset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    /// Maximum number of accounts to return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// The query of `GET /v1/service-accounts/assignable-roles`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AssignableRolesQuery {
    /// The workspace whose roles are listed.
    pub workspace_id: String,
}

/// The body of `POST /v1/service-accounts` (`CreateServiceAccountRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateServiceAccountRequest {
    /// The account name.
    pub name: String,
    /// The workspace the account belongs to.
    pub workspace_id: String,
    /// The account description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The role ids to assign at creation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_ids: Option<Vec<String>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateServiceAccountRequest {
    /// Builds a create request with `name` and `workspace_id`.
    #[must_use]
    pub fn new(name: impl Into<String>, workspace_id: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            workspace_id: workspace_id.into(),
            description: Nullable::Absent,
            role_ids: None,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v1/service-accounts/{service_account_id}`
/// (`UpdateServiceAccountRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UpdateServiceAccountRequest {
    /// The new account description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The full set of role ids to assign.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub role_ids: Nullable<Vec<String>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PUT .../roles` (`SetServiceAccountRolesRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SetServiceAccountRolesRequest {
    /// The full set of role ids to assign.
    pub role_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SetServiceAccountRolesRequest {
    /// Builds a set-roles request with `role_ids`.
    #[must_use]
    pub fn new(role_ids: Vec<String>) -> Self {
        Self {
            role_ids,
            extra: Map::new(),
        }
    }
}

/// One service account (`ServiceAccount`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceAccount {
    /// The account id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The account name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The customer id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_id: Option<String>,
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The account description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The immutable kind of the account, set at creation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ServiceAccountKind>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601), when soft-deleted.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// Every other field of the account.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/service-accounts`
/// (`ListServiceAccountsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListServiceAccountsResponse {
    /// The accounts of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ServiceAccount>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One assignable role (`AssignableServiceAccountRole`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AssignableServiceAccountRole {
    /// The role uuid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    /// The role name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The role description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether this is a custom role.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_custom_role: Option<bool>,
    /// Every other field of the role.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../assignable-roles`
/// (`ListAssignableServiceAccountRolesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListAssignableServiceAccountRolesResponse {
    /// The assignable roles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<AssignableServiceAccountRole>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One assigned role (`ServiceAccountRole`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceAccountRole {
    /// The role id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_id: Option<String>,
    /// Every other field of the role entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../roles` (`ListServiceAccountRolesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListServiceAccountRolesResponse {
    /// The assigned roles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ServiceAccountRole>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ServiceAccounts<'_> {
    /// Lists the service accounts (`GET /v1/service-accounts`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListServiceAccountsQuery,
        opts: &RequestOptions,
    ) -> Result<ListServiceAccountsResponse, Error> {
        let mut request = RawRequest::get(PATH);
        request = nullable_query(request, "workspace_id", &query.workspace_id);
        if let Some(include_deleted) = query.include_deleted {
            request = request.query("include_deleted", include_deleted.to_string());
        }
        request = nullable_query(request, "q", &query.q);
        request = nullable_query(request, "kind", &query.kind);
        if let Some(order) = &query.order {
            request = request.query("order", order.as_str().to_owned());
        }
        if let Some(offset) = query.offset {
            request = request.query("offset", offset.to_string());
        }
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the roles assignable to service accounts of one workspace
    /// (`GET /v1/service-accounts/assignable-roles`).
    ///
    /// # Errors
    ///
    /// As in [`ServiceAccounts::list`].
    pub async fn list_assignable_roles(
        &self,
        query: &AssignableRolesQuery,
        opts: &RequestOptions,
    ) -> Result<ListAssignableServiceAccountRolesResponse, Error> {
        let request = RawRequest::get(format!("{PATH}/assignable-roles"))
            .query("workspace_id", query.workspace_id.clone());
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one service account (`POST /v1/service-accounts`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`ServiceAccounts::list`].
    pub async fn create(
        &self,
        req: &CreateServiceAccountRequest,
        opts: &RequestOptions,
    ) -> Result<ServiceAccount, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one service account (`GET
    /// /v1/service-accounts/{service_account_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `service_account_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`ServiceAccounts::list`].
    pub async fn get(
        &self,
        service_account_id: &str,
        opts: &RequestOptions,
    ) -> Result<ServiceAccount, Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one service account (`PATCH
    /// /v1/service-accounts/{service_account_id}`).
    ///
    /// # Errors
    ///
    /// As in [`ServiceAccounts::create`], with the update typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `service_account_id`.
    pub async fn update(
        &self,
        service_account_id: &str,
        req: &UpdateServiceAccountRequest,
        opts: &RequestOptions,
    ) -> Result<ServiceAccount, Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one service account (`DELETE
    /// /v1/service-accounts/{service_account_id}`, `204` with an empty
    /// body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `service_account_id` is
    /// empty/`.`/`..`, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send).
    pub async fn delete(
        &self,
        service_account_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        self.client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        Ok(())
    }

    /// Replaces the roles of one service account (`PUT
    /// /v1/service-accounts/{service_account_id}/roles`).
    ///
    /// # Errors
    ///
    /// As in [`ServiceAccounts::create`], with the set-roles typed keys,
    /// plus [`Error::InvalidConfig`] for an empty/`.`/`..`
    /// `service_account_id`.
    pub async fn set_roles(
        &self,
        service_account_id: &str,
        req: &SetServiceAccountRolesRequest,
        opts: &RequestOptions,
    ) -> Result<ServiceAccount, Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        let body = build_body(req, &req.extra, &SET_ROLES_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{id}/roles"));
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Lists the roles of one service account (`GET
    /// /v1/service-accounts/{service_account_id}/roles`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `service_account_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`ServiceAccounts::list`].
    pub async fn list_roles(
        &self,
        service_account_id: &str,
        opts: &RequestOptions,
    ) -> Result<ListServiceAccountRolesResponse, Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}/roles")), opts)
            .await?;
        decode(&response.body)
    }
}

impl ServiceAccounts<'_> {
    /// Suspends one service account (`POST
    /// /v1/service-accounts/{service_account_id}/suspend`, no body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `service_account_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`ServiceAccounts::list`], with a 2xx body that is not a JSON
    /// object of the service-account shape mapped to [`Error::Decode`].
    pub async fn suspend(
        &self,
        service_account_id: &str,
        opts: &RequestOptions,
    ) -> Result<ServiceAccount, Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/suspend"), Value::Null);
        request.body = crate::RawBody::Empty;
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Resumes one service account (`POST
    /// /v1/service-accounts/{service_account_id}/resume`, no body).
    ///
    /// # Errors
    ///
    /// As in [`ServiceAccounts::suspend`].
    pub async fn resume(
        &self,
        service_account_id: &str,
        opts: &RequestOptions,
    ) -> Result<ServiceAccount, Error> {
        let id = encode_segment(service_account_id, "service_account_id")?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/resume"), Value::Null);
        request.body = crate::RawBody::Empty;
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
