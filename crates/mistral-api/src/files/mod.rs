//! Files (`/v1/files`): multipart upload, list, get, delete, download
//! as a [`RawStream`], and signed URLs, typed on top of
//! [`Client::send`](crate::Client::send) and
//! [`Client::stream`](crate::Client::stream).
//!
//! [`Client::files`] returns the typed accessor [`Files`]. Responses decode
//! leniently: a missing or `null` field becomes its default, a present field
//! of the wrong JSON type fails the decode, and unknown fields are kept in
//! the `extra` map of each response struct.

use bytes::Bytes;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, MultipartSpec, RawRequest, RawStream, RequestOptions, StreamOptions};

/// The endpoint path of the files API.
const PATH: &str = "/v1/files";

/// The file part's `content-type`, always sent.
const FILE_MIME: &str = "application/octet-stream";

impl Client {
    /// Returns the typed accessor of the files endpoint.
    #[must_use]
    pub fn files(&self) -> Files<'_> {
        Files { client: self }
    }
}

/// The typed accessor of `/v1/files`, returned by [`Client::files`].
#[allow(clippy::module_name_repetitions)]
#[derive(Clone, Copy, Debug)]
pub struct Files<'a> {
    client: &'a Client,
}

impl Files<'_> {
    /// Uploads one file (`POST /v1/files`, multipart, `Idempotency::Unsafe`:
    /// a timeout or a 5xx after sending is [`Error::Ambiguous`] and is never
    /// retried) and decodes the response leniently as [`FileObject`].
    ///
    /// The multipart body carries the text fields first (`purpose`, when
    /// set), then the file part named `file` with `filename=<file_name>` and
    /// `content-type: application/octet-stream`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `file_name` contains `"`, CR or LF,
    /// before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn upload(
        &self,
        file: UploadFile,
        opts: &RequestOptions,
    ) -> Result<FileObject, Error> {
        if file.file_name.contains(['"', '\r', '\n']) {
            return Err(Error::InvalidConfig { field: "file_name" });
        }
        let mut fields = Vec::new();
        if let Some(purpose) = &file.purpose {
            fields.push(("purpose".to_owned(), purpose.as_str().to_owned()));
        }
        let spec = MultipartSpec {
            fields,
            file_field: "file".to_owned(),
            file_name: file.file_name,
            bytes: file.bytes,
            mime: Some(FILE_MIME.to_owned()),
        };
        let resp = self
            .client
            .send(RawRequest::post_multipart(PATH, spec), opts)
            .await?;
        decode(&resp.body)
    }

    /// Lists files (`GET /v1/files`, safe) with the query params of `query`
    /// in order `page`, `page_size`, `purpose`, `include_total`, `search`,
    /// then the repeated `sample_type`, `source` and `mimetypes` values,
    /// each only when `Some` (no `?` when all are `None`), and decodes the
    /// response leniently as [`FileList`].
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object mapped to [`Error::Decode`].
    pub async fn list(&self, query: &ListFiles, opts: &RequestOptions) -> Result<FileList, Error> {
        let mut req = RawRequest::get(PATH);
        if let Some(page) = query.page {
            req = req.query("page", page.to_string());
        }
        if let Some(page_size) = query.page_size {
            req = req.query("page_size", page_size.to_string());
        }
        if let Some(purpose) = &query.purpose {
            req = req.query("purpose", purpose.as_str());
        }
        if let Some(include_total) = query.include_total {
            req = req.query("include_total", include_total.to_string());
        }
        if let Some(search) = &query.search {
            req = req.query("search", search);
        }
        for sample_type in query.sample_type.iter().flatten() {
            req = req.query("sample_type", sample_type);
        }
        for source in query.source.iter().flatten() {
            req = req.query("source", source);
        }
        for mimetype in query.mimetypes.iter().flatten() {
            req = req.query("mimetypes", mimetype);
        }
        let resp = self.client.send(req, opts).await?;
        decode(&resp.body)
    }

    /// Retrieves one file (`GET /v1/files/{id}`, safe) and decodes the
    /// response leniently as [`FileObject`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `file_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn get(&self, file_id: &str, opts: &RequestOptions) -> Result<FileObject, Error> {
        let path = format!("{PATH}/{}", encode_id(file_id)?);
        let resp = self.client.send(RawRequest::get(path), opts).await?;
        decode(&resp.body)
    }

    /// Deletes one file (`DELETE /v1/files/{id}`, `Idempotency::Unsafe`: a
    /// timeout or a 5xx after sending is [`Error::Ambiguous`] and is never
    /// retried) and decodes the response leniently as [`DeletedFile`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `file_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn delete(&self, file_id: &str, opts: &RequestOptions) -> Result<DeletedFile, Error> {
        let path = format!("{PATH}/{}", encode_id(file_id)?);
        let resp = self.client.send(RawRequest::delete(path), opts).await?;
        decode(&resp.body)
    }

    /// Downloads one file's content (`GET /v1/files/{id}/content` via
    /// [`Client::stream`](crate::Client::stream)) as a [`RawStream`],
    /// whatever the content type: the bytes are never buffered into a
    /// decoded value.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `file_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::stream`](crate::Client::stream) before the status line
    /// arrives.
    pub async fn download(&self, file_id: &str, opts: &StreamOptions) -> Result<RawStream, Error> {
        let path = format!("{PATH}/{}/content", encode_id(file_id)?);
        self.client.stream(RawRequest::get(path), opts).await
    }

    /// Gets one file's signed URL (`GET /v1/files/{id}/url`, safe) with the
    /// `expiry` query param (hours, 1–168) only when `Some`, and decodes the
    /// response leniently as [`SignedUrlResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `file_id` is empty, `.` or `..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object mapped to [`Error::Decode`].
    pub async fn signed_url(
        &self,
        file_id: &str,
        expiry: Option<u32>,
        opts: &RequestOptions,
    ) -> Result<SignedUrlResponse, Error> {
        let path = format!("{PATH}/{}/url", encode_id(file_id)?);
        let mut req = RawRequest::get(path);
        if let Some(expiry) = expiry {
            req = req.query("expiry", expiry.to_string());
        }
        let resp = self.client.send(req, opts).await?;
        decode(&resp.body)
    }
}

