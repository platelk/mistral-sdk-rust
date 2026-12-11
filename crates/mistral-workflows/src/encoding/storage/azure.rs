//! Azure Blob Storage adapter (`_azure.py`), over the Blob service
//! REST API. Authentication is either a connection string (signed with
//! the `SharedKey` scheme) or an account URL plus a bearer token (the
//! `DefaultAzureCredential` path in client-python; pass the token
//! yourself here).

use std::time::SystemTime;

use reqwest::{Client, Method, Response, StatusCode};

use super::signing::{
    azure_shared_key_authorization, azure_string_to_sign, rfc1123_gmt, unix_secs,
};
use super::{full_key, quote_path, transport_err};
use crate::encoding::{BlobProperties, BlobStorage, BoxFuture, EncodingError};

/// The Azure Storage API version sent as `x-ms-version`.
pub const X_MS_VERSION: &str = "2020-12-06";

/// The parsed pieces of an Azure storage connection string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AzureConnectionString {
    /// The account name.
    pub account_name: String,
    /// The base64 account key.
    pub account_key: String,
    /// The account blob endpoint URL.
    pub account_url: String,
}

/// Parses an Azure storage connection string
/// (`DefaultEndpointsProtocol=https;AccountName=…;AccountKey=…;…`).
///
/// # Errors
///
/// [`EncodingError::Config`] when `AccountName` or `AccountKey` is
/// missing.
pub fn parse_connection_string(
    connection_string: &str,
) -> Result<AzureConnectionString, EncodingError> {
    let mut protocol = "https".to_owned();
    let mut account_name: Option<String> = None;
    let mut account_key: Option<String> = None;
    let mut endpoint_suffix = "core.windows.net".to_owned();
    let mut blob_endpoint: Option<String> = None;
    for part in connection_string.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        match key.trim().to_ascii_lowercase().as_str() {
            "defaultendpointsprotocol" => value.trim().clone_into(&mut protocol),
            "accountname" => account_name = Some(value.trim().to_owned()),
            "accountkey" => account_key = Some(value.trim().to_owned()),
            "endpointsuffix" => value.trim().clone_into(&mut endpoint_suffix),
            "blobendpoint" => blob_endpoint = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let account_name = account_name.ok_or_else(|| {
        EncodingError::Config("azure connection string is missing AccountName".to_owned())
    })?;
    let account_key = account_key.ok_or_else(|| {
        EncodingError::Config("azure connection string is missing AccountKey".to_owned())
    })?;
    let account_url = blob_endpoint
        .unwrap_or_else(|| format!("{protocol}://{account_name}.blob.{endpoint_suffix}"))
        .trim_end_matches('/')
        .to_owned();
    Ok(AzureConnectionString {
        account_name,
        account_key,
        account_url,
    })
}

/// The Azure Blob Storage adapter (`AzureBlobStorage` in `_azure.py`).
#[derive(Debug)]
pub struct AzureBlobStorage {
    container_name: String,
    account_name: String,
    account_url: String,
    account_key: Option<String>,
    access_token: Option<String>,
    prefix: String,
    client: Client,
}

impl AzureBlobStorage {
    /// Creates the adapter. Exactly one of `azure_connection_string`
    /// and `azure_storage_account_url` must be set, as in client-python;
    /// with an account URL, `access_token` is the bearer credential
    /// (Python's `DefaultAzureCredential`).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Config`] when both or neither endpoint setting
    /// is given, when the connection string is malformed, or when the
    /// HTTP client cannot be built ([`EncodingError::Offloading`]).
    pub fn new(
        container_name: impl Into<String>,
        azure_connection_string: Option<String>,
        prefix: Option<String>,
        azure_storage_account_url: Option<String>,
        access_token: Option<String>,
    ) -> Result<Self, EncodingError> {
        let (account_name, account_url, account_key) =
            match (azure_connection_string, azure_storage_account_url) {
                (Some(_), Some(_)) => {
                    return Err(EncodingError::Config(
                    "azure_connection_string and azure_storage_account_url are mutually exclusive"
                        .to_owned(),
                ));
                }
                (None, None) => {
                    return Err(EncodingError::Config(
                    "Either azure_connection_string or azure_storage_account_url must be provided"
                        .to_owned(),
                ));
                }
                (Some(connection_string), None) => {
                    let parsed = parse_connection_string(&connection_string)?;
                    (
                        parsed.account_name,
                        parsed.account_url,
                        Some(parsed.account_key),
                    )
                }
                (None, Some(url)) => {
                    let url = url.trim_end_matches('/').to_owned();
                    let parsed = url::Url::parse(&url).map_err(|e| {
                        EncodingError::Config(format!(
                            "invalid azure_storage_account_url {url}: {e}"
                        ))
                    })?;
                    let host = parsed
                        .host_str()
                        .ok_or_else(|| {
                            EncodingError::Config(format!("azure account url {url} has no host"))
                        })?
                        .to_owned();
                    let account_name = host.split('.').next().unwrap_or_default().to_owned();
                    (account_name, url, None)
                }
            };
        let client = Client::builder()
            .build()
            .map_err(|e| EncodingError::Offloading(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            container_name: container_name.into(),
            account_name,
            account_url,
            account_key,
            access_token,
            prefix: prefix.unwrap_or_default(),
            client,
        })
    }

    /// The request URL of a blob: `{account_url}/{container}/{quoted key}`.
    fn object_url(&self, key: &str) -> String {
        format!(
            "{}/{}/{}",
            self.account_url,
            self.container_name,
            quote_path(key)
        )
    }

    /// The blob URL returned by `upload_blob` (`blob_client.url`): the
    /// raw, unencoded key.
    fn blob_url(&self, full_key: &str) -> String {
        format!("{}/{}/{}", self.account_url, self.container_name, full_key)
    }

    /// The signed headers for one request: `x-ms-date`, `x-ms-version`,
    /// the blob type on uploads and the `Authorization` header.
    fn signed_headers(
        &self,
        method: &str,
        full_key: &str,
        content_length: u64,
        content_type: &str,
        blob_type: Option<&str>,
    ) -> Result<Vec<(String, String)>, EncodingError> {
        let x_ms_date = rfc1123_gmt(unix_secs(SystemTime::now()));
        let mut x_ms: Vec<(String, String)> = vec![
            ("x-ms-date".to_owned(), x_ms_date),
            ("x-ms-version".to_owned(), X_MS_VERSION.to_owned()),
        ];
        if let Some(blob_type) = blob_type {
            x_ms.push(("x-ms-blob-type".to_owned(), blob_type.to_owned()));
        }
        x_ms.sort_by(|a, b| a.0.cmp(&b.0));
        let authorization = if let Some(account_key) = &self.account_key {
            let resource_path = format!("/{}/{}", self.container_name, full_key);
            let string_to_sign = azure_string_to_sign(
                method,
                content_length,
                content_type,
                &x_ms,
                &self.account_name,
                &resource_path,
            );
            azure_shared_key_authorization(&self.account_name, account_key, &string_to_sign)?
        } else if let Some(token) = &self.access_token {
            format!("Bearer {token}")
        } else {
            return Ok(x_ms);
        };
        let mut out = vec![("authorization".to_owned(), authorization)];
        out.extend(x_ms);
        Ok(out)
    }

    /// Sends one signed request and returns the response.
    async fn send(
        &self,
        method: Method,
        url: &str,
        full_key: &str,
        body: Option<Vec<u8>>,
        content_type: &str,
        blob_type: Option<&str>,
    ) -> Result<Response, EncodingError> {
        let content_length = u64::try_from(body.as_ref().map_or(0, Vec::len)).unwrap_or(0);
        let mut request = self.client.request(method.clone(), url);
        if let Some(body) = body {
            request = request.body(body);
        }
        for (name, value) in self.signed_headers(
            method.as_str(),
            full_key,
            content_length,
            content_type,
            blob_type,
        )? {
            request = request.header(name, value);
        }
        request
            .send()
            .await
            .map_err(|e| transport_err("azure request", &e))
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

impl BlobStorage for AzureBlobStorage {
    fn upload_blob<'a>(
        &'a self,
        key: &'a str,
        content: &'a [u8],
    ) -> BoxFuture<'a, Result<String, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self
                .send(
                    Method::PUT,
                    &url,
                    &full_key,
                    Some(content.to_vec()),
                    "application/octet-stream",
                    Some("BlockBlob"),
                )
                .await?;
            if response.status().is_success() {
                Ok(self.blob_url(&full_key))
            } else {
                Err(Self::status_error("azure upload_blob", response).await)
            }
        })
    }

    fn get_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Vec<u8>, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self
                .send(Method::GET, &url, &full_key, None, "", None)
                .await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                return Err(EncodingError::BlobNotFound {
                    key: key.to_owned(),
                });
            }
            if !status.is_success() {
                return Err(Self::status_error("azure get_blob", response).await);
            }
            response
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|e| transport_err("azure get_blob body", &e))
        })
    }

    fn get_blob_properties<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<BlobProperties>, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self
                .send(Method::HEAD, &url, &full_key, None, "", None)
                .await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !status.is_success() {
                return Err(Self::status_error("azure get_blob_properties", response).await);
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
            let response = self
                .send(Method::DELETE, &url, &full_key, None, "", None)
                .await?;
            if response.status().is_success() {
                Ok(())
            } else {
                Err(Self::status_error("azure delete_blob", response).await)
            }
        })
    }

    fn blob_exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool, EncodingError>> {
        Box::pin(async move {
            let full_key = full_key(&self.prefix, key);
            let url = self.object_url(&full_key);
            let response = self
                .send(Method::HEAD, &url, &full_key, None, "", None)
                .await?;
            let status = response.status();
            if status == StatusCode::NOT_FOUND {
                Ok(false)
            } else if status.is_success() {
                Ok(true)
            } else {
                Err(Self::status_error("azure blob_exists", response).await)
            }
        })
    }
}
