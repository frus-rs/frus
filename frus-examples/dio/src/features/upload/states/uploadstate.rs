//! What the upload page keeps between rebuilds.

use crate::common::api::ApiError;
use crate::models::upload::UploadResponse;

pub struct UploadState {
    /// The text that goes out both as a form field and as the uploaded file's content.
    pub note: String,
    /// Where the last upload has got to.
    pub status: UploadStatus,
}

/// Where the page is.
#[derive(Clone, Debug, PartialEq)]
pub enum UploadStatus {
    /// Nothing sent yet.
    Idle,
    /// The multipart body is going out.
    Uploading,
    /// The server echoed the parts it received.
    Done(UploadResponse),
    /// It failed.
    Failed(ApiError),
}

impl UploadState {
    pub fn new() -> Self {
        Self {
            note: "A note uploaded from frus.".to_string(),
            status: UploadStatus::Idle,
        }
    }

    pub fn set_note(&mut self, value: String) {
        self.note = value;
    }

    /// What Upload sends: the trimmed note, when it is not empty and no upload is already
    /// out.
    pub fn to_send(&self) -> Option<String> {
        let note = self.note.trim();
        if note.is_empty() || self.status == UploadStatus::Uploading {
            return None;
        }
        Some(note.to_string())
    }

    /// Whether an upload is on its way.
    pub fn busy(&self) -> bool {
        self.status == UploadStatus::Uploading
    }

    /// The server's answer to the upload that was out.
    pub fn finish(&mut self, answer: Result<UploadResponse, ApiError>) {
        self.status = match answer {
            Ok(response) => UploadStatus::Done(response),
            Err(error) => UploadStatus::Failed(error),
        };
    }
}

impl Default for UploadState {
    fn default() -> Self {
        Self::new()
    }
}
