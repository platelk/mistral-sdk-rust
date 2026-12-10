//! The workflows deployments endpoints, mirroring
//! `mistralai/client/deployments.py`: `GET/POST /v1/workflows/deployments`,
//! `GET/PATCH/DELETE /v1/workflows/deployments/{name}`, `POST
//! .../{name}/stop|start|restart|unharden`, `GET .../workers`, `GET
//! .../{name}/archive`, `POST .../archives`, `GET .../logs` and the SSE
//! `GET .../logs/stream`. The methods hang off
//! [`Workflows`](crate::control_plane::Workflows) and go through
//! [`mistral_api::Client::send`] / [`mistral_api::Client::stream`].

pub mod types;

use mistral_api::{Error, Nullable, RawRequest, RequestOptions, StreamOptions};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::control_plane::Workflows;
use crate::executions::FrameStream;

pub use types::{
    CreateDeploymentArchiveRequest, CreateDeploymentRequest, DeploymentArchiveResponse,
    DeploymentArchiveUploadResponse, DeploymentDetailResponse, DeploymentListResponse,
    DeploymentLogSearchResponse, DeploymentLogStreamData, DeploymentLogStreamFrame,
    DeploymentLogType, DeploymentOrderBy, DeploymentResponse, DeploymentWorkerListResponse,
    DeploymentWorkerResponse, GetDeployment, GetDeploymentLogs, ListDeploymentWorkers,
    ListDeployments, LocationType, ManagedDeploymentResponse, StreamDeploymentLogs,
    UnhardenDeployment, UpdateDeploymentRequest, WorkerStatus,
};

/// The `/v1/workflows/deployments` path prefix.
const PATH: &str = "/v1/workflows/deployments";

const CREATE_TYPED_KEYS: [&str; 4] = ["name", "spec", "resources", "hardened"];
const UPDATE_TYPED_KEYS: [&str; 2] = ["spec", "resources"];
const ARCHIVE_TYPED_KEYS: [&str; 1] = ["size"];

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

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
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

