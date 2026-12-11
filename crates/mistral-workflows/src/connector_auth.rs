//! Connector OAuth handshake helpers for workflow executions, mirroring
//! `mistralai/extra/workflows/connector_auth.py` and `connector_slot.py` of
//! client-python: typed connector slots ([`ConnectorSlot`] /
//! [`WorkflowExtensions`]) sent as the `extensions` of an execution request,
//! and [`Workflows::execute_with_connector_auth`], which starts the
//! execution, streams the workflow event stream invoking a callback for
//! every `connector_auth` custom task event, and then polls the execution
//! to completion.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_workflows::connector_auth::ConnectorAuthError> {
//! use std::time::Duration;
//! use mistral_api::{ApiKey, Client, RequestOptions};
//! use mistral_workflows::connector_auth::{
//!     ConnectorAuthOptions, ConnectorAuthTaskState, ConnectorSlot,
//! };
//! use mistral_workflows::control_plane::Workflows;
//!
//! let workflows = Workflows::new(Client::builder(ApiKey::new("k".to_owned())).build().unwrap());
//! let gmail = ConnectorSlot {
//!     connector_name: "gmail".to_owned(),
//!     credentials_name: None,
//! };
//! let options = ConnectorAuthOptions {
//!     connectors: vec![gmail],
//!     polling_interval: Duration::from_secs(2),
//!     ..ConnectorAuthOptions::default()
//! };
//! let result = workflows
//!     .execute_with_connector_auth(
//!         "my-workflow",
//!         Some(serde_json::json!({"query": "summarize my emails"})),
//!         Some(|state: ConnectorAuthTaskState| async move {
//!             println!("please authenticate: {:?}", state.auth_url);
//!         }),
//!         &options,
//!         &RequestOptions::default(),
//!     )
//!     .await?;
//! println!("{result:?}");
//! # Ok(())
//! # }
//! ```

use std::future::Future;
use std::time::Duration;

use futures_util::StreamExt;
use mistral_api::{Error, Nullable, RequestOptions, StreamOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::control_plane::{
    ExecuteWorkflowResponse, WorkflowExecutionRequest, WorkflowExecutionResponse,
    WorkflowExecutionStatus, Workflows,
};
use crate::runs_events::{StreamEvents, WorkflowEvent, WorkflowEventType, WorkflowStreamEventData};
use crate::wait::{WaitError, WaitOptions};

/// The maximum number of event-stream reconnect attempts before giving up
/// and falling through to polling (`_MAX_RECONNECT_ATTEMPTS`).
pub const MAX_RECONNECT_ATTEMPTS: u32 = 10;

/// One declared connector dependency of a workflow execution
/// (`ConnectorSlot`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorSlot {
    /// Identifier of the connector (e.g. `"gmail"`).
    pub connector_name: String,
    /// Optional named credential set used for this connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials_name: Option<String>,
}

/// The `connectors` of a [`ConnectorExtension`] (`ConnectorBindings`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorBindings {
    /// The declared connector bindings.
    pub bindings: Vec<ConnectorSlot>,
}

/// The `mistralai` extension carrying connector configuration
/// (`ConnectorExtension`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorExtension {
    /// The connector bindings.
    pub connectors: ConnectorBindings,
}

/// The top-level `extensions` dict of an execution request
/// (`WorkflowExtensions`), serialising to
/// `{"mistralai": {"connectors": {"bindings": [...]}}}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowExtensions {
    /// The Mistral-specific extension.
    pub mistralai: ConnectorExtension,
}

impl WorkflowExtensions {
    /// Builds the extensions from a sequence of connector slots
    /// (`WorkflowExtensions.from_connectors`).
    #[must_use]
    pub fn from_connectors(connectors: &[ConnectorSlot]) -> Self {
        Self {
            mistralai: ConnectorExtension {
                connectors: ConnectorBindings {
                    bindings: connectors.to_vec(),
                },
            },
        }
    }

    /// Serialises to the `Map<String, Value>` the API expects
    /// (`to_dict`, `exclude_none`).
    #[must_use]
    pub fn to_dict(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }
}

