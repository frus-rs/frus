// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`DioException`]: why a request failed.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use super::options::RequestOptions;
use super::response::Response;

/// The kind of a [`DioException`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DioExceptionType {
    /// Opening the connection (name lookup, TCP, TLS) took longer than the
    /// [`connect_timeout`](super::BaseOptions::connect_timeout).
    ConnectionTimeout,
    /// Sending the body took longer than the
    /// [`send_timeout`](super::BaseOptions::send_timeout).
    SendTimeout,
    /// The answer took longer than the
    /// [`receive_timeout`](super::BaseOptions::receive_timeout) to start, or its body
    /// paused for longer than that.
    ReceiveTimeout,
    /// The server's certificate was refused.
    BadCertificate,
    /// The server answered with a status the
    /// [`validate_status`](super::BaseOptions::validate_status) check refused; the
    /// exception carries the [`response`](DioException::response).
    BadResponse,
    /// The request was cancelled.
    Cancel,
    /// The connection could not be made or broke: refused, reset, an unknown host, no
    /// network.
    ConnectionError,
    /// Anything else: an invalid address or method, a body that is not the JSON it says it
    /// is, too many redirects.
    Unknown,
}

impl DioExceptionType {
    /// A short description: `connection timeout`, `bad response`, …
    pub fn description(self) -> &'static str {
        match self {
            DioExceptionType::ConnectionTimeout => "connection timeout",
            DioExceptionType::SendTimeout => "send timeout",
            DioExceptionType::ReceiveTimeout => "receive timeout",
            DioExceptionType::BadCertificate => "bad certificate",
            DioExceptionType::BadResponse => "bad response",
            DioExceptionType::Cancel => "request cancelled",
            DioExceptionType::ConnectionError => "connection error",
            DioExceptionType::Unknown => "unknown",
        }
    }
}

impl fmt::Display for DioExceptionType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

/// Why a request failed: the [`kind`](DioException::kind), the request, the response when
/// there was one, and the underlying error.
///
/// ```no_run
/// # async fn run() {
/// use frus_shell::dio::{Dio, DioExceptionType};
///
/// match Dio::new().get("https://example.com/missing").await {
///     Ok(response) => println!("{response}"),
///     Err(e) if e.kind == DioExceptionType::BadResponse => {
///         let status = e.response.as_ref().and_then(|r| r.status_code);
///         println!("refused: {status:?}");
///     }
///     Err(e) => println!("{e}"),
/// }
/// # }
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DioException {
    /// What the request was sent with.
    pub request_options: Box<RequestOptions>,
    /// The response, for a [`BadResponse`](DioExceptionType::BadResponse).
    pub response: Option<Box<Response>>,
    /// The kind.
    pub kind: DioExceptionType,
    /// The underlying error: what the engine reported.
    pub error: Option<Arc<dyn Error + Send + Sync>>,
    /// A sentence saying what happened.
    pub message: Option<String>,
}

impl DioException {
    /// An [`Unknown`](DioExceptionType::Unknown) exception about `request_options`, with
    /// no response, error or message; change them with the `with_*` methods.
    pub fn new(request_options: RequestOptions) -> Self {
        Self {
            request_options: Box::new(request_options),
            response: None,
            kind: DioExceptionType::Unknown,
            error: None,
            message: None,
        }
    }

    /// Sets the kind.
    pub fn with_kind(mut self, kind: DioExceptionType) -> Self {
        self.kind = kind;
        self
    }

    /// Sets the response.
    pub fn with_response(mut self, response: Response) -> Self {
        self.response = Some(Box::new(response));
        self
    }

    /// Sets the underlying error.
    pub fn with_error(mut self, error: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        self.error = Some(Arc::from(error.into()));
        self
    }

