//! The echo page's rules, without a window and without a network.

use std::collections::BTreeMap;

use dio::common::api::ApiError;
use dio::features::echo::states::echostate::{EchoState, EchoStatus};
use dio::models::echo::EchoResponse;

fn echo() -> EchoResponse {
    EchoResponse {
        args: BTreeMap::from([("q".to_string(), "hi".to_string())]),
        headers: BTreeMap::from([("Authorization".to_string(), "Bearer t".to_string())]),
        url: "https://httpbin.org/get?q=hi".to_string(),
        origin: "203.0.113.1".to_string(),
    }
}

#[test]
fn to_send_trims_and_refuses_empty() {
    let mut state = EchoState::new();
    state.set_query("  hello  ".to_string());
    assert_eq!(state.to_send().as_deref(), Some("hello"));

    state.set_query("   ".to_string());
    assert_eq!(state.to_send(), None);
}

#[test]
fn nothing_is_sent_while_a_request_is_out() {
    let mut state = EchoState::new();
    state.status = EchoStatus::Loading;
    assert!(state.busy());
    assert_eq!(state.to_send(), None);
}

#[test]
fn finish_records_the_answer() {
    let mut state = EchoState::new();
    state.finish(Ok(echo()));
    assert!(matches!(state.status, EchoStatus::Loaded(_)));

    state.finish(Err(ApiError::Offline));
    assert_eq!(state.status, EchoStatus::Failed(ApiError::Offline));
    assert!(!state.busy());
}

#[test]
fn the_echoed_authorization_is_read_back() {
    assert_eq!(echo().authorization(), Some("Bearer t"));
}
