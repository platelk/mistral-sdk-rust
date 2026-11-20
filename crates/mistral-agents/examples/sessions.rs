//! Creates a session, sends one message, and prints the first events of the
//! session's SSE stream (up to five). Run by hand with `MISTRAL_API_KEY`
//! set; never run by the tests.

use futures_util::StreamExt;
use mistral_agents::Agents;
use mistral_agents::sessions::{CreateSession, SendMessage};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let agents = Agents::new(mistral_api::Client::from_env()?);
    let sessions = agents.sessions();

    let created = sessions
        .create(&CreateSession {
            agent_name: "sessions-example".to_owned(),
            ..CreateSession::default()
        })
        .await?;
    println!("created session: {:#?}", created.agent_session);
    let id = created.agent_session.agent_session_id.clone();

    let sent = sessions
        .send_message(
            &id,
            &SendMessage::text("Hello from the mistral-agents example!"),
        )
        .await?;
    println!("sent message: {sent:#?}");

    let mut events = sessions.events(&id, None).await?;
    let mut count = 0_usize;
    while let Some(item) = events.next().await {
        let event = item?;
        println!("event {count}: {event:#?}");
        count += 1;
        if count == 5 {
            break;
        }
    }
    Ok(())
}
