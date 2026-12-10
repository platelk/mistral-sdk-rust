//! Datasets (`POST|GET /v1/observability/datasets`, `GET|DELETE|PATCH
//! /v1/observability/datasets/{dataset_id}`, `GET|POST
//! /v1/observability/datasets/{dataset_id}/records`, `POST
//! /v1/observability/datasets/{dataset_id}/records/bulk`, `POST
//! /v1/observability/datasets/{dataset_id}/imports/from-file`, `POST
//! .../imports/from-spans`, `POST .../imports/from-dataset`, `GET
//! .../exports/to-jsonl`, `GET /v1/observability/datasets/{dataset_id}/tasks`,
//! `GET .../tasks/{task_id}`, `GET|DELETE
//! /v1/observability/dataset-records/{dataset_record_id}`, `POST
//! /v1/observability/dataset-records/bulk-delete`, `PUT
//! /v1/observability/dataset-records/{dataset_record_id}/payload`, `PUT
//! .../properties`), typed on top of [`Client::send`](crate::Client::send).
//! Decoding is lenient: response fields are optional and unmodelled keys
//! are kept in `extra` and re-serialised unchanged. Payloads, properties,
//! metadata, span references and mapping contracts are passthrough JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawBody, RawRequest, RequestOptions};

/// The endpoint path of the datasets API.
const DATASETS_PATH: &str = "/v1/observability/datasets";

/// The endpoint path of the dataset records API.
const RECORDS_PATH: &str = "/v1/observability/dataset-records";

/// The wire names of the typed fields of [`CreateDatasetRequest`].
const CREATE_DATASET_TYPED_KEYS: [&str; 3] = ["name", "description", "metadata"];

/// The wire names of the typed fields of [`UpdateDatasetRequest`].
const UPDATE_DATASET_TYPED_KEYS: [&str; 3] = ["name", "description", "metadata"];

/// The wire names of the typed fields of [`CreateRecordRequest`].
const CREATE_RECORD_TYPED_KEYS: [&str; 3] = ["payload", "properties", "source"];

/// The wire names of the typed fields of [`CreateRecordsRequest`].
const CREATE_RECORDS_TYPED_KEYS: [&str; 1] = ["records"];

/// The wire names of the typed fields of [`ImportFromFileRequest`].
const IMPORT_FILE_TYPED_KEYS: [&str; 1] = ["file_id"];

/// The wire names of the typed fields of [`ImportFromSpansRequest`].
const IMPORT_SPANS_TYPED_KEYS: [&str; 2] = ["span_references", "mapping_contract"];

/// The wire names of the typed fields of [`ImportFromDatasetRequest`].
const IMPORT_DATASET_TYPED_KEYS: [&str; 1] = ["dataset_record_ids"];

/// The wire names of the typed fields of [`BulkDeleteRecordsRequest`].
const BULK_DELETE_TYPED_KEYS: [&str; 1] = ["dataset_record_ids"];

/// The wire names of the typed fields of [`UpdatePayloadRequest`].
const UPDATE_PAYLOAD_TYPED_KEYS: [&str; 1] = ["payload"];

/// The wire names of the typed fields of [`UpdatePropertiesRequest`].
const UPDATE_PROPERTIES_TYPED_KEYS: [&str; 1] = ["properties"];

impl Client {
    /// Returns the datasets accessor.
    #[must_use]
    pub fn datasets(&self) -> Datasets<'_> {
        Datasets { client: self }
    }
}

/// The typed accessor of `/v1/observability/datasets*` and
/// `/v1/observability/dataset-records*`.
#[derive(Clone, Copy, Debug)]
pub struct Datasets<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`; an empty (204) body decodes
/// as `T::default()`.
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

/// One page of a paginated list (`PaginatedResult<T>`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    /// The number of items on this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The items of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<T>,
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

/// One dataset (`Dataset`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    /// The dataset id.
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
    /// The dataset name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The dataset slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The dataset description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The owner id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The dataset metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// Every other field of the dataset.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A dataset as returned by fetch/update (`DatasetPreview`); same shape as
/// [`Dataset`].
pub type DatasetPreview = Dataset;

/// The body of `POST /v1/observability/datasets` (`CreateDatasetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateDatasetRequest {
    /// The dataset name.
    pub name: String,
    /// The dataset description.
    pub description: String,
    /// The dataset metadata, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PATCH /v1/observability/datasets/{dataset_id}`
/// (`UpdateDatasetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateDatasetRequest {
    /// The new dataset name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The new dataset description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The new dataset metadata, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/observability/datasets`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListDatasetsQuery {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The name/slug search query.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub q: Nullable<String>,
}

