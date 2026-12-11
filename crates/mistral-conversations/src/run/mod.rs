//! The client-side run loop (W3-5, port of client-python `extra/run/` +
//! the custom `run_async`/`run_stream_async` of `client/conversations.py`).
//!
//! [`RunContext`] holds the model/agent, the registered tools and the
//! confirmation configuration; [`Conversations::run`] runs a conversation to
//! completion executing local tools, [`Conversations::run_stream`] does the
//! same while streaming every event. Tool calls that need confirmation stop
//! the run with [`RunError::Deferred`]; answer with
//! [`DeferredToolCallResponse`]s passed back as [`RunInputs`].
//!
//! With feature `mcp`, [`mcp`] adds the MCP client integration (port of
//! client-python `extra/mcp/`): a JSON-RPC session over stdio, SSE or
//! streamable-HTTP transports plus the OAuth helpers.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_conversations::run::RunError> {
//! use mistral_api::{ApiKey, Client, RequestOptions};
//! use mistral_conversations::{Conversations, run::{RunContext, RunInputs, ToolSpec}};
//! use serde_json::json;
//!
//! let client = Client::builder(ApiKey::new("k".to_owned()))
//!     .base_url("https://api.mistral.ai")
//!     .build()?;
//! let conversations = Conversations::new(client);
//! let mut ctx = RunContext::new().with_model("mistral-large-latest");
//! ctx.register_fn(
//!     ToolSpec::new("get_weather", "Get the weather", json!({"type":"object","properties":{"city":{"type":"string"}}})),
//!     |args| async move { Ok(format!("sunny in {}", args["city"])) },
//!     false,
//! );
//! let result = conversations
//!     .run(&mut ctx, RunInputs::text("Weather in Paris?"), &RequestOptions::default())
//!     .await?;
//! println!("{}", result.output_as_text()?);
//! # Ok(())
//! # }
//! ```

mod context;
mod deferred;
mod error;
mod result;
mod tools;

#[cfg(feature = "mcp")]
pub mod mcp;

use std::collections::{BTreeMap, VecDeque};

use futures_util::StreamExt;
use futures_util::stream::{self, Stream};
use mistral_api::{RequestOptions, StreamOptions};

use crate::{AgentsV1, ConversationEvent, ConversationEventData, Conversations, Entry};

#[cfg(feature = "mcp")]
pub use context::McpToolFilter;
pub use context::{ModelRequest, RunContext, RunInput, RunInputs, ToolConfiguration, split_inputs};
use context::{PreparedRequest, append_request, start_request, validate_run};
pub use deferred::{
    DeferralReason, DeferredToolCallConfirmation, DeferredToolCallEntry, DeferredToolCallRejection,
    DeferredToolCallResponse, DeferredToolCalls, is_server_deferred, process_deferred_responses,
};
pub use error::RunError;
pub use result::{
    FunctionResultEvent, RunFile, RunResult, RunStreamItem, as_text, reconstitute_entries,
    reconstitute_message_content,
};
pub use tools::{
    FnTool, RunTool, ToolFuture, ToolSpec, create_function_result, fn_tool, get_function_calls,
};