/// A file to upload: its name on the wire, its bytes, and an optional
/// purpose.
#[derive(Clone, Debug, PartialEq)]
pub struct UploadFile {
    /// The filename sent in the file part's content disposition.
    pub file_name: String,
    /// The file bytes.
    pub bytes: Bytes,
    /// The upload purpose, sent as the `purpose` text field when `Some`.
    pub purpose: Option<FilePurpose>,
}

impl UploadFile {
    /// Builds an upload with no purpose.
    #[must_use]
    pub fn new(file_name: impl Into<String>, bytes: impl Into<Bytes>) -> Self {
        Self {
            file_name: file_name.into(),
            bytes: bytes.into(),
            purpose: None,
        }
    }
}

/// The query of [`Files::list`]; every field is optional and sent only when
/// `Some`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListFiles {
    /// The page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// The purpose filter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<FilePurpose>,
    /// Whether to include the total count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_total: Option<bool>,
    /// A substring matched against the filename.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// The sample types to filter by, sent as repeated `sample_type` params.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_type: Option<Vec<String>>,
    /// The sources to filter by, sent as repeated `source` params.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Vec<String>>,
    /// The mimetypes to filter by, sent as repeated `mimetypes` params.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mimetypes: Option<Vec<String>>,
}

/// The response of [`Files::signed_url`], decoded leniently.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignedUrlResponse {
    /// The signed URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The purpose of an uploaded file: an open string enum, any unknown purpose
/// kept verbatim in [`FilePurpose::Unknown`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilePurpose {
    /// `fine-tune`.
    FineTune,
    /// `batch`.
    Batch,
    /// `ocr`.
    Ocr,
    /// Any other purpose string, serialised verbatim.
    Unknown(String),
}

impl FilePurpose {
    /// The wire string of this purpose.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::FineTune => "fine-tune",
            Self::Batch => "batch",
            Self::Ocr => "ocr",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for FilePurpose {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for FilePurpose {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "fine-tune" => Self::FineTune,
            "batch" => Self::Batch,
            "ocr" => Self::Ocr,
            _ => Self::Unknown(value),
        })
    }
}

/// One uploaded file, decoded leniently: a missing or `null` field becomes
/// its default, a present field of the wrong JSON type fails the decode, and
/// unknown fields (`signature`, `visibility`, `expires_at`, …) are kept in
/// `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileObject {
    /// The file id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"file"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The size of the file in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The UNIX timestamp of the upload, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    /// The name of the uploaded file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The purpose of the upload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<FilePurpose>,
    /// The sample type of the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_type: Option<String>,
    /// The source of the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The number of lines in the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_lines: Option<u64>,
    /// The MIME type of the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mimetype: Option<String>,
    /// Every other field of the file object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of [`Files::list`], decoded leniently like [`FileObject`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileList {
    /// The files of the page, in wire order.
    #[serde(default, deserialize_with = "null_to_default")]
    pub data: Vec<FileObject>,
    /// The object type (`"list"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The total number of files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Every other field of the list.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of [`Files::delete`], decoded leniently like [`FileObject`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeletedFile {
    /// The id of the deleted file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"file"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Whether the file was deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Percent-encodes `id` as one path segment: every byte outside the RFC 3986
/// unreserved set (`A-Z a-z 0-9 - . _ ~`) is encoded, `:` and `@` included.
/// An empty, `.` or `..` id is [`Error::InvalidConfig`] before any request.
pub(crate) fn encode_id(id: &str) -> Result<String, Error> {
    if id.is_empty() || id == "." || id == ".." {
        return Err(Error::InvalidConfig { field: "id" });
    }
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(id.len());
    for byte in id.bytes() {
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

/// Decodes a present `null` field as `T::default()` (a missing field already
/// falls back to `#[serde(default)]`).
fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
