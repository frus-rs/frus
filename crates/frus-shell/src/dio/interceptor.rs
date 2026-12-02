// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Interceptors: what a request, its response and its errors go through on their way.

use std::any::TypeId;
use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use super::adapter::{DioFuture, MaybeSend, MaybeSendSync};
use super::cancel::{or_cancel, CancelToken, Raced};
use super::data;
use super::exception::{DioException, DioExceptionType};
use super::options::RequestOptions;
use super::response::Response;

/// What an interceptor's hook returns: a future that ends when the hook has done its work.
///
/// An error it ends with (any error: `?` works on every one) stands for an exception thrown
/// by the hook: a [`DioException`] is kept as it is, any other error becomes an
/// [`Unknown`](DioExceptionType::Unknown) one whose [`error`](DioException::error) it is.
/// See [`Interceptor`] for where it goes.
pub type InterceptorFuture = DioFuture<Result<(), Box<dyn Error + Send + Sync>>>;

/// A hook's future that has nothing left to do. A zero-sized future: boxing it does not
/// allocate.
struct Done;

impl Future for Done {
    type Output = Result<(), Box<dyn Error + Send + Sync>>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Ready(Ok(()))
    }
}

pub(crate) fn done() -> InterceptorFuture {
    Box::pin(Done)
}

/// A step a request goes through: before it is sent ([`on_request`](Interceptor::on_request)),
/// once its response is in ([`on_response`](Interceptor::on_response)), and when it failed
/// ([`on_error`](Interceptor::on_error)). Add one to [`Dio::interceptors`](super::Dio::interceptors).
///
/// Each hook receives the value and a **handler**, and decides what happens next by
/// calling the handler once:
///
/// | hook | `next` | `resolve` | `reject` |
/// |---|---|---|---|
/// | `on_request` | the next interceptor's `on_request`, then the request is sent | ends the request with this response | fails the request with this exception |
/// | `on_response` | the next interceptor's `on_response` | ends the request with this response | fails the request with this exception |
/// | `on_error` | the next interceptor's `on_error` | ends the request with this response, a success | fails the request with this exception |
///
/// The interceptors run in the order of the list: `on_request` from the first to the
/// last, then the request is sent, then `on_response` from the first to the last, or
/// `on_error` from the first to the last when something failed. And:
///
/// - `resolve` from `on_request` skips every interceptor after it and the sending; with
///   `call_following_response_interceptors`, the `on_response` hooks still run (from the
///   first one), otherwise none does.
/// - `reject` from `on_request` or `on_response` skips the rest; with
///   `call_following_error_interceptors`, the `on_error` hooks run (from the first one),
///   otherwise none does — except for a [`Cancel`](DioExceptionType::Cancel) exception,
///   which always goes through the `on_error` hooks.
/// - `reject` from `on_error` skips the `on_error` hooks after it unless
///   `call_following_error_interceptors`.
/// - A failure of the request itself (the engine, a refused status) goes through every
///   `on_error` hook; a success through every `on_response` hook.
/// - A hook that **ends with an error** without having called its handler is taken as
///   `reject(error, true)` from `on_request` and `on_response`, and as `next(error)` from
///   `on_error`; so is a hook that **panics** (natively), and one that drops its handler
///   without calling it. An error after the handler was called is only logged.
/// - Calling the handler ends the hook: what its future still awaits afterwards is
///   dropped. A hook may also keep its handler and call it later, from anywhere.
/// - Interceptors run once per request: a redirect followed by the engine does not run
///   them again.
///
/// A request's [`CancelToken`] stops it while a hook is running as well; the `on_error`
/// hooks then see the [`Cancel`](DioExceptionType::Cancel) exception.
///
/// Each hook has a default that calls `next`, so an interceptor implements only the ones
/// it needs. A hook may wait (refresh a token, read storage) before calling its handler:
///
/// ```
/// use frus_shell::dio::{
///     Dio, Interceptor, InterceptorFuture, RequestInterceptorHandler, RequestOptions,
/// };
///
/// /// Signs every request with the user's token.
/// struct Auth;
///
/// impl Interceptor for Auth {
///     fn on_request(
///         &self,
///         mut options: RequestOptions,
///         handler: RequestInterceptorHandler,
///     ) -> InterceptorFuture {
///         Box::pin(async move {
///             let token = load_token().await?;
///             options.headers.set("Authorization", format!("Bearer {token}"));
///             handler.next(options);
///             Ok(())
///         })
///     }
/// }
///
/// async fn load_token() -> std::io::Result<String> {
///     Ok("secret".into())
/// }
///
/// let mut dio = Dio::new();
/// dio.interceptors.push(Auth);
/// ```
///
/// Closures are enough for most: see [`InterceptorsWrapper`]. To run the calls of a hook
/// one at a time, see [`QueuedInterceptor`].
pub trait Interceptor: MaybeSendSync + 'static {
    /// Called before the request is sent, with the options it will be sent with.
    fn on_request(
        &self,
        options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        handler.next(options);
        done()
    }

    /// Called with the response, before the request ends with it.
    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        handler.next(response);
        done()
    }

    /// Called when the request failed, before it ends with the exception.
    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        handler.next(error);
        done()
    }
}

/// One interceptor in several clients, or kept to be looked at: an `Arc` of an interceptor
/// is an interceptor.
impl<I: Interceptor + ?Sized> Interceptor for Arc<I> {
    fn on_request(
        &self,
        options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        (**self).on_request(options, handler)
    }

    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        (**self).on_response(response, handler)
    }

    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        (**self).on_error(error, handler)
    }
}

// --- The handlers --------------------------------------------------------------------------

