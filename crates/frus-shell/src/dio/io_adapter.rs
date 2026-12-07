// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The native engine: [`IoHttpClientAdapter`], over `ureq`.

use std::cell::RefCell;
use std::io::Read;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, NextTimeout, ShutdownHandle, Transport,
};

use super::adapter::{DioFuture, HttpClientAdapter, RequestBody};
use super::cancel::{or_cancel, Listener, Raced};
use super::exception::DioException;
use super::headers::Headers;
use super::options::{positive, ProgressCallback, RequestOptions, ResponseType};
use super::params::{origin, resolve_location};
use super::response::{
    reason_phrase, ByteStream, ChunkSource, NextChunk, RedirectRecord, ResponseBody,
};
use super::tls::CertificateVerification;

/// The native engine (desktop, Android, iOS): a blocking HTTP/1.1 client with TLS, run on
/// the blocking pool so that a request never holds one of the executor's workers.
///
/// - **Timeouts**: [`connect_timeout`](super::BaseOptions::connect_timeout) bounds the
///   name lookup and the connection, TLS handshake included;
///   [`send_timeout`](super::BaseOptions::send_timeout) bounds sending the body;
///   [`receive_timeout`](super::BaseOptions::receive_timeout) bounds the wait for the
///   answer's headers, and each read of the socket after that (so also a pause in the
///   body). When the system itself gives up on a connection (no timeout set), the failure
///   is a [`ReceiveTimeout`](super::DioExceptionType::ReceiveTimeout) while the body is read,
///   and a [`ConnectionTimeout`](super::DioExceptionType::ConnectionTimeout) before the
///   answer's headers are in, whether it came from connecting, sending or waiting: the
///   client does not say which phase it was.
/// - **Redirects** are followed here, one request at a time, which is how each is
///   recorded: `301`, `302`, `303`, `307` and `308` for a `GET` or a `HEAD`, and `303` for
///   a `POST` (which becomes a `GET`, its body dropped). Other methods get the redirect
///   itself as their answer. Going round in a circle, or past
///   [`max_redirects`](super::BaseOptions::max_redirects), is an
///   [`Unknown`](super::DioExceptionType::Unknown) failure. A redirect to another origin
///   (scheme, host or port) does not carry the credentials along: `Authorization`,
///   `Proxy-Authorization`, `Cookie` and their kin are dropped.
/// - **Connections** are pooled and kept open between requests unless
///   [`persistent_connection`](super::BaseOptions::persistent_connection) is off.
/// - **Status text**: the server's own reason phrase is not kept by the client; the
///   [`status_message`](super::Response::status_message) is the standard text of the code.
/// - **Certificates** are checked against the system's trust store everywhere: on Android
///   the platform's trust manager, with the certificates the person installed when the
///   application's network security configuration accepts them. Where the system's store
///   cannot be read — a Linux without a CA bundle (a warning says so once), an Android run
///   without an activity — a bundled copy of the Mozilla root certificates is used.
///   A certificate refused (unknown issuer, expired, another name) fails the request with a
///   [`BadCertificate`](super::DioExceptionType::BadCertificate).
/// - **`close(true)`** fails the requests under way at once and closes their sockets. On
///   Windows, closing a socket does not always wake a thread blocked reading it: without a
///   [`receive_timeout`](super::BaseOptions::receive_timeout), that thread of the blocking
///   pool stays until the server answers or drops the connection.
/// - **A cancelled request** ([`CancelToken`](super::CancelToken)) fails at once with a
///   [`Cancel`](super::DioExceptionType::Cancel) exception, and its connection is shut
///   down, which ends the exchange on the blocking pool (the same reservation as above
///   applies to a read the system does not wake). A request still opening its connection
///   stops once the connection is open, or its
///   [`connect_timeout`](super::BaseOptions::connect_timeout) expires.
pub struct IoHttpClientAdapter {
    /// What new requests go through; `None` once closed.
    agent: Mutex<Option<ureq::Agent>>,
    /// The same pool, kept to shut it down even after `close(false)` took `agent`.
    pool: ureq::Agent,
    /// Set by `close(true)`: the requests under way stop waiting at once.
    forced: Arc<async_lock::OnceCell<()>>,
}

impl Default for IoHttpClientAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for IoHttpClientAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IoHttpClientAdapter")
            .finish_non_exhaustive()
    }
}

/// The trust store the engine's own TLS checks certificates against: the system's where the
/// platform verifier is built in. On Android the engine's TLS is not used: frus's verifier
/// asks the platform (milestone 899), and this is only the setting it leaves unused.
fn tls_config() -> ureq::tls::TlsConfig {
    #[cfg(not(target_os = "android"))]
    let roots = if system_trust_store_readable() {
        ureq::tls::RootCerts::PlatformVerifier
    } else {
        ureq::tls::RootCerts::WebPki
    };
    #[cfg(target_os = "android")]
    let roots = ureq::tls::RootCerts::WebPki;
    ureq::tls::TlsConfig::builder().root_certs(roots).build()
}

