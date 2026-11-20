//! Sends one chat completion with the API key from `MISTRAL_API_KEY` and
//! prints the decoded response. The check compiles this example only; run it
//! against the real API with `cargo run -p mistral-api --example chat`.

use mistral_api::chat::{ChatRequest, Message};
use mistral_api::{Client, RequestOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::from_env()?;
    let request = ChatRequest::new(
        "mistral-small-latest",
        vec![Message::user("Say hello in one word.")],
    );
    let response = client
        .chat()
        .create(&request, &RequestOptions::default())
        .await?;
    println!("{response:#?}");
    Ok(())
}
