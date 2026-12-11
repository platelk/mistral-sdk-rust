//! AWS S3 blob storage (`_s3.py`), path-style addressing over the S3
//! REST API with AWS Signature Version 4 when credentials are set.

use std::time::SystemTime;

use reqwest::{Client, Method, Response, StatusCode};
use sha2::{Digest, Sha256};

use super::signing::{SigV4Params, amz_dates, sigv4_authorization, unix_secs};
use super::{full_key, quote_path, transport_err};
use crate::encoding::{BlobProperties, BlobStorage, BoxFuture, EncodingError, hex_lower};

/// The default S3 endpoint region, as in client-python.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The S3 endpoint for a region: `https://s3.{region}.amazonaws.com`.
#[must_use]
pub fn default_endpoint(region: Option<&str>) -> String {
    format!(
        "https://s3.{}.amazonaws.com",
        region.unwrap_or(DEFAULT_REGION)
    )
}

/// The AWS S3 blob storage (`S3BlobStorage` in `_s3.py`).
#[derive(Debug)]
pub struct S3BlobStorage {
    bucket_name: String,
    prefix: String,
    region_name: Option<String>,
    endpoint_url: Option<String>,
    access_key_id: Option<String>,
    secret_access_key: Option<String>,
    session_token: Option<String>,
    client: Client,
}

impl S3BlobStorage {
    /// Creates the adapter. Credentials are optional: without them the
    /// requests are sent unsigned (public buckets).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Offloading`] when the HTTP client cannot be
    /// built, [`EncodingError::Config`] when only one of the access key
    /// pair is set.
    pub fn new(
        bucket_name: impl Into<String>,
        prefix: Option<String>,
        region_name: Option<String>,
        endpoint_url: Option<String>,
        access_key_id: Option<String>,
        secret_access_key: Option<String>,
        session_token: Option<String>,
    ) -> Result<Self, EncodingError> {
        if access_key_id.is_some() != secret_access_key.is_some() {
            return Err(EncodingError::Config(
                "aws_access_key_id and aws_secret_access_key must be set together".to_owned(),
            ));
        }
        let client = Client::builder()
            .build()
            .map_err(|e| EncodingError::Offloading(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            bucket_name: bucket_name.into(),
            prefix: prefix.unwrap_or_default(),
            region_name,
            endpoint_url,
            access_key_id,
            secret_access_key,
            session_token,
            client,
        })
    }

    /// The base endpoint: `endpoint_url` or the regional default.
    #[must_use]
    pub fn endpoint(&self) -> String {
        self.endpoint_url
            .clone()
            .unwrap_or_else(|| default_endpoint(self.region_name.as_deref()))
    }

    /// The region used for signing.
    fn region(&self) -> &str {
        self.region_name.as_deref().unwrap_or(DEFAULT_REGION)
    }

    /// The request URL of a blob: `{endpoint}/{bucket}/{quoted key}`.
    fn object_url(&self, key: &str) -> String {
        format!(
            "{}/{}/{}",
            self.endpoint(),
            self.bucket_name,
            quote_path(key)
        )
    }

    /// The URL returned by `upload_blob`: the raw (unencoded) key, as
    /// Python's `f"{endpoint}/{bucket}/{full_key}"`.
    fn blob_url(&self, full_key: &str) -> String {
        format!("{}/{}/{}", self.endpoint(), self.bucket_name, full_key)
    }

