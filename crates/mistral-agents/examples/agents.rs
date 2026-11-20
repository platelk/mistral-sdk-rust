//! Lists the agents of the configured API key and prints the page. Run by
//! hand with `MISTRAL_API_KEY` set; never run by the tests.

use mistral_agents::Agents;
use mistral_agents::agents::ListAgents;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let agents = Agents::new(mistral_api::Client::from_env()?);
    let page = agents.agents().list(&ListAgents::default()).await?;
    println!("agents: {page:#?}");
    Ok(())
}
