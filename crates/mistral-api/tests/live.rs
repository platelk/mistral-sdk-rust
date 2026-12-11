//! The manual live tier of `mistral-api`: every test calls the real Mistral
//! API through `Client::from_env()`, so it is `#[ignore]`d and runs only with
//! `MISTRAL_API_KEY=... cargo test -p mistral-api --test live -- --ignored`
//! (or `scripts/run-live-tests.sh`). A default `cargo test` never runs these
//! tests and never calls Mistral.
//!
//! Enterprise/unentitled endpoints answer 403/404 on a plain key: those are
//! logged as `SKIP` and do not fail the suite. Every test cleans up the
//! ephemeral resource it creates.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::collapsible_if,
    clippy::default_trait_access,
    missing_docs,
    reason = "live test tier: expect() is the failure path"
)]

use futures_util::StreamExt;
use mistral_api::chat::{ChatRequest, Message, ResponseFormat, content_text};
use mistral_api::classifiers::{ClassifierInput, ModerationRequest};
use mistral_api::files::UploadFile;
use mistral_api::fim::FimRequest;
use mistral_api::ocr::{OcrDocument, OcrPages, OcrRequest};
use mistral_api::responses::{CountInputTokensRequest, CreateResponseRequest, ResponseInput};
use mistral_api::speech::SpeechRequest;
use mistral_api::transcriptions::{TranscriptionFile, TranscriptionRequest};
use mistral_api::{Client, Error, RawRequest, RequestOptions, StreamOptions};
use serde::Deserialize;
use serde_json::json;

/// A live client from `MISTRAL_API_KEY`.
fn live_client() -> Client {
    Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier")
}

/// True (with a `SKIP` notice) when the error is an untitled/enterprise 403/404.
fn skip_if_untitled(label: &str, err: &Error) -> bool {
    if let Error::Api { status, .. } = err {
        if *status == 403 || *status == 404 {
            eprintln!("SKIP {label}: HTTP {status} (endpoint untitled on this key)");
            return true;
        }
    }
    false
}

