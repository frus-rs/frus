//! What the cancel page keeps between rebuilds, and the token that calls a request off.

use frus::dio::CancelToken;

use crate::common::api::ApiError;
use crate::models::echo::EchoResponse;

pub struct CancelState {
    /// Where the request is.
    pub status: CancelStatus,
    /// The token of the request in flight, if any. The Cancel button calls
    /// [`cancel`](CancelState::cancel) on it; the request then fails with
    /// [`ApiError::Cancelled`].
    pub token: Option<CancelToken>,
}

/// Where the page is.
#[derive(Clone, Debug, PartialEq)]
pub enum CancelStatus {
    /// Nothing running.
    Idle,
    /// A slow request is out.
    Running,
    /// It finished before it could be cancelled.
    Done(EchoResponse),
    /// It failed — cancelled, or something else.
    Failed(ApiError),
}

impl CancelState {
    pub fn new() -> Self {
        Self {
            status: CancelStatus::Idle,
            token: None,
        }
    }

    /// Whether a request is on its way.
    pub fn running(&self) -> bool {
        self.status == CancelStatus::Running
    }

    /// Records that a request with `token` has started.
    pub fn begin(&mut self, token: CancelToken) {
        self.status = CancelStatus::Running;
        self.token = Some(token);
    }

    /// Calls the request in flight off. The awaited call then returns a cancel error, which
    /// [`finish`](CancelState::finish) turns into [`CancelStatus::Failed`].
    pub fn cancel(&mut self) {
        if let Some(token) = &self.token {
            token.cancel("cancelled by the user");
        }
    }

    /// The answer to the request that was out (whether it finished or was cancelled).
    pub fn finish(&mut self, answer: Result<EchoResponse, ApiError>) {
        self.token = None;
        self.status = match answer {
            Ok(echo) => CancelStatus::Done(echo),
            Err(error) => CancelStatus::Failed(error),
        };
    }
}

impl Default for CancelState {
    fn default() -> Self {
        Self::new()
    }
}
