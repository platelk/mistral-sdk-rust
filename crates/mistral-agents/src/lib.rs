//! Typed client for the Mistral Agents API v2: sessions and their SSE event
//! stream, built on [`mistral_api::Client`].
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_api::Error> {
//! use mistral_agents::Agents;
//! use mistral_agents::sessions::CreateSession;
//!
//! let agents = Agents::new(mistral_api::Client::from_env()?);
//! let created = agents
//!     .sessions()
//!     .create(&CreateSession {
//!         agent_name: "my-agent".to_owned(),
//!         ..CreateSession::default()
//!     })
//!     .await?;
//! println!("{}", created.agent_session.agent_session_id);
//! # Ok(())
//! # }
//! ```
//!
//! Every endpoint path is `{client.base_url()}/v2/agents/...`; requests go
//! through `Client::send` / `Client::stream`, so bearer auth, retries and
//! the error mapping come from the transport. See [`sessions`] for the
//! session endpoints, [`agents`] for the agent CRUD and registration
//! endpoints, [`callbacks`] for the session callback endpoints,
//! [`controller`] for the controller info endpoint, [`uploads`] for the
//! upload endpoints, [`session_protocol`] for the session protocol routes
//! (fork, turns, instructions, plugins, tool calls, cancel, callback
//! results) and [`sse`] for the SSE decoder.

pub mod agents;
pub mod callbacks;
pub mod controller;
pub mod session_protocol;
pub mod sessions;
pub mod uploads;

/// The SSE decoder, moved to [`mistral_api::sse`] and re-exported here for
/// backward compatibility.
pub mod sse {
    pub use mistral_api::sse::{MAX_LINE_BYTES, RawSseDecoder, SseDecoder};
}

use mistral_api::Client;

/// The entry point of the Agents API v2 client.
#[derive(Clone, Debug)]
pub struct Agents {
    client: Client,
}

impl Agents {
    /// Wraps a configured [`Client`].
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Returns the sessions accessor, owning a clone of the [`Client`].
    #[must_use]
    pub fn sessions(&self) -> sessions::Sessions {
        sessions::Sessions::new(self.client.clone())
    }

    /// Returns the agent CRUD accessor, owning a clone of the [`Client`].
    #[must_use]
    pub fn agents(&self) -> agents::AgentsApi {
        agents::AgentsApi::new(self.client.clone())
    }

    /// Returns the session callbacks accessor, owning a clone of the
    /// [`Client`].
    #[must_use]
    pub fn callbacks(&self) -> callbacks::Callbacks {
        callbacks::Callbacks::new(self.client.clone())
    }

    /// Returns the controller info accessor, owning a clone of the
    /// [`Client`].
    #[must_use]
    pub fn controller(&self) -> controller::Controller {
        controller::Controller::new(self.client.clone())
    }

    /// Returns the session protocol accessor, owning a clone of the
    /// [`Client`].
    #[must_use]
    pub fn session_protocol(&self) -> session_protocol::SessionProtocol {
        session_protocol::SessionProtocol::new(self.client.clone())
    }

    /// Returns the uploads accessor, owning a clone of the [`Client`].
    #[must_use]
    pub fn uploads(&self) -> uploads::Uploads {
        uploads::Uploads::new(self.client.clone())
    }
}
