//! The workflows control plane (`/v1/workflows*`), mirroring
//! `mistralai/client/workflows.py`: list/get/update/archive/unarchive/tags
//! of workflows, list/get/execute of registrations, and the two execute
//! endpoints. Built on [`mistral_api::Client::send`], so bearer auth,
//! retries and the error mapping come from the transport.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_api::Error> {
//! use mistral_api::Client;
//! use mistral_workflows::control_plane::{ListWorkflows, Workflows};
//!
//! let workflows = Workflows::new(Client::from_env()?);
//! let page = workflows
//!     .list(&ListWorkflows::default(), &Default::default())
//!     .await?;
//! println!("{} workflows", page.workflows.len());
//! # Ok(())
//! # }
//! ```

pub mod types;

use mistral_api::{Client, Error, Nullable, RawBody, RawRequest, RequestOptions};
use serde::Serialize;
use serde_json::{Map, Value};

pub use types::{
    DeploymentStatus, ExecuteWorkflowResponse, GetRegistration, ListRegistrations, ListWorkflows,
    QueryDefinition, SignalDefinition, UpdateDefinition, Workflow, WorkflowArchiveResponse,
    WorkflowBasicDefinition, WorkflowBulkArchiveRequest, WorkflowBulkArchiveResponse,
    WorkflowBulkError, WorkflowBulkUnarchiveRequest, WorkflowBulkUnarchiveResponse,
    WorkflowCodeDefinition, WorkflowExecutionRequest, WorkflowExecutionResponse,
    WorkflowExecutionStatus, WorkflowExecutionSyncResponse, WorkflowGetResponse,
    WorkflowListResponse, WorkflowMetadata, WorkflowOrder, WorkflowRegistration,
    WorkflowRegistrationGetResponse, WorkflowRegistrationListResponse,
    WorkflowRegistrationWithWorkerStatus, WorkflowSortBy, WorkflowTagsAddRequest, WorkflowType,
    WorkflowUnarchiveResponse, WorkflowUpdateRequest, WorkflowUpdateResponse,
    WorkflowWithWorkerStatus,
};

/// The `/v1/workflows` path prefix.
const PATH: &str = "/v1/workflows";

/// The wire names of the typed fields of [`WorkflowExecutionRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const EXECUTION_TYPED_KEYS: [&str; 11] = [
    "execution_id",
    "input",
    "wait_for_result",
    "timeout_seconds",
    "custom_tracing_attributes",
    "force_new_trace",
    "traceparent",
    "extensions",
    "call_context",
    "task_queue",
    "deployment_name",
];

/// The wire names of the typed fields of [`WorkflowUpdateRequest`].
const UPDATE_TYPED_KEYS: [&str; 4] = [
    "display_name",
    "description",
    "available_in_chat_assistant",
    "tags",
];

/// The wire names of the typed fields of [`WorkflowBulkArchiveRequest`] and
/// [`WorkflowBulkUnarchiveRequest`].
const BULK_TYPED_KEYS: [&str; 1] = ["workflow_ids"];

/// The wire names of the typed fields of [`WorkflowTagsAddRequest`].
const TAGS_TYPED_KEYS: [&str; 1] = ["tags"];