/// Whether the system's verifier can be built: a Linux without a CA bundle has nothing to
/// load, and every `https` request would fail. Asked once; the answer is logged once.
#[cfg(not(target_os = "android"))]
fn system_trust_store_readable() -> bool {
    static READABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READABLE.get_or_init(|| {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        match rustls_platform_verifier::Verifier::new(provider) {
            Ok(_) => true,
            Err(e) => {
                log::warn!(
                    "dio: the system's certificates cannot be read ({e}); using the bundled \
                     Mozilla root certificates instead"
                );
                false
            }
        }
    })
}

impl IoHttpClientAdapter {
    /// An engine with its own pool of connections, the system trust store.
    pub fn new() -> Self {
        // On Android the system's store is asked through frus's own verifier (milestone
        // 899): the engine's built-in one would only know the bundled roots.
        #[cfg(target_os = "android")]
        let connector = super::tls::custom_agent(Vec::new(), None);
        #[cfg(not(target_os = "android"))]
        let connector = ureq::unversioned::transport::DefaultConnector::new();
        Self::from_agent(ureq::Agent::with_parts(
            engine_config(),
            TrackingConnector(connector),
            DefaultResolver::default(),
        ))
    }

    /// An engine that checks certificates with `verification`: a pinned client only
    /// succeeds against the certificates (or public keys) it pins, and a bad-certificate
    /// hook may accept one the system store refused. With a default `verification` this is
    /// [`new`](Self::new).
    pub fn with_verification(verification: &CertificateVerification) -> Self {
        if verification.is_default() {
            return Self::new();
        }
        let (pins, bad_certificate) = verification.parts();
        Self::from_agent(ureq::Agent::with_parts(
            engine_config(),
            TrackingConnector(super::tls::custom_agent(pins, bad_certificate)),
            DefaultResolver::default(),
        ))
    }

    fn from_agent(agent: ureq::Agent) -> Self {
        Self {
            agent: Mutex::new(Some(agent.clone())),
            pool: agent,
            forced: Arc::new(async_lock::OnceCell::new()),
        }
    }
}

/// The agent configuration shared by every native engine: the status is the client's to
/// judge, redirects are followed in the engine so each is recorded, non-standard methods
/// are allowed, and the default (system) trust store is used where a custom verifier is
/// not wired in.
fn engine_config() -> ureq::config::Config {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .allow_non_standard_methods(true)
        .tls_config(tls_config())
        .build()
}

impl HttpClientAdapter for IoHttpClientAdapter {
    fn fetch(
        &self,
        options: RequestOptions,
        body: Option<RequestBody>,
    ) -> DioFuture<Result<ResponseBody, DioException>> {
        let agent = self.agent.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let forced = self.forced.clone();
        Box::pin(async move {
            let Some(agent) = agent else {
                return Err(DioException::unknown(
                    options,
                    "Can't establish a connection after the adapter was closed.",
                ));
            };
            let token = options.cancel_token.clone();
            if let Some(error) = token.as_ref().and_then(|t| t.error_for(&options)) {
                return Err(error);
            }
            // A cancellation shuts down the connection the exchange is using.
            let tracker = token.as_ref().map(|_| Arc::new(Tracker::new()));
            // The listener fires on cancel; for a streamed body it is moved into the stream
            // so it lives as long as the chunks are pulled.
            let mut listener = token
                .as_ref()
                .zip(tracker.clone())
                .and_then(|(t, tracker)| t.on_cancel(move || tracker.cancel()));
            let streaming = options.response_type == ResponseType::Stream;
            let on_send = options.on_send_progress.clone();
            // The receive callback is used by the stream itself when streaming, by `run`
            // otherwise.
            let on_receive = options.on_receive_progress.clone();
            let on_receive_run = if streaming { None } else { on_receive.clone() };
            let broken_off = options.clone();
            let tracker_run = tracker.clone();
            let exchange = blocking::unblock(move || {
                if streaming {
                    // Keep the tracker owning the connection, but do not finish it here: the
                    // stream owns it and finishes it when the body ends or is dropped.
                    set_current(tracker_run.clone());
                    let out = run(&agent, options, body, true, on_send, on_receive_run);
                    if out.is_err() {
                        if let Some(t) = &tracker_run {
                            t.finish();
                        }
                    }
                    set_current(None);
                    out
                } else {
                    let _current = Current::enter(tracker_run);
                    run(&agent, options, body, false, on_send, on_receive_run)
                }
            });
            let forced_fut = async {
                forced.wait().await;
                Err(DioException::connection_error(
                    broken_off.clone(),
                    "the client was closed with force while the request was under way",
                ))
            };
            let raced = or_cancel(
                futures_lite::future::or(exchange, forced_fut),
                token.clone(),
            )
            .await;
            let outcome = match raced {
                Raced::Done(result) => result?,
                Raced::Cancelled => {
                    return Err(token
                        .and_then(|t| t.error_for(&broken_off))
                        .unwrap_or_else(|| DioException::request_cancelled(broken_off, "")));
                }
            };
            match outcome {
                Outcome::Buffered(response) => Ok(response),
                Outcome::Stream(start) => {
                    let StreamStart {
                        status_code,
                        status_message,
                        headers,
                        is_redirect,
                        redirects,
                        reader,
                        total,
                    } = start;
                    let chunks = NativeChunks {
                        reader: Some(reader),
                        tracker: tracker.clone(),
                        _listener: listener.take(),
                        options: broken_off,
                        received: 0,
                        total,
                        on_receive,
                    };
                    let mut response =
                        ResponseBody::from_stream(ByteStream::new(chunks), status_code)
                            .headers(headers);
                    response.status_message = status_message;
                    response.is_redirect = is_redirect;
                    response.redirects = redirects;
                    Ok(response)
                }
            }
        })
    }

