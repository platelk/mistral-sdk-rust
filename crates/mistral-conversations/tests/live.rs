//! The manual live tier of `mistral-conversations`: every test calls the real
//! Mistral API through `Client::from_env()`, so it is `#[ignore]`d and runs
//! only with `MISTRAL_API_KEY=... cargo test -p mistral-conversations --test live -- --ignored`
//! (or `scripts/run-live-tests.sh`). A default `cargo test` never runs these
//! tests and never calls Mistral. Ephemeral agents/conversations are deleted
//! at the end of each test; untitled 403/404 endpoints are logged as SKIP.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::collapsible_if,
    clippy::default_trait_access,
    missing_docs,
    reason = "live test tier: expect() is the failure path"
)]

use futures_util::StreamExt;
use mistral_api::chat::Message;
use mistral_api::{Client, Error, RequestOptions, StreamOptions};
use mistral_conversations::{
    AgentCompletionRequest, AgentsV1, AppendConversation, ConversationInputs, Conversations,
    CreateAgentRequest, ListAgents, ListConversations, StartConversation,
};

fn live_client() -> Client {
    Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier")
}

fn skip_if_untitled(label: &str, err: &Error) -> bool {
    if let Error::Api { status, .. } = err {
        if *status == 403 || *status == 404 {
            eprintln!("SKIP {label}: HTTP {status} (endpoint untitled on this key)");
            return true;
        }
    }
    false
}

macro_rules! unwrap_or_skip {
    ($label:expr, $res:expr) => {
        match $res {
            Ok(v) => v,
            Err(e) if skip_if_untitled($label, &e) => return,
            Err(e) => panic!("{}: {e}", $label),
        }
    };
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_agents_v1_complete() {
    let client = live_client();
    let agents = AgentsV1::new(client.clone());
    let agent = unwrap_or_skip!(
        "agents_crud.create",
        agents
            .create(
                &CreateAgentRequest::new("mistral-small-latest", "live-e2e-agent"),
                &RequestOptions::default()
            )
            .await
    );
    let agent_id = agent.id.clone().expect("created agent must have an id");
    let v1 = AgentsV1::new(client.clone());
    let req = AgentCompletionRequest::new(
        agent_id.clone(),
        vec![Message::user("Reply with the single word: pong")],
    );
    let response = unwrap_or_skip!(
        "agents_v1.complete",
        v1.complete(&req, &RequestOptions::default()).await
    );
    assert!(
        !response.choices.is_empty(),
        "agents_v1.complete must return a choice"
    );
    unwrap_or_skip!(
        "agents_crud.delete",
        agents.delete(&agent_id, &RequestOptions::default()).await
    );
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_agents_crud_lifecycle() {
    let client = live_client();
    let opts = RequestOptions::default();
    let agents = AgentsV1::new(client);
    let agent = unwrap_or_skip!(
        "agents_crud.create",
        agents
            .create(
                &CreateAgentRequest::new("mistral-small-latest", "live-e2e-crud"),
                &opts
            )
            .await
    );
    let id = agent.id.clone().expect("created agent must have an id");
    let got = unwrap_or_skip!("agents_crud.get", agents.get(&id, &opts).await);
    assert_eq!(got.id.as_deref(), Some(id.as_str()));
    let list = unwrap_or_skip!(
        "agents_crud.list",
        agents.list(&ListAgents::default(), &opts).await
    );
    assert!(
        !list.is_empty(),
        "agents list must not be empty after create"
    );
    unwrap_or_skip!("agents_crud.delete", agents.delete(&id, &opts).await);
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_conversations_lifecycle() {
    let client = live_client();
    let opts = RequestOptions::default();
    let conv = Conversations::new(client);
    let start = StartConversation::new(ConversationInputs::text("Say pong"));
    let created = unwrap_or_skip!("conversations.start", conv.start(&start, &opts).await);
    let id = created
        .conversation_id
        .clone()
        .expect("conversation must have an id");
    let _got = unwrap_or_skip!("conversations.get", conv.get(&id, &opts).await);
    let append = AppendConversation {
        inputs: Some(ConversationInputs::text("And then say pong again")),
        ..Default::default()
    };
    let appended = unwrap_or_skip!(
        "conversations.append",
        conv.append(&id, &append, &opts).await
    );
    assert_eq!(appended.conversation_id.as_deref(), Some(id.as_str()));
    let res = conv
        .append_stream(&id, &append, &StreamOptions::default())
        .await;
    let mut stream = unwrap_or_skip!("conversations.append_stream", res);
    let mut events = 0_usize;
    while let Some(event) = stream.next().await {
        let _ = event.expect("conversation stream event must decode");
        events += 1;
    }
    assert!(events > 0, "conversation stream must yield events");
    let list = unwrap_or_skip!(
        "conversations.list",
        conv.list(&ListConversations::default(), &opts).await
    );
    assert!(
        !list.is_empty(),
        "conversations list must contain the created one"
    );
    unwrap_or_skip!("conversations.delete", conv.delete(&id, &opts).await);
}
