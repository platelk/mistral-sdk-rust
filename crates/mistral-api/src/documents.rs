//! Library documents (`GET/POST /v1/libraries/{library_id}/documents`,
//! `GET/PATCH/PUT/DELETE
//! /v1/libraries/{library_id}/documents/{document_id}`, `GET .../text_content`,
//! `GET .../status`, `GET .../signed-url`, `GET
//! .../extracted-text-signed-url`, `POST .../reprocess`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The `attributes` maps and the deprecated
//! `pagination` metadata are passthrough JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{
    Client, Error, Idempotency, MultipartSpec, Nullable, RawBody, RawRequest, RequestOptions,
};

/// The `/v1/libraries` path prefix.
const PATH: &str = "/v1/libraries";

/// The wire names of the typed fields of [`UpdateDocumentRequest`].
const UPDATE_TYPED_KEYS: [&str; 3] = ["name", "attributes", "expires_at"];

/// The file part's `content-type`, always sent.
const FILE_MIME: &str = "application/octet-stream";

impl Client {
    /// Returns the documents accessor.
    #[must_use]
    pub fn documents(&self) -> Documents<'_> {
        Documents { client: self }
    }
}

/// The typed accessor of `/v1/libraries/{library_id}/documents*`.
#[derive(Clone, Copy, Debug)]
pub struct Documents<'a> {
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

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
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

/// The processing status of a document (`ProcessStatus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessStatus {
    /// `"self_managed"`.
    SelfManaged,
    /// `"missing_content"`.
    MissingContent,
    /// `"noop"`.
    Noop,
    /// `"done"`.
    Done,
    /// `"todo"`.
    Todo,
    /// `"in_progress"`.
    InProgress,
    /// `"error"`.
    Error,
    /// `"waiting_for_capacity"`.
    WaitingForCapacity,
    /// Any other value, kept as is.
    Unknown(String),
}

impl ProcessStatus {
    /// The wire string of this status.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::SelfManaged => "self_managed",
            Self::MissingContent => "missing_content",
            Self::Noop => "noop",
            Self::Done => "done",
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Error => "error",
            Self::WaitingForCapacity => "waiting_for_capacity",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ProcessStatus {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ProcessStatus {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "self_managed" => Self::SelfManaged,
            "missing_content" => Self::MissingContent,
            "noop" => Self::Noop,
            "done" => Self::Done,
            "todo" => Self::Todo,
            "in_progress" => Self::InProgress,
            "error" => Self::Error,
            "waiting_for_capacity" => Self::WaitingForCapacity,
            _ => Self::Unknown(value),
        })
    }
}

/// Why a document's processing failed, when the cause is outside the
/// document itself (`DocumentProcessErrorCode`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentProcessErrorCode {
    /// `"billing_refused"`: the organization's billing refused the model
    /// calls processing needs (failed payment, pending API tier or
    /// exhausted budget).
    BillingRefused,
    /// Any other value, kept as is.
    Unknown(String),
}

impl DocumentProcessErrorCode {
    /// The wire string of this code.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::BillingRefused => "billing_refused",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for DocumentProcessErrorCode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DocumentProcessErrorCode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "billing_refused" => Self::BillingRefused,
            _ => Self::Unknown(value),
        })
    }
}

/// The query of `GET /v1/libraries/{library_id}/documents`
/// (`LibrariesDocumentsListV1Request`).
#[derive(Clone, Debug, Default)]
pub struct ListDocuments {
    /// Case-insensitive search on the document name.
    pub search: Nullable<String>,
    /// Maximum number of documents to return.
    pub page_size: Option<u32>,
    /// The offset page.
    pub page: Option<u32>,
    /// A filter on the document attributes.
    pub filters_attributes: Nullable<String>,
    /// The field to sort by.
    pub sort_by: Option<String>,
    /// The sort order.
    pub sort_order: Option<String>,
}

/// The query of `GET
/// /v1/libraries/{library_id}/documents/{document_id}/text_content`
/// (`LibrariesDocumentsGetTextContentV1Request`): the page window of the
/// extracted text, additive since wave 10 (plan seq 94889).
#[derive(Clone, Debug, Default)]
pub struct GetTextContentQuery {
    /// The first page of the extracted text to return.
    pub page_start: Nullable<i64>,
    /// The last page of the extracted text to return.
    pub page_end: Nullable<i64>,
}

/// The multipart body of `POST /v1/libraries/{library_id}/documents`
/// (`DocumentUpload`): the file part only.
#[derive(Clone, Debug)]
pub struct DocumentUpload {
    /// The filename sent in the file part's content disposition.
    pub file_name: String,
    /// The file bytes.
    pub bytes: bytes::Bytes,
    /// The file part's `content-type`; an invalid MIME type is
    /// `InvalidConfig { field: "mime" }` at call time, before any I/O.
    pub mime: Option<String>,
}