    fn close(&self, force: bool) {
        self.agent.lock().unwrap_or_else(|e| e.into_inner()).take();
        if force {
            let _ = self.forced.set_blocking(());
            // Closes the sockets of the requests under way, which hold clones of the pool.
            self.pool.clone().shutdown();
        }
    }
}

/// One connection of the pool, and the request using it now.
///
/// A pooled connection passes from request to request: it belongs to the one that used it
/// last. A request's cancellation shuts down only the connections that are still its own,
/// so that one it has handed back to the pool (after a redirect's answer, or at the end)
/// and that another request took is left alone.
struct Conn {
    /// The tracker of the request using it, or `None` (a request without a token).
    owner: Mutex<Option<u64>>,
    /// Shuts the socket down; set once the socket is open.
    handle: std::sync::OnceLock<Weak<dyn ShutdownHandle>>,
}

impl Conn {
    fn new() -> Self {
        Self {
            owner: Mutex::new(None),
            handle: std::sync::OnceLock::new(),
        }
    }

    fn owner(&self) -> std::sync::MutexGuard<'_, Option<u64>> {
        self.owner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn shutdown(&self) {
        if let Some(handle) = self.handle.get().and_then(Weak::upgrade) {
            handle.shutdown();
        }
    }
}

/// The connections a cancellable request has used, so that its cancellation can shut the
/// ones it still holds, from another thread.
struct Tracker {
    id: u64,
    state: Mutex<TrackerState>,
}

#[derive(Default)]
struct TrackerState {
    connections: Vec<Weak<Conn>>,
    cancelled: bool,
    /// The exchange is over: none of its connections is its own any more.
    finished: bool,
}

impl Tracker {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            state: Mutex::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, TrackerState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The request was cancelled: shut the connections that are still its own. The owner
    /// is checked and the socket shut under the connection's lock, so a connection taken
    /// meanwhile by another request is either still this one's (and shut before the other
    /// request sees it, which then opens another) or the other's (and left alone).
    fn cancel(&self) {
        let connections = {
            let mut state = self.state();
            if state.finished {
                return;
            }
            state.cancelled = true;
            std::mem::take(&mut state.connections)
        };
        for conn in connections.iter().filter_map(Weak::upgrade) {
            let owner = conn.owner();
            if *owner == Some(self.id) {
                conn.shutdown();
            }
        }
    }

    fn finish(&self) {
        let mut state = self.state();
        state.finished = true;
        state.connections.clear();
    }
}

thread_local! {
    /// The tracker of the exchange this thread of the blocking pool is running.
    static CURRENT: RefCell<Option<Arc<Tracker>>> = const { RefCell::new(None) };
}

/// The tracker of this thread's exchange, while it runs.
struct Current;

impl Current {
    fn enter(tracker: Option<Arc<Tracker>>) -> Current {
        set_current(tracker);
        Current
    }
}

impl Drop for Current {
    fn drop(&mut self) {
        if let Some(tracker) = set_current(None) {
            tracker.finish();
        }
    }
}

/// Sets this thread's tracker for one chunk read and restores the previous one on drop
/// (even on a panic), **without** finishing it: a streamed body's connection must stay the
/// request's own between chunks, so it is finished only when the stream ends.
struct CurrentScope(Option<Arc<Tracker>>);

impl CurrentScope {
    fn enter(tracker: Option<Arc<Tracker>>) -> CurrentScope {
        CurrentScope(set_current(tracker))
    }
}

impl Drop for CurrentScope {
    fn drop(&mut self) {
        set_current(self.0.take());
    }
}

/// Sets this thread's tracker; the previous one.
#[inline(never)]
fn set_current(tracker: Option<Arc<Tracker>>) -> Option<Arc<Tracker>> {
    CURRENT.with(|c| c.replace(tracker))
}

