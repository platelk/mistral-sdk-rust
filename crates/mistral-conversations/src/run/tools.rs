//! The tools of a [`RunContext`](super::RunContext): a port of
//! client-python `extra/run/tools.py`.
//!
//! Python registers plain functions/coroutines and derives the
//! `FunctionTool` from the signature and docstring (`create_tool_call`).
//! Rust cannot introspect function signatures, so a tool is registered
//! with an explicit [`ToolSpec`] (name, description, parameters JSON
//! schema) plus an async executor closure ([`RunContext::register_fn`](super::RunContext::register_fn)).
//! MCP tools ([`RunMcpTool`](super::mcp::RunMcpTool), feature `mcp`) reuse
//! the same trait.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use mistral_api::chat::Tool;
use serde_json::Value;

use crate::{Entry, FunctionCallEntry, FunctionResultEntry};

use super::error::RunError;

/// A boxed future returned by [`RunTool::execute`].
pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = Result<String, RunError>> + Send + 'a>>;

/// A tool registered in a [`RunContext`](super::RunContext): its wire
/// [`Tool`] plus the executor that runs it.
pub trait RunTool: Send + Sync {
    /// The tool name, the key of the context's tool map.
    fn name(&self) -> &str;
    /// The wire function tool sent to the API.
    fn tool(&self) -> &Tool;
    /// Runs the tool with the decoded call arguments; the returned string
    /// becomes the `function.result` entry (Python serialises non-string
    /// results with `json.dumps`; the closure does the same).
    fn execute(&self, arguments: Value) -> ToolFuture<'_>;
}

/// The explicit function-tool description of a locally executed tool: the
/// Rust counterpart of Python's `create_tool_call(func)` (which parses
/// the signature and docstring).
#[derive(Clone, Debug)]
pub struct ToolSpec {
    /// The function name.
    pub name: String,
    /// The function description, sent as the tool description.
    pub description: String,
    /// The parameters JSON schema.
    pub parameters: Value,
}

impl ToolSpec {
    /// A function tool spec.
    #[must_use]
    pub fn new(name: impl Into<String>, description: impl Into<String>, parameters: Value) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            parameters,
        }
    }

    /// The wire [`Tool`] of this spec: `{"type":"function","function":{...}}`.
    #[must_use]
    pub fn tool(&self) -> Tool {
        Tool::function(
            self.name.clone(),
            self.description.clone(),
            self.parameters.clone(),
        )
    }
}

/// A [`RunTool`] backed by an async closure.
pub struct FnTool<F> {
    name: String,
    tool: Tool,
    executor: F,
}

impl<F> FnTool<F> {
    /// A tool from a spec and an executor closure.
    #[must_use]
    pub fn new(spec: ToolSpec, executor: F) -> Self {
        Self {
            tool: spec.tool(),
            name: spec.name,
            executor,
        }
    }
}

impl<F, Fut> RunTool for FnTool<F>
where
    F: Fn(Value) -> Fut + Send + Sync,
    Fut: Future<Output = Result<String, RunError>> + Send + 'static,
{
    fn name(&self) -> &str {
        &self.name
    }

    fn tool(&self) -> &Tool {
        &self.tool
    }

    fn execute(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin((self.executor)(arguments))
    }
}

/// Extracts all [`FunctionCallEntry`]s from conversation outputs (Python
/// `get_function_calls`).
#[must_use]
pub fn get_function_calls(outputs: &[Entry]) -> Vec<FunctionCallEntry> {
    outputs
        .iter()
        .filter_map(|entry| match entry {
            Entry::FunctionCall(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// Runs one function call through its registered tool and builds the
/// [`FunctionResultEntry`] (Python `create_function_result`). With
/// `continue_on_fn_error`, an executor failure becomes a result entry
/// carrying the error message instead of failing the run.
pub async fn create_function_result(
    function_call: &FunctionCallEntry,
    run_tool: &dyn RunTool,
    continue_on_fn_error: bool,
) -> Result<FunctionResultEntry, RunError> {
    let name = function_call.name.clone().unwrap_or_default();
    let arguments = match &function_call.arguments {
        Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or(Value::Null),
        other => other.clone().unwrap_or(Value::Null),
    };
    match run_tool.execute(arguments.clone()).await {
        Ok(result) => Ok(FunctionResultEntry {
            tool_call_id: function_call.tool_call_id.clone(),
            result: Some(result),
            ..Default::default()
        }),
        Err(error) if continue_on_fn_error => Ok(FunctionResultEntry {
            tool_call_id: function_call.tool_call_id.clone(),
            result: Some(format!("Error while executing {name}: {error}")),
            ..Default::default()
        }),
        Err(error) => Err(RunError::ToolExecutionFailed {
            name,
            arguments,
            source: error.to_string(),
        }),
    }
}

/// Convenience: an [`Arc`] tool from a spec and an executor closure.
#[must_use]
pub fn fn_tool<F, Fut>(spec: ToolSpec, executor: F) -> Arc<dyn RunTool>
where
    F: Fn(Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<String, RunError>> + Send + 'static,
{
    Arc::new(FnTool::new(spec, executor))
}
