// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CancelToken`]: stops requests, before they start or while they are under way.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use super::exception::{DioException, DioExceptionType};
use super::options::RequestOptions;

/// Cancels the requests it is given to, all at once.
///
/// Give it to a request with [`DioRequest::cancel_token`](super::DioRequest::cancel_token)
/// (or [`Options::cancel_token`](super::Options::cancel_token)), then call
/// [`cancel`](CancelToken::cancel): every request holding the token fails with a
/// [`Cancel`](DioExceptionType::Cancel) exception, wherever it is.
///
/// - A request whose token is **already cancelled** fails at once: no interceptor runs and
///   nothing is sent.
/// - A request **waiting on an interceptor** (one that refreshes a token, or one queued
///   behind others in a [`QueuedInterceptor`](super::QueuedInterceptor)) stops waiting.
/// - A request **under way** is broken off: natively its connection is shut, which also
///   frees the thread it was waiting on; on the web the browser's request is aborted.
///
/// The error interceptors still see the [`Cancel`](DioExceptionType::Cancel) exception.
/// Cloning a token is cheap and gives the same token.
///
/// ```no_run
/// use frus_shell::dio::{CancelToken, Dio, DioExceptionType};
///
/// # async fn run() {
/// let dio = Dio::new();
/// let token = CancelToken::new();
/// let search = dio.get("https://api.example.com/search?q=rust").cancel_token(&token);
///
/// // Elsewhere: the user typed something else.
/// token.cancel("a newer search replaced it");
///
/// match search.await {
///     Err(e) if CancelToken::is_cancel(&e) => println!("cancelled: {e}"),
///     other => println!("{other:?}"),
/// }
/// # }
/// ```
#[derive(Clone, Default)]
pub struct CancelToken {
    inner: Arc<Mutex<State>>,
}

/// What a token knows: whether it was cancelled, and who waits for it.
#[derive(Default)]
struct State {
    /// The reason, once cancelled.
    reason: Option<String>,
    next_id: u64,
    /// The futures waiting for the cancellation.
    wakers: Vec<(u64, Waker)>,
    /// What runs at the cancellation: an engine shutting its connection.
    listeners: Vec<(u64, Box<dyn FnOnce() + Send>)>,
}

impl State {
    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
}

impl fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CancelToken")
            .field("is_cancelled", &self.is_cancelled())
            .finish()
    }
}

impl PartialEq for CancelToken {
    /// The same token (a clone of it), not merely one in the same state.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for CancelToken {}

impl CancelToken {
    /// A token not cancelled yet.
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `error` comes from a cancellation.
    pub fn is_cancel(error: &DioException) -> bool {
        error.kind == DioExceptionType::Cancel
    }

    /// Cancels every request holding this token, those to come included, for `reason`
    /// (it becomes the exception's [`error`](DioException::error)).
    ///
    /// A token is cancelled once: a second call changes nothing, and warns when it gives
    /// another reason.
    pub fn cancel(&self, reason: impl Into<String>) {
        let reason = reason.into();
        let (wakers, listeners) = {
            let mut state = self.state();
            if let Some(previous) = &state.reason {
                if *previous != reason {
                    log::warn!(
                        "dio: the CancelToken was cancelled again with another reason \
                         (first: {previous:?}, now: {reason:?}); the first one stands"
                    );
                }
                return;
            }
            state.reason = Some(reason);
            (
                std::mem::take(&mut state.wakers),
                std::mem::take(&mut state.listeners),
            )
        };
        for (_, listener) in listeners {
            listener();
        }
        for (_, waker) in wakers {
            waker.wake();
        }
    }

    /// Whether [`cancel`](CancelToken::cancel) was called.
    pub fn is_cancelled(&self) -> bool {
        self.state().reason.is_some()
    }

    /// The reason given to [`cancel`](CancelToken::cancel), once it was called.
    pub fn reason(&self) -> Option<String> {
        self.state().reason.clone()
    }

    /// The exception of the cancellation, once [`cancel`](CancelToken::cancel) was called:
    /// a [`Cancel`](DioExceptionType::Cancel) whose error is the reason. Its request
    /// options are the defaults; the exception a request fails with carries that
    /// request's own.
    pub fn cancel_error(&self) -> Option<DioException> {
        self.reason()
            .map(|reason| DioException::request_cancelled(RequestOptions::default(), reason))
    }

    /// A future that completes with the [`cancel_error`](CancelToken::cancel_error) once
    /// the token is cancelled, at once if it already is.
    pub fn when_cancel(&self) -> WhenCancel {
        WhenCancel {
            token: self.clone(),
            id: None,
        }
    }

    /// The exception `options`' request fails with, if the token is cancelled.
    pub(crate) fn error_for(&self, options: &RequestOptions) -> Option<DioException> {
        self.reason()
            .map(|reason| DioException::request_cancelled(options.clone(), reason))
    }

    /// Runs `listener` when the token is cancelled (at once if it already is), until the
    /// returned registration is dropped.
    #[cfg_attr(web, allow(dead_code))]
    pub(crate) fn on_cancel(&self, listener: impl FnOnce() + Send + 'static) -> Option<Listener> {
        let mut state = self.state();
        if state.reason.is_some() {
            drop(state);
            listener();
            return None;
        }
        let id = state.id();
        state.listeners.push((id, Box::new(listener)));
        Some(Listener {
            token: self.clone(),
            id,
        })
    }
}

/// A listener registered with [`CancelToken::on_cancel`]; dropping it unregisters it, so
/// that a token shared by many requests does not keep what each one registered.
// Natively only: the web engine aborts by being dropped.
#[cfg_attr(web, allow(dead_code))]
pub(crate) struct Listener {
    token: CancelToken,
    id: u64,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let removed = {
            let mut state = self.token.state();
            let at = state.listeners.iter().position(|(id, _)| *id == self.id);
            at.map(|at| state.listeners.swap_remove(at))
        };
        // Dropped outside the lock: what the listener holds may take it.
        drop(removed);
    }
}