/// This thread's tracker, if any.
#[inline(never)]
fn current() -> Option<Arc<Tracker>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// The request this thread runs is using `conn`: it becomes its owner (no one, for a
/// request without a token). A cancelled request's connection is shut at once.
fn publish(conn: &Arc<Conn>) {
    let tracker = current();
    let mut owner = conn.owner();
    *owner = tracker.as_ref().map(|t| t.id);
    let Some(tracker) = tracker else {
        return;
    };
    let mut state = tracker.state();
    if state.finished {
        return;
    }
    if state.cancelled {
        conn.shutdown();
        return;
    }
    let known = state
        .connections
        .iter()
        .any(|c| std::ptr::eq(c.as_ptr(), Arc::as_ptr(conn)));
    if !known {
        state.connections.retain(|c| c.strong_count() > 0);
        state.connections.push(Arc::downgrade(conn));
    }
}

/// The default connector, each connection it opens wrapped so that the request using it
/// is known: from its opening (before TLS, so the handshake can be broken off too), then
/// at each read and write, and when the pool hands it to a request.
#[derive(Debug)]
struct TrackingConnector<C>(C);

impl<C: Connector<(), Out = Box<dyn Transport>>> Connector<()> for TrackingConnector<C> {
    type Out = Box<dyn Transport>;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        let conn = Arc::new(Conn::new());
        let register = details.register_shutdown.clone();
        let opened = conn.clone();
        let ours = ConnectionDetails {
            uri: details.uri,
            addrs: details.addrs.clone(),
            config: details.config,
            request_level: details.request_level,
            resolver: details.resolver,
            now: details.now,
            timeout: details.timeout,
            current_time: details.current_time.clone(),
            run_connector: details.run_connector.clone(),
            register_shutdown: Arc::new(move |handle: Weak<dyn ShutdownHandle>| {
                let _ = opened.handle.set(handle.clone());
                publish(&opened);
                register(handle)
            }),
        };
        let transport = self.0.connect(&ours, chained)?;
        Ok(transport.map(|inner| Box::new(Tracked { inner, conn }) as Box<dyn Transport>))
    }
}

/// A connection that tells the request using it: at each read and write, and when the
/// pool probes it before handing it out (`is_open`, on the thread of the request taking
/// it).
struct Tracked {
    inner: Box<dyn Transport>,
    conn: Arc<Conn>,
}

impl std::fmt::Debug for Tracked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Tracked").field(&self.inner).finish()
    }
}

impl Transport for Tracked {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        publish(&self.conn);
        self.inner.transmit_output(amount, timeout)
    }

    fn maybe_await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        publish(&self.conn);
        self.inner.maybe_await_input(timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        publish(&self.conn);
        self.inner.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        // The pool asks before handing the connection out (and before taking it back):
        // the request asking owns it from now on, so that the previous owner's
        // cancellation no longer reaches it.
        publish(&self.conn);
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}

/// Whether a response of `status` to `method` is a redirect to follow.
fn is_redirect(status: u16, method: &str) -> bool {
    match method {
        "GET" | "HEAD" => matches!(status, 301 | 302 | 303 | 307 | 308),
        "POST" => status == 303,
        _ => false,
    }
}

/// The headers that carry credentials: never sent on to another origin.
const CREDENTIAL_HEADERS: [&str; 6] = [
    "authorization",
    "www-authenticate",
    "proxy-authorization",
    "proxy-authenticate",
    "cookie",
    "cookie2",
];

/// Drops the credentials from `headers` when a redirect leaves the origin of `from`.
fn strip_on_cross_origin(headers: &mut Headers, from: &str, to: &str) {
    // An address whose origin cannot be read counts as another origin.
    let same = matches!((origin(from), origin(to)), (Some(a), Some(b)) if a == b);
    if !same {
        for name in CREDENTIAL_HEADERS {
            headers.remove_all(name);
        }
    }
}

/// How large a chunk the engine reads from the socket at a time (body buffering and
/// streaming).
const CHUNK: usize = 16 * 1024;

/// What the blocking exchange produced: a body read into memory, or the handle to a stream
/// the caller pulls.
enum Outcome {
    Buffered(ResponseBody),
    Stream(StreamStart),
}

/// A streamed response's metadata and the reader its chunks come from.
struct StreamStart {
    status_code: u16,
    status_message: Option<String>,
    headers: Headers,
    is_redirect: bool,
    redirects: Vec<RedirectRecord>,
    reader: Box<dyn std::io::Read + Send>,
    total: i64,
}

/// The body to send, prepared once so a redirect that keeps the body can send it again: an
/// in-memory body is kept as bytes and re-sent (progress reads a fresh counting reader over
/// them each time), while a one-shot stream is sent at most once.
enum SendData {
    None,
    Bytes(Vec<u8>),
    Reader {
        reader: Option<Box<dyn std::io::Read + Send>>,
        len: Option<u64>,
    },
}

