//! Acceptance tests for the Conversations API v1 (`/v1/conversations*`, 11
//! endpoints incl. 3 SSE streams) against a stub server. Deterministic:
//! zero backoff base, no sleeps, no network beyond the loopback stub.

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

use futures_util::StreamExt;
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy, StreamOptions};
use mistral_conversations::{
    AppendConversation, Confirmation, Conversation, ConversationEventData, ConversationInputs,
    Conversations, Entry, ListConversations, RestartConversation, StartConversation,
    ToolCallConfirmation,
};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Value, json};

fn conversations(base: &str) -> Conversations {
    let client = Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap();
    Conversations::new(client)
}

fn response_json(conversation_id: &str) -> Value {
    json!({
        "object": "conversation.response",
        "conversation_id": conversation_id,
        "outputs": [
            {
                "type": "message.output",
                "object": "entry",
                "id": "e1",
                "role": "assistant",
                "content": "Hello!",
                "model": "mistral-large-latest",
                "future_field": {"kept": true},
            }
        ],
        "usage": {"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5},
    })
}

#[tokio::test]
async fn start_posts_inputs_and_decodes_the_response() {
    let stub = StubServer::start(vec![Reply::json(200, response_json("c1"))]).await;
    let mut req = StartConversation::new(ConversationInputs::text("hi"));
    req.model = Nullable::Value("mistral-large-latest".to_owned());
    req.store = Nullable::Value(true);
    let resp = conversations(&stub.base_url())
        .start(&req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.conversation_id.as_deref(), Some("c1"));
    assert_eq!(resp.outputs.len(), 1);
    assert!(matches!(resp.outputs[0], Entry::MessageOutput(_)));
    assert_eq!(resp.usage.as_ref().and_then(|u| u.total_tokens), Some(5));
    // Lenient round-trip: the unmodelled output field survives re-serialising.
    let value = serde_json::to_value(&resp).unwrap();
    assert_eq!(value["outputs"][0]["future_field"], json!({"kept": true}));

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/conversations");
    assert_eq!(reqs[0].header("accept"), Some("*/*"));
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["inputs"], json!("hi"));
    assert_eq!(body["model"], json!("mistral-large-latest"));
    assert_eq!(body["store"], json!(true));
    assert!(body.get("stream").is_none(), "start never sends stream");
}

#[tokio::test]
async fn start_rejects_an_extra_key_naming_a_typed_field() {
    let stub = StubServer::start(vec![]).await;
    let mut req = StartConversation::new(ConversationInputs::text("hi"));
    req.extra.insert("model".to_owned(), json!("x"));
    let err = conversations(&stub.base_url())
        .start(&req, &RequestOptions::default())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty(), "no request is sent");
}

#[tokio::test]
async fn start_stream_injects_stream_true_and_decodes_sse_events() {
    let body: Vec<Vec<u8>> = vec![
        b"event: conversation.response.started\ndata: {\"event\":\"conversation.response.started\",\"data\":{\"type\":\"conversation.response.started\",\"conversation_id\":\"c9\"}}\n\n".to_vec(),
        b"data: {\"event\":\"message.output.delta\",\"data\":{\"type\":\"message.output.delta\",\"id\":\"e1\",\"content\":\"Hel\",\"output_index\":0}}\n\n".to_vec(),
        b"data: {\"event\":\"brand.new\",\"data\":{\"type\":\"brand.new\",\"x\":1}}\n\n".to_vec(),
        b"data: {\"event\":\"conversation.response.done\",\"data\":{\"type\":\"conversation.response.done\",\"usage\":{\"total_tokens\":7}}}\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = conversations(&stub.base_url())
        .start_stream(
            &StartConversation::new(ConversationInputs::text("hi")),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(
        first.event.as_deref(),
        Some("conversation.response.started")
    );
    let data = first.data.unwrap();
    assert!(matches!(data, ConversationEventData::ResponseStarted(_)));
    assert_eq!(data.tag(), "conversation.response.started");

    let second = stream.next().await.unwrap().unwrap();
    let data = second.data.unwrap();
    assert!(matches!(data, ConversationEventData::MessageOutputDelta(_)));

    let third = stream.next().await.unwrap().unwrap();
    let data = third.data.unwrap();
    assert!(matches!(data, ConversationEventData::Unknown(_)));
    assert_eq!(data.tag(), "brand.new");

    let fourth = stream.next().await.unwrap().unwrap();
    match fourth.data.unwrap() {
        ConversationEventData::ResponseDone(event) => {
            assert_eq!(event.usage.and_then(|u| u.total_tokens), Some(7));
        }
        other => panic!("expected response.done, got {}", other.tag()),
    }
    assert!(stream.next().await.is_none());

    let reqs = stub.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/conversations");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(reqs[0].body.clone().unwrap()["stream"], json!(true));
}

#[tokio::test]
async fn list_sends_query_params_and_decodes_both_conversation_kinds() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!([
            {
                "object": "conversation",
                "id": "c1",
                "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-02T00:00:00Z",
                "agent_id": "ag1",
                "agent_version": 3,
                "name": "agent conv",
            },
            {
                "object": "conversation",
                "id": "c2",
                "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-02T00:00:00Z",
                "model": "mistral-large-latest",
                "instructions": "be brief",
            },
        ]),
    )])
    .await;
    let mut metadata = serde_json::Map::new();
    metadata.insert("team".to_owned(), json!("core"));
    let query = ListConversations {
        page: Some(1),
        page_size: Some(5),
        metadata: Some(metadata),
    };
    let list = conversations(&stub.base_url())
        .list(&query, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(list.len(), 2);
    assert!(matches!(list[0], Conversation::Agent(_)));
    assert!(matches!(list[1], Conversation::Model(_)));
    match &list[0] {
        Conversation::Agent(agent) => {
            assert_eq!(agent.agent_id.as_deref(), Some("ag1"));
            assert_eq!(agent.name, Nullable::Value("agent conv".to_owned()));
        }
        _ => panic!("expected agent conversation"),
    }

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    let path = &reqs[0].path;
    assert!(path.starts_with("/v1/conversations?"), "{path}");
    assert!(path.contains("page=1"), "{path}");
    assert!(path.contains("page_size=5"), "{path}");
    assert!(
        path.contains("metadata=%7B%22team%22%3A%22core%22%7D"),
        "metadata is JSON-encoded: {path}"
    );
}

