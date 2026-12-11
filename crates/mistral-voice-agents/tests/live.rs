//! Live smoke test against <https://api.mistral.ai> — `#[ignore]`d: needs
//! `MISTRAL_API_KEY`; 403/404 (unentitled) is a SKIP, not a failure.
//! Run with: `cargo test -p mistral-voice-agents --test live -- --ignored --nocapture`

use mistral_api::audio_sessions::CreateSessionRequest;
use mistral_api::{Client, Nullable, RequestOptions};
use serde_json::Map;

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_audio_session_create_close() {
    let Ok(client) = Client::from_env() else {
        eprintln!("SKIP: MISTRAL_API_KEY not set");
        return;
    };
    let request = CreateSessionRequest {
        llm: None,
        tts: None,
        stt: None,
        turn: None,
        instructions: Nullable::Absent,
        tools: Nullable::Absent,
        welcome_message: Nullable::Absent,
        agent_id: Nullable::Absent,
        agent_version: Nullable::Absent,
        worker_name: Nullable::Absent,
        extra: Map::new(),
    };
    let opts = RequestOptions::default();
    let response = match client.audio_sessions().create(&request, &opts).await {
        Ok(r) => r,
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("403") || msg.contains("404") {
                eprintln!("SKIP: unentitled ({msg})");
                return;
            }
            panic!("create failed: {msg}");
        }
    };
    let Some(id) = response.id.clone() else {
        eprintln!("SKIP: create response has no id");
        return;
    };
    println!("created session {id}");
    if let Err(e) = client.audio_sessions().close(&id, &opts).await {
        panic!("close failed: {e}");
    }
    println!("closed session {id}");
}