impl SendData {
    /// Prepares `body` for sending: an in-memory body as re-sendable bytes, a stream as a
    /// one-shot reader.
    fn new(body: Option<RequestBody>) -> std::io::Result<Self> {
        match body {
            None => Ok(SendData::None),
            Some(body) if body.as_bytes().is_some() => {
                Ok(SendData::Bytes(body.into_bytes().expect("bytes body")))
            }
            Some(body) => {
                let (reader, len) = body.into_reader()?;
                Ok(SendData::Reader {
                    reader: Some(reader),
                    len,
                })
            }
        }
    }
}

/// The whole exchange, redirects included: blocking.
fn run(
    agent: &ureq::Agent,
    options: RequestOptions,
    body: Option<RequestBody>,
    streaming: bool,
    on_send: Option<ProgressCallback>,
    on_receive: Option<ProgressCallback>,
) -> Result<Outcome, DioException> {
    let mut url = options.uri();
    let mut method = options.method.clone();
    let mut headers = options.headers.clone();
    if !options.persistent_connection && !headers.contains("connection") {
        headers.set("Connection", "close");
    }
    let mut send =
        SendData::new(body).map_err(|e| DioException::unknown(options.clone(), e.to_string()))?;
    let mut redirects: Vec<RedirectRecord> = Vec::new();
    loop {
        let (status, response_headers, response_body) = exchange(
            agent,
            &options,
            &method,
            &url,
            &headers,
            &mut send,
            on_send.as_ref(),
        )?;
        let location = response_headers.value("location").map(str::to_string);
        let redirect = is_redirect(status, &method);
        if let (true, true, Some(location)) = (options.follow_redirects, redirect, location) {
            if redirects.len() >= options.max_redirects as usize {
                return Err(DioException::unknown(options, "Redirect limit exceeded"));
            }
            let next = resolve_location(&url, &location);
            if next == url || redirects.iter().any(|r| r.location == next) {
                return Err(DioException::unknown(options, "Redirect loop detected"));
            }
            if status == 303 && method == "POST" {
                method = "GET".to_string();
                send = SendData::None;
                headers.remove_all(Headers::CONTENT_TYPE_HEADER);
                headers.remove_all(Headers::CONTENT_LENGTH_HEADER);
            }
            strip_on_cross_origin(&mut headers, &url, &next);
            // Keep this hop's Set-Cookie headers so a cookie manager sees the cookies a
            // redirect set, even though the engine follows the redirect itself.
            let set_cookies = response_headers
                .get("set-cookie")
                .map(<[String]>::to_vec)
                .unwrap_or_default();
            redirects.push(
                RedirectRecord::new(status, method.clone(), next.clone())
                    .with_set_cookies(set_cookies),
            );
            url = next;
            // The redirect's own body is read and dropped so the connection can be reused.
            let _ = std::io::copy(&mut response_body.into_reader(), &mut std::io::sink());
            continue;
        }
        let total = content_length(&response_headers);
        let is_redirect = redirect || !redirects.is_empty();
        let status_message = reason_phrase(status).map(str::to_string);
        if streaming {
            return Ok(Outcome::Stream(StreamStart {
                status_code: status,
                status_message,
                headers: response_headers,
                is_redirect,
                redirects,
                reader: Box::new(response_body.into_reader()),
                total,
            }));
        }
        let bytes = read_body(response_body, &options, on_receive.as_ref(), total)?;
        let mut response = ResponseBody::from_bytes(bytes, status).headers(response_headers);
        response.status_message = status_message;
        response.is_redirect = is_redirect;
        response.redirects = redirects;
        return Ok(Outcome::Buffered(response));
    }
}

/// The response's content length from its headers, or `-1` when it is unknown.
fn content_length(headers: &Headers) -> i64 {
    headers
        .value(Headers::CONTENT_LENGTH_HEADER)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(-1)
}

/// Reads the body into memory, telling `on_receive` as it goes.
fn read_body(
    body: ureq::Body,
    options: &RequestOptions,
    on_receive: Option<&ProgressCallback>,
    total: i64,
) -> Result<Vec<u8>, DioException> {
    let mut reader = body.into_reader();
    let io_error = |e: std::io::Error| map_error(ureq::Error::from(e), options, Phase::Body);
    let Some(on_receive) = on_receive else {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).map_err(io_error)?;
        return Ok(bytes);
    };
    let mut bytes = Vec::new();
    let mut buf = vec![0u8; CHUNK];
    let mut received = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
        received += n as u64;
        on_receive.call(received, total);
    }
    Ok(bytes)
}

/// Where a failure happened: until the answer's headers are in, or while its body is read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Exchange,
    Body,
}