/// The entry point of the workflows control plane client.
#[derive(Clone, Debug)]
pub struct Workflows {
    client: Client,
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

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query(request: RawRequest, key: &str, value: &Nullable<String>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Appends the `Nullable` query pair of an enum when it carries a value.
fn nullable_enum_query<T>(
    request: RawRequest,
    key: &str,
    value: &Nullable<T>,
    as_str: impl Fn(&T) -> &str,
) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, as_str(value)),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Appends the `Nullable` query pair of a displayable value when it carries
/// a value.
fn nullable_flag_query<T: std::fmt::Display>(
    request: RawRequest,
    key: &str,
    value: &Nullable<T>,
) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Builds the query of `GET /v1/workflows` (form style, explode: repeated
/// keys for list params).
fn list_query(mut request: RawRequest, query: &ListWorkflows) -> RawRequest {
    if let Some(status) = &query.status {
        for status in status {
            request = request.query("status", status.as_str());
        }
    }
    if let Some(include_shared) = query.include_shared {
        request = request.query("include_shared", include_shared.to_string());
    }
    request = nullable_flag_query(
        request,
        "available_in_chat_assistant",
        &query.available_in_chat_assistant,
    );
    if let Some(names) = &query.deployment_name {
        for name in names {
            request = request.query("deployment_name", name);
        }
    }
    request = nullable_enum_query(
        request,
        "deployment_status",
        &query.deployment_status,
        DeploymentStatus::as_str,
    );
    request = nullable_flag_query(request, "archived", &query.archived);
    if let Some(tags) = &query.tags {
        for tag in tags {
            request = request.query("tags", tag);
        }
    }
    if let Some(tags) = &query.exclude_tags {
        for tag in tags {
            request = request.query("exclude_tags", tag);
        }
    }
    if let Some(order) = &query.order {
        request = request.query("order", order.as_str());
    }
    request = nullable_query(request, "cursor", &query.cursor);
    if let Some(limit) = query.limit {
        request = request.query("limit", limit.to_string());
    }
    if let Some(active_only) = query.active_only {
        request = request.query("active_only", active_only.to_string());
    }
    request = nullable_query(request, "search", &query.search);
    if let Some(sort_by) = &query.sort_by {
        request = request.query("sort_by", sort_by.as_str());
    }
    request
}

/// Builds the query of `GET /v1/workflows/registrations`.
fn registrations_query(mut request: RawRequest, query: &ListRegistrations) -> RawRequest {
    request = nullable_query(request, "workflow_id", &query.workflow_id);
    request = nullable_query(request, "task_queue", &query.task_queue);
    if let Some(active_only) = query.active_only {
        request = request.query("active_only", active_only.to_string());
    }
    if let Some(include_shared) = query.include_shared {
        request = request.query("include_shared", include_shared.to_string());
    }
    request = nullable_query(request, "workflow_name", &query.workflow_name);
    request = nullable_query(request, "workflow_search", &query.workflow_search);
    request = nullable_flag_query(request, "archived", &query.archived);
    if let Some(with_workflow) = query.with_workflow {
        request = request.query("with_workflow", with_workflow.to_string());
    }
    request = nullable_flag_query(
        request,
        "available_in_chat_assistant",
        &query.available_in_chat_assistant,
    );
    if let Some(tags) = &query.exclude_tags {
        for tag in tags {
            request = request.query("exclude_tags", tag);
        }
    }
    if let Some(limit) = query.limit {
        request = request.query("limit", limit.to_string());
    }
    request = nullable_query(request, "cursor", &query.cursor);
    request
}

/// Builds the query of `GET /v1/workflows/registrations/{id}`.
fn registration_query(mut request: RawRequest, query: &GetRegistration) -> RawRequest {
    if let Some(with_workflow) = query.with_workflow {
        request = request.query("with_workflow", with_workflow.to_string());
    }
    if let Some(include_shared) = query.include_shared {
        request = request.query("include_shared", include_shared.to_string());
    }
    request
}

impl Workflows {
    /// Wraps a configured [`Client`].
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// The wrapped client.
    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Lists workflows (`GET /v1/workflows`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send), with a
    /// 2xx body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListWorkflows,
        opts: &RequestOptions,
    ) -> Result<WorkflowListResponse, Error> {
        let response = self
            .client
            .send(list_query(RawRequest::get(PATH), query), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists workflow registrations (`GET /v1/workflows/registrations`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::list`].
    pub async fn list_registrations(
        &self,
        query: &ListRegistrations,
        opts: &RequestOptions,
    ) -> Result<WorkflowRegistrationListResponse, Error> {
        let response = self
            .client
            .send(
                registrations_query(RawRequest::get(format!("{PATH}/registrations")), query),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Executes a workflow by name or ID (`POST
    /// /v1/workflows/{workflow_identifier}/execute`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when the identifier is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Workflows::list`].
    pub async fn execute(
        &self,
        workflow_identifier: &str,
        req: &WorkflowExecutionRequest,
        opts: &RequestOptions,
    ) -> Result<ExecuteWorkflowResponse, Error> {
        let id = encode_segment(workflow_identifier, "workflow_identifier")?;
        let body = build_body(req, &req.extra, &EXECUTION_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/execute"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Executes a workflow registration (`POST
    /// /v1/workflows/registrations/{workflow_registration_id}/execute`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::execute`], with `workflow_registration_id` as the
    /// path field.
    pub async fn execute_registration(
        &self,
        workflow_registration_id: &str,
        req: &WorkflowExecutionRequest,
        opts: &RequestOptions,
    ) -> Result<ExecuteWorkflowResponse, Error> {
        let id = encode_segment(workflow_registration_id, "workflow_registration_id")?;
        let body = build_body(req, &req.extra, &EXECUTION_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/registrations/{id}/execute"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one workflow (`GET /v1/workflows/{workflow_identifier}`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::execute`] without the body validation.
    pub async fn get(
        &self,
        workflow_identifier: &str,
        opts: &RequestOptions,
    ) -> Result<WorkflowGetResponse, Error> {
        let id = encode_segment(workflow_identifier, "workflow_identifier")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one workflow (`PUT /v1/workflows/{workflow_identifier}`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::execute`], with the update typed keys.
    pub async fn update(
        &self,
        workflow_identifier: &str,
        req: &WorkflowUpdateRequest,
        opts: &RequestOptions,
    ) -> Result<WorkflowUpdateResponse, Error> {
        let id = encode_segment(workflow_identifier, "workflow_identifier")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{id}"));
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one workflow registration (`GET
    /// /v1/workflows/registrations/{workflow_registration_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::execute`] without the body validation.
    pub async fn get_registration(
        &self,
        workflow_registration_id: &str,
        query: &GetRegistration,
        opts: &RequestOptions,
    ) -> Result<WorkflowRegistrationGetResponse, Error> {
        let id = encode_segment(workflow_registration_id, "workflow_registration_id")?;
        let response = self
            .client
            .send(
                registration_query(RawRequest::get(format!("{PATH}/registrations/{id}")), query),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Archives workflows in bulk (`PUT /v1/workflows/archive`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Workflows::list`].
    pub async fn bulk_archive(
        &self,
        req: &WorkflowBulkArchiveRequest,
        opts: &RequestOptions,
    ) -> Result<WorkflowBulkArchiveResponse, Error> {
        let body = build_body(req, &req.extra, &BULK_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::put_json(format!("{PATH}/archive"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Unarchives workflows in bulk (`PUT /v1/workflows/unarchive`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::bulk_archive`].
    pub async fn bulk_unarchive(
        &self,
        req: &WorkflowBulkUnarchiveRequest,
        opts: &RequestOptions,
    ) -> Result<WorkflowBulkUnarchiveResponse, Error> {
        let body = build_body(req, &req.extra, &BULK_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::put_json(format!("{PATH}/unarchive"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Adds tags to one workflow (`POST
    /// /v1/workflows/{workflow_identifier}/tags`, `204 No Content` on
    /// success).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::execute`], with the tags typed keys.
    pub async fn add_tags(
        &self,
        workflow_identifier: &str,
        req: &WorkflowTagsAddRequest,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(workflow_identifier, "workflow_identifier")?;
        let body = build_body(req, &req.extra, &TAGS_TYPED_KEYS)?;
        self.client
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/tags"), body),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Archives one workflow (`PUT
    /// /v1/workflows/{workflow_identifier}/archive`, no body).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get`].
    pub async fn archive(
        &self,
        workflow_identifier: &str,
        opts: &RequestOptions,
    ) -> Result<WorkflowArchiveResponse, Error> {
        let id = encode_segment(workflow_identifier, "workflow_identifier")?;
        let response = self
            .client
            .send(RawRequest::put(format!("{PATH}/{id}/archive")), opts)
            .await?;
        decode(&response.body)
    }

    /// Unarchives one workflow (`PUT
    /// /v1/workflows/{workflow_identifier}/unarchive`, no body).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get`].
    pub async fn unarchive(
        &self,
        workflow_identifier: &str,
        opts: &RequestOptions,
    ) -> Result<WorkflowUnarchiveResponse, Error> {
        let id = encode_segment(workflow_identifier, "workflow_identifier")?;
        let response = self
            .client
            .send(RawRequest::put(format!("{PATH}/{id}/unarchive")), opts)
            .await?;
        decode(&response.body)
    }
}