/// The response of `GET /v1/observability/datasets`
/// (`ListDatasetsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListDatasetsResponse {
    /// The page of datasets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datasets: Option<Page<DatasetPreview>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/observability/datasets/{dataset_id}/records`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListRecordsQuery {
    /// The split to filter on.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub split: Nullable<String>,
    /// The properties path that holds the split.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split_path: Option<String>,
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// One dataset record (`DatasetRecord`); payload and properties are
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DatasetRecord {
    /// The record id.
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
    /// The dataset id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataset_id: Option<String>,
    /// The record payload, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub payload: Nullable<Value>,
    /// The record properties, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub properties: Nullable<Value>,
    /// The record source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Every other field of the record.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/datasets/{dataset_id}/records`
/// (`ListDatasetRecordsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListRecordsResponse {
    /// The page of records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records: Option<Page<DatasetRecord>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/observability/datasets/{dataset_id}/records`
/// (`CreateDatasetRecordRequest`); payload and properties are passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateRecordRequest {
    /// The record payload, passthrough JSON.
    pub payload: Map<String, Value>,
    /// The record properties, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<Map<String, Value>>,
    /// The record source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/datasets/{dataset_id}/records/bulk`
/// (`CreateDatasetRecordsRequest`); the records are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateRecordsRequest {
    /// The records to create, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST
/// /v1/observability/datasets/{dataset_id}/records/bulk`
/// (`CreateDatasetRecordsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateRecordsResponse {
    /// The created records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<DatasetRecord>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/datasets/{dataset_id}/imports/from-file`
/// (`ImportDatasetFromFileRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportFromFileRequest {
    /// The id of the uploaded file to import.
    pub file_id: String,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/datasets/{dataset_id}/imports/from-spans`
/// (`ImportDatasetFromSpansRequest`); span references and the mapping
/// contract are passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportFromSpansRequest {
    /// The span references to import, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub span_references: Vec<Value>,
    /// The mapping contract, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub mapping_contract: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST
/// /v1/observability/datasets/{dataset_id}/imports/from-dataset`
/// (`ImportDatasetFromDatasetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportFromDatasetRequest {
    /// The dataset record ids to import.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dataset_record_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One import/export task (`DatasetImportTask`); the deep fields are kept
/// in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportTask {
    /// The task id.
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
    /// The creator id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The dataset id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataset_id: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The task status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Every other field of the task.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/datasets/{dataset_id}/tasks`
/// (`ListDatasetImportTasksResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListTasksResponse {
    /// The page of tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Page<ImportTask>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/observability/datasets/{dataset_id}/tasks`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListTasksQuery {
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The 1-based page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// The response of `GET
/// /v1/observability/datasets/{dataset_id}/exports/to-jsonl`
/// (`ExportDatasetResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExportResponse {
    /// The URL of the exported JSONL file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_url: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/observability/dataset-records/bulk-delete`
/// (`DeleteDatasetRecordsRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BulkDeleteRecordsRequest {
    /// The record ids to delete.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dataset_record_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PUT
/// /v1/observability/dataset-records/{dataset_record_id}/payload`
/// (`UpdateDatasetRecordPayloadRequest`); the payload is passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdatePayloadRequest {
    /// The new payload, passthrough JSON.
    pub payload: Map<String, Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PUT
/// /v1/observability/dataset-records/{dataset_record_id}/properties`
/// (`UpdateDatasetRecordPropertiesRequest`); the properties are
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdatePropertiesRequest {
    /// The new properties, passthrough JSON.
    pub properties: Map<String, Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Appends the optional query pairs of a paginated list.
fn add_page_query(request: RawRequest, page_size: Option<u32>, page: Option<u32>) -> RawRequest {
    let mut request = request;
    if let Some(page_size) = page_size {
        request = request.query("page_size", page_size.to_string());
    }
    if let Some(page) = page {
        request = request.query("page", page.to_string());
    }
    request
}

impl Datasets<'_> {
    /// Creates a dataset (`POST /v1/observability/datasets`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the dataset shape mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateDatasetRequest,
        opts: &RequestOptions,
    ) -> Result<Dataset, Error> {
        let body = build_body(req, &req.extra, &CREATE_DATASET_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(DATASETS_PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists datasets (`GET /v1/observability/datasets`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list response shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListDatasetsQuery,
        opts: &RequestOptions,
    ) -> Result<ListDatasetsResponse, Error> {
        let mut request = RawRequest::get(DATASETS_PATH);
        if let Nullable::Value(q) = &query.q {
            request = request.query("q", q.clone());
        }
        if query.q == Nullable::Null {
            request = request.query("q", String::new());
        }
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Fetches one dataset (`GET
    /// /v1/observability/datasets/{dataset_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Datasets::list`].
    pub async fn fetch(
        &self,
        dataset_id: &str,
        opts: &RequestOptions,
    ) -> Result<DatasetPreview, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{DATASETS_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one dataset (`DELETE
    /// /v1/observability/datasets/{dataset_id}`); the API answers `204`
    /// with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Datasets::list`].
    pub async fn delete(&self, dataset_id: &str, opts: &RequestOptions) -> Result<Value, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{DATASETS_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one dataset (`PATCH
    /// /v1/observability/datasets/{dataset_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn update(
        &self,
        dataset_id: &str,
        req: &UpdateDatasetRequest,
        opts: &RequestOptions,
    ) -> Result<DatasetPreview, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let body = build_body(req, &req.extra, &UPDATE_DATASET_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::patch_json(format!("{DATASETS_PATH}/{id}"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists the records of one dataset (`GET
    /// /v1/observability/datasets/{dataset_id}/records`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Datasets::list`].
    pub async fn list_records(
        &self,
        dataset_id: &str,
        query: &ListRecordsQuery,
        opts: &RequestOptions,
    ) -> Result<ListRecordsResponse, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let mut request = RawRequest::get(format!("{DATASETS_PATH}/{id}/records"));
        if let Nullable::Value(split) = &query.split {
            request = request.query("split", split.clone());
        }
        if query.split == Nullable::Null {
            request = request.query("split", String::new());
        }
        if let Some(split_path) = &query.split_path {
            request = request.query("split_path", split_path.clone());
        }
        request = add_page_query(request, query.page_size, query.page);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one record (`POST
    /// /v1/observability/datasets/{dataset_id}/records`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn create_record(
        &self,
        dataset_id: &str,
        req: &CreateRecordRequest,
        opts: &RequestOptions,
    ) -> Result<DatasetRecord, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let body = build_body(req, &req.extra, &CREATE_RECORD_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{DATASETS_PATH}/{id}/records"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Creates records in bulk (`POST
    /// /v1/observability/datasets/{dataset_id}/records/bulk`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn create_records(
        &self,
        dataset_id: &str,
        req: &CreateRecordsRequest,
        opts: &RequestOptions,
    ) -> Result<CreateRecordsResponse, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let body = build_body(req, &req.extra, &CREATE_RECORDS_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{DATASETS_PATH}/{id}/records/bulk"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Imports a dataset from an uploaded file (`POST
    /// /v1/observability/datasets/{dataset_id}/imports/from-file`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn import_from_file(
        &self,
        dataset_id: &str,
        req: &ImportFromFileRequest,
        opts: &RequestOptions,
    ) -> Result<ImportTask, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let body = build_body(req, &req.extra, &IMPORT_FILE_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{DATASETS_PATH}/{id}/imports/from-file"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Imports a dataset from spans (`POST
    /// /v1/observability/datasets/{dataset_id}/imports/from-spans`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn import_from_spans(
        &self,
        dataset_id: &str,
        req: &ImportFromSpansRequest,
        opts: &RequestOptions,
    ) -> Result<ImportTask, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let body = build_body(req, &req.extra, &IMPORT_SPANS_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{DATASETS_PATH}/{id}/imports/from-spans"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Imports a dataset from the records of another dataset (`POST
    /// /v1/observability/datasets/{dataset_id}/imports/from-dataset`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..` or an
    /// `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn import_from_dataset(
        &self,
        dataset_id: &str,
        req: &ImportFromDatasetRequest,
        opts: &RequestOptions,
    ) -> Result<ImportTask, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let body = build_body(req, &req.extra, &IMPORT_DATASET_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{DATASETS_PATH}/{id}/imports/from-dataset"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Exports a dataset to JSONL (`GET
    /// /v1/observability/datasets/{dataset_id}/exports/to-jsonl`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Datasets::list`].
    pub async fn export_to_jsonl(
        &self,
        dataset_id: &str,
        opts: &RequestOptions,
    ) -> Result<ExportResponse, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{DATASETS_PATH}/{id}/exports/to-jsonl")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Fetches one import task (`GET
    /// /v1/observability/datasets/{dataset_id}/tasks/{task_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` or `task_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Datasets::list`].
    pub async fn fetch_task(
        &self,
        dataset_id: &str,
        task_id: &str,
        opts: &RequestOptions,
    ) -> Result<ImportTask, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let task = encode_segment(task_id, "task_id")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{DATASETS_PATH}/{id}/tasks/{task}")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Lists the import tasks of one dataset (`GET
    /// /v1/observability/datasets/{dataset_id}/tasks`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Datasets::list`].
    pub async fn list_tasks(
        &self,
        dataset_id: &str,
        query: &ListTasksQuery,
        opts: &RequestOptions,
    ) -> Result<ListTasksResponse, Error> {
        let id = encode_segment(dataset_id, "dataset_id")?;
        let request = add_page_query(
            RawRequest::get(format!("{DATASETS_PATH}/{id}/tasks")),
            query.page_size,
            query.page,
        );
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Fetches one dataset record (`GET
    /// /v1/observability/dataset-records/{dataset_record_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_record_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Datasets::list`].
    pub async fn fetch_record(
        &self,
        dataset_record_id: &str,
        opts: &RequestOptions,
    ) -> Result<DatasetRecord, Error> {
        let id = encode_segment(dataset_record_id, "dataset_record_id")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{RECORDS_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one dataset record (`DELETE
    /// /v1/observability/dataset-records/{dataset_record_id}`); the API
    /// answers `204` with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_record_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Datasets::list`].
    pub async fn delete_record(
        &self,
        dataset_record_id: &str,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let id = encode_segment(dataset_record_id, "dataset_record_id")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{RECORDS_PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes dataset records in bulk (`POST
    /// /v1/observability/dataset-records/bulk-delete`); the API answers
    /// `204` with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Datasets::list`].
    pub async fn bulk_delete_records(
        &self,
        req: &BulkDeleteRecordsRequest,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let body = build_body(req, &req.extra, &BULK_DELETE_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{RECORDS_PATH}/bulk-delete"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Replaces the payload of one record (`PUT
    /// /v1/observability/dataset-records/{dataset_record_id}/payload`); the
    /// API answers `204` with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_record_id` is empty/`.`/`..`
    /// or an `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn update_payload(
        &self,
        dataset_record_id: &str,
        req: &UpdatePayloadRequest,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let id = encode_segment(dataset_record_id, "dataset_record_id")?;
        let body = build_body(req, &req.extra, &UPDATE_PAYLOAD_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{RECORDS_PATH}/{id}/payload"));
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Replaces the properties of one record (`PUT
    /// /v1/observability/dataset-records/{dataset_record_id}/properties`);
    /// the API answers `204` with an empty body, decoded as `Value::Null`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `dataset_record_id` is empty/`.`/`..`
    /// or an `extra` key of `req` names a typed field, before any request;
    /// otherwise as in [`Datasets::list`].
    pub async fn update_properties(
        &self,
        dataset_record_id: &str,
        req: &UpdatePropertiesRequest,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let id = encode_segment(dataset_record_id, "dataset_record_id")?;
        let body = build_body(req, &req.extra, &UPDATE_PROPERTIES_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{RECORDS_PATH}/{id}/properties"));
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
