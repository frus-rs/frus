//! The cancel page's rules, without a window and without a network.

use dio::common::api::ApiError;
use dio::features::cancel::states::cancelstate::{CancelState, CancelStatus};
use frus::dio::CancelToken;

#[test]
fn begin_marks_the_request_running_and_keeps_its_token() {
    let mut state = CancelState::new();
    assert!(!state.running());

    let token = CancelToken::new();
    state.begin(token.clone());
    assert!(state.running());
    assert!(state.token.is_some());
    assert!(!token.is_cancelled());
}

#[test]
fn cancel_cancels_the_held_token() {
    let mut state = CancelState::new();
    let token = CancelToken::new();
    state.begin(token.clone());

    state.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn cancel_is_harmless_with_no_request() {
    let mut state = CancelState::new();
    state.cancel(); // no token: nothing happens
    assert_eq!(state.status, CancelStatus::Idle);
}

#[test]
fn finish_clears_the_token() {
    let mut state = CancelState::new();
    state.begin(CancelToken::new());
    state.finish(Err(ApiError::Cancelled));
    assert_eq!(state.status, CancelStatus::Failed(ApiError::Cancelled));
    assert!(state.token.is_none());
}
