//! Lists the workspace's files with the API key from `MISTRAL_API_KEY` and
//! prints the decoded list. The check compiles this example only; run it
//! against the real API with `cargo run -p mistral-api --example files`.

use mistral_api::files::ListFiles;
use mistral_api::{Client, RequestOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::from_env()?;
    let list = client
        .files()
        .list(&ListFiles::default(), &RequestOptions::default())
        .await?;
    println!("{list:#?}");
    Ok(())
}
