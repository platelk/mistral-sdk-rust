//! The run context: a port of client-python `extra/run/context.py`
//! (`RunContext`).
//!
//! The context holds the conversation/model/agent to run with, the
//! registered tools (local closures or, with feature `mcp`, MCP clients)
//! and the per-tool confirmation configuration. [`RunContext::run`] /
//! [`RunContext::run_stream`] drive the loop.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use mistral_api::Nullable;
use mistral_api::chat::ResponseFormat;
use serde_json::Value;

use crate::{
    AgentsV1, AppendConversation, CompletionArgs, ConversationInputs, ConversationTool, Entry,
    FunctionCallEntry, FunctionResultEntry, StartConversation,
};

use super::deferred::DeferredToolCallResponse;
use super::error::RunError;
use super::result::RunResult;
use super::tools::{FnTool, RunTool, ToolSpec, create_function_result};

/// The per-tool configuration of a [`RunContext`] (Python
/// `_tool_configurations`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolConfiguration {
    /// Whether calls of this tool need confirmation before execution.
    pub requires_confirmation: bool,
}

/// The include/exclude filter of an MCP client's tools (Python
/// `tool_configuration`: `include`, `exclude`, `requires_confirmation`).
#[cfg(feature = "mcp")]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpToolFilter {
    /// Only register these tools; empty means all.
    pub include: Vec<String>,
    /// Never register these tools.
    pub exclude: Vec<String>,
    /// These tools require confirmation.
    pub requires_confirmation: Vec<String>,
}

/// A context for running a conversation with an agent or a model (Python
/// `RunContext`).
#[derive(Default)]
pub struct RunContext {
    /// The conversation id to continue, if any.
    pub conversation_id: Option<String>,
    /// The model to run with; mutually exclusive with `agent_id`.
    pub model: Option<String>,
    /// The agent to run with; mutually exclusive with `model`.
    pub agent_id: Option<String>,
    /// The expected output format, sent as the `response_format` of the
    /// completion args.
    pub output_format: Option<ResponseFormat>,
    /// The number of requests made in this context.
    pub request_count: u32,
    /// Whether the run continues when a tool execution fails.
    pub continue_on_fn_error: bool,
    tools: HashMap<String, Arc<dyn RunTool>>,
    tool_configurations: HashMap<String, ToolConfiguration>,
    #[cfg(feature = "mcp")]
    mcp_clients: Vec<Arc<dyn super::mcp::McpClient>>,
}

