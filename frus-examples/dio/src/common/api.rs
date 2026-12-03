//! The app's calls, one typed `async fn` each, and `ApiError` — a `DioException` turned
//! into words a user can act on.
//!
//! Pages never build a URL or read a status code. They call `api::echo(..)` and get a
//! `Result<T, ApiError>` back. Each call takes a clone of the shared [`client::dio`]
//! client, so the base address, the default headers and the interceptor chain are already
//! in place.

use std::fmt;

use frus::dio::{CancelToken, DioException, DioExceptionType, FormData, MultipartFile};

use crate::common::client::{dio, TIMEOUT};
use crate::models::echo::EchoResponse;
use crate::models::upload::UploadResponse;

// ---------------------------------------------------------------------------------------
// Calls
// ---------------------------------------------------------------------------------------

/// `GET /get?q=…` — the server echoes the request back.
///
/// `.query(..)` adds a query parameter; `.json::<T>()` sends the request and decodes the
/// body into the type asked for. The auth interceptor adds `Authorization` on the way out,
/// so the echoed headers show it.
pub async fn echo(query: &str) -> Result<EchoResponse, ApiError> {
    let response = dio()
        .get("get")
        .query("q", query)
        .json::<EchoResponse>()
        .await?;
    response.data.ok_or_else(ApiError::empty)
}

/// `POST /post` — a multipart upload: one text field and one small text file, whose
/// progress is printed as the body is sent.
///
/// `FormData` builds the `multipart/form-data` body; `.data(form)` makes it the request's
/// body (and sets the right `Content-Type`, boundary and length). `on_send_progress` is
/// called as the body goes out.
pub async fn upload(
    note: &str,
    filename: &str,
    content: Vec<u8>,
) -> Result<UploadResponse, ApiError> {
    let form = FormData::new().field("note", note).file(
        "file",
        MultipartFile::from_bytes(content)
            .filename(filename.to_string())
            .content_type("text/plain"),
    );
    let response = dio()
        .post("post")
        .data(form)
        .on_send_progress(|sent: u64, total: i64| {
            // The progress hook runs on the engine's thread, not the interface's, so it
            // reports to the console rather than touching the page's state. On every
            // platform these lines show where a developer sees them.
            frus::log::info!(target: "dio", "upload: {sent} of {total} bytes sent");
        })
        .json::<UploadResponse>()
        .await?;
    response.data.ok_or_else(ApiError::empty)
}

/// `GET /delay/{seconds}` — a request the server holds for `seconds` before answering, so
/// there is time to cancel it. Passing a [`CancelToken`] lets the caller call it off: the
/// request then fails with [`ApiError::Cancelled`].
pub async fn delayed(seconds: u32, token: &CancelToken) -> Result<EchoResponse, ApiError> {
    let response = dio()
        .get(format!("delay/{seconds}"))
        .cancel_token(token)
        .json::<EchoResponse>()
        .await?;
    response.data.ok_or_else(ApiError::empty)
}

// ---------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------

/// Why a call failed, in the terms the app talks to its user in.
///
/// `frus::dio::DioException` says what went wrong *technically*; this says what the user
/// can do about it. The mapping lives here, once, rather than in every page.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The server could not be reached at all: no network, airplane mode, DNS, refused.
    Offline,
    /// The server was reached, or might have been, but did not answer in time.
    Timeout,
    /// The server's certificate was refused (a pin or the bad-certificate hook said no).
    Security,
    /// `404`: what was asked for does not exist.
    NotFound,
    /// `5xx`: the server failed. Trying again later may work.
    Server(u16),
    /// Any other status the app did not expect (`400`, `401`, …).
    Status(u16),
    /// The app gave up on the request itself, so nobody is waiting for its answer.
    Cancelled,
    /// The server answered, but not with what the model expects.
    Decode(String),
    /// Anything else, with the engine's own words.
    Unknown(String),
}

impl ApiError {
    /// The error for a success whose body was somehow empty.
    fn empty() -> Self {
        ApiError::Decode("the server answered with an empty body".to_string())
    }

    /// A short title for an error view.
    pub fn title(&self) -> &'static str {
        match self {
            ApiError::Offline => "You're offline",
            ApiError::Timeout => "The server is taking too long",
            ApiError::Security => "The connection wasn't trusted",
            ApiError::NotFound => "Not found",
            ApiError::Server(_) => "The server had a problem",
            ApiError::Status(_) => "The request was refused",
            ApiError::Cancelled => "Request cancelled",
            ApiError::Decode(_) => "Unexpected answer",
            ApiError::Unknown(_) => "Something went wrong",
        }
    }

    /// One sentence telling the user what happened and what to do next.
    pub fn message(&self) -> String {
        match self {
            ApiError::Offline => {
                "Couldn't reach the server. Check your connection — is airplane mode on? — \
                 then try again."
                    .to_string()
            }
            ApiError::Timeout => format!(
                "No answer after {} seconds. The connection may be slow; try again.",
                TIMEOUT.as_secs()
            ),
            ApiError::Security => {
                "The server's certificate wasn't accepted, so the request was stopped before \
                 any data was sent."
                    .to_string()
            }
            ApiError::NotFound => "What you asked for doesn't exist (HTTP 404).".to_string(),
            ApiError::Server(code) => {
                format!("Something went wrong on the server (HTTP {code}). Try again later.")
            }
            ApiError::Status(code) => format!("The server refused the request (HTTP {code})."),
            ApiError::Cancelled => "The request was cancelled before it finished.".to_string(),
            ApiError::Decode(detail) => format!("The server's answer couldn't be read ({detail})."),
            ApiError::Unknown(detail) => detail.clone(),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.title(), self.message())
    }
}

impl std::error::Error for ApiError {}

/// What lets `?` turn a `DioException` into an `ApiError` in the calls above.
impl From<DioException> for ApiError {
    fn from(error: DioException) -> Self {
        match error.kind {
            DioExceptionType::ConnectionTimeout
            | DioExceptionType::SendTimeout
            | DioExceptionType::ReceiveTimeout => ApiError::Timeout,
            DioExceptionType::BadCertificate => ApiError::Security,
            DioExceptionType::Cancel => ApiError::Cancelled,
            DioExceptionType::ConnectionError => ApiError::Offline,
            DioExceptionType::BadResponse => {
                let code = error
                    .response
                    .as_ref()
                    .and_then(|response| response.status_code)
                    .unwrap_or(0);
                match code {
                    404 => ApiError::NotFound,
                    code if (500..600).contains(&code) => ApiError::Server(code),
                    code => ApiError::Status(code),
                }
            }
            // `Unknown`, and any kind a future Dio adds (the type is `#[non_exhaustive]`).
            _ => ApiError::Unknown(
                error
                    .message
                    .unwrap_or_else(|| "unexpected error".to_string()),
            ),
        }
    }
}
