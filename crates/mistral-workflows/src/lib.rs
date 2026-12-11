//! Worker building blocks for Mistral Workflows: the worker `whoami`
//! handshake ([`whoami`]), the `json/wf_v1` payload codec ([`wf_v1`]) and the
//! shared worker boot ([`worker_boot`]): config from `MISTRAL_*` environment
//! variables, the register body, the dial plan and the Temporal client
//! connect / worker start.
//!
//! The Temporal crates this crate is built on are re-exported so callers can
//! name their types without adding the pins themselves.
//!
//! ```no_run
//! # async fn demo() -> Result<(), Box<dyn std::error::Error>> {
//! use mistral_workflows::whoami::fetch_worker_info;
//! use mistral_workflows::worker_boot::BootConfig;
//!
//! let client = mistral_api::Client::from_env()?;
//! let info = fetch_worker_info(&client).await?;
//! println!("{info:#?}");
//!
//! let config = BootConfig::builder("my-api-key", "my-deployment", "my-worker")
//!     .build()
//!     .map_err(|reasons| reasons.join("; "))?;
//! println!("{config:?}");
//! # Ok(())
//! # }
//! ```

pub use temporalio_client;
pub use temporalio_common;
pub use temporalio_sdk;
pub use temporalio_workflow;

pub mod connector_auth;
pub mod control_plane;
pub mod deployments;
pub mod encoding;
pub mod executions;
pub mod runs_events;
pub mod schedules;
pub mod triggers;
pub mod wait;
pub mod webhooks;
pub mod wf_v1;
pub mod whoami;
pub mod worker_boot;

pub use control_plane::Workflows;
pub use deployments::DeploymentLogStream;
pub use executions::{ExecutionLogStream, ExecutionStream};
pub use runs_events::WorkflowEventStream;
