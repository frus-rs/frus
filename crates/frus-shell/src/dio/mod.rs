// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Dio**: the HTTP client for real applications, behind the `net` feature (JSON with
//! the `json` feature), on every platform.
//!
//! A [`Dio`](crate::dio::Dio) holds the configuration every request starts from
//! ([`BaseOptions`](crate::dio::BaseOptions): a base address, headers, query parameters,
//! timeouts, how to read responses, which statuses are a success) and the engine
//! requests go through ([`HttpClientAdapter`](crate::dio::HttpClientAdapter)). Each
//! request may change any of it with its own [`Options`](crate::dio::Options).
//!
//! ```no_run
//! use std::time::Duration;
//! use frus_shell::dio::{BaseOptions, Dio, DioExceptionType, Options, Parameters};
//!
//! # async fn run() -> Result<(), frus_shell::dio::DioException> {
//! let dio = Dio::with_options(
//!     BaseOptions::new()
//!         .base_url("https://api.example.com/v1/")
//!         .connect_timeout(Duration::from_secs(5))
//!         .receive_timeout(Duration::from_secs(10))
//!         .header("Accept", "application/json"),
//! );
//!
//! // A GET with query parameters: `response.data` is JSON, text or bytes.
//! let response = dio.get("users").query("page", 2).await?;
//! println!("{} {}", response.status_code.unwrap_or(0), response);
//!
//! // A form, a header of its own, and a 404 that is not an error.
//! let response = dio
//!     .post("login")
//!     .data(Parameters::from([("user", "ada"), ("password", "secret")]))
//!     .options(Options::new().header("X-Trace", "1").validate_status(|s: u16| s < 500))
//!     .await?;
//!
//! // Every failure says what kind it is.
//! match dio.get("slow").await {
//!     Err(e) if e.kind == DioExceptionType::ReceiveTimeout => println!("too slow"),
//!     Err(e) => println!("{e}"),
//!     Ok(_) => {}
//! }
//! # Ok(()) }
//! ```
//!
//! Requests are futures, `Send` natively: await them in a `Command::perform_async`.
//! Natively they run on the blocking pool through `IoHttpClientAdapter`; on the web
//! through the browser's `XMLHttpRequest` (`BrowserHttpClientAdapter`, which documents
//! what the browser keeps to itself: redirects, the connection step, certificates).
//!
//! The older [`Request`](crate::Request) builder and [`fetch`](crate::fetch) shortcut
//! remain, unchanged.

mod adapter;
#[cfg(web)]
mod browser_adapter;
mod data;
mod exception;
mod headers;
#[cfg(not(web))]
mod io_adapter;
mod options;
mod params;
mod response;

use std::future::IntoFuture;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub use adapter::{DioFuture, HttpClientAdapter, MaybeSendSync, RequestBody};
#[cfg(web)]
pub use browser_adapter::BrowserHttpClientAdapter;
pub use data::{RequestData, ResponseData};
pub use exception::{DioException, DioExceptionType};
pub use headers::Headers;
#[cfg(not(web))]
pub use io_adapter::IoHttpClientAdapter;
pub use options::{BaseOptions, Extra, Options, RequestOptions, ResponseType, ValidateStatus};
pub use params::{ListFormat, ParamValue, Parameters};
pub use response::{RedirectRecord, Response, ResponseBody};

/// The engine a new [`Dio`] uses: `IoHttpClientAdapter` natively,
/// `BrowserHttpClientAdapter` on the web.
pub fn default_adapter() -> Arc<dyn HttpClientAdapter> {
    #[cfg(not(web))]
    {
        Arc::new(IoHttpClientAdapter::new())
    }
    // The web has one thread: the engine holds `XMLHttpRequest`s, which are neither `Send`
    // nor `Sync`, and the same `Arc` type is kept on every platform.
    #[cfg(web)]
    #[allow(clippy::arc_with_non_send_sync)]
    {
        Arc::new(BrowserHttpClientAdapter::new())
    }
}

/// The HTTP client: its configuration, its engine, and the requests made through them.
///
/// Cloning it is cheap and shares the engine (and so its connections); each clone has
/// its own [`options`](Dio::options). See the [module documentation](self).
#[derive(Clone)]
#[non_exhaustive]
pub struct Dio {
    /// What every request starts from; change it in place.
    pub options: BaseOptions,
    /// The engine requests go through.
    pub http_client_adapter: Arc<dyn HttpClientAdapter>,
    closed: Arc<AtomicBool>,
}