/// The state emitted by a `connector_auth` custom task when it needs OAuth
/// (`ConnectorAuthTaskState`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectorAuthTaskState {
    /// Identifier of the connector requiring authentication.
    pub connector_name: String,
    /// Server-side connector ID.
    pub connector_id: String,
    /// Optional named credential set used for this connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials_name: Option<String>,
    /// URL the user should visit to complete authentication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_url: Option<String>,
    /// Optional human-readable context about the auth request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Every other field of the payload.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ConnectorAuthTaskState {
    /// Validates one `connector_auth` custom-task payload value
    /// (`ConnectorAuthTaskState.model_validate`).
    ///
    /// # Errors
    ///
    /// When the value is not an object with the required `connector_name`
    /// and `connector_id` strings.
    pub fn from_payload(value: &Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}

/// The options of [`Workflows::execute_with_connector_auth`].
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectorAuthOptions {
    /// Optional custom execution ID.
    pub execution_id: Option<String>,
    /// Optional task queue name (deprecated upstream).
    pub task_queue: Option<String>,
    /// Optional deployment target.
    pub deployment_name: Option<String>,
    /// Typed connector slots declaring which connectors the workflow
    /// needs; empty sends no `extensions`.
    pub connectors: Vec<ConnectorSlot>,
    /// The delay between two status polls after the event stream ends.
    pub polling_interval: Duration,
    /// The maximum number of polls while the execution is `RUNNING` before
    /// [`ConnectorAuthError::TimedOut`]; `None` polls forever.
    pub max_polling_attempts: Option<u32>,
}

impl Default for ConnectorAuthOptions {
    fn default() -> Self {
        Self {
            execution_id: None,
            task_queue: None,
            deployment_name: None,
            connectors: Vec::new(),
            polling_interval: Duration::from_secs(2),
            max_polling_attempts: None,
        }
    }
}

/// Why [`Workflows::execute_with_connector_auth`] failed.
#[derive(Debug, thiserror::Error)]
pub enum ConnectorAuthError {
    /// The underlying API call failed.
    #[error(transparent)]
    Api(#[from] Error),
    /// The execution left `RUNNING` with a non-`COMPLETED` status
    /// (client-python's `RuntimeError`).
    #[error("workflow failed with status: {}", .status.as_str())]
    Failed {
        /// The terminal status.
        status: WorkflowExecutionStatus,
    },
    /// The execution was still `RUNNING` after `max_polling_attempts`
    /// polls (client-python's `TimeoutError`).
    #[error("workflow still running after {attempts} polling attempts")]
    TimedOut {
        /// The number of polls performed.
        attempts: u32,
    },
    /// The execute response carried no execution ID to poll.
    #[error("execute response carried no execution id")]
    MissingExecutionId,
    /// The execute response was not the started async execution.
    #[error("unexpected execute response: {0}")]
    UnexpectedResponse(Value),
    /// A `connector_auth` payload did not decode into
    /// [`ConnectorAuthTaskState`].
    #[error("connector-auth payload did not decode: {0}")]
    Decode(serde_json::Error),
}

/// Maps a [`WaitError`] to the connector-auth error, keeping the
/// `RuntimeError` / `TimeoutError` split of client-python.
fn map_wait_error(err: WaitError) -> ConnectorAuthError {
    match err {
        WaitError::Api(err) => ConnectorAuthError::Api(err),
        WaitError::Failed { status } => ConnectorAuthError::Failed { status },
        WaitError::StillRunning { attempts } => ConnectorAuthError::TimedOut { attempts },
        WaitError::MissingExecutionId => ConnectorAuthError::MissingExecutionId,
        WaitError::UnexpectedResponse(value) => ConnectorAuthError::UnexpectedResponse(value),
    }
}

/// Whether a stream error is a dropped connection worth reconnecting
/// (client-python catches `ConnectionError` / `httpx.RemoteProtocolError`).
fn is_retryable(err: &Error) -> bool {
    matches!(err, Error::Transport { .. } | Error::Timeout)
}

/// The reconnect back-off of one attempt: `min(2^attempt, 30)` seconds.
fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(std::cmp::min(1_u64 << attempt.min(10), 30))
}