/// One request and its answer, the body left unread.
fn exchange(
    agent: &ureq::Agent,
    options: &RequestOptions,
    method: &str,
    url: &str,
    headers: &Headers,
    send: &mut SendData,
    on_send: Option<&ProgressCallback>,
) -> Result<(u16, Headers, ureq::Body), DioException> {
    let mut builder = ureq::http::Request::builder().method(method).uri(url);
    for (name, values) in headers.iter() {
        for value in values {
            builder = builder.header(name, value);
        }
    }
    let malformed = |e: ureq::http::Error| DioException::unknown(options.clone(), e.to_string());
    let result = match send {
        SendData::None => {
            let request = builder.body(()).map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
        SendData::Bytes(bytes) if on_send.is_none() => {
            let request = builder.body(bytes.as_slice()).map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
        SendData::Bytes(bytes) => {
            // Progress over an in-memory body: a fresh counting reader over a clone of the
            // retained bytes, so a redirect that keeps the body can send it again.
            let len = bytes.len() as u64;
            if !headers.contains(Headers::CONTENT_LENGTH_HEADER) {
                builder = builder.header(Headers::CONTENT_LENGTH_HEADER, len.to_string());
            }
            let reader: Box<dyn std::io::Read + Send> = Box::new(CountingReader {
                inner: Box::new(std::io::Cursor::new(bytes.clone())),
                sent: 0,
                total: len as i64,
                on_send: on_send.expect("on_send is some").clone(),
            });
            let request = builder
                .body(ureq::SendBody::from_owned_reader(reader))
                .map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
        SendData::Reader { reader, len } => {
            let reader = reader.take().ok_or_else(|| {
                DioException::unknown(options.clone(), "the request body was already sent")
            })?;
            let total = len.map(|l| l as i64).unwrap_or(-1);
            // A known length is sent as Content-Length (length-delimited), as Dio does;
            // without one the body is sent chunked. Only when the request did not set its own.
            if let (Some(len), false) = (len, headers.contains(Headers::CONTENT_LENGTH_HEADER)) {
                builder = builder.header(Headers::CONTENT_LENGTH_HEADER, len.to_string());
            }
            let reader: Box<dyn std::io::Read + Send> = match on_send {
                Some(cb) => Box::new(CountingReader {
                    inner: reader,
                    sent: 0,
                    total,
                    on_send: cb.clone(),
                }),
                None => reader,
            };
            let request = builder
                .body(ureq::SendBody::from_owned_reader(reader))
                .map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
    };
    let response = result.map_err(|e| map_error(e, options, Phase::Exchange))?;
    let status = response.status().as_u16();
    let mut response_headers = Headers::new();
    for (name, value) in response.headers() {
        response_headers.add(name.as_str(), String::from_utf8_lossy(value.as_bytes()));
    }
    Ok((status, response_headers, response.into_body()))
}

/// Wraps the request body's reader to tell `on_send` how many bytes have been sent.
struct CountingReader {
    inner: Box<dyn std::io::Read + Send>,
    sent: u64,
    total: i64,
    on_send: ProgressCallback,
}

impl std::io::Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.sent += n as u64;
            self.on_send.call(self.sent, self.total);
        }
        Ok(n)
    }
}

/// The chunks of a streamed response, read off the blocking pool with the request's tracker
/// set so a cancellation shuts the connection.
struct NativeChunks {
    reader: Option<Box<dyn std::io::Read + Send>>,
    tracker: Option<Arc<Tracker>>,
    /// Keeps the cancellation listener alive while the stream is pulled.
    _listener: Option<Listener>,
    options: RequestOptions,
    received: u64,
    total: i64,
    on_receive: Option<ProgressCallback>,
}

impl NativeChunks {
    fn finish(&self) {
        if let Some(tracker) = &self.tracker {
            tracker.finish();
        }
    }

    /// The exception a failed read becomes: a cancellation when the token was cancelled,
    /// else the mapped I/O error.
    fn error(&self, e: std::io::Error) -> DioException {
        self.options
            .cancel_token
            .as_ref()
            .and_then(|t| t.error_for(&self.options))
            .unwrap_or_else(|| map_error(ureq::Error::from(e), &self.options, Phase::Body))
    }
}

impl ChunkSource for NativeChunks {
    fn next_chunk(self: Box<Self>) -> DioFuture<NextChunk> {
        Box::pin(async move {
            let mut me = *self;
            let Some(reader) = me.reader.take() else {
                return (None, None);
            };
            let tracker = me.tracker.clone();
            let (reader, result): (Box<dyn std::io::Read + Send>, std::io::Result<Vec<u8>>) =
                blocking::unblock(move || {
                    // Own the connection on this pool thread so a cancellation reaches it;
                    // the guard restores the previous tracker even if the read panics, and
                    // does not finish this one (the stream is still going).
                    let _scope = CurrentScope::enter(tracker);
                    let mut reader = reader;
                    let mut buf = vec![0u8; CHUNK];
                    let read = reader.read(&mut buf).map(|n| {
                        buf.truncate(n);
                        buf
                    });
                    (reader, read)
                })
                .await;
            match result {
                Ok(chunk) if chunk.is_empty() => {
                    me.finish();
                    (None, None)
                }
                Ok(chunk) => {
                    me.received += chunk.len() as u64;
                    if let Some(cb) = &me.on_receive {
                        cb.call(me.received, me.total);
                    }
                    me.reader = Some(reader);
                    (Some(Box::new(me) as Box<dyn ChunkSource>), Some(Ok(chunk)))
                }
                Err(e) => {
                    me.finish();
                    let error = me.error(e);
                    (None, Some(Err(error)))
                }
            }
        })
    }
}

/// The request with this request's timeouts.
fn configure<S: ureq::AsSendBody>(
    agent: &ureq::Agent,
    options: &RequestOptions,
    request: ureq::http::Request<S>,
) -> ureq::http::Request<S> {
    let connect = positive(options.connect_timeout);
    let send = positive(options.send_timeout);
    let receive = positive(options.receive_timeout);
    agent
        .configure_request(request)
        .timeout_resolve(connect)
        .timeout_connect(connect)
        .timeout_send_body(send)
        .timeout_recv_response(receive)
        .timeout_per_read(receive)
        .build()
}

/// Whether the TLS stack refused the server's certificate.
fn refused_certificate(error: &ureq::Error) -> bool {
    fn is_certificate(e: &rustls::Error) -> bool {
        matches!(
            e,
            rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented
        )
    }
    match error {
        ureq::Error::Rustls(e) => is_certificate(e),
        ureq::Error::Io(e) => {
            // The handshake's error travels inside an I/O error; follow its sources.
            let mut source: Option<&(dyn std::error::Error + 'static)> =
                e.get_ref().map(|inner| inner as _);
            while let Some(s) = source {
                if let Some(r) = s.downcast_ref::<rustls::Error>() {
                    return is_certificate(r);
                }
                if let Some(u) = s.downcast_ref::<ureq::Error>() {
                    return refused_certificate(u);
                }
                source = s.source();
            }
            false
        }
        _ => false,
    }
}

/// The client's error as a [`DioException`] of the right kind.
fn map_error(error: ureq::Error, options: &RequestOptions, phase: Phase) -> DioException {
    use super::exception::DioExceptionType as Kind;
    use ureq::Timeout;
    let limit = |d: Option<Duration>| positive(d).unwrap_or_default();
    let options = options.clone();
    let exception = match &error {
        _ if refused_certificate(&error) => DioException::bad_certificate(options),
        ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => {
            DioException::connection_timeout(limit(options.connect_timeout), options)
        }
        ureq::Error::Timeout(Timeout::SendRequest | Timeout::SendBody | Timeout::PerWrite) => {
            DioException::send_timeout(limit(options.send_timeout), options)
        }
        ureq::Error::Timeout(Timeout::RecvResponse | Timeout::RecvBody | Timeout::PerRead) => {
            DioException::receive_timeout(limit(options.receive_timeout), options)
        }
        // The system gave up (no timeout of ours was set): by the phase it happened in.
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => match phase {
            Phase::Exchange => {
                DioException::connection_timeout(limit(options.connect_timeout), options)
            }
            Phase::Body => DioException::receive_timeout(limit(options.receive_timeout), options),
        },
        ureq::Error::Io(e) => DioException::connection_error(options, e),
        ureq::Error::HostNotFound => DioException::connection_error(options, "host not found"),
        ureq::Error::ConnectionFailed | ureq::Error::ConnectProxyFailed(_) => {
            DioException::connection_error(options, &error)
        }
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => {
            DioException::connection_error(options, &error)
        }
        _ => DioException::new(options).with_kind(Kind::Unknown),
    };
    exception.with_error(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dio::DioExceptionType as Kind;

    #[test]
    fn which_redirects_are_followed() {
        for status in [301, 302, 303, 307, 308] {
            assert!(is_redirect(status, "GET") && is_redirect(status, "HEAD"));
        }
        assert!(is_redirect(303, "POST"));
        assert!(!is_redirect(302, "POST") && !is_redirect(307, "PUT"));
        assert!(!is_redirect(200, "GET") && !is_redirect(304, "GET"));
    }

    #[test]
    fn timeouts_map_to_their_kind() {
        let o = RequestOptions::new("");
        let kind = |t| map_error(ureq::Error::Timeout(t), &o, Phase::Exchange).kind;
        assert_eq!(kind(ureq::Timeout::Connect), Kind::ConnectionTimeout);
        assert_eq!(kind(ureq::Timeout::Resolve), Kind::ConnectionTimeout);
        assert_eq!(kind(ureq::Timeout::SendBody), Kind::SendTimeout);
        assert_eq!(kind(ureq::Timeout::PerWrite), Kind::SendTimeout);
        assert_eq!(kind(ureq::Timeout::RecvResponse), Kind::ReceiveTimeout);
        assert_eq!(kind(ureq::Timeout::PerRead), Kind::ReceiveTimeout);
        assert_eq!(
            map_error(ureq::Error::HostNotFound, &o, Phase::Exchange).kind,
            Kind::ConnectionError
        );
        assert_eq!(
            map_error(ureq::Error::BadUri("x".into()), &o, Phase::Exchange).kind,
            Kind::Unknown
        );
    }

    #[test]
    fn a_system_timeout_is_told_by_its_phase() {
        let o = RequestOptions::new("");
        let timed_out = || ureq::Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut));
        assert_eq!(
            map_error(timed_out(), &o, Phase::Exchange).kind,
            Kind::ConnectionTimeout
        );
        assert_eq!(
            map_error(timed_out(), &o, Phase::Body).kind,
            Kind::ReceiveTimeout
        );
    }

    #[test]
    fn a_refused_certificate_inside_an_io_error_is_a_bad_certificate() {
        let o = RequestOptions::new("");
        let refused = rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer);
        let io = std::io::Error::new(std::io::ErrorKind::InvalidData, refused);
        assert_eq!(
            map_error(ureq::Error::Io(io), &o, Phase::Exchange).kind,
            Kind::BadCertificate
        );
        let other =
            std::io::Error::new(std::io::ErrorKind::InvalidData, rustls::Error::DecryptError);
        assert_eq!(
            map_error(ureq::Error::Io(other), &o, Phase::Exchange).kind,
            Kind::ConnectionError
        );
    }

    /// Stands for a socket: records that it was shut.
    #[derive(Default)]
    struct Flag(std::sync::atomic::AtomicBool);

    impl ShutdownHandle for Flag {
        fn shutdown(&self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl Flag {
        fn shut(&self) -> bool {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    fn connection(flag: &Arc<Flag>) -> Arc<Conn> {
        let conn = Arc::new(Conn::new());
        let handle: Weak<dyn ShutdownHandle> = Arc::downgrade(flag) as Weak<dyn ShutdownHandle>;
        let _ = conn.handle.set(handle);
        conn
    }

    /// Runs `f` as if on the thread of the request `tracker` stands for.
    fn as_request(tracker: Option<&Arc<Tracker>>, f: impl FnOnce()) {
        let previous = set_current(tracker.cloned());
        f();
        set_current(previous);
    }

    #[test]
    fn a_cancellation_shuts_only_the_connections_still_its_own() {
        let a = Arc::new(Tracker::new());
        let b = Arc::new(Tracker::new());
        let (kept, handed_on, untracked) = (
            Arc::new(Flag::default()),
            Arc::new(Flag::default()),
            Arc::new(Flag::default()),
        );
        let (c_kept, c_handed, c_untracked) = (
            connection(&kept),
            connection(&handed_on),
            connection(&untracked),
        );
        // A used all three; then the pool handed one to B, one to a request without a
        // token.
        as_request(Some(&a), || {
            publish(&c_kept);
            publish(&c_handed);
            publish(&c_untracked);
        });
        as_request(Some(&b), || publish(&c_handed));
        as_request(None, || publish(&c_untracked));
        a.cancel();
        assert!(kept.shut());
        assert!(
            !handed_on.shut(),
            "B's connection was shut by A's cancellation"
        );
        assert!(!untracked.shut());
        // A connection a cancelled request touches again is shut at once.
        let late = Arc::new(Flag::default());
        as_request(Some(&a), || publish(&connection(&late)));
        assert!(late.shut());
        // B's own cancellation still reaches it; a finished request's does not.
        b.cancel();
        assert!(handed_on.shut());
        let c = Arc::new(Tracker::new());
        let done = Arc::new(Flag::default());
        let conn = connection(&done);
        as_request(Some(&c), || publish(&conn));
        c.finish();
        c.cancel();
        assert!(!done.shut());
    }

    #[test]
    fn credentials_stay_within_their_origin() {
        let base: Headers = [
            ("Authorization", "Bearer x"),
            ("Cookie", "a=1"),
            ("Proxy-Authorization", "p"),
            ("Accept", "*/*"),
        ]
        .into();
        let mut same = base.clone();
        strip_on_cross_origin(&mut same, "http://a.com/x", "http://A.com:80/y");
        assert_eq!(same, base);
        for to in [
            "https://a.com/y",
            "http://b.com/y",
            "http://a.com:8080/y",
            "http://a.com:99999/y",
            "/no-origin",
        ] {
            let mut h = base.clone();
            strip_on_cross_origin(&mut h, "http://a.com/x", to);
            assert_eq!(h.len(), 1, "{to}");
            assert_eq!(h.value("accept"), Some("*/*"));
        }
    }
}
