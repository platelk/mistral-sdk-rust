//! Payload encoding for Mistral Workflows, mirroring
//! `mistralai/extra/workflows/encoding/`: `wf_v1` payload compression
//! (`gzip`/`zstd`) and blob-storage offloading behind a pluggable
//! [`BlobStorage`] trait, plus the `NetworkEncodedInput` /
//! `NetworkEncodedResult` wire envelopes (`b64payload` +
//! `encoding_options`).
//!
//! Transform order on encode is compress-then-offload; decode reverses
//! the `encoding_options` wire list. Payload encryption
//! (`encrypted` / `encrypted-partial`) is intentionally not modelled
//! here; receiving such an option is a config error.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_workflows::encoding::EncodingError> {
//! use mistral_workflows::encoding::{
//!     PayloadCompressionConfig, PayloadEncoder, WorkflowContext, WorkflowEncodingConfig,
//! };
//!
//! let config = WorkflowEncodingConfig {
//!     payload_compression: Some(PayloadCompressionConfig::default()),
//!     payload_offloading: None,
//! };
//! let encoder = PayloadEncoder::new(config)?;
//! let context = WorkflowContext {
//!     namespace: "ns".to_owned(),
//!     execution_id: "exec-1".to_owned(),
//!     ..Default::default()
//! };
//! let input = encoder
//!     .encode_network_input(Some(&serde_json::json!({"a": 1})), &context)
//!     .await?;
//! println!("{} options", input.encoding_options.len());
//! # Ok(())
//! # }
//! ```

pub mod storage;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// A boxed future returned by the [`BlobStorage`] trait methods, so the
/// trait stays object-safe without an `async_trait` dependency.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The default payload transform threshold: 1 MiB, as in
/// `client-python` (`PayloadOffloadingConfig` / `PayloadCompressionConfig`).
pub const DEFAULT_MIN_SIZE_BYTES: u64 = 1024 * 1024;

/// Why a payload encoding/decoding operation failed.
#[derive(Debug, thiserror::Error)]
pub enum EncodingError {
    /// Compression or decompression failed.
    #[error("payload compression failed: {0}")]
    Compression(String),
    /// Offloading failed (no storage configured, upload/download error).
    #[error("payload offloading failed: {0}")]
    Offloading(String),
    /// The referenced blob does not exist in the storage.
    #[error("blob not found: {key}")]
    BlobNotFound {
        /// The blob key that was looked up.
        key: String,
    },
    /// The encoding configuration is invalid or unsupported.
    #[error("invalid encoding config: {0}")]
    Config(String),
    /// The `b64payload` envelope is not valid base64.
    #[error("base64 decode failed: {0}")]
    Base64(String),
    /// The msgpack envelope of a compressed payload is malformed.
    #[error("msgpack codec failed: {0}")]
    Msgpack(String),
    /// A JSON envelope (`OffloadedPayloadData`, network result) failed.
    #[error("json codec failed: {0}")]
    Json(String),
}

/// One entry of the `encoding_options` wire list, in the order the
/// transforms were applied (`EncodedPayloadOptions` in client-python).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncodedPayloadOption {
    /// The payload was offloaded to blob storage; the bytes are an
    /// `OffloadedPayloadData` JSON envelope.
    Offloaded,
    /// The payload was fully encrypted (not supported by this crate).
    Encrypted,
    /// String fields were selectively encrypted (not supported here).
    EncryptedPartial,
    /// The payload was compressed; the bytes are a msgpack
    /// `CompressedPayloadData` envelope.
    Compressed,
}

/// The workflow context a payload is encoded for (`WorkflowContext`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowContext {
    /// The scheduler namespace.
    pub namespace: String,
    /// The execution ID.
    pub execution_id: String,
    /// The parent workflow execution ID, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_workflow_exec_id: Option<String>,
    /// The root workflow execution ID, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_workflow_exec_id: Option<String>,
    /// The execution token, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_token: Option<String>,
}