impl Conversations {
    /// Runs a conversation with the given inputs and context, executing
    /// local tools until no more function calls remain (Python
    /// `run_async`). The run stops with [`RunError::Deferred`] when a tool
    /// call needs confirmation.
    ///
    /// # Errors
    ///
    /// Any [`RunError`]: validation failures before the first request,
    /// [`RunError::Api`] from the transport, [`RunError::ToolExecutionFailed`]
    /// from a failing tool, or [`RunError::Deferred`] when confirmation is
    /// required.
    pub async fn run(
        &self,
        run_ctx: &mut RunContext,
        inputs: RunInputs,
        opts: &RequestOptions,
    ) -> Result<RunResult, RunError> {
        let agents = AgentsV1::new(self.client.clone());
        let (prepared, mut run_result, mut input_entries, mut pending_confirmations) =
            validate_run(run_ctx, &agents, &inputs, None, None, None, opts).await?;
        loop {
            let response = if run_ctx.conversation_id.is_none() {
                let request = start_request(&prepared, input_entries.clone(), None, None);
                self.start(&request, opts).await?
            } else {
                let id = run_ctx.conversation_id.clone().unwrap_or_default();
                let request = append_request(input_entries.clone(), pending_confirmations.take());
                self.append(&id, &request, opts).await?
            };
            if run_ctx.conversation_id.is_none() {
                run_ctx.conversation_id = response.conversation_id.clone();
                run_result.conversation_id = response.conversation_id.clone();
            }
            run_ctx.request_count += 1;
            run_result
                .output_entries
                .extend(response.outputs.iter().cloned());
            let function_calls = get_function_calls(&response.outputs);
            if function_calls.is_empty() {
                break;
            }
            let mut to_defer = Vec::new();
            let mut to_execute = Vec::new();
            for call in &function_calls {
                if run_ctx.requires_confirmation(call.name.as_deref().unwrap_or(""))
                    || is_server_deferred(call)
                {
                    to_defer.push(call.clone());
                } else {
                    to_execute.push(call.clone());
                }
            }
            let mut function_results = Vec::new();
            if !to_execute.is_empty() {
                function_results = run_ctx.execute_function_calls(&to_execute).await?;
                for result in &function_results {
                    run_result
                        .output_entries
                        .push(Entry::FunctionResult(result.clone()));
                }
                input_entries = function_results
                    .iter()
                    .map(|result| Entry::FunctionResult(result.clone()))
                    .collect();
            }
            if !to_defer.is_empty() {
                return Err(RunError::Deferred(DeferredToolCalls {
                    conversation_id: run_ctx.conversation_id.clone(),
                    deferred: to_defer
                        .iter()
                        .map(|call| {
                            DeferredToolCallEntry::new(
                                call.clone(),
                                if is_server_deferred(call) {
                                    DeferralReason::ServerSideConfirmationRequired
                                } else {
                                    DeferralReason::ConfirmationRequired
                                },
                            )
                        })
                        .collect(),
                    output_entries: run_result.output_entries.clone(),
                    executed_results: function_results,
                }));
            }
            if to_execute.is_empty() || function_results.is_empty() {
                break;
            }
        }
        Ok(run_result)
    }

    /// Like [`Conversations::run`], but streams every conversation event
    /// and `function.result` event; the last item is
    /// [`RunStreamItem::Done`] with the final [`RunResult`] (Python
    /// `run_stream_async`).
    ///
    /// # Errors
    ///
    /// Any [`RunError`] of [`Conversations::run`], before the stream starts.
    pub async fn run_stream(
        &self,
        run_ctx: RunContext,
        inputs: RunInputs,
        opts: &StreamOptions,
    ) -> Result<impl Stream<Item = Result<RunStreamItem, RunError>> + use<>, RunError> {
        let agents = AgentsV1::new(self.client.clone());
        let request_opts = RequestOptions::default();
        let (prepared, run_result, input_entries, pending_confirmations) =
            validate_run(&run_ctx, &agents, &inputs, None, None, None, &request_opts).await?;
        let state = StreamState {
            conversations: self.clone(),
            run_ctx,
            prepared,
            run_result,
            current_entries: input_entries,
            pending_confirmations,
            queue: VecDeque::new(),
            finished: false,
        };
        let opts = opts.clone();
        Ok(stream::unfold(state, move |mut state| {
            let opts = opts.clone();
            async move {
                loop {
                    if let Some(item) = state.queue.pop_front() {
                        return Some((Ok(item), state));
                    }
                    if state.finished {
                        return None;
                    }
                    match state.step(&opts).await {
                        Ok(()) => {}
                        Err(error) => {
                            state.finished = true;
                            return Some((Err(error), state));
                        }
                    }
                }
            }
        }))
    }
}

/// The mutable state of a [`Conversations::run_stream`] stream.
struct StreamState {
    conversations: Conversations,
    run_ctx: RunContext,
    prepared: PreparedRequest,
    run_result: RunResult,
    current_entries: Vec<Entry>,
    pending_confirmations: Option<Vec<crate::ToolCallConfirmation>>,
    queue: VecDeque<RunStreamItem>,
    finished: bool,
}

