//! Lists the available models with the API key from `MISTRAL_API_KEY`,
//! prints each model card's id, then the decoded list. The check compiles
//! this example only; run it against the real API with
//! `cargo run -p mistral-api --example models`.

use mistral_api::{Client, RequestOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::from_env()?;
    let list = client.models().list(&RequestOptions::default()).await?;
    for card in &list.data {
        println!("{}", card.id().unwrap_or("<no id>"));
    }
    println!("{list:#?}");
    Ok(())
}
