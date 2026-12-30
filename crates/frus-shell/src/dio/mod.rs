// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Dio**: the HTTP client for real applications, behind the `net` feature (JSON with
//! the `json` feature), on every platform.
//!
//! A `Dio` holds the configuration every request starts from (`BaseOptions`: a base
//! address, headers, query parameters, timeouts, how to read responses, which statuses
//! are a success) and the engine requests go through (`HttpClientAdapter`). Each request
//! may change any of it with its own `Options`.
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
//! **Interceptors** see every request before it is sent, every response and every error,
//! and may change them, answer in the server's place, or retry (`Interceptor`,
//! `InterceptorsWrapper`, `QueuedInterceptor` for one call at a time, `LogInterceptor`).
//! A **`CancelToken`** stops the requests it is given to, wherever they are.
//!
//! ```no_run
//! use frus_shell::dio::{CancelToken, Dio, InterceptorsWrapper, LogInterceptor};
//!
//! # async fn run() -> Result<(), frus_shell::dio::DioException> {
//! let mut dio = Dio::new();
//! dio.interceptors.push(InterceptorsWrapper::new().on_request(|mut options, handler| {
//!     options.headers.set("Authorization", "Bearer secret");
//!     handler.next(options);
//! }));
//! dio.interceptors.push(LogInterceptor::new());
//!
//! let token = CancelToken::new();
//! let request = dio.get("https://api.example.com/feed").cancel_token(&token);
//! // `token.cancel("left the page")` from anywhere stops it.
//! let _feed = request.await?;
//! # Ok(()) }
//! ```
//!
//! The older [`crate::Request`] builder and [`crate::fetch`] shortcut
//! remain, unchanged.

mod adapter;
#[cfg(web)]
mod browser_adapter;
mod cancel;
mod cookie;
mod data;
mod exception;
mod formdata;
mod headers;
mod interceptor;
#[cfg(not(web))]
mod io_adapter;
mod log_interceptor;
mod options;
mod params;
mod response;
pub(crate) mod tls;
mod transformer;

use std::future::IntoFuture;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use cancel::{or_cancel, Raced};
use response::ResponseBodyKind;

