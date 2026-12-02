// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The flow through the interceptors, rule by rule, with a stand-in for the engine.

use super::*;
use crate::dio::{Dio, Headers, ResponseData};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

type Log = Arc<Mutex<Vec<String>>>;

fn block<F: Future>(f: F) -> F::Output {
    futures_lite::future::block_on(f)
}

fn entries(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

fn response(options: RequestOptions, text: &str) -> Response {
    let mut r = Response::new(options);
    r.status_code = Some(200);
    r.data = Some(ResponseData::Text(text.to_string()));
    r
}

fn text(r: &Response) -> &str {
    r.data
        .as_ref()
        .and_then(ResponseData::as_text)
        .unwrap_or("")
}

/// What a recording interceptor's hook does.
#[derive(Clone, Copy, Debug)]
enum Act {
    Next,
    Resolve(bool),
    Reject(bool),
    /// Ends with an error without calling the handler.
    Fail,
    /// Ends with a `DioException` of its own.
    FailDio,
    Panic,
    /// Drops the handler.
    Drop,
    /// Rejects with a cancellation, without asking for the error hooks.
    RejectCancel,
}

/// Writes `req:name`, `res:name` or `err:name` and does what it is told.
struct Rec {
    name: &'static str,
    log: Log,
    req: Act,
    res: Act,
    err: Act,
}

impl Rec {
    fn new(name: &'static str, log: &Log) -> Self {
        Self {
            name,
            log: log.clone(),
            req: Act::Next,
            res: Act::Next,
            err: Act::Next,
        }
    }
    fn req(mut self, act: Act) -> Self {
        self.req = act;
        self
    }
    fn res(mut self, act: Act) -> Self {
        self.res = act;
        self
    }
    fn err(mut self, act: Act) -> Self {
        self.err = act;
        self
    }
    fn note(&self, hook: &str) {
        self.log
            .lock()
            .unwrap()
            .push(format!("{hook}:{}", self.name));
    }
    fn error(&self, options: RequestOptions) -> DioException {
        DioException::new(options).with_message(self.name)
    }
}

fn fail() -> InterceptorFuture {
    Box::pin(async { Err("boom".into()) })
}

fn fail_dio(options: RequestOptions) -> InterceptorFuture {
    let e = DioException::new(options).with_kind(DioExceptionType::BadCertificate);
    Box::pin(async move { Err(e.into()) })
}

impl Interceptor for Rec {
    fn on_request(&self, o: RequestOptions, h: RequestInterceptorHandler) -> InterceptorFuture {
        self.note("req");
        match self.req {
            Act::Next => h.next(o),
            Act::Resolve(f) => h.resolve(response(o, self.name), f),
            Act::Reject(f) => h.reject(self.error(o), f),
            Act::RejectCancel => h.reject(DioException::request_cancelled(o, "no"), false),
            Act::Fail => return fail(),
            Act::FailDio => return fail_dio(o),
            Act::Panic => panic!("request hook {}", self.name),
            Act::Drop => drop(h),
        }
        done()
    }

    fn on_response(&self, r: Response, h: ResponseInterceptorHandler) -> InterceptorFuture {
        self.note("res");
        match self.res {
            Act::Next => h.next(r),
            Act::Resolve(_) => h.resolve(response(r.request_options, self.name)),
            Act::Reject(f) => h.reject(self.error(r.request_options), f),
            Act::Fail => return fail(),
            Act::Panic => panic!("response hook"),
            other => unreachable!("{other:?}"),
        }
        done()
    }

    fn on_error(&self, e: DioException, h: ErrorInterceptorHandler) -> InterceptorFuture {
        self.note("err");
        match self.err {
            Act::Next => h.next(e),
            Act::Resolve(_) => h.resolve(response(*e.request_options, self.name)),
            Act::Reject(f) => h.reject(self.error(*e.request_options), f),
            Act::Fail => return fail(),
            other => unreachable!("{other:?}"),
        }
        done()
    }
}

fn list(items: Vec<Rec>) -> Interceptors {
    let mut list = Interceptors::new();
    list.clear();
    list.remove_imply_content_type_interceptor();
    for item in items {
        list.push(item);
    }
    list
}

/// Runs the flow; the engine answers `served`, or fails with `refused` when `ok` is false.
fn flow(interceptors: &Interceptors, log: &Log, ok: bool) -> Result<Response, DioException> {
    flow_with(interceptors, log, ok, RequestOptions::new("x"))
}

fn flow_with(
    interceptors: &Interceptors,
    log: &Log,
    ok: bool,
    options: RequestOptions,
) -> Result<Response, DioException> {
    let log = log.clone();
    block(run(interceptors, options, move |o| async move {
        log.lock().unwrap().push("send".into());
        if ok {
            Ok(response(o, "served"))
        } else {
            Err(DioException::connection_error(o, "refused"))
        }
    }))
}

fn abc(log: &Log, change: impl FnOnce(Rec) -> Rec) -> Interceptors {
    list(vec![
        Rec::new("a", log),
        change(Rec::new("b", log)),
        Rec::new("c", log),
    ])
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn hooks_run_in_order_around_the_sending() {
    let log = Log::default();
    let r = flow(&abc(&log, |b| b), &log, true).unwrap();
    assert_eq!(text(&r), "served");
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "req:c", "send", "res:a", "res:b", "res:c"])
    );
}