/// How a step ended, as the next one sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Next,
    Resolve,
    ResolveCallFollowing,
    Reject,
    RejectCallFollowing,
}

/// What travels between the steps.
#[derive(Debug)]
pub(crate) enum Carried {
    Options(RequestOptions),
    Response(Response),
}

/// The state of a request between two steps: a value (options or a response) or an
/// exception, and how the last step ended.
#[derive(Debug)]
// One lives at a time, moved from step to step: boxing it would only add an allocation.
#[allow(clippy::large_enum_variant)]
pub(crate) enum State {
    Ok(Carried, Flow),
    Err(DioException, Flow),
}

/// What a handler and the step waiting for it share.
#[derive(Default)]
struct Slot {
    state: Option<State>,
    /// The handler was dropped without being called.
    abandoned: bool,
    /// The step waiting for the handler.
    waker: Option<Waker>,
    /// Runs once the handler was called or dropped, or the step gave up waiting: what a
    /// [`QueuedInterceptor`] releases its queue with.
    release: Option<Box<dyn FnOnce() + Send>>,
}

type Shared = Arc<Mutex<Slot>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Slot> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// The part every handler has: the slot it answers in.
struct Core {
    shared: Shared,
}

impl Core {
    fn new() -> (Self, Shared) {
        let shared = Shared::default();
        (
            Self {
                shared: shared.clone(),
            },
            shared,
        )
    }

    fn complete(self, state: State) {
        lock(&self.shared).state = Some(state);
        // `drop` releases and wakes.
    }

    /// Runs `release` once this handler is called or dropped, or its step gave up.
    fn release_with(&self, release: impl FnOnce() + Send + 'static) {
        let mut slot = lock(&self.shared);
        if slot.state.is_some() || slot.abandoned {
            drop(slot);
            release();
        } else {
            slot.release = Some(Box::new(release));
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let (release, waker) = {
            let mut slot = lock(&self.shared);
            if slot.state.is_none() {
                slot.abandoned = true;
            }
            (slot.release.take(), slot.waker.take())
        };
        if let Some(release) = release {
            release();
        }
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// How an [`Interceptor::on_request`] hook says what happens next. Call one of its
/// methods once; each takes the handler.
pub struct RequestInterceptorHandler {
    core: Core,
}

impl fmt::Debug for RequestInterceptorHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RequestInterceptorHandler")
    }
}

impl RequestInterceptorHandler {
    /// Hands `options` on: to the next interceptor, then to the sending.
    pub fn next(self, options: RequestOptions) {
        self.core
            .complete(State::Ok(Carried::Options(options), Flow::Next));
    }

    /// Ends the request with `response`, without sending it. With
    /// `call_following_response_interceptors`, the response goes through the
    /// [`on_response`](Interceptor::on_response) hooks first.
    pub fn resolve(self, response: Response, call_following_response_interceptors: bool) {
        let flow = if call_following_response_interceptors {
            Flow::ResolveCallFollowing
        } else {
            Flow::Resolve
        };
        self.core
            .complete(State::Ok(Carried::Response(response), flow));
    }

    /// Fails the request with `error`, without sending it. With
    /// `call_following_error_interceptors`, the exception goes through the
    /// [`on_error`](Interceptor::on_error) hooks first.
    pub fn reject(self, error: DioException, call_following_error_interceptors: bool) {
        self.core.complete(State::Err(
            error,
            reject_flow(call_following_error_interceptors),
        ));
    }
}

/// How an [`Interceptor::on_response`] hook says what happens next. Call one of its
/// methods once; each takes the handler.
pub struct ResponseInterceptorHandler {
    core: Core,
}

impl fmt::Debug for ResponseInterceptorHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ResponseInterceptorHandler")
    }
}

impl ResponseInterceptorHandler {
    /// Hands `response` on to the next interceptor.
    pub fn next(self, response: Response) {
        self.core
            .complete(State::Ok(Carried::Response(response), Flow::Next));
    }

    /// Ends the request with `response`: the interceptors after this one do not see it.
    pub fn resolve(self, response: Response) {
        self.core
            .complete(State::Ok(Carried::Response(response), Flow::Resolve));
    }

    /// Fails the request with `error`. With `call_following_error_interceptors`, the
    /// exception goes through the [`on_error`](Interceptor::on_error) hooks first.
    pub fn reject(self, error: DioException, call_following_error_interceptors: bool) {
        self.core.complete(State::Err(
            error,
            reject_flow(call_following_error_interceptors),
        ));
    }
}

/// How an [`Interceptor::on_error`] hook says what happens next. Call one of its methods
/// once; each takes the handler.
pub struct ErrorInterceptorHandler {
    core: Core,
}

impl fmt::Debug for ErrorInterceptorHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ErrorInterceptorHandler")
    }
}

impl ErrorInterceptorHandler {
    /// Hands `error` on to the next interceptor.
    pub fn next(self, error: DioException) {
        self.core.complete(State::Err(error, Flow::Next));
    }

    /// Ends the request with `response`, a success after all (a retry's answer, a cached
    /// one): the interceptors after this one do not see it.
    pub fn resolve(self, response: Response) {
        self.core
            .complete(State::Ok(Carried::Response(response), Flow::Resolve));
    }

    /// Fails the request with `error`. With `call_following_error_interceptors`, the
    /// interceptors after this one see it first.
    pub fn reject(self, error: DioException, call_following_error_interceptors: bool) {
        self.core.complete(State::Err(
            error,
            reject_flow(call_following_error_interceptors),
        ));
    }
}

// --- Handlers outside a request: testing an interceptor --------------------------------------