pub use adapter::{DioFuture, HttpClientAdapter, MaybeSend, MaybeSendSync, RequestBody};
#[cfg(web)]
pub use browser_adapter::BrowserHttpClientAdapter;
pub use cancel::{CancelToken, WhenCancel};
pub use cookie::{
    cookie_manager, Cookie, CookieJar, CookieManager, DefaultCookieJar, PersistCookieJar, SameSite,
};
pub use data::{RequestData, ResponseData};
pub use exception::{DioException, DioExceptionType};
pub use formdata::{FormData, MultipartFile};
pub use headers::Headers;
pub use interceptor::{
    ErrorInterceptorHandler, ErrorOutcome, HandlerOutcome, ImplyContentTypeInterceptor,
    Interceptor, InterceptorFuture, Interceptors, InterceptorsWrapper, QueuedInterceptor,
    QueuedInterceptorsWrapper, RequestInterceptorHandler, RequestOutcome,
    ResponseInterceptorHandler, ResponseOutcome,
};
#[cfg(not(web))]
pub use io_adapter::IoHttpClientAdapter;
pub use log_interceptor::LogInterceptor;
pub use options::{
    BaseOptions, Extra, Options, ProgressCallback, RequestOptions, ResponseType, ValidateStatus,
};
pub use params::{ListFormat, ParamValue, Parameters};
pub use response::{ByteStream, RedirectRecord, Response, ResponseBody};
pub use tls::{public_key_der, sha256, BadCertificateCallback, CertificateVerification, Pin};
pub use transformer::{BackgroundTransformer, SyncTransformer, Transformer};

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
/// its own [`options`](Dio::options) and its own list of
/// [`interceptors`](Dio::interceptors) (the interceptors in it are shared). See the
/// [module documentation](self).
#[derive(Clone)]
#[non_exhaustive]
pub struct Dio {
    /// What every request starts from; change it in place.
    pub options: BaseOptions,
    /// The steps every request goes through, in order (see [`Interceptor`]). It starts
    /// with an [`ImplyContentTypeInterceptor`].
    pub interceptors: Interceptors,
    /// The engine requests go through.
    pub http_client_adapter: Arc<dyn HttpClientAdapter>,
    /// How a request's body is encoded and a response's body decoded (see [`Transformer`]).
    /// A [`BackgroundTransformer`] by default, which moves JSON off the calling thread.
    pub transformer: Arc<dyn Transformer>,
    /// How the native engine checks a server's certificate: the pins and the
    /// bad-certificate hook (see [`pin_certificates`](Dio::pin_certificates) and
    /// [`on_bad_certificate`](Dio::on_bad_certificate)). Ignored on the web.
    verification: CertificateVerification,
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
            .field("interceptors", &self.interceptors)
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
            interceptors: Interceptors::new(),
            http_client_adapter: default_adapter(),
            transformer: Arc::new(BackgroundTransformer::new()),
            verification: CertificateVerification::new(),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Makes requests succeed **only** against the certificates whose DER bytes are given:
    /// a proxy that presents another certificate, even one a real authority signed, is
    /// refused with a [`BadCertificate`](DioExceptionType::BadCertificate). The strong
    /// defence against a man-in-the-middle proxy; it needs no system trust store and works
    /// on every native platform.
    ///
    /// Calling it again adds more pins. See also
    /// [`pin_public_keys`](Dio::pin_public_keys). **On the web** the browser owns
    /// certificates and this is ignored.
    pub fn pin_certificates(mut self, certificates: impl IntoIterator<Item = Vec<u8>>) -> Self {
        self.verification = self
            .verification
            .with_pins(certificates.into_iter().map(Pin::CertificateDer));
        self.apply_verification();
        self
    }

    /// Makes requests succeed only against a certificate whose SHA-256 fingerprint is one
    /// of `fingerprints` (what `openssl x509 -fingerprint -sha256` prints, as 32 bytes).
    /// **Ignored on the web.**
    pub fn pin_certificate_fingerprints(
        mut self,
        fingerprints: impl IntoIterator<Item = [u8; 32]>,
    ) -> Self {
        self.verification = self
            .verification
            .with_pins(fingerprints.into_iter().map(Pin::CertificateSha256));
        self.apply_verification();
        self
    }

    /// Makes requests succeed only against a server whose public key (the SHA-256 of its
    /// `SubjectPublicKeyInfo`, the HPKP-style pin) is one of `keys`. A public-key pin
    /// survives a certificate renewal that keeps the key. **Ignored on the web.**
    pub fn pin_public_keys(mut self, keys: impl IntoIterator<Item = [u8; 32]>) -> Self {
        self.verification = self
            .verification
            .with_pins(keys.into_iter().map(Pin::PublicKeySha256));
        self.apply_verification();
        self
    }

    /// Asks `callback` about a certificate the system trust store refused, before the
    /// request fails: it is given the certificate's DER bytes and the host, and returns
    /// `true` to accept it (a self-signed certificate on a development server). Dio's
    /// `badCertificateCallback`. **Ignored on the web**, where the browser owns
    /// certificates.
    pub fn on_bad_certificate(mut self, callback: impl Into<BadCertificateCallback>) -> Self {
        self.verification = self.verification.with_bad_certificate(callback);
        self.apply_verification();
        self
    }

    /// Sets the whole [`CertificateVerification`] (its pins and hook) at once, replacing
    /// what was set. **Ignored on the web.**
    pub fn certificate_verification(mut self, verification: CertificateVerification) -> Self {
        self.verification = verification;
        self.apply_verification();
        self
    }

