//! RAG ingestion pipeline configurations (`GET/PUT
//! /v1/rag/ingestion_pipeline_configurations`, `PUT
//! /v1/rag/ingestion_pipeline_configurations/{id}/run_info`), typed on top
//! of [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The `pipeline_composition` map is passthrough
//! JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v1/rag/ingestion_pipeline_configurations` path prefix.
const PATH: &str = "/v1/rag/ingestion_pipeline_configurations";

/// The wire names of the typed fields of [`RegisterPipelineRequest`].
const REGISTER_TYPED_KEYS: [&str; 2] = ["name", "pipeline_composition"];

/// The wire names of the typed fields of [`UpdateRunInfoRequest`].
const RUN_INFO_TYPED_KEYS: [&str; 2] = ["execution_time", "chunks_count"];

impl Client {
    /// Returns the ingestion-pipelines accessor.
    #[must_use]
    pub fn ingestion_pipelines(&self) -> IngestionPipelines<'_> {
        IngestionPipelines { client: self }
    }
}

/// The typed accessor of `/v1/rag/ingestion_pipeline_configurations*`.
#[derive(Clone, Copy, Debug)]
pub struct IngestionPipelines<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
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

/// The body of `PUT /v1/rag/ingestion_pipeline_configurations`
/// (`CreateIngestionPipelineConfigurationRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RegisterPipelineRequest {
    /// The configuration name.
    pub name: String,
    /// The pipeline composition (stage name to pipeline id).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub pipeline_composition: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl RegisterPipelineRequest {
    /// Builds a register request with `name`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            pipeline_composition: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PUT .../{id}/run_info` (`UpdateRunInfo`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpdateRunInfoRequest {
    /// The execution time (ISO 8601).
    pub execution_time: String,
    /// The number of chunks of the run.
    pub chunks_count: i64,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl UpdateRunInfoRequest {
    /// Builds a run-info update with `execution_time` and `chunks_count`.
    #[must_use]
    pub fn new(execution_time: impl Into<String>, chunks_count: i64) -> Self {
        Self {
            execution_time: execution_time.into(),
            chunks_count,
            extra: Map::new(),
        }
    }
}

/// One ingestion pipeline configuration
/// (`IngestionPipelineConfiguration`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PipelineConfiguration {
    /// The configuration id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The author id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_id: Option<String>,
    /// The configuration name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub created_at: Nullable<String>,
    /// The modification time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub modified_at: Nullable<String>,
    /// The last run time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub last_run_time: Nullable<String>,
    /// The chunks count of the last run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_run_chunks_count: Option<i64>,
    /// The total chunks count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_chunks_count: Option<i64>,
    /// The pipeline composition, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub pipeline_composition: Nullable<Value>,
    /// Every other field of the configuration.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl IngestionPipelines<'_> {
    /// Lists the ingestion pipeline configurations of the current
    /// workspace (`GET /v1/rag/ingestion_pipeline_configurations`); the
    /// API answers a bare JSON array.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON array of configurations mapped to
    /// [`Error::Decode`].
    pub async fn list(&self, opts: &RequestOptions) -> Result<Vec<PipelineConfiguration>, Error> {
        let response = self.client.send(RawRequest::get(PATH), opts).await?;
        decode(&response.body)
    }

    /// Registers one ingestion pipeline configuration (`PUT
    /// /v1/rag/ingestion_pipeline_configurations`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in
    /// [`IngestionPipelines::list`], with an object body.
    pub async fn register(
        &self,
        req: &RegisterPipelineRequest,
        opts: &RequestOptions,
    ) -> Result<PipelineConfiguration, Error> {
        let body = build_body(req, &req.extra, &REGISTER_TYPED_KEYS)?;
        let mut request = RawRequest::put(PATH);
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Updates the run info of one configuration (`PUT
    /// /v1/rag/ingestion_pipeline_configurations/{id}/run_info`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `id` is empty/`.`/`..` or an `extra`
    /// key of `req` names a typed field, before any request; otherwise as
    /// in [`IngestionPipelines::list`], with an object body.
    pub async fn update_run_info(
        &self,
        id: &str,
        req: &UpdateRunInfoRequest,
        opts: &RequestOptions,
    ) -> Result<PipelineConfiguration, Error> {
        let id = encode_segment(id, "id")?;
        let body = build_body(req, &req.extra, &RUN_INFO_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{id}/run_info"));
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
