// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The native engine: [`IoHttpClientAdapter`], over `ureq`.

use std::cell::RefCell;
use std::io::Read;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, ShutdownHandle, Transport,
};

use super::adapter::{DioFuture, HttpClientAdapter, RequestBody};
use super::cancel::{or_cancel, Raced};
use super::exception::DioException;
use super::headers::Headers;
use super::options::{positive, RequestOptions};
use super::params::{origin, resolve_location};
use super::response::{reason_phrase, RedirectRecord, ResponseBody};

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
/// - **Certificates** are checked against the system's trust store on Windows, macOS,
///   Linux and iOS, and against a bundled copy of the Mozilla root certificates on Android
///   (and wherever the system's cannot be read, a Linux without a CA bundle: a warning
///   says so once).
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

/// The trust store certificates are checked against: the system's where the platform
/// verifier is built in, the bundled roots elsewhere (Android).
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
    /// An engine with its own pool of connections.
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            // The status is the client's to judge, and the redirects are followed below,
            // one at a time, so that each can be recorded.
            .http_status_as_error(false)
            .max_redirects(0)
            // `QUERY`, and whatever else a server understands.
            .allow_non_standard_methods(true)
            .tls_config(tls_config())
            .build();
        // The usual connections, each one known to the request using it, so that a
        // cancellation can shut it down.
        let agent = ureq::Agent::with_parts(
            config,
            TrackingConnector(DefaultConnector::new()),
            DefaultResolver::default(),
        );
        Self {
            agent: Mutex::new(Some(agent.clone())),
            pool: agent,
            forced: Arc::new(async_lock::OnceCell::new()),
        }
    }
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
            let _listener = token
                .as_ref()
                .zip(tracker.clone())
                .and_then(|(t, tracker)| t.on_cancel(move || tracker.cancel()));
            let body = body.and_then(RequestBody::into_bytes);
            let broken_off = options.clone();
            let exchange = blocking::unblock(move || {
                let _current = Current::enter(tracker);
                run(&agent, options, body)
            });
            let forced = async {
                forced.wait().await;
                Err(DioException::connection_error(
                    broken_off.clone(),
                    "the client was closed with force while the request was under way",
                ))
            };
            let raced = or_cancel(futures_lite::future::or(exchange, forced), token.clone()).await;
            match raced {
                Raced::Done(result) => result,
                Raced::Cancelled => Err(token
                    .and_then(|t| t.error_for(&broken_off))
                    .unwrap_or_else(|| DioException::request_cancelled(broken_off, ""))),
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
struct TrackingConnector(DefaultConnector);

impl Connector<()> for TrackingConnector {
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

/// The whole exchange, redirects included: blocking.
fn run(
    agent: &ureq::Agent,
    options: RequestOptions,
    mut body: Option<Vec<u8>>,
) -> Result<ResponseBody, DioException> {
    let mut url = options.uri();
    let mut method = options.method.clone();
    let mut headers = options.headers.clone();
    if !options.persistent_connection && !headers.contains("connection") {
        headers.set("Connection", "close");
    }
    let mut redirects: Vec<RedirectRecord> = Vec::new();
    loop {
        let (status, response_headers, bytes) =
            exchange(agent, &options, &method, &url, &headers, body.as_deref())?;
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
                body = None;
                headers.remove_all(Headers::CONTENT_TYPE_HEADER);
                headers.remove_all(Headers::CONTENT_LENGTH_HEADER);
            }
            strip_on_cross_origin(&mut headers, &url, &next);
            redirects.push(RedirectRecord::new(status, method.clone(), next.clone()));
            url = next;
            continue;
        }
        let mut response = ResponseBody::from_bytes(bytes, status).headers(response_headers);
        response.status_message = reason_phrase(status).map(str::to_string);
        response.is_redirect = redirect || !redirects.is_empty();
        response.redirects = redirects;
        return Ok(response);
    }
}

/// Where a failure happened: until the answer's headers are in, or while its body is read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Exchange,
    Body,
}

/// One request and its answer.
fn exchange(
    agent: &ureq::Agent,
    options: &RequestOptions,
    method: &str,
    url: &str,
    headers: &Headers,
    body: Option<&[u8]>,
) -> Result<(u16, Headers, Vec<u8>), DioException> {
    let mut builder = ureq::http::Request::builder().method(method).uri(url);
    for (name, values) in headers.iter() {
        for value in values {
            builder = builder.header(name, value);
        }
    }
    let malformed = |e: ureq::http::Error| DioException::unknown(options.clone(), e.to_string());
    let result = match body {
        Some(body) => {
            let request = builder.body(body).map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
        None => {
            let request = builder.body(()).map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
    };
    let mut response = result.map_err(|e| map_error(e, options, Phase::Exchange))?;
    let status = response.status().as_u16();
    let mut response_headers = Headers::new();
    for (name, value) in response.headers() {
        response_headers.add(name.as_str(), String::from_utf8_lossy(value.as_bytes()));
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| map_error(ureq::Error::from(e), options, Phase::Body))?;
    Ok((status, response_headers, bytes))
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