impl std::fmt::Debug for RunContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunContext")
            .field("conversation_id", &self.conversation_id)
            .field("model", &self.model)
            .field("agent_id", &self.agent_id)
            .field("output_format", &self.output_format)
            .field("request_count", &self.request_count)
            .field("continue_on_fn_error", &self.continue_on_fn_error)
            .field("tools", &self.tools.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl RunContext {
    /// An empty context.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the model to run with.
    #[must_use]
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Sets the agent to run with.
    #[must_use]
    pub fn with_agent_id(mut self, agent_id: impl Into<String>) -> Self {
        self.agent_id = Some(agent_id.into());
        self
    }

    /// Continues an existing conversation.
    #[must_use]
    pub fn with_conversation_id(mut self, conversation_id: impl Into<String>) -> Self {
        self.conversation_id = Some(conversation_id.into());
        self
    }

    /// Sets the expected output format.
    #[must_use]
    pub fn with_output_format(mut self, output_format: ResponseFormat) -> Self {
        self.output_format = Some(output_format);
        self
    }

    /// Sets `continue_on_fn_error`.
    #[must_use]
    pub fn with_continue_on_fn_error(mut self, continue_on_fn_error: bool) -> Self {
        self.continue_on_fn_error = continue_on_fn_error;
        self
    }

    /// Registers a tool.
    pub fn register_tool(&mut self, tool: Arc<dyn RunTool>, requires_confirmation: bool) {
        let name = tool.name().to_owned();
        self.tool_configurations.insert(
            name.clone(),
            ToolConfiguration {
                requires_confirmation,
            },
        );
        self.tools.insert(name, tool);
    }

    /// Registers a local function tool: an explicit [`ToolSpec`] plus an
    /// async executor closure (the Rust counterpart of Python
    /// `register_func`, which derives the tool from the signature and
    /// docstring).
    pub fn register_fn<F, Fut>(&mut self, spec: ToolSpec, executor: F, requires_confirmation: bool)
    where
        F: Fn(Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, RunError>> + Send + 'static,
    {
        self.register_tool(Arc::new(FnTool::new(spec, executor)), requires_confirmation);
    }

    /// Registers an MCP client (feature `mcp`, Python `register_mcp_client`):
    /// initialises it, lists its tools and registers the selected ones.
    ///
    /// # Errors
    ///
    /// Any [`RunError::Mcp`] of the client's initialize/tools listing.
    #[cfg(feature = "mcp")]
    pub async fn register_mcp_client(
        &mut self,
        client: Arc<dyn super::mcp::McpClient>,
        filter: Option<McpToolFilter>,
    ) -> Result<(), RunError> {
        client.initialize().await?;
        let tools = client.get_tools().await?;
        let filter = filter.unwrap_or_default();
        for tool in tools {
            let name = tool.function.name.clone();
            if !filter.include.is_empty() && !filter.include.contains(&name) {
                continue;
            }
            if filter.exclude.contains(&name) {
                continue;
            }
            let requires_confirmation = filter.requires_confirmation.contains(&name);
            self.register_tool(
                Arc::new(super::mcp::RunMcpTool::new(
                    name.clone(),
                    tool,
                    client.clone(),
                )),
                requires_confirmation,
            );
        }
        self.mcp_clients.push(client);
        Ok(())
    }

    /// Whether calls of `tool_name` require confirmation (Python
    /// `requires_confirmation`); default false.
    #[must_use]
    pub fn requires_confirmation(&self, tool_name: &str) -> bool {
        self.tool_configurations
            .get(tool_name)
            .is_some_and(|config| config.requires_confirmation)
    }

    /// Executes function calls through the registered tools (Python
    /// `execute_function_calls`). Returns an empty vec — stopping the run —
    /// when any call names an unregistered tool.
    ///
    /// # Errors
    ///
    /// [`RunError::ToolExecutionFailed`] when a tool fails and
    /// `continue_on_fn_error` is false.
    pub async fn execute_function_calls(
        &self,
        function_calls: &[FunctionCallEntry],
    ) -> Result<Vec<FunctionResultEntry>, RunError> {
        if !function_calls
            .iter()
            .all(|call| self.tools.contains_key(call.name.as_deref().unwrap_or("")))
        {
            return Ok(Vec::new());
        }
        let mut results = Vec::with_capacity(function_calls.len());
        for call in function_calls {
            let tool = self
                .tools
                .get(call.name.as_deref().unwrap_or(""))
                .ok_or_else(|| RunError::ToolNotRegistered {
                    name: call.name.clone().unwrap_or_default(),
                })?;
            results.push(
                create_function_result(call, tool.as_ref(), self.continue_on_fn_error).await?,
            );
        }
        Ok(results)
    }

    /// The wire tools of the context (Python `get_tools`).
    #[must_use]
    pub fn get_tools(&self) -> Vec<ConversationTool> {
        self.tools
            .values()
            .map(|tool| ConversationTool::Function(tool.tool().clone()))
            .collect()
    }

    /// The registered tool names.
    #[must_use]
    pub fn tool_names(&self) -> Vec<&str> {
        self.tools.keys().map(String::as_str).collect()
    }

    /// Prepares an agent request (Python `prepare_agent_request`): fetches
    /// the agent, updates it with the context's tools (existing function
    /// tools overridden by context tools are replaced) and the output
    /// format, and returns the agent id to start/append with.
    ///
    /// # Errors
    ///
    /// [`RunError::NoAgentId`] without an agent id, or any [`RunError::Api`].
    pub async fn prepare_agent_request(
        &self,
        agents: &AgentsV1,
        opts: &mistral_api::RequestOptions,
    ) -> Result<String, RunError> {
        let agent_id = self.agent_id.clone().ok_or(RunError::NoAgentId)?;
        let agent = agents.get(&agent_id, opts).await?;
        let mut updated: Vec<ConversationTool> = agent
            .tools
            .into_iter()
            .filter(|tool| match tool {
                ConversationTool::Function(function) => {
                    !self.tools.contains_key(&function.function.name)
                }
                _ => true,
            })
            .collect();
        updated.extend(self.get_tools());
        let mut request = crate::UpdateAgentRequest::default();
        request.tools = Some(updated);
        if let Some(response_format) = &self.output_format {
            request.completion_args = Some(CompletionArgs {
                response_format: Nullable::Value(response_format.clone()),
                ..Default::default()
            });
        }
        agents.update(&agent_id, &request, opts).await?;
        Ok(agent_id)
    }

    /// Prepares a model request (Python `prepare_model_request`): the model,
    /// the caller's tools plus the context's tools, the completion args
    /// (with the output format injected) and the instructions.
    ///
    /// # Errors
    ///
    /// [`RunError::NoModel`] without a model.
    pub fn prepare_model_request(
        &self,
        tools: Option<Vec<ConversationTool>>,
        completion_args: Option<CompletionArgs>,
        instructions: Option<String>,
    ) -> Result<ModelRequest, RunError> {
        let model = self.model.clone().ok_or(RunError::NoModel)?;
        let mut request_tools = tools.unwrap_or_default();
        request_tools.extend(self.get_tools());
        let mut completion_args = completion_args.unwrap_or_default();
        if let Some(response_format) = &self.output_format {
            completion_args.response_format = Nullable::Value(response_format.clone());
        }
        Ok(ModelRequest {
            model,
            tools: request_tools,
            completion_args,
            instructions,
        })
    }

    /// Closes the registered MCP clients (Python `__aexit__`).
    #[cfg(feature = "mcp")]
    pub async fn close(&self) {
        for client in &self.mcp_clients {
            let _ = client.close().await;
        }
    }
}

/// A prepared model request (Python `ModelRequestKwargs`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelRequest {
    /// The model.
    pub model: String,
    /// The tools: the caller's plus the context's.
    pub tools: Vec<ConversationTool>,
    /// The completion args, with the output format injected when set.
    pub completion_args: CompletionArgs,
    /// The system instructions.
    pub instructions: Option<String>,
}

/// The inputs of a run: a plain string or a list of entries and deferred
/// responses (Python `run_async(inputs=...)`).
#[derive(Clone, Debug, PartialEq)]
pub enum RunInputs {
    /// A plain text input, sent as one `message.input` user entry.
    Text(String),
    /// A list of entries and deferred tool call responses.
    Items(Vec<RunInput>),
}

impl RunInputs {
    /// A plain text input.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }
}

/// One item of [`RunInputs::Items`].
#[derive(Clone, Debug, PartialEq)]
pub enum RunInput {
    /// A conversation entry.
    Entry(Entry),
    /// An answer to a deferred tool call.
    Deferred(DeferredToolCallResponse),
}

/// Splits run inputs into conversation entries and deferred responses
/// (Python's deferred-inputs check in `run_async`/`run_stream_async`).
#[must_use]
pub fn split_inputs(inputs: &RunInputs) -> (Vec<Entry>, Vec<DeferredToolCallResponse>) {
    match inputs {
        RunInputs::Text(text) => (
            vec![Entry::MessageInput(crate::MessageInputEntry {
                role: Some("user".to_owned()),
                content: Some(crate::MessageContent::Text(text.clone())),
                ..Default::default()
            })],
            Vec::new(),
        ),
        RunInputs::Items(items) => {
            let mut entries = Vec::new();
            let mut deferred = Vec::new();
            for item in items {
                match item {
                    RunInput::Entry(entry) => entries.push(entry.clone()),
                    RunInput::Deferred(response) => deferred.push(response.clone()),
                }
            }
            (entries, deferred)
        }
    }
}

/// Builds the `start` request of a run from a prepared request.
#[must_use]
pub(crate) fn start_request(
    prepared: &PreparedRequest,
    inputs: Vec<Entry>,
    name: Option<String>,
    description: Option<String>,
) -> StartConversation {
    let mut request = StartConversation::new(ConversationInputs::Entries(inputs));
    match prepared {
        PreparedRequest::Agent { agent_id } => {
            request.agent_id = Nullable::Value(agent_id.clone());
        }
        PreparedRequest::Model(model_request) => {
            request.model = Nullable::Value(model_request.model.clone());
            if !model_request.tools.is_empty() {
                request.tools = Nullable::Value(model_request.tools.clone());
            }
            request.completion_args = Nullable::Value(model_request.completion_args.clone());
            if let Some(instructions) = &model_request.instructions {
                request.instructions = Nullable::Value(instructions.clone());
            }
        }
    }
    if let Some(name) = name {
        request.name = Nullable::Value(name);
    }
    if let Some(description) = description {
        request.description = Nullable::Value(description);
    }
    request
}

/// Builds the `append` request of a run iteration.
#[must_use]
pub(crate) fn append_request(
    inputs: Vec<Entry>,
    tool_confirmations: Option<Vec<crate::ToolCallConfirmation>>,
) -> AppendConversation {
    let mut request = AppendConversation::default();
    request.inputs = Some(ConversationInputs::Entries(inputs));
    if let Some(confirmations) = tool_confirmations {
        request.tool_confirmations = Nullable::Value(confirmations);
    }
    request
}

/// A validated run request: either an agent id or a prepared model request
/// (Python `AgentRequestKwargs | ModelRequestKwargs`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PreparedRequest {
    /// Run with this agent.
    Agent {
        /// The agent id.
        agent_id: String,
    },
    /// Run with this model request.
    Model(ModelRequest),
}

