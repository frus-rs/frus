//! Every address in the app, in one place.
//!
//! The three demos are **sub-routes** of the home page: their paths are relative to `/`,
//! so opening one puts the menu beneath it, and the back arrow has a page to return to.
//! A deep link — `/upload` on the command line or in a browser's address bar — opens
//! straight on that demo.

/// The menu.
pub const HOME: &str = "/";

/// The echo demo (a GET with query parameters), under [`HOME`].
pub const ECHO: &str = "echo";

/// The upload demo (a multipart POST), under [`HOME`].
pub const UPLOAD: &str = "upload";

/// The cancel demo (a slow request that can be called off), under [`HOME`].
pub const CANCEL: &str = "cancel";

/// The address of the echo demo, for `router.push(..)`.
pub fn echo_location() -> String {
    format!("{HOME}{ECHO}")
}

/// The address of the upload demo.
pub fn upload_location() -> String {
    format!("{HOME}{UPLOAD}")
}

/// The address of the cancel demo.
pub fn cancel_location() -> String {
    format!("{HOME}{CANCEL}")
}