#[tokio::test]
async fn list_without_query_sends_no_query_string() {
    let stub = StubServer::start(vec![Reply::json(200, json!([]))]).await;
    let list = conversations(&stub.base_url())
        .list(&ListConversations::default(), &RequestOptions::default())
        .await
        .unwrap();
    assert!(list.is_empty());
    assert_eq!(stub.requests()[0].path, "/v1/conversations");
}

#[tokio::test]
async fn get_decodes_one_conversation() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "object": "conversation",
            "id": "c1",
            "agent_id": "ag1",
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-02T00:00:00Z",
        }),
    )])
    .await;
    let conv = conversations(&stub.base_url())
        .get("c1", &RequestOptions::default())
        .await
        .unwrap();
    assert!(matches!(conv, Conversation::Agent(_)));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].path, "/v1/conversations/c1");
}

#[tokio::test]
async fn get_percent_encodes_the_id_and_rejects_bad_ids() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({"object": "conversation", "model": "m"}),
    )])
    .await;
    conversations(&stub.base_url())
        .get("a b/c", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(stub.requests()[0].path, "/v1/conversations/a%20b%2Fc");

    for bad in ["", ".", ".."] {
        let err = conversations(&stub.base_url())
            .get(bad, &RequestOptions::default())
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig { field: "id" }),
            "{bad}: {err:?}"
        );
    }
    assert_eq!(stub.requests().len(), 1, "bad ids never reach the wire");
}

#[tokio::test]
async fn delete_sends_delete_and_accepts_204() {
    let stub = StubServer::start(vec![Reply::bytes(204, Vec::new())]).await;
    conversations(&stub.base_url())
        .delete("c1", &RequestOptions::default())
        .await
        .unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "DELETE");
    assert_eq!(reqs[0].path, "/v1/conversations/c1");
}

#[tokio::test]
async fn append_posts_the_body_to_the_conversation_path() {
    let stub = StubServer::start(vec![Reply::json(200, response_json("c1"))]).await;
    let mut req = AppendConversation {
        inputs: Some(ConversationInputs::Entries(vec![Entry::FunctionResult(
            mistral_conversations::FunctionResultEntry {
                tool_call_id: Some("call_1".to_owned()),
                result: Some("42".to_owned()),
                ..Default::default()
            },
        )])),
        store: Some(true),
        tool_confirmations: Nullable::Value(vec![ToolCallConfirmation {
            tool_call_id: "call_2".to_owned(),
            confirmation: Confirmation::Allow,
            extra: serde_json::Map::default(),
        }]),
        ..Default::default()
    };
    req.extra.insert("custom".to_owned(), json!(1));
    let resp = conversations(&stub.base_url())
        .append("c1", &req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.conversation_id.as_deref(), Some("c1"));

    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/conversations/c1");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["inputs"][0]["type"], json!("function.result"));
    assert_eq!(body["inputs"][0]["tool_call_id"], json!("call_1"));
    assert_eq!(body["store"], json!(true));
    assert_eq!(
        body["tool_confirmations"][0]["confirmation"],
        json!("allow")
    );
    assert_eq!(body["custom"], json!(1));
    assert!(body.get("stream").is_none());
}

