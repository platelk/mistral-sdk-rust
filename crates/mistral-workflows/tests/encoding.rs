//! Tests for the payload encoding module (`wf_v1` compression +
//! blob-storage offloading), mirroring
//! `mistralai/extra/tests/` for `extra/workflows/encoding/`.
//!
//! Deterministic: pure codecs plus an in-memory `BlobStorage`; no
//! network, no sleeps.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::collections::HashMap;
use std::sync::Mutex;

use mistral_workflows::encoding::{
    AlgorithmConfig, BlobProperties, BlobStorage, BlobStorageConfig, BoxFuture,
    CompressedPayloadData, EncodedPayloadOption, EncodingError, NetworkEncodedInput,
    NetworkEncodedResult, PayloadCompressionConfig, PayloadEncoder, PayloadOffloadingConfig,
    WorkflowContext, WorkflowEncodingConfig, ZstdCompressor,
};
use serde_json::{Map, Value, json};

struct MemStorage {
    blobs: Mutex<HashMap<String, Vec<u8>>>,
    uploads: Mutex<usize>,
}

impl MemStorage {
    fn new() -> Self {
        Self {
            blobs: Mutex::new(HashMap::new()),
            uploads: Mutex::new(0),
        }
    }

    fn upload_count(&self) -> usize {
        *self.uploads.lock().unwrap()
    }
}

impl BlobStorage for MemStorage {
    fn upload_blob<'a>(
        &'a self,
        key: &'a str,
        content: &'a [u8],
    ) -> BoxFuture<'a, Result<String, EncodingError>> {
        Box::pin(async move {
            self.blobs
                .lock()
                .unwrap()
                .insert(key.to_owned(), content.to_vec());
            *self.uploads.lock().unwrap() += 1;
            Ok(format!("mem://{key}"))
        })
    }

    fn get_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Vec<u8>, EncodingError>> {
        Box::pin(async move {
            self.blobs.lock().unwrap().get(key).cloned().ok_or_else(|| {
                EncodingError::BlobNotFound {
                    key: key.to_owned(),
                }
            })
        })
    }

    fn get_blob_properties<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<BlobProperties>, EncodingError>> {
        Box::pin(async move {
            Ok(self
                .blobs
                .lock()
                .unwrap()
                .get(key)
                .map(|blob| BlobProperties {
                    size: Some(u64::try_from(blob.len()).unwrap()),
                    extra: Map::new(),
                }))
        })
    }

    fn delete_blob<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), EncodingError>> {
        Box::pin(async move {
            self.blobs.lock().unwrap().remove(key);
            Ok(())
        })
    }

    fn blob_exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool, EncodingError>> {
        Box::pin(async move { Ok(self.blobs.lock().unwrap().contains_key(key)) })
    }
}

fn context() -> WorkflowContext {
    WorkflowContext {
        namespace: "my ns".to_owned(),
        execution_id: "e/1".to_owned(),
        parent_workflow_exec_id: None,
        root_workflow_exec_id: Some("root-1".to_owned()),
        execution_token: None,
    }
}

fn compression_config(algorithm: AlgorithmConfig, min_size_bytes: u64) -> WorkflowEncodingConfig {
    WorkflowEncodingConfig {
        payload_compression: Some(PayloadCompressionConfig {
            min_size_bytes,
            algorithm_config: algorithm,
        }),
        payload_offloading: None,
    }
}

fn sample_data() -> Vec<u8> {
    // Large and repetitive so gzip/zstd actually shrink it (the encoder
    // only compresses when the result is smaller than the input).
    let items: Vec<&str> = vec!["alpha-beta-gamma-delta-epsilon-zeta-eta-theta"; 200];
    let value = json!({"items": items, "n": 42});
    serde_json::to_vec(&value).unwrap()
}

#[tokio::test]
async fn gzip_round_trip_through_the_msgpack_envelope() {
    let encoder =
        PayloadEncoder::new(compression_config(AlgorithmConfig::Gzip { level: 6 }, 0)).unwrap();
    let data = sample_data();
    let (encoded, options) = encoder
        .encode_payload_content(&data, None, false, false)
        .await
        .unwrap();
    assert_eq!(options, vec![EncodedPayloadOption::Compressed]);
    assert!(encoded.len() < data.len());

    let envelope = CompressedPayloadData::from_msgpack(&encoded).unwrap();
    assert_eq!(envelope.compression, AlgorithmConfig::Gzip { level: 6 });

    let decoded = encoder
        .decode_payload_content(encoded, &options)
        .await
        .unwrap();
    assert_eq!(decoded, data);
}

#[tokio::test]
async fn zstd_round_trip_and_wire_config_shape() {
    let encoder =
        PayloadEncoder::new(compression_config(AlgorithmConfig::Zstd { level: 3 }, 0)).unwrap();
    // The algorithm config serialises exactly like client-python's
    // ZstdCompressionConfig: {"algorithm": "zstd", "level": 3}.
    assert_eq!(
        serde_json::to_value(AlgorithmConfig::Zstd { level: 3 }).unwrap(),
        json!({"algorithm": "zstd", "level": 3})
    );
    let data = sample_data();
    let (encoded, options) = encoder
        .encode_payload_content(&data, None, false, false)
        .await
        .unwrap();
    assert_eq!(options, vec![EncodedPayloadOption::Compressed]);
    let decoded = encoder
        .decode_payload_content(encoded, &options)
        .await
        .unwrap();
    assert_eq!(decoded, data);
}

