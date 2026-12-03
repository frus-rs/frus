// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The engine that moves the bytes: [`HttpClientAdapter`].

use std::future::Future;
use std::pin::Pin;

use super::exception::DioException;
use super::options::RequestOptions;
use super::response::ResponseBody;

/// A boxed future, `Send` natively, where requests run on the blocking pool, and not on
/// the web, where they run on the page's single thread.
#[cfg(not(web))]
pub type DioFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// A boxed future, `Send` natively, where requests run on the blocking pool, and not on
/// the web, where they run on the page's single thread.
#[cfg(web)]
pub type DioFuture<T> = Pin<Box<dyn Future<Output = T> + 'static>>;

/// `Send + Sync` natively; nothing on the web, whose values stay on the page's thread.
/// Implemented for every type that qualifies.
#[cfg(not(web))]
pub trait MaybeSendSync: Send + Sync {}
#[cfg(not(web))]
impl<T: Send + Sync + ?Sized> MaybeSendSync for T {}

/// `Send + Sync` natively; nothing on the web, whose values stay on the page's thread.
/// Implemented for every type that qualifies.
#[cfg(web)]
pub trait MaybeSendSync {}
#[cfg(web)]
impl<T: ?Sized> MaybeSendSync for T {}

/// `Send` natively; nothing on the web, whose futures stay on the page's thread.
/// Implemented for every type that qualifies.
#[cfg(not(web))]
pub trait MaybeSend: Send {}
#[cfg(not(web))]
impl<T: Send + ?Sized> MaybeSend for T {}

/// `Send` natively; nothing on the web, whose futures stay on the page's thread.
/// Implemented for every type that qualifies.
#[cfg(web)]
pub trait MaybeSend {}
#[cfg(web)]
impl<T: ?Sized> MaybeSend for T {}

/// The body an [`HttpClientAdapter`] sends: bytes held in memory, or (natively) a stream
/// read lazily from its source, such as a file or a [`FormData`](super::FormData) body.
///
/// A stream body has no bytes in memory ([`as_bytes`](RequestBody::as_bytes) and
/// [`into_bytes`](RequestBody::into_bytes) give `None`); its [`len`](RequestBody::len) is
/// known when the source knows it, and the native engine sends it with that
/// `Content-Length`. A stream body is sent once (a redirect that re-sends the body is not
/// followed for the methods that carry one).
#[non_exhaustive]
pub struct RequestBody {
    inner: BodyInner,
}

enum BodyInner {
    Bytes(Vec<u8>),
    /// A reader opened on demand, with its length when known. Native only: on the web a
    /// body is always built into bytes.
    #[cfg(not(web))]
    Stream {
        open: Box<dyn FnOnce() -> std::io::Result<Box<dyn std::io::Read + Send>> + Send>,
        len: Option<u64>,
    },
}

impl RequestBody {
    /// A body made of `bytes`.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self {
            inner: BodyInner::Bytes(bytes),
        }
    }

    /// A body read lazily from `open`, of `len` bytes when that is known. The reader is
    /// opened once, on the thread that sends the request. Native only.
    #[cfg(not(web))]
    pub(crate) fn from_stream(
        len: Option<u64>,
        open: impl FnOnce() -> std::io::Result<Box<dyn std::io::Read + Send>> + Send + 'static,
    ) -> Self {
        Self {
            inner: BodyInner::Stream {
                open: Box::new(open),
                len,
            },
        }
    }

    /// The bytes, when the body is held in memory; `None` for a stream.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match &self.inner {
            BodyInner::Bytes(b) => Some(b),
            #[cfg(not(web))]
            BodyInner::Stream { .. } => None,
        }
    }

    /// How long the body is, when that is known.
    pub fn len(&self) -> Option<usize> {
        match &self.inner {
            BodyInner::Bytes(b) => Some(b.len()),
            #[cfg(not(web))]
            BodyInner::Stream { len, .. } => len.map(|l| l as usize),
        }
    }

    /// Whether the body is known to be empty.
    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }

    /// The bytes, owned, when the body is held in memory; `None` for a stream.
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        match self.inner {
            BodyInner::Bytes(b) => Some(b),
            #[cfg(not(web))]
            BodyInner::Stream { .. } => None,
        }
    }

    /// Opens the body as a reader with its known length: the bytes as a cursor, or the
    /// stream's source. Consumes the body. Native only (the web always has bytes).
    #[cfg(not(web))]
    pub(crate) fn into_reader(
        self,
    ) -> std::io::Result<(Box<dyn std::io::Read + Send>, Option<u64>)> {
        match self.inner {
            BodyInner::Bytes(b) => {
                let len = Some(b.len() as u64);
                Ok((Box::new(std::io::Cursor::new(b)), len))
            }
            BodyInner::Stream { open, len } => Ok((open()?, len)),
        }
    }
}

impl std::fmt::Debug for RequestBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.inner {
            BodyInner::Bytes(b) => f
                .debug_struct("RequestBody")
                .field("bytes", &b.len())
                .finish(),
            #[cfg(not(web))]
            BodyInner::Stream { len, .. } => {
                f.debug_struct("RequestBody").field("stream", len).finish()
            }
        }
    }
}

/// The engine a [`Dio`](super::Dio) sends its requests through: swap it for another one
/// (a mock in tests, a client of your own) through
/// [`Dio::http_client_adapter`](super::Dio::http_client_adapter).
///
/// It receives the request's merged [`RequestOptions`] (the address is
/// [`RequestOptions::uri`]) and the body already encoded; it answers with the status, the
/// headers, the redirects it followed and the body's bytes, or a [`DioException`]. Making
/// the body into data, checking the status and implying the content type are the
/// client's work, not the adapter's.
///
/// The default engines are `IoHttpClientAdapter` natively
/// and `BrowserHttpClientAdapter` on the web.
///
/// ```
/// use frus_shell::dio::{
///     Dio, DioException, DioFuture, Headers, HttpClientAdapter, RequestBody, RequestOptions,
///     ResponseBody,
/// };
/// use std::sync::Arc;
///
/// /// Answers every request with the same JSON.
/// struct Canned;
///
/// impl HttpClientAdapter for Canned {
///     fn fetch(
///         &self,
///         _options: RequestOptions,
///         _body: Option<RequestBody>,
///     ) -> DioFuture<Result<ResponseBody, DioException>> {
///         Box::pin(async {
///             Ok(ResponseBody::from_string(r#"{"ok":true}"#, 200)
///                 .headers([("content-type", "application/json")].into()))
///         })
///     }
///
///     fn close(&self, _force: bool) {}
/// }
///
/// let mut dio = Dio::new();
/// dio.http_client_adapter = Arc::new(Canned);
/// ```
pub trait HttpClientAdapter: MaybeSendSync + 'static {
    /// Sends the request and waits for the whole answer.
    fn fetch(
        &self,
        options: RequestOptions,
        body: Option<RequestBody>,
    ) -> DioFuture<Result<ResponseBody, DioException>>;

    /// Stops the engine: later requests fail. With `force`, the requests under way are
    /// broken off as well (they fail with a
    /// [`ConnectionError`](super::DioExceptionType::ConnectionError)); without it they
    /// finish.
    fn close(&self, force: bool);
}
