# mistral-sdk-rust

Generic, reusable Rust crates for Mistral AI: the HTTP API (chat, embeddings,
OCR, files, models), Workflows, Agents and sandboxes. No application types:
each crate ships typed requests/responses, async I/O, retry and rate-limit
handling, and an in-memory fake for tests.

First consumer: [hivemind-v2](https://github.com/platelk/hivemind-v2).

## mistral-api

The HTTP API core: `Client`/`ClientBuilder` with bearer auth, retries and
rate-limit handling, plus typed endpoint modules for chat completions,
embeddings, OCR, files and models. Sample from `examples/chat.rs`:

```rust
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
```

## mistral-agents

Typed client for the Mistral Agents API v2: agent CRUD, sessions with their
SSE event stream, and session callbacks, all built on `mistral-api`'s
transport. Sample from `examples/agents.rs`:

```rust
use mistral_agents::Agents;
use mistral_agents::agents::ListAgents;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let agents = Agents::new(mistral_api::Client::from_env()?);
    let page = agents.agents().list(&ListAgents::default()).await?;
    println!("agents: {page:#?}");
    Ok(())
}
```

## mistral-workflows

Worker building blocks for Mistral Workflows: the whoami handshake, the
`json`/`wf_v1` payload codec and the worker boot sequence. Sample from
`examples/whoami.rs`:

```rust
use mistral_workflows::whoami::fetch_worker_info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = mistral_api::Client::from_env()?;
    let info = fetch_worker_info(&client).await?;
    println!("{info:#?}");
    Ok(())
}
```

## Testing

Default tests use a loopback stub server and never call Mistral. The live
tier is manual only: `MISTRAL_API_KEY=... cargo test -p <crate> --test live -- --ignored`
runs the `#[ignore]`d tests in each crate's `tests/live.rs` against the real
Mistral API, so it costs money — never run it without a key set.

## License

Licensed under either of Apache License, Version 2.0 (LICENSE-APACHE) or MIT license (LICENSE-MIT) at your option.
