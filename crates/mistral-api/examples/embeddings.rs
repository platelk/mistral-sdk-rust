//! Embeds two short strings through `Embeddings::embed_all` and prints the
//! length of each returned vector, then the vectors themselves. The
//! contract check compiles this example only; run it against the real API
//! with `cargo run -p mistral-api --example embeddings`.

use mistral_api::{Client, RequestOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::from_env()?;
    let vectors = client
        .embeddings()
        .embed_all(
            "mistral-embed",
            &["the quick brown fox", "jumps over the lazy dog"],
            &RequestOptions::default(),
        )
        .await?;
    for vector in &vectors {
        println!("embedding length: {}", vector.len());
    }
    println!("{vectors:#?}");
    Ok(())
}