/// What an [`on_request`](Interceptor::on_request) hook did with its handler: see
/// [`RequestInterceptorHandler::new`].
#[derive(Debug)]
#[non_exhaustive]
pub enum RequestOutcome {
    /// [`next`](RequestInterceptorHandler::next), with these options.
    Next(RequestOptions),
    /// [`resolve`](RequestInterceptorHandler::resolve), with this response and whether the
    /// response hooks are to be called.
    Resolve(Response, bool),
    /// [`reject`](RequestInterceptorHandler::reject), with this exception and whether the
    /// error hooks are to be called.
    Reject(DioException, bool),
}

/// What an [`on_response`](Interceptor::on_response) hook did with its handler: see
/// [`ResponseInterceptorHandler::new`].
#[derive(Debug)]
#[non_exhaustive]
pub enum ResponseOutcome {
    /// [`next`](ResponseInterceptorHandler::next), with this response.
    Next(Response),
    /// [`resolve`](ResponseInterceptorHandler::resolve), with this response.
    Resolve(Response),
    /// [`reject`](ResponseInterceptorHandler::reject), with this exception and whether the
    /// error hooks are to be called.
    Reject(DioException, bool),
}

/// What an [`on_error`](Interceptor::on_error) hook did with its handler: see
/// [`ErrorInterceptorHandler::new`].
#[derive(Debug)]
#[non_exhaustive]
pub enum ErrorOutcome {
    /// [`next`](ErrorInterceptorHandler::next), with this exception.
    Next(DioException),
    /// [`resolve`](ErrorInterceptorHandler::resolve), with this response.
    Resolve(Box<Response>),
    /// [`reject`](ErrorInterceptorHandler::reject), with this exception and whether the
    /// following error hooks are to be called.
    Reject(DioException, bool),
}

impl RequestOutcome {
    fn from_state(state: State) -> Self {
        match state {
            State::Ok(Carried::Options(o), _) => RequestOutcome::Next(o),
            State::Ok(Carried::Response(r), flow) => {
                RequestOutcome::Resolve(r, flow == Flow::ResolveCallFollowing)
            }
            State::Err(e, flow) => RequestOutcome::Reject(e, flow == Flow::RejectCallFollowing),
        }
    }
}

impl ResponseOutcome {
    fn from_state(state: State) -> Self {
        match state {
            State::Ok(Carried::Response(r), Flow::Resolve) => ResponseOutcome::Resolve(r),
            State::Ok(Carried::Response(r), _) => ResponseOutcome::Next(r),
            State::Ok(Carried::Options(o), _) => {
                // A response handler never hands options on.
                ResponseOutcome::Reject(DioException::new(o), false)
            }
            State::Err(e, flow) => ResponseOutcome::Reject(e, flow == Flow::RejectCallFollowing),
        }
    }
}

impl ErrorOutcome {
    fn from_state(state: State) -> Self {
        match state {
            State::Ok(Carried::Response(r), _) => ErrorOutcome::Resolve(Box::new(r)),
            State::Ok(Carried::Options(o), _) => {
                // An error handler never hands options on.
                ErrorOutcome::Next(DioException::new(o))
            }
            State::Err(e, Flow::Next) => ErrorOutcome::Next(e),
            State::Err(e, flow) => ErrorOutcome::Reject(e, flow == Flow::RejectCallFollowing),
        }
    }
}

/// What a handler made with `new` was told: a future that completes once the handler is
/// called (with `Some` outcome) or dropped without being called (`None`).
#[must_use = "a future does nothing until it is awaited"]
pub struct HandlerOutcome<T> {
    shared: Shared,
    convert: fn(State) -> T,
}

impl<T> fmt::Debug for HandlerOutcome<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HandlerOutcome")
    }
}

impl<T> HandlerOutcome<T> {
    /// The outcome if the handler was already called or dropped: `Some(Some(outcome))`,
    /// `Some(None)` for a dropped handler, `None` while it is neither.
    pub fn now(&mut self) -> Option<Option<T>> {
        let mut slot = lock(&self.shared);
        if let Some(state) = slot.state.take() {
            return Some(Some((self.convert)(state)));
        }
        slot.abandoned.then_some(None)
    }
}