#[test]
fn an_error_of_the_engine_goes_through_every_error_hook() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b), &log, false).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionError);
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "req:c", "send", "err:a", "err:b", "err:c"])
    );
}

#[test]
fn resolve_from_a_request_hook_skips_the_rest() {
    let log = Log::default();
    let r = flow(&abc(&log, |b| b.req(Act::Resolve(false))), &log, true).unwrap();
    assert_eq!(text(&r), "b");
    assert_eq!(entries(&log), strings(&["req:a", "req:b"]));
}

#[test]
fn resolve_from_a_request_hook_may_call_the_response_hooks() {
    let log = Log::default();
    let r = flow(&abc(&log, |b| b.req(Act::Resolve(true))), &log, true).unwrap();
    assert_eq!(text(&r), "b");
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "res:a", "res:b", "res:c"])
    );
}

#[test]
fn reject_from_a_request_hook_skips_the_rest() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::Reject(false))), &log, true).unwrap_err();
    assert_eq!(e.message.as_deref(), Some("b"));
    assert_eq!(entries(&log), strings(&["req:a", "req:b"]));
}

#[test]
fn reject_from_a_request_hook_may_call_the_error_hooks() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::Reject(true))), &log, true).unwrap_err();
    assert_eq!(e.message.as_deref(), Some("b"));
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "err:a", "err:b", "err:c"])
    );
}

#[test]
fn a_cancellation_always_goes_through_the_error_hooks() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::RejectCancel)), &log, true).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "err:a", "err:b", "err:c"])
    );
}

#[test]
fn response_hooks_resolve_and_reject() {
    let log = Log::default();
    let r = flow(&abc(&log, |b| b.res(Act::Resolve(false))), &log, true).unwrap();
    assert_eq!(text(&r), "b");
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "req:c", "send", "res:a", "res:b"])
    );

    let log = Log::default();
    let e = flow(&abc(&log, |b| b.res(Act::Reject(false))), &log, true).unwrap_err();
    assert_eq!(e.message.as_deref(), Some("b"));
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "req:c", "send", "res:a", "res:b"])
    );

    let log = Log::default();
    flow(&abc(&log, |b| b.res(Act::Reject(true))), &log, true).unwrap_err();
    assert_eq!(
        entries(&log)[4..],
        strings(&["res:a", "res:b", "err:a", "err:b", "err:c"])
    );
}

