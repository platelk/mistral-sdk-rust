//! The manual live tier of `mistral-api`: every test calls the real Mistral
//! API through `Client::from_env()`, so it is `#[ignore]`d and runs only with
//! `MISTRAL_API_KEY=... cargo test -p mistral-api --test live -- --ignored`.
//! A default `cargo test` never runs these tests and never calls Mistral.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "live test tier: expect() is the failure path"
)]

use mistral_api::chat::{ChatRequest, Message, ResponseFormat, content_text};
use mistral_api::ocr::{OcrDocument, OcrPages, OcrRequest};
use mistral_api::{Client, RequestOptions};
use serde::Deserialize;
use serde_json::json;

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_models_list() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let list = client
        .models()
        .list(&RequestOptions::default())
        .await
        .expect("models().list must succeed");
    assert!(!list.data.is_empty(), "models().list returned no model");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_chat() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let request = ChatRequest {
        max_tokens: Some(10),
        ..ChatRequest::new(
            "mistral-small-latest",
            vec![Message::user("Reply with the single word: pong")],
        )
    };
    let response = client
        .chat()
        .create(&request, &RequestOptions::default())
        .await
        .expect("chat().create must succeed");
    let choice = response
        .choices
        .first()
        .expect("chat response must have a first choice");
    let message = choice
        .message
        .as_ref()
        .expect("the first choice must carry a message");
    let text = content_text(
        message
            .content
            .as_ref()
            .expect("the message must carry content"),
    )
    .expect("content_text must gather the message text");
    assert!(!text.is_empty(), "the first choice's text is empty");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_create_json() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let schema = json!({
        "type": "object",
        "properties": { "answer": { "type": "integer" } },
        "required": ["answer"],
        "additionalProperties": false
    });
    let request = ChatRequest {
        response_format: Some(ResponseFormat::json_schema("answer", schema)),
        ..ChatRequest::new(
            "mistral-small-latest",
            vec![Message::user("What is 2+3? Answer in JSON.")],
        )
    };
    let answer: Answer = client
        .chat()
        .create_json(&request, &RequestOptions::default())
        .await
        .expect("chat().create_json must succeed");
    assert_eq!(answer.answer, 5, "2+3 must be answered as 5");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_embed_all() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let vectors = client
        .embeddings()
        .embed_all(
            "mistral-embed",
            &["hello", "world"],
            &RequestOptions::default(),
        )
        .await
        .expect("embeddings().embed_all must succeed");
    assert_eq!(vectors.len(), 2, "two inputs must give two vectors");
    let first = vectors.first().expect("the first vector must exist");
    let second = vectors.get(1).expect("the second vector must exist");
    assert_eq!(
        first.len(),
        second.len(),
        "the vectors must have equal length"
    );
    assert!(!first.is_empty(), "the vectors must have non-zero length");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_ocr() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let request = OcrRequest {
        pages: Some(OcrPages::List(vec![0])),
        ..OcrRequest::new(
            "mistral-ocr-latest",
            OcrDocument::DocumentUrl {
                document_url: "https://arxiv.org/pdf/1706.03762".to_owned(),
                document_name: None,
            },
        )
    };
    let response = client
        .ocr()
        .process(&request, &RequestOptions::default())
        .await
        .expect("ocr().process must succeed");
    assert!(
        !response.pages.is_empty(),
        "ocr must return at least one page"
    );
    let page = response.pages.first().expect("the first page must exist");
    let markdown = page
        .markdown
        .as_ref()
        .expect("the first page must carry markdown");
    assert!(!markdown.is_empty(), "the first page's markdown is empty");
}

#[derive(Deserialize)]
struct Answer {
    answer: i64,
}
