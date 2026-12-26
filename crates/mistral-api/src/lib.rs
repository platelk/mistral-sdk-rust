//! Typed async client for the Mistral AI HTTP API.
//!
//! This crate provides the transport core: [`Client`] and [`ClientBuilder`]
//! (API key, base URL, timeouts, body cap, admission gate), the retry policy
//! ([`RetryPolicy`], with `Retry-After` handling and full-jitter backoff),
//! and the raw request/response envelopes ([`RawRequest`], [`RawResponse`],
//! [`RawStream`]). The typed endpoint modules build on top of
//! [`Client::send`] and [`Client::stream`]: [`chat`] provides chat
//! completions, [`embeddings`] provides embeddings and [`ocr`] provides
//! OCR; [`files`] provides file upload, listing, retrieval, deletion and
//! download, and [`models`] lists and reads the model cards.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_api::Error> {
//! use mistral_api::{Client, RawRequest, RequestOptions};
//!
//! let client = Client::from_env()?;
//! let response = client
//!     .send(RawRequest::get("/v1/models"), &RequestOptions::default())
//!     .await?;
//! println!("status: {}", response.status);
//! # Ok(())
//! # }
//! ```

mod admission;
mod client;
mod common;
mod error;
mod nullable;
mod retry;
mod stream;

pub mod audio_agents;
pub mod audio_config;
pub mod audio_sessions;
pub mod auth;
pub mod batch;
pub mod billing;
pub mod chat;
pub mod classifiers;
pub mod connectors;
pub mod connectors_gateway;
pub mod datasets;
pub mod destinations;
pub mod documents;
pub mod embeddings;
pub mod evaluations;
pub mod files;
pub mod fim;
pub mod ingestion_pipelines;
pub mod libraries;
pub mod logs;
pub mod models;
pub mod observability;
pub mod ocr;
pub mod optimizations;
pub mod prompts;
pub mod realtime_sessions;
pub mod realtime_ws;
pub mod responses;
pub mod scorers;
pub mod search_indexes;
pub mod service_accounts;
pub mod skills;
pub mod spans;
pub mod speech;
pub mod sse;
pub mod traceparent;
pub mod traces;
pub mod transcriptions;
pub mod users;
pub mod voices;
pub mod watermarking;

pub use admission::Admission;
pub use auth::{
    Auth, ClientSecret, DEFAULT_REFRESH_MARGIN, OAuth2ClientCredentials, ServiceAccountAuth,
};
pub use client::{Client, ClientBuilder, WallClock};
pub use common::{
    ApiKey, HttpValidationErrorCode, Idempotency, LocPart, MultipartSpec, ObservabilityErrorCode,
    RawBody, RawRequest, RawResponse, RequestOptions, RetryPolicy, StreamOptions, Usage,
    ValidationDetail,
};
pub use error::Error;
pub use nullable::Nullable;
pub use observability::redaction::{
    CallbackRedactionPolicy, RedactionPolicy, RegexRedactionPolicy, default_redaction_policy,
};
pub use stream::RawStream;
pub use traceparent::{Traceparent, TraceparentMode};