#[test]
fn error_hooks_resolve_reject_and_hand_on() {
    let log = Log::default();
    let r = flow(&abc(&log, |b| b.err(Act::Resolve(false))), &log, false).unwrap();
    assert_eq!(text(&r), "b");
    assert_eq!(entries(&log)[4..], strings(&["err:a", "err:b"]));

    let log = Log::default();
    let e = flow(&abc(&log, |b| b.err(Act::Reject(false))), &log, false).unwrap_err();
    assert_eq!(e.message.as_deref(), Some("b"));
    assert_eq!(entries(&log)[4..], strings(&["err:a", "err:b"]));

    let log = Log::default();
    let e = flow(&abc(&log, |b| b.err(Act::Reject(true))), &log, false).unwrap_err();
    assert_eq!(e.message.as_deref(), Some("b"));
    assert_eq!(entries(&log)[4..], strings(&["err:a", "err:b", "err:c"]));
}

#[test]
fn a_failing_request_hook_becomes_an_exception_for_the_error_hooks() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::Fail)), &log, true).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Unknown);
    assert_eq!(e.error.as_ref().unwrap().to_string(), "boom");
    assert_eq!(
        entries(&log),
        strings(&["req:a", "req:b", "err:a", "err:b", "err:c"])
    );

    // A `DioException` it ends with is kept as it is.
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::FailDio)), &log, true).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadCertificate);
}

#[test]
fn a_panicking_or_abandoning_hook_fails_the_request() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::Panic)), &log, true).unwrap_err();
    assert!(e.to_string().contains("panicked: request hook b"), "{e}");
    assert_eq!(entries(&log)[2..], strings(&["err:a", "err:b", "err:c"]));

    let log = Log::default();
    let e = flow(&abc(&log, |b| b.req(Act::Drop)), &log, true).unwrap_err();
    assert!(e.to_string().contains("dropped its handler"), "{e}");

    let log = Log::default();
    let e = flow(&abc(&log, |b| b.res(Act::Panic)), &log, true).unwrap_err();
    assert!(e.to_string().contains("panicked"), "{e}");
    assert_eq!(
        entries(&log)[5..],
        strings(&["res:b", "err:a", "err:b", "err:c"])
    );
}

#[test]
fn a_failing_error_hook_hands_its_failure_on() {
    let log = Log::default();
    let e = flow(&abc(&log, |b| b.err(Act::Fail)), &log, false).unwrap_err();
    assert_eq!(e.error.as_ref().unwrap().to_string(), "boom");
    assert_eq!(entries(&log)[4..], strings(&["err:a", "err:b", "err:c"]));
}

#[test]
fn a_handler_may_be_called_later_from_elsewhere() {
    let kept: Arc<Mutex<Option<RequestInterceptorHandler>>> = Arc::default();
    let kept2 = kept.clone();
    let mut interceptors = list(vec![]);
    interceptors.push(InterceptorsWrapper::new().on_request(move |o, h| {
        *kept2.lock().unwrap() = Some(h);
        let kept = kept2.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            let h = kept.lock().unwrap().take().unwrap();
            h.next(o.header("X-Later", "1"));
        });
    }));
    let log = Log::default();
    let r = flow(&interceptors, &log, true).unwrap();
    assert_eq!(r.request_options.headers.value("x-later"), Some("1"));
    assert!(kept.lock().unwrap().is_none());
}

#[test]
fn a_hook_may_wait_before_answering() {
    let mut interceptors = list(vec![]);
    interceptors.push(
        InterceptorsWrapper::new().on_request_async(|o, h| async move {
            blocking::unblock(|| thread::sleep(Duration::from_millis(30))).await;
            let value: u32 = "7".parse()?;
            h.next(o.header("X-Waited", value.to_string()));
            Ok(())
        }),
    );
    let r = flow(&interceptors, &Log::default(), true).unwrap();
    assert_eq!(r.request_options.headers.value("x-waited"), Some("7"));

    // `?` on any error: the request fails with it.
    let mut interceptors = list(vec![]);
    interceptors.push(
        InterceptorsWrapper::new().on_request_async(|o, h| async move {
            let value: u32 = "seven".parse()?;
            h.next(o.header("X-Waited", value.to_string()));
            Ok(())
        }),
    );
    let e = flow(&interceptors, &Log::default(), true).unwrap_err();
    assert!(e.error.unwrap().to_string().contains("invalid digit"));
}

