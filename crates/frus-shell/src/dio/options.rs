// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The configuration of a request: [`BaseOptions`] (the client's), [`Options`] (one
//! request's) and [`RequestOptions`] (the two merged, what is sent).

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use super::cancel::CancelToken;
use super::data::RequestData;
use super::headers::Headers;
use super::params::{compose_url, ListFormat, Parameters};

/// What the response's body becomes in [`Response::data`](super::Response::data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[non_exhaustive]
pub enum ResponseType {
    /// **JSON**, the default: a body whose `Content-Type` says JSON (`application/json`,
    /// `text/json`, `…+json`) is parsed into
    /// [`ResponseData::Json`](super::ResponseData::Json), an empty one is no data; any
    /// other body is text, as with [`Plain`](ResponseType::Plain). Without the `json`
    /// feature every body is text.
    #[default]
    Json,
    /// **Text**: the body read as UTF-8 (an invalid sequence becomes `U+FFFD`).
    Plain,
    /// **Bytes**: the body as it came.
    Bytes,
    /// **Stream**: the body is not read into memory; it is delivered as a stream of byte
    /// chunks the caller pulls. Set by [`DioRequest::stream`](super::DioRequest::stream) and
    /// used by [`DioRequest::download`](super::DioRequest::download). See
    /// [`ByteStream`](super::ByteStream).
    Stream,
}

/// Decides whether a status code is a success. One that is not makes the request fail
/// with a [`DioExceptionType::BadResponse`](super::DioExceptionType::BadResponse) that
/// carries the response.
///
/// The default accepts `200..300`.
///
/// ```
/// use frus_shell::dio::ValidateStatus;
///
/// // 404 is an answer this application handles itself.
/// let validate = ValidateStatus::new(|status| status < 500);
/// assert!(validate.call(404));
/// assert!(!validate.call(503));
/// ```
#[derive(Clone)]
pub struct ValidateStatus(Arc<dyn Fn(u16) -> bool + Send + Sync>);

impl ValidateStatus {
    /// A check made of `f`.
    pub fn new(f: impl Fn(u16) -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// Asks the check about `status`.
    pub fn call(&self, status: u16) -> bool {
        (self.0)(status)
    }
}

impl Default for ValidateStatus {
    /// `200..300`.
    fn default() -> Self {
        Self::new(|status| (200..300).contains(&status))
    }
}

impl fmt::Debug for ValidateStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ValidateStatus(..)")
    }
}

impl<F: Fn(u16) -> bool + Send + Sync + 'static> From<F> for ValidateStatus {
    fn from(f: F) -> Self {
        Self::new(f)
    }
}

/// The type a [`ProgressCallback`] holds: `Send + Sync` natively (a request's options cross
/// to the blocking pool), nothing of the sort on the web.
#[cfg(not(web))]
type ProgressFn = dyn Fn(u64, i64) + Send + Sync;
/// The type a [`ProgressCallback`] holds.
#[cfg(web)]
type ProgressFn = dyn Fn(u64, i64);

/// Told how a request's body is sent, or a response's body received: `count` bytes so far
/// out of `total`, with `total` being `-1` when it is not known (no `Content-Length`).
///
/// Give one with [`DioRequest::on_send_progress`](super::DioRequest::on_send_progress) or
/// [`DioRequest::on_receive_progress`](super::DioRequest::on_receive_progress). `count`
/// never goes backwards and, when `total` is known, reaches it.
///
/// ```
/// use frus_shell::dio::ProgressCallback;
///
/// let progress = ProgressCallback::new(|count, total| {
///     if total > 0 {
///         println!("{}%", count * 100 / total as u64);
///     }
/// });
/// progress.call(50, 100);
/// ```
#[derive(Clone)]
pub struct ProgressCallback(Arc<ProgressFn>);

impl ProgressCallback {
    /// A callback made of `f`. `total` is `-1` when the length is unknown.
    pub fn new(f: impl Fn(u64, i64) + super::adapter::MaybeSendSync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// Tells the callback that `count` bytes of `total` have passed (`total` `-1` for
    /// unknown).
    pub fn call(&self, count: u64, total: i64) {
        (self.0)(count, total)
    }
}

impl fmt::Debug for ProgressCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProgressCallback(..)")
    }
}

