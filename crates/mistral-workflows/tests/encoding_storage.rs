//! Contract tests for the cloud blob-storage adapters
//! (`encoding::storage`, W3-4), mirroring client-python
//! `extra/tests/test_workflow_gcs_blob_storage.py` and the
//! `_s3.py` / `_gcs.py` / `_azure.py` adapters: every adapter runs
//! against an in-memory `StubServer` standing in for the provider.
//!
//! Deterministic: no network, no sleeps, no wall-clock assertions
//! (signing headers are checked for shape, not exact timestamps).
#![cfg(any(feature = "s3", feature = "gcs", feature = "azure"))]
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use mistral_test_support::{Reply, StubServer};
use mistral_workflows::encoding::storage::get_blob_storage;
use mistral_workflows::encoding::{BlobStorage, BlobStorageConfig, EncodingError, StorageProvider};
use serde_json::json;

#[cfg(feature = "s3")]
mod s3_tests {
    use super::*;
    use mistral_workflows::encoding::storage::s3::{S3BlobStorage, default_endpoint};
    use sha2::{Digest, Sha256};

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        let digest = Sha256::digest(bytes);
        digest.iter().fold(String::new(), |mut acc, b| {
            let _ = write!(acc, "{b:02x}");
            acc
        })
    }

    fn storage(base: &str, prefix: Option<&str>) -> S3BlobStorage {
        S3BlobStorage::new(
            "bkt",
            prefix.map(str::to_owned),
            Some("eu-west-1".to_owned()),
            Some(base.to_owned()),
            Some("AKIDEXAMPLE".to_owned()),
            Some("wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".to_owned()),
            None,
        )
        .unwrap()
    }

    #[test]
    fn default_endpoints() {
        assert_eq!(default_endpoint(None), "https://s3.us-east-1.amazonaws.com");
        assert_eq!(
            default_endpoint(Some("eu-west-1")),
            "https://s3.eu-west-1.amazonaws.com"
        );
    }

    #[tokio::test]
    async fn upload_puts_body_and_returns_raw_url() {
        let stub = StubServer::start(vec![Reply::bytes(200, Vec::new())]).await;
        let s = storage(&stub.base_url(), None);
        let url = s.upload_blob("dir/key", b"hello").await.unwrap();
        assert_eq!(url, format!("{}/bkt/dir/key", stub.base_url()));
        let req = &stub.requests()[0];
        assert_eq!(req.method, "PUT");
        assert_eq!(req.path, "/bkt/dir/key");
        assert_eq!(req.body_raw, b"hello");
        let auth = req.header("authorization").unwrap();
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/"));
        assert!(auth.contains("/eu-west-1/s3/aws4_request"));
        assert!(auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"));
        let sig = auth.rsplit("Signature=").next().unwrap();
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(req.header("x-amz-content-sha256").unwrap(), hex(b"hello"));
        assert!(req.header("x-amz-date").unwrap().ends_with('Z'));
    }

    #[tokio::test]
    async fn prefix_is_prepended_once() {
        let stub = StubServer::start(vec![
            Reply::bytes(200, Vec::new()),
            Reply::bytes(200, Vec::new()),
        ])
        .await;
        let s = storage(&stub.base_url(), Some("pfx"));
        s.upload_blob("k", b"a").await.unwrap();
        s.upload_blob("pfx/k2", b"b").await.unwrap();
        let reqs = stub.requests();
        assert_eq!(reqs[0].path, "/bkt/pfx/k");
        assert_eq!(reqs[1].path, "/bkt/pfx/k2");
    }

    #[tokio::test]
    async fn special_chars_are_percent_encoded_per_segment() {
        let stub = StubServer::start(vec![Reply::bytes(200, Vec::new())]).await;
        let s = storage(&stub.base_url(), None);
        s.upload_blob("a b/c&d", b"x").await.unwrap();
        assert_eq!(stub.requests()[0].path, "/bkt/a%20b/c%26d");
    }

    #[tokio::test]
    async fn unsigned_when_no_credentials() {
        let stub = StubServer::start(vec![Reply::bytes(200, Vec::new())]).await;
        let s =
            S3BlobStorage::new("bkt", None, None, Some(stub.base_url()), None, None, None).unwrap();
        s.upload_blob("k", b"x").await.unwrap();
        assert!(stub.requests()[0].header("authorization").is_none());
    }

    #[tokio::test]
    async fn get_downloads_and_maps_404_to_blob_not_found() {
        let stub = StubServer::start(vec![
            Reply::bytes(200, b"data".to_vec()),
            Reply::bytes(404, b"<Error><Code>NoSuchKey</Code></Error>".to_vec()),
        ])
        .await;
        let s = storage(&stub.base_url(), None);
        assert_eq!(s.get_blob("k").await.unwrap(), b"data");
        assert_eq!(stub.requests()[0].path, "/bkt/k");
        let err = s.get_blob("missing").await.unwrap_err();
        assert!(matches!(err, EncodingError::BlobNotFound { .. }));
    }

    #[tokio::test]
    async fn properties_head_and_exists() {
        let stub = StubServer::start(vec![
            Reply::bytes(200, b"hello".to_vec())
                .with_header("Last-Modified", "Wed, 11 Dec 2026 00:00:00 GMT"),
            Reply::bytes(404, Vec::new()),
            Reply::bytes(200, Vec::new()),
            Reply::bytes(404, Vec::new()),
        ])
        .await;
        let s = storage(&stub.base_url(), None);
        let props = s.get_blob_properties("k").await.unwrap().unwrap();
        assert_eq!(props.size, Some(5));
        assert_eq!(
            props.extra.get("last_modified").and_then(|v| v.as_str()),
            Some("Wed, 11 Dec 2026 00:00:00 GMT")
        );
        assert!(s.get_blob_properties("missing").await.unwrap().is_none());
        assert!(s.blob_exists("k").await.unwrap());
        assert!(!s.blob_exists("missing").await.unwrap());
        assert_eq!(stub.requests()[0].method, "HEAD");
    }

    #[tokio::test]
    async fn delete_and_error_status() {
        let stub = StubServer::start(vec![
            Reply::bytes(204, Vec::new()),
            Reply::bytes(500, b"boom".to_vec()),
        ])
        .await;
        let s = storage(&stub.base_url(), None);
        s.delete_blob("k").await.unwrap();
        assert_eq!(stub.requests()[0].method, "DELETE");
        let err = s.delete_blob("k").await.unwrap_err();
        assert!(matches!(err, EncodingError::Offloading(_)));
        assert!(err.to_string().contains("HTTP 500"));
    }
}