/// The body of `PATCH/PUT
/// /v1/libraries/{library_id}/documents/{document_id}`
/// (`UpdateDocumentRequest`); `attributes` is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateDocumentRequest {
    /// The new document name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The document attributes, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub attributes: Nullable<Map<String, Value>>,
    /// The automatic deletion date (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expires_at: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One document (`Document`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// The document id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The library id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    /// The content hash.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub hash: Nullable<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub mime_type: Nullable<String>,
    /// The file extension.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub extension: Nullable<String>,
    /// The size in bytes.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub size: Nullable<i64>,
    /// The document name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The process status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_status: Option<ProcessStatus>,
    /// The id of the uploader.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub uploaded_by_id: Nullable<String>,
    /// The type of the uploader.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uploaded_by_type: Option<String>,
    /// The processing status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_status: Option<String>,
    /// The total number of processed tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_processing_total: Option<i64>,
    /// The summary.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub summary: Nullable<String>,
    /// The last processing time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub last_processed_at: Nullable<String>,
    /// The number of pages.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub number_of_pages: Nullable<i64>,
    /// Why processing failed, when the cause is outside the document. Set
    /// only when `process_status` is `error`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub process_error_code: Nullable<DocumentProcessErrorCode>,
    /// The tokens of the main content.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tokens_processing_main_content: Nullable<i64>,
    /// The tokens of the summary.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tokens_processing_summary: Nullable<i64>,
    /// The document URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub url: Nullable<String>,
    /// The document attributes, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub attributes: Nullable<Map<String, Value>>,
    /// The automatic deletion date (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expires_at: Nullable<String>,
    /// Every other field of the document.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/libraries/{library_id}/documents`
/// (`ListDocumentsResponse`); the pagination metadata is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListDocumentsResponse {
    /// The pagination metadata, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pagination: Option<Value>,
    /// The documents of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Document>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../documents/{document_id}/text_content`
/// (`DocumentTextContent`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentTextContent {
    /// The extracted text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../documents/{document_id}/status`
/// (`ProcessingStatus`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentStatus {
    /// The document id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    /// The process status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_status: Option<ProcessStatus>,
    /// The processing status (deprecated upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_status: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../documents/{document_id}/signed-url` and `GET
