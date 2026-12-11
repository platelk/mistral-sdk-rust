//! Cloud blob-storage adapters for `wf_v1` payload offloading, the port
//! of client-python `extra/workflows/encoding/storage/`
//! (`blob_storage.py` + `_s3.py` / `_gcs.py` / `_azure.py`).
//!
//! Each adapter implements the pluggable [`BlobStorage`] trait over the
//! provider's REST API (the same API the Python SDK packages wrap) and is
//! gated behind its own cargo feature: `s3`, `gcs`, `azure`. The
//! [`get_blob_storage`] factory mirrors Python's `get_blob_storage`
//! context manager: it validates the provider-specific required
//! fields of [`BlobStorageConfig`] and returns the matching adapter.
//!
//! Python's `BlobNotFoundError` maps to [`EncodingError::BlobNotFound`];
//! Python's `WorkflowPayloadOffloadingException` maps to
//! [`EncodingError::Offloading`].

#[cfg(feature = "azure")]
pub mod azure;
#[cfg(feature = "gcs")]
pub mod gcs;
#[cfg(feature = "s3")]
pub mod s3;
#[cfg(any(feature = "s3", feature = "gcs", feature = "azure"))]
mod signing;

#[cfg(feature = "azure")]
pub use azure::AzureBlobStorage;
#[cfg(feature = "gcs")]
pub use gcs::GcsBlobStorage;
#[cfg(feature = "s3")]
pub use s3::S3BlobStorage;

use std::sync::Arc;

#[cfg(any(feature = "s3", feature = "gcs", feature = "azure"))]
use super::quote_segment;
use super::{BlobStorage, BlobStorageConfig, EncodingError, StorageProvider};

/// The full blob key for `key` under `prefix`, as Python's
/// `_get_full_key`: the prefix is prepended unless it is empty or the
/// key already starts with it.
#[cfg(any(feature = "s3", feature = "gcs", feature = "azure"))]
#[must_use]
pub(crate) fn full_key(prefix: &str, key: &str) -> String {
    if prefix.is_empty() || key.starts_with(prefix) {
        key.to_owned()
    } else {
        format!("{prefix}/{key}")
    }
}

/// Percent-encodes every `/`-separated segment of a blob key, keeping
/// the slashes (urllib `quote(key, safe="/")`).
#[cfg(any(feature = "s3", feature = "gcs", feature = "azure"))]
#[must_use]
pub(crate) fn quote_path(key: &str) -> String {
    key.split('/')
        .map(quote_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Maps a transport failure to [`EncodingError::Offloading`].
#[cfg(any(feature = "s3", feature = "gcs", feature = "azure"))]
pub(crate) fn transport_err(context: &str, err: &reqwest::Error) -> EncodingError {
    EncodingError::Offloading(format!("{context}: {err}"))
}

/// Builds the blob storage for a [`BlobStorageConfig`], the port of
/// Python's `get_blob_storage` (without the async context manager: the
/// adapters hold a plain HTTP client and need no teardown).
///
/// S3 credentials fall back to the `AWS_ACCESS_KEY_ID` /
/// `AWS_SECRET_ACCESS_KEY` / `AWS_SESSION_TOKEN` environment variables,
/// as `aioboto3` does.
///
/// # Errors
///
/// [`EncodingError::Offloading`] when a provider-required field is
/// missing (Python's `WorkflowPayloadOffloadingException`), and
/// [`EncodingError::Config`] when the provider feature is not enabled
/// or the provider settings are invalid.
pub fn get_blob_storage(config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    match config.storage_provider {
        StorageProvider::Azure => azure_storage(config),
        StorageProvider::Gcs => gcs_storage(config),
        StorageProvider::S3 => s3_storage(config),
    }
}

#[cfg(feature = "azure")]
fn azure_storage(config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    let container_name = config.container_name.clone().ok_or_else(|| {
        EncodingError::Offloading("container_name is required for Azure blob storage".to_owned())
    })?;
    let storage = AzureBlobStorage::new(
        container_name,
        config.azure_connection_string.clone(),
        config.prefix.clone(),
        config.azure_storage_account_url.clone(),
        None,
    )?;
    Ok(Arc::new(storage))
}

#[cfg(not(feature = "azure"))]
fn azure_storage(_config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    Err(EncodingError::Config(
        "Azure blob storage requires the `azure` cargo feature".to_owned(),
    ))
}

#[cfg(feature = "gcs")]
fn gcs_storage(config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    let bucket_id = config.bucket_id.clone().ok_or_else(|| {
        EncodingError::Offloading("bucket_id is required for GCS blob storage".to_owned())
    })?;
    let storage = GcsBlobStorage::new(
        bucket_id,
        config.prefix.clone(),
        config.api_root.clone(),
        None,
    )?;
    Ok(Arc::new(storage))
}

#[cfg(not(feature = "gcs"))]
fn gcs_storage(_config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    Err(EncodingError::Config(
        "GCS blob storage requires the `gcs` cargo feature".to_owned(),
    ))
}

#[cfg(feature = "s3")]
fn s3_storage(config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    let bucket_name = config.bucket_name.clone().ok_or_else(|| {
        EncodingError::Offloading("bucket_name is required for S3 blob storage".to_owned())
    })?;
    let access_key_id = config
        .aws_access_key_id
        .clone()
        .or_else(|| std::env::var("AWS_ACCESS_KEY_ID").ok());
    let secret_access_key = config
        .aws_secret_access_key
        .clone()
        .or_else(|| std::env::var("AWS_SECRET_ACCESS_KEY").ok());
    let session_token = std::env::var("AWS_SESSION_TOKEN").ok();
    let storage = S3BlobStorage::new(
        bucket_name,
        config.prefix.clone(),
        config.region_name.clone(),
        config.endpoint_url.clone(),
        access_key_id,
        secret_access_key,
        session_token,
    )?;
    Ok(Arc::new(storage))
}

#[cfg(not(feature = "s3"))]
fn s3_storage(_config: &BlobStorageConfig) -> Result<Arc<dyn BlobStorage>, EncodingError> {
    Err(EncodingError::Config(
        "S3 blob storage requires the `s3` cargo feature".to_owned(),
    ))
}