#[tokio::test]
async fn below_the_threshold_is_not_compressed() {
    let encoder = PayloadEncoder::new(compression_config(
        AlgorithmConfig::Zstd { level: 3 },
        1024 * 1024,
    ))
    .unwrap();
    let data = sample_data();
    let (encoded, options) = encoder
        .encode_payload_content(&data, None, false, false)
        .await
        .unwrap();
    assert!(options.is_empty());
    assert_eq!(encoded, data);
}

#[tokio::test]
async fn offload_round_trip_with_in_memory_storage() {
    let storage = std::sync::Arc::new(MemStorage::new());
    let config = WorkflowEncodingConfig {
        payload_compression: None,
        payload_offloading: Some(PayloadOffloadingConfig {
            storage_config: Some(BlobStorageConfig::default()),
            min_size_bytes: 0,
        }),
    };
    let encoder = PayloadEncoder::with_storage(config, storage.clone()).unwrap();
    let data = sample_data();
    let (encoded, options) = encoder
        .encode_payload_content(&data, Some(&context()), true, false)
        .await
        .unwrap();
    assert_eq!(options, vec![EncodedPayloadOption::Offloaded]);

    // The envelope is the OffloadedPayloadData JSON with the quoted,
    // content-hashed key.
    let envelope: Value = serde_json::from_slice(&encoded).unwrap();
    let key = envelope["key"].as_str().unwrap();
    assert!(key.starts_with("temporal-payload/my%20ns/e%2F1/sha256:"));
    assert_eq!(key.rsplit("sha256:").next().unwrap().len(), 64);

    // Encoding the same content again does not re-upload (idempotent key).
    let (encoded2, _) = encoder
        .encode_payload_content(&data, Some(&context()), true, false)
        .await
        .unwrap();
    assert_eq!(encoded2, encoded);
    assert_eq!(storage.upload_count(), 1);

    let decoded = encoder
        .decode_payload_content(encoded, &options)
        .await
        .unwrap();
    assert_eq!(decoded, data);
}

#[tokio::test]
async fn compress_then_offload_in_order_and_reversed_on_decode() {
    let storage = std::sync::Arc::new(MemStorage::new());
    let config = WorkflowEncodingConfig {
        payload_compression: Some(PayloadCompressionConfig {
            min_size_bytes: 0,
            algorithm_config: AlgorithmConfig::Zstd { level: 5 },
        }),
        payload_offloading: Some(PayloadOffloadingConfig {
            storage_config: Some(BlobStorageConfig::default()),
            min_size_bytes: 0,
        }),
    };
    let encoder = PayloadEncoder::with_storage(config, storage).unwrap();
    let data = sample_data();
    let (encoded, options) = encoder
        .encode_payload_content(&data, Some(&context()), true, false)
        .await
        .unwrap();
    assert_eq!(
        options,
        vec![
            EncodedPayloadOption::Compressed,
            EncodedPayloadOption::Offloaded
        ]
    );
    let decoded = encoder
        .decode_payload_content(encoded, &options)
        .await
        .unwrap();
    assert_eq!(decoded, data);
}

#[tokio::test]
async fn network_input_and_result_round_trip() {
    let encoder =
        PayloadEncoder::new(compression_config(AlgorithmConfig::Gzip { level: 1 }, 0)).unwrap();
    let input: Value = serde_json::from_slice(&sample_data()).unwrap();
    let network = encoder
        .encode_network_input(Some(&input), &context())
        .await
        .unwrap();
    assert_eq!(
        network.encoding_options,
        vec![EncodedPayloadOption::Compressed]
    );
    assert!(!network.empty);
    // The wire envelope carries base64 + the option list.
    let wire = serde_json::to_value(&network).unwrap();
    assert_eq!(wire["encoding_options"], json!(["compressed"]));
    assert!(!wire["b64payload"].as_str().unwrap().is_empty());

    let payload = network.to_encoded_payload(context()).unwrap();
    let result = NetworkEncodedResult::from_encoded_payload(&payload);
    let decoded = encoder
        .decode_network_result(&serde_json::to_value(&result).unwrap())
        .await
        .unwrap();
    assert_eq!(decoded, input);

    // A non-envelope value passes through unchanged.
    let other = json!({"plain": true});
    let decoded = encoder.decode_network_result(&other).await.unwrap();
    assert_eq!(decoded, other);
}

#[test]
fn encoded_payload_option_wire_strings_match_client_python() {
    assert_eq!(
        serde_json::to_value(EncodedPayloadOption::Offloaded).unwrap(),
        json!("offloaded")
    );
    assert_eq!(
        serde_json::to_value(EncodedPayloadOption::Encrypted).unwrap(),
        json!("encrypted")
    );
    assert_eq!(
        serde_json::to_value(EncodedPayloadOption::EncryptedPartial).unwrap(),
        json!("encrypted-partial")
    );
    assert_eq!(
        serde_json::to_value(EncodedPayloadOption::Compressed).unwrap(),
        json!("compressed")
    );
}

#[tokio::test]
async fn encryption_options_are_rejected_as_unsupported() {
    let encoder = PayloadEncoder::new(WorkflowEncodingConfig::default()).unwrap();
    let err = encoder
        .decode_payload_content(b"x".to_vec(), &[EncodedPayloadOption::Encrypted])
        .await
        .unwrap_err();
    assert!(matches!(err, EncodingError::Config(_)));
}

#[test]
fn invalid_levels_are_rejected() {
    assert!(ZstdCompressor::new(0).is_err());
    assert!(ZstdCompressor::new(23).is_err());
    assert!(ZstdCompressor::new(22).is_ok());
}

#[test]
fn network_encoded_input_base64_round_trip() {
    let input = NetworkEncodedInput::from_data(b"hello", vec![]);
    assert_eq!(input.b64payload, "aGVsbG8=");
    assert_eq!(input.get_payload().unwrap(), b"hello");
}
