//! Runs one OCR request with the API key from `MISTRAL_API_KEY` and prints
//! the decoded response. The check compiles this example only; run it
//! against the real API with `cargo run -p mistral-api --example ocr`.

use mistral_api::ocr::{OcrDocument, OcrRequest};
use mistral_api::{Client, RequestOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::from_env()?;
    let request = OcrRequest::new(
        "mistral-ocr-latest",
        OcrDocument::DocumentUrl {
            document_url: "https://arxiv.org/pdf/2201.04234".to_owned(),
            document_name: Some("paper.pdf".to_owned()),
        },
    );
    let response = client
        .ocr()
        .process(&request, &RequestOptions::default())
        .await?;
    println!("{response:#?}");
    Ok(())
}
