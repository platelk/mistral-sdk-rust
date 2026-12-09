//! Optimizations (`GET /v1/observability/optimizations`, `GET
//! /v1/observability/optimizations/{optimization_id}`, `GET
//! /v1/observability/optimizations/{optimization_id}/trials`), typed on
//! top of [`Client::send`](crate::Client::send). Decoding is lenient:
//! response fields are optional and unmodelled keys are kept in `extra`
//! and re-serialised unchanged. The `objective_spec`, `config`, `outcome`,
//! `metadata_` and `observations` payloads are passthrough JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the optimizations collection.
const PATH: &str = "/v1/observability/optimizations";

impl Client {
    /// Returns the optimizations accessor.
    #[must_use]
    pub fn optimizations(&self) -> Optimizations<'_> {
        Optimizations { client: self }
    }
}

/// The typed accessor of `/v1/observability/optimizations*`.
#[derive(Clone, Copy, Debug)]
pub struct Optimizations<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig {
            field: "optimization_id",
        });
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

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query(request: RawRequest, key: &str, value: &Nullable<String>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// The query of `GET /v1/observability/optimizations`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListOptimizations {
    /// Filter by project slug.
    pub project: Nullable<String>,
    /// Filter by evaluation id.
    pub evaluation: Nullable<String>,
    /// Filter by status.
    pub status: Nullable<String>,
    /// Filter by algorithm.
    pub algorithm: Nullable<String>,
    /// Filter by tags (repeated query param).
    pub tags: Nullable<Vec<String>>,
    /// Maximum number of optimizations to return.
    pub page_size: Option<u32>,
    /// The page number.
    pub page: Option<u32>,
}

/// The query of `GET /v1/observability/optimizations/{id}/trials`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListOptimizationTrials {
    /// Maximum number of trials to return.
    pub page_size: Option<u32>,
    /// The page number.
    pub page: Option<u32>,
}

/// A reference to an evaluation or project (`OptimizationReference`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizationReference {
    /// The referenced id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The referenced slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The referenced name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Every other field of the reference.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One optimization (`Optimization`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Optimization {
    /// The optimization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The creator's user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The project id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The optimization name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The algorithm used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<String>,
    /// The optimization status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The optimization source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The creator type (`"user"` or `"workspace"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_type: Option<String>,
    /// The evaluation id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub evaluation_id: Nullable<String>,
    /// The optimization description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The steering instruction.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub steer: Nullable<String>,
    /// The optimization tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The workflow execution id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_execution_id: Nullable<String>,
    /// The workflow run id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_run_id: Nullable<String>,
    /// The objective spec, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub objective_spec: Nullable<Value>,
    /// The optimization config, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub config: Nullable<Value>,
    /// The optimization outcome, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub outcome: Nullable<Value>,
    /// Every other field of the optimization.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One optimization with its references (`OptimizationDetail`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizationDetail {
    /// The optimization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The creator's user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The project id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The optimization name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The algorithm used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<String>,
    /// The optimization status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The optimization source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The creator type (`"user"` or `"workspace"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_type: Option<String>,
    /// The evaluation id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub evaluation_id: Nullable<String>,
    /// The optimization description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The steering instruction.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub steer: Nullable<String>,
    /// The optimization tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The workflow execution id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_execution_id: Nullable<String>,
    /// The workflow run id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_run_id: Nullable<String>,
    /// The objective spec, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub objective_spec: Nullable<Value>,
    /// The optimization config, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub config: Nullable<Value>,
    /// The optimization outcome, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub outcome: Nullable<Value>,
    /// The referenced evaluation.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub evaluation: Nullable<OptimizationReference>,
    /// The referenced project.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub project: Nullable<OptimizationReference>,
    /// Every other field of the detail.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One optimization trial (`OptimizationTrialWithObservations`);
/// `metadata_` and `observations` are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizationTrial {
    /// The trial id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The deletion time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deleted_at: Nullable<String>,
    /// The optimization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optimization_id: Option<String>,
    /// The algorithm trial key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub algorithm_trial_key: Option<String>,
    /// The trial status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The trial metadata, passthrough JSON (wire key `metadata_`).
    #[serde(rename = "metadata_", skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// The parent trial id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub parent_trial_id: Nullable<String>,
    /// The trial hypothesis.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub hypothesis: Nullable<String>,
    /// The trial resolution.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub resolution: Nullable<String>,
    /// The trial observations, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observations: Option<Vec<Value>>,
    /// Every other field of the trial.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of optimizations (`PaginatedResultOptimization`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizationPage {
    /// The number of results on this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The optimizations of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Optimization>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The cursor of the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/optimizations`
/// (`ListOptimizationsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListOptimizationsResponse {
    /// The page of optimizations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optimizations: Option<OptimizationPage>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of optimization trials
/// (`PaginatedResultOptimizationTrialWithObservations`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizationTrialPage {
    /// The number of results on this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The trials of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<OptimizationTrial>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The cursor of the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/optimizations/{id}/trials`
/// (`ListOptimizationTrialsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListOptimizationTrialsResponse {
    /// The page of trials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trials: Option<OptimizationTrialPage>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Optimizations<'_> {
    /// Lists optimizations (`GET /v1/observability/optimizations`) with
    /// the query params of `query`.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListOptimizations,
        opts: &RequestOptions,
    ) -> Result<ListOptimizationsResponse, Error> {
        let mut request = RawRequest::get(PATH);
        request = nullable_query(request, "project", &query.project);
        request = nullable_query(request, "evaluation", &query.evaluation);
        request = nullable_query(request, "status", &query.status);
        request = nullable_query(request, "algorithm", &query.algorithm);
        if let Nullable::Value(tags) = &query.tags {
            for tag in tags {
                request = request.query("tags", tag);
            }
        }
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one optimization (`GET
    /// /v1/observability/optimizations/{optimization_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `optimization_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Optimizations::list`], with a
    /// 2xx body that is not a JSON object of the detail shape mapped to
    /// [`Error::Decode`].
    pub async fn get(
        &self,
        optimization_id: &str,
        opts: &RequestOptions,
    ) -> Result<OptimizationDetail, Error> {
        let path = format!("{PATH}/{}", encode_segment(optimization_id)?);
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Lists the trials of one optimization (`GET
    /// /v1/observability/optimizations/{optimization_id}/trials`).
    ///
    /// # Errors
    ///
    /// As in [`Optimizations::get`], with a 2xx body that is not a JSON
    /// object of the trials list shape mapped to [`Error::Decode`].
    pub async fn list_trials(
        &self,
        optimization_id: &str,
        query: &ListOptimizationTrials,
        opts: &RequestOptions,
    ) -> Result<ListOptimizationTrialsResponse, Error> {
        let path = format!("{PATH}/{}/trials", encode_segment(optimization_id)?);
        let mut request = RawRequest::get(path);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