    /// Rebuilds the native engine to honour the current certificate verification. On the
    /// web the browser owns certificates, so this only warns that the setting has no
    /// effect.
    fn apply_verification(&mut self) {
        #[cfg(not(web))]
        {
            self.http_client_adapter =
                Arc::new(IoHttpClientAdapter::with_verification(&self.verification));
        }
        #[cfg(web)]
        {
            if !self.verification.is_default() {
                log::warn!(
                    "dio: certificate pinning and the bad-certificate hook are not available \
                     on the web; the browser manages certificates"
                );
            }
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
    /// address, headers and everything else, none of this client's [`BaseOptions`]. It
    /// goes through this client's [`interceptors`](Dio::interceptors), like any request:
    /// what an interceptor retrying a request calls.
    ///
    /// Unlike a request made with [`get`](Dio::get) and the others, one whose
    /// [`cancel_token`](RequestOptions::cancel_token) is already cancelled still goes
    /// through the error interceptors.
    pub fn fetch(
        &self,
        request_options: RequestOptions,
    ) -> DioFuture<Result<Response, DioException>> {
        let adapter = self.http_client_adapter.clone();
        let transformer = self.transformer.clone();
        let interceptors = self.interceptors.clone();
        let closed = self.is_closed();
        Box::pin(async move {
            if closed {
                return Err(closed_error(request_options));
            }
            let answer = perform(&interceptors, adapter, transformer.clone(), request_options)
                .await?
                .buffered()
                .await?;
            answer.into_dynamic(&transformer).await
        })
    }
}

/// What a request's flow ends with: the bare answer when no interceptor had to see it (its
/// body still the raw bytes, or a stream), or the response the interceptors handed on (its
/// body already a dynamic [`ResponseData`]).
enum Answer {
    Raw(Raw),
    Dynamic(Response),
    Stream(StreamOutcome),
}

impl Answer {
    /// Collapses a streamed answer into bytes: the whole body is read into memory. Only the
    /// buffered finishers (`send`, `text`, `bytes`, `json`) call it; `stream` and `download`
    /// keep the stream.
    async fn buffered(self) -> Result<Answer, DioException> {
        match self {
            Answer::Stream(outcome) => outcome.into_raw().await.map(Answer::Raw),
            other => Ok(other),
        }
    }

    /// The dynamic response: the raw bytes decoded through the `transformer` (off the calling
    /// thread for a large JSON body), or the one the interceptors handed on.
    async fn into_dynamic(
        self,
        transformer: &Arc<dyn Transformer>,
    ) -> Result<Response, DioException> {
        match self {
            Answer::Raw(raw) => raw.into_dynamic(transformer).await,
            Answer::Dynamic(response) => Ok(response),
            // `buffered` runs before `into_dynamic`, so a stream never reaches here.
            Answer::Stream(_) => unreachable!("a stream must be buffered before into_dynamic"),
        }
    }

    /// The body made into a `T`: by `decode` straight from the bytes when no interceptor
    /// rewrote the body (the common path — no `serde_json::Value` round-trip, so a `i128` or
    /// a very large integer keeps its precision), or by `convert` from the dynamic value an
    /// interceptor handed on.
    fn into_typed<T>(
        self,
        decode: impl FnOnce(Vec<u8>) -> Result<Option<T>, String>,
        convert: impl FnOnce(ResponseData) -> Result<Option<T>, String>,
    ) -> Result<Response<T>, DioException> {
        match self {
            Answer::Raw(raw) => raw.into_typed(decode),
            Answer::Dynamic(mut response) => {
                let data = match response.data.take() {
                    Some(data) => convert(data)
                        .map_err(|e| DioException::unknown(response.request_options.clone(), e))?,
                    None => None,
                };
                Ok(response.with_data(data))
            }
            Answer::Stream(_) => unreachable!("a stream must be buffered before into_typed"),
        }
    }
}

/// Takes the request through the interceptors and the engine. With no interceptor but the
/// default one, the request goes straight to the engine, its content type implied.
async fn perform(
    interceptors: &Interceptors,
    adapter: Arc<dyn HttpClientAdapter>,
    transformer: Arc<dyn Transformer>,
    mut request_options: RequestOptions,
) -> Result<Answer, DioException> {
    if let Some(imply) = interceptors.only_defaults() {
        if imply {
            data::imply_content_type(&mut request_options);
        }
        return dispatch(adapter, transformer, request_options).await;
    }
    // With interceptors a streamed response is not buffered for the response hooks; its
    // stream is stashed and paired with the metadata response the hooks handed on.
    let stash: Arc<std::sync::Mutex<Option<ByteStream>>> = Arc::default();
    let stash2 = stash.clone();
    let response = interceptor::run(interceptors, request_options, move |options| {
        let adapter = adapter.clone();
        let transformer = transformer.clone();
        let stash = stash2.clone();
        async move {
            match dispatch(adapter, transformer.clone(), options).await? {
                // The response hooks need a dynamic value, so the body is decoded here.
                Answer::Raw(raw) => raw.into_dynamic(&transformer).await,
                Answer::Dynamic(response) => Ok(response),
                Answer::Stream(StreamOutcome { response, stream }) => {
                    // Only an accepted stream reaches here (a refused one is an `Err` from
                    // `dispatch`); stash the body and hand on the metadata.
                    *stash.lock().unwrap_or_else(|e| e.into_inner()) = Some(stream);
                    Ok(response.with_data(None))
                }
            }
        }
    })
    .await;
    if let Some(stream) = stash.lock().unwrap_or_else(|e| e.into_inner()).take() {
        // The engine streamed: pair the stream with the (hook-adjusted) metadata response.
        let response = response?;
        return Ok(Answer::Stream(StreamOutcome {
            response: response.with_data(None),
            stream,
        }));
    }
    response.map(Answer::Dynamic)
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
    cancel_token: Option<CancelToken>,
    on_send_progress: Option<ProgressCallback>,
    on_receive_progress: Option<ProgressCallback>,
    delete_on_error: bool,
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
            .field("cancel_token", &self.cancel_token)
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
            cancel_token: None,
            on_send_progress: None,
            on_receive_progress: None,
            delete_on_error: true,
            deferred: None,
        }
    }

