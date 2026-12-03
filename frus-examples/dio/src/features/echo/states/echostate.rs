//! What the echo page keeps between rebuilds.
//!
//! Plain Rust: the rule for what may be sent, and how an answer becomes the page's status,
//! are tested in `tests/echostate_test.rs`, without a window and without a network.

use crate::common::api::ApiError;
use crate::models::echo::EchoResponse;

pub struct EchoState {
    /// What goes out as the `q` query parameter.
    pub query: String,
    /// Where the last request has got to.
    pub status: EchoStatus,
}

/// Where the page is, as far as the server is concerned.
#[derive(Clone, Debug, PartialEq)]
pub enum EchoStatus {
    /// Nothing sent yet.
    Idle,
    /// A request is out.
    Loading,
    /// The server echoed the request back.
    Loaded(EchoResponse),
    /// It failed.
    Failed(ApiError),
}

impl EchoState {
    pub fn new() -> Self {
        Self {
            query: "hello from frus".to_string(),
            status: EchoStatus::Idle,
        }
    }

    pub fn set_query(&mut self, value: String) {
        self.query = value;
    }

    /// What Send sends: the trimmed query, when it is not empty and no request is already
    /// out. `None` leaves the button doing nothing.
    pub fn to_send(&self) -> Option<String> {
        let query = self.query.trim();
        if query.is_empty() || self.status == EchoStatus::Loading {
            return None;
        }
        Some(query.to_string())
    }

    /// Whether a request is on its way.
    pub fn busy(&self) -> bool {
        self.status == EchoStatus::Loading
    }

    /// The server's answer to the request that was out.
    pub fn finish(&mut self, answer: Result<EchoResponse, ApiError>) {
        self.status = match answer {
            Ok(echo) => EchoStatus::Loaded(echo),
            Err(error) => EchoStatus::Failed(error),
        };
    }
}

impl Default for EchoState {
    fn default() -> Self {
        Self::new()
    }
}