/// An encoded payload with its context (`EncodedPayload`); the internal
/// counterpart of the network envelopes.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodedPayload {
    /// The workflow context.
    pub context: WorkflowContext,
    /// The applied transforms, in application order.
    pub encoding_options: Vec<EncodedPayloadOption>,
    /// The encoded payload bytes.
    pub payload: Vec<u8>,
}

/// The wire envelope of a workflow input (`NetworkEncodedInput`):
/// base64 payload plus the applied `encoding_options`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkEncodedInput {
    /// The base64-encoded payload.
    pub b64payload: String,
    /// The applied transforms, in application order.
    #[serde(default)]
    pub encoding_options: Vec<EncodedPayloadOption>,
    /// Whether the payload is empty.
    #[serde(default)]
    pub empty: bool,
}

impl NetworkEncodedInput {
    /// Builds the envelope from raw encoded bytes.
    #[must_use]
    pub fn from_data(data: &[u8], encoding_options: Vec<EncodedPayloadOption>) -> Self {
        Self {
            b64payload: B64.encode(data),
            encoding_options,
            empty: false,
        }
    }

    /// Builds the envelope from an [`EncodedPayload`].
    #[must_use]
    pub fn from_encoded_payload(encoded: &EncodedPayload) -> Self {
        Self::from_data(&encoded.payload, encoded.encoding_options.clone())
    }

    /// Decodes the base64 payload.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Base64`] when `b64payload` is not valid base64.
    pub fn get_payload(&self) -> Result<Vec<u8>, EncodingError> {
        B64.decode(&self.b64payload)
            .map_err(|e| EncodingError::Base64(e.to_string()))
    }

    /// Attaches a workflow context, producing an [`EncodedPayload`].
    ///
    /// # Errors
    ///
    /// [`EncodingError::Base64`] when `b64payload` is not valid base64.
    pub fn to_encoded_payload(
        &self,
        context: WorkflowContext,
    ) -> Result<EncodedPayload, EncodingError> {
        Ok(EncodedPayload {
            context,
            encoding_options: self.encoding_options.clone(),
            payload: self.get_payload()?,
        })
    }
}

/// The wire envelope of a workflow result (`NetworkEncodedResult`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkEncodedResult {
    /// The base64-encoded payload.
    pub b64payload: String,
    /// The applied transforms, in application order.
    #[serde(default)]
    pub encoding_options: Vec<EncodedPayloadOption>,
}

impl NetworkEncodedResult {
    /// Builds the envelope from an [`EncodedPayload`].
    #[must_use]
    pub fn from_encoded_payload(encoded: &EncodedPayload) -> Self {
        Self {
            b64payload: B64.encode(&encoded.payload),
            encoding_options: encoded.encoding_options.clone(),
        }
    }

    /// Decodes the base64 payload.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Base64`] when `b64payload` is not valid base64.
    pub fn get_payload(&self) -> Result<Vec<u8>, EncodingError> {
        B64.decode(&self.b64payload)
            .map_err(|e| EncodingError::Base64(e.to_string()))
    }
}

/// The compression algorithm configuration, discriminated by the
/// `algorithm` key (`AlgorithmConfig` / `ZstdCompressionConfig`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "algorithm", rename_all = "lowercase")]
pub enum AlgorithmConfig {
    /// `gzip` (DEFLATE via flate2); `level` 0..=9, default 6.
    Gzip {
        /// The compression level.
        #[serde(default = "default_gzip_level")]
        level: u32,
    },
    /// `zstd`; `level` 1..=22, default 3 (as in client-python).
    Zstd {
        /// The compression level.
        #[serde(default = "default_zstd_level")]
        level: u32,
    },
}

/// The default gzip level.
fn default_gzip_level() -> u32 {
    6
}

/// The default zstd level (client-python `ZstdCompressionConfig`).
fn default_zstd_level() -> u32 {
    3
}