/// Whether `event` is a terminal workflow event of the root execution
/// `exec_id` (child workflows emit their own terminal events).
fn is_root_terminal(event: &WorkflowEvent, exec_id: &str) -> bool {
    matches!(
        event.event_type,
        Some(
            WorkflowEventType::WorkflowExecutionCompleted
                | WorkflowEventType::WorkflowExecutionFailed
                | WorkflowEventType::WorkflowExecutionCanceled
        )
    ) && event.workflow_exec_id.as_deref() == Some(exec_id)
}

impl Workflows {
    /// Executes a workflow, automatically handling connector OAuth flows
    /// (`execute_with_connector_auth_async`): starts the execution with the
    /// connector `extensions`, streams the event stream invoking
    /// `on_auth_required` for every `connector_auth` custom task event, then
    /// polls the execution until it completes.
    ///
    /// # Errors
    ///
    /// - [`ConnectorAuthError::Api`] for any transport/API error,
    /// - [`ConnectorAuthError::MissingExecutionId`] /
    ///   [`ConnectorAuthError::UnexpectedResponse`] for an undecodable
    ///   execute response,
    /// - [`ConnectorAuthError::Decode`] for a malformed `connector_auth`
    ///   payload,
    /// - [`ConnectorAuthError::Failed`] when the execution ends in a
    ///   non-`COMPLETED` status,
    /// - [`ConnectorAuthError::TimedOut`] when `max_polling_attempts` polls
    ///   elapsed while still `RUNNING`.
    pub async fn execute_with_connector_auth<F, Fut>(
        &self,
        workflow_identifier: &str,
        input: Option<Value>,
        on_auth_required: Option<F>,
        options: &ConnectorAuthOptions,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionResponse, ConnectorAuthError>
    where
        F: Fn(ConnectorAuthTaskState) -> Fut,
        Fut: Future<Output = ()>,
    {
        let extensions = if options.connectors.is_empty() {
            Nullable::Absent
        } else {
            Nullable::Value(WorkflowExtensions::from_connectors(&options.connectors).to_dict())
        };
        let req = WorkflowExecutionRequest {
            input: input.map_or(Nullable::Absent, Nullable::Value),
            execution_id: options
                .execution_id
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            task_queue: options
                .task_queue
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            deployment_name: options
                .deployment_name
                .clone()
                .map_or(Nullable::Absent, Nullable::Value),
            extensions,
            ..WorkflowExecutionRequest::default()
        };
        let response = self.execute(workflow_identifier, &req, opts).await?;
        let exec_id = match response {
            ExecuteWorkflowResponse::Async(execution) => execution
                .execution_id
                .ok_or(ConnectorAuthError::MissingExecutionId)?,
            other => {
                let value = serde_json::to_value(&other).map_err(ConnectorAuthError::Decode)?;
                return Err(ConnectorAuthError::UnexpectedResponse(value));
            }
        };

        self.stream_and_handle_auth(&exec_id, on_auth_required)
            .await?;

        let wait = WaitOptions {
            polling_interval: options.polling_interval,
            max_attempts: options.max_polling_attempts,
        };
        self.wait_for_workflow_completion(&exec_id, &wait, opts)
            .await
            .map_err(map_wait_error)
    }

    /// Streams the workflow events of `exec_id`, invoking
    /// `on_auth_required` for every `connector_auth` custom task event and
    /// returning once the root execution emits a terminal event
    /// (`_stream_and_handle_auth`). Reconnects with exponential back-off
    /// when the SSE connection drops; after [`MAX_RECONNECT_ATTEMPTS`]
    /// attempts it logs a warning and returns, leaving the polling to
    /// finish the run.
    async fn stream_and_handle_auth<F, Fut>(
        &self,
        exec_id: &str,
        on_auth_required: Option<F>,
    ) -> Result<(), ConnectorAuthError>
    where
        F: Fn(ConnectorAuthTaskState) -> Fut,
        Fut: Future<Output = ()>,
    {
        let mut last_seq: i64 = 0;
        let mut attempt: u32 = 0;
        'reconnect: while attempt < MAX_RECONNECT_ATTEMPTS {
            let query = StreamEvents {
                root_workflow_exec_id: Some(exec_id.to_owned()),
                workflow_exec_id: Some("*".to_owned()),
                parent_workflow_exec_id: Some("*".to_owned()),
                start_seq: Some(last_seq),
                ..StreamEvents::default()
            };
            let mut stream = match self.stream_events(&query, &StreamOptions::default()).await {
                Ok(stream) => stream,
                Err(err) if is_retryable(&err) => {
                    tracing::debug!(
                        "event stream connect lost (execution_id={exec_id}, attempt={attempt}): {err}"
                    );
                    tokio::time::sleep(backoff(attempt)).await;
                    attempt += 1;
                    continue 'reconnect;
                }
                Err(err) => return Err(ConnectorAuthError::Api(err)),
            };
            while let Some(frame) = stream.next().await {
                let frame = match frame {
                    Ok(frame) => frame,
                    Err(err) if is_retryable(&err) => {
                        tracing::debug!(
                            "event stream connection lost (execution_id={exec_id}, attempt={attempt}): {err}"
                        );
                        tokio::time::sleep(backoff(attempt)).await;
                        attempt += 1;
                        continue 'reconnect;
                    }
                    Err(err) => return Err(ConnectorAuthError::Api(err)),
                };
                // Every frame with a sequence advances the resume cursor,
                // except empty `data:` frames.
                if !matches!(&frame.data, WorkflowStreamEventData::Unknown(value) if value.is_null())
                    && let Some(seq) = frame.broker_sequence
                {
                    last_seq = seq + 1;
                }
                match &frame.data {
                    WorkflowStreamEventData::Error(err) => {
                        // Typed SSE error after HTTP 200: the stream failed
                        // mid-tail; treat it like a dropped connection.
                        tracing::debug!(
                            "workflow event stream error: {} ({})",
                            err.error.as_deref().unwrap_or("?"),
                            err.reason.as_deref().unwrap_or("?")
                        );
                        tokio::time::sleep(backoff(attempt)).await;
                        attempt += 1;
                        continue 'reconnect;
                    }
                    WorkflowStreamEventData::Event(event) => {
                        if is_root_terminal(event, exec_id) {
                            return Ok(());
                        }
                        if event.event_type == Some(WorkflowEventType::CustomTaskStarted)
                            && let Some(state) = connector_auth_state(event)?
                            && let Some(callback) = &on_auth_required
                        {
                            callback(state).await;
                        }
                    }
                    WorkflowStreamEventData::Unknown(_) => {}
                }
            }
            // Stream exhausted without a terminal event — retry.
            attempt += 1;
        }
        tracing::warn!(
            "exhausted {MAX_RECONNECT_ATTEMPTS} reconnect attempts for event stream (execution_id={exec_id})"
        );
        Ok(())
    }
}

/// Extracts the [`ConnectorAuthTaskState`] of a `CUSTOM_TASK_STARTED` event
/// whose `attributes.custom_task_type` is `"connector_auth"`: `Ok(None)`
/// for any other custom task or a non-object payload, `Err` for an object
/// payload that does not validate.
fn connector_auth_state(
    event: &WorkflowEvent,
) -> Result<Option<ConnectorAuthTaskState>, ConnectorAuthError> {
    let Some(attributes) = event.extra.get("attributes").and_then(Value::as_object) else {
        return Ok(None);
    };
    if attributes.get("custom_task_type").and_then(Value::as_str) != Some("connector_auth") {
        return Ok(None);
    }
    let Some(value) = attributes
        .get("payload")
        .and_then(|payload| payload.get("value"))
    else {
        return Ok(None);
    };
    if !value.is_object() {
        return Ok(None);
    }
    ConnectorAuthTaskState::from_payload(value)
        .map(Some)
        .map_err(ConnectorAuthError::Decode)
}