#[test]
fn a_cancellation_stops_a_waiting_hook_and_reaches_the_error_hooks() {
    let log = Log::default();
    let mut interceptors = list(vec![]);
    interceptors.push(
        InterceptorsWrapper::new().on_request_async(|o, h| async move {
            let _kept = (o, h);
            std::future::pending::<()>().await;
            Ok(())
        }),
    );
    interceptors.push(Rec::new("after", &log));
    let token = CancelToken::new();
    let canceller = token.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        canceller.cancel("enough");
    });
    let started = Instant::now();
    let e = flow_with(
        &interceptors,
        &log,
        true,
        RequestOptions::new("x").cancel_token(&token),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    assert_eq!(e.error.unwrap().to_string(), "enough");
    assert!(started.elapsed() < Duration::from_secs(2));
    // The hooks after it did not see the request; the error hooks saw the cancellation.
    assert_eq!(entries(&log), strings(&["err:after"]));
}

#[test]
fn an_already_cancelled_token_goes_straight_to_the_error_hooks() {
    let log = Log::default();
    let token = CancelToken::new();
    token.cancel("before");
    let e = flow_with(
        &abc(&log, |b| b),
        &log,
        true,
        RequestOptions::new("x").cancel_token(&token),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    assert_eq!(entries(&log), strings(&["err:a", "err:b", "err:c"]));
}

/// Counts the hooks running at once, and the most there ever were.
#[derive(Default)]
struct Overlap {
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Overlap {
    fn enter(&self) {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
    }
    fn leave(&self) {
        self.now.fetch_sub(1, Ordering::SeqCst);
    }
}

fn slow_hook(overlap: Arc<Overlap>) -> InterceptorsWrapper {
    InterceptorsWrapper::new().on_request_async(move |o, h| {
        let overlap = overlap.clone();
        async move {
            overlap.enter();
            blocking::unblock(|| thread::sleep(Duration::from_millis(80))).await;
            overlap.leave();
            h.next(o);
            Ok(())
        }
    })
}

fn run_together(interceptors: Interceptors, n: usize) {
    let threads: Vec<_> = (0..n)
        .map(|_| {
            let interceptors = interceptors.clone();
            thread::spawn(move || flow(&interceptors, &Log::default(), true).unwrap())
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
}

#[test]
fn a_queued_interceptor_runs_one_call_at_a_time() {
    let overlap = Arc::new(Overlap::default());
    let mut interceptors = list(vec![]);
    interceptors.push(QueuedInterceptor::new(slow_hook(overlap.clone())));
    run_together(interceptors, 4);
    assert_eq!(overlap.most.load(Ordering::SeqCst), 1);

    // Not queued: they overlap.
    let overlap = Arc::new(Overlap::default());
    let mut interceptors = list(vec![]);
    interceptors.push(slow_hook(overlap.clone()));
    run_together(interceptors, 4);
    assert!(overlap.most.load(Ordering::SeqCst) > 1);
}

/// Waits until `ready` holds (at most five seconds).
fn wait_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting");
        thread::sleep(Duration::from_millis(1));
    }
}

/// How many calls have taken their place in the request hook's queue.
fn entered(queued: &QueuedInterceptorsWrapper) -> u64 {
    queued.queues.request.state().next_id
}

/// Whether a call holds the request hook's queue, and how many wait behind it.
fn queue(queued: &QueuedInterceptorsWrapper) -> (bool, usize) {
    let state = queued.queues.request.state();
    (state.holder.is_some(), state.queue.len())
}

/// Starts a request through `interceptors` on a thread of its own.
fn spawn_flow(
    interceptors: &Interceptors,
    path: &str,
    token: Option<&CancelToken>,
) -> thread::JoinHandle<Result<Response, DioException>> {
    let interceptors = interceptors.clone();
    let mut options = RequestOptions::new(path);
    options.cancel_token = token.cloned();
    thread::spawn(move || flow_with(&interceptors, &Log::default(), true, options))
}

#[test]
fn queued_calls_keep_their_order() {
    let order = Log::default();
    let o2 = order.clone();
    let queued = Arc::new(
        QueuedInterceptorsWrapper::new().on_request_async(move |o, h| {
            let order = o2.clone();
            async move {
                blocking::unblock(|| thread::sleep(Duration::from_millis(20))).await;
                order.lock().unwrap().push(o.path.clone());
                h.next(o);
                Ok(())
            }
        }),
    );
    let mut interceptors = list(vec![]);
    interceptors.push(queued.clone());
    // Each one has taken its place in the queue before the next one starts.
    let threads: Vec<_> = (0..4u64)
        .map(|i| {
            let t = spawn_flow(&interceptors, &format!("{i}"), None);
            wait_until(|| entered(&queued) == i + 1);
            t
        })
        .collect();
    for t in threads {
        t.join().unwrap().unwrap();
    }
    assert_eq!(entries(&order), strings(&["0", "1", "2", "3"]));
}

#[test]
fn a_cancelled_request_leaves_the_queue() {
    // The first request's hook never answers; the second waits behind it until the first
    // is cancelled.
    let queued = Arc::new(
        QueuedInterceptorsWrapper::new().on_request_async(|o, h| async move {
            if o.path == "stuck" {
                std::future::pending::<()>().await;
            }
            h.next(o);
            Ok(())
        }),
    );
    let mut interceptors = list(vec![]);
    interceptors.push(queued.clone());
    let token = CancelToken::new();
    let stuck = spawn_flow(&interceptors, "stuck", Some(&token));
    wait_until(|| queue(&queued) == (true, 0));
    let waiting = spawn_flow(&interceptors, "next", None);
    wait_until(|| queue(&queued) == (true, 1));
    assert!(!waiting.is_finished(), "it must wait behind the first");
    token.cancel("unstick");
    assert_eq!(
        stuck.join().unwrap().unwrap_err().kind,
        DioExceptionType::Cancel
    );
    assert_eq!(text(&waiting.join().unwrap().unwrap()), "served");
}

#[test]
fn a_request_cancelled_while_queued_leaves_its_place() {
    // Three requests: the first holds the hook until released, the second (cancelled
    // while queued) must not block the third.
    let gate = CancelToken::new();
    let opened = gate.clone();
    let queued = Arc::new(
        QueuedInterceptorsWrapper::new().on_request_async(move |o, h| {
            let opened = opened.clone();
            async move {
                if o.path == "first" {
                    opened.when_cancel().await;
                }
                h.next(o);
                Ok(())
            }
        }),
    );
    let mut interceptors = list(vec![]);
    interceptors.push(queued.clone());
    let first = spawn_flow(&interceptors, "first", None);
    wait_until(|| queue(&queued) == (true, 0));
    let token = CancelToken::new();
    let second = spawn_flow(&interceptors, "second", Some(&token));
    wait_until(|| queue(&queued) == (true, 1));
    let third = spawn_flow(&interceptors, "third", None);
    wait_until(|| queue(&queued) == (true, 2));
    token.cancel("gave up");
    assert_eq!(
        second.join().unwrap().unwrap_err().kind,
        DioExceptionType::Cancel
    );
    // The second left its place; the third still waits for the first.
    wait_until(|| queue(&queued) == (true, 1));
    assert!(!third.is_finished());
    gate.cancel("open"); // releases the first
    assert!(first.join().unwrap().is_ok());
    assert!(third.join().unwrap().is_ok());
}

#[test]
fn an_error_hook_after_a_cancellation_sees_it() {
    // The first error hook cancels the request: the hooks after it are still called, with
    // the cancellation instead of the engine's error.
    let token = CancelToken::new();
    let canceller = token.clone();
    let seen = Log::default();
    let (s1, s2) = (seen.clone(), seen.clone());
    let mut interceptors = list(vec![]);
    interceptors.push(InterceptorsWrapper::new().on_error(move |e, h| {
        s1.lock().unwrap().push(format!("a:{}", e.kind));
        canceller.cancel("while handling");
        h.next(e);
    }));
    interceptors.push(InterceptorsWrapper::new().on_error(move |e, h| {
        s2.lock().unwrap().push(format!("b:{}", e.kind));
        h.next(e);
    }));
    let e = flow_with(
        &interceptors,
        &Log::default(),
        false,
        RequestOptions::new("x").cancel_token(&token),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    assert_eq!(
        entries(&seen),
        strings(&["a:connection error", "b:request cancelled"])
    );
}

#[test]
fn handlers_can_be_made_to_test_an_interceptor() {
    let (handler, mut outcome) = RequestInterceptorHandler::new();
    assert!(outcome.now().is_none());
    handler.reject(DioException::new(RequestOptions::new("x")), true);
    assert!(matches!(
        outcome.now(),
        Some(Some(RequestOutcome::Reject(_, true)))
    ));

    let (handler, outcome) = ResponseInterceptorHandler::new();
    handler.resolve(response(RequestOptions::new("x"), "r"));
    assert!(matches!(block(outcome), Some(ResponseOutcome::Resolve(_))));

    let (handler, outcome) = ErrorInterceptorHandler::new();
    let e = DioException::new(RequestOptions::new("x"));
    let waiter = thread::spawn(move || block(outcome));
    thread::sleep(Duration::from_millis(10));
    handler.next(e);
    assert!(matches!(
        waiter.join().unwrap(),
        Some(ErrorOutcome::Next(_))
    ));

    let (handler, outcome) = ErrorInterceptorHandler::new();
    drop(handler);
    assert!(block(outcome).is_none());
}

#[test]
fn the_list_starts_with_the_content_type_and_keeps_it() {
    let mut list = Interceptors::new();
    assert_eq!(list.len(), 1);
    assert_eq!(list.only_defaults(), Some(true));
    list.push(LogLess);
    list.insert(0, LogLess);
    assert_eq!(list.len(), 3);
    assert_eq!(list.only_defaults(), None);
    let copy = list.clone();
    list.remove(0);
    assert_eq!((list.len(), copy.len()), (2, 3));
    list.clear();
    assert_eq!(list.len(), 1);
    list.remove_imply_content_type_interceptor();
    assert!(list.is_empty());
    assert_eq!(list.only_defaults(), Some(false));
    list.extend([LogLess, LogLess]);
    list.retain(|_| false);
    assert!(list.is_empty());
    assert!(format!("{copy:?}").contains("ImplyContentTypeInterceptor"));
}

struct LogLess;
impl Interceptor for LogLess {}

#[test]
fn hooks_after_the_default_see_the_implied_content_type() {
    let seen: Log = Log::default();
    let watcher = |seen: Log| {
        InterceptorsWrapper::new().on_request(move |o, h| {
            seen.lock()
                .unwrap()
                .push(o.content_type().unwrap_or("none").to_string());
            h.next(o);
        })
    };
    let mut interceptors = Interceptors::new();
    interceptors.insert(0, watcher(seen.clone()));
    interceptors.push(watcher(seen.clone()));
    let options = RequestOptions::new("x").data("{}");
    flow_with(&interceptors, &Log::default(), true, options).unwrap();
    assert_eq!(
        entries(&seen),
        strings(&["none", Headers::JSON_CONTENT_TYPE])
    );
}

#[test]
fn a_dio_runs_its_interceptors_and_clones_keep_their_own_list() {
    let mut dio = Dio::new();
    dio.interceptors.push(LogLess);
    let clone = dio.clone();
    dio.interceptors.push(LogLess);
    assert_eq!((dio.interceptors.len(), clone.interceptors.len()), (3, 2));
}