/// The default transform threshold.
fn default_min_size_bytes() -> u64 {
    DEFAULT_MIN_SIZE_BYTES
}

/// The default compression algorithm (zstd level 3).
fn default_algorithm_config() -> AlgorithmConfig {
    AlgorithmConfig::Zstd {
        level: default_zstd_level(),
    }
}

/// The msgpack envelope of a compressed payload
/// (`CompressedPayloadData`): the algorithm config is stored with the
/// payload so decoding is config-independent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompressedPayloadData {
    /// The algorithm the payload was compressed with.
    pub compression: AlgorithmConfig,
    /// The compressed bytes (msgpack bin).
    #[serde(with = "serde_bytes")]
    pub payload: Vec<u8>,
}

impl CompressedPayloadData {
    /// Serialises the envelope as msgpack, matching
    /// `CompressedPayloadData.to_msgpack` (`use_bin_type=True`).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Msgpack`] when serialisation fails.
    pub fn to_msgpack(&self) -> Result<Vec<u8>, EncodingError> {
        rmp_serde::to_vec(self).map_err(|e| EncodingError::Msgpack(e.to_string()))
    }

    /// Parses a msgpack envelope, matching `from_msgpack`.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Msgpack`] when the bytes are not a valid
    /// envelope.
    pub fn from_msgpack(data: &[u8]) -> Result<Self, EncodingError> {
        rmp_serde::from_slice(data).map_err(|e| EncodingError::Msgpack(e.to_string()))
    }
}

/// A payload compressor (`Compressor` in client-python).
pub trait Compressor: Send + Sync {
    /// The algorithm config stored with the compressed payload.
    fn algorithm_config(&self) -> AlgorithmConfig;
    /// Compresses `data`.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Compression`] when the codec fails.
    fn compress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError>;
    /// Decompresses `data`.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Compression`] when the codec fails.
    fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError>;
}

/// The `gzip` compressor (flate2).
#[derive(Clone, Debug)]
pub struct GzipCompressor {
    level: u32,
}

impl GzipCompressor {
    /// A compressor at `level` (0..=9).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Config`] when `level` > 9.
    pub fn new(level: u32) -> Result<Self, EncodingError> {
        if level > 9 {
            return Err(EncodingError::Config(format!(
                "gzip level {level} out of range 0..=9"
            )));
        }
        Ok(Self { level })
    }
}

impl Compressor for GzipCompressor {
    fn algorithm_config(&self) -> AlgorithmConfig {
        AlgorithmConfig::Gzip { level: self.level }
    }

    fn compress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError> {
        use std::io::Write;
        let mut encoder =
            flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(self.level));
        encoder
            .write_all(data)
            .map_err(|e| EncodingError::Compression(e.to_string()))?;
        encoder
            .finish()
            .map_err(|e| EncodingError::Compression(e.to_string()))
    }

    fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError> {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(data)
            .read_to_end(&mut out)
            .map_err(|e| EncodingError::Compression(e.to_string()))?;
        Ok(out)
    }
}

/// The `zstd` compressor.
#[derive(Clone, Debug)]
pub struct ZstdCompressor {
    level: i32,
}

impl ZstdCompressor {
    /// A compressor at `level` (1..=22).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Config`] when `level` is out of range.
    pub fn new(level: u32) -> Result<Self, EncodingError> {
        if !(1..=22).contains(&level) {
            return Err(EncodingError::Config(format!(
                "zstd level {level} out of range 1..=22"
            )));
        }
        Ok(Self {
            level: i32::try_from(level).map_err(|e| EncodingError::Config(e.to_string()))?,
        })
    }
}

impl Compressor for ZstdCompressor {
    fn algorithm_config(&self) -> AlgorithmConfig {
        AlgorithmConfig::Zstd {
            level: u32::try_from(self.level).unwrap_or(default_zstd_level()),
        }
    }