    /// The token that cancels this request (see [`CancelToken`]); it wins over the one of
    /// the [`options`](DioRequest::options). One token may be given to many requests.
    pub fn cancel_token(mut self, token: &CancelToken) -> Self {
        self.cancel_token = Some(token.clone());
        self
    }

    /// Told as the request's body is sent, `count` bytes of `total` so far (`total` `-1`
    /// when unknown). See [`ProgressCallback`].
    pub fn on_send_progress(mut self, callback: impl Into<ProgressCallback>) -> Self {
        self.on_send_progress = Some(callback.into());
        self
    }

    /// Told as the response's body is received, `count` bytes of `total` so far (`total`
    /// `-1` when unknown). See [`ProgressCallback`].
    pub fn on_receive_progress(mut self, callback: impl Into<ProgressCallback>) -> Self {
        self.on_receive_progress = Some(callback.into());
        self
    }

    /// Whether a failed or cancelled [`download`](DioRequest::download) deletes the partial
    /// file. `true` by default.
    pub fn delete_on_error(mut self, delete: bool) -> Self {
        self.delete_on_error = delete;
        self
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
        if self.cancel_token.is_some() {
            options.cancel_token = self.cancel_token.clone();
        }
        if self.on_send_progress.is_some() {
            options.on_send_progress = self.on_send_progress.clone();
        }
        if self.on_receive_progress.is_some() {
            options.on_receive_progress = self.on_receive_progress.clone();
        }
        options.compose(
            &self.dio.options,
            self.path.clone(),
            self.data.clone(),
            self.query_parameters.as_ref(),
        )
    }

    fn prepare(self, response_type: Option<ResponseType>) -> Prepared {
        let request_options = self.compose(response_type);
        let deferred = self.deferred;
        let dio = self.dio;
        let closed = dio.is_closed();
        Prepared {
            request_options,
            adapter: dio.http_client_adapter,
            transformer: dio.transformer,
            interceptors: dio.interceptors,
            closed,
            deferred,
        }
    }