#[cfg(feature = "gcs")]
mod gcs_tests {
    use super::*;
    use mistral_workflows::encoding::storage::gcs::{DEFAULT_API_ROOT, GcsBlobStorage};

    fn storage(base: &str, token: Option<&str>) -> GcsBlobStorage {
        GcsBlobStorage::new(
            "payloads",
            None,
            Some(base.to_owned()),
            token.map(str::to_owned),
        )
        .unwrap()
    }

    #[test]
    fn default_api_root() {
        let s = GcsBlobStorage::new("payloads", None, None, None).unwrap();
        assert_eq!(s.api_root(), DEFAULT_API_ROOT);
    }

    #[tokio::test]
    async fn upload_posts_media_and_returns_self_link() {
        let stub = StubServer::start(vec![Reply::json(
            200,
            json!({"name": "k", "selfLink": "https://storage.googleapis.com/storage/v1/b/payloads/o/k"}),
        )])
        .await;
        let s = storage(&stub.base_url(), Some("tok"));
        let url = s.upload_blob("k", b"data").await.unwrap();
        assert_eq!(
            url,
            "https://storage.googleapis.com/storage/v1/b/payloads/o/k"
        );
        let req = &stub.requests()[0];
        assert_eq!(req.method, "POST");
        assert_eq!(
            req.path,
            "/upload/storage/v1/b/payloads/o?uploadType=media&name=k"
        );
        assert_eq!(req.body_raw, b"data");
        assert_eq!(
            req.header("content-type").unwrap(),
            "application/octet-stream"
        );
        assert_eq!(req.header("authorization").unwrap(), "Bearer tok");
    }

    #[tokio::test]
    async fn prefix_and_encoded_name_in_upload_query() {
        let stub = StubServer::start(vec![Reply::json(200, json!({"selfLink": "x"}))]).await;
        let s = GcsBlobStorage::new(
            "payloads",
            Some("p".to_owned()),
            Some(stub.base_url()),
            None,
        )
        .unwrap();
        s.upload_blob("a b", b"x").await.unwrap();
        let req = &stub.requests()[0];
        // The `name` query value is fully percent-encoded (safe="").
        assert!(req.path.contains("name=p%2Fa%20b"));
        assert!(req.header("authorization").is_none());
    }

