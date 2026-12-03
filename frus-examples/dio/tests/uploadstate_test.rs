//! The upload page's rules, without a window and without a network.

use std::collections::BTreeMap;

use dio::common::api::ApiError;
use dio::features::upload::states::uploadstate::{UploadState, UploadStatus};
use dio::models::upload::UploadResponse;

#[test]
fn to_send_trims_and_refuses_empty() {
    let mut state = UploadState::new();
    state.set_note("  a note  ".to_string());
    assert_eq!(state.to_send().as_deref(), Some("a note"));

    state.set_note("   ".to_string());
    assert_eq!(state.to_send(), None);
}

#[test]
fn nothing_is_sent_while_an_upload_is_out() {
    let mut state = UploadState::new();
    state.status = UploadStatus::Uploading;
    assert!(state.busy());
    assert_eq!(state.to_send(), None);
}

#[test]
fn finish_records_the_answer() {
    let mut state = UploadState::new();
    let response = UploadResponse {
        form: BTreeMap::from([("note".to_string(), "a note".to_string())]),
        files: BTreeMap::from([("file".to_string(), "a note\n".to_string())]),
        url: "https://httpbin.org/post".to_string(),
    };
    state.finish(Ok(response));
    assert!(matches!(state.status, UploadStatus::Done(_)));

    state.finish(Err(ApiError::Timeout));
    assert_eq!(state.status, UploadStatus::Failed(ApiError::Timeout));
}