    /// Runs the request up to an [`Answer`] (any streamed body buffered), handing back the
    /// transformer the finisher needs to decode a dynamic answer.
    #[allow(clippy::type_complexity)]
    fn start_buffered(
        self,
        response_type: Option<ResponseType>,
    ) -> DioFuture<Result<(Answer, Arc<dyn Transformer>), DioException>> {
        let Prepared {
            request_options,
            adapter,
            transformer,
            interceptors,
            closed,
            deferred,
        } = self.prepare(response_type);
        Box::pin(async move {
            if let Some(error) = early_error(&request_options, closed, &deferred) {
                return Err(error);
            }
            let answer = perform(&interceptors, adapter, transformer.clone(), request_options)
                .await?
                .buffered()
                .await?;
            Ok((answer, transformer))
        })
    }

    /// Sends the request: the [`Response`]'s data is what the
    /// [`ResponseType`] makes of the body. The same as awaiting the request.
    pub fn send(self) -> DioFuture<Result<Response, DioException>> {
        let started = self.start_buffered(None);
        Box::pin(async move {
            let (answer, transformer) = started.await?;
            answer.into_dynamic(&transformer).await
        })
    }

    /// Sends the request and reads the body as **text** (UTF-8, an invalid sequence
    /// becoming `U+FFFD`), whatever its content type.
    pub fn text(self) -> DioFuture<Result<Response<String>, DioException>> {
        let started = self.start_buffered(Some(ResponseType::Plain));
        Box::pin(async move {
            let (answer, _) = started.await?;
            answer.into_typed(
                |bytes| Ok(Some(data::lossy(bytes))),
                |data| {
                    Ok(Some(match data {
                        ResponseData::Text(text) => text,
                        ResponseData::Bytes(bytes) => data::lossy(bytes),
                        #[cfg(feature = "json")]
                        ResponseData::Json(value) => value.to_string(),
                    }))
                },
            )
        })
    }

    /// Sends the request and keeps the body as **bytes**.
    pub fn bytes(self) -> DioFuture<Result<Response<Vec<u8>>, DioException>> {
        let started = self.start_buffered(Some(ResponseType::Bytes));
        Box::pin(async move {
            let (answer, _) = started.await?;
            answer.into_typed(
                |bytes| Ok(Some(bytes)),
                |data| {
                    Ok(Some(match data {
                        ResponseData::Bytes(bytes) => bytes,
                        ResponseData::Text(text) => text.into_bytes(),
                        #[cfg(feature = "json")]
                        ResponseData::Json(value) => value.to_string().into_bytes(),
                    }))
                },
            )
        })
    }

    /// Sends the request and returns its body as a [`ByteStream`] to pull a chunk at a time,
    /// instead of reading it into memory (sets [`ResponseType::Stream`]). The response's
    /// `data` is the stream.
    ///
    /// A refused status is a [`BadResponse`](DioExceptionType::BadResponse), as for a
    /// buffered request. Cancelling the request, or dropping the stream, closes the
    /// connection.
    pub fn stream(self) -> DioFuture<Result<Response<ByteStream>, DioException>> {
        let Prepared {
            request_options,
            adapter,
            transformer,
            interceptors,
            closed,
            deferred,
        } = self.prepare(Some(ResponseType::Stream));
        Box::pin(async move {
            if let Some(error) = early_error(&request_options, closed, &deferred) {
                return Err(error);
            }
            match perform(&interceptors, adapter, transformer.clone(), request_options).await? {
                Answer::Stream(StreamOutcome { response, stream }) => {
                    Ok(response.with_data(Some(stream)))
                }
                // An engine that buffered a stream request anyway: hand the bytes back as
                // one chunk.
                other => {
                    let response = other.into_dynamic(&transformer).await?;
                    let bytes = match &response.data {
                        Some(ResponseData::Bytes(b)) => b.clone(),
                        Some(ResponseData::Text(t)) => t.clone().into_bytes(),
                        #[cfg(feature = "json")]
                        Some(ResponseData::Json(v)) => v.to_string().into_bytes(),
                        None => Vec::new(),
                    };
                    Ok(response.with_data(Some(ByteStream::from_bytes(bytes))))
                }
            }
        })
    }