    fn compress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError> {
        zstd::stream::encode_all(data, self.level)
            .map_err(|e| EncodingError::Compression(e.to_string()))
    }

    fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError> {
        zstd::stream::decode_all(data).map_err(|e| EncodingError::Compression(e.to_string()))
    }
}

/// Builds the compressor for an [`AlgorithmConfig`]
/// (`compressor_from_config`).
///
/// # Errors
///
/// [`EncodingError::Config`] when the level is out of range.
pub fn compressor_from_config(
    config: &AlgorithmConfig,
) -> Result<Box<dyn Compressor>, EncodingError> {
    match config {
        AlgorithmConfig::Gzip { level } => Ok(Box::new(GzipCompressor::new(*level)?)),
        AlgorithmConfig::Zstd { level } => Ok(Box::new(ZstdCompressor::new(*level)?)),
    }
}

/// The blob storage provider (`StorageProvider`). The cloud adapters
/// live in [`storage`] behind the `s3` / `gcs` / `azure` features;
/// otherwise plug your own [`BlobStorage`] implementation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageProvider {
    /// Azure Blob Storage.
    Azure,
    /// Google Cloud Storage.
    Gcs,
    /// AWS S3 (the client-python default).
    #[default]
    S3,
}

/// The blob storage configuration (`BlobStorageConfig`). The provider
/// tag, key prefix and the per-provider settings are modelled here, as
/// in client-python; [`storage::get_blob_storage`] turns a config into a
/// cloud [`BlobStorage`] implementation (features `s3` / `gcs` /
/// `azure`), otherwise plug your own implementation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobStorageConfig {
    /// The storage provider.
    #[serde(default)]
    pub storage_provider: StorageProvider,
    /// An optional key prefix prepended to every blob key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Azure: the container name (required for Azure).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_name: Option<String>,
    /// Azure: the connection string (mutually exclusive with
    /// `azure_storage_account_url`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azure_connection_string: Option<String>,
    /// Azure: the storage account URL (mutually exclusive with
    /// `azure_connection_string`); with it, a bearer token is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azure_storage_account_url: Option<String>,
    /// GCS: the bucket id (required for GCS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_id: Option<String>,
    /// GCS: a custom API root (emulator); defaults to
    /// `https://storage.googleapis.com`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_root: Option<String>,
    /// S3: the bucket name (required for S3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_name: Option<String>,
    /// S3: the region name (defaults to `us-east-1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_name: Option<String>,
    /// S3: a custom endpoint URL (e.g. `MinIO`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_url: Option<String>,
    /// S3: the access key id (falls back to `AWS_ACCESS_KEY_ID`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_access_key_id: Option<String>,
    /// S3: the secret access key (falls back to `AWS_SECRET_ACCESS_KEY`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aws_secret_access_key: Option<String>,
}

/// The offloading configuration (`PayloadOffloadingConfig`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayloadOffloadingConfig {
    /// The storage configuration; required when offloading is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_config: Option<BlobStorageConfig>,
    /// Payloads smaller than this are not offloaded.
    #[serde(default = "default_min_size_bytes")]
    pub min_size_bytes: u64,
}

/// The compression configuration (`PayloadCompressionConfig`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayloadCompressionConfig {
    /// Payloads smaller than this are not compressed.
    #[serde(default = "default_min_size_bytes")]
    pub min_size_bytes: u64,
    /// The algorithm and level.
    #[serde(default = "default_algorithm_config")]
    pub algorithm_config: AlgorithmConfig,
}

impl Default for PayloadCompressionConfig {
    fn default() -> Self {
        Self {
            min_size_bytes: DEFAULT_MIN_SIZE_BYTES,
            algorithm_config: default_algorithm_config(),
        }
    }
}

/// The workflow encoding configuration (`WorkflowEncodingConfig`).
/// Payload encryption is intentionally not modelled.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowEncodingConfig {
    /// The offloading configuration, if enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_offloading: Option<PayloadOffloadingConfig>,
    /// The compression configuration, if enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_compression: Option<PayloadCompressionConfig>,
}