    #[tokio::test]
    async fn download_metadata_delete_exists() {
        let stub = StubServer::start(vec![
            Reply::bytes(200, b"data".to_vec()),
            Reply::bytes(404, b"{}".to_vec()),
            Reply::json(
                200,
                json!({"size": "42", "updated": "2026-01-01T00:00:00.000Z"}),
            ),
            Reply::bytes(404, b"{}".to_vec()),
            Reply::bytes(204, Vec::new()),
            Reply::bytes(200, b"{}".to_vec()),
            Reply::bytes(404, b"{}".to_vec()),
        ])
        .await;
        let s = storage(&stub.base_url(), None);
        assert_eq!(s.get_blob("k").await.unwrap(), b"data");
        assert_eq!(
            stub.requests()[0].path,
            "/storage/v1/b/payloads/o/k?alt=media"
        );
        assert!(matches!(
            s.get_blob("missing").await.unwrap_err(),
            EncodingError::BlobNotFound { .. }
        ));
        let props = s.get_blob_properties("k").await.unwrap().unwrap();
        assert_eq!(props.size, Some(42));
        assert_eq!(
            props.extra.get("last_modified").and_then(|v| v.as_str()),
            Some("2026-01-01T00:00:00.000Z")
        );
        assert!(s.get_blob_properties("missing").await.unwrap().is_none());
        s.delete_blob("k").await.unwrap();
        assert_eq!(stub.requests()[4].method, "DELETE");
        assert!(s.blob_exists("k").await.unwrap());
        assert!(!s.blob_exists("missing").await.unwrap());
    }
}

#[cfg(feature = "azure")]
mod azure_tests {
    use super::*;
    use mistral_workflows::encoding::storage::azure::{
        AzureBlobStorage, X_MS_VERSION, parse_connection_string,
    };

    const ACCOUNT_KEY_B64: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";

    fn conn_str(base: &str) -> String {
        format!(
            "DefaultEndpointsProtocol=http;AccountName=devstoreaccount1;AccountKey={ACCOUNT_KEY_B64};BlobEndpoint={base}"
        )
    }

    #[test]
    fn connection_string_parsing() {
        let parsed = parse_connection_string(&conn_str("http://127.0.0.1:9000")).unwrap();
        assert_eq!(parsed.account_name, "devstoreaccount1");
        assert_eq!(parsed.account_key, ACCOUNT_KEY_B64);
        assert_eq!(parsed.account_url, "http://127.0.0.1:9000");
        // Without BlobEndpoint the URL is derived from name + suffix.
        let parsed = parse_connection_string(
            "AccountName=acc;AccountKey=<SECRET>;EndpointSuffix=core.windows.net",
        )
        .unwrap();
        assert_eq!(parsed.account_url, "https://acc.blob.core.windows.net");
        assert!(parse_connection_string("AccountName=acc").is_err());
        assert!(parse_connection_string("AccountKey=MDEyMzQ1Njc4OWFiY2RlZg==").is_err());
    }

    #[test]
    fn endpoint_settings_are_mutually_exclusive() {
        let both = AzureBlobStorage::new(
            "c",
            Some("AccountName=a;AccountKey=b".to_owned()),
            None,
            Some("https://a.blob.core.windows.net".to_owned()),
            None,
        );
        assert!(matches!(both, Err(EncodingError::Config(_))));
        let neither = AzureBlobStorage::new("c", None, None, None, None);
        assert!(matches!(neither, Err(EncodingError::Config(_))));
    }

    #[tokio::test]
    async fn upload_puts_block_blob_with_shared_key_auth() {
        let stub = StubServer::start(vec![Reply::bytes(201, Vec::new())]).await;
        let s =
            AzureBlobStorage::new("c", Some(conn_str(&stub.base_url())), None, None, None).unwrap();
        let url = s.upload_blob("dir/k", b"hi").await.unwrap();
        assert_eq!(url, format!("{}/c/dir/k", stub.base_url()));
        let req = &stub.requests()[0];
        assert_eq!(req.method, "PUT");
        assert_eq!(req.path, "/c/dir/k");
        assert_eq!(req.body_raw, b"hi");
        assert_eq!(req.header("x-ms-blob-type").unwrap(), "BlockBlob");
        assert_eq!(req.header("x-ms-version").unwrap(), X_MS_VERSION);
        assert!(req.header("x-ms-date").unwrap().ends_with("GMT"));
        let auth = req.header("authorization").unwrap();
        assert!(auth.starts_with("SharedKey devstoreaccount1:"));
        let sig = auth.trim_start_matches("SharedKey devstoreaccount1:");
        assert_eq!(sig.len(), 44); // base64 of a 32-byte HMAC
    }

    #[tokio::test]
    async fn account_url_with_bearer_token() {
        let stub = StubServer::start(vec![Reply::bytes(200, b"data".to_vec())]).await;
        let s = AzureBlobStorage::new(
            "c",
            None,
            None,
            Some(stub.base_url()),
            Some("tok".to_owned()),
        )
        .unwrap();
        assert_eq!(s.get_blob("k").await.unwrap(), b"data");
        let req = &stub.requests()[0];
        assert_eq!(req.header("authorization").unwrap(), "Bearer tok");
        assert_eq!(req.path, "/c/k");
    }