impl<T> Future for HandlerOutcome<T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let this = self.get_mut();
        let mut slot = lock(&this.shared);
        if let Some(state) = slot.state.take() {
            return Poll::Ready(Some((this.convert)(state)));
        }
        if slot.abandoned {
            return Poll::Ready(None);
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl RequestInterceptorHandler {
    /// A handler outside any request, and what it will be told: to test an interceptor's
    /// [`on_request`](Interceptor::on_request) on its own.
    ///
    /// ```
    /// use frus_shell::dio::{
    ///     Interceptor, InterceptorsWrapper, RequestInterceptorHandler, RequestOptions,
    ///     RequestOutcome,
    /// };
    ///
    /// let signer = InterceptorsWrapper::new().on_request(|mut options, handler| {
    ///     options.headers.set("Authorization", "Bearer t");
    ///     handler.next(options);
    /// });
    /// let (handler, mut outcome) = RequestInterceptorHandler::new();
    /// # futures_lite::future::block_on(async {
    /// Interceptor::on_request(&signer, RequestOptions::new("x"), handler).await.unwrap();
    /// # });
    /// match outcome.now() {
    ///     Some(Some(RequestOutcome::Next(options))) => {
    ///         assert_eq!(options.headers.value("authorization"), Some("Bearer t"));
    ///     }
    ///     other => panic!("{other:?}"),
    /// }
    /// ```
    pub fn new() -> (Self, HandlerOutcome<RequestOutcome>) {
        let (core, shared) = Core::new();
        (
            Self { core },
            HandlerOutcome {
                shared,
                convert: RequestOutcome::from_state,
            },
        )
    }
}

impl ResponseInterceptorHandler {
    /// A handler outside any request, and what it will be told: to test an interceptor's
    /// [`on_response`](Interceptor::on_response) on its own (see
    /// [`RequestInterceptorHandler::new`]).
    pub fn new() -> (Self, HandlerOutcome<ResponseOutcome>) {
        let (core, shared) = Core::new();
        (
            Self { core },
            HandlerOutcome {
                shared,
                convert: ResponseOutcome::from_state,
            },
        )
    }
}

impl ErrorInterceptorHandler {
    /// A handler outside any request, and what it will be told: to test an interceptor's
    /// [`on_error`](Interceptor::on_error) on its own (see
    /// [`RequestInterceptorHandler::new`]).
    pub fn new() -> (Self, HandlerOutcome<ErrorOutcome>) {
        let (core, shared) = Core::new();
        (
            Self { core },
            HandlerOutcome {
                shared,
                convert: ErrorOutcome::from_state,
            },
        )
    }
}

fn reject_flow(call_following: bool) -> Flow {
    if call_following {
        Flow::RejectCallFollowing
    } else {
        Flow::Reject
    }
}

// --- Closures ------------------------------------------------------------------------------

macro_rules! hook_types {
    ($($name:ident: $value:ty, $handler:ty;)*) => {$(
        #[cfg(not(web))]
        type $name = Arc<dyn Fn($value, $handler) -> InterceptorFuture + Send + Sync>;
        #[cfg(web)]
        type $name = Arc<dyn Fn($value, $handler) -> InterceptorFuture>;
    )*};
}

hook_types! {
    OnRequest: RequestOptions, RequestInterceptorHandler;
    OnResponse: Response, ResponseInterceptorHandler;
    OnError: DioException, ErrorInterceptorHandler;
}

/// An [`Interceptor`] made of closures, one per hook; a hook without one calls `next`.
///
/// `on_request`, `on_response` and `on_error` take closures that call the handler at once;
/// the `_async` forms take closures returning a future, for hooks that wait.
///
/// ```
/// use frus_shell::dio::{Dio, InterceptorsWrapper};
///
/// let mut dio = Dio::new();
/// dio.interceptors.push(
///     InterceptorsWrapper::new()
///         .on_request(|mut options, handler| {
///             options.headers.set("X-Client", "frus");
///             handler.next(options);
///         })
///         .on_error_async(|error, handler| async move {
///             // Wait, report, retry…: then hand the error on.
///             handler.next(error);
///             Ok(())
///         }),
/// );
/// ```
#[derive(Clone, Default)]
pub struct InterceptorsWrapper {
    on_request: Option<OnRequest>,
    on_response: Option<OnResponse>,
    on_error: Option<OnError>,
}

impl fmt::Debug for InterceptorsWrapper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InterceptorsWrapper")
            .field("on_request", &self.on_request.is_some())
            .field("on_response", &self.on_response.is_some())
            .field("on_error", &self.on_error.is_some())
            .finish()
    }
}

impl InterceptorsWrapper {
    /// No closure yet: every hook calls `next`.
    pub fn new() -> Self {
        Self::default()
    }

    /// The [`on_request`](Interceptor::on_request) hook: `f` calls the handler.
    pub fn on_request(
        mut self,
        f: impl Fn(RequestOptions, RequestInterceptorHandler) + MaybeSendSync + 'static,
    ) -> Self {
        self.on_request = Some(Arc::new(
            move |o: RequestOptions, h: RequestInterceptorHandler| {
                f(o, h);
                done()
            },
        ));
        self
    }

    /// The [`on_request`](Interceptor::on_request) hook, as a future: `f` may wait before
    /// calling the handler, and its error is the hook's (see [`InterceptorFuture`]).
    pub fn on_request_async<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(RequestOptions, RequestInterceptorHandler) -> Fut + MaybeSendSync + 'static,
        Fut: Future<Output = Result<(), Box<dyn Error + Send + Sync>>> + MaybeSend + 'static,
    {
        self.on_request = Some(Arc::new(
            move |o: RequestOptions, h: RequestInterceptorHandler| -> InterceptorFuture {
                Box::pin(f(o, h))
            },
        ));
        self
    }

    /// The [`on_response`](Interceptor::on_response) hook: `f` calls the handler.
    pub fn on_response(
        mut self,
        f: impl Fn(Response, ResponseInterceptorHandler) + MaybeSendSync + 'static,
    ) -> Self {
        self.on_response = Some(Arc::new(
            move |r: Response, h: ResponseInterceptorHandler| {
                f(r, h);
                done()
            },
        ));
        self
    }

    /// The [`on_response`](Interceptor::on_response) hook, as a future.
    pub fn on_response_async<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(Response, ResponseInterceptorHandler) -> Fut + MaybeSendSync + 'static,
        Fut: Future<Output = Result<(), Box<dyn Error + Send + Sync>>> + MaybeSend + 'static,
    {
        self.on_response = Some(Arc::new(
            move |r: Response, h: ResponseInterceptorHandler| -> InterceptorFuture {
                Box::pin(f(r, h))
            },
        ));
        self
    }

    /// The [`on_error`](Interceptor::on_error) hook: `f` calls the handler.
    pub fn on_error(
        mut self,
        f: impl Fn(DioException, ErrorInterceptorHandler) + MaybeSendSync + 'static,
    ) -> Self {
        self.on_error = Some(Arc::new(
            move |e: DioException, h: ErrorInterceptorHandler| {
                f(e, h);
                done()
            },
        ));
        self
    }