    /// Sets the message.
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// The server answered with a status `validate_status` refused.
    pub fn bad_response(
        status_code: u16,
        request_options: RequestOptions,
        response: Response,
    ) -> Self {
        let meaning = match status_code {
            100..=199 => {
                "an informational response: the request was received, continuing processing"
            }
            200..=299 => "the request was successfully received, understood, and accepted",
            300..=399 => "a redirection: further action needs to be taken to complete the request",
            400..=499 => "a client error: the request contains bad syntax or cannot be fulfilled",
            500..=599 => "a server error: the server failed to fulfil an apparently valid request",
            _ => "a non-standard response, outside 100 to 599",
        };
        Self::new(request_options)
            .with_kind(DioExceptionType::BadResponse)
            .with_response(response)
            .with_message(format!(
                "The response has a status code of {status_code}, which validate_status refused. \
                 {status_code} is {meaning}."
            ))
    }

    /// Opening the connection took longer than `timeout`.
    pub fn connection_timeout(timeout: Duration, request_options: RequestOptions) -> Self {
        Self::new(request_options)
            .with_kind(DioExceptionType::ConnectionTimeout)
            .with_message(format!(
                "The connection took longer than {timeout:?} and was aborted. Raise \
                 connect_timeout above {timeout:?} or improve the server's response time."
            ))
    }

    /// Sending took longer than `timeout`.
    pub fn send_timeout(timeout: Duration, request_options: RequestOptions) -> Self {
        Self::new(request_options)
            .with_kind(DioExceptionType::SendTimeout)
            .with_message(format!(
                "The request took longer than {timeout:?} to send data and was aborted. Raise \
                 send_timeout above {timeout:?} or improve the server's response time."
            ))
    }

    /// Receiving took longer than `timeout`.
    pub fn receive_timeout(timeout: Duration, request_options: RequestOptions) -> Self {
        Self::new(request_options)
            .with_kind(DioExceptionType::ReceiveTimeout)
            .with_message(format!(
                "The request took longer than {timeout:?} to receive data and was aborted. \
                 Raise receive_timeout above {timeout:?} or improve the server's response time."
            ))
    }

    /// The server's certificate was refused.
    pub fn bad_certificate(request_options: RequestOptions) -> Self {
        Self::new(request_options)
            .with_kind(DioExceptionType::BadCertificate)
            .with_message("The certificate of the response is not approved.")
    }

    /// The request was cancelled, for `reason`.
    pub fn request_cancelled(request_options: RequestOptions, reason: impl Into<String>) -> Self {
        Self::new(request_options)
            .with_kind(DioExceptionType::Cancel)
            .with_error(reason.into())
            .with_message("The request was cancelled.")
    }

    /// The connection could not be made or broke, for `reason`.
    pub fn connection_error(request_options: RequestOptions, reason: impl fmt::Display) -> Self {
        Self::new(request_options)
            .with_kind(DioExceptionType::ConnectionError)
            .with_message(format!("The connection errored: {reason}"))
    }

    /// An [`Unknown`](DioExceptionType::Unknown) failure, described by `error`.
    pub(crate) fn unknown(request_options: RequestOptions, error: impl Into<String>) -> Self {
        Self::new(request_options).with_error(error.into())
    }
}

impl fmt::Display for DioException {
    /// `DioException [kind]: message`, and the underlying error on a second line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DioException [{}]: ", self.kind)?;
        match &self.message {
            Some(m) => f.write_str(m)?,
            None => f.write_str("null")?,
        }
        if let Some(e) = &self.error {
            write!(f, "\nError: {e}")?;
        }
        Ok(())
    }
}

impl Error for DioException {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.error.as_deref().map(|e| e as &(dyn Error + 'static))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_the_kind_message_and_error() {
        let e = DioException::connection_error(RequestOptions::new("x"), "refused")
            .with_error("os error 111");
        let s = e.to_string();
        assert!(s.starts_with("DioException [connection error]: The connection errored: refused"));
        assert!(s.ends_with("\nError: os error 111"));
        assert!(e.source().is_some());
    }

    #[test]
    fn the_exception_stays_small() {
        // `Result<_, DioException>` is everywhere; the heavy parts are boxed.
        assert!(std::mem::size_of::<DioException>() <= 96);
    }
}
