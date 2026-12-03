// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The web engine: [`BrowserHttpClientAdapter`], over `XMLHttpRequest`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use super::adapter::{DioFuture, HttpClientAdapter, RequestBody};
use super::cancel::{or_cancel, Raced};
use super::exception::DioException;
use super::headers::Headers;
use super::options::{positive, ProgressCallback, RequestOptions, ResponseType};
use super::response::{ByteStream, ResponseBody};

/// The web engine: the browser's `XMLHttpRequest`.
///
/// The browser keeps some decisions to itself, and this engine says so rather than
/// pretending:
///
/// - **Redirects** are always followed by the browser, which does not say which ones
///   (it also drops `Authorization` on a redirect to another origin):
///   [`follow_redirects`](super::BaseOptions::follow_redirects) and
///   [`max_redirects`](super::BaseOptions::max_redirects) have no effect,
///   [`redirects`](super::Response::redirects) stays empty, and
///   [`is_redirect`](super::Response::is_redirect) tells whether the final address differs
///   from the one asked for.
/// - **Timeouts** are kept by the engine (the request's own `timeout` is not used), phase by
///   phase; none caps the whole request:
///   - **connecting**: the browser has no separate connection step, so the
///     [`connect_timeout`](super::BaseOptions::connect_timeout) runs from the sending until
///     the first sign of a connection, the first upload progress of a body or the answer's
///     headers. A server slow to start answering a request without a body is therefore a
///     [`ConnectionTimeout`](super::DioExceptionType::ConnectionTimeout) here (natively, a
///     [`ReceiveTimeout`](super::DioExceptionType::ReceiveTimeout));
///   - **sending a body**: the [`send_timeout`](super::BaseOptions::send_timeout) is the
///     longest pause between two upload progress events, so a stalled upload rings it;
///   - **receiving**: the [`receive_timeout`](super::BaseOptions::receive_timeout) starts
///     once the body is sent (or, without a body, at the headers, or at the sending when there
///     is no connect timeout) and is restarted by each piece of the answer.
///
///   With a body, any of them makes the engine watch the upload, and a cross-origin request
///   that watches its upload is one the browser checks first with an `OPTIONS` request (a
///   "preflight"): the server must answer it.
/// - **Certificates** are the browser's: there is no hook to refuse one, and a refused one is
///   a [`ConnectionError`](super::DioExceptionType::ConnectionError), the only thing the
///   browser reports.
/// - **Headers** the browser forbids (`Content-Length`, `Connection`, `Host`, …) are its
///   to set. A `GET` or a `HEAD` sends no body.
/// - **Credentials** (cookies, HTTP authentication) cross origins when
///   [`with_credentials`](BrowserHttpClientAdapter::with_credentials) is on, or when the
///   request's [`extra`](super::BaseOptions::extra) holds `"withCredentials"` set to `true`.
/// - **Cancelling** a request ([`CancelToken`](super::CancelToken)) aborts the browser's
///   request (`abort()`) and fails it with a [`Cancel`](super::DioExceptionType::Cancel)
///   exception at once.
pub struct BrowserHttpClientAdapter {
    with_credentials: bool,
    closed: Cell<bool>,
    active: Rc<RefCell<Vec<web_sys::XmlHttpRequest>>>,
}

impl Default for BrowserHttpClientAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for BrowserHttpClientAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserHttpClientAdapter")
            .field("with_credentials", &self.with_credentials)
            .finish_non_exhaustive()
    }
}