    /// The [`on_error`](Interceptor::on_error) hook, as a future.
    pub fn on_error_async<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(DioException, ErrorInterceptorHandler) -> Fut + MaybeSendSync + 'static,
        Fut: Future<Output = Result<(), Box<dyn Error + Send + Sync>>> + MaybeSend + 'static,
    {
        self.on_error = Some(Arc::new(
            move |e: DioException, h: ErrorInterceptorHandler| -> InterceptorFuture {
                Box::pin(f(e, h))
            },
        ));
        self
    }
}

impl Interceptor for InterceptorsWrapper {
    fn on_request(
        &self,
        options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        match &self.on_request {
            Some(f) => f(options, handler),
            None => {
                handler.next(options);
                done()
            }
        }
    }

    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        match &self.on_response {
            Some(f) => f(response, handler),
            None => {
                handler.next(response);
                done()
            }
        }
    }

    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        match &self.on_error {
            Some(f) => f(error, handler),
            None => {
                handler.next(error);
                done()
            }
        }
    }
}

// --- Queued --------------------------------------------------------------------------------

/// A first-come, first-served lock whose waiters may give up (a cancelled request).
#[derive(Default)]
struct FifoLock {
    state: Mutex<FifoState>,
}

#[derive(Default)]
struct FifoState {
    /// Who holds the lock.
    holder: Option<u64>,
    /// Who waits, in order of arrival.
    queue: VecDeque<(u64, Option<Waker>)>,
    next_id: u64,
}

impl FifoLock {
    fn state(&self) -> MutexGuard<'_, FifoState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes a place in the queue now; the future completes when it is this place's turn.
    fn lock(self: &Arc<Self>) -> FifoWait {
        let mut state = self.state();
        state.next_id += 1;
        let id = state.next_id;
        state.queue.push_back((id, None));
        FifoWait {
            lock: self.clone(),
            id,
            granted: false,
        }
    }

    /// Hands the lock to the first in the queue, if it is free.
    fn wake_first(state: &mut FifoState) -> Option<Waker> {
        if state.holder.is_none() {
            state.queue.front_mut().and_then(|(_, w)| w.take())
        } else {
            None
        }
    }
}

/// A place in a [`FifoLock`]'s queue.
struct FifoWait {
    lock: Arc<FifoLock>,
    id: u64,
    granted: bool,
}

/// The lock, held until dropped.
struct FifoGuard {
    lock: Arc<FifoLock>,
}

impl Future for FifoWait {
    type Output = FifoGuard;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<FifoGuard> {
        let this = self.get_mut();
        let mut state = this.lock.state();
        let first = state.queue.front().map(|(id, _)| *id) == Some(this.id);
        if first && state.holder.is_none() {
            state.queue.pop_front();
            state.holder = Some(this.id);
            this.granted = true;
            return Poll::Ready(FifoGuard {
                lock: this.lock.clone(),
            });
        }
        if let Some((_, w)) = state.queue.iter_mut().find(|(id, _)| *id == this.id) {
            *w = Some(cx.waker().clone());
        }
        Poll::Pending
    }
}

impl Drop for FifoWait {
    fn drop(&mut self) {
        if self.granted {
            return;
        }
        let waker = {
            let mut state = self.lock.state();
            state.queue.retain(|(id, _)| *id != self.id);
            FifoLock::wake_first(&mut state)
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

impl Drop for FifoGuard {
    fn drop(&mut self) {
        let waker = {
            let mut state = self.lock.state();
            state.holder = None;
            FifoLock::wake_first(&mut state)
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

/// The three queues of a [`QueuedInterceptor`]: one per hook.
#[derive(Default)]
struct Queues {
    request: Arc<FifoLock>,
    response: Arc<FifoLock>,
    error: Arc<FifoLock>,
}

/// Runs the calls of each of an interceptor's hooks **one at a time**, in the order they
/// came: a call waits until the previous one has called its handler (or its request was
/// cancelled, or its handler dropped).
///
/// The three hooks have their own queues, which run side by side: a request may be in
/// `on_request` while another is in `on_error`. Several requests may still be under way
/// at once; only the hooks are serialised.
///
/// That is what refreshing an expired token needs: the first request refused with a `401`
/// refreshes it in `on_error`, and the others, queued behind it, find it fresh and only
/// retry.
///
/// ```
/// use std::sync::{Arc, Mutex};
/// use frus_shell::dio::{Dio, InterceptorsWrapper, QueuedInterceptor};
///
/// let token = Arc::new(Mutex::new(String::from("first")));
/// let mut dio = Dio::new();
/// let current = token.clone();
/// dio.interceptors.push(QueuedInterceptor::new(InterceptorsWrapper::new().on_request(
///     move |mut options, handler| {
///         let token = current.lock().unwrap().clone();
///         options.headers.set("Authorization", format!("Bearer {token}"));
///         handler.next(options);
///     },
/// )));
/// ```
///
/// See [`QueuedInterceptorsWrapper`] to build one from closures directly.
pub struct QueuedInterceptor<I> {
    inner: Arc<I>,
    queues: Arc<Queues>,
}

impl<I: fmt::Debug> fmt::Debug for QueuedInterceptor<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("QueuedInterceptor")
            .field(&self.inner)
            .finish()
    }
}

impl<I: Interceptor> QueuedInterceptor<I> {
    /// `inner`, its hooks' calls run one at a time.
    pub fn new(inner: I) -> Self {
        Self {
            inner: Arc::new(inner),
            queues: Arc::default(),
        }
    }

    /// The interceptor whose calls are queued.
    pub fn inner(&self) -> &I {
        &self.inner
    }
}

/// Waits for `queue`, then runs `call` with a handler whose completion releases it.
fn queued<H: Handler + MaybeSend + 'static>(
    queue: &Arc<FifoLock>,
    handler: H,
    call: impl FnOnce(H) -> InterceptorFuture + MaybeSend + 'static,
) -> InterceptorFuture {
    let wait = queue.lock();
    Box::pin(async move {
        let guard = wait.await;
        handler.core().release_with(move || drop(guard));
        call(handler).await
    })
}

/// The handlers, for what they share.
trait Handler {
    fn core(&self) -> &Core;
}

impl Handler for RequestInterceptorHandler {
    fn core(&self) -> &Core {
        &self.core
    }
}

impl Handler for ResponseInterceptorHandler {
    fn core(&self) -> &Core {
        &self.core
    }
}

impl Handler for ErrorInterceptorHandler {
    fn core(&self) -> &Core {
        &self.core
    }
}

impl<I: Interceptor> Interceptor for QueuedInterceptor<I> {
    fn on_request(
        &self,
        options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        let inner = self.inner.clone();
        queued(&self.queues.request, handler, move |h| {
            inner.on_request(options, h)
        })
    }

    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        let inner = self.inner.clone();
        queued(&self.queues.response, handler, move |h| {
            inner.on_response(response, h)
        })
    }

    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        let inner = self.inner.clone();
        queued(&self.queues.error, handler, move |h| {
            inner.on_error(error, h)
        })
    }
}

/// A [`QueuedInterceptor`] made of closures: [`InterceptorsWrapper`]'s methods, the calls
/// of each hook run one at a time.
///
/// ```
/// use frus_shell::dio::{Dio, QueuedInterceptorsWrapper};
///
/// let mut dio = Dio::new();
/// dio.interceptors.push(QueuedInterceptorsWrapper::new().on_error_async(
///     |error, handler| async move {
///         // One error at a time: refresh a token once, then retry the others.
///         handler.next(error);
///         Ok(())
///     },
/// ));
/// ```
#[derive(Default)]
pub struct QueuedInterceptorsWrapper {
    wrapper: InterceptorsWrapper,
    queues: Arc<Queues>,
}

impl fmt::Debug for QueuedInterceptorsWrapper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("QueuedInterceptorsWrapper")
            .field(&self.wrapper)
            .finish()
    }
}