    /// The signed headers for one request, or none when unsigned.
    fn signed_headers(
        &self,
        method: &str,
        url: &str,
        body: &[u8],
    ) -> Result<Vec<(String, String)>, EncodingError> {
        let (Some(access_key), Some(secret_key)) = (&self.access_key_id, &self.secret_access_key)
        else {
            return Ok(Vec::new());
        };
        let parsed = url::Url::parse(url)
            .map_err(|e| EncodingError::Offloading(format!("invalid S3 url {url}: {e}")))?;
        let host_name = parsed
            .host_str()
            .ok_or_else(|| EncodingError::Offloading(format!("S3 url {url} has no host")))?;
        let host = match parsed.port() {
            Some(port) => format!("{host_name}:{port}"),
            None => host_name.to_owned(),
        };
        let (amz_datetime, date_stamp) = amz_dates(unix_secs(SystemTime::now()));
        let payload_hash = hex_lower(&Sha256::digest(body));
        let mut headers = vec![
            ("host".to_owned(), host),
            ("x-amz-content-sha256".to_owned(), payload_hash.clone()),
            ("x-amz-date".to_owned(), amz_datetime.clone()),
        ];
        if let Some(token) = &self.session_token {
            headers.push(("x-amz-security-token".to_owned(), token.clone()));
        }
        let authorization = sigv4_authorization(&SigV4Params {
            method,
            uri_path: parsed.path(),
            query: &[],
            headers: headers.clone(),
            payload_hash: payload_hash.clone(),
            region: self.region(),
            service: "s3",
            access_key,
            secret_key,
            amz_datetime: &amz_datetime,
            date_stamp: &date_stamp,
        })?;
        let mut out = vec![("authorization".to_owned(), authorization)];
        out.extend(headers);
        Ok(out)
    }

    /// Sends one signed request and returns the response.
    async fn send(
        &self,
        method: Method,
        url: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Response, EncodingError> {
        let headers = self.signed_headers(method.as_str(), url, body.as_deref().unwrap_or(&[]))?;
        let mut request = self.client.request(method, url);
        if let Some(body) = body {
            request = request.body(body);
        }
        for (name, value) in headers {
            request = request.header(name, value);
        }
        request
            .send()
            .await
            .map_err(|e| transport_err("s3 request", &e))
    }

    /// The status-and-body error for a non-success response.
    async fn status_error(context: &str, response: Response) -> EncodingError {
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .unwrap_or_default();
        let text = String::from_utf8_lossy(&body);
        let snippet: String = text.chars().take(512).collect();
        EncodingError::Offloading(format!("{context}: HTTP {status}: {snippet}"))
    }
}

impl BlobStorage for S3BlobStorage {
    fn upload_blob<'a>(
        &'a self,
        key: &'a str,
        content: &'a [u8],
    ) -> BoxFuture<'a, Result<String, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::PUT, &url, Some(content.to_vec())).await?;
            if response.status().is_success() {
                Ok(self.blob_url(&full_key))
            } else {
                Err(Self::status_error("s3 upload_blob", response).await)
            }
        })
    }

    fn get_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Vec<u8>, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::GET, &url, None).await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                return Err(EncodingError::BlobNotFound {
                    key: key.to_owned(),
                });
            }
            if !status.is_success() {
                let body = response
                    .bytes()
                    .await
                    .map(|b| b.to_vec())
                    .unwrap_or_default();
                if String::from_utf8_lossy(&body).contains("NoSuchKey") {
                    return Err(EncodingError::BlobNotFound {
                        key: key.to_owned(),
                    });
                }
                return Err(EncodingError::Offloading(format!(
                    "s3 get_blob: HTTP {status}: {}",
                    String::from_utf8_lossy(&body)
                        .chars()
                        .take(512)
                        .collect::<String>()
                )));
            }
            response
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|e| transport_err("s3 get_blob body", &e))
        })
    }

    fn get_blob_properties<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<BlobProperties>, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::HEAD, &url, None).await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !status.is_success() {
                return Err(Self::status_error("s3 get_blob_properties", response).await);
            }
            let headers = response.headers();
            let size = headers
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            let mut extra = serde_json::Map::new();
            if let Some(last_modified) = headers
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
            {
                extra.insert(
                    "last_modified".to_owned(),
                    serde_json::Value::String(last_modified.to_owned()),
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
                Err(Self::status_error("s3 delete_blob", response).await)
            }
        })
    }

    fn blob_exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self.send(Method::HEAD, &url, None).await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                Ok(false)
            } else if status.is_success() {
                Ok(true)
            } else {
                Err(Self::status_error("s3 blob_exists", response).await)
            }
        })
    }
}