/// Validates a run (Python `_validate_run`): splits deferred responses,
/// builds the input entries and the run result, and prepares the agent or
/// model request.
pub(crate) async fn validate_run(
    ctx: &RunContext,
    agents: &AgentsV1,
    inputs: &RunInputs,
    instructions: Option<String>,
    tools: Option<Vec<ConversationTool>>,
    completion_args: Option<CompletionArgs>,
    opts: &mistral_api::RequestOptions,
) -> Result<
    (
        PreparedRequest,
        RunResult,
        Vec<Entry>,
        Option<Vec<crate::ToolCallConfirmation>>,
    ),
    RunError,
> {
    if ctx.model.is_some() && ctx.agent_id.is_some() {
        return Err(RunError::BothModelAndAgent);
    }
    let (mut input_entries, deferred_inputs) = split_inputs(inputs);
    let mut pending_tool_confirmations = None;
    if !deferred_inputs.is_empty() {
        let (processed, confirmations) =
            super::deferred::process_deferred_responses(ctx, &deferred_inputs).await?;
        input_entries.extend(processed);
        pending_tool_confirmations = confirmations;
    }
    let run_result = RunResult {
        input_entries: input_entries.clone(),
        conversation_id: ctx.conversation_id.clone(),
        output_entries: Vec::new(),
        files: Default::default(),
    };
    let prepared = if ctx.agent_id.is_some() {
        if tools.is_some() || completion_args.is_some() {
            return Err(RunError::ToolsWithAgent);
        }
        PreparedRequest::Agent {
            agent_id: ctx.prepare_agent_request(agents, opts).await?,
        }
    } else if ctx.model.is_some() {
        PreparedRequest::Model(ctx.prepare_model_request(tools, completion_args, instructions)?)
    } else {
        return Err(RunError::NoModelOrAgent);
    };
    Ok((
        prepared,
        run_result,
        input_entries,
        pending_tool_confirmations,
    ))
}