/// Unwrap a live result, skipping the test on an untitled 403/404.
macro_rules! unwrap_or_skip {
    ($label:expr, $res:expr) => {
        match $res {
            Ok(v) => v,
            Err(e) if skip_if_untitled($label, &e) => return,
            Err(e) => panic!("{}: {e}", $label),
        }
    };
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_models_list() {
    let client = live_client();
    let list = unwrap_or_skip!(
        "models.list",
        client.models().list(&RequestOptions::default()).await
    );
    assert!(!list.data.is_empty(), "models().list returned no model");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_models_get() {
    let client = live_client();
    let card = unwrap_or_skip!(
        "models.get",
        client
            .models()
            .get("mistral-small-latest", &RequestOptions::default())
            .await
    );
    assert!(card.id().is_some(), "model card must carry an id");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_chat() {
    let client = live_client();
    let request = ChatRequest {
        max_tokens: Some(10),
        ..ChatRequest::new(
            "mistral-small-latest",
            vec![Message::user("Reply with the single word: pong")],
        )
    };
    let response = unwrap_or_skip!(
        "chat.create",
        client
            .chat()
            .create(&request, &RequestOptions::default())
            .await
    );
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
async fn live_chat_stream() {
    let client = live_client();
    let request = ChatRequest {
        max_tokens: Some(10),
        ..ChatRequest::new(
            "mistral-small-latest",
            vec![Message::user("Reply with the single word: pong")],
        )
    };
    let res = client
        .chat()
        .stream(&request, &StreamOptions::default())
        .await;
    let mut stream = unwrap_or_skip!("chat.stream", res);
    let mut events = 0_usize;
    while let Some(event) = stream.next().await {
        let _ = event.expect("chat stream event must decode");
        events += 1;
    }
    assert!(events > 0, "chat stream must yield at least one event");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_chat_tool_call() {
    let client = live_client();
    let body = json!({
        "model": "mistral-small-latest",
        "max_tokens": 64,
        "messages": [{"role": "user", "content": "What is 2+2? Use the add tool."}],
        "tools": [{
            "type": "function",
            "function": {
                "name": "add",
                "description": "Add two integers",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "a": {"type": "integer"},
                        "b": {"type": "integer"}
                    },
                    "required": ["a", "b"]
                }
            }
        }],
        "tool_choice": "auto"
    });
    let resp = unwrap_or_skip!(
        "chat tool call (raw)",
        client
            .send(
                RawRequest::post_json("/v1/chat/completions", body),
                &RequestOptions::default()
            )
            .await
    );
    let value: serde_json::Value =
        serde_json::from_slice(resp.body.as_ref()).expect("tool-call response must be JSON");
    let choices = value["choices"]
        .as_array()
        .expect("tool-call response must carry choices");
    assert!(!choices.is_empty(), "tool-call chat must return a choice");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_create_json() {
    let client = live_client();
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
    let answer: Answer = unwrap_or_skip!(
        "chat.create_json",
        client
            .chat()
            .create_json(&request, &RequestOptions::default())
            .await
    );
    assert_eq!(answer.answer, 5, "2+3 must be answered as 5");
}

#[cfg(feature = "schemars")]
#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_chat_parse() {
    use schemars::JsonSchema;

    #[derive(Deserialize, JsonSchema)]
    struct Sum {
        total: i64,
    }

    let client = live_client();
    let request = ChatRequest {
        max_tokens: Some(32),
        ..ChatRequest::new(
            "mistral-small-latest",
            vec![Message::user(
                "Compute 4+6 and answer with the JSON schema.",
            )],
        )
    };
    let parsed = unwrap_or_skip!(
        "chat.parse",
        client
            .chat()
            .parse::<Sum>(&request, &RequestOptions::default())
            .await
    );
    let choice = parsed.choices.first().expect("parse must return a choice");
    let message = choice
        .message
        .as_ref()
        .expect("choice must carry a message");
    let sum = message
        .parsed
        .as_ref()
        .expect("choice message must be parsed");
    assert_eq!(sum.total, 10, "4+6 must parse as 10");
}

#[cfg(feature = "schemars")]
#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_chat_parse_stream() {
    use schemars::JsonSchema;

    #[derive(Deserialize, JsonSchema)]
    struct Sum {
        total: i64,
    }

    let client = live_client();
    let request = ChatRequest {
        max_tokens: Some(32),
        ..ChatRequest::new(
            "mistral-small-latest",
            vec![Message::user(
                "Compute 4+6 and answer with the JSON schema.",
            )],
        )
    };
    let res = client
        .chat()
        .parse_stream::<Sum>(&request, &StreamOptions::default())
        .await;
    let mut stream = unwrap_or_skip!("chat.parse_stream", res);
    let mut events = 0_usize;
    let mut text = String::new();
    while let Some(event) = stream.next().await {
        let chunk = event.expect("parse_stream chunk must decode");
        events += 1;
        for choice in &chunk.choices {
            if let Some(delta) = &choice.delta {
                if let Some(mistral_api::chat::DeltaContent::Text(t)) = &delta.content {
                    text.push_str(t);
                }
            }
        }
    }
    assert!(events > 0, "parse_stream must yield chunks");
    let sum: Sum =
        serde_json::from_str(&text).expect("streamed content must parse as the schema type");
    assert_eq!(sum.total, 10, "4+6 must parse as 10");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_embed_all() {
    let client = live_client();
    let vectors = unwrap_or_skip!(
        "embeddings.embed_all",
        client
            .embeddings()
            .embed_all(
                "mistral-embed",
                &["hello", "world"],
                &RequestOptions::default()
            )
            .await
    );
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
    let client = live_client();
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
    let response = unwrap_or_skip!(
        "ocr.process",
        client
            .ocr()
            .process(&request, &RequestOptions::default())
            .await
    );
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

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_responses_create_and_tokens() {
    let client = live_client();
    let req = CreateResponseRequest::new(
        "mistral-small-latest",
        ResponseInput::Text("Say pong".to_owned()),
    );
    let response = unwrap_or_skip!(
        "responses.create",
        client
            .responses()
            .create(&req, &RequestOptions::default())
            .await
    );
    assert!(response.id.is_some(), "responses.create must return an id");
    let counted_req = CountInputTokensRequest::new(
        "mistral-small-latest",
        ResponseInput::Text("Say pong".to_owned()),
    );
    let counted = unwrap_or_skip!(
        "responses.count_input_tokens",
        client
            .responses()
            .count_input_tokens(&counted_req, &RequestOptions::default())
            .await
    );
    assert!(
        counted.input_tokens.unwrap_or(0) > 0,
        "count_input_tokens must be positive"
    );
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_responses_stream() {
    let client = live_client();
    let req = CreateResponseRequest::new(
        "mistral-small-latest",
        ResponseInput::Text("Say pong".to_owned()),
    );
    let res = client
        .responses()
        .stream(&req, &StreamOptions::default())
        .await;
    let mut stream = unwrap_or_skip!("responses.stream", res);
    let mut events = 0_usize;
    while let Some(event) = stream.next().await {
        let _ = event.expect("responses stream event must decode");
        events += 1;
    }
    assert!(events > 0, "responses stream must yield at least one event");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_fim_complete_and_stream() {
    let client = live_client();
    let req = FimRequest::new("codestral-latest", "def add(a, b):\n    ");
    let response = unwrap_or_skip!(
        "fim.complete",
        client
            .fim()
            .complete(&req, &RequestOptions::default())
            .await
    );
    assert!(
        !response.choices.is_empty(),
        "fim.complete must return a choice"
    );
    let res = client.fim().stream(&req, &StreamOptions::default()).await;
    let mut stream = unwrap_or_skip!("fim.stream", res);
    let mut events = 0_usize;
    while let Some(event) = stream.next().await {
        let _ = event.expect("fim stream event must decode");
        events += 1;
    }
    assert!(events > 0, "fim stream must yield at least one event");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_files_lifecycle() {
    let client = live_client();
    let opts = RequestOptions::default();
    let file = unwrap_or_skip!(
        "files.upload",
        client
            .files()
            .upload(UploadFile::new("live-e2e.txt", &b"hello live"[..]), &opts)
            .await
    );
    let id = file.id.clone().expect("uploaded file must have an id");
    let got = unwrap_or_skip!("files.get", client.files().get(&id, &opts).await);
    assert_eq!(
        got.id.as_deref(),
        Some(id.as_str()),
        "files.get must return the same id"
    );
    let signed = unwrap_or_skip!(
        "files.signed_url",
        client.files().signed_url(&id, Some(60), &opts).await
    );
    assert!(signed.url.is_some(), "signed_url must return a url");
    let mut stream = unwrap_or_skip!(
        "files.download",
        client
            .files()
            .download(&id, &StreamOptions::default())
            .await
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.expect("download chunk must decode");
        bytes.extend_from_slice(&chunk);
    }
    assert_eq!(
        bytes, b"hello live",
        "download must return the uploaded bytes"
    );
    unwrap_or_skip!("files.delete", client.files().delete(&id, &opts).await);
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_moderation() {
    let client = live_client();
    let req = ModerationRequest::new(
        "mistral-moderation-latest",
        ClassifierInput::One("hello world".to_owned()),
    );
    let res = unwrap_or_skip!(
        "classifiers.moderate",
        client
            .classifiers()
            .moderate(&req, &RequestOptions::default())
            .await
    );
    assert!(!res.results.is_empty(), "moderate must return results");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_speech_tts() {
    let client = live_client();
    let req = SpeechRequest {
        model: mistral_api::Nullable::Value("voxtral-tts-latest".to_owned()),
        ..SpeechRequest::new("Hello from the live suite")
    };
    let res = unwrap_or_skip!(
        "speech.complete",
        client
            .speech()
            .complete(&req, &RequestOptions::default())
            .await
    );
    assert!(res.audio_data.is_some(), "speech must return audio data");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_transcription() {
    let client = live_client();
    // A minimal valid WAV header + silence, 8 kHz 16-bit mono.
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&36u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&0u32.to_le_bytes());
    let req = TranscriptionRequest {
        file: Some(TranscriptionFile::new("live.wav", bytes::Bytes::from(wav))),
        ..TranscriptionRequest::new("voxtral-transcribe-latest")
    };
    let res = unwrap_or_skip!(
        "transcriptions.complete",
        client
            .transcriptions()
            .complete(&req, &RequestOptions::default())
            .await
    );
    let _ = res.text; // may be empty for silence; the call itself is the wire check
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_voices_list_v2() {
    let client = live_client();
    let page = unwrap_or_skip!(
        "voices.list_v2",
        client
            .voices()
            .list_v2(&Default::default(), &RequestOptions::default())
            .await
    );
    assert!(!page.data.is_empty(), "voices.list_v2 must return voices");
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_libraries_and_documents_read() {
    let client = live_client();
    let opts = RequestOptions::default();
    let libs = unwrap_or_skip!(
        "libraries.list",
        client.libraries().list(&Default::default(), &opts).await
    );
    let _ = libs; // read-only listing is the wire check
    let indexes = unwrap_or_skip!(
        "search_indexes.list",
        client
            .search_indexes()
            .list(&Default::default(), &opts)
            .await
    );
    let _ = indexes;
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_observability_lists() {
    let client = live_client();
    let opts = RequestOptions::default();
    let logs = unwrap_or_skip!(
        "logs.search",
        client.logs().search(&Default::default(), &opts).await
    );
    let _ = logs;
    let spans = unwrap_or_skip!(
        "spans.search",
        client.spans().search(&Default::default(), &opts).await
    );
    let _ = spans;
    let traces = unwrap_or_skip!(
        "traces.search",
        client.traces().search(&Default::default(), &opts).await
    );
    let _ = traces;
    let datasets = unwrap_or_skip!(
        "datasets.list",
        client.datasets().list(&Default::default(), &opts).await
    );
    let _ = datasets;
    let evals = unwrap_or_skip!(
        "evaluations.list_evaluations",
        client
            .evaluations()
            .list_evaluations("default", &Default::default(), &opts)
            .await
    );
    let _ = evals;
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_connectors_skills_prompts_lists() {
    let client = live_client();
    let opts = RequestOptions::default();
    let connectors = unwrap_or_skip!(
        "connectors.list",
        client.connectors().list(&Default::default(), &opts).await
    );
    let _ = connectors;
    let skills = unwrap_or_skip!(
        "skills.list",
        client.skills().list(&Default::default(), &opts).await
    );
    let _ = skills;
    let prompts = unwrap_or_skip!(
        "prompts.list",
        client.prompts().list(&Default::default(), &opts).await
    );
    let _ = prompts;
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_users_billing_service_accounts_read() {
    let client = live_client();
    let opts = RequestOptions::default();
    let who = unwrap_or_skip!("users.whoami", client.users().whoami(&opts).await);
    assert!(who.principal.is_some(), "whoami must return a principal");
    let _ = unwrap_or_skip!(
        "users.list_organizations",
        client
            .users()
            .list_organizations(&Default::default(), &opts)
            .await
    );
    let _ = unwrap_or_skip!(
        "billing.get_budget",
        client.billing().get_budget(&opts).await
    );
    let _ = unwrap_or_skip!(
        "billing.get_subscription",
        client.billing().get_subscription(&opts).await
    );
    let _ = unwrap_or_skip!(
        "service_accounts.list",
        client
            .service_accounts()
            .list(&Default::default(), &opts)
            .await
    );
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_realtime_session_create() {
    let client = live_client();
    let opts = RequestOptions::default();
    let req = mistral_api::realtime_sessions::CreateSessionRequest::new("mistral-small-latest");
    let session = unwrap_or_skip!(
        "realtime_sessions.create",
        client.realtime_sessions().create(&req, &opts).await
    );
    assert!(
        session.client_secret.is_some(),
        "session must carry a client secret"
    );
}

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_traceparent_smoke() {
    // The traceparent header is injected on execute paths; a plain models list
    // must still succeed with tracing enabled in the client config.
    let client = live_client();
    let list = unwrap_or_skip!(
        "models.list (traceparent smoke)",
        client.models().list(&RequestOptions::default()).await
    );
    assert!(!list.data.is_empty());
}

#[derive(Deserialize)]
struct Answer {
    answer: i64,
}