    /// Sends the request and writes its body to the file at `path`, reporting receive
    /// progress (see [`on_receive_progress`](DioRequest::on_receive_progress)) without
    /// holding the whole body in memory. The returned [`Response`] has no `data` (the body
    /// went to the file).
    ///
    /// The body is streamed into a `<path>.fruspart` sibling and **moved onto `path` only
    /// once it is whole**, so a failed or cancelled download never truncates a file already
    /// at `path` (an improvement over Dio, which writes `path` directly). On a failure or a
    /// cancellation the partial sibling is deleted unless
    /// [`delete_on_error(false)`](DioRequest::delete_on_error), which keeps it at
    /// `<path>.fruspart`.
    ///
    /// On the web there is no file path to write to: this fails, and the body should be read
    /// with [`bytes`](DioRequest::bytes) or [`stream`](DioRequest::stream) and saved by the
    /// page.
    pub fn download(
        self,
        path: impl Into<std::path::PathBuf>,
    ) -> DioFuture<Result<Response<()>, DioException>> {
        let path = path.into();
        #[cfg(web)]
        {
            let _ = &path;
            let options = self.compose(Some(ResponseType::Stream));
            Box::pin(async move {
                Err(DioException::unknown(
                    options,
                    "downloading to a file path is not available in the browser; read the body \
                     with bytes() or stream() and save it from the page",
                ))
            })
        }
        #[cfg(not(web))]
        {
            let delete_on_error = self.delete_on_error;
            let stream = self.stream();
            Box::pin(async move {
                let mut response = stream.await?;
                let request_options = response.request_options.clone();
                let body = response.data.take().expect("stream() gives a body");
                download_to_file(&path, body, delete_on_error, request_options).await?;
                Ok(response.with_data(None))
            })
        }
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
        let started = self.start_buffered(Some(ResponseType::Json));
        Box::pin(async move {
            let (answer, _) = started.await?;
            // The common path parses the bytes straight into `T` (no `Value` round-trip);
            // only when an interceptor handed on a dynamic value is it converted.
            answer.into_typed(decode_json::<T>, convert_json::<T>)
        })
    }
}

/// Everything a request needs to run, moved out of the builder.
struct Prepared {
    request_options: RequestOptions,
    adapter: Arc<dyn HttpClientAdapter>,
    transformer: Arc<dyn Transformer>,
    interceptors: Interceptors,
    closed: bool,
    deferred: Option<String>,
}

/// The error a request fails with before it starts, if any: an already cancelled token, a
/// closed client, or a body that could not be prepared.
fn early_error(
    options: &RequestOptions,
    closed: bool,
    deferred: &Option<String>,
) -> Option<DioException> {
    // A request already cancelled does not start: no interceptor sees it.
    if let Some(error) = options
        .cancel_token
        .as_ref()
        .and_then(|t| t.error_for(options))
    {
        return Some(error);
    }
    if closed {
        return Some(closed_error(options.clone()));
    }
    deferred
        .as_ref()
        .map(|error| DioException::unknown(options.clone(), error.clone()))
}

/// The sibling file a download streams into before it is finished: `<name>.fruspart`. A
/// pre-existing target at `path` is never touched until the download succeeds.
#[cfg(not(web))]
fn partial_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".fruspart");
    path.with_file_name(name)
}

