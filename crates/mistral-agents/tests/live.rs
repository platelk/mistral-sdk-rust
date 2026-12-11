//! The manual live tier of `mistral-agents`: every test calls the real
//! Mistral Agents API v2 through `Client::from_env()`, so it is `#[ignore]`d
//! and runs only with
//! `MISTRAL_API_KEY=... cargo test -p mistral-agents --test live -- --ignored`.
//! A default `cargo test` never runs these tests and never calls Mistral.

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

use mistral_agents::Agents;
use mistral_agents::agents::ListAgents;
use mistral_agents::sessions::ListSessions;
use mistral_api::Client;

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_agents_list() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let agents = Agents::new(client);
    agents
        .agents()
        .list(&ListAgents::default())
        .await
        .expect("agents().list must succeed");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_sessions_list() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let agents = Agents::new(client);
    agents
        .sessions()
        .list(&ListSessions::default())
        .await
        .expect("sessions().list must succeed");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_controller_info() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let agents = Agents::new(client);
    agents
        .controller()
        .info()
        .await
        .expect("controller().info must succeed");
}