impl Default for Dio {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Dio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dio")
            .field("options", &self.options)
            .field("closed", &self.is_closed())
            .finish_non_exhaustive()
    }
}

macro_rules! method_shortcuts {
    ($($name:ident, $uri_name:ident => $verb:literal;)*) => {$(
        #[doc = concat!("A `", $verb, "` of `path`, joined to the base address (an absolute address is used as it is). Await it, or add data, query parameters and options first.")]
        pub fn $name(&self, path: impl Into<String>) -> DioRequest {
            DioRequest::new(self.clone(), path.into(), Some($verb))
        }

        #[doc = concat!("A `", $verb, "` of the address `uri`: [`", stringify!($name), "`](Dio::", stringify!($name), ") with an address rather than a path. A relative one is still joined to the base address.")]
        pub fn $uri_name(&self, uri: impl Into<String>) -> DioRequest {
            DioRequest::new(self.clone(), uri.into(), Some($verb))
        }
    )*};
}

impl Dio {
    /// A client with the default [`BaseOptions`] and the platform's engine.
    pub fn new() -> Self {
        Self::with_options(BaseOptions::new())
    }

    /// A client with `options` and the platform's engine.
    pub fn with_options(options: BaseOptions) -> Self {
        Self {
            options,
            http_client_adapter: default_adapter(),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Closes the client and its engine: a later request fails with a
    /// [`ConnectionError`](DioExceptionType::ConnectionError). With `force`, the requests
    /// under way are broken off too; without it they finish. Every clone is closed.
    pub fn close(&self, force: bool) {
        self.closed.store(true, Ordering::SeqCst);
        self.http_client_adapter.close(force);
    }

    /// Whether [`close`](Dio::close) was called.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    method_shortcuts! {
        get, get_uri => "GET";
        post, post_uri => "POST";
        put, put_uri => "PUT";
        patch, patch_uri => "PATCH";
        delete, delete_uri => "DELETE";
        head, head_uri => "HEAD";
        query, query_uri => "QUERY";
    }

    /// A request of `path` with the method of its [`Options`] (`GET` unless they or the
    /// [`BaseOptions`] say otherwise).
    pub fn request(&self, path: impl Into<String>) -> DioRequest {
        DioRequest::new(self.clone(), path.into(), None)
    }

    /// [`request`](Dio::request) with an address rather than a path.
    pub fn request_uri(&self, uri: impl Into<String>) -> DioRequest {
        DioRequest::new(self.clone(), uri.into(), None)
    }

    /// Sends a request whose options are already merged, as they are: its own base
    /// address, headers and everything else, none of this client's [`BaseOptions`].
    pub fn fetch(
        &self,
        request_options: RequestOptions,
    ) -> DioFuture<Result<Response, DioException>> {
        let adapter = self.http_client_adapter.clone();
        let closed = self.is_closed();
        Box::pin(async move {
            if closed {
                return Err(closed_error(request_options));
            }
            dispatch(adapter, request_options).await?.into_dynamic()
        })
    }
}

/// A request being put together: what [`Dio::get`] and the others return.
///
/// Add [`data`](DioRequest::data), [`query`](DioRequest::query) parameters and
/// [`options`](DioRequest::options), then **await** it for a [`Response`] whose data is a
/// [`ResponseData`], or finish with [`text`](DioRequest::text),
/// [`bytes`](DioRequest::bytes) or [`json`](DioRequest::json) for a typed one.
#[must_use = "a request does nothing until it is awaited"]
pub struct DioRequest {
    dio: Dio,
    path: String,
    method: Option<&'static str>,
    data: Option<RequestData>,
    query_parameters: Option<Parameters>,
    options: Option<Options>,
    deferred: Option<String>,
}

impl std::fmt::Debug for DioRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DioRequest")
            .field("method", &self.method)
            .field("path", &self.path)
            .field("data", &self.data)
            .field("query_parameters", &self.query_parameters)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl DioRequest {
    fn new(dio: Dio, path: String, method: Option<&'static str>) -> Self {
        Self {
            dio,
            path,
            method,
            data: None,
            query_parameters: None,
            options: None,
            deferred: None,
        }
    }

    /// The body's data: text, bytes, a form, or JSON (see [`RequestData`]).
    pub fn data(mut self, data: impl Into<RequestData>) -> Self {
        self.data = Some(data.into());
        self
    }

    /// Any `Serialize` value as the body, in JSON (the `json` feature). A value that cannot
    /// be serialised makes the request fail with an
    /// [`Unknown`](DioExceptionType::Unknown) exception when it is awaited.
    #[cfg(feature = "json")]
    pub fn data_json<T: serde::Serialize + ?Sized>(mut self, value: &T) -> Self {
        match RequestData::json(value) {
            Ok(data) => self.data = Some(data),
            Err(e) => self.deferred = Some(format!("the data cannot be serialised: {e}")),
        }
        self
    }

    /// The query parameters, added to the client's (these win).
    pub fn query_parameters(mut self, parameters: Parameters) -> Self {
        self.query_parameters
            .get_or_insert_with(Parameters::new)
            .add_all(&parameters);
        self
    }

    /// Adds the query parameter `name=value`.
    pub fn query(mut self, name: impl Into<String>, value: impl Into<ParamValue>) -> Self {
        self.query_parameters
            .get_or_insert_with(Parameters::new)
            .insert(name, value);
        self
    }

    /// This request's options. The method of a shortcut ([`Dio::get`], …) wins over theirs.
    pub fn options(mut self, options: Options) -> Self {
        self.options = Some(options);
        self
    }

    /// The options this request would be sent with: the client's and its own merged.
    pub fn request_options(&self) -> RequestOptions {
        self.compose(None)
    }

    fn compose(&self, response_type: Option<ResponseType>) -> RequestOptions {
        let mut options = self.options.clone().unwrap_or_default();
        if let Some(method) = self.method {
            options.method = Some(method.to_string());
        }
        if response_type.is_some() {
            options.response_type = response_type;
        }
        options.compose(
            &self.dio.options,
            self.path.clone(),
            self.data.clone(),
            self.query_parameters.as_ref(),
        )
    }

    fn start(self, response_type: Option<ResponseType>) -> DioFuture<Result<Raw, DioException>> {
        let request_options = self.compose(response_type);
        let adapter = self.dio.http_client_adapter.clone();
        let closed = self.dio.is_closed();
        let deferred = self.deferred;
        Box::pin(async move {
            if closed {
                return Err(closed_error(request_options));
            }
            if let Some(error) = deferred {
                return Err(DioException::unknown(request_options, error));
            }
            dispatch(adapter, request_options).await
        })
    }

    /// Sends the request: the [`Response`]'s data is what the
    /// [`ResponseType`] makes of the body. The same as awaiting the request.
    pub fn send(self) -> DioFuture<Result<Response, DioException>> {
        let raw = self.start(None);
        Box::pin(async move { raw.await?.into_dynamic() })
    }

    /// Sends the request and reads the body as **text** (UTF-8, an invalid sequence
    /// becoming `U+FFFD`), whatever its content type.
    pub fn text(self) -> DioFuture<Result<Response<String>, DioException>> {
        let raw = self.start(Some(ResponseType::Plain));
        Box::pin(async move { raw.await?.into_typed(|bytes| Ok(Some(data::lossy(bytes)))) })
    }

    /// Sends the request and keeps the body as **bytes**.
    pub fn bytes(self) -> DioFuture<Result<Response<Vec<u8>>, DioException>> {
        let raw = self.start(Some(ResponseType::Bytes));
        Box::pin(async move { raw.await?.into_typed(|bytes| Ok(Some(bytes))) })
    }

    /// Sends the request and reads the body as **JSON** into a `T` (the `json` feature),
    /// whatever its content type. An empty body is no data; a body that is not a `T` makes
    /// the request fail with an [`Unknown`](DioExceptionType::Unknown) exception.
    ///
    /// ```no_run
    /// use frus_shell::dio::Dio;
    ///
    /// #[derive(serde::Serialize, serde::Deserialize)]
    /// struct User {
    ///     name: String,
    /// }
    ///
    /// # async fn run() -> Result<(), frus_shell::dio::DioException> {
    /// let dio = Dio::new();
    /// let created = dio
    ///     .post("https://api.example.com/users")
    ///     .data_json(&User { name: "Ada".into() })
    ///     .json::<User>()
    ///     .await?;
    /// if let Some(user) = created.data {
    ///     println!("created {}", user.name);
    /// }
    /// # Ok(()) }
    /// ```
    #[cfg(feature = "json")]
    pub fn json<T: serde::de::DeserializeOwned + 'static>(
        self,
    ) -> DioFuture<Result<Response<T>, DioException>> {
        let raw = self.start(Some(ResponseType::Json));
        Box::pin(async move { raw.await?.into_typed(decode_json::<T>) })
    }
}