impl<F: Fn(u64, i64) + super::adapter::MaybeSendSync + 'static> From<F> for ProgressCallback {
    fn from(f: F) -> Self {
        Self::new(f)
    }
}

/// Values of any type under a name, carried along with a request and its response: what
/// an application, or a step of its own, wants to pass to a later step.
///
/// ```
/// use frus_shell::dio::Extra;
///
/// let extra = Extra::new().with("retries", 3u32).with("label", "profile");
/// assert_eq!(extra.get::<u32>("retries"), Some(&3));
/// assert_eq!(extra.get::<&str>("label"), Some(&"profile"));
/// assert_eq!(extra.get::<i64>("retries"), None); // another type
/// ```
#[derive(Clone, Default)]
pub struct Extra {
    map: BTreeMap<String, Arc<dyn Any + Send + Sync>>,
}

impl Extra {
    /// Nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores `value` under `name`, replacing what was there.
    pub fn insert<T: Any + Send + Sync>(&mut self, name: impl Into<String>, value: T) {
        self.map.insert(name.into(), Arc::new(value));
    }

    /// [`insert`](Self::insert), chained.
    pub fn with<T: Any + Send + Sync>(mut self, name: impl Into<String>, value: T) -> Self {
        self.insert(name, value);
        self
    }

    /// The value under `name`, when there is one and it is a `T`.
    pub fn get<T: Any>(&self, name: &str) -> Option<&T> {
        self.map.get(name)?.downcast_ref::<T>()
    }

    /// Whether there is a value under `name`, whatever its type.
    pub fn contains_key(&self, name: &str) -> bool {
        self.map.contains_key(name)
    }

    /// Removes the value under `name`; whether there was one.
    pub fn remove(&mut self, name: &str) -> bool {
        self.map.remove(name).is_some()
    }

    /// Every name, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }

    /// How many values there are.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Stores every value of `other` here, its values winning.
    pub fn add_all(&mut self, other: &Extra) {
        for (k, v) in &other.map {
            self.map.insert(k.clone(), v.clone());
        }
    }
}

impl fmt::Debug for Extra {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.map.keys()).finish()
    }
}

/// A zero duration means "no limit", as `None` does.
pub(crate) fn positive(d: Option<Duration>) -> Option<Duration> {
    d.filter(|d| !d.is_zero())
}