/// Streams `body` into a `<path>.fruspart` sibling and moves it onto `path` only once it is
/// whole, so a failed or cancelled download never truncates a pre-existing file at `path`.
/// On a failure or a cancellation the partial sibling is deleted when `delete_on_error`, and
/// kept at `<path>.fruspart` otherwise. Native only.
#[cfg(not(web))]
async fn download_to_file(
    path: &std::path::Path,
    mut body: ByteStream,
    delete_on_error: bool,
    options: RequestOptions,
) -> Result<(), DioException> {
    use std::io::Write;

    let temp = partial_path(path);
    // On a failure or a cancellation: drop the partial sibling when asked; `path` is never
    // touched before the final rename.
    let fail = |error: DioException| -> DioException {
        if delete_on_error {
            let _ = std::fs::remove_file(&temp);
        }
        error
    };
    let token = options.cancel_token.clone();
    let unknown = |e: std::io::Error, what: &str| {
        DioException::unknown(
            options.clone(),
            format!("cannot {what} {}: {e}", temp.display()),
        )
    };
    let file = std::fs::File::create(&temp).map_err(|e| unknown(e, "create"))?;
    let mut writer = std::io::BufWriter::new(file);
    loop {
        match or_cancel(body.next(), token.clone()).await {
            Raced::Done(Some(Ok(chunk))) => {
                if let Err(e) = writer.write_all(&chunk) {
                    return Err(fail(unknown(e, "write")));
                }
            }
            Raced::Done(Some(Err(e))) => return Err(fail(e)),
            Raced::Done(None) => break,
            Raced::Cancelled => {
                return Err(fail(
                    token
                        .and_then(|t| t.error_for(&options))
                        .unwrap_or_else(|| DioException::request_cancelled(options.clone(), "")),
                ));
            }
        }
    }
    if let Err(e) = writer.flush() {
        return Err(fail(unknown(e, "finish writing")));
    }
    drop(writer); // close the handle before moving it (Windows will not rename an open file)
    std::fs::rename(&temp, path).map_err(|e| {
        fail(DioException::unknown(
            options.clone(),
            format!(
                "cannot move {} onto {}: {e}",
                temp.display(),
                path.display()
            ),
        ))
    })?;
    Ok(())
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

/// The data the interceptors handed on, as a `T`: JSON converted, text and bytes parsed.
#[cfg(feature = "json")]
fn convert_json<T: serde::de::DeserializeOwned>(data: ResponseData) -> Result<Option<T>, String> {
    match data {
        ResponseData::Json(value) => serde_json::from_value(value)
            .map(Some)
            .map_err(|e| format!("the response is not the JSON expected: {e}")),
        ResponseData::Text(text) => decode_json(text.into_bytes()),
        ResponseData::Bytes(bytes) => decode_json(bytes),
    }
}

impl IntoFuture for DioRequest {
    type Output = Result<Response, DioException>;
    type IntoFuture = DioFuture<Result<Response, DioException>>;

    fn into_future(self) -> Self::IntoFuture {
        self.send()
    }
}

/// A response whose body is still the raw bytes (no interceptor saw it), and whether its
/// status passed. The bytes are decoded once, at the finisher, so a typed answer is parsed
/// straight into its type.
struct Raw {
    response: Response<()>,
    bytes: Option<Vec<u8>>,
    accepted: bool,
}

impl Raw {
    /// The body refused by its status, as a [`ResponseData`]: what a
    /// [`BadResponse`](DioExceptionType::BadResponse) carries.
    fn refused(self) -> DioException {
        let data = self.bytes.and_then(|b| refused_data(b, &self.response));
        bad_response(self.response.with_data(data))
    }

    /// The bytes decoded through the `transformer` (off the calling thread for a large JSON
    /// body), or the [`BadResponse`](DioExceptionType::BadResponse) for a refused status.
    async fn into_dynamic(
        self,
        transformer: &Arc<dyn Transformer>,
    ) -> Result<Response, DioException> {
        if !self.accepted {
            return Err(self.refused());
        }
        let data = match self.bytes {
            Some(bytes) => {
                transformer
                    .transform_response(
                        &self.response.request_options,
                        &self.response.headers,
                        bytes,
                    )
                    .await?
            }
            None => None,
        };
        Ok(self.response.with_data(data))
    }

    /// The bytes made straight into a `T` by `decode` (no `ResponseData` round-trip); a
    /// refused status is a bad response carrying the body.
    fn into_typed<T>(
        self,
        decode: impl FnOnce(Vec<u8>) -> Result<Option<T>, String>,
    ) -> Result<Response<T>, DioException> {
        if !self.accepted {
            return Err(self.refused());
        }
        let request_options = self.response.request_options.clone();
        let data = match self.bytes {
            Some(bytes) => decode(bytes).map_err(|e| DioException::unknown(request_options, e))?,
            None => None,
        };
        Ok(self.response.with_data(data))
    }
}

/// A streamed response: the metadata and the body to pull a chunk at a time. Only an
/// accepted status reaches here; a refused one is a [`BadResponse`](DioExceptionType::BadResponse)
/// built in [`dispatch`].
struct StreamOutcome {
    response: Response<()>,
    stream: ByteStream,
}

impl StreamOutcome {
    /// Reads the whole stream into memory as the raw bytes: the buffered fallback for a
    /// streamed answer a buffered finisher asked for.
    async fn into_raw(self) -> Result<Raw, DioException> {
        let StreamOutcome { response, stream } = self;
        let bytes = stream.collect().await?;
        Ok(Raw {
            response,
            bytes: Some(bytes),
            accepted: true,
        })
    }
}

/// The body of a refused response, for its [`BadResponse`](DioExceptionType::BadResponse):
/// what the response type makes of it, or the text when it cannot be read that way.
fn refused_data(bytes: Vec<u8>, response: &Response<()>) -> Option<ResponseData> {
    let response_type = response.request_options.response_type;
    if response_type == ResponseType::Bytes {
        return Some(ResponseData::Bytes(bytes));
    }
    // Only JSON can fail to decode, and the text is then the best that can be kept.
    let text = data::lossy(bytes);
    match data::decode_dynamic(text.clone().into_bytes(), response_type, &response.headers) {
        Ok(data) => data,
        Err(_) => Some(ResponseData::Text(text)),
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

/// Encodes the body, hands the request to the engine, checks the status and decodes the
/// body (unless it was asked for as a stream). A cancellation stops waiting for the engine,
/// whatever the engine does about it.
async fn dispatch(
    adapter: Arc<dyn HttpClientAdapter>,
    transformer: Arc<dyn Transformer>,
    request_options: RequestOptions,
) -> Result<Answer, DioException> {
    if !is_token(&request_options.method) {
        let method = request_options.method.clone();
        return Err(DioException::unknown(
            request_options,
            format!("{method:?} is not a valid HTTP method"),
        ));
    }
    let body = transformer.transform_request(&request_options).await?;
    let token = request_options.cancel_token.clone();
    let fetch = adapter.fetch(request_options.clone(), body);
    let response_body = match or_cancel(fetch, token.clone()).await {
        Raced::Done(result) => result?,
        Raced::Cancelled => {
            return Err(token
                .and_then(|t| t.error_for(&request_options))
                .unwrap_or_else(|| DioException::request_cancelled(request_options, "")));
        }
    };
    let status = response_body.status_code;
    let accepted = request_options.validate_status.call(status);
    let keep = accepted || request_options.receive_data_when_status_error;
    let (response, body) = response_body.into_parts(request_options);
    match body {
        ResponseBodyKind::Stream(stream) if accepted => {
            Ok(Answer::Stream(StreamOutcome { response, stream }))
        }
        ResponseBodyKind::Stream(stream) => {
            // A refused streamed status: read the body so the error can carry it.
            let bytes = stream.collect().await.unwrap_or_default();
            let data = keep.then(|| refused_data(bytes, &response)).flatten();
            Err(bad_response(response.with_data(data)))
        }
        ResponseBodyKind::Bytes(bytes) => {
            // The body is left as raw bytes; the finisher decodes it once (a typed answer
            // straight into its type, a dynamic one through the transformer).
            Ok(Answer::Raw(Raw {
                response,
                bytes: keep.then_some(bytes),
                accepted,
            }))
        }
    }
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
