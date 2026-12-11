//! Google Cloud Storage blob storage (`_gcs.py`), over the GCS JSON
//! API (`storage.googleapis.com` by default, or a custom `api_root`
//! emulator). An optional bearer token authenticates the requests;
//! without one they are anonymous, as `gcloud-aio-storage` is for
//! public buckets.

use reqwest::{Client, Method, Response, StatusCode};

use super::{full_key, quote_path, transport_err};
use crate::encoding::{BlobProperties, BlobStorage, BoxFuture, EncodingError, quote_segment};

/// The default GCS JSON API root.
pub const DEFAULT_API_ROOT: &str = "https://storage.googleapis.com";

/// The Google Cloud Storage blob storage (`GCSBlobStorage` in `_gcs.py`).
#[derive(Debug)]
pub struct GcsBlobStorage {
    bucket_id: String,
    prefix: String,
    api_root: String,
    access_token: Option<String>,
    client: Client,
}

impl GcsBlobStorage {
    /// Creates the adapter; `api_root` defaults to
    /// `https://storage.googleapis.com` and `access_token` is the
    /// optional bearer token (Python's `DefaultAzureCredential`
    /// equivalent is out of scope; pass a token or stay anonymous).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Offloading`] when the HTTP client cannot be
    /// built.
    pub fn new(
        bucket_id: impl Into<String>,
        prefix: Option<String>,
        api_root: Option<String>,
        access_token: Option<String>,
    ) -> Result<Self, EncodingError> {
        let client = Client::builder()
            .build()
            .map_err(|e| EncodingError::Offloading(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            bucket_id: bucket_id.into(),
            prefix: prefix.unwrap_or_default(),
            api_root: api_root
                .unwrap_or_else(|| DEFAULT_API_ROOT.to_owned())
                .trim_end_matches('/')
                .to_owned(),
            access_token,
            client,
        })
    }

    /// The API root in use (`https://storage.googleapis.com` by default).
    #[must_use]
    pub fn api_root(&self) -> &str {
        &self.api_root
    }

    /// The object resource path: `{api_root}/storage/v1/b/{bucket}/o/{key}`.
    fn object_url(&self, key: &str) -> String {
        format!(
            "{}/storage/v1/b/{}/o/{}",
            self.api_root,
            self.bucket_id,
            quote_path(key)
        )
    }

    /// Sends one request to `url` (query string already encoded into
    /// it), with the bearer token when set.
    async fn send(
        &self,
        method: Method,
        url: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Response, EncodingError> {
        let mut request = self.client.request(method, url);
        if let Some(body) = body {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .body(body);
        }
        if let Some(token) = &self.access_token {
            request = request.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
        }
        request
            .send()
            .await
            .map_err(|e| transport_err("gcs request", &e))
    }

    /// The status-and-body error for a non-success response.
    async fn status_error(context: &str, response: Response) -> EncodingError {
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .unwrap_or_default();
        let snippet = String::from_utf8_lossy(&body)
            .chars()
            .take(512)
            .collect::<String>();
        EncodingError::Offloading(format!("{context}: HTTP {status}: {snippet}"))
    }
}

impl BlobStorage for GcsBlobStorage {
    fn upload_blob<'a>(
        &'a self,
        key: &'a str,
        content: &'a [u8],
    ) -> BoxFuture<'a, Result<String, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = format!(
                "{}/upload/storage/v1/b/{}/o?uploadType=media&name={}",
                self.api_root,
                self.bucket_id,
                quote_segment(&full_key)
            );
            let response = self
                .send(Method::POST, &url, Some(content.to_vec()))
                .await?;
            if !response.status().is_success() {
                return Err(Self::status_error("gcs upload_blob", response).await);
            }
            let object: serde_json::Value = response
                .json()
                .await
                .map_err(|e| transport_err("gcs upload_blob response", &e))?;
            object
                .get("selfLink")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .ok_or_else(|| {
                    EncodingError::Offloading("gcs upload_blob response has no selfLink".to_owned())
                })
        })
    }

    fn get_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Vec<u8>, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = format!("{}?alt=media", self.object_url(&full_key));
            let response = self.send(Method::GET, &url, None).await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                return Err(EncodingError::BlobNotFound {
                    key: key.to_owned(),
                });
            }
            if !status.is_success() {
                return Err(Self::status_error("gcs get_blob", response).await);
            }
            response
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|e| transport_err("gcs get_blob body", &e))
        })
    }

    fn get_blob_properties<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<BlobProperties>, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::GET, &url, None).await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !status.is_success() {
                return Err(Self::status_error("gcs get_blob_properties", response).await);
            }
            let metadata: serde_json::Value = response
                .json()
                .await
                .map_err(|e| transport_err("gcs metadata response", &e))?;
            // GCS reports `size` as a JSON string; accept a number too.
            let size = metadata.get("size").and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
            });
            let mut extra = serde_json::Map::new();
            if let Some(updated) = metadata.get("updated").and_then(|v| v.as_str()) {
                extra.insert(
                    "last_modified".to_owned(),
                    serde_json::Value::String(updated.to_owned()),
                );
            }
            Ok(Some(BlobProperties { size, extra }))
        })
    }

    fn delete_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::DELETE, &url, None).await?;
            if response.status().is_success() {
                Ok(())
            } else {
                Err(Self::status_error("gcs delete_blob", response).await)
            }
        })
    }

    fn blob_exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::GET, &url, None).await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                Ok(false)
            } else if status.is_success() {
                Ok(true)
            } else {
                Err(Self::status_error("gcs blob_exists", response).await)
            }
        })
    }
}