impl QueuedInterceptorsWrapper {
    /// No closure yet: every hook calls `next`.
    pub fn new() -> Self {
        Self::default()
    }

    /// See [`InterceptorsWrapper::on_request`].
    pub fn on_request(
        mut self,
        f: impl Fn(RequestOptions, RequestInterceptorHandler) + MaybeSendSync + 'static,
    ) -> Self {
        self.wrapper = self.wrapper.on_request(f);
        self
    }

    /// See [`InterceptorsWrapper::on_request_async`].
    pub fn on_request_async<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(RequestOptions, RequestInterceptorHandler) -> Fut + MaybeSendSync + 'static,
        Fut: Future<Output = Result<(), Box<dyn Error + Send + Sync>>> + MaybeSend + 'static,
    {
        self.wrapper = self.wrapper.on_request_async(f);
        self
    }

    /// See [`InterceptorsWrapper::on_response`].
    pub fn on_response(
        mut self,
        f: impl Fn(Response, ResponseInterceptorHandler) + MaybeSendSync + 'static,
    ) -> Self {
        self.wrapper = self.wrapper.on_response(f);
        self
    }

    /// See [`InterceptorsWrapper::on_response_async`].
    pub fn on_response_async<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(Response, ResponseInterceptorHandler) -> Fut + MaybeSendSync + 'static,
        Fut: Future<Output = Result<(), Box<dyn Error + Send + Sync>>> + MaybeSend + 'static,
    {
        self.wrapper = self.wrapper.on_response_async(f);
        self
    }

    /// See [`InterceptorsWrapper::on_error`].
    pub fn on_error(
        mut self,
        f: impl Fn(DioException, ErrorInterceptorHandler) + MaybeSendSync + 'static,
    ) -> Self {
        self.wrapper = self.wrapper.on_error(f);
        self
    }

    /// See [`InterceptorsWrapper::on_error_async`].
    pub fn on_error_async<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(DioException, ErrorInterceptorHandler) -> Fut + MaybeSendSync + 'static,
        Fut: Future<Output = Result<(), Box<dyn Error + Send + Sync>>> + MaybeSend + 'static,
    {
        self.wrapper = self.wrapper.on_error_async(f);
        self
    }
}

impl Interceptor for QueuedInterceptorsWrapper {
    fn on_request(
        &self,
        options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        let wrapper = self.wrapper.clone();
        queued(&self.queues.request, handler, move |h| {
            Interceptor::on_request(&wrapper, options, h)
        })
    }

    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        let wrapper = self.wrapper.clone();
        queued(&self.queues.response, handler, move |h| {
            Interceptor::on_response(&wrapper, response, h)
        })
    }

    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        let wrapper = self.wrapper.clone();
        queued(&self.queues.error, handler, move |h| {
            Interceptor::on_error(&wrapper, error, h)
        })
    }
}

// --- The default interceptor ---------------------------------------------------------------

/// Gives a request with data and no `Content-Type` the one its data implies (see
/// [`RequestData`](super::RequestData)): `application/json` for text and JSON,
/// `application/x-www-form-urlencoded` for a form, none for bytes.
///
/// Every [`Interceptors`] list starts with it, so the interceptors after it see the
/// content type the request will be sent with. Remove it with
/// [`Interceptors::remove_imply_content_type_interceptor`] to send data with no implied
/// type.
#[derive(Debug, Clone, Copy, Default)]
pub struct ImplyContentTypeInterceptor;