/// Properties of a stored blob, as returned by
/// [`BlobStorage::get_blob_properties`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlobProperties {
    /// The blob size in bytes, when the storage reports it.
    pub size: Option<u64>,
    /// Any other provider-specific properties.
    pub extra: Map<String, Value>,
}

/// A pluggable blob storage backend (`BlobStorage` in
/// `extra/workflows/encoding/storage/blob_storage.py`). Object-safe:
/// methods return boxed futures, so an `Arc<dyn BlobStorage>` works.
pub trait BlobStorage: Send + Sync {
    /// Uploads a blob and returns its URL.
    ///
    /// # Errors
    ///
    /// Any storage failure.
    fn upload_blob<'a>(
        &'a self,
        key: &'a str,
        content: &'a [u8],
    ) -> BoxFuture<'a, Result<String, EncodingError>>;

    /// Downloads a blob.
    ///
    /// # Errors
    ///
    /// [`EncodingError::BlobNotFound`] when the key does not exist, or
    /// any other storage failure.
    fn get_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Vec<u8>, EncodingError>>;

    /// Gets the properties of a blob; `Ok(None)` when it does not exist.
    ///
    /// # Errors
    ///
    /// Any storage failure.
    fn get_blob_properties<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<BlobProperties>, EncodingError>>;

    /// Deletes a blob.
    ///
    /// # Errors
    ///
    /// Any storage failure.
    fn delete_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), EncodingError>>;

    /// Whether the blob exists.
    ///
    /// # Errors
    ///
    /// Any storage failure.
    fn blob_exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool, EncodingError>>;
}

/// The JSON envelope carried by an offloaded payload
/// (`OffloadedPayloadData`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OffloadedPayloadData {
    /// The blob key the payload was offloaded to.
    pub key: String,
}

/// Percent-encodes one path segment with `safe=""` (urllib `quote`):
/// everything but `A-Za-z0-9_.-~` is encoded.
pub(crate) fn quote_segment(segment: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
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
    out
}

/// Lowercase hex of a digest, as in `hashlib.sha256(data).hexdigest()`.
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(b"0123456789abcdef"[usize::from(byte >> 4)]));
        out.push(char::from(b"0123456789abcdef"[usize::from(byte & 0x0F)]));
    }
    out
}

/// The payload encoder (`PayloadEncoder`): compression plus blob
/// storage offloading of `wf_v1` payloads.
pub struct PayloadEncoder {
    compression: Option<PayloadCompressionConfig>,
    compressor: Option<Box<dyn Compressor>>,
    offloading: Option<PayloadOffloadingConfig>,
    storage: Option<Arc<dyn BlobStorage>>,
}

impl PayloadEncoder {
    /// The blob key prefix (`temporal-payload`).
    pub const BLOB_STORAGE_KEY_PREFIX: &'static str = "temporal-payload";

    /// Builds an encoder without blob storage (compression only).
    ///
    /// # Errors
    ///
    /// [`EncodingError::Config`] when the compression level is invalid.
    pub fn new(config: WorkflowEncodingConfig) -> Result<Self, EncodingError> {
        Self::build(config, None)
    }

    /// Builds an encoder with a pluggable blob storage backend.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Config`] when the compression level is invalid.
    pub fn with_storage(
        config: WorkflowEncodingConfig,
        storage: Arc<dyn BlobStorage>,
    ) -> Result<Self, EncodingError> {
        Self::build(config, Some(storage))
    }

    fn build(
        config: WorkflowEncodingConfig,
        storage: Option<Arc<dyn BlobStorage>>,
    ) -> Result<Self, EncodingError> {
        let compressor = config
            .payload_compression
            .as_ref()
            .map(|c| compressor_from_config(&c.algorithm_config))
            .transpose()?;
        Ok(Self {
            compression: config.payload_compression,
            compressor,
            offloading: config.payload_offloading,
            storage,
        })
    }