#[cfg(feature = "json")]
fn decode_json<T: serde::de::DeserializeOwned>(bytes: Vec<u8>) -> Result<Option<T>, String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| format!("the response is not the JSON expected: {e}"))
}

impl IntoFuture for DioRequest {
    type Output = Result<Response, DioException>;
    type IntoFuture = DioFuture<Result<Response, DioException>>;

    fn into_future(self) -> Self::IntoFuture {
        self.send()
    }
}

/// A response whose body is not made into data yet, and whether its status passed.
struct Raw {
    response: Response<()>,
    body: Option<Vec<u8>>,
    accepted: bool,
}

impl Raw {
    /// The body made into a [`ResponseData`], or the [`BadResponse`](DioExceptionType::BadResponse)
    /// for a refused status.
    fn into_dynamic(self) -> Result<Response, DioException> {
        let Raw {
            response,
            body,
            accepted,
        } = self;
        let data = match body {
            Some(bytes) => data::decode_dynamic(
                bytes,
                response.request_options.response_type,
                &response.headers,
            )
            .map_err(|e| DioException::unknown(response.request_options.clone(), e))?,
            None => None,
        };
        let response = response.with_data(data);
        if accepted {
            Ok(response)
        } else {
            Err(bad_response(response))
        }
    }

    /// The body made into a `T` by `decode`; a refused status still carries the body as a
    /// [`ResponseData`].
    fn into_typed<T>(
        self,
        decode: impl FnOnce(Vec<u8>) -> Result<Option<T>, String>,
    ) -> Result<Response<T>, DioException> {
        if !self.accepted {
            let Raw { response, body, .. } = self;
            let data = body.and_then(|bytes| {
                data::decode_dynamic(
                    bytes,
                    response.request_options.response_type,
                    &response.headers,
                )
                .ok()
                .flatten()
            });
            return Err(bad_response(response.with_data(data)));
        }
        let data = match self.body {
            Some(bytes) => decode(bytes)
                .map_err(|e| DioException::unknown(self.response.request_options.clone(), e))?,
            None => None,
        };
        Ok(self.response.with_data(data))
    }
}