impl BrowserHttpClientAdapter {
    /// An engine that sends no credentials across origins.
    pub fn new() -> Self {
        Self {
            with_credentials: false,
            closed: Cell::new(false),
            active: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Whether cookies and HTTP authentication cross origins (`withCredentials`).
    pub fn with_credentials(mut self, on: bool) -> Self {
        self.with_credentials = on;
        self
    }
}

/// How the request ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Outcome {
    Load,
    Error,
    Abort,
    ConnectTimeout,
    SendTimeout,
    ReceiveTimeout,
}

/// The settled outcome and the promise's `resolve`, shared by every handler.
struct Settle {
    outcome: Cell<Option<Outcome>>,
    resolve: RefCell<Option<js_sys::Function>>,
}

impl Settle {
    fn finish(&self, outcome: Outcome) {
        if self.outcome.get().is_some() {
            return;
        }
        self.outcome.set(Some(outcome));
        if let Some(resolve) = self.resolve.borrow_mut().take() {
            let _ = resolve.call0(&JsValue::NULL);
        }
    }
}

fn js_error(e: JsValue) -> String {
    e.as_string().unwrap_or_else(|| format!("{e:?}"))
}

/// Reports a `ProgressEvent` to a [`ProgressCallback`]: `total` is `-1` when the length is
/// not known.
fn report_progress(cb: &ProgressCallback, e: &web_sys::ProgressEvent) {
    let total = if e.length_computable() {
        e.total() as i64
    } else {
        -1
    };
    cb.call(e.loaded() as u64, total);
}

impl HttpClientAdapter for BrowserHttpClientAdapter {
    fn fetch(
        &self,
        options: RequestOptions,
        body: Option<RequestBody>,
    ) -> DioFuture<Result<ResponseBody, DioException>> {
        let closed = self.closed.get();
        let default_credentials = self.with_credentials;
        let active = self.active.clone();
        Box::pin(async move {
            if closed {
                return Err(DioException::unknown(
                    options,
                    "Can't establish a connection after the adapter was closed.",
                ));
            }
            let Some(token) = options.cancel_token.clone() else {
                return send(options, body, default_credentials, &active).await;
            };
            if let Some(error) = token.error_for(&options) {
                return Err(error);
            }
            // A cancellation drops the exchange, whose clean-up aborts the browser's
            // request.
            let kept = options.clone();
            let raced = or_cancel(
                send(options, body, default_credentials, &active),
                Some(token.clone()),
            )
            .await;
            match raced {
                Raced::Done(result) => result,
                Raced::Cancelled => Err(token
                    .error_for(&kept)
                    .unwrap_or_else(|| DioException::request_cancelled(kept, ""))),
            }
        })
    }

    fn close(&self, force: bool) {
        self.closed.set(true);
        if force {
            for xhr in self.active.borrow_mut().drain(..) {
                let _ = xhr.abort();
            }
        }
    }
}

const HEADERS_RECEIVED: u16 = 2;
const DONE: u16 = 4;

/// A pending `setTimeout`, cleared on demand.
#[derive(Clone)]
struct Timer {
    window: web_sys::Window,
    handle: Rc<Cell<Option<i32>>>,
}

impl Timer {
    fn new(window: &web_sys::Window) -> Self {
        Self {
            window: window.clone(),
            handle: Rc::new(Cell::new(None)),
        }
    }

    /// Arms the timer to call `f` after `after`, replacing a pending call.
    fn arm(&self, f: &js_sys::Function, after: Duration) {
        self.clear();
        let ms = after.as_millis().min(i32::MAX as u128) as i32;
        self.handle.set(
            self.window
                .set_timeout_with_callback_and_timeout_and_arguments_0(f, ms)
                .ok(),
        );
    }

    fn clear(&self) {
        if let Some(handle) = self.handle.take() {
            self.window.clear_timeout_with_handle(handle);
        }
    }
}

/// Undoes everything a request set up, whether it ended or its future was dropped before
/// it did: the timers are cleared, the handlers detached (before the closures they point
/// to are freed), an unfinished request aborted, and the request forgotten by the engine.
struct Cleanup {
    xhr: web_sys::XmlHttpRequest,
    timers: Vec<Timer>,
    active: Rc<RefCell<Vec<web_sys::XmlHttpRequest>>>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for timer in &self.timers {
            timer.clear();
        }
        let xhr = &self.xhr;
        xhr.set_onload(None);
        xhr.set_onerror(None);
        xhr.set_onabort(None);
        xhr.set_ontimeout(None);
        xhr.set_onprogress(None);
        xhr.set_onreadystatechange(None);
        if let Ok(upload) = xhr.upload() {
            upload.set_onprogress(None);
            upload.set_onloadend(None);
        }
        let state = xhr.ready_state();
        if state != 0 && state != DONE {
            let _ = xhr.abort();
        }
        self.active.borrow_mut().retain(|x| x != xhr);
    }
}

