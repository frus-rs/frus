//! What `POST /post` echoes back for a multipart upload.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The server's description of the multipart body it received: the text fields under
/// `form`, and each uploaded file's content under `files`, keyed by the field name.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UploadResponse {
    /// The plain text fields of the form.
    #[serde(default)]
    pub form: BTreeMap<String, String>,
    /// Each uploaded file's content, by field name. (httpbin returns the file's text
    /// inline, which is why the example uploads a small text file.)
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// The address the upload reached.
    #[serde(default)]
    pub url: String,
}