/// What a request made after [`Dio::close`] fails with.
fn closed_error(request_options: RequestOptions) -> DioException {
    DioException::connection_error(
        request_options,
        "Dio can't establish a new connection after it was closed.",
    )
}

fn bad_response(response: Response) -> DioException {
    let status = response.status_code.unwrap_or(0);
    DioException::bad_response(status, response.request_options.clone(), response)
}

/// Encodes the body, hands the request to the engine and checks the status.
async fn dispatch(
    adapter: Arc<dyn HttpClientAdapter>,
    mut request_options: RequestOptions,
) -> Result<Raw, DioException> {
    data::imply_content_type(&mut request_options);
    if !is_token(&request_options.method) {
        let method = request_options.method.clone();
        return Err(DioException::unknown(
            request_options,
            format!("{method:?} is not a valid HTTP method"),
        ));
    }
    let body = data::transform_request(&request_options)
        .map_err(|e| DioException::unknown(request_options.clone(), e))?;
    let response_body = adapter
        .fetch(request_options.clone(), body.map(RequestBody::from_bytes))
        .await?;
    let status = response_body.status_code;
    let accepted = request_options.validate_status.call(status);
    let keep = accepted || request_options.receive_data_when_status_error;
    let (response, bytes) = response_body.into_parts(request_options);
    Ok(Raw {
        response,
        body: keep.then_some(bytes),
        accepted,
    })
}

/// Whether `method` is an HTTP token: letters, digits and ``!#$%&'*+-.^_`|~``.
fn is_token(method: &str) -> bool {
    !method.is_empty()
        && method.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_tokens() {
        assert!(is_token("GET") && is_token("QUERY") && is_token("M-SEARCH"));
        assert!(!is_token("") && !is_token("GE T") && !is_token("GET\r\n"));
    }

    #[test]
    fn a_shortcut_wins_over_the_method_of_its_options() {
        let dio = Dio::with_options(BaseOptions::new().base_url("https://a.com/"));
        let ro = dio
            .get("x")
            .options(Options::new().method("POST"))
            .query("q", 1)
            .request_options();
        assert_eq!(ro.method, "GET");
        assert_eq!(ro.uri(), "https://a.com/x?q=1");
        let ro = dio
            .request("x")
            .options(Options::new().method("patch"))
            .request_options();
        assert_eq!(ro.method, "PATCH");
    }

    #[test]
    fn clones_share_the_closed_state() {
        let dio = Dio::new();
        let other = dio.clone();
        dio.close(false);
        assert!(other.is_closed());
    }
}
