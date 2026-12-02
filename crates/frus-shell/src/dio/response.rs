// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Response`], [`RedirectRecord`] and the engine's [`ResponseBody`].

use std::fmt;

use super::data::ResponseData;
use super::headers::Headers;
use super::options::{Extra, RequestOptions};

/// One redirect followed on the way to the final response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectRecord {
    /// The redirect's status code: `301`, `302`, `303`, `307` or `308`.
    pub status_code: u16,
    /// The method the next request was made with (`GET` after a `303` to a `POST`).
    pub method: String,
    /// The address the redirect led to.
    pub location: String,
}

impl RedirectRecord {
    /// A record of a redirect.
    pub fn new(status_code: u16, method: impl Into<String>, location: impl Into<String>) -> Self {
        Self {
            status_code,
            method: method.into(),
            location: location.into(),
        }
    }
}

impl fmt::Display for RedirectRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RedirectRecord{{statusCode: {}, method: {}, location: {}}}",
            self.status_code, self.method, self.location
        )
    }
}

/// A server's answer, its body made into a `T`.
///
/// `T` is [`ResponseData`] when the request was awaited as it is, and the type asked for
/// with [`DioRequest::text`](super::DioRequest::text),
/// [`bytes`](super::DioRequest::bytes) or [`json`](super::DioRequest::json).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Response<T = ResponseData> {
    /// The body. `None` for an empty JSON body, and for the body of a refused status when
    /// [`receive_data_when_status_error`](super::BaseOptions::receive_data_when_status_error)
    /// is off.
    pub data: Option<T>,
    /// What the request was sent with.
    pub request_options: RequestOptions,
    /// The status code.
    pub status_code: Option<u16>,
    /// The status text: `OK`, `Not Found`, … Natively this is the standard text of the
    /// code; on the web it is what the server sent.
    pub status_message: Option<String>,
    /// The response's headers.
    pub headers: Headers,
    /// Whether redirects were followed, or the response is itself a redirect that was not
    /// followed.
    pub is_redirect: bool,
    /// The redirects followed, in order. Always empty on the web, where the browser follows
    /// them without saying.
    pub redirects: Vec<RedirectRecord>,
    /// Values the engine attached to the response.
    pub extra: Extra,
}

impl<T> Response<T> {
    /// An empty response to `request_options`: no data, status or header.
    pub fn new(request_options: RequestOptions) -> Self {
        Self {
            data: None,
            request_options,
            status_code: None,
            status_message: None,
            headers: Headers::new(),
            is_redirect: false,
            redirects: Vec::new(),
            extra: Extra::new(),
        }
    }

    /// The address the response came from: the last redirect's location, or the request's
    /// address.
    pub fn real_uri(&self) -> String {
        match self.redirects.last() {
            Some(r) => r.location.clone(),
            None => self.request_options.uri(),
        }
    }

    /// The same response with its data made into a `U` by `f`.
    pub fn map<U>(mut self, f: impl FnOnce(T) -> U) -> Response<U> {
        let data = self.data.take().map(f);
        self.with_data(data)
    }

    /// The same response with `data` as its data.
    pub fn with_data<U>(self, data: Option<U>) -> Response<U> {
        Response {
            data,
            request_options: self.request_options,
            status_code: self.status_code,
            status_message: self.status_message,
            headers: self.headers,
            is_redirect: self.is_redirect,
            redirects: self.redirects,
            extra: self.extra,
        }
    }
}

impl<T: fmt::Display> fmt::Display for Response<T> {
    /// The data, or `null`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.data {
            Some(d) => d.fmt(f),
            None => f.write_str("null"),
        }
    }
}

/// What an [`HttpClientAdapter`](super::HttpClientAdapter) hands back: the status, the
/// headers, the redirects followed and the body's bytes, before the body is made into
/// [`ResponseData`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ResponseBody {
    /// The status code.
    pub status_code: u16,
    /// The status text.
    pub status_message: Option<String>,
    /// The headers.
    pub headers: Headers,
    /// See [`Response::is_redirect`].
    pub is_redirect: bool,
    /// See [`Response::redirects`].
    pub redirects: Vec<RedirectRecord>,
    /// Values for [`Response::extra`].
    pub extra: Extra,
    body: Vec<u8>,
}

impl ResponseBody {
    /// A response of `status_code` whose body is `bytes`.
    pub fn from_bytes(bytes: Vec<u8>, status_code: u16) -> Self {
        Self {
            status_code,
            status_message: None,
            headers: Headers::new(),
            is_redirect: false,
            redirects: Vec::new(),
            extra: Extra::new(),
            body: bytes,
        }
    }

    /// Text, as UTF-8 bytes.
    pub fn from_string(text: impl Into<String>, status_code: u16) -> Self {
        Self::from_bytes(text.into().into_bytes(), status_code)
    }

    /// Sets the headers.
    pub fn headers(mut self, headers: Headers) -> Self {
        self.headers = headers;
        self
    }

    /// Sets the status text.
    pub fn status_message(mut self, message: impl Into<String>) -> Self {
        self.status_message = Some(message.into());
        self
    }

    /// The body, when it is held in memory (a streamed body, to come, is not).
    pub fn bytes(&self) -> Option<&[u8]> {
        Some(&self.body)
    }

    /// The body, owned, when it is held in memory.
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        Some(self.body)
    }

    /// Splits off the body; the rest becomes a response with no data.
    pub(crate) fn into_parts(self, request_options: RequestOptions) -> (Response<()>, Vec<u8>) {
        let response = Response {
            data: None,
            request_options,
            status_code: Some(self.status_code),
            status_message: self.status_message,
            headers: self.headers,
            is_redirect: self.is_redirect,
            redirects: self.redirects,
            extra: self.extra,
        };
        (response, self.body)
    }
}

/// The standard text of a status code (`404` → `Not Found`).
#[cfg_attr(web, allow(dead_code))]
pub(crate) fn reason_phrase(status: u16) -> Option<&'static str> {
    Some(match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => return None,
    })
}
