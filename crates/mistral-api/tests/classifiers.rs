//! Acceptance tests for moderations and classifications
//! (`POST /v1/moderations`, `POST /v1/classifications`) against a stub
//! server.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::chat::{Message, MessageContent};
use mistral_api::classifiers::{
    ChatClassificationInput, ChatClassificationRequest, ChatModerationInput, ChatModerationRequest,
    ClassificationRequest, ClassifierInput, InstructRequest, ModerationRequest,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::json;

fn client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

#[tokio::test]
async fn moderate_posts_input_and_decodes_results() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "modr-1",
            "model": "mistral-moderation-latest",
            "results": [
                {"categories": {"sexual": false, "hate": false}, "category_scores": {"sexual": 0.01, "hate": 0.02}, "future": 1}
            ],
        }),
    )])
    .await;
    let mut req = ModerationRequest::new(
        "mistral-moderation-latest",
        ClassifierInput::Many(vec!["hello".to_owned(), "bye".to_owned()]),
    );
    let mut queries = std::collections::BTreeMap::new();
    queries.insert("q1".to_owned(), "is it rude?".to_owned());
    req.queries = Nullable::Value(queries);
    let resp = client(&stub.base_url())
        .classifiers()
        .moderate(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.id.as_deref(), Some("modr-1"));
    assert_eq!(resp.results.len(), 1);
    assert_eq!(
        resp.results[0]
            .categories
            .as_ref()
            .and_then(|c| c.get("hate")),
        Some(&false)
    );
    // Lenient round-trip: the unmodelled result field survives.
    assert_eq!(
        serde_json::to_value(&resp).unwrap()["results"][0]["future"],
        json!(1)
    );

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/moderations");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("mistral-moderation-latest"));
    assert_eq!(body["input"], json!(["hello", "bye"]));
    assert_eq!(body["queries"], json!({"q1": "is it rude?"}));
}

#[tokio::test]
async fn classify_posts_input_and_decodes_scores() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "cls-1",
            "model": "my-classifier",
            "results": [{"intent": {"scores": {"question": 0.9, "statement": 0.1}}}]
        }),
    )])
    .await;
    let req = ClassificationRequest::new("my-classifier", ClassifierInput::One("hi".to_owned()));
    let resp = client(&stub.base_url())
        .classifiers()
        .classify(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.results.len(), 1);
    let scores = &resp.results[0]["intent"].scores;
    assert_eq!(scores.get("question"), Some(&0.9));

    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/classifications");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["input"], json!("hi"));
}

#[tokio::test]
async fn extra_key_naming_a_typed_field_is_rejected() {
    let stub = StubServer::start(vec![]).await;
    let mut req = ModerationRequest::new("m", ClassifierInput::One("x".to_owned()));
    req.extra.insert("input".to_owned(), json!("y"));
    let err = client(&stub.base_url())
        .classifiers()
        .moderate(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}

fn user_message(text: &str) -> Message {
    Message::User {
        content: MessageContent::Text(text.to_owned()),
    }
}

#[tokio::test]
async fn moderate_chat_posts_a_message_list_under_input() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "id": "modr-2",
            "model": "mistral-moderation-latest",
            "results": [{"categories": {"hate": false}}],
        }),
    )])
    .await;
    let req = ChatModerationRequest::new(
        "mistral-moderation-latest",
        ChatModerationInput::Chat(vec![user_message("hello"), user_message("bye")]),
    );
    let resp = client(&stub.base_url())
        .classifiers()
        .moderate_chat(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.id.as_deref(), Some("modr-2"));
    assert_eq!(resp.results.len(), 1);

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/chat/moderations");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("mistral-moderation-latest"));
    assert_eq!(
        body["input"],
        json!([
            {"role": "user", "content": "hello"},
            {"role": "user", "content": "bye"},
        ])
    );
}

#[tokio::test]
async fn moderate_chat_accepts_a_batch_of_chats() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"id": "modr-3", "results": []}),
    )])
    .await;
    let req = ChatModerationRequest::new(
        "m",
        ChatModerationInput::Batch(vec![
            vec![user_message("a")],
            vec![user_message("b"), user_message("c")],
        ]),
    );
    client(&stub.base_url())
        .classifiers()
        .moderate_chat(&req, &RequestOptions::default())
        .await
        .unwrap();
    let body = stub.requests()[0].body.clone().unwrap();
    assert_eq!(
        body["input"],
        json!([
            [{"role": "user", "content": "a"}],
            [{"role": "user", "content": "b"}, {"role": "user", "content": "c"}],
        ])
    );
}

#[tokio::test]
async fn classify_chat_posts_one_or_many_instruct_requests() {
    let stub = StubServer::start(vec![
        Reply::json(
            200,
            json!({"id": "cls-2", "results": [{"intent": {"scores": {"question": 0.9}}}]}),
        ),
        Reply::json(200, json!({"id": "cls-3", "results": []})),
    ])
    .await;
    let api = client(&stub.base_url());
    let opts = RequestOptions::default();

    let one = ChatClassificationRequest::new(
        "my-classifier",
        ChatClassificationInput::One(InstructRequest {
            messages: vec![user_message("hi")],
            extra: serde_json::Map::new(),
        }),
    );
    let resp = api.classifiers().classify_chat(&one, &opts).await.unwrap();
    assert_eq!(resp.results.len(), 1);

    let many = ChatClassificationRequest::new(
        "my-classifier",
        ChatClassificationInput::Many(vec![
            InstructRequest {
                messages: vec![user_message("a")],
                extra: serde_json::Map::new(),
            },
            InstructRequest {
                messages: vec![user_message("b")],
                extra: serde_json::Map::new(),
            },
        ]),
    );
    api.classifiers().classify_chat(&many, &opts).await.unwrap();

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/chat/classifications");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["model"], json!("my-classifier"));
    assert_eq!(
        body["input"],
        json!({"messages": [{"role": "user", "content": "hi"}]})
    );
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(
        body["input"],
        json!([
            {"messages": [{"role": "user", "content": "a"}]},
            {"messages": [{"role": "user", "content": "b"}]},
        ])
    );
}

#[tokio::test]
async fn chat_extra_key_naming_a_typed_field_is_rejected() {
    let stub = StubServer::start(vec![]).await;
    let mut req = ChatModerationRequest::new("m", ChatModerationInput::Chat(vec![]));
    req.extra.insert("model".to_owned(), json!("other"));
    let err = client(&stub.base_url())
        .classifiers()
        .moderate_chat(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let mut req = ChatClassificationRequest::new("m", ChatClassificationInput::Many(vec![]));
    req.extra.insert("input".to_owned(), json!("y"));
    let err = client(&stub.base_url())
        .classifiers()
        .classify_chat(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}