    #[tokio::test]
    async fn get_404_properties_delete_exists() {
        let stub = StubServer::start(vec![
            Reply::bytes(404, b"<Error><Code>BlobNotFound</Code></Error>".to_vec()),
            Reply::bytes(200, b"hello".to_vec())
                .with_header("Last-Modified", "Wed, 11 Dec 2026 00:00:00 GMT"),
            Reply::bytes(404, Vec::new()),
            Reply::bytes(202, Vec::new()),
            Reply::bytes(200, Vec::new()),
            Reply::bytes(404, Vec::new()),
        ])
        .await;
        let s = AzureBlobStorage::new(
            "c",
            Some(conn_str(&stub.base_url())),
            Some("p".to_owned()),
            None,
            None,
        )
        .unwrap();
        assert!(matches!(
            s.get_blob("missing").await.unwrap_err(),
            EncodingError::BlobNotFound { .. }
        ));
        let props = s.get_blob_properties("k").await.unwrap().unwrap();
        assert_eq!(props.size, Some(5));
        assert_eq!(
            props.extra.get("last_modified").and_then(|v| v.as_str()),
            Some("Wed, 11 Dec 2026 00:00:00 GMT")
        );
        assert!(s.get_blob_properties("missing").await.unwrap().is_none());
        s.delete_blob("k").await.unwrap();
        assert_eq!(stub.requests()[3].path, "/c/p/k");
        assert!(s.blob_exists("k").await.unwrap());
        assert!(!s.blob_exists("missing").await.unwrap());
    }
}

mod factory_tests {
    use super::*;

    #[test]
    fn config_serde_round_trip_and_python_wire_names() {
        let config = BlobStorageConfig {
            storage_provider: StorageProvider::S3,
            prefix: Some("p".to_owned()),
            bucket_name: Some("b".to_owned()),
            region_name: Some("eu-west-1".to_owned()),
            endpoint_url: Some("http://minio:9000".to_owned()),
            aws_access_key_id: Some("ak".to_owned()),
            aws_secret_access_key: Some("sk".to_owned()),
            ..Default::default()
        };
        let value = serde_json::to_value(&config).unwrap();
        assert_eq!(value["storage_provider"], json!("s3"));
        assert_eq!(value["bucket_name"], json!("b"));
        assert!(value.get("bucket_id").is_none());
        let back: BlobStorageConfig = serde_json::from_value(value).unwrap();
        assert_eq!(back, config);
        assert_eq!(
            serde_json::to_value(StorageProvider::Azure).unwrap(),
            json!("azure")
        );
        assert_eq!(
            serde_json::to_value(StorageProvider::Gcs).unwrap(),
            json!("gcs")
        );
    }

    #[cfg(feature = "s3")]
    #[test]
    fn s3_factory_requires_bucket_name() {
        let err = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::S3,
            ..Default::default()
        })
        .err()
        .unwrap();
        assert!(err.to_string().contains("bucket_name is required"));
        let ok = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::S3,
            bucket_name: Some("b".to_owned()),
            endpoint_url: Some("http://127.0.0.1:1".to_owned()),
            aws_access_key_id: Some("ak".to_owned()),
            aws_secret_access_key: Some("sk".to_owned()),
            ..Default::default()
        });
        assert!(ok.is_ok());
    }

    #[cfg(feature = "gcs")]
    #[test]
    fn gcs_factory_requires_bucket_id() {
        let err = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::Gcs,
            ..Default::default()
        })
        .err()
        .unwrap();
        assert!(err.to_string().contains("bucket_id is required"));
        let ok = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::Gcs,
            bucket_id: Some("b".to_owned()),
            api_root: Some("http://127.0.0.1:1".to_owned()),
            ..Default::default()
        });
        assert!(ok.is_ok());
    }

    #[cfg(feature = "azure")]
    #[test]
    fn azure_factory_requires_container_name() {
        let err = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::Azure,
            ..Default::default()
        })
        .err()
        .unwrap();
        assert!(err.to_string().contains("container_name is required"));
        let ok = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::Azure,
            container_name: Some("c".to_owned()),
            azure_connection_string: Some(
                "AccountName=a;AccountKey=MDEyMzQ1Njc4OWFiY2RlZg==".to_owned(),
            ),
            ..Default::default()
        });
        assert!(ok.is_ok());
    }

    #[cfg(not(feature = "s3"))]
    #[test]
    fn s3_factory_reports_missing_feature() {
        let err = get_blob_storage(&BlobStorageConfig {
            storage_provider: StorageProvider::S3,
            bucket_name: Some("b".to_owned()),
            ..Default::default()
        })
        .err()
        .unwrap();
        assert!(err.to_string().contains("`s3` cargo feature"));
    }
}
