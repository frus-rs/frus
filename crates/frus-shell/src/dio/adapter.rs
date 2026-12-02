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

/// The body an [`HttpClientAdapter`] sends.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RequestBody {
    bytes: Vec<u8>,
}

impl RequestBody {
    /// A body made of `bytes`.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    /// The bytes, when the body is held in memory.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        Some(&self.bytes)
    }

    /// How long the body is, when that is known.
    pub fn len(&self) -> Option<usize> {
        Some(self.bytes.len())
    }

    /// Whether the body is known to be empty.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The bytes, owned, when the body is held in memory.
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        Some(self.bytes)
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
