//! Sends `GET /v1/models` with the API key from `MISTRAL_API_KEY` and prints
//! the status and body. The contract check compiles this example only; run
//! it against the real API with `cargo run -p mistral-api --example raw`.

use mistral_api::{Client, RawRequest, RequestOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), mistral_api::Error> {
    let client = Client::from_env()?;
    let response = client
        .send(RawRequest::get("/v1/models"), &RequestOptions::default())
        .await?;
    println!("status: {}", response.status);
    println!("body: {}", String::from_utf8_lossy(&response.body));
    Ok(())
}