    /// The blob key prefix of a context:
    /// `temporal-payload/{namespace}/{execution_id}` (both quoted).
    #[must_use]
    pub fn blob_storage_key_prefix(context: &WorkflowContext) -> String {
        format!(
            "{}/{}/{}",
            Self::BLOB_STORAGE_KEY_PREFIX,
            quote_segment(&context.namespace),
            quote_segment(&context.execution_id)
        )
    }

    /// Compresses `data` when compression is enabled, the payload meets
    /// the threshold and compression actually shrinks it. Returns the
    /// bytes and whether the `compressed` option applies.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Compression`] / [`EncodingError::Msgpack`] on
    /// codec failure.
    pub fn compress(&self, data: &[u8]) -> Result<(Vec<u8>, bool), EncodingError> {
        let Some(config) = &self.compression else {
            return Ok((data.to_vec(), false));
        };
        if u64::try_from(data.len()).unwrap_or(u64::MAX) < config.min_size_bytes {
            return Ok((data.to_vec(), false));
        }
        let Some(compressor) = &self.compressor else {
            return Err(EncodingError::Config(
                "compression is enabled but no compressor was built".to_owned(),
            ));
        };
        let compressed = compressor.compress(data)?;
        if compressed.len() >= data.len() {
            return Ok((data.to_vec(), false));
        }
        let envelope = CompressedPayloadData {
            compression: compressor.algorithm_config(),
            payload: compressed,
        };
        Ok((envelope.to_msgpack()?, true))
    }

    /// Decompresses a msgpack `CompressedPayloadData` envelope.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Msgpack`] / [`EncodingError::Compression`] on
    /// codec failure.
    pub fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, EncodingError> {
        let envelope = CompressedPayloadData::from_msgpack(data)?;
        let compressor = compressor_from_config(&envelope.compression)?;
        compressor.decompress(&envelope.payload)
    }

    /// Offloads `data` to the blob storage when offloading is enabled
    /// and the payload meets the threshold (or `force`). Returns the
    /// bytes and whether the `offloaded` option applies. Without a
    /// context the payload is returned unchanged, as in client-python.
    ///
    /// # Errors
    ///
    /// [`EncodingError::Offloading`] when no storage is configured, or
    /// on any storage failure.
    pub async fn handle_offloading(
        &self,
        data: Vec<u8>,
        context: Option<&WorkflowContext>,
        force: bool,
    ) -> Result<(Vec<u8>, bool), EncodingError> {
        let Some(config) = &self.offloading else {
            return Ok((data, false));
        };
        if !force && u64::try_from(data.len()).unwrap_or(u64::MAX) < config.min_size_bytes {
            return Ok((data, false));
        }
        let Some(storage) = &self.storage else {
            return Err(EncodingError::Offloading(
                "payload offloading is configured but no blob storage is set".to_owned(),
            ));
        };
        let Some(context) = context else {
            return Ok((data, false));
        };
        let digest = Sha256::digest(&data);
        let blob_key = format!("sha256:{}", hex_lower(&digest));
        let payload_key = format!("{}/{blob_key}", Self::blob_storage_key_prefix(context));
        let exists = match storage.get_blob_properties(&payload_key).await {
            Ok(properties) => properties.is_some(),
            Err(EncodingError::BlobNotFound { .. }) => false,
            Err(err) => return Err(err),
        };
        if !exists {
            storage.upload_blob(&payload_key, &data).await?;
        }
        let envelope = serde_json::to_vec(&OffloadedPayloadData { key: payload_key })
            .map_err(|e| EncodingError::Json(e.to_string()))?;
        Ok((envelope, true))
    }

