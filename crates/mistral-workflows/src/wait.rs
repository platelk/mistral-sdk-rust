//! Wait helpers for workflow executions, mirroring the
//! `execute_workflow_and_wait` / `wait_for_workflow_completion` helpers
//! of `mistralai/client/workflows.py`: poll
//! `GET /v1/workflows/executions/{execution_id}` until the execution
//! leaves `RUNNING`, or consume the SSE
//! `GET .../executions/{execution_id}/stream` until a terminal workflow
//! event and then read the final state.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_workflows::wait::WaitError> {
//! use std::time::Duration;
//! use mistral_api::{ApiKey, Client, RequestOptions};
//! use mistral_workflows::control_plane::{WorkflowExecutionRequest, Workflows};
//! use mistral_workflows::wait::WaitOptions;
//!
//! let workflows = Workflows::new(Client::builder(ApiKey::new("k".to_owned())).build().unwrap());
//! let wait = WaitOptions {
//!     polling_interval: Duration::from_secs(5),
//!     max_attempts: Some(100),
//! };
//! let result = workflows
//!     .execute_workflow_and_wait("my-workflow", &WorkflowExecutionRequest::default(), &wait, &RequestOptions::default())
//!     .await?;
//! println!("{result}");
//! # Ok(())
//! # }
//! ```

use std::time::Duration;

use futures_util::StreamExt;
use mistral_api::{Error, Nullable, RequestOptions, StreamOptions};
use serde_json::Value;

use crate::control_plane::{
    ExecuteWorkflowResponse, WorkflowExecutionRequest, WorkflowExecutionResponse,
    WorkflowExecutionStatus, Workflows,
};
use crate::executions::{ExecutionStreamData, GetExecution, StreamExecution};
use crate::runs_events::WorkflowEventType;

/// The polling behaviour of the wait helpers (`polling_interval` /
/// `max_attempts` in client-python).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitOptions {
    /// The delay between two status polls.
    pub polling_interval: Duration,
    /// The maximum number of polls while the execution is `RUNNING`;
    /// `None` polls forever.
    pub max_attempts: Option<u32>,
}

impl Default for WaitOptions {
    fn default() -> Self {
        Self {
            polling_interval: Duration::from_secs(5),
            max_attempts: None,
        }
    }
}

/// Why a wait helper failed.
#[derive(Debug, thiserror::Error)]
pub enum WaitError {
    /// The underlying API call failed.
    #[error(transparent)]
    Api(#[from] Error),
    /// The execution left `RUNNING` with a non-`COMPLETED` status.
    #[error("workflow failed with status: {}", .status.as_str())]
    Failed {
        /// The terminal status.
        status: WorkflowExecutionStatus,
    },
    /// The execution was still `RUNNING` after `max_attempts` polls.
    #[error("workflow is still running after {attempts} polling attempts")]
    StillRunning {
        /// The number of polls performed.
        attempts: u32,
    },
    /// The execute response carried no execution ID to poll.
    #[error("execute response carried no execution id")]
    MissingExecutionId,
    /// The execute response was neither the sync result nor an
    /// execution.
    #[error("unexpected execute response: {0}")]
    UnexpectedResponse(Value),
}

/// Maps a nullable status to the wait decision: `RUNNING` keeps
/// polling, `COMPLETED` succeeds, anything else fails.
fn terminal_status(
    status: &Nullable<WorkflowExecutionStatus>,
) -> Option<Result<(), WorkflowExecutionStatus>> {
    match status {
        Nullable::Value(WorkflowExecutionStatus::Running) => None,
        Nullable::Value(WorkflowExecutionStatus::Completed) => Some(Ok(())),
        Nullable::Value(other) => Some(Err(other.clone())),
        Nullable::Absent | Nullable::Null => {
            Some(Err(WorkflowExecutionStatus::Unknown(String::new())))
        }
    }
}

impl Workflows {
    /// Waits for a workflow execution to complete by polling
    /// `GET /v1/workflows/executions/{execution_id}`
    /// (`wait_for_workflow_completion`).
    ///
    /// # Errors
    ///
    /// - [`WaitError::Api`] for any transport/API error,
    /// - [`WaitError::Failed`] when the execution ends in a non-`COMPLETED`
    ///   status,
    /// - [`WaitError::StillRunning`] when `max_attempts` polls elapsed
    ///   while still `RUNNING`.
    pub async fn wait_for_workflow_completion(
        &self,
        execution_id: &str,
        wait: &WaitOptions,
        opts: &RequestOptions,
    ) -> Result<WorkflowExecutionResponse, WaitError> {
        let mut attempts = 0_u32;
        loop {
            let response = self
                .get_execution(execution_id, &GetExecution::default(), opts)
                .await?;
            if let Some(decision) = terminal_status(&response.status) {
                return match decision {
                    Ok(()) => Ok(response),
                    Err(status) => Err(WaitError::Failed { status }),
                };
            }
            attempts += 1;
            if let Some(max) = wait.max_attempts
                && attempts >= max
            {
                return Err(WaitError::StillRunning { attempts });
            }
            tokio::time::sleep(wait.polling_interval).await;
        }
    }