impl Interceptor for ImplyContentTypeInterceptor {
    fn on_request(
        &self,
        mut options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        data::imply_content_type(&mut options);
        handler.next(options);
        done()
    }
}

// --- The list ------------------------------------------------------------------------------

#[derive(Clone)]
struct Entry {
    interceptor: Arc<dyn Interceptor>,
    /// An [`ImplyContentTypeInterceptor`].
    imply: bool,
    name: &'static str,
}

/// The interceptors of a [`Dio`](super::Dio), in the order they run (see [`Interceptor`]).
///
/// A new list holds an [`ImplyContentTypeInterceptor`]; [`clear`](Interceptors::clear)
/// keeps it. Cloning a list is cheap (the interceptors are shared), and changing one clone
/// leaves the others as they were. A request runs with the list its client had when the
/// request was made.
#[derive(Clone)]
pub struct Interceptors {
    list: Arc<Vec<Entry>>,
}

impl Default for Interceptors {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Interceptors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.list.iter().map(|e| e.name))
            .finish()
    }
}

fn entry<I: Interceptor>(interceptor: I) -> Entry {
    Entry {
        imply: TypeId::of::<I>() == TypeId::of::<ImplyContentTypeInterceptor>(),
        name: std::any::type_name::<I>(),
        interceptor: Arc::new(interceptor),
    }
}

impl Interceptors {
    /// A list holding an [`ImplyContentTypeInterceptor`].
    // One thread on the web, where interceptors need not be `Send`.
    #[cfg_attr(web, allow(clippy::arc_with_non_send_sync))]
    pub fn new() -> Self {
        Self {
            list: Arc::new(vec![entry(ImplyContentTypeInterceptor)]),
        }
    }

    fn list_mut(&mut self) -> &mut Vec<Entry> {
        Arc::make_mut(&mut self.list)
    }

    /// Adds `interceptor` at the end: it runs after the others.
    pub fn push<I: Interceptor>(&mut self, interceptor: I) {
        self.list_mut().push(entry(interceptor));
    }

    /// Adds `interceptor` at `index`, moving the ones from there on back.
    ///
    /// # Panics
    ///
    /// If `index` is past the end.
    pub fn insert<I: Interceptor>(&mut self, index: usize, interceptor: I) {
        self.list_mut().insert(index, entry(interceptor));
    }

    /// Removes the interceptor at `index` and returns it.
    ///
    /// # Panics
    ///
    /// If there is none at `index`.
    pub fn remove(&mut self, index: usize) -> Arc<dyn Interceptor> {
        self.list_mut().remove(index).interceptor
    }

    /// Keeps only the interceptors for which `keep` is true.
    pub fn retain(&mut self, mut keep: impl FnMut(&Arc<dyn Interceptor>) -> bool) {
        self.list_mut().retain(|e| keep(&e.interceptor));
    }

    /// Removes every interceptor but the [`ImplyContentTypeInterceptor`]s.
    pub fn clear(&mut self) {
        self.list_mut().retain(|e| e.imply);
    }

    /// Removes the [`ImplyContentTypeInterceptor`]s: data is then sent with no implied
    /// content type.
    pub fn remove_imply_content_type_interceptor(&mut self) {
        self.list_mut().retain(|e| !e.imply);
    }

    /// The interceptor at `index`.
    pub fn get(&self, index: usize) -> Option<&Arc<dyn Interceptor>> {
        self.list.get(index).map(|e| &e.interceptor)
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The interceptors, in the order they run.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn Interceptor>> {
        self.list.iter().map(|e| &e.interceptor)
    }

    /// `Some(imply)` when the list holds nothing but [`ImplyContentTypeInterceptor`]s
    /// (`imply`: at least one): the request needs no step but the implied content type.
    pub(crate) fn only_defaults(&self) -> Option<bool> {
        self.list
            .iter()
            .all(|e| e.imply)
            .then_some(!self.list.is_empty())
    }
}

impl<I: Interceptor> Extend<I> for Interceptors {
    fn extend<T: IntoIterator<Item = I>>(&mut self, iter: T) {
        self.list_mut().extend(iter.into_iter().map(entry));
    }
}

// --- Running them --------------------------------------------------------------------------

/// Which hooks a step runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Request,
    Response,
    Error,
}

/// How a hook failed, without calling its handler.
enum Failure {
    Error(Box<dyn Error + Send + Sync>),
    Panic(String),
    Dropped,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Error(e) => write!(f, "{e}"),
            Failure::Panic(m) => write!(f, "the interceptor panicked: {m}"),
            Failure::Dropped => {
                f.write_str("the interceptor dropped its handler without calling it")
            }
        }
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".to_string())
}

/// The exception a hook's failure becomes: a [`DioException`] it returned is kept as it is.
fn assure(failure: Failure, options: &RequestOptions) -> DioException {
    match failure {
        Failure::Error(e) => match e.downcast::<DioException>() {
            Ok(dio) => *dio,
            Err(other) => DioException::new(options.clone()).with_error(other),
        },
        other => DioException::new(options.clone()).with_error(other.to_string()),
    }
}

/// One hook at work: its future, and the slot its handler answers in.
struct Step {
    hook: Option<InterceptorFuture>,
    shared: Shared,
}