    /// Encodes payload content: compress, then offload. The returned
    /// option list is in application order; [`Self::decode_payload_content`]
    /// reverses it.
    ///
    /// # Errors
    ///
    /// Any [`EncodingError`] of the transforms.
    pub async fn encode_payload_content(
        &self,
        data: &[u8],
        context: Option<&WorkflowContext>,
        allow_offloading: bool,
        force_offload: bool,
    ) -> Result<(Vec<u8>, Vec<EncodedPayloadOption>), EncodingError> {
        let mut options = Vec::new();
        let (data, compressed) = self.compress(data)?;
        if compressed {
            options.push(EncodedPayloadOption::Compressed);
        }
        let mut data = data;
        if allow_offloading && self.offloading.is_some() {
            let (offloaded_data, offloaded) =
                self.handle_offloading(data, context, force_offload).await?;
            data = offloaded_data;
            if offloaded {
                options.push(EncodedPayloadOption::Offloaded);
            }
        }
        Ok((data, options))
    }

    /// Decodes payload content by reversing the `encoding_options`
    /// wire list.
    ///
    /// # Errors
    ///
    /// Any [`EncodingError`] of the transforms;
    /// [`EncodingError::Config`] for encryption options (unsupported).
    pub async fn decode_payload_content(
        &self,
        mut data: Vec<u8>,
        encoding_options: &[EncodedPayloadOption],
    ) -> Result<Vec<u8>, EncodingError> {
        for option in encoding_options.iter().rev() {
            match option {
                EncodedPayloadOption::Compressed => {
                    data = self.decompress(&data)?;
                }
                EncodedPayloadOption::Offloaded => {
                    let Some(storage) = &self.storage else {
                        return Err(EncodingError::Offloading(
                            "payload offloading is not enabled but an offloaded payload was received"
                                .to_owned(),
                        ));
                    };
                    let envelope: OffloadedPayloadData = serde_json::from_slice(&data)
                        .map_err(|e| EncodingError::Json(e.to_string()))?;
                    data = storage.get_blob(&envelope.key).await?;
                }
                EncodedPayloadOption::Encrypted | EncodedPayloadOption::EncryptedPartial => {
                    return Err(EncodingError::Config(
                        "payload encryption is not supported by this crate".to_owned(),
                    ));
                }
            }
        }
        Ok(data)
    }

    /// Encodes a workflow input as a [`NetworkEncodedInput`]
    /// (`encode_network_input`): the JSON bytes of `data` (or `null`)
    /// through [`Self::encode_payload_content`].
    ///
    /// # Errors
    ///
    /// Any [`EncodingError`] of the transforms.
    pub async fn encode_network_input(
        &self,
        data: Option<&Value>,
        context: &WorkflowContext,
    ) -> Result<NetworkEncodedInput, EncodingError> {
        let json = serde_json::to_vec(&data.cloned().unwrap_or(Value::Null))
            .map_err(|e| EncodingError::Json(e.to_string()))?;
        let (encoded, options) = self
            .encode_payload_content(&json, Some(context), true, false)
            .await?;
        Ok(NetworkEncodedInput::from_data(&encoded, options))
    }

    /// Decodes a network result (`decode_network_result`): a
    /// `NetworkEncodedResult` envelope is decoded and parsed as JSON;
    /// any other value is returned unchanged.
    ///
    /// # Errors
    ///
    /// Any [`EncodingError`] of the transforms.
    pub async fn decode_network_result(&self, data: &Value) -> Result<Value, EncodingError> {
        let Ok(network) = serde_json::from_value::<NetworkEncodedResult>(data.clone()) else {
            tracing::warn!("network result is not a NetworkEncodedResult");
            return Ok(data.clone());
        };
        let bytes = network.get_payload()?;
        let decoded = self
            .decode_payload_content(bytes, &network.encoding_options)
            .await?;
        if let Ok(value) = serde_json::from_slice::<Value>(&decoded) {
            Ok(value)
        } else {
            tracing::warn!("payload is not valid json");
            Ok(Value::String(
                String::from_utf8_lossy(&decoded).into_owned(),
            ))
        }
    }
}
