// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The web engine: [`BrowserHttpClientAdapter`], over `XMLHttpRequest`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_time::Instant;

use super::adapter::{DioFuture, HttpClientAdapter, RequestBody};
use super::exception::DioException;
use super::headers::Headers;
use super::options::{positive, RequestOptions};
use super::response::ResponseBody;

/// The web engine: the browser's `XMLHttpRequest`.
///
/// The browser keeps some decisions to itself, and this engine says so rather than
/// pretending:
///
/// - **Redirects** are always followed by the browser, which does not say which ones:
///   [`follow_redirects`](super::BaseOptions::follow_redirects) and
///   [`max_redirects`](super::BaseOptions::max_redirects) have no effect,
///   [`redirects`](super::Response::redirects) stays empty, and
///   [`is_redirect`](super::Response::is_redirect) tells whether the final address differs
///   from the one asked for.
/// - **Timeouts**: the browser has no separate connection step. The
///   [`connect_timeout`](super::BaseOptions::connect_timeout) is the time until the answer's
///   headers start to arrive, so a server slower than that to start answering is a
///   [`ConnectionTimeout`](super::DioExceptionType::ConnectionTimeout) here (natively, a
///   [`ReceiveTimeout`](super::DioExceptionType::ReceiveTimeout)). The
///   [`receive_timeout`](super::BaseOptions::receive_timeout) starts when the headers
///   arrive and is restarted by each piece of the body; without a connect timeout it also
///   bounds the wait for the headers (the request's own `timeout` is the sum of both). The
///   [`send_timeout`](super::BaseOptions::send_timeout) is measured from the first upload
///   progress event, and watching the upload makes a cross-origin request one the browser
///   checks first with an `OPTIONS` request (a "preflight").
/// - **Certificates** are the browser's: there is no hook to refuse one, and a refused one is
///   a [`ConnectionError`](super::DioExceptionType::ConnectionError), the only thing the
///   browser reports.
/// - **Headers** the browser forbids (`Content-Length`, `Connection`, `Host`, …) are its
///   to set. A `GET` or a `HEAD` sends no body.
/// - **Credentials** (cookies, HTTP authentication) cross origins when
///   [`with_credentials`](BrowserHttpClientAdapter::with_credentials) is on, or when the
///   request's [`extra`](super::BaseOptions::extra) holds `"withCredentials"` set to `true`.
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
    NativeTimeout,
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
            send(options, body, default_credentials, &active).await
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
    let total = connect.unwrap_or_default() + receive.unwrap_or_default();
    if !total.is_zero() {
        xhr.set_timeout(total.as_millis().min(u32::MAX as u128) as u32);
    }

    let settle = Rc::new(Settle {
        outcome: Cell::new(None),
        resolve: RefCell::new(None),
    });
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        *settle.resolve.borrow_mut() = Some(resolve);
    });

    // Every handler and timer below lives until the request has ended.
    let mut handlers: Vec<Closure<dyn FnMut()>> = Vec::new();
    let headers_received = Rc::new(Cell::new(false));
    let connect_timer: Rc<Cell<Option<i32>>> = Rc::new(Cell::new(None));
    let receive_timer: Rc<Cell<Option<i32>>> = Rc::new(Cell::new(None));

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
    let native_timeout = on(Outcome::NativeTimeout);
    xhr.set_ontimeout(Some(native_timeout.as_ref().unchecked_ref()));
    handlers.push(native_timeout);

    let set_timer = |callback: &Closure<dyn FnMut()>, after: Duration| -> Option<i32> {
        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                callback.as_ref().unchecked_ref(),
                after.as_millis().min(i32::MAX as u128) as i32,
            )
            .ok()
    };

    // The connection timeout: no header yet when it rings.
    if let Some(limit) = connect {
        let xhr2 = xhr.clone();
        let s = settle.clone();
        let ring = Closure::<dyn FnMut()>::new(move || {
            if xhr2.ready_state() < HEADERS_RECEIVED && s.outcome.get().is_none() {
                s.finish(Outcome::ConnectTimeout);
                let _ = xhr2.abort();
            }
        });
        connect_timer.set(set_timer(&ring, limit));
        handlers.push(ring);
    }

    // The receive timeout: restarted by each piece of the body.
    let receive_ring = receive.map(|_| {
        let xhr2 = xhr.clone();
        let s = settle.clone();
        Closure::<dyn FnMut()>::new(move || {
            if s.outcome.get().is_none() {
                s.finish(Outcome::ReceiveTimeout);
                let _ = xhr2.abort();
            }
        })
    });
    {
        let window2 = window.clone();
        let connect_timer2 = connect_timer.clone();
        let receive_timer2 = receive_timer.clone();
        let receive_fn: Option<js_sys::Function> = receive_ring
            .as_ref()
            .map(|c| c.as_ref().unchecked_ref::<js_sys::Function>().clone());
        // Something arrived (the headers, a piece of the body): the connection is made, and
        // the receive timeout starts over.
        let on_data: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(handle) = connect_timer2.take() {
                window2.clear_timeout_with_handle(handle);
            }
            if let (Some(f), Some(limit)) = (&receive_fn, receive) {
                if let Some(handle) = receive_timer2.take() {
                    window2.clear_timeout_with_handle(handle);
                }
                receive_timer2.set(
                    window2
                        .set_timeout_with_callback_and_timeout_and_arguments_0(
                            f,
                            limit.as_millis().min(i32::MAX as u128) as i32,
                        )
                        .ok(),
                );
            }
        });
        let on_progress = on_data.clone();
        let progress = Closure::<dyn FnMut()>::new(move || on_progress());
        xhr.set_onprogress(Some(progress.as_ref().unchecked_ref()));
        handlers.push(progress);

        // Headers count as received from HEADERS_RECEIVED until DONE: a failure moves the
        // request to DONE before reporting it.
        let xhr2 = xhr.clone();
        let flag = headers_received.clone();
        let state = Closure::<dyn FnMut()>::new(move || {
            let s = xhr2.ready_state();
            if (HEADERS_RECEIVED..DONE).contains(&s) && !flag.get() {
                flag.set(true);
                on_data();
            }
        });
        xhr.set_onreadystatechange(Some(state.as_ref().unchecked_ref()));
        handlers.push(state);
    }

    // The send timeout, measured from the first upload progress event. Only watched when
    // asked for: an upload listener makes a cross-origin request preflighted.
    let body = body.and_then(RequestBody::into_bytes);
    if let (Some(limit), Some(_)) = (send_limit, &body) {
        let upload = xhr.upload().map_err(fail)?;
        let started: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
        let xhr2 = xhr.clone();
        let s = settle.clone();
        let window2 = window.clone();
        let connect_timer2 = connect_timer.clone();
        let progress = Closure::<dyn FnMut()>::new(move || {
            if let Some(handle) = connect_timer2.take() {
                window2.clear_timeout_with_handle(handle);
            }
            let start = started.get().unwrap_or_else(|| {
                let now = Instant::now();
                started.set(Some(now));
                now
            });
            if start.elapsed() > limit && s.outcome.get().is_none() {
                s.finish(Outcome::SendTimeout);
                let _ = xhr2.abort();
            }
        });
        upload.set_onprogress(Some(progress.as_ref().unchecked_ref()));
        handlers.push(progress);
    }

    active.borrow_mut().push(xhr.clone());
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

    // Disarm everything before the handlers are dropped.
    if let Some(handle) = connect_timer.take() {
        window.clear_timeout_with_handle(handle);
    }
    if let Some(handle) = receive_timer.take() {
        window.clear_timeout_with_handle(handle);
    }
    xhr.set_onload(None);
    xhr.set_onerror(None);
    xhr.set_onabort(None);
    xhr.set_ontimeout(None);
    xhr.set_onprogress(None);
    xhr.set_onreadystatechange(None);
    if let Ok(upload) = xhr.upload() {
        upload.set_onprogress(None);
    }
    active.borrow_mut().retain(|x| x != &xhr);
    drop(handlers);
    drop(receive_ring);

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
            let mut response = ResponseBody::from_bytes(bytes, status).headers(headers);
            response.status_message = xhr.status_text().ok().filter(|s| !s.is_empty());
            let final_url = xhr.response_url();
            response.is_redirect =
                status == 301 || status == 302 || (!final_url.is_empty() && final_url != uri);
            Ok(response)
        }
        Outcome::ConnectTimeout => Err(DioException::connection_timeout(limit(connect), options)),
        Outcome::SendTimeout => Err(DioException::send_timeout(limit(send_limit), options)),
        Outcome::ReceiveTimeout => Err(DioException::receive_timeout(limit(receive), options)),
        Outcome::NativeTimeout => {
            if !headers_received.get() && connect.is_some() {
                Err(DioException::connection_timeout(limit(connect), options))
            } else {
                Err(DioException::receive_timeout(limit(receive), options))
            }
        }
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