/// Appends the `Nullable` bool query pair when it carries a value.
fn nullable_bool_query(request: RawRequest, key: &str, value: &Nullable<bool>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// Builds the query of `GET /v1/workflows/deployments` (form style,
/// explode: repeated keys for list params).
fn list_query(mut request: RawRequest, query: &ListDeployments) -> RawRequest {
    if let Some(active_only) = query.active_only {
        request = request.query("active_only", active_only.to_string());
    }
    request = nullable_bool_query(request, "is_hardened", &query.is_hardened);
    request = nullable_query(request, "workflow_name", &query.workflow_name);
    request = nullable_query(request, "created_by", &query.created_by);
    request = nullable_query(request, "owner", &query.owner);
    if let Nullable::Value(types) = &query.location_types {
        for location_type in types {
            request = request.query("location_types", location_type.as_str());
        }
    }
    request = nullable_query(request, "search", &query.search);
    request = nullable_enum_query(
        request,
        "order_by",
        &query.order_by,
        DeploymentOrderBy::as_str,
    );
    if let Some(order) = &query.order {
        request = request.query("order", order.as_str());
    }
    if let Some(limit) = query.limit {
        request = request.query("limit", limit.to_string());
    }
    request = nullable_query(request, "cursor", &query.cursor);
    request = nullable_query(request, "workspace_id", &query.workspace_id);
    request = nullable_query(request, "repository_url", &query.repository_url);
    request = nullable_query(request, "dockerfile_path", &query.dockerfile_path);
    request
}

/// Builds the query of `GET .../logs`.
fn logs_query(mut request: RawRequest, query: &GetDeploymentLogs) -> RawRequest {
    if let Some(log_type) = &query.log_type {
        request = request.query("log_type", log_type.as_str());
    }
    request = nullable_query(request, "worker_name", &query.worker_name);
    request = nullable_query(request, "workflow_name", &query.workflow_name);
    request = nullable_query(request, "after", &query.after);
    request = nullable_query(request, "before", &query.before);
    if let Some(order) = &query.order {
        request = request.query("order", order.as_str());
    }
    request = nullable_query(request, "cursor", &query.cursor);
    if let Some(limit) = query.limit {
        request = request.query("limit", limit.to_string());
    }
    request
}

/// Builds the query of `GET .../logs/stream`.
fn logs_stream_query(mut request: RawRequest, query: &StreamDeploymentLogs) -> RawRequest {
    request = nullable_query(request, "worker_name", &query.worker_name);
    request = nullable_query(request, "workflow_name", &query.workflow_name);
    request = nullable_query(request, "after", &query.after);
    request = nullable_query(request, "last_event_id", &query.last_event_id);
    request
}

impl Workflows {
    /// Unhardens one deployment (`POST
    /// /v1/workflows/deployments/{deployment_id}/unharden`, 204).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `deployment_id` is empty/`.`/`..`,
    /// before any request; otherwise any [`Error`] of
    /// [`mistral_api::Client::send`].
    pub async fn unharden_deployment(
        &self,
        deployment_id: &str,
        query: &UnhardenDeployment,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(deployment_id, "deployment_id")?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/unharden"), Value::Null);
        request = nullable_query(request, "workspace_id", &query.workspace_id);
        self.client().send(request, opts).await?;
        Ok(())
    }

    /// Lists deployments (`GET /v1/workflows/deployments`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with a 2xx body
    /// that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list_deployments(
        &self,
        query: &ListDeployments,
        opts: &RequestOptions,
    ) -> Result<DeploymentListResponse, Error> {
        let response = self
            .client()
            .send(list_query(RawRequest::get(PATH), query), opts)
            .await?;
        decode(&response.body)
    }

    /// Creates one deployment (`POST /v1/workflows/deployments`, 202).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::list_deployments`], with the create typed keys.
    pub async fn create_deployment(
        &self,
        req: &CreateDeploymentRequest,
        opts: &RequestOptions,
    ) -> Result<ManagedDeploymentResponse, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one deployment (`PATCH /v1/workflows/deployments/{name}`,
    /// 202).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `name` is empty/`.`/`..`, before any
    /// request; otherwise as in [`Workflows::list_deployments`], with the
    /// update typed keys.
    pub async fn update_deployment(
        &self,
        name: &str,
        req: &UpdateDeploymentRequest,
        opts: &RequestOptions,
    ) -> Result<ManagedDeploymentResponse, Error> {
        let id = encode_segment(name, "name")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one deployment (`DELETE /v1/workflows/deployments/{name}`,
    /// 202).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`], without a body.
    pub async fn delete_deployment(
        &self,
        name: &str,
        opts: &RequestOptions,
    ) -> Result<ManagedDeploymentResponse, Error> {
        let id = encode_segment(name, "name")?;
        let response = self
            .client()
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one deployment (`GET /v1/workflows/deployments/{name}`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`].
    pub async fn get_deployment(
        &self,
        name: &str,
        query: &GetDeployment,
        opts: &RequestOptions,
    ) -> Result<DeploymentDetailResponse, Error> {
        let id = encode_segment(name, "name")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}"));
        request = nullable_query(request, "workflow_name", &query.workflow_name);
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Stops one deployment (`POST /v1/workflows/deployments/{name}/stop`,
    /// 202).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`], without a body.
    pub async fn stop_deployment(
        &self,
        name: &str,
        opts: &RequestOptions,
    ) -> Result<ManagedDeploymentResponse, Error> {
        let id = encode_segment(name, "name")?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/stop"), Value::Null),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Starts one deployment (`POST /v1/workflows/deployments/{name}/start`,
    /// 202).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::stop_deployment`].
    pub async fn start_deployment(
        &self,
        name: &str,
        opts: &RequestOptions,
    ) -> Result<ManagedDeploymentResponse, Error> {
        let id = encode_segment(name, "name")?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/start"), Value::Null),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Restarts one deployment (`POST
    /// /v1/workflows/deployments/{name}/restart`, 202).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::stop_deployment`].
    pub async fn restart_deployment(
        &self,
        name: &str,
        opts: &RequestOptions,
    ) -> Result<ManagedDeploymentResponse, Error> {
        let id = encode_segment(name, "name")?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/restart"), Value::Null),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists the workers of one deployment (`GET
    /// /v1/workflows/deployments/{name}/workers`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`].
    pub async fn list_deployment_workers(
        &self,
        name: &str,
        query: &ListDeploymentWorkers,
        opts: &RequestOptions,
    ) -> Result<DeploymentWorkerListResponse, Error> {
        let id = encode_segment(name, "name")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/workers"));
        request = nullable_enum_query(
            request,
            "worker_status",
            &query.worker_status,
            WorkerStatus::as_str,
        );
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        request = nullable_query(request, "cursor", &query.cursor);
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets the archive of one deployment (`GET
    /// /v1/workflows/deployments/{name}/archive`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`].
    pub async fn get_deployment_archive(
        &self,
        name: &str,
        opts: &RequestOptions,
    ) -> Result<DeploymentArchiveResponse, Error> {
        let id = encode_segment(name, "name")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}/archive")), opts)
            .await?;
        decode(&response.body)
    }

    /// Creates an archive upload (`POST
    /// /v1/workflows/deployments/archives`, 201). The deployment name is
    /// not part of the path: the collection-level endpoint takes the
    /// tarball size in the body, matching `client-python`
    /// `create_deployment_archive`.
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`], with the archive typed
    /// keys.
    pub async fn create_deployment_archive(
        &self,
        req: &CreateDeploymentArchiveRequest,
        opts: &RequestOptions,
    ) -> Result<DeploymentArchiveUploadResponse, Error> {
        let body = build_body(req, &req.extra, &ARCHIVE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(
                RawRequest::post_json(format!("{PATH}/archives"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets the logs of one deployment (`GET
    /// /v1/workflows/deployments/{name}/logs`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::update_deployment`].
    pub async fn get_deployment_logs(
        &self,
        name: &str,
        query: &GetDeploymentLogs,
        opts: &RequestOptions,
    ) -> Result<DeploymentLogSearchResponse, Error> {
        let id = encode_segment(name, "name")?;
        let response = self
            .client()
            .send(
                logs_query(RawRequest::get(format!("{PATH}/{id}/logs")), query),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Streams the logs of one deployment as SSE (`GET
    /// /v1/workflows/deployments/{name}/logs/stream`, `Accept:
    /// text/event-stream`) and returns the [`DeploymentLogStream`] of
    /// [`DeploymentLogStreamFrame`]s. This resolves when the status line
    /// arrives. The stream ends at the `data: [DONE]` sentinel or when
    /// the response ends.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::stream`] before the status
    /// line.
    pub async fn stream_deployment_logs(
        &self,
        name: &str,
        query: &StreamDeploymentLogs,
        opts: &StreamOptions,
    ) -> Result<DeploymentLogStream, Error> {
        let id = encode_segment(name, "name")?;
        let request = logs_stream_query(RawRequest::get(format!("{PATH}/{id}/logs/stream")), query)
            .header("accept", "text/event-stream");
        let raw = self.client().stream(request, opts).await?;
        Ok(FrameStream::new(raw))
    }
}

/// The SSE stream of deployment log frames returned by
/// [`Workflows::stream_deployment_logs`].
pub type DeploymentLogStream = FrameStream<DeploymentLogStreamFrame>;