/// The address the browser would request for `uri`, written the way it writes addresses
/// (`new URL(uri, location).href`, its fragment dropped as `responseURL`'s always is): what
/// `responseURL` is compared with.
fn absolute(window: &web_sys::Window, uri: &str) -> String {
    let base = window.location().href().unwrap_or_default();
    web_sys::Url::new_with_base(uri, &base)
        .map(|u| {
            u.set_hash("");
            u.href()
        })
        .unwrap_or_else(|_| uri.to_string())
}

async fn send(
    options: RequestOptions,
    body: Option<RequestBody>,
    default_credentials: bool,
    active: &Rc<RefCell<Vec<web_sys::XmlHttpRequest>>>,
) -> Result<ResponseBody, DioException> {
    let fail = |e: JsValue| DioException::unknown(options.clone(), js_error(e));
    let window =
        web_sys::window().ok_or_else(|| DioException::unknown(options.clone(), "no window"))?;
    let xhr = web_sys::XmlHttpRequest::new().map_err(fail)?;
    let uri = options.uri();
    xhr.open(&options.method, &uri).map_err(fail)?;
    xhr.set_response_type(web_sys::XmlHttpRequestResponseType::Arraybuffer);
    let credentials = options
        .extra
        .get::<bool>("withCredentials")
        .copied()
        .unwrap_or(default_credentials);
    xhr.set_with_credentials(credentials);
    for (name, values) in options.headers.iter() {
        if name.eq_ignore_ascii_case(Headers::CONTENT_LENGTH_HEADER)
            || name.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        xhr.set_request_header(name, &values.join(", "))
            .map_err(fail)?;
    }

    let connect = positive(options.connect_timeout);
    let send_limit = positive(options.send_timeout);
    let receive = positive(options.receive_timeout);

    let settle = Rc::new(Settle {
        outcome: Cell::new(None),
        resolve: RefCell::new(None),
    });
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        *settle.resolve.borrow_mut() = Some(resolve);
    });

    let on_send_progress = options.on_send_progress.clone();
    let on_receive_progress = options.on_receive_progress.clone();

    // The closures live until the request has ended; `cleanup`, declared after them, is
    // dropped before them, so nothing can call a freed closure.
    let mut handlers: Vec<Closure<dyn FnMut()>> = Vec::new();
    let mut progress_handlers: Vec<Closure<dyn FnMut(web_sys::ProgressEvent)>> = Vec::new();
    let connect_timer = Timer::new(&window);
    let receive_timer = Timer::new(&window);
    let headers_received = Rc::new(Cell::new(false));

    let on = |outcome: Outcome| {
        let settle = settle.clone();
        Closure::<dyn FnMut()>::new(move || settle.finish(outcome))
    };
    let load = on(Outcome::Load);
    xhr.set_onload(Some(load.as_ref().unchecked_ref()));
    handlers.push(load);
    let error = on(Outcome::Error);
    xhr.set_onerror(Some(error.as_ref().unchecked_ref()));
    handlers.push(error);
    let abort = on(Outcome::Abort);
    xhr.set_onabort(Some(abort.as_ref().unchecked_ref()));
    handlers.push(abort);

    // The connection timeout: no header yet when it rings.
    let connect_ring = connect.map(|_| {
        let xhr2 = xhr.clone();
        let s = settle.clone();
        Closure::<dyn FnMut()>::new(move || {
            if xhr2.ready_state() < HEADERS_RECEIVED && s.outcome.get().is_none() {
                s.finish(Outcome::ConnectTimeout);
                let _ = xhr2.abort();
            }
        })
    });

    // A timer that, when it rings, ends the request with `outcome`.
    let ring = |outcome: Outcome| {
        let xhr2 = xhr.clone();
        let s = settle.clone();
        Closure::<dyn FnMut()>::new(move || {
            if s.outcome.get().is_none() {
                s.finish(outcome);
                let _ = xhr2.abort();
            }
        })
    };
    let receive_ring = receive.map(|_| ring(Outcome::ReceiveTimeout));
    let send_ring = send_limit.map(|_| ring(Outcome::SendTimeout));
    let function = |c: &Option<Closure<dyn FnMut()>>| -> Option<js_sys::Function> {
        c.as_ref()
            .map(|c| c.as_ref().unchecked_ref::<js_sys::Function>().clone())
    };
    let receive_fn = function(&receive_ring);
    let send_fn = function(&send_ring);
    let send_timer = Timer::new(&window);

    // Arms the receive timer, or re-arms it.
    let arm_receive: Rc<dyn Fn()> = {
        let receive_timer = receive_timer.clone();
        let receive_fn = receive_fn.clone();
        Rc::new(move || {
            if let (Some(f), Some(limit)) = (&receive_fn, receive) {
                receive_timer.arm(f, limit);
            }
        })
    };

    // Something of the answer arrived (the headers, a piece of the body): the connection is
    // made, the body is sent, and the receive timeout starts over.
    let on_data: Rc<dyn Fn()> = {
        let connect_timer = connect_timer.clone();
        let send_timer = send_timer.clone();
        let arm_receive = arm_receive.clone();
        Rc::new(move || {
            connect_timer.clear();
            send_timer.clear();
            arm_receive();
        })
    };
    {
        let on_progress = on_data.clone();
        let on_receive = on_receive_progress.clone();
        let progress =
            Closure::<dyn FnMut(web_sys::ProgressEvent)>::new(move |e: web_sys::ProgressEvent| {
                on_progress();
                if let Some(cb) = &on_receive {
                    report_progress(cb, &e);
                }
            });
        xhr.set_onprogress(Some(progress.as_ref().unchecked_ref()));
        progress_handlers.push(progress);

        // Headers count as received from HEADERS_RECEIVED until DONE: a failure moves the
        // request to DONE before reporting it.
        let xhr2 = xhr.clone();
        let flag = headers_received.clone();
        let on_headers = on_data.clone();
        let state = Closure::<dyn FnMut()>::new(move || {
            let s = xhr2.ready_state();
            if (HEADERS_RECEIVED..DONE).contains(&s) && !flag.get() {
                flag.set(true);
                on_headers();
            }
        });
        xhr.set_onreadystatechange(Some(state.as_ref().unchecked_ref()));
        handlers.push(state);
    }

    // The upload. Its first progress event says the connection is made; each one restarts
    // the send timeout (so a stalled upload rings it); its end starts the receive timeout,
    // as the native engine starts waiting for the answer once the body is sent. Watched
    // only when a timeout asks for it: an upload listener makes a cross-origin request
    // preflighted.
    let body = body.and_then(RequestBody::into_bytes);
    let sends_body = body.is_some() && options.method != "GET" && options.method != "HEAD";
    let watch_upload = sends_body
        && (connect.is_some()
            || send_limit.is_some()
            || receive.is_some()
            || on_send_progress.is_some());
    if watch_upload {
        let upload = xhr.upload().map_err(fail)?;
        let connect_timer2 = connect_timer.clone();
        let send_timer2 = send_timer.clone();
        let send_fn2 = send_fn.clone();
        let on_send = on_send_progress.clone();
        let progress =
            Closure::<dyn FnMut(web_sys::ProgressEvent)>::new(move |e: web_sys::ProgressEvent| {
                connect_timer2.clear();
                if let (Some(f), Some(limit)) = (&send_fn2, send_limit) {
                    send_timer2.arm(f, limit);
                }
                if let Some(cb) = &on_send {
                    report_progress(cb, &e);
                }
            });
        upload.set_onprogress(Some(progress.as_ref().unchecked_ref()));
        progress_handlers.push(progress);
        let connect_timer2 = connect_timer.clone();
        let send_timer2 = send_timer.clone();
        let arm_receive2 = arm_receive.clone();
        let flag = headers_received.clone();
        let end = Closure::<dyn FnMut()>::new(move || {
            connect_timer2.clear();
            send_timer2.clear();
            if !flag.get() {
                arm_receive2();
            }
        });
        upload.set_onloadend(Some(end.as_ref().unchecked_ref()));
        handlers.push(end);
    }

    active.borrow_mut().push(xhr.clone());
    let _cleanup = Cleanup {
        xhr: xhr.clone(),
        timers: vec![
            connect_timer.clone(),
            send_timer.clone(),
            receive_timer.clone(),
        ],
        active: active.clone(),
    };

    if let (Some(ring), Some(limit)) = (&connect_ring, connect) {
        connect_timer.arm(ring.as_ref().unchecked_ref(), limit);
    }
    // Without a connection timeout, the receive timeout bounds the wait for the answer from
    // the start (with a body, from the end of the upload).
    if connect.is_none() && !sends_body {
        arm_receive();
    }
    let sent = match &body {
        Some(bytes) if options.method != "GET" && options.method != "HEAD" => {
            let array = js_sys::Uint8Array::from(bytes.as_slice());
            xhr.send_with_opt_js_u8_array(Some(&array))
        }
        _ => xhr.send(),
    };
    if let Err(e) = sent {
        settle.finish(Outcome::Error);
        log::warn!("XMLHttpRequest.send failed: {}", js_error(e));
    }

    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;

    let outcome = settle.outcome.get().unwrap_or(Outcome::Error);
    let limit = |d: Option<Duration>| d.unwrap_or_default();
    match outcome {
        Outcome::Load => {
            let status = xhr.status().map_err(fail)?;
            let buffer = xhr.response().map_err(fail)?;
            let bytes = if buffer.is_null() || buffer.is_undefined() {
                Vec::new()
            } else {
                js_sys::Uint8Array::new(&buffer).to_vec()
            };
            let mut headers = Headers::new();
            let raw = xhr.get_all_response_headers().unwrap_or_default();
            for line in raw.split("\r\n") {
                if let Some((name, value)) = line.split_once(':') {
                    headers.add(name.trim(), value.trim());
                }
            }
            // A streamed request gets the whole body as a single chunk: the browser does not
            // hand out the body before it is complete.
            let body = if options.response_type == ResponseType::Stream {
                ResponseBody::from_stream(ByteStream::from_bytes(bytes), status)
            } else {
                ResponseBody::from_bytes(bytes, status)
            };
            let mut response = body.headers(headers);
            response.status_message = xhr.status_text().ok().filter(|s| !s.is_empty());
            let final_url = xhr.response_url();
            response.is_redirect = status == 301
                || status == 302
                || (!final_url.is_empty() && final_url != absolute(&window, &uri));
            Ok(response)
        }
        Outcome::ConnectTimeout => Err(DioException::connection_timeout(limit(connect), options)),
        Outcome::SendTimeout => Err(DioException::send_timeout(limit(send_limit), options)),
        Outcome::ReceiveTimeout => Err(DioException::receive_timeout(limit(receive), options)),
        Outcome::Abort => Err(DioException::connection_error(
            options,
            "the request was aborted (the client was closed with force)",
        )),
        Outcome::Error => Err(DioException::connection_error(
            options,
            "The XMLHttpRequest onerror callback was called: a network failure, a refused \
             certificate, or a cross-origin request the server does not allow (CORS).",
        )),
    }
}