impl StreamState {
    /// Performs one request (start or append) of the run, queueing the
    /// streamed events and driving tool execution.
    async fn step(&mut self, opts: &StreamOptions) -> Result<(), RunError> {
        let mut tracker: BTreeMap<u32, Vec<ConversationEventData>> = BTreeMap::new();
        let stream = if self.run_ctx.conversation_id.is_none() {
            let request = start_request(&self.prepared, self.current_entries.clone(), None, None);
            self.conversations.start_stream(&request, opts).await?
        } else {
            let id = self.run_ctx.conversation_id.clone().unwrap_or_default();
            let request = append_request(
                self.current_entries.clone(),
                self.pending_confirmations.take(),
            );
            self.conversations
                .append_stream(&id, &request, opts)
                .await?
        };
        let mut stream = Box::pin(stream);
        while let Some(event) = stream.next().await {
            let event = event?;
            if let Some(ConversationEventData::ResponseStarted(started)) = &event.data {
                if self.run_ctx.conversation_id.is_none() {
                    self.run_ctx.conversation_id = started.conversation_id.clone();
                    self.run_result.conversation_id = started.conversation_id.clone();
                }
            }
            if let Some(data) = &event.data {
                if let Some(output_index) = output_index_of(data) {
                    tracker.entry(output_index).or_default().push(data.clone());
                }
            }
            self.queue.push_back(RunStreamItem::Event(event));
        }
        self.run_ctx.request_count += 1;
        let outputs = reconstitute_entries(&tracker);
        self.run_result
            .output_entries
            .extend(outputs.iter().cloned());
        let function_calls = get_function_calls(&outputs);
        if function_calls.is_empty() {
            self.finished = true;
            self.queue
                .push_back(RunStreamItem::Done(self.run_result.clone()));
            return Ok(());
        }
        let mut to_defer = Vec::new();
        let mut to_execute = Vec::new();
        for call in &function_calls {
            if self
                .run_ctx
                .requires_confirmation(call.name.as_deref().unwrap_or(""))
                || is_server_deferred(call)
            {
                to_defer.push(call.clone());
            } else {
                to_execute.push(call.clone());
            }
        }
        let mut function_results = Vec::new();
        if !to_execute.is_empty() {
            function_results = self.run_ctx.execute_function_calls(&to_execute).await?;
            for result in &function_results {
                self.run_result
                    .output_entries
                    .push(Entry::FunctionResult(result.clone()));
                self.queue.push_back(RunStreamItem::FunctionResult(
                    FunctionResultEvent::from_result(result),
                ));
            }
            self.current_entries = function_results
                .iter()
                .map(|result| Entry::FunctionResult(result.clone()))
                .collect();
        }
        if !to_defer.is_empty() {
            self.finished = true;
            return Err(RunError::Deferred(DeferredToolCalls {
                conversation_id: self.run_ctx.conversation_id.clone(),
                deferred: to_defer
                    .iter()
                    .map(|call| {
                        DeferredToolCallEntry::new(
                            call.clone(),
                            if is_server_deferred(call) {
                                DeferralReason::ServerSideConfirmationRequired
                            } else {
                                DeferralReason::ConfirmationRequired
                            },
                        )
                    })
                    .collect(),
                output_entries: self.run_result.output_entries.clone(),
                executed_results: function_results,
            }));
        }
        if to_execute.is_empty() || function_results.is_empty() {
            self.finished = true;
            self.queue
                .push_back(RunStreamItem::Done(self.run_result.clone()));
        }
        Ok(())
    }
}

/// The `output_index` of a stream event payload, when it carries one.
fn output_index_of(data: &ConversationEventData) -> Option<u32> {
    match data {
        ConversationEventData::MessageOutputDelta(event) => event.output_index,
        ConversationEventData::FunctionCallDelta(event) => event.output_index,
        ConversationEventData::ToolExecutionStarted(event) => event.output_index,
        ConversationEventData::ToolExecutionDelta(event) => event.output_index,
        ConversationEventData::ToolExecutionDone(event) => event.output_index,
        ConversationEventData::AgentHandoffStarted(event) => event.output_index,
        ConversationEventData::AgentHandoffDone(event) => event.output_index,
        _ => None,
    }
}

/// The event of a streamed conversation, re-exported for convenience.
pub type RunEvent = ConversationEvent;