/// .../extracted-text-signed-url` (`GetSignedURLResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GetSignedUrlResponse {
    /// The signed URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Documents<'_> {
    /// Lists the documents of one library (`GET
    /// /v1/libraries/{library_id}/documents`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `library_id` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the list shape mapped to [`Error::Decode`].
    pub async fn list(
        &self,
        library_id: &str,
        query: &ListDocuments,
        opts: &RequestOptions,
    ) -> Result<ListDocumentsResponse, Error> {
        let lib = encode_segment(library_id, "library_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{lib}/documents"));
        request = nullable_query(request, "search", &query.search);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        request = nullable_query(request, "filters_attributes", &query.filters_attributes);
        if let Some(sort_by) = &query.sort_by {
            request = request.query("sort_by", sort_by);
        }
        if let Some(sort_order) = &query.sort_order {
            request = request.query("sort_order", sort_order);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Uploads one document (`POST /v1/libraries/{library_id}/documents`,
    /// multipart with the `file` part).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `library_id` is empty/`.`/`..` or the
    /// MIME type is invalid, before any request; otherwise as in
    /// [`Documents::list`].
    pub async fn upload(
        &self,
        library_id: &str,
        file: &DocumentUpload,
        opts: &RequestOptions,
    ) -> Result<Document, Error> {
        let lib = encode_segment(library_id, "library_id")?;
        let mime = match &file.mime {
            Some(mime) => {
                if mime.is_empty()
                    || !mime
                        .bytes()
                        .all(|b| b.is_ascii_graphic() || b == b' ' || b == b'\t')
                {
                    return Err(Error::InvalidConfig { field: "mime" });
                }
                Some(mime.clone())
            }
            None => Some(FILE_MIME.to_owned()),
        };
        let spec = MultipartSpec {
            fields: Vec::new(),
            file_field: "file".to_owned(),
            file_name: file.file_name.clone(),
            bytes: file.bytes.clone(),
            mime,
        };
        let response = self
            .client
            .send(
                RawRequest::post_multipart(format!("{PATH}/{lib}/documents"), spec),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one document (`GET
    /// /v1/libraries/{library_id}/documents/{document_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `library_id` or `document_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`Documents::list`].
    pub async fn get(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<Document, Error> {
        let path = Self::doc_path(library_id, document_id)?;
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Updates one document (`PATCH
    /// /v1/libraries/{library_id}/documents/{document_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Documents::get`], plus [`Error::InvalidConfig`] for an
    /// `extra` key naming a typed field.
    pub async fn update(
        &self,
        library_id: &str,
        document_id: &str,
        req: &UpdateDocumentRequest,
        opts: &RequestOptions,
    ) -> Result<Document, Error> {
        let path = Self::doc_path(library_id, document_id)?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(path, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one document through the deprecated `PUT
    /// /v1/libraries/{library_id}/documents/{document_id}` alias of
    /// [`Documents::update`].
    ///
    /// # Errors
    ///
    /// As in [`Documents::update`].
    pub async fn update_v1(
        &self,
        library_id: &str,
        document_id: &str,
        req: &UpdateDocumentRequest,
        opts: &RequestOptions,
    ) -> Result<Document, Error> {
        let path = Self::doc_path(library_id, document_id)?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let mut request = RawRequest::put(path);
        request.body = RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deletes one document (`DELETE
    /// /v1/libraries/{library_id}/documents/{document_id}`); the API
    /// answers `200` with the deleted document or `204` with an empty body.
    ///
    /// # Errors
    ///
    /// As in [`Documents::get`].
    pub async fn delete(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<Document, Error> {
        let path = Self::doc_path(library_id, document_id)?;
        let response = self.client.send(RawRequest::delete(path), opts).await?;
        decode(&response.body)
    }

    /// Gets the extracted text of one document (`GET
    /// /v1/libraries/{library_id}/documents/{document_id}/text_content`).
    ///
    /// # Errors
    ///
    /// As in [`Documents::get`], with a 2xx body that is not a JSON object
    /// of the text-content shape mapped to [`Error::Decode`].
    pub async fn text_content(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<DocumentTextContent, Error> {
        self.text_content_with(
            library_id,
            document_id,
            &GetTextContentQuery::default(),
            opts,
        )
        .await
    }

    /// Gets the extracted text of one document (`GET
    /// /v1/libraries/{library_id}/documents/{document_id}/text_content`)
    /// with the `page_start`/`page_end` query window of `query`.
    ///
    /// # Errors
    ///
    /// As in [`Documents::text_content`].
    pub async fn text_content_with(
        &self,
        library_id: &str,
        document_id: &str,
        query: &GetTextContentQuery,
        opts: &RequestOptions,
    ) -> Result<DocumentTextContent, Error> {
        let path = format!("{}/text_content", Self::doc_path(library_id, document_id)?);
        let mut request = RawRequest::get(path);
        request = nullable_query(request, "page_start", &query.page_start);
        request = nullable_query(request, "page_end", &query.page_end);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets the processing status of one document (`GET
    /// /v1/libraries/{library_id}/documents/{document_id}/status`).
    ///
    /// # Errors
    ///
    /// As in [`Documents::text_content`].
    pub async fn status(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<DocumentStatus, Error> {
        let path = format!("{}/status", Self::doc_path(library_id, document_id)?);
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Gets a signed URL of one document (`GET
    /// /v1/libraries/{library_id}/documents/{document_id}/signed-url`).
    ///
    /// # Errors
    ///
    /// As in [`Documents::text_content`].
    pub async fn get_signed_url(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<GetSignedUrlResponse, Error> {
        let path = format!("{}/signed-url", Self::doc_path(library_id, document_id)?);
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Gets a signed URL of the extracted text of one document (`GET
    /// /v1/libraries/{library_id}/documents/{document_id}/extracted-text-signed-url`).
    ///
    /// # Errors
    ///
    /// As in [`Documents::text_content`].
    pub async fn extracted_text_signed_url(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<GetSignedUrlResponse, Error> {
        let path = format!(
            "{}/extracted-text-signed-url",
            Self::doc_path(library_id, document_id)?
        );
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Reprocesses one document (`POST
    /// /v1/libraries/{library_id}/documents/{document_id}/reprocess`).
    ///
    /// # Errors
    ///
    /// As in [`Documents::get`].
    pub async fn reprocess(
        &self,
        library_id: &str,
        document_id: &str,
        opts: &RequestOptions,
    ) -> Result<Document, Error> {
        let path = format!("{}/reprocess", Self::doc_path(library_id, document_id)?);
        let request = RawRequest {
            method: reqwest::Method::POST,
            path,
            query: Vec::new(),
            headers: Vec::new(),
            body: RawBody::Empty,
            idempotency: Idempotency::Unsafe,
        };
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// The encoded `/v1/libraries/{library_id}/documents/{document_id}`
    /// path.
    fn doc_path(library_id: &str, document_id: &str) -> Result<String, Error> {
        let lib = encode_segment(library_id, "library_id")?;
        let doc = encode_segment(document_id, "document_id")?;
        Ok(format!("{PATH}/{lib}/documents/{doc}"))
    }
}