#[tokio::test]
async fn append_stream_injects_stream_true_on_the_conversation_path() {
    let body: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"conversation.response.done\",\"data\":{\"type\":\"conversation.response.done\"}}\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = conversations(&stub.base_url())
        .append_stream(
            "c1",
            &AppendConversation::default(),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let event = stream.next().await.unwrap().unwrap();
    assert!(matches!(
        event.data,
        Some(ConversationEventData::ResponseDone(_))
    ));
    assert!(stream.next().await.is_none());
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/conversations/c1");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(reqs[0].body.clone().unwrap()["stream"], json!(true));
}

#[tokio::test]
async fn history_decodes_entries() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "object": "conversation.history",
            "conversation_id": "c1",
            "entries": [
                {"type": "message.input", "object": "entry", "role": "user", "content": "hi", "id": "e1"},
                {"type": "message.output", "object": "entry", "role": "assistant", "content": "hello", "id": "e2"},
                {"type": "agent.handoff", "object": "entry", "id": "e3", "previous_agent_id": "a1", "previous_agent_name": "A", "next_agent_id": "a2", "next_agent_name": "B"},
            ],
        }),
    )])
    .await;
    let history = conversations(&stub.base_url())
        .history("c1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(history.conversation_id.as_deref(), Some("c1"));
    assert_eq!(history.entries.len(), 3);
    assert!(matches!(history.entries[0], Entry::MessageInput(_)));
    assert!(matches!(history.entries[1], Entry::MessageOutput(_)));
    assert!(matches!(history.entries[2], Entry::AgentHandoff(_)));
    assert_eq!(stub.requests()[0].path, "/v1/conversations/c1/history");
}

#[tokio::test]
async fn messages_decodes_message_entries() {
    let stub = StubServer::start(vec![Reply::json(
        200,
        json!({
            "object": "conversation.messages",
            "conversation_id": "c1",
            "messages": [
                {"type": "message.input", "object": "entry", "role": "user", "content": [{"type": "text", "text": "hi"}], "id": "e1"},
            ],
        }),
    )])
    .await;
    let messages = conversations(&stub.base_url())
        .messages("c1", &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(messages.messages.len(), 1);
    match &messages.messages[0] {
        Entry::MessageInput(entry) => match &entry.content {
            Some(mistral_conversations::MessageContent::Chunks(chunks)) => {
                assert!(matches!(
                    chunks[0],
                    mistral_conversations::ContentChunk::Text(_)
                ));
            }
            other => panic!("expected chunks, got {other:?}"),
        },
        other => panic!("expected message.input, got {}", other.tag()),
    }
    assert_eq!(stub.requests()[0].path, "/v1/conversations/c1/messages");
}

#[tokio::test]
async fn restart_posts_from_entry_id() {
    let stub = StubServer::start(vec![Reply::json(200, response_json("c1"))]).await;
    let mut req = RestartConversation::new("e2");
    req.inputs = Some(ConversationInputs::text("again"));
    let resp = conversations(&stub.base_url())
        .restart("c1", &req, &RequestOptions::default())
        .await
        .unwrap();
    assert_eq!(resp.conversation_id.as_deref(), Some("c1"));
    let reqs = stub.requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].path, "/v1/conversations/c1/restart");
    let body = reqs[0].body.clone().unwrap();
    assert_eq!(body["from_entry_id"], json!("e2"));
    assert_eq!(body["inputs"], json!("again"));
    assert!(body.get("stream").is_none());
}

#[tokio::test]
async fn restart_stream_injects_stream_true_on_the_restart_path() {
    let body: Vec<Vec<u8>> = vec![
        b"data: {\"event\":\"conversation.response.error\",\"data\":{\"type\":\"conversation.response.error\",\"message\":\"boom\",\"code\":500}}\n\n".to_vec(),
    ];
    let stub = StubServer::start(vec![
        Reply::chunks(200, body).with_header("content-type", "text/event-stream"),
    ])
    .await;
    let mut stream = conversations(&stub.base_url())
        .restart_stream(
            "c1",
            &RestartConversation::new("e2"),
            &StreamOptions::default(),
        )
        .await
        .unwrap();
    let event = stream.next().await.unwrap().unwrap();
    match event.data.unwrap() {
        ConversationEventData::ResponseError(err) => {
            assert_eq!(err.message.as_deref(), Some("boom"));
            assert_eq!(err.code, Some(500));
        }
        other => panic!("expected response.error, got {}", other.tag()),
    }
    assert!(stream.next().await.is_none());
    let reqs = stub.requests();
    assert_eq!(reqs[0].path, "/v1/conversations/c1/restart");
    assert_eq!(reqs[0].header("accept"), Some("text/event-stream"));
    assert_eq!(reqs[0].body.clone().unwrap()["stream"], json!(true));
    assert_eq!(reqs[0].body.clone().unwrap()["from_entry_id"], json!("e2"));
}

#[tokio::test]
async fn stream_error_status_is_returned_before_the_status_line() {
    let stub = StubServer::start(vec![Reply::json(422, json!({"detail": []}))]).await;
    let err = conversations(&stub.base_url())
        .start_stream(
            &StartConversation::new(ConversationInputs::text("hi")),
            &StreamOptions::default(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::Api { status: 422, .. } | Error::Validation { .. }
        ),
        "{err:?}"
    );
}