/// The future of [`CancelToken::when_cancel`]: completes with the cancellation's
/// exception.
#[must_use = "a future does nothing until it is awaited"]
pub struct WhenCancel {
    token: CancelToken,
    /// Its place among the token's wakers, once it waits.
    id: Option<u64>,
}

impl fmt::Debug for WhenCancel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhenCancel")
            .field("token", &self.token)
            .finish()
    }
}

impl Future for WhenCancel {
    type Output = DioException;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<DioException> {
        let this = self.get_mut();
        let mut state = this.token.state();
        if let Some(reason) = &state.reason {
            let error = DioException::request_cancelled(RequestOptions::default(), reason.clone());
            return Poll::Ready(error);
        }
        let waker = cx.waker();
        match this.id {
            Some(id) => {
                if let Some((_, w)) = state.wakers.iter_mut().find(|(i, _)| *i == id) {
                    if !w.will_wake(waker) {
                        *w = waker.clone();
                    }
                } else {
                    state.wakers.push((id, waker.clone()));
                }
            }
            None => {
                let id = state.id();
                state.wakers.push((id, waker.clone()));
                this.id = Some(id);
            }
        }
        Poll::Pending
    }
}

impl Drop for WhenCancel {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            let mut state = self.token.state();
            state.wakers.retain(|(i, _)| *i != id);
        }
    }
}

/// How a race between some work and a cancellation ended.
pub(crate) enum Raced<T> {
    /// The work ended first.
    Done(T),
    /// The token was cancelled first; the work was dropped.
    Cancelled,
}

/// Runs `work` until it ends or `token` is cancelled, whichever comes first. A token
/// already cancelled wins before `work` is first polled.
pub(crate) async fn or_cancel<F: Future>(work: F, token: Option<CancelToken>) -> Raced<F::Output> {
    let Some(token) = token else {
        return Raced::Done(work.await);
    };
    let mut work = std::pin::pin!(work);
    let mut cancelled = token.when_cancel();
    std::future::poll_fn(move |cx| {
        if Pin::new(&mut cancelled).poll(cx).is_ready() {
            return Poll::Ready(Raced::Cancelled);
        }
        work.as_mut().poll(cx).map(Raced::Done)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn block<F: Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    #[test]
    fn a_token_is_cancelled_once_with_its_first_reason() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled() && token.cancel_error().is_none());
        let clone = token.clone();
        token.cancel("first");
        clone.cancel("second");
        assert!(clone.is_cancelled());
        assert_eq!(token.reason().as_deref(), Some("first"));
        let e = token.cancel_error().unwrap();
        assert!(CancelToken::is_cancel(&e));
        assert_eq!(e.error.unwrap().to_string(), "first");
        assert_eq!(token, clone);
        assert_ne!(token, CancelToken::new());
    }

    #[test]
    fn when_cancel_waits_then_completes() {
        let token = CancelToken::new();
        let mut waiting = token.when_cancel();
        let mut cx = Context::from_waker(Waker::noop());
        assert!(Pin::new(&mut waiting).poll(&mut cx).is_pending());
        assert_eq!(token.state().wakers.len(), 1);
        // Polled again: still one waker, not two.
        assert!(Pin::new(&mut waiting).poll(&mut cx).is_pending());
        assert_eq!(token.state().wakers.len(), 1);
        token.cancel("now");
        let e = block(waiting);
        assert_eq!(e.kind, DioExceptionType::Cancel);
        // Already cancelled: at once.
        assert!(block(token.when_cancel()).error.is_some());
    }

    #[test]
    fn dropped_waiters_and_listeners_are_forgotten() {
        let token = CancelToken::new();
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..100 {
            let mut w = token.when_cancel();
            assert!(Pin::new(&mut w).poll(&mut cx).is_pending());
            let _l = token.on_cancel(|| {});
        }
        let state = token.state();
        assert!(state.wakers.is_empty() && state.listeners.is_empty());
    }

    #[test]
    fn listeners_run_once_at_the_cancellation_or_at_once() {
        let token = CancelToken::new();
        let runs = Arc::new(AtomicUsize::new(0));
        let r = runs.clone();
        let _kept = token.on_cancel(move || {
            r.fetch_add(1, Ordering::SeqCst);
        });
        let r = runs.clone();
        drop(token.on_cancel(move || {
            r.fetch_add(10, Ordering::SeqCst);
        }));
        token.cancel("x");
        token.cancel("x");
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        let r = runs.clone();
        assert!(token
            .on_cancel(move || {
                r.fetch_add(100, Ordering::SeqCst);
            })
            .is_none());
        assert_eq!(runs.load(Ordering::SeqCst), 101);
    }

    #[test]
    fn the_race_prefers_a_cancellation_already_made() {
        let token = CancelToken::new();
        assert!(matches!(
            block(or_cancel(async { 1 }, Some(token.clone()))),
            Raced::Done(1)
        ));
        token.cancel("x");
        assert!(matches!(
            block(or_cancel(async { 1 }, Some(token))),
            Raced::Cancelled
        ));
        assert!(matches!(
            block(or_cancel(async { 2 }, None)),
            Raced::Done(2)
        ));
    }
}