impl Future for Step {
    type Output = Result<State, Failure>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut failure = None;
        if let Some(hook) = this.hook.as_mut() {
            match catch_unwind(AssertUnwindSafe(|| hook.as_mut().poll(cx))) {
                Ok(Poll::Pending) => {}
                Ok(Poll::Ready(Ok(()))) => this.hook = None,
                Ok(Poll::Ready(Err(e))) => {
                    this.hook = None;
                    failure = Some(Failure::Error(e));
                }
                Err(payload) => {
                    this.hook = None;
                    failure = Some(Failure::Panic(panic_message(payload)));
                }
            }
        }
        let mut slot = lock(&this.shared);
        if let Some(state) = slot.state.take() {
            if let Some(failure) = failure {
                log::warn!("dio: an interceptor failed after calling its handler: {failure}");
            }
            return Poll::Ready(Ok(state));
        }
        if let Some(failure) = failure {
            return Poll::Ready(Err(failure));
        }
        if slot.abandoned {
            return Poll::Ready(Err(Failure::Dropped));
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        // The hook goes first: it may hold its handler, whose drop takes the slot's lock.
        self.hook = None;
        let release = lock(&self.shared).release.take();
        if let Some(release) = release {
            release();
        }
    }
}

/// Runs one hook: `call` starts it with a handler. With `token`, a cancellation stops it.
async fn step(
    phase: Phase,
    token: Option<CancelToken>,
    current: &RequestOptions,
    call: impl FnOnce(Core) -> InterceptorFuture,
) -> State {
    // A request already cancelled does not start the hook at all.
    if token.as_ref().is_some_and(CancelToken::is_cancelled) {
        return State::Err(cancelled(&token, current), Flow::Next);
    }
    let (core, shared) = Core::new();
    let started = catch_unwind(AssertUnwindSafe(|| call(core)));
    let outcome = match started {
        Ok(hook) => {
            let step = Step {
                hook: Some(hook),
                shared,
            };
            match or_cancel(step, token.clone()).await {
                Raced::Done(outcome) => outcome,
                Raced::Cancelled => return State::Err(cancelled(&token, current), Flow::Next),
            }
        }
        Err(payload) => Err(Failure::Panic(panic_message(payload))),
    };
    match outcome {
        Ok(state) => state,
        Err(failure) => {
            let error = assure(failure, current);
            match phase {
                Phase::Request | Phase::Response => State::Err(error, Flow::RejectCallFollowing),
                Phase::Error => State::Err(error, Flow::Next),
            }
        }
    }
}

/// Takes `options` through `interceptors` around `dispatch`, which sends the request: the
/// whole flow described on [`Interceptor`].
pub(crate) async fn run<D, F>(
    interceptors: &Interceptors,
    options: RequestOptions,
    dispatch: D,
) -> Result<Response, DioException>
where
    D: FnOnce(RequestOptions) -> F,
    F: Future<Output = Result<Response, DioException>>,
{
    let list = interceptors.list.clone();
    let token = options.cancel_token.clone();
    let mut current = options.clone();
    let mut state = State::Ok(Carried::Options(options), Flow::Next);

    for entry in list.iter() {
        if let State::Ok(Carried::Options(options), Flow::Next) = state {
            let i = entry.interceptor.clone();
            state = step(Phase::Request, token.clone(), &current, move |core| {
                i.on_request(options, RequestInterceptorHandler { core })
            })
            .await;
        }
    }

    if let State::Ok(Carried::Options(options), Flow::Next) = state {
        current = options.clone();
        state = match or_cancel(dispatch(options), token.clone()).await {
            Raced::Done(Ok(response)) => {
                State::Ok(Carried::Response(response), Flow::ResolveCallFollowing)
            }
            Raced::Done(Err(error)) => State::Err(error, Flow::RejectCallFollowing),
            Raced::Cancelled => State::Err(cancelled(&token, &current), Flow::Next),
        };
    }

    for entry in list.iter() {
        if let State::Ok(Carried::Response(response), Flow::Next | Flow::ResolveCallFollowing) =
            state
        {
            let i = entry.interceptor.clone();
            state = step(Phase::Response, token.clone(), &current, move |core| {
                i.on_response(response, ResponseInterceptorHandler { core })
            })
            .await;
        }
    }

    for entry in list.iter() {
        if let State::Err(mut error, mut flow) = state {
            // A request cancelled since the last hook: the hook sees the cancellation
            // instead of the error it would have been given.
            let would_run = matches!(flow, Flow::Next | Flow::RejectCallFollowing);
            if error.kind != DioExceptionType::Cancel && would_run {
                if let Some(cancelled) = token.as_ref().and_then(|t| t.error_for(&current)) {
                    (error, flow) = (cancelled, Flow::Next);
                }
            }
            // A cancellation goes through every error hook, and cannot be cancelled again.
            let cancel = error.kind == DioExceptionType::Cancel;
            if cancel || matches!(flow, Flow::Next | Flow::RejectCallFollowing) {
                let i = entry.interceptor.clone();
                let watch = if cancel { None } else { token.clone() };
                state = step(Phase::Error, watch, &current, move |core| {
                    i.on_error(error, ErrorInterceptorHandler { core })
                })
                .await;
            } else {
                state = State::Err(error, flow);
            }
        }
    }

    match state {
        State::Ok(Carried::Response(response), _) => Ok(response),
        State::Ok(Carried::Options(_), _) => Err(DioException::new(current)
            .with_error("the interceptors ended the request without an answer")),
        State::Err(error, _) => Err(error),
    }
}

/// The exception of a request stopped by its token.
fn cancelled(token: &Option<CancelToken>, current: &RequestOptions) -> DioException {
    token
        .as_ref()
        .and_then(|t| t.error_for(current))
        .unwrap_or_else(|| DioException::request_cancelled(current.clone(), ""))
}

#[cfg(test)]
mod tests;