macro_rules! setter {
    ($(#[$doc:meta])* $name:ident: exact $ty:ty) => {
        $(#[$doc])*
        pub fn $name(mut self, value: $ty) -> Self {
            self.$name = value;
            self
        }
    };
    ($(#[$doc:meta])* $name:ident: $ty:ty) => {
        $(#[$doc])*
        pub fn $name(mut self, value: impl Into<$ty>) -> Self {
            self.$name = value.into();
            self
        }
    };
}

macro_rules! opt_setter {
    ($(#[$doc:meta])* $name:ident: exact $ty:ty) => {
        $(#[$doc])*
        pub fn $name(mut self, value: $ty) -> Self {
            self.$name = Some(value);
            self
        }
    };
    ($(#[$doc:meta])* $name:ident: $ty:ty) => {
        $(#[$doc])*
        pub fn $name(mut self, value: impl Into<$ty>) -> Self {
            self.$name = Some(value.into());
            self
        }
    };
}

/// The client's configuration: what every request starts from.
///
/// Built from [`BaseOptions::new`] with chained setters, or changed in place through
/// [`Dio::options`](super::Dio::options):
///
/// ```
/// use std::time::Duration;
/// use frus_shell::dio::{BaseOptions, Dio};
///
/// let mut dio = Dio::with_options(
///     BaseOptions::new()
///         .base_url("https://api.example.com/v1/")
///         .connect_timeout(Duration::from_secs(5))
///         .receive_timeout(Duration::from_secs(10)),
/// );
/// dio.options.headers.set("Authorization", "Bearer secret");
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct BaseOptions {
    /// The method of a request that names none: `GET`.
    pub method: String,
    /// What a relative path is appended to. It is **concatenated** with the path, so it
    /// usually ends with `/` (`https://api.example.com/v1/`). Empty by default.
    pub base_url: String,
    /// Query parameters every request carries; a request's own win over these.
    pub query_parameters: Parameters,
    /// How long opening the connection may take (name lookup, TCP, TLS). `None` (the
    /// default) or zero: no limit.
    pub connect_timeout: Option<Duration>,
    /// How long sending the body may take. `None` (the default) or zero: no limit.
    pub send_timeout: Option<Duration>,
    /// How long the answer may take to start, and how long the body may pause between
    /// two pieces. `None` (the default) or zero: no limit.
    pub receive_timeout: Option<Duration>,
    /// Headers every request carries; a request's own replace these, name by name.
    pub headers: Headers,
    /// What the body of a response becomes. [`ResponseType::Json`] by default.
    pub response_type: ResponseType,
    /// The `Content-Type` of the request's body, when neither the request nor the headers
    /// name one. `None` by default: the type is then implied by the data (see
    /// [`RequestData`]).
    pub content_type: Option<String>,
    /// Which status codes are a success. `200..300` by default.
    pub validate_status: ValidateStatus,
    /// Whether the body of a response whose status is refused is read anyway, into the
    /// exception's response. `true` by default.
    pub receive_data_when_status_error: bool,
    /// Whether redirects are followed. `true` by default. See
    /// [`Response::redirects`](super::Response::redirects) for which ones.
    pub follow_redirects: bool,
    /// How many redirects may be followed before the request fails. 5 by default.
    pub max_redirects: u32,
    /// Whether the connection may be kept open for the next request. `true` by default;
    /// `false` sends `Connection: close`.
    pub persistent_connection: bool,
    /// Values carried along with every request (see [`Extra`]).
    pub extra: Extra,
    /// How a parameter with several values is written. [`ListFormat::Multi`] by default.
    pub list_format: ListFormat,
}

impl Default for BaseOptions {
    fn default() -> Self {
        Self {
            method: "GET".to_string(),
            base_url: String::new(),
            query_parameters: Parameters::new(),
            connect_timeout: None,
            send_timeout: None,
            receive_timeout: None,
            headers: Headers::new(),
            response_type: ResponseType::Json,
            content_type: None,
            validate_status: ValidateStatus::default(),
            receive_data_when_status_error: true,
            follow_redirects: true,
            max_redirects: 5,
            persistent_connection: true,
            extra: Extra::new(),
            list_format: ListFormat::Multi,
        }
    }
}

impl BaseOptions {
    /// The defaults, as each field documents them.
    pub fn new() -> Self {
        Self::default()
    }

    setter!(
        /// Sets [`method`](BaseOptions::method).
        method: String
    );
    setter!(
        /// Sets [`base_url`](BaseOptions::base_url).
        base_url: String
    );
    setter!(
        /// Sets [`query_parameters`](BaseOptions::query_parameters).
        query_parameters: Parameters
    );
    opt_setter!(
        /// Sets [`connect_timeout`](BaseOptions::connect_timeout).
        connect_timeout: Duration
    );
    opt_setter!(
        /// Sets [`send_timeout`](BaseOptions::send_timeout).
        send_timeout: Duration
    );
    opt_setter!(
        /// Sets [`receive_timeout`](BaseOptions::receive_timeout).
        receive_timeout: Duration
    );
    setter!(
        /// Sets [`headers`](BaseOptions::headers).
        headers: Headers
    );
    setter!(
        /// Sets [`response_type`](BaseOptions::response_type).
        response_type: ResponseType
    );
    opt_setter!(
        /// Sets [`content_type`](BaseOptions::content_type).
        content_type: String
    );
    setter!(
        /// Sets [`validate_status`](BaseOptions::validate_status).
        validate_status: ValidateStatus
    );
    setter!(
        /// Sets [`receive_data_when_status_error`](BaseOptions::receive_data_when_status_error).
        receive_data_when_status_error: bool
    );
    setter!(
        /// Sets [`follow_redirects`](BaseOptions::follow_redirects).
        follow_redirects: bool
    );
    setter!(
        /// Sets [`max_redirects`](BaseOptions::max_redirects).
        max_redirects: exact u32
    );
    setter!(
        /// Sets [`persistent_connection`](BaseOptions::persistent_connection).
        persistent_connection: bool
    );
    setter!(
        /// Sets [`extra`](BaseOptions::extra).
        extra: Extra
    );
    setter!(
        /// Sets [`list_format`](BaseOptions::list_format).
        list_format: ListFormat
    );

    /// Adds the header `name: value` (see [`Headers::set`]).
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.set(name, value);
        self
    }
}

/// One request's options: each one that is set replaces the client's
/// [`BaseOptions`] for this request; the headers, the query parameters and the extra
/// values are merged instead, this request's winning.
///
/// ```
/// use frus_shell::dio::{Options, ResponseType};
///
/// let options = Options::new()
///     .header("X-Trace", "1")
///     .response_type(ResponseType::Plain);
/// ```
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Options {
    /// The method. The shortcuts ([`Dio::get`](super::Dio::get), …) set their own.
    pub method: Option<String>,
    /// See [`BaseOptions::connect_timeout`].
    pub connect_timeout: Option<Duration>,
    /// See [`BaseOptions::send_timeout`].
    pub send_timeout: Option<Duration>,
    /// See [`BaseOptions::receive_timeout`].
    pub receive_timeout: Option<Duration>,
    /// Merged into the client's headers, replacing those of the same name.
    pub headers: Option<Headers>,
    /// See [`BaseOptions::response_type`].
    pub response_type: Option<ResponseType>,
    /// See [`BaseOptions::content_type`]; it wins over a `Content-Type` header.
    pub content_type: Option<String>,
    /// See [`BaseOptions::validate_status`].
    pub validate_status: Option<ValidateStatus>,
    /// See [`BaseOptions::receive_data_when_status_error`].
    pub receive_data_when_status_error: Option<bool>,
    /// See [`BaseOptions::follow_redirects`].
    pub follow_redirects: Option<bool>,
    /// See [`BaseOptions::max_redirects`].
    pub max_redirects: Option<u32>,
    /// See [`BaseOptions::persistent_connection`].
    pub persistent_connection: Option<bool>,
    /// Merged into the client's extra values.
    pub extra: Option<Extra>,
    /// See [`BaseOptions::list_format`].
    pub list_format: Option<ListFormat>,
    /// The token that cancels this request (see [`CancelToken`]).
    /// [`DioRequest::cancel_token`](super::DioRequest::cancel_token) wins over this one.
    pub cancel_token: Option<CancelToken>,
    /// Told as the request's body is sent (see [`ProgressCallback`]).
    pub on_send_progress: Option<ProgressCallback>,
    /// Told as the response's body is received (see [`ProgressCallback`]).
    pub on_receive_progress: Option<ProgressCallback>,
}

impl Options {
    /// Nothing set: the client's options throughout.
    pub fn new() -> Self {
        Self::default()
    }

    opt_setter!(
        /// Sets [`method`](Options::method).
        method: String
    );
    opt_setter!(
        /// Sets [`connect_timeout`](Options::connect_timeout).
        connect_timeout: Duration
    );
    opt_setter!(
        /// Sets [`send_timeout`](Options::send_timeout).
        send_timeout: Duration
    );
    opt_setter!(
        /// Sets [`receive_timeout`](Options::receive_timeout).
        receive_timeout: Duration
    );
    opt_setter!(
        /// Sets [`headers`](Options::headers).
        headers: Headers
    );
    opt_setter!(
        /// Sets [`response_type`](Options::response_type).
        response_type: ResponseType
    );
    opt_setter!(
        /// Sets [`content_type`](Options::content_type).
        content_type: String
    );
    opt_setter!(
        /// Sets [`validate_status`](Options::validate_status).
        validate_status: ValidateStatus
    );
    opt_setter!(
        /// Sets [`receive_data_when_status_error`](Options::receive_data_when_status_error).
        receive_data_when_status_error: bool
    );
    opt_setter!(
        /// Sets [`follow_redirects`](Options::follow_redirects).
        follow_redirects: bool
    );
    opt_setter!(
        /// Sets [`max_redirects`](Options::max_redirects).
        max_redirects: exact u32
    );
    opt_setter!(
        /// Sets [`persistent_connection`](Options::persistent_connection).
        persistent_connection: bool
    );
    opt_setter!(
        /// Sets [`extra`](Options::extra).
        extra: Extra
    );
    opt_setter!(
        /// Sets [`list_format`](Options::list_format).
        list_format: ListFormat
    );

    /// Sets [`cancel_token`](Options::cancel_token): a clone of `token`, the same token.
    pub fn cancel_token(mut self, token: &CancelToken) -> Self {
        self.cancel_token = Some(token.clone());
        self
    }

    opt_setter!(
        /// Sets [`on_send_progress`](Options::on_send_progress).
        on_send_progress: ProgressCallback
    );
    opt_setter!(
        /// Sets [`on_receive_progress`](Options::on_receive_progress).
        on_receive_progress: ProgressCallback
    );

    /// Adds the header `name: value` to this request's headers.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers
            .get_or_insert_with(Headers::new)
            .set(name, value);
        self
    }

    /// Merges these options over `base`: what a request is sent with.
    pub fn compose(
        &self,
        base: &BaseOptions,
        path: impl Into<String>,
        data: Option<RequestData>,
        query_parameters: Option<&Parameters>,
    ) -> RequestOptions {
        let mut query = base.query_parameters.clone();
        if let Some(q) = query_parameters {
            query.add_all(q);
        }
        let mut headers = base.headers.clone();
        if let Some(h) = &self.headers {
            headers.overlay(h);
        }
        if let Some(ct) = &self.content_type {
            headers.set(Headers::CONTENT_TYPE_HEADER, ct.trim());
        }
        if !headers.contains(Headers::CONTENT_TYPE_HEADER) {
            if let Some(ct) = &base.content_type {
                headers.set(Headers::CONTENT_TYPE_HEADER, ct.trim());
            }
        }
        let mut extra = base.extra.clone();
        if let Some(e) = &self.extra {
            extra.add_all(e);
        }
        RequestOptions {
            method: self
                .method
                .as_deref()
                .unwrap_or(&base.method)
                .to_ascii_uppercase(),
            base_url: base.base_url.clone(),
            path: path.into(),
            query_parameters: query,
            data,
            headers,
            connect_timeout: self.connect_timeout.or(base.connect_timeout),
            send_timeout: self.send_timeout.or(base.send_timeout),
            receive_timeout: self.receive_timeout.or(base.receive_timeout),
            response_type: self.response_type.unwrap_or(base.response_type),
            validate_status: self
                .validate_status
                .clone()
                .unwrap_or_else(|| base.validate_status.clone()),
            receive_data_when_status_error: self
                .receive_data_when_status_error
                .unwrap_or(base.receive_data_when_status_error),
            follow_redirects: self.follow_redirects.unwrap_or(base.follow_redirects),
            max_redirects: self.max_redirects.unwrap_or(base.max_redirects),
            persistent_connection: self
                .persistent_connection
                .unwrap_or(base.persistent_connection),
            extra,
            list_format: self.list_format.unwrap_or(base.list_format),
            cancel_token: self.cancel_token.clone(),
            on_send_progress: self.on_send_progress.clone(),
            on_receive_progress: self.on_receive_progress.clone(),
        }
    }
}

/// Everything a request is sent with: the client's [`BaseOptions`] and the request's
/// [`Options`] merged, the path, the query parameters and the data.
///
/// What an [`HttpClientAdapter`](super::HttpClientAdapter) receives, what
/// [`Dio::fetch`](super::Dio::fetch) takes, and what a [`Response`](super::Response) and a
/// [`DioException`](super::DioException) carry back.
///
/// ```
/// use frus_shell::dio::RequestOptions;
///
/// let options = RequestOptions::new("users")
///     .base_url("https://api.example.com/v1/")
///     .query("page", 2);
/// assert_eq!(options.uri(), "https://api.example.com/v1/users?page=2");
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RequestOptions {
    /// The method, upper-case: `GET`, `POST`, …
    pub method: String,
    /// See [`BaseOptions::base_url`].
    pub base_url: String,
    /// The path, appended to the base address; an absolute address (`https://…`) is used
    /// as it is.
    pub path: String,
    /// The query parameters, the client's and the request's merged.
    pub query_parameters: Parameters,
    /// The body's data.
    pub data: Option<RequestData>,
    /// The headers, the client's and the request's merged; the `Content-Type` among them.
    pub headers: Headers,
    /// See [`BaseOptions::connect_timeout`].
    pub connect_timeout: Option<Duration>,
    /// See [`BaseOptions::send_timeout`].
    pub send_timeout: Option<Duration>,
    /// See [`BaseOptions::receive_timeout`].
    pub receive_timeout: Option<Duration>,
    /// See [`BaseOptions::response_type`].
    pub response_type: ResponseType,
    /// See [`BaseOptions::validate_status`].
    pub validate_status: ValidateStatus,
    /// See [`BaseOptions::receive_data_when_status_error`].
    pub receive_data_when_status_error: bool,
    /// See [`BaseOptions::follow_redirects`].
    pub follow_redirects: bool,
    /// See [`BaseOptions::max_redirects`].
    pub max_redirects: u32,
    /// See [`BaseOptions::persistent_connection`].
    pub persistent_connection: bool,
    /// The extra values, the client's and the request's merged.
    pub extra: Extra,
    /// See [`BaseOptions::list_format`].
    pub list_format: ListFormat,
    /// The token that cancels the request. An engine
    /// ([`HttpClientAdapter`](super::HttpClientAdapter)) should break the request off when
    /// it is cancelled; the client stops waiting for the engine either way.
    pub cancel_token: Option<CancelToken>,
    /// Told as the request's body is sent (see [`ProgressCallback`]). The engine calls it.
    pub on_send_progress: Option<ProgressCallback>,
    /// Told as the response's body is received (see [`ProgressCallback`]). The engine calls
    /// it.
    pub on_receive_progress: Option<ProgressCallback>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Options::new().compose(&BaseOptions::new(), "", None, None)
    }
}

impl RequestOptions {
    /// A `GET` of `path` with the default options.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Self::default()
        }
    }

    /// The full address: the base address and the path joined, the query parameters
    /// added, the `.` and `..` segments removed.
    pub fn uri(&self) -> String {
        compose_url(
            &self.base_url,
            &self.path,
            &self.query_parameters.to_query_string(self.list_format),
        )
    }

    /// The `Content-Type` header.
    pub fn content_type(&self) -> Option<&str> {
        self.headers.value(Headers::CONTENT_TYPE_HEADER)
    }

    /// Sets the `Content-Type` header, or removes it with `None`.
    pub fn set_content_type(&mut self, content_type: Option<&str>) {
        match content_type {
            Some(ct) => self.headers.set(Headers::CONTENT_TYPE_HEADER, ct.trim()),
            None => self.headers.remove_all(Headers::CONTENT_TYPE_HEADER),
        }
    }

    setter!(
        /// Sets [`method`](RequestOptions::method).
        method: String
    );
    setter!(
        /// Sets [`base_url`](RequestOptions::base_url).
        base_url: String
    );
    setter!(
        /// Sets [`path`](RequestOptions::path).
        path: String
    );
    setter!(
        /// Sets [`query_parameters`](RequestOptions::query_parameters).
        query_parameters: Parameters
    );
    opt_setter!(
        /// Sets [`data`](RequestOptions::data).
        data: RequestData
    );
    setter!(
        /// Sets [`headers`](RequestOptions::headers).
        headers: Headers
    );
    opt_setter!(
        /// Sets [`connect_timeout`](RequestOptions::connect_timeout).
        connect_timeout: Duration
    );
    opt_setter!(
        /// Sets [`send_timeout`](RequestOptions::send_timeout).
        send_timeout: Duration
    );
    opt_setter!(
        /// Sets [`receive_timeout`](RequestOptions::receive_timeout).
        receive_timeout: Duration
    );
    setter!(
        /// Sets [`response_type`](RequestOptions::response_type).
        response_type: ResponseType
    );
    setter!(
        /// Sets [`validate_status`](RequestOptions::validate_status).
        validate_status: ValidateStatus
    );
    setter!(
        /// Sets [`receive_data_when_status_error`](RequestOptions::receive_data_when_status_error).
        receive_data_when_status_error: bool
    );
    setter!(
        /// Sets [`follow_redirects`](RequestOptions::follow_redirects).
        follow_redirects: bool
    );
    setter!(
        /// Sets [`max_redirects`](RequestOptions::max_redirects).
        max_redirects: exact u32
    );
    setter!(
        /// Sets [`persistent_connection`](RequestOptions::persistent_connection).
        persistent_connection: bool
    );
    setter!(
        /// Sets [`extra`](RequestOptions::extra).
        extra: Extra
    );
    setter!(
        /// Sets [`list_format`](RequestOptions::list_format).
        list_format: ListFormat
    );

    /// Sets [`cancel_token`](RequestOptions::cancel_token): a clone of `token`, the same
    /// token.
    pub fn cancel_token(mut self, token: &CancelToken) -> Self {
        self.cancel_token = Some(token.clone());
        self
    }

    opt_setter!(
        /// Sets [`on_send_progress`](RequestOptions::on_send_progress).
        on_send_progress: ProgressCallback
    );
    opt_setter!(
        /// Sets [`on_receive_progress`](RequestOptions::on_receive_progress).
        on_receive_progress: ProgressCallback
    );

    /// Adds the header `name: value`.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.set(name, value);
        self
    }

    /// Adds the query parameter `name=value`.
    pub fn query(
        mut self,
        name: impl Into<String>,
        value: impl Into<super::params::ParamValue>,
    ) -> Self {
        self.query_parameters.insert(name, value);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_merges_like_the_client() {
        let base = BaseOptions::new()
            .base_url("https://a.com/")
            .header("Accept", "text/plain")
            .header("X-Base", "1")
            .query_parameters(Parameters::from([("k", "base"), ("b", "1")]))
            .connect_timeout(Duration::from_secs(3))
            .extra(Extra::new().with("a", 1u8));
        let options = Options::new()
            .method("post")
            .header("accept", "application/json")
            .receive_timeout(Duration::from_secs(9))
            .extra(Extra::new().with("b", 2u8));
        let ro = options.compose(&base, "x", None, Some(&Parameters::from([("k", "req")])));
        assert_eq!(ro.method, "POST");
        assert_eq!(ro.uri(), "https://a.com/x?k=req&b=1");
        assert_eq!(ro.headers.value("ACCEPT"), Some("application/json"));
        assert_eq!(ro.headers.value("x-base"), Some("1"));
        assert_eq!(ro.connect_timeout, Some(Duration::from_secs(3)));
        assert_eq!(ro.receive_timeout, Some(Duration::from_secs(9)));
        assert_eq!(ro.extra.len(), 2);
        assert!(ro.validate_status.call(204) && !ro.validate_status.call(404));
    }

    #[test]
    fn content_type_precedence() {
        let base = BaseOptions::new().content_type("text/base");
        let ro = Options::new().compose(&base, "", None, None);
        assert_eq!(ro.content_type(), Some("text/base"));

        let ro = Options::new()
            .header("Content-Type", "text/header")
            .compose(&base, "", None, None);
        assert_eq!(ro.content_type(), Some("text/header"));

        let mut ro = Options::new()
            .header("Content-Type", "text/header")
            .content_type("text/option")
            .compose(&base, "", None, None);
        assert_eq!(ro.content_type(), Some("text/option"));
        ro.set_content_type(None);
        assert_eq!(ro.content_type(), None);
    }

    #[test]
    fn zero_is_no_limit() {
        assert_eq!(positive(Some(Duration::ZERO)), None);
        assert_eq!(
            positive(Some(Duration::from_millis(1))),
            Some(Duration::from_millis(1))
        );
    }
}
