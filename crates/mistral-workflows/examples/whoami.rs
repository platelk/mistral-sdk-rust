//! Fetch the worker info of the Mistral Workflows scheduler with a client
//! built from `MISTRAL_API_KEY` / `MISTRAL_API_BASE` and print it.

use mistral_workflows::whoami::fetch_worker_info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = mistral_api::Client::from_env()?;
    let info = fetch_worker_info(&client).await?;
    println!("{info:#?}");
    Ok(())
}
