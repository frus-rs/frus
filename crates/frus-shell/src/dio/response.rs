// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Response`], [`RedirectRecord`], the engine's [`ResponseBody`] and the streamed
//! [`ByteStream`].

use std::fmt;

use super::adapter::{DioFuture, MaybeSend};
use super::data::ResponseData;
use super::exception::DioException;
use super::headers::Headers;
use super::options::{Extra, RequestOptions};

/// What the next chunk read yields: the source to continue with (`None` once the body is
/// finished or failed) and the chunk itself (`None` at the clean end).
pub(crate) type NextChunk = (
    Option<Box<dyn ChunkSource>>,
    Option<Result<Vec<u8>, DioException>>,
);

/// Where a [`ByteStream`] pulls its chunks from: the native engine's socket, or bytes held
/// in memory (the web, or a buffered body turned into a one-chunk stream).
///
/// It is consumed by each read and hands itself back for the next one, so a native source
/// can carry its reader across the blocking pool between chunks.
pub(crate) trait ChunkSource: MaybeSend {
    /// Reads the next chunk, returning the source to continue with and the chunk.
    fn next_chunk(self: Box<Self>) -> DioFuture<NextChunk>;
}

/// A response body delivered as it arrives, a chunk of bytes at a time, rather than read
/// into memory all at once: what [`DioRequest::stream`](super::DioRequest::stream) returns
/// and what [`DioRequest::download`](super::DioRequest::download) writes to a file.
///
/// Pull the chunks with [`next`](ByteStream::next) until it gives `None`; an error ends the
/// stream. Dropping it closes the connection. Natively each chunk is read off the blocking
/// pool, and a [`CancelToken`](super::CancelToken) shuts the connection, so a pending read
/// fails at once.
///
/// ```no_run
/// use frus_shell::dio::Dio;
///
/// # async fn run() -> Result<(), frus_shell::dio::DioException> {
/// let response = Dio::new().get("https://example.com/big").stream().await?;
/// let mut stream = response.data.unwrap();
/// let mut total = 0usize;
/// while let Some(chunk) = stream.next().await {
///     total += chunk?.len();
/// }
/// println!("{total} bytes");
/// # Ok(()) }
/// ```
pub struct ByteStream {
    source: Option<Box<dyn ChunkSource>>,
}

impl ByteStream {
    /// A stream pulling from `source`.
    pub(crate) fn new(source: impl ChunkSource + 'static) -> Self {
        Self {
            source: Some(Box::new(source)),
        }
    }

    /// A stream of the bytes already in memory, yielded as one chunk: the web's body, and a
    /// buffered body asked for as a stream.
    pub(crate) fn from_bytes(bytes: Vec<u8>) -> Self {
        Self::new(OneChunk(Some(bytes)))
    }

    /// The next chunk, or `None` once the body is finished. An error ends the stream.
    pub async fn next(&mut self) -> Option<Result<Vec<u8>, DioException>> {
        let source = self.source.take()?;
        let (next, chunk) = source.next_chunk().await;
        self.source = next;
        chunk
    }

    /// Pulls every remaining chunk and joins them into one buffer.
    pub async fn collect(mut self) -> Result<Vec<u8>, DioException> {
        let mut out = Vec::new();
        while let Some(chunk) = self.next().await {
            out.extend_from_slice(&chunk?);
        }
        Ok(out)
    }
}

impl fmt::Debug for ByteStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ByteStream").finish_non_exhaustive()
    }
}

/// A chunk source of one buffer held in memory.
struct OneChunk(Option<Vec<u8>>);

impl ChunkSource for OneChunk {
    fn next_chunk(self: Box<Self>) -> DioFuture<NextChunk> {
        let chunk = self.0.filter(|b| !b.is_empty()).map(Ok);
        Box::pin(async move { (None, chunk) })
    }
}

/// One redirect followed on the way to the final response.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RedirectRecord {
    /// The redirect's status code: `301`, `302`, `303`, `307` or `308`.
    pub status_code: u16,
    /// The method the next request was made with (`GET` after a `303` to a `POST`).
    pub method: String,
    /// The address the redirect led to.
    pub location: String,
    /// The `Set-Cookie` headers this redirect's response carried, so a
    /// [`cookie_manager`](super::cookie_manager) sees the cookies a redirect set even
    /// though the engine follows the redirect itself. Always empty on the web.
    pub set_cookies: Vec<String>,
}

impl RedirectRecord {
    /// A record of a redirect, with no `Set-Cookie` headers.
    pub fn new(status_code: u16, method: impl Into<String>, location: impl Into<String>) -> Self {
        Self {
            status_code,
            method: method.into(),
            location: location.into(),
            set_cookies: Vec::new(),
        }
    }

    /// The same record with the `Set-Cookie` headers its response carried.
    pub fn with_set_cookies(mut self, set_cookies: Vec<String>) -> Self {
        self.set_cookies = set_cookies;
        self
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

/// The body an [`HttpClientAdapter`](super::HttpClientAdapter) hands back: bytes read into
/// memory, or a [`ByteStream`] when the request asked for one
/// ([`ResponseType::Stream`](super::ResponseType::Stream)).
pub(crate) enum ResponseBodyKind {
    Bytes(Vec<u8>),
    Stream(ByteStream),
}

/// What an [`HttpClientAdapter`](super::HttpClientAdapter) hands back: the status, the
/// headers, the redirects followed and the body, before the body is made into
/// [`ResponseData`].
///
/// The body is the bytes read into memory, or a [`ByteStream`] when the request asked for
/// one with [`ResponseType::Stream`](super::ResponseType::Stream); [`bytes`](ResponseBody::bytes)
/// gives `None` for a stream.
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
    body: ResponseBodyKind,
}

impl ResponseBody {
    /// A response of `status_code` whose body is `bytes`.
    pub fn from_bytes(bytes: Vec<u8>, status_code: u16) -> Self {
        Self::with_body(ResponseBodyKind::Bytes(bytes), status_code)
    }

    /// A response of `status_code` whose body is the stream `stream`.
    pub fn from_stream(stream: ByteStream, status_code: u16) -> Self {
        Self::with_body(ResponseBodyKind::Stream(stream), status_code)
    }

    fn with_body(body: ResponseBodyKind, status_code: u16) -> Self {
        Self {
            status_code,
            status_message: None,
            headers: Headers::new(),
            is_redirect: false,
            redirects: Vec::new(),
            extra: Extra::new(),
            body,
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

    /// The body, when it is held in memory; `None` for a [`ByteStream`].
    pub fn bytes(&self) -> Option<&[u8]> {
        match &self.body {
            ResponseBodyKind::Bytes(b) => Some(b),
            ResponseBodyKind::Stream(_) => None,
        }
    }

    /// The body, owned, when it is held in memory; `None` for a [`ByteStream`].
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        match self.body {
            ResponseBodyKind::Bytes(b) => Some(b),
            ResponseBodyKind::Stream(_) => None,
        }
    }

    /// Splits off the body; the rest becomes a response with no data.
    pub(crate) fn into_parts(
        self,
        request_options: RequestOptions,
    ) -> (Response<()>, ResponseBodyKind) {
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

impl fmt::Debug for ResponseBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseBody")
            .field("status_code", &self.status_code)
            .field("headers", &self.headers)
            .finish_non_exhaustive()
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
