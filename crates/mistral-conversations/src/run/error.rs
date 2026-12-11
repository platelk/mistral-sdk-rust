//! The error type of the client-side run loop ([`RunError`]), a port of
//! client-python `extra/exceptions.py` (`RunException`,
//! `MCPException`/`MCPAuthException`, `DeferredToolCallsException`).

use std::fmt;

use serde_json::Value;

use super::deferred::DeferredToolCalls;

/// Everything the run loop can fail with.
#[derive(Debug)]
pub enum RunError {
    /// A transport or API error of the underlying client.
    Api(mistral_api::Error),
    /// Both `model` and `agent_id` are set on the [`RunContext`](super::RunContext).
    BothModelAndAgent,
    /// Neither `model` nor `agent_id` is set on the [`RunContext`](super::RunContext).
    NoModelOrAgent,
    /// An agent request was prepared without an `agent_id` (Python `RunException`).
    NoAgentId,
    /// A model request was prepared without a `model` (Python `RunException`).
    NoModel,
    /// `tools` or `completion_args` were passed with an `agent_id` (Python `RunException`).
    ToolsWithAgent,
    /// No output format was set but one was requested (Python `RunException`).
    NoOutputFormat,
    /// A function call named a tool that is not registered in the context
    /// (Python `RunException` from `_process_deferred_responses`).
    ToolNotRegistered {
        /// The unregistered tool name.
        name: String,
    },
    /// A registered tool failed (Python `RunException` from
    /// `create_function_result`, raised when `continue_on_fn_error` is false).
    ToolExecutionFailed {
        /// The tool name.
        name: String,
        /// The arguments the tool was called with.
        arguments: Value,
        /// The executor's error message.
        source: String,
    },
    /// The run stopped because tool calls need confirmation; confirm or
    /// reject them and pass the responses back as run inputs (Python
    /// `DeferredToolCallsException`).
    Deferred(DeferredToolCalls),
    /// An MCP client error (feature `mcp`; Python `MCPException`/`MCPAuthException`).
    #[cfg(feature = "mcp")]
    Mcp(super::mcp::McpError),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(error) => write!(f, "api error: {error}"),
            Self::BothModelAndAgent => f.write_str("only one of model or agent_id should be set"),
            Self::NoModelOrAgent => {
                f.write_str("either agent_id or model must be set in the run context")
            }
            Self::NoAgentId => {
                f.write_str("can't prepare an agent request if no agent_id is provided")
            }
            Self::NoModel => f.write_str("can't prepare a model request if no model is provided"),
            Self::ToolsWithAgent => {
                f.write_str("can't set tools or completion_args when using an agent")
            }
            Self::NoOutputFormat => {
                f.write_str("no response format exists for the current run context")
            }
            Self::ToolNotRegistered { name } => {
                write!(f, "tool '{name}' is not registered in the run context")
            }
            Self::ToolExecutionFailed {
                name,
                arguments,
                source,
            } => write!(
                f,
                "failed to execute tool {name} with arguments '{arguments}': {source}"
            ),
            Self::Deferred(deferred) => write!(
                f,
                "{} tool call(s) deferred for confirmation in conversation {:?}",
                deferred.deferred.len(),
                deferred.conversation_id
            ),
            #[cfg(feature = "mcp")]
            Self::Mcp(error) => write!(f, "mcp error: {error}"),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Api(error) => Some(error),
            #[cfg(feature = "mcp")]
            Self::Mcp(error) => Some(error),
            _ => None,
        }
    }
}

impl From<mistral_api::Error> for RunError {
    fn from(error: mistral_api::Error) -> Self {
        Self::Api(error)
    }
}

#[cfg(feature = "mcp")]
impl From<super::mcp::McpError> for RunError {
    fn from(error: super::mcp::McpError) -> Self {
        Self::Mcp(error)
    }
}