    /// Executes a workflow and waits for its completion
    /// (`execute_workflow_and_wait`), returning the stored result.
    ///
    /// When `req.wait_for_result` is set the API answers synchronously
    /// and its `result` is returned directly; otherwise the started
    /// execution is polled with [`Self::wait_for_workflow_completion`].
    ///
    /// # Errors
    ///
    /// As in [`Self::wait_for_workflow_completion`], plus
    /// [`WaitError::MissingExecutionId`] / [`WaitError::UnexpectedResponse`]
    /// for an undecodable execute response.
    pub async fn execute_workflow_and_wait(
        &self,
        workflow_identifier: &str,
        req: &WorkflowExecutionRequest,
        wait: &WaitOptions,
        opts: &RequestOptions,
    ) -> Result<Value, WaitError> {
        let response = self.execute(workflow_identifier, req, opts).await?;
        match response {
            ExecuteWorkflowResponse::Sync(sync) => Ok(sync.result.unwrap_or(Value::Null)),
            ExecuteWorkflowResponse::Async(execution) => {
                let Some(execution_id) = execution.execution_id else {
                    return Err(WaitError::MissingExecutionId);
                };
                let final_execution = self
                    .wait_for_workflow_completion(&execution_id, wait, opts)
                    .await?;
                Ok(match final_execution.result {
                    Nullable::Value(value) => value,
                    Nullable::Null | Nullable::Absent => Value::Null,
                })
            }
            ExecuteWorkflowResponse::Unknown(value) => Err(WaitError::UnexpectedResponse(value)),
        }
    }

    /// Waits for a workflow execution to complete over the SSE stream
    /// `GET /v1/workflows/executions/{execution_id}/stream`: consumes
    /// frames until a terminal workflow event
    /// (`WORKFLOW_EXECUTION_COMPLETED` / `FAILED` / `CANCELED` /
    /// `CONTINUED_AS_NEW` / `WORKFLOW_TASK_TIMED_OUT`) or the stream
    /// end, then reads the final execution once and applies the same
    /// status decision as the polling helper.
    ///
    /// # Errors
    ///
    /// As in [`Self::wait_for_workflow_completion`].
    pub async fn wait_for_workflow_completion_stream(
        &self,
        execution_id: &str,
        query: &StreamExecution,
        opts: &StreamOptions,
        req_opts: &RequestOptions,
    ) -> Result<WorkflowExecutionResponse, WaitError> {
        let mut stream = self.stream_execution(execution_id, query, opts).await?;
        while let Some(frame) = stream.next().await {
            let frame = frame?;
            if let ExecutionStreamData::Event(event) = &frame.data
                && let Some(event_type) = &event.event_type
                && matches!(
                    event_type,
                    WorkflowEventType::WorkflowExecutionCompleted
                        | WorkflowEventType::WorkflowExecutionFailed
                        | WorkflowEventType::WorkflowExecutionCanceled
                        | WorkflowEventType::WorkflowExecutionContinuedAsNew
                        | WorkflowEventType::WorkflowTaskTimedOut
                )
            {
                break;
            }
        }
        let response = self
            .get_execution(execution_id, &GetExecution::default(), req_opts)
            .await?;
        match terminal_status(&response.status) {
            Some(Ok(())) => Ok(response),
            Some(Err(status)) => Err(WaitError::Failed { status }),
            None => Err(WaitError::StillRunning { attempts: 1 }),
        }
    }
}
